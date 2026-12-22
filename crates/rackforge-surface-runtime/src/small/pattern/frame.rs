use super::*;
use crate::small::Body;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub tick: u32,
    pub end: u32,
    pub key: u8,
    pub velocity: u8,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternFrame {
    pub(crate) lens: PatternLens,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) readout: String,
    pub(crate) step: usize,
    pub(crate) total: usize,
    pub(crate) first: usize,
    pub(crate) count: usize,
    pub(crate) pitch: u8,
    pub(crate) notes: Vec<Note>,
    pub(crate) points: Vec<(u32, u16)>,
    pub(crate) curve: Curve,
    pub(crate) editing: bool,
}

impl PatternFrame {
    pub(crate) fn description(&self) -> String {
        format!(
            "{}  {}  step {} of {}  {} {}  {}",
            self.title,
            self.detail,
            self.step + 1,
            self.total,
            if matches!(self.lens, PatternLens::Velocity | PatternLens::Automation) {
                crate::midi_note_name(self.pitch)
            } else {
                String::new()
            },
            self.readout,
            if self.editing { "editing" } else { "" }
        )
    }
}

impl PatternEditor {
    pub fn screen(&self, viewport: Viewport) -> SmallScreen {
        if let Some(message) = self.notice {
            return Modal::notice(Severity::Warning, message, "", SoftKey::Confirm)
                .screen(viewport, "PATTERN");
        }
        if let Some(composer) = &self.composer {
            return composer.screen(self, viewport);
        }
        if let Some(index) = self.picking {
            return viewport
                .list("AUTOMATION", index, self.targets.len(), |i| {
                    Row::new(&self.targets[i].name).active(i == self.parameter)
                })
                .expect("Parameter picker has targets");
        }
        if let Some(index) = self.tools {
            return self.tools_screen(viewport, index);
        }
        let pattern = self.pattern();
        let grid = viewport.layout();
        let total = self.draft.count();
        let step = self.draft.step;
        let capacity = if grid.width < 112 {
            8
        } else if grid.width >= 248 && total > 16 {
            32
        } else {
            16
        };
        let first = step / capacity * capacity;
        let count = capacity.min(total - first);
        let start = first as u32 * STEP;
        let end = (first + count) as u32 * STEP;
        let index = self.draft.selected();
        let note = index.map(|i| &pattern.notes[i]);
        let pitch = note.map_or(pattern.root_key, |n| n.key);
        let field = self.editing.as_ref().map(|v| v.0);
        let target = self.targets.get(self.parameter);
        let title = match field {
            Some(Field::Duration) => "GATE",
            Some(Field::Probability) => "CHANCE",
            Some(Field::Pitch) => "PITCH",
            _ => self.lens.label(),
        };
        let detail = if self.lens == PatternLens::Automation {
            target.map_or_else(
                || "NO TARGET".into(),
                |target| format!("{} {}", target.name, self.curve.name()),
            )
        } else {
            pattern.name.clone()
        };
        let readout = match (field, note) {
            (Some(Field::Duration), Some(n)) => format!("{}T", n.duration_ticks),
            (Some(Field::Probability), Some(n)) => format!("{}%", n.probability),
            (Some(Field::Pitch), _) => crate::midi_note_name(pitch),
            (_, None) => "REST".into(),
            (_, Some(n)) => match self.lens {
                PatternLens::Velocity => format!("V{}", n.velocity),
                PatternLens::Automation => target
                    .and_then(|t| t.read(n))
                    .map_or_else(|| "--".into(), |v| format!("{}%", (v + 5) / 10)),
                _ => crate::midi_note_name(n.key),
            },
        };
        let notes = pattern
            .notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let stop = n
                    .tick
                    .saturating_add(n.duration_ticks)
                    .min(pattern.length_ticks);
                (n.tick < end && stop > start).then_some(Note {
                    tick: n.tick,
                    end: stop,
                    key: n.key,
                    velocity: n.velocity,
                    selected: Some(i) == index,
                })
            })
            .collect();
        let points = if self.lens == PatternLens::Automation {
            target.map(|t| t.anchors(pattern)).unwrap_or_default()
        } else {
            vec![]
        };
        let primary = match self.lens {
            PatternLens::Steps => {
                if note.is_some() {
                    SoftKey::RemoveNote
                } else {
                    SoftKey::AddNote
                }
            }
            PatternLens::Piano | PatternLens::Velocity => {
                if note.is_some() {
                    SoftKey::Edit
                } else {
                    SoftKey::AddNote
                }
            }
            PatternLens::Automation => {
                if note.is_some() && target.is_some() {
                    SoftKey::Point
                } else {
                    SoftKey::Unavailable
                }
            }
        };
        SmallScreen {
            viewport,
            section: Section::Play,
            stage: None,
            feedback: None,
            title: "PATTERN".into(),
            keys: if field.is_some() {
                SoftKey::EDIT
            } else {
                [primary, SoftKey::Tools, SoftKey::View, SoftKey::Back]
            },
            body: Body::Pattern(PatternFrame {
                lens: self.lens,
                title: title.into(),
                detail,
                readout,
                step,
                total,
                first,
                count,
                pitch,
                notes,
                points,
                curve: self.curve,
                editing: field.is_some(),
            }),
        }
    }
}
