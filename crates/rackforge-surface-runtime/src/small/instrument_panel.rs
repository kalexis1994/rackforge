//! Sections bind existing parameters. Diagrams are normalized visual guides.
pub(super) mod fm;
use super::{Position, Widget};
use rackforge_plugin_api::{ParameterDescriptor, ParameterKind};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Section {
    pub title: String,
    pub when: Option<super::plugin_interface::ChoiceCondition>,
    pub short_title: Option<String>,
    pub diagram: Diagram,
    pub fm: Option<fm::Spec>,
    #[serde(default)]
    pub illustration_rows: Vec<super::plugin_interface::IllustrationRow>,
    #[serde(default)]
    pub rotary_controls: bool,
    pub controls: Vec<Binding>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub parameter: String,
    pub label: String,
    #[serde(default)]
    pub choice_labels: Vec<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Diagram {
    GrandPiano,
    PianoAction,
    PianoStrings,
    Dampers,
    Microphones,
    AcousticRoom,
    KeyAttack,
    MechanicalNoise,
    TinePiano,
    Hammer,
    Tonebar,
    Pickup,
    StereoPulse,
    ReedPiano,
    Tremolo,
    Crossfade,
    Fm,
    Illustrated,
    Bellows,
    Analog,
    OscillatorMixer,
    WaveSelector,
    Ads,
    WaveBank,
    WaveLfo,
    Oscillator,
    LowPass,
    Adsr,
    Modulation,
    Stereo,
    Drawbars,
    Rockers,
    Scanner,
    Rotor,
    Dials,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Panel {
    pub(super) title: String,
    pub(super) short_title: Option<String>,
    pub(super) diagram: Diagram,
    pub(super) fm: Option<fm::State>,
    pub(super) rotary_controls: bool,
    pub(super) levels: Vec<Position>,
    pub(super) steps: Vec<usize>,
    pub index: usize,
    pub count: usize,
}

impl Diagram {
    pub(super) fn is_acoustic_panel(self) -> bool {
        matches!(
            self,
            Self::GrandPiano
                | Self::PianoAction
                | Self::PianoStrings
                | Self::Dampers
                | Self::Microphones
                | Self::AcousticRoom
                | Self::KeyAttack
                | Self::MechanicalNoise
        )
    }
}

impl Section {
    pub(super) fn uses_rotary_controls(&self) -> bool {
        self.rotary_controls
            || matches!(
                self.diagram,
                Diagram::WaveBank
                    | Diagram::WaveLfo
                    | Diagram::Analog
                    | Diagram::WaveSelector
                    | Diagram::Ads
            )
    }
}

pub(super) fn validate(sections: &[Section]) -> Result<(), String> {
    let clean = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
    if !(2..=12).contains(&sections.len()) {
        return Err("Expected 2 to 12 instrument sections".into());
    }
    for section in sections {
        match (&section.diagram, &section.fm) {
            (Diagram::Fm, Some(spec)) if spec.valid() => {}
            (Diagram::Fm, _) | (_, Some(_)) => return Err("Invalid FM routing".into()),
            _ => {}
        }
        if section.diagram == Diagram::OscillatorMixer {
            let rows = &section.illustration_rows;
            if rows.len() != 3
                || !super::plugin_interface::valid_rows(rows)
                || rows
                    .iter()
                    .zip(section.controls.iter().step_by(2))
                    .any(|(row, switch)| row.enabled_by.as_ref() != Some(&switch.parameter))
            {
                return Err("Mixer rows require three matching switches".into());
            }
        } else if !section.illustration_rows.is_empty() {
            return Err("Unexpected mixer rows".into());
        }
        let range = match section.diagram {
            Diagram::GrandPiano
            | Diagram::PianoAction
            | Diagram::Dampers
            | Diagram::AcousticRoom
            | Diagram::MechanicalNoise
            | Diagram::Hammer
            | Diagram::StereoPulse
            | Diagram::ReedPiano => 3..=3,
            Diagram::PianoStrings => 3..=4,
            Diagram::Microphones => 4..=4,
            Diagram::KeyAttack => 2..=2,
            Diagram::TinePiano => 3..=4,
            Diagram::Tonebar | Diagram::Pickup => 4..=4,
            Diagram::Tremolo | Diagram::Crossfade => 1..=1,
            Diagram::OscillatorMixer => 6..=6,
            Diagram::WaveSelector | Diagram::Ads => 3..=4,
            Diagram::Fm => 6..=6,
            Diagram::WaveBank => 4..=5,
            Diagram::WaveLfo => 4..=4,
            Diagram::Scanner | Diagram::Illustrated | Diagram::Bellows => 3..=3,
            Diagram::Drawbars | Diagram::Rockers | Diagram::Rotor | Diagram::Dials => 2..=4,
            Diagram::Adsr => 4..=6,
            Diagram::Oscillator => 3..=6,
            Diagram::Stereo => 1..=6,
            _ => 2..=6,
        };
        let mut seen = std::collections::BTreeSet::new();
        if (section.rotary_controls
            && !matches!(
                section.diagram,
                Diagram::Adsr
                    | Diagram::LowPass
                    | Diagram::Oscillator
                    | Diagram::Modulation
                    | Diagram::Stereo
            ))
            || !range.contains(&section.controls.len())
            || section.controls.iter().enumerate().any(|(index, binding)| {
                binding.optional && (index < *range.start() || index + 1 != section.controls.len())
            })
            || section.when.as_ref().is_some_and(|condition| {
                !clean(&condition.parameter) || condition.parameter.len() > 96
            })
            || !clean(&section.title)
            || section.title.len() > 16
            || section
                .short_title
                .as_ref()
                .is_some_and(|title| !clean(title) || title.len() > 8)
            || section.controls.iter().any(|c| {
                !clean(&c.label)
                    || c.label.len() > 8
                    || c.choice_labels.len() > 32
                    || c.choice_labels
                        .iter()
                        .any(|label| !clean(label) || label.len() > 8)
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
