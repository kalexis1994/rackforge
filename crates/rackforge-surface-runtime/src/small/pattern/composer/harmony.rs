//! Pitch sets in semitones. Inversion raises the lowest voices one octave.
use super::{Field, STEP};

struct Chord {
    name: &'static str,
    intervals: &'static [u8],
}

const CHORDS: &[Chord] = &[
    Chord {
        name: "MAJ",
        intervals: &[0, 4, 7],
    },
    Chord {
        name: "MIN",
        intervals: &[0, 3, 7],
    },
    Chord {
        name: "MAJ7",
        intervals: &[0, 4, 7, 11],
    },
    Chord {
        name: "MIN7",
        intervals: &[0, 3, 7, 10],
    },
    Chord {
        name: "DOM7",
        intervals: &[0, 4, 7, 10],
    },
    Chord {
        name: "SUS2",
        intervals: &[0, 2, 7],
    },
    Chord {
        name: "SUS4",
        intervals: &[0, 5, 7],
    },
    Chord {
        name: "DIM",
        intervals: &[0, 3, 6],
    },
    Chord {
        name: "AUG",
        intervals: &[0, 4, 8],
    },
    Chord {
        name: "ADD9",
        intervals: &[0, 4, 7, 14],
    },
];

pub(super) struct Harmony {
    root: u8,
    quality: usize,
    inversion: usize,
    step_intervals: Vec<u8>,
}

impl Harmony {
    pub fn new(root: u8) -> Self {
        Self {
            root,
            quality: 3,
            inversion: 0,
            step_intervals: Vec::new(),
        }
    }

    /// Only simultaneous notes on the same MIDI channel form a source chord.
    pub fn use_step_chord(&mut self, mut pitches: Vec<u8>) {
        pitches.sort_unstable();
        pitches.dedup();
        if pitches.len() >= 2 {
            self.root = pitches[0];
            self.step_intervals = pitches.into_iter().map(|n| n - self.root).collect();
            self.quality = CHORDS.len();
        }
    }

    fn intervals(&self) -> &[u8] {
        CHORDS
            .get(self.quality)
            .map_or(&self.step_intervals, |chord| chord.intervals)
    }

    pub fn adjust(&mut self, field: Field, delta: i8) {
        match field {
            Field::Root => self.root = self.root.saturating_add_signed(delta).min(127),
            Field::Quality => {
                crate::move_wrapped(
                    &mut self.quality,
                    CHORDS.len() + usize::from(!self.step_intervals.is_empty()),
                    delta.into(),
                );
                self.inversion = self.inversion.min(self.intervals().len() - 1);
            }
            Field::Inversion => {
                let count = self.intervals().len();
                crate::move_wrapped(&mut self.inversion, count, delta.into());
            }
            _ => unreachable!("Unrelated harmony field"),
        }
    }

    pub fn label(&self, field: Field) -> String {
        match field {
            Field::Root => crate::midi_note_name(self.root),
            Field::Quality => CHORDS
                .get(self.quality)
                .map_or("STEP", |chord| chord.name)
                .into(),
            Field::Inversion => self.inversion.to_string(),
            _ => unreachable!("Unrelated harmony field"),
        }
    }

    pub fn notes(&self) -> Vec<u8> {
        let intervals = self.intervals();
        let bass = intervals[self.inversion];
        let mut notes: Vec<_> = intervals
            .iter()
            .map(|&interval| {
                let octaves = bass.saturating_sub(interval).div_ceil(12);
                self.root
                    .saturating_add(interval)
                    .saturating_add(octaves * 12)
            })
            .collect();
        notes.sort_unstable();
        notes
    }
}

pub(super) const DIRECTIONS: [&str; 4] = ["UP", "DOWN", "UP-DN", "DN-UP"];
pub(super) const RATES: [(&str, u32); 5] = [
    ("1/8", 2 * STEP),
    ("1/8T", 4 * STEP / 3),
    ("1/16", STEP),
    ("1/16T", 2 * STEP / 3),
    ("1/32", STEP / 2),
];

/// A reflected walk visits each turning point once per cycle.
pub(super) fn arpeggio(harmony: &Harmony, octaves: u8, direction: usize, count: usize) -> Vec<u8> {
    let chord = harmony.notes();
    let mut keys: Vec<_> = (0..octaves)
        .flat_map(|octave| chord.iter().map(move |key| key.saturating_add(octave * 12)))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    if direction % 2 == 1 {
        keys.reverse();
    }
    if direction >= 2 {
        let descending: Vec<_> = keys[1..keys.len() - 1].iter().rev().copied().collect();
        keys.extend(descending);
    }
    keys.into_iter().cycle().take(count).collect()
}
