use super::{
    Composer, Generator, STEP,
    harmony::{self, RATES},
};
use rackforge_performance_api::{MAX_PATTERN_NOTES, PatternDefinition, PatternNoteSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Rest,
    New(u8),
    Occupied(u8),
}

impl Hit {
    pub(crate) fn key(self) -> Option<u8> {
        match self {
            Self::New(key) | Self::Occupied(key) => Some(key),
            Self::Rest => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Diagram {
    Keys(Vec<Hit>),
    Phrase(Vec<Hit>, u8),
    Rhythm(Vec<Hit>),
    Swing(u8),
}

pub(super) struct Plan {
    pub diagram: Diagram,
    pub notes: Vec<PatternNoteSpec>,
    pub skipped: usize,
    pub error: Option<&'static str>,
}

/// The integer accumulator places exactly k events across n steps. Positive
/// rotations move the first hit clockwise from the top of the wheel.
fn pulse(index: u8, length: u8, pulses: u8, rotation: u8) -> bool {
    let phase = u16::from((index + length - rotation) % length);
    phase * u16::from(pulses) % u16::from(length) < u16::from(pulses)
}

impl Composer {
    pub(super) fn plan(&self, pattern: &PatternDefinition) -> Plan {
        let mut notes = Vec::new();
        let mut skipped = 0;
        let mut error = None;
        let mut place = |key: u8, offset: u32, duration: u32| {
            if key > 127 {
                error = Some("MIDI RANGE");
                return Hit::Rest;
            }
            let tick = self.start + offset;
            let end = (tick + duration).min(pattern.length_ticks);
            // Keep any authored notes, including off-grid starts, entirely intact.
            if pattern.notes.iter().any(|n| {
                n.channel == self.channel
                    && n.key == key
                    && n.tick < end
                    && n.tick.saturating_add(n.duration_ticks) > tick
            }) {
                skipped += 1;
                return Hit::Occupied(key);
            }
            notes.push(PatternNoteSpec {
                key,
                tick,
                channel: self.channel,
                duration_ticks: end - tick,
                velocity: self.velocity,
                probability: 100,
                condition: Default::default(),
                locks: vec![],
            });
            Hit::New(key)
        };
        let diagram = match self.kind {
            Generator::Chord => Diagram::Keys(
                self.harmony
                    .notes()
                    .into_iter()
                    .map(|key| place(key, 0, u32::from(self.duration) * STEP))
                    .collect(),
            ),
            Generator::Arpeggio => {
                let interval = RATES[self.rate].1;
                let duration = interval * u32::from(self.gate) / 100;
                let keys = harmony::arpeggio(
                    &self.harmony,
                    self.octaves,
                    self.direction,
                    self.length.into(),
                );
                Diagram::Phrase(
                    keys.into_iter()
                        .enumerate()
                        .map(|(i, key)| place(key, i as u32 * interval, duration))
                        .collect(),
                    self.gate,
                )
            }
            Generator::Euclidean => Diagram::Rhythm(
                (0..self.length)
                    .map(|index| {
                        if pulse(index, self.length, self.pulses, self.rotation) {
                            place(self.note, u32::from(index) * STEP, STEP / 2)
                        } else {
                            Hit::Rest
                        }
                    })
                    .collect(),
            ),
            Generator::Swing => Diagram::Swing(self.swing),
        };
        if pattern.notes.len() + notes.len() > MAX_PATTERN_NOTES {
            error = Some("NOTE LIMIT");
        }
        if self.kind != Generator::Swing && notes.is_empty() && error.is_none() {
            error = Some("OCCUPIED");
        }
        Plan {
            diagram,
            notes,
            skipped,
            error,
        }
    }
}
