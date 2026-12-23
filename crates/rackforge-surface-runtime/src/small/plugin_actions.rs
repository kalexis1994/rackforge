//! Resolve the intersection of the instrument's public actions and a physical layout.
use super::{PluginInterface, Row, SmallScreen, Viewport};
use crate::{Menu, ParameterKind};
use rackforge_controller_api::small::{ActionColor, ActionLayout, ActionLights};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionSpec {
    id: String,
    label: String,
    parameter: String,
    #[serde(default)]
    color: ActionColor,
    choice: Option<u32>,
    alternate: Option<u32>,
    /// An absolute target in the parameter's native units.
    value: Option<f64>,
    cycle: Option<Vec<CycleStep>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CycleStep {
    choice: u32,
    color: Option<ActionColor>,
}

impl ActionSpec {
    fn valid_cycle(&self) -> bool {
        let Some(steps) = &self.cycle else {
            return true;
        };
        let mut seen = BTreeSet::new();
        self.choice.is_none()
            && self.alternate.is_none()
            && self.value.is_none()
            && (2..=32).contains(&steps.len())
            && steps.iter().all(|step| seen.insert(step.choice))
    }

    /// Resolve against the confirmed value so a program change or another
    /// controller can move the cycle without a local cursor getting stale.
    fn cycle_target(&self, kind: &ParameterKind, current: f64) -> Option<(bool, f64, ActionColor)> {
        let ParameterKind::Enum { choices, default } = kind else {
            return None;
        };
        let steps = self.cycle.as_ref()?;
        if steps
            .iter()
            .any(|step| !choices.iter().any(|c| c.value == step.choice))
        {
            return None;
        }
        let index = steps.iter().position(|s| f64::from(s.choice) == current)?;
        let next = &steps[(index + 1) % steps.len()];
        Some((
            steps[index].choice != *default,
            f64::from(next.choice),
            steps[index].color.unwrap_or(self.color),
        ))
    }
}

pub(super) fn validate(actions: &[ActionSpec]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    if actions.len() > 32
        || actions.iter().any(|a| {
            [&a.id, &a.parameter, &a.label]
                .iter()
                .any(|v| v.trim().is_empty() || v.len() > 96 || v.chars().any(char::is_control))
                || a.label.len() > 32
                || !ids.insert(&a.id)
                || !a.valid_cycle()
                || a.value
                    .is_some_and(|v| !v.is_finite() || a.choice.is_some())
                || a.alternate.is_some() && (a.choice.is_none() || a.choice == a.alternate)
        })
    {
        return Err("Invalid or duplicate plugin action".into());
    }
    Ok(())
}

#[derive(Debug, Copy, Clone)]
pub struct ActionEdit {
    pub index: u32,
    pub value: f64,
}

struct Entry {
    slot: u8,
    control: String,
    action: String,
    active: bool,
    color: ActionColor,
    state: String,
    edit: ActionEdit,
}

pub struct ActionGuide {
    entries: Vec<Entry>,
    title: &'static str,
}

impl Menu {
    pub fn plugin_actions(
        &self,
        instance: &str,
        ui: &PluginInterface,
        layout: &ActionLayout,
    ) -> Option<ActionGuide> {
        self.plugin_actions_for_layer(instance, ui, layout, false)
    }

    pub fn plugin_actions_for_layer(
        &self,
        instance: &str,
        ui: &PluginInterface,
        layout: &ActionLayout,
        alternate: bool,
    ) -> Option<ActionGuide> {
        if self.active_plugin_instance_id.as_deref() != Some(instance)
            || self.parameter_target.is_some()
            || self.is_plugin_loading()
        {
            return None;
        }
        let schema = self.plugin_parameter_schema.as_ref()?;
        let base = layout.plugins.get(&self.active_plugin_id);
        let (assignments, title) = match layout.alternate_plugins.get(&self.active_plugin_id) {
            Some(bank) if alternate => (Some(bank), "Actions B"),
            Some(_) => (base, "Actions A"),
            None => (base, "Actions"),
        };
        let entries: Vec<_> = layout
            .controls
            .iter()
            .take(32)
            .enumerate()
            .filter_map(|(index, control)| {
                let spec = match assignments {
                    Some(ids) => {
                        let id = ids.get(index)?;
                        ui.actions.iter().find(|a| &a.id == id)?
                    }
                    None => ui.actions.get(index)?,
                };
                let p = schema
                    .parameters
                    .iter()
                    .find(|p| p.id == spec.parameter && !p.flags.read_only)?;
                let current = *self.plugin_parameter_values.get(&p.index)?;
                let (active, value, color) = match (&p.kind, spec.choice, spec.value) {
                    _ if spec.cycle.is_some() => spec.cycle_target(&p.kind, current)?,
                    (ParameterKind::Boolean { .. }, None, None) => (
                        current >= 0.5,
                        if current >= 0.5 { 0.0 } else { 1.0 },
                        spec.color,
                    ),
                    (
                        ParameterKind::Float {
                            minimum,
                            maximum,
                            step,
                            ..
                        },
                        None,
                        Some(target),
                    ) if (*minimum..=*maximum).contains(&target) => {
                        // A plugin may round the requested value to its own step.
                        ((current - target).abs() <= step * 0.5, target, spec.color)
                    }
                    (ParameterKind::Enum { choices, .. }, Some(choice), None) => {
                        let valid = |v| choices.iter().any(|c| c.value == v);
                        if !valid(choice) || spec.alternate.is_some_and(|v| !valid(v)) {
                            return None;
                        }
                        let active = current == f64::from(choice);
                        (
                            active,
                            f64::from(if active {
                                spec.alternate.unwrap_or(choice)
                            } else {
                                choice
                            }),
                            spec.color,
                        )
                    }
                    _ => return None,
                };
                Some(Entry {
                    slot: index as u8 + 1,
                    control: control.label.clone(),
                    action: spec.label.clone(),
                    active,
                    color,
                    state: match &p.kind {
                        ParameterKind::Float { .. } => {
                            let mut target =
                                crate::little_parameter_display(p, value, schema.display_decimals);
                            if let Some(page) = ui.page(&p.page) {
                                page.format_value(p, value, &mut target);
                            }
                            target
                        }
                        ParameterKind::Enum { choices, .. }
                            if spec.alternate.is_some() || spec.cycle.is_some() =>
                        {
                            choices
                                .iter()
                                .find(|c| f64::from(c.value) == current)?
                                .name
                                .clone()
                        }
                        ParameterKind::Enum { .. } => if active { "SET" } else { "" }.into(),
                        _ => if active { "ON" } else { "OFF" }.into(),
                    },
                    edit: ActionEdit {
                        index: p.index,
                        value,
                    },
                })
            })
            .collect();
        (!entries.is_empty()).then_some(ActionGuide { entries, title })
    }
}

impl ActionGuide {
    pub fn lights(&self) -> ActionLights {
        let mut masks = ActionLights::default();
        for item in &self.entries {
            let bit = 1 << (item.slot - 1);
            masks.enabled |= bit;
            masks.colors[usize::from(item.slot - 1)] = item.color;
            if item.active {
                masks.active |= bit;
            }
        }
        masks
    }
    pub fn edit(&self, slot: u8) -> Option<ActionEdit> {
        self.entries
            .iter()
            .find(|item| item.slot == slot)
            .map(|item| item.edit)
    }
    pub fn select(&self, slot: u8, delta: i32) -> u8 {
        let index = self
            .entries
            .iter()
            .position(|item| item.slot == slot)
            .unwrap_or(0);
        self.entries
            [(index as i64 + i64::from(delta)).rem_euclid(self.entries.len() as i64) as usize]
            .slot
    }
    pub fn screen(&self, viewport: Viewport, slot: u8) -> SmallScreen {
        let selected = self
            .entries
            .iter()
            .position(|item| item.slot == slot)
            .unwrap_or(0);
        viewport
            .list(self.title, selected, self.entries.len(), |i| {
                let entry = &self.entries[i];
                Row::new(format!("{} {}", entry.control, entry.action))
                    .value(&entry.state)
                    .active(entry.active)
            })
            .expect("Action guides contain at least one entry")
    }
}
