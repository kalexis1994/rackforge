//! Resolve the intersection of the instrument's public actions and a physical layout.
use super::{PluginInterface, Row, SmallScreen, Viewport};
use crate::{Menu, ParameterKind};
use rackforge_controller_api::small::{ActionColor, ActionLayout, ActionLights};
use serde::Deserialize;
use std::collections::BTreeSet;
mod binding;
pub(super) use binding::{ActionSpec, validate};
mod capture;
mod numeric;
use numeric::ValueStep;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionTarget {
    label: String,
    parameter: String,
    #[serde(default)]
    color: ActionColor,
    choice: Option<u32>,
    alternate: Option<u32>,
    /// An absolute target in the parameter's native units.
    value: Option<f64>,
    off_value: Option<f64>,
    #[serde(default)]
    momentary: bool,
    cycle: Option<Cycle>,
    #[serde(default)]
    capture: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Cycle {
    Choices(Vec<ChoiceStep>),
    Values(Vec<ValueStep>),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceStep {
    choice: u32,
    color: Option<ActionColor>,
}

impl ActionTarget {
    fn valid_cycle(&self) -> bool {
        let Some(cycle) = &self.cycle else {
            return self
                .off_value
                .is_none_or(|off| off.is_finite() && self.value.is_some_and(|on| on != off));
        };
        if self.choice.is_some()
            || self.alternate.is_some()
            || self.value.is_some()
            || self.off_value.is_some()
        {
            return false;
        }
        match cycle {
            Cycle::Choices(steps) => {
                let mut seen = BTreeSet::new();
                (2..=32).contains(&steps.len()) && steps.iter().all(|step| seen.insert(step.choice))
            }
            Cycle::Values(steps) => numeric::valid_steps(steps),
        }
    }

    fn resolve(&self, kind: &ParameterKind, current: f64) -> Option<(bool, f64, ActionColor)> {
        if !current.is_finite() {
            return None;
        }
        if let Some(cycle) = &self.cycle {
            return match cycle {
                Cycle::Choices(steps) => self.choice_cycle(kind, current, steps),
                Cycle::Values(steps) => numeric::cycle(kind, current, steps, self.color),
            };
        }
        Some(match (kind, self.choice, self.value) {
            (ParameterKind::Boolean { .. }, None, None) => (
                current >= 0.5,
                if current >= 0.5 { 0.0 } else { 1.0 },
                self.color,
            ),
            (_, None, Some(target)) => {
                numeric::target(kind, current, target, self.off_value, self.color)?
            }
            (ParameterKind::Enum { choices, .. }, Some(choice), None) => {
                let valid = |v| choices.iter().any(|c| c.value == v);
                if !valid(choice) || self.alternate.is_some_and(|v| !valid(v)) {
                    return None;
                }
                let active = current == f64::from(choice);
                (
                    active,
                    f64::from(if active {
                        self.alternate.unwrap_or(choice)
                    } else {
                        choice
                    }),
                    self.color,
                )
            }
            _ => return None,
        })
    }

    /// Resolve against the confirmed value so a program change or another
    /// controller can move the cycle without a local cursor getting stale.
    fn choice_cycle(
        &self,
        kind: &ParameterKind,
        current: f64,
        steps: &[ChoiceStep],
    ) -> Option<(bool, f64, ActionColor)> {
        let ParameterKind::Enum { choices, default } = kind else {
            return None;
        };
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
    momentary: bool,
    color: ActionColor,
    state: String,
    edit: ActionEdit,
    capture: Vec<capture::Stop>,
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
        self.plugin_actions_for_bank(instance, ui, layout, alternate, false)
    }

    pub fn plugin_actions_for_bank(
        &self,
        instance: &str,
        ui: &PluginInterface,
        layout: &ActionLayout,
        alternate: bool,
        second: bool,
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
        let bank = layout.second_bank.get(&self.active_plugin_id);
        let title = if bank.is_some() {
            if second { "Bank 2" } else { "Bank 1" }
        } else {
            title
        };
        let entries: Vec<_> = layout
            .controls
            .iter()
            .take(32)
            .enumerate()
            .filter_map(|(index, control)| {
                let spec = if second && let Some(id) = bank.and_then(|ids| ids.get(index)) {
                    ui.actions.iter().find(|a| &a.id == id)?
                } else {
                    match assignments {
                        Some(ids) => {
                            let id = ids.get(index)?;
                            ui.actions.iter().find(|a| &a.id == id)?
                        }
                        None if layout
                            .live
                            .as_ref()
                            .is_some_and(|live| live.transport.contains_key(&control.input)) =>
                        {
                            return None;
                        }
                        None => ui.actions.get(index)?,
                    }
                };
                let spec = spec.target(self)?;
                let p = schema
                    .parameters
                    .iter()
                    .find(|p| p.id == spec.parameter && !p.flags.read_only)?;
                let current = *self.plugin_parameter_values.get(&p.index)?;
                if spec.momentary
                    && (!control.reports_hold || !matches!(p.kind, ParameterKind::Boolean { .. }))
                {
                    return None;
                }
                let (active, value, color) = spec.resolve(&p.kind, current)?;
                let mut capture = Vec::new();
                if !spec.capture.is_empty() && spec.choice.map(f64::from) == Some(value) {
                    for id in &spec.capture {
                        let parameter = schema
                            .parameters
                            .iter()
                            .find(|p| p.id == *id && !p.flags.read_only)?;
                        capture.push(capture::Stop::new(parameter.index, &parameter.kind)?);
                    }
                }
                Some(Entry {
                    capture,
                    slot: index as u8 + 1,
                    control: control.label.clone(),
                    action: spec.label.clone(),
                    active,
                    momentary: spec.momentary,
                    color,
                    state: match &p.kind {
                        ParameterKind::Float { .. } | ParameterKind::Integer { .. } => {
                            let displayed = if spec.cycle.is_some() || spec.off_value.is_some() {
                                current
                            } else {
                                value
                            };
                            let mut target = crate::little_parameter_display(
                                p,
                                displayed,
                                schema.display_decimals,
                            );
                            if let Some(page) = ui.page(&p.page) {
                                page.format_value(p, displayed, &mut target);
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
                        _ if spec.momentary => if active { "ON" } else { "HOLD" }.into(),
                        _ => if active { "ON" } else { "OFF" }.into(),
                    },
                    edit: ActionEdit {
                        index: p.index,
                        value: if spec.momentary { 1. } else { value },
                    },
                })
            })
            .collect();
        (!entries.is_empty()).then_some(ActionGuide { entries, title })
    }
}

impl ActionGuide {
    pub fn is_momentary(&self, slot: u8) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.slot == slot && entry.momentary)
    }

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
        self.list_screen(viewport, slot, 0)
    }

    /// The help overlay lasts only while the hardware guide button is held.
    pub fn help_screen(&self, viewport: Viewport, slot: u8, notes: u32) -> SmallScreen {
        use super::SoftKey;
        let mut screen = self.list_screen(viewport, slot, notes);
        screen.keys = [
            SoftKey::Unavailable,
            SoftKey::Up,
            SoftKey::Down,
            SoftKey::Unavailable,
        ];
        screen
    }

    fn list_screen(&self, viewport: Viewport, slot: u8, notes: u32) -> SmallScreen {
        let selected = self
            .entries
            .iter()
            .position(|item| item.slot == slot)
            .unwrap_or(0);
        viewport
            .list(self.title, selected, self.entries.len(), |i| {
                let entry = &self.entries[i];
                if notes & (1 << (entry.slot - 1)) != 0 {
                    return Row::new(format!("{} Note", entry.control));
                }
                Row::new(format!("{} {}", entry.control, entry.action))
                    .value(&entry.state)
                    .active(entry.active)
            })
            .expect("Action guides contain at least one entry")
    }
}
