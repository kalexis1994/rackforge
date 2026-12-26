use super::{
    Composer, Field, Generator,
    harmony::{DIRECTIONS, RATES},
};
use rackforge_performance_api::{PATTERN_SWING_MAX, PATTERN_SWING_STRAIGHT};

impl Generator {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Chord => "CHORD",
            Self::Arpeggio => "ARP",
            Self::Euclidean => "EUCLID",
            Self::Swing => "SWING",
        }
    }

    pub(super) fn fields(self) -> &'static [Field] {
        use Field::*;
        match self {
            Self::Chord => &[Quality, Root, Inversion, Duration, Velocity],
            Self::Arpeggio => &[
                Direction, Rate, Gate, Root, Quality, Octaves, Length, Velocity,
            ],
            Self::Euclidean => &[Pulses, Length, Rotation, Note, Velocity],
            Self::Swing => &[Swing],
        }
    }
}

impl Field {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Quality => "TYPE",
            Self::Root => "ROOT",
            Self::Inversion => "INV",
            Self::Direction => "ORDER",
            Self::Gate => "GATE",
            Self::Rate => "RATE",
            Self::Velocity => "VEL",
            Self::Octaves => "OCT",
            Self::Pulses => "HITS",
            Self::Length => "STEPS",
            Self::Rotation => "SHIFT",
            Self::Note => "NOTE",
            Self::Swing => "AMOUNT",
            Self::Duration => "LENGTH",
        }
    }
}

impl Composer {
    pub(super) fn value(&self, field: Field) -> String {
        match field {
            Field::Root | Field::Quality | Field::Inversion => self.harmony.label(field),
            Field::Duration => format!("{} ST", self.duration),
            Field::Direction => DIRECTIONS[self.direction].into(),
            Field::Rate => RATES[self.rate].0.into(),
            Field::Gate => format!("{}%", self.gate),
            Field::Velocity => self.velocity.to_string(),
            Field::Octaves => self.octaves.to_string(),
            Field::Pulses => self.pulses.to_string(),
            Field::Length => self.length.to_string(),
            Field::Rotation => self.rotation.to_string(),
            Field::Note => crate::midi_note_name(self.note),
            Field::Swing => format!("{}%", self.swing),
        }
    }

    pub(super) fn adjust(&mut self, delta: i8) {
        let field = self.kind.fields()[self.focus];
        let shift = |value: u8, min, max| value.saturating_add_signed(delta).clamp(min, max);
        match field {
            Field::Root | Field::Quality | Field::Inversion => self.harmony.adjust(field, delta),
            Field::Direction => {
                crate::move_wrapped(&mut self.direction, DIRECTIONS.len(), delta.into())
            }
            Field::Rate => crate::move_wrapped(&mut self.rate, RATES.len(), delta.into()),
            Field::Duration => self.duration = shift(self.duration, 1, self.max_steps()),
            Field::Octaves => self.octaves = shift(self.octaves, 1, 3),
            Field::Gate => self.gate = self.gate.saturating_add_signed(delta * 5).clamp(5, 100),
            Field::Velocity => self.velocity = shift(self.velocity, 1, 127),
            Field::Length => self.length = shift(self.length, 1, self.max_steps()),
            Field::Pulses => self.pulses = shift(self.pulses, 1, self.length),
            Field::Rotation => {
                self.rotation = (i16::from(self.rotation) + i16::from(delta))
                    .rem_euclid(self.length.into()) as u8
            }
            Field::Note => self.note = shift(self.note, 0, 127),
            Field::Swing => {
                self.swing = shift(self.swing, PATTERN_SWING_STRAIGHT, PATTERN_SWING_MAX)
            }
        }
        self.length = self.length.min(self.max_steps());
        self.pulses = self.pulses.min(self.length);
        self.rotation %= self.length;
    }
}
