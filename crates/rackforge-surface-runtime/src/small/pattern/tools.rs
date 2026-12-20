use super::*;

#[derive(Clone, Copy)]
enum Tool {
    Generate(composer::Generator),
    NextVoice,
    Add,
    Duration,
    Probability,
    Parameter,
    Shape,
    Fill,
    Remove,
    Undo,
    Redo,
}

impl PatternEditor {
    fn options(&self) -> Vec<(Tool, &'static str, String)> {
        let mut items = vec![];
        let voices = self.draft.indices().count();
        if self.lens == PatternLens::Automation
            && let Some(target) = self.targets.get(self.parameter)
        {
            items.push((Tool::Parameter, "Parameter", target.name.clone()));
            items.push((Tool::Shape, "Shape", self.curve.name().into()));
            items.push((Tool::Fill, "Fill curve", String::new()));
            if self
                .draft
                .selected()
                .is_some_and(|i| target.read(&self.pattern().notes[i]).is_some())
            {
                items.push((Tool::Remove, "Clear point", String::new()));
            }
        }
        if voices > 1 {
            items.push((
                Tool::NextVoice,
                "Next note",
                format!("{}/{}", self.draft.voice + 1, voices),
            ));
        }
        items.push((Tool::Add, "Add note", String::new()));
        if let Some(index) = self.draft.selected() {
            let note = &self.pattern().notes[index];
            items.push((
                Tool::Duration,
                "Duration",
                format!("{}T", note.duration_ticks),
            ));
            items.push((
                Tool::Probability,
                "Chance",
                format!("{}%", note.probability),
            ));
        }
        use composer::Generator;
        for (kind, label) in [
            (Generator::Chord, "Chord"),
            (Generator::Arpeggio, "Arpeggio"),
            (Generator::Euclidean, "Euclidean"),
            (Generator::Swing, "Swing"),
        ] {
            items.push((Tool::Generate(kind), label, String::new()));
        }
        if !self.previous.is_empty() {
            items.push((Tool::Undo, "Undo", String::new()));
        }
        if !self.future.is_empty() {
            items.push((Tool::Redo, "Redo", String::new()));
        }
        items
    }

    pub(super) fn tools_screen(&self, viewport: Viewport, index: usize) -> SmallScreen {
        let items = self.options();
        viewport
            .list("TOOLS", index, items.len(), |i| {
                Row::new(items[i].1).value(&items[i].2)
            })
            .expect("Add note is always available")
    }

    pub(super) fn navigate_tools(&mut self, input: Input) {
        use Input::*;
        let items = self.options();
        let mut index = self.tools.take().unwrap_or_default();
        match input {
            EncoderLeft | EncoderRight | Button2 | Button3 => {
                move_wrapped(
                    &mut index,
                    items.len(),
                    if matches!(input, EncoderLeft | Button2) {
                        -1
                    } else {
                        1
                    },
                );
                self.tools = Some(index);
            }
            Button4 => {}
            Button1 | EncoderPress => match items[index].0 {
                Tool::Generate(kind) => self.open_composer(kind),
                Tool::Undo => {
                    if let Some(before) = self.previous.pop() {
                        self.future.push(std::mem::replace(&mut self.draft, before));
                    }
                }
                Tool::Redo => {
                    if let Some(after) = self.future.pop() {
                        self.previous
                            .push(std::mem::replace(&mut self.draft, after));
                    }
                }
                Tool::NextVoice => {
                    self.draft.voice = (self.draft.voice + 1) % self.draft.indices().count()
                }
                Tool::Add => {
                    let before = self.draft.clone();
                    if self.insert_note() {
                        self.editing = Some((Field::Pitch, before));
                    }
                }
                Tool::Duration => self.editing = Some((Field::Duration, self.draft.clone())),
                Tool::Probability => self.editing = Some((Field::Probability, self.draft.clone())),
                Tool::Shape => self.curve = self.curve.next(),
                Tool::Parameter => self.picking = Some(self.parameter),
                Tool::Fill => {
                    let before = self.draft.clone();
                    self.notice = self.targets[self.parameter]
                        .fill(&mut self.draft.pattern, self.curve)
                        .err();
                    self.remember(before);
                }
                Tool::Remove => {
                    let before = self.draft.clone();
                    let id = self.targets[self.parameter].index;
                    if let Some(index) = self.draft.selected() {
                        self.draft.pattern.notes[index]
                            .locks
                            .retain(|lock| lock.parameter != id);
                    }
                    self.remember(before);
                }
            },
            _ => self.tools = Some(index),
        }
    }
}
