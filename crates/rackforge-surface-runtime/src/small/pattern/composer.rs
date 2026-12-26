//! Pattern tools stage changes until Apply. A preview uses the same plan as commit.
mod harmony;
mod plan;
mod settings;
#[cfg(test)]
mod tests;

use super::{PatternEditor, PatternLens, STEP};
use crate::{
    Input, move_wrapped,
    small::{Body, Section, SmallScreen, SoftKey, Viewport},
};
use harmony::{Harmony, RATES};
pub(crate) use plan::{Diagram, Hit};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Generator {
    Chord,
    Arpeggio,
    Euclidean,
    Swing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Quality,
    Root,
    Inversion,
    Duration,
    Direction,
    Rate,
    Gate,
    Octaves,
    Velocity,
    Pulses,
    Length,
    Rotation,
    Note,
    Swing,
}

pub(super) struct Composer {
    kind: Generator,
    focus: usize,
    start: u32,
    remaining: u32,
    channel: u8,
    velocity: u8,
    harmony: Harmony,
    duration: u8,
    direction: usize,
    octaves: u8,
    gate: u8,
    rate: usize,
    length: u8,
    pulses: u8,
    rotation: u8,
    note: u8,
    swing: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositionFrame {
    pub(crate) kind: Generator,
    pub(crate) fields: Vec<(Field, String)>,
    pub(crate) focus: usize,
    pub(crate) diagram: Diagram,
    pub(crate) error: Option<&'static str>,
    pub(crate) skipped: usize,
}

impl CompositionFrame {
    pub(crate) fn description(&self) -> String {
        let (field, value) = &self.fields[self.focus];
        let values = self
            .fields
            .iter()
            .map(|(f, v)| format!("{} {v}", f.label()))
            .collect::<Vec<_>>()
            .join("  ");
        format!(
            "Editing {} {value}  {values}  {} skipped  {}",
            field.label(),
            self.skipped,
            self.error.unwrap_or_default()
        )
    }

    pub(crate) fn value(&self, field: Field) -> &str {
        self.fields
            .iter()
            .find(|(key, _)| *key == field)
            .map_or("", |(_, value)| value)
    }
}

impl Composer {
    fn max_steps(&self) -> u8 {
        let interval = if self.kind == Generator::Arpeggio {
            RATES[self.rate].1
        } else {
            STEP
        };
        self.remaining.div_ceil(interval).min(32) as u8
    }

    pub(super) fn screen(&self, editor: &PatternEditor, viewport: Viewport) -> SmallScreen {
        let plan = self.plan(editor.pattern());
        let mut keys = [
            SoftKey::Apply,
            SoftKey::Previous,
            SoftKey::Next,
            SoftKey::Back,
        ];
        if self.kind == Generator::Swing {
            keys[1] = SoftKey::Decrease;
            keys[2] = SoftKey::Increase;
        }
        if plan.error.is_some() {
            keys[0] = SoftKey::Unavailable;
        }
        let fields = self
            .kind
            .fields()
            .iter()
            .map(|&f| (f, self.value(f)))
            .collect();
        SmallScreen {
            title: self.kind.title().into(),
            section: Section::Play,
            viewport,
            keys,
            stage: None,
            feedback: None,
            body: Body::Composition(CompositionFrame {
                kind: self.kind,
                fields,
                focus: self.focus,
                diagram: plan.diagram,
                error: plan.error,
                skipped: plan.skipped,
            }),
        }
    }
}

impl PatternEditor {
    pub(in crate::small) fn composition_example(kind: Generator) -> Self {
        let mut editor = Self::example();
        editor.draft.step = 0;
        if kind != Generator::Swing {
            editor.draft.pattern.notes.clear();
        }
        editor.open_composer(kind);
        if kind == Generator::Swing {
            editor.composer.as_mut().unwrap().swing = 64;
        }
        editor
    }

    pub(super) fn open_composer(&mut self, kind: Generator) {
        let pattern = self.pattern();
        let note = self.draft.selected().map(|i| &pattern.notes[i]);
        let root = note.map_or(pattern.root_key, |n| n.key);
        let start = note.map_or(self.draft.step as u32 * STEP, |n| n.tick);
        let remaining = pattern.length_ticks - start;
        let length = remaining.div_ceil(STEP).min(16) as u8;
        let channel = note.map_or(0, |n| n.channel);
        let mut harmony = Harmony::new(root);
        if kind == Generator::Arpeggio {
            harmony.use_step_chord(
                pattern
                    .notes
                    .iter()
                    .filter(|n| n.channel == channel && n.tick == start)
                    .map(|n| n.key)
                    .collect(),
            );
        }
        self.composer = Some(Composer {
            kind,
            focus: 0,
            start,
            remaining,
            channel,
            velocity: note.map_or(100, |n| n.velocity),
            harmony,
            duration: length.min(4),
            direction: 2,
            octaves: 2,
            gate: 75,
            rate: 2,
            length,
            pulses: length.min(5),
            rotation: 0,
            note: note.map_or(36, |n| n.key),
            swing: pattern.swing_percent,
        });
    }

    pub(super) fn compose(&mut self, input: Input) {
        use Input::*;
        let Some(mut composer) = self.composer.take() else {
            return;
        };
        let single = composer.kind == Generator::Swing;
        match input {
            Button4 => return,
            Button1 => {
                let plan = composer.plan(self.pattern());
                if plan.error.is_none() {
                    let before = self.draft.clone();
                    if single {
                        self.draft.pattern.swing_percent = composer.swing;
                    } else {
                        self.draft.pattern.notes.extend(plan.notes);
                        self.lens = if composer.kind == Generator::Euclidean {
                            PatternLens::Steps
                        } else {
                            PatternLens::Piano
                        };
                    }
                    self.remember(before);
                    return;
                }
            }
            Button2 | Button3 if single => composer.adjust(if input == Button2 { -1 } else { 1 }),
            Button2 | Button3 | EncoderPress => move_wrapped(
                &mut composer.focus,
                composer.kind.fields().len(),
                if input == Button2 { -1 } else { 1 },
            ),
            EncoderLeft | EncoderRight => {
                composer.adjust(if input == EncoderLeft { -1 } else { 1 })
            }
            _ => {}
        }
        self.composer = Some(composer);
    }
}
