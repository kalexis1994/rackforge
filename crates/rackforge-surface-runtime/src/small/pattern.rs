//! Four lenses over one editable performance-library pattern.
mod automation;
pub(crate) mod composer;
mod example;
mod frame;
#[cfg(test)]
mod tests;
mod tools;
mod workspace;
use super::{Modal, Row, Section, Severity, SmallScreen, SoftKey, Viewport};
use crate::{Input, move_wrapped};
pub(crate) use automation::Curve;
use automation::Target;
pub use frame::PatternFrame;
use rackforge_performance_api::{
    MAX_PATTERN_NOTES, PATTERN_TICKS_PER_BEAT, PatternDefinition, PatternNoteSpec,
};
use rackforge_plugin_api::ParameterSchema;
pub use workspace::PatternWorkspace;

pub(crate) const STEP: u32 = PATTERN_TICKS_PER_BEAT / 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternLens {
    Steps,
    Piano,
    Velocity,
    Automation,
}

impl PatternLens {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Steps => "STEPS",
            Self::Piano => "PIANO",
            Self::Velocity => "VELOCITY",
            Self::Automation => "AUTOMATION",
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Steps => Self::Piano,
            Self::Piano => Self::Velocity,
            Self::Velocity => Self::Automation,
            Self::Automation => Self::Steps,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Pitch,
    Duration,
    Velocity,
    Probability,
    Point,
}

#[derive(Clone)]
struct Draft {
    pattern: PatternDefinition,
    step: usize,
    voice: usize,
}

impl Draft {
    fn count(&self) -> usize {
        self.pattern.length_ticks.div_ceil(STEP) as usize
    }
    fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.pattern
            .notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| ((n.tick / STEP) as usize == self.step).then_some(i))
    }
    fn selected(&self) -> Option<usize> {
        self.indices().nth(self.voice)
    }
}

pub struct PatternEditor {
    draft: Draft,
    previous: Vec<Draft>,
    future: Vec<Draft>,
    lens: PatternLens,
    editing: Option<(Field, Draft)>,
    tools: Option<usize>,
    composer: Option<composer::Composer>,
    picking: Option<usize>,
    targets: Vec<Target>,
    parameter: usize,
    curve: Curve,
    notice: Option<&'static str>,
}

impl PatternEditor {
    pub fn new(pattern: PatternDefinition, schema: Option<&ParameterSchema>) -> Option<Self> {
        pattern.validate().ok()?;
        let targets: Vec<_> = schema
            .into_iter()
            .flat_map(|s| &s.parameters)
            .filter_map(Target::from_parameter)
            .collect();
        let parameter = targets
            .iter()
            .position(|target| pattern.notes.iter().any(|note| target.read(note).is_some()))
            .unwrap_or(0);
        Some(Self {
            draft: Draft {
                pattern,
                step: 0,
                voice: 0,
            },
            previous: vec![],
            future: vec![],
            lens: PatternLens::Steps,
            editing: None,
            tools: None,
            composer: None,
            targets,
            picking: None,
            parameter,
            curve: Curve::default(),
            notice: None,
        })
    }

    pub fn pattern(&self) -> &PatternDefinition {
        &self.draft.pattern
    }
    pub fn select_view(&mut self, view: PatternLens) {
        self.lens = view;
    }

    fn remember(&mut self, before: Draft) {
        if before.pattern == self.draft.pattern {
            return;
        }
        if self.previous.len() == 16 {
            self.previous.remove(0);
        }
        self.previous.push(before);
        self.future.clear();
    }

