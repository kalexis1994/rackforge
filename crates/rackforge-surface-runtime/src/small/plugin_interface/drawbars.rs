//! A registration is useful only when every stop is present in host order.
use super::{ControlSpec, ParameterDescriptor, ParameterKind, PluginPage, valid};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stop {
    bank: String,
    cap: Cap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cap {
    Brown,
    White,
    Black,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DrawbarDirection {
    #[default]
    Down,
    Up,
}

#[derive(Debug)]
pub(super) struct Bank {
    title: String,
    stops: Vec<(String, Cap)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drawbars {
    pub direction: DrawbarDirection,
    pub stops: Vec<(u8, Cap)>,
    pub focus: usize,
}

pub(super) fn banks(controls: &[ControlSpec]) -> Result<Vec<Bank>, String> {
    let mut banks = Vec::<Bank>::new();
    for hint in controls {
        let Some(Stop { bank: title, cap }) = &hint.drawbar else {
            continue;
        };
        if !valid(title)
            || hint.widget.is_some()
            || hint.format.is_some()
            || hint.decimals.is_some()
            || !hint.frames.is_empty()
        {
            return Err("Invalid SMALL drawbar".into());
        }
        let stop = (hint.parameter.clone(), *cap);
        if let Some(bank) = banks.iter_mut().find(|bank| &bank.title == title) {
            bank.stops.push(stop);
        } else {
            banks.push(Bank {
                title: title.clone(),
                stops: vec![stop],
            });
        }
    }
    if banks
        .iter()
        .any(|bank| !(2..=9).contains(&bank.stops.len()))
    {
        return Err("A SMALL drawbar bank needs two to nine stops".into());
    }
    Ok(banks)
}

impl PluginPage {
    pub fn first_stop(&self, bank: &str) -> Option<&str> {
        let bank = self
            .drawbar_banks
            .iter()
            .find(|candidate| candidate.title == bank)?;
        bank.stops.first().map(|(id, _)| id.as_str())
    }

    pub fn drawbars(
        &self,
        parameters: &[&ParameterDescriptor],
        selected: usize,
        value: impl Fn(&ParameterDescriptor) -> f64,
    ) -> Option<(&str, Drawbars)> {
        let id = &parameters.get(selected)?.id;
        let (bank, focus) = self.drawbar_banks.iter().find_map(|bank| {
            bank.stops
                .iter()
                .position(|(p, _)| p == id)
                .map(|i| (bank, i))
        })?;
        let start = selected.checked_sub(focus)?;
        let parameters = parameters.get(start..start + bank.stops.len())?;
        let mut stops = Vec::with_capacity(parameters.len());
        for (parameter, (expected, cap)) in parameters.iter().zip(&bank.stops) {
            if parameter.id != *expected
                || !matches!(
                    parameter.kind,
                    ParameterKind::Integer {
                        minimum: 0,
                        maximum: 8,
                        step: 1,
                        unit: None,
                        ..
                    }
                )
            {
                return None;
            }
            stops.push((value(parameter).round().clamp(0., 8.) as u8, *cap));
        }
        Some((
            &bank.title,
            Drawbars {
                stops,
                focus,
                direction: self.drawbar_direction,
            },
        ))
    }
}
