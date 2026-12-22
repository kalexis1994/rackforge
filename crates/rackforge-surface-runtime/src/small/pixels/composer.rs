use super::{Area, Canvas, Role};
use crate::small::{
    CompositionFrame,
    pattern::composer::{Diagram, Field, Hit},
};
mod melody;
mod rhythm;

impl Canvas {
    pub(super) fn composition(&mut self, frame: &CompositionFrame) {
        let mut width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        self.composition_header(frame);
        let inspector = width >= 202 && height >= 12 * frame.fields.len() && frame.fields.len() > 1;
        if inspector {
            let panel_width = (width / 3).clamp(80, 100);
            width -= panel_width + 3;
            self.composition_fields(frame, width + 3, panel_width);
        }
        if let Some(error) = frame.error {
            self.ink = Role::Peak;
            self.label_in(0, width, top + (height - 7) / 2, error, 1);
            return;
        }
        let summary = match &frame.diagram {
            Diagram::Keys(keys) => keys
                .iter()
                .filter_map(|key| key.key().map(crate::midi_note_name))
                .collect::<Vec<_>>()
                .join("  "),
            Diagram::Phrase(_, _) => format!(
                "{} {}  {}  {}",
                frame.value(Field::Root),
                frame.value(Field::Quality),
                frame.value(Field::Rate),
                frame.value(Field::Gate)
            ),
            Diagram::Rhythm(_) => format!(
                "{}   SHIFT {}",
                frame.value(Field::Note),
                frame.value(Field::Rotation)
            ),
            Diagram::Swing(amount) => format!("{}%  /  {}%", amount, 100 - amount),
        };
        let summary_height = if height >= 32 { 10 } else { 0 };
        let area = Area {
            x: 1,
            y: top + 1,
            width: width - 2,
            height: height - summary_height - 2,
        };
        match &frame.diagram {
            Diagram::Keys(keys) => self.chord_keys(area, keys),
            Diagram::Phrase(hits, gate) => self.arpeggio(area, hits, *gate),
            Diagram::Rhythm(hits) => self.rhythm(area, hits),
            Diagram::Swing(amount) => self.swing(area, *amount),
        }
        if summary_height > 0 {
            self.ink = Role::Secondary;
            if frame.skipped > 0 {
                self.ink = Role::Cancel;
                self.label_in(
                    0,
                    width,
                    top + height - 8,
                    &format!("{} OCCUPIED", frame.skipped),
                    1,
                );
            } else {
                self.label_in(0, width, top + height - 8, &summary, 1);
            }
        }
    }

    fn composition_fields(&mut self, frame: &CompositionFrame, x: usize, width: usize) {
        let h = self.grid.body;
        let row_height = (h / frame.fields.len()).min(18);
        let top = self.grid.top + (h - row_height * frame.fields.len()) / 2;
        for (i, (field, value)) in frame.fields.iter().enumerate() {
            let active = i == frame.focus;
            let y = top + i * row_height;
            self.ink = if active { Role::Focus } else { Role::Strip };
            self.fill(x, y + 1, width, row_height - 2);
            let baseline = y + (row_height - 7) / 2;
            self.ink = if active {
                Role::OnFocus
            } else {
                Role::Secondary
            };
            self.text(x + 3, baseline, field.label(), 6, 1);
            self.ink = if active { Role::OnFocus } else { Role::Label };
            self.text(
                x + width - 2 - value.len() * 6,
                baseline,
                value,
                value.len(),
                1,
            );
        }
    }

    fn composition_header(&mut self, frame: &CompositionFrame) {
        if self.context_width < self.grid.width {
            let (field, value) = &frame.fields[frame.focus];
            self.section_context(field.label(), value);
            return;
        }
        let w = self.grid.width;
        let h = self.grid.top;
        let y = (h - 8) / 2;
        let (field, value) = &frame.fields[frame.focus];
        let title = frame.kind.title();
        let right = w - value.len() * 6 - 1;
        let label = field.label();
        let badge = title.len() * 6 + 4;
        self.ink = Role::Strip;
        self.fill(0, 0, w, h);
        let mut x = 1;
        if right >= badge + label.len() * 6 + 5 {
            self.ink = Role::Brand;
            self.fill(0, 0, badge, h - 1);
            self.ink = Role::OnFocus;
            self.text(2, y, title, title.len(), 1);
            x = badge + 3;
        }
        self.ink = Role::Label;
        self.text(x, y, label, (right - x - 1) / 6, 1);
        self.ink = Role::Value;
        self.text(right, y, value, value.len(), 1);
        let start = x + label.len() * 6 + 5;
        let n = frame.fields.len();
        if n > 1 && right > start + n * 3 + 3 {
            let span = (right - start - 3).min(n * 9);
            for i in 0..n {
                let active = i == frame.focus;
                self.ink = if active { Role::Edit } else { Role::Tick };
                self.fill(
                    start + i * span / n,
                    y + if active { 1 } else { 3 },
                    span / n - 1,
                    if active { 5 } else { 1 },
                );
            }
        }
    }
}