    /// True requests closing the draft. The owner decides whether to save.
    pub fn apply_input(&mut self, input: Input) -> bool {
        use Input::*;
        if self.notice.take().is_some() {
            return false;
        }
        if self.composer.is_some() {
            self.compose(input);
            return false;
        }
        if let Some(index) = &mut self.picking {
            match input {
                EncoderRight | Button3 => move_wrapped(index, self.targets.len(), 1),
                EncoderLeft | Button2 => move_wrapped(index, self.targets.len(), -1),
                EncoderPress | Button1 => {
                    self.parameter = *index;
                    self.picking = None;
                }
                Button4 => self.picking = None,
                _ => {}
            }
            return false;
        }
        if self.tools.is_some() {
            self.navigate_tools(input);
            return false;
        }
        if let Some((field, before)) = self.editing.take() {
            match input {
                EncoderPress | Button1 => self.remember(before),
                Button4 => self.draft = before,
                _ => {
                    let delta = match input {
                        EncoderLeft | Button2 => -1,
                        EncoderRight | Button3 => 1,
                        _ => 0,
                    };
                    if delta != 0 {
                        self.adjust(field, delta);
                    }
                    self.editing = Some((field, before));
                }
            }
            return false;
        }
        match input {
            EncoderLeft | EncoderRight => {
                let count = self.draft.count();
                move_wrapped(
                    &mut self.draft.step,
                    count,
                    if input == EncoderLeft { -1 } else { 1 },
                );
                self.draft.voice = 0;
            }
            EncoderPress | Button1 => self.primary(),
            Button2 => self.tools = Some(0),
            Button3 => self.lens = self.lens.next(),
            Button4 => return true,
            _ => {}
        }
        false
    }

    fn primary(&mut self) {
        let before = self.draft.clone();
        let selected = self.draft.selected();
        match self.lens {
            PatternLens::Steps => {
                if let Some(index) = selected {
                    self.draft.pattern.notes.remove(index);
                    self.draft.voice = 0;
                } else {
                    self.insert_note();
                }
                self.remember(before);
            }
            PatternLens::Piano | PatternLens::Velocity => {
                if selected.is_none() && !self.insert_note() {
                    return;
                }
                let field = if self.lens == PatternLens::Piano {
                    Field::Pitch
                } else {
                    Field::Velocity
                };
                self.editing = Some((field, before));
            }
            PatternLens::Automation => {
                let Some(target) = self.targets.get(self.parameter) else {
                    self.notice = Some("NO TARGET");
                    return;
                };
                let Some(index) = selected else {
                    self.notice = Some("ADD NOTE FIRST");
                    return;
                };
                let pattern = &mut self.draft.pattern;
                let note = &pattern.notes[index];
                if target.read(note).is_none() {
                    let initial = target.value_at(pattern, self.curve, note.tick);
                    if let Err(message) = target.write(&mut pattern.notes[index], initial) {
                        self.notice = Some(message);
                        return;
                    }
                }
                self.editing = Some((Field::Point, before));
            }
        }
    }

    fn insert_note(&mut self) -> bool {
        if self.pattern().notes.len() >= MAX_PATTERN_NOTES {
            self.notice = Some("NOTE LIMIT");
            return false;
        }
        let tick = self.draft.step as u32 * STEP;
        let root = self
            .draft
            .selected()
            .map_or(self.pattern().root_key, |i| self.pattern().notes[i].key);
        let mut occupied = [false; 128];
        for i in self.draft.indices() {
            occupied[self.pattern().notes[i].key as usize] = true;
        }
        let Some(key) = (0..128usize)
            .map(|i| (usize::from(root) + i) % 128)
            .find(|&key| !occupied[key])
        else {
            self.notice = Some("STEP FULL");
            return false;
        };
        self.draft.voice = self.draft.indices().count();
        let duration_ticks = STEP.min(self.pattern().length_ticks - tick);
        self.draft.pattern.notes.push(PatternNoteSpec {
            tick,
            duration_ticks,
            key: key as u8,
            velocity: 96,
            channel: 0,
            probability: 100,
            condition: Default::default(),
            locks: vec![],
        });
        true
    }

    fn adjust(&mut self, field: Field, delta: i16) {
        let Some(index) = self.draft.selected() else {
            return;
        };
        let length = self.pattern().length_ticks;
        let note = &mut self.draft.pattern.notes[index];
        match field {
            Field::Pitch => note.key = (i16::from(note.key) + delta).clamp(0, 127) as u8,
            Field::Velocity => {
                note.velocity = (i16::from(note.velocity) + delta).clamp(1, 127) as u8
            }
            Field::Probability => {
                note.probability = (i16::from(note.probability) + delta).clamp(1, 100) as u8
            }
            Field::Duration => {
                note.duration_ticks = note
                    .duration_ticks
                    .saturating_add_signed(i32::from(delta) * STEP as i32 / 4)
                    .clamp(1, length)
            }
            Field::Point => {
                let target = &self.targets[self.parameter];
                target.adjust(note, delta);
            }
        }
    }
}
