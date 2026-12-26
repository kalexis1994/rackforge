//! The library is borrowed for browsing. Only the open pattern has a private draft.
use super::*;
use rackforge_performance_api::{MAX_PATTERNS, PatternId};

struct OpenPattern {
    original: Option<PatternDefinition>,
    editor: PatternEditor,
}

#[derive(Default)]
pub struct PatternWorkspace {
    selected: usize,
    open: Option<OpenPattern>,
    decision: Option<usize>,
    notice: Option<(Severity, &'static str)>,
}

fn new_pattern(patterns: &[PatternDefinition]) -> PatternDefinition {
    for i in 1..=patterns.len() + 1 {
        let id = PatternId::new(format!("pattern.small.{i}")).expect("Valid pattern ID");
        if !patterns.iter().any(|p| p.id == id) {
            return example::empty(id, format!("Pattern {i:02}"));
        }
    }
    unreachable!("More candidate IDs than patterns")
}

impl PatternWorkspace {
    pub fn opening(&self, input: Input) -> bool {
        self.open.is_none()
            && self.notice.is_none()
            && matches!(input, Input::EncoderPress | Input::Button1)
    }

    /// Host serializes this call with other library edits and saves against
    /// the same revision. Another window may have edited the original.
    pub fn apply_input(
        &mut self,
        input: Input,
        patterns: &[PatternDefinition],
        schema: Option<&ParameterSchema>,
    ) -> Option<PatternDefinition> {
        use Input::*;
        if self.notice.take().is_some() {
            return None;
        }
        let Some(open) = self.open.as_mut() else {
            self.selected = self.selected.min(patterns.len());
            match input {
                EncoderRight | Button3 => move_wrapped(&mut self.selected, patterns.len() + 1, 1),
                EncoderLeft | Button2 => move_wrapped(&mut self.selected, patterns.len() + 1, -1),
                EncoderPress | Button1 => {
                    if self.selected == patterns.len() && patterns.len() >= MAX_PATTERNS {
                        self.notice = Some((Severity::Warning, "LIBRARY FULL"));
                        return None;
                    }
                    let original = patterns.get(self.selected).cloned();
                    let pattern = original.clone().unwrap_or_else(|| new_pattern(patterns));
                    self.open = PatternEditor::new(pattern, schema)
                        .map(|editor| OpenPattern { original, editor });
                }
                _ => {}
            }
            return None;
        };
        if let Some(choice) = self.decision {
            match input {
                EncoderLeft | EncoderRight | Button2 | Button3 => self.decision = Some(1 - choice),
                Button4 => self.decision = None,
                EncoderPress | Button1 => {
                    self.decision = None;
                    if choice == 1 {
                        self.open = None;
                        return None;
                    }
                    let draft = open.editor.pattern();
                    let saved = patterns.iter().find(|p| p.id == draft.id);
                    if saved != open.original.as_ref() {
                        self.notice = Some((Severity::Warning, "PATTERN CHANGED"));
                        return None;
                    }
                    return Some(draft.clone());
                }
                _ => {}
            }
        } else if open.editor.apply_input(input) {
            if open.original.as_ref() == Some(open.editor.pattern()) {
                self.open = None;
            } else {
                self.decision = Some(0);
            }
        }
        None
    }

    pub fn complete_save(&mut self, success: bool) {
        if success {
            self.open = None;
            self.notice = Some((Severity::Success, "PATTERN SAVED"));
        } else {
            self.notice = Some((Severity::Error, "SAVE FAILED"));
        }
    }

    pub fn screen(&self, viewport: Viewport, patterns: &[PatternDefinition]) -> SmallScreen {
        if let Some((severity, message)) = self.notice {
            let detail = if self.open.is_some() {
                "DRAFT KEPT"
            } else {
                ""
            };
            return Modal::notice(severity, message, detail, SoftKey::Confirm)
                .screen(viewport, "PATTERNS");
        }
        if let Some(open) = &self.open {
            if let Some(choice) = self.decision {
                return Modal::decision(
                    "SAVE PATTERN?",
                    &open.editor.pattern().name,
                    [SoftKey::Save, SoftKey::Discard],
                    choice,
                )
                .screen(viewport, "PATTERNS");
            }
            return open.editor.screen(viewport);
        }
        let mut screen = viewport
            .list(
                "PATTERNS",
                self.selected.min(patterns.len()),
                patterns.len() + 1,
                |index| {
                    patterns.get(index).map_or_else(
                        || Row::new("+ NEW PATTERN"),
                        |pattern| {
                            Row::new(&pattern.name).value(format!("{}N", pattern.notes.len()))
                        },
                    )
                },
            )
            .expect("The new pattern entry is always present");
        screen.keys[3] = SoftKey::Unavailable;
        screen
    }
}
