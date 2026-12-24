//! Sections bind existing parameters. Diagrams are normalized visual guides.
use super::{Position, Widget};
use rackforge_plugin_api::{ParameterDescriptor, ParameterKind};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Section {
    pub title: String,
    pub diagram: Diagram,
    pub controls: Vec<Binding>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub parameter: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Diagram {
    Oscillator,
    LowPass,
    Adsr,
    Modulation,
    Stereo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Panel {
    pub(super) title: String,
    pub(super) diagram: Diagram,
    pub(super) levels: Vec<Position>,
    pub(super) steps: Vec<usize>,
    pub index: usize,
    pub count: usize,
}

pub(super) fn validate(sections: &[Section]) -> Result<(), String> {
    let clean = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
    if !(2..=12).contains(&sections.len()) {
        return Err("Expected 2 to 12 instrument sections".into());
    }
    for section in sections {
        let minimum = match section.diagram {
            Diagram::Adsr => 4,
            Diagram::Oscillator => 3,
            Diagram::Stereo => 1,
            _ => 2,
        };
        let mut seen = std::collections::BTreeSet::new();
        if !(minimum..=6).contains(&section.controls.len())
            || !clean(&section.title)
            || section.title.len() > 16
            || section.controls.iter().any(|c| {
                !clean(&c.label)
                    || c.label.len() > 8
                    || !clean(&c.parameter)
                    || c.parameter.len() > 96
                    || !seen.insert(&c.parameter)
            })
        {
            return Err("Invalid instrument section or control binding".into());
        }
    }
    Ok(())
}

pub(super) fn position(p: &ParameterDescriptor, value: f64) -> Option<Position> {
    if let ParameterKind::Enum { choices, .. } = &p.kind {
        let i = choices.iter().position(|c| f64::from(c.value) == value)?;
        return Some(Position::from_fraction(
            i as f64 / choices.len().saturating_sub(1).max(1) as f64,
        ));
    }
    match super::controls::parameter_widget(p, value) {
        Widget::Knob { position, .. } | Widget::Fader { position, .. } => Some(position),
        Widget::Toggle { on } => Some(Position::from_fraction(f64::from(on))),
        _ => None,
    }
}
