//! Match complete groups by identifier and unit. Labels are for display only.
//! The picture is a schematic. No DSP code or plugin payload is needed.
use super::Position;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Saw,
    Square,
    Triangle,
}

impl Waveform {
    pub(super) fn choice<'a>(
        id: &str,
        names: impl Iterator<Item = &'a str>,
        selected: usize,
    ) -> Option<Self> {
        if !matches!(id.rsplit('.').next()?, "wave" | "waveform" | "shape") {
            return None;
        }
        let mut shape = None;
        for (index, name) in names.enumerate() {
            let wave = match name.trim().to_ascii_lowercase().as_str() {
                "sine" | "sin" => Self::Sine,
                "saw" | "sawtooth" => Self::Saw,
                "square" => Self::Square,
                "triangle" | "tri" => Self::Triangle,
                _ => return None,
            };
            if index == selected {
                shape = Some(wave);
            }
        }
        shape
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
}

impl Stage {
    fn identify(id: &str) -> Option<(&str, Self)> {
        let (prefix, field) = id.rsplit_once('.').unwrap_or(("", id));
        let stage = match field {
            "attack" => Self::Attack,
            "decay" => Self::Decay,
            "sustain" => Self::Sustain,
            "release" => Self::Release,
            _ => return None,
        };
        Some((prefix, stage))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub attack_ms: Option<u32>,
    pub decay_ms: Option<u32>,
    pub sustain: Option<Position>,
    pub release_ms: Option<u32>,
    pub focus: Stage,
}

/// A missing value is an inherited stage. A missing field or an incompatible
/// unit instead disqualifies the whole group from the specialized view.
pub(super) struct Reading<'a> {
    pub value: Option<f64>,
    pub unit: &'a str,
}

impl Reading<'_> {
    fn milliseconds(&self) -> Option<Option<u32>> {
        let scale = match self.unit {
            "s" => 1000.0,
            "ms" => 1.0,
            _ => return None,
        };
        match self.value {
            None => Some(None),
            Some(v) if (0.0..=u32::MAX as f64 / scale).contains(&v) => {
                Some(Some((v * scale).round() as u32))
            }
            _ => None,
        }
    }
    fn level(&self) -> Option<Option<Position>> {
        let scale = match self.unit {
            "" | "x" => 1.0,
            "%" => 100.0,
            _ => return None,
        };
        match self.value {
            None => Some(None),
            Some(v) if (0.0..=scale).contains(&v) => Some(Some(Position::from_fraction(v / scale))),
            _ => None,
        }
    }
}

impl Envelope {
    pub(super) fn resolve<'a, T: 'a>(
        selected: &str,
        fields: impl Iterator<Item = &'a T>,
        id: impl Fn(&T) -> &str,
        read: impl Fn(&'a T) -> Option<Reading<'a>>,
    ) -> Option<Self> {
        let (group, focus) = Stage::identify(selected)?;
        let mut readings = [None, None, None, None];
        for field in fields {
            let Some((prefix, stage)) = Stage::identify(id(field)) else {
                continue;
            };
            if prefix == group {
                let slot = &mut readings[stage as usize];
                if slot.is_some() {
                    return None;
                }
                *slot = Some(read(field)?);
            }
        }
        let [attack, decay, sustain, release] = readings;
        Some(Self {
            attack_ms: attack?.milliseconds()?,
            decay_ms: decay?.milliseconds()?,
            sustain: sustain?.level()?,
            release_ms: release?.milliseconds()?,
            focus,
        })
    }
}
