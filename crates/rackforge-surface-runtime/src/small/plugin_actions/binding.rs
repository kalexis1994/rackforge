//! The controller assigns a stable slot. A confirmed instrument choice may
//! change its label, parameter and lamp together without changing that slot.
use super::{ActionTarget, Menu, ParameterKind};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Debug, Deserialize)]
pub(in crate::small) struct ActionSpec {
    pub(super) id: String,
    #[serde(flatten)]
    binding: Binding,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Binding {
    Fixed(ActionTarget),
    Contextual(Selector),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selector {
    selector: String,
    cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    choice: u32,
    target: ActionTarget,
}

impl ActionSpec {
    pub(super) fn target(&self, menu: &Menu) -> Option<&ActionTarget> {
        match &self.binding {
            Binding::Fixed(target) => Some(target),
            Binding::Contextual(selector) => {
                let parameter = menu
                    .plugin_parameter_schema
                    .as_ref()?
                    .parameters
                    .iter()
                    .find(|p| p.id == selector.selector)?;
                let ParameterKind::Enum { choices, .. } = &parameter.kind else {
                    return None;
                };
                let current = *menu.plugin_parameter_values.get(&parameter.index)?;
                let choice = choices.iter().find(|c| f64::from(c.value) == current)?;
                selector
                    .cases
                    .iter()
                    .find(|case| case.choice == choice.value)
                    .map(|case| &case.target)
            }
        }
    }
}

fn valid_text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 96 && !value.chars().any(char::is_control)
}

fn valid_target(action: &ActionTarget) -> bool {
    valid_text(&action.parameter)
        && valid_text(&action.label)
        && action.label.len() <= 32
        && action.valid_cycle()
        && (action.capture.is_empty()
            || (action.choice.is_some()
                && action.capture.len() <= 16
                && action.capture.iter().enumerate().all(|(i, id)| {
                    valid_text(id) && id != &action.parameter && !action.capture[..i].contains(id)
                })))
        && (!action.momentary
            || (action.choice.is_none() && action.cycle.is_none() && action.value.is_none()))
        && action
            .value
            .is_none_or(|v| v.is_finite() && action.choice.is_none())
        && action
            .alternate
            .is_none_or(|v| action.choice.is_some_and(|on| on != v))
}

pub(in crate::small) fn validate(actions: &[ActionSpec]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    if actions.len() > 32
        || !actions.iter().all(|action| {
            valid_text(&action.id)
                && ids.insert(&action.id)
                && match &action.binding {
                    Binding::Fixed(target) => valid_target(target),
                    Binding::Contextual(selector) => {
                        let mut choices = BTreeSet::new();
                        valid_text(&selector.selector)
                            && (1..=16).contains(&selector.cases.len())
                            && selector.cases.iter().all(|case| {
                                choices.insert(case.choice)
                                    && !case.target.momentary
                                    && valid_target(&case.target)
                            })
                    }
                }
        })
    {
        return Err("Invalid or duplicate plugin action".into());
    }
    Ok(())
}
