use super::{Canvas, Role};
use crate::small::TextField;

impl Canvas {
    pub(super) fn text_field(&mut self, title: &str, field: &TextField) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let Some(cursor) = field.cursor else {
            self.header(title, "");
            let text = field.name.as_deref().unwrap_or("PRESS EDIT");
            let scale = if height >= 24 && text.len() * 12 <= width {
                2
            } else {
                1
            };
            self.ink = Role::Label;
            self.centered(top + (height - 7 * scale) / 2, text, scale);
            return;
        };
        let counter = format!("{}/{}", cursor + 1, field.limit);
        let title = if width < 10 + 6 * (title.len() + counter.len()) {
            if field.name.is_some() { "NAME" } else { "PASS" }
        } else {
            title
        };
        self.header(title, &counter);
        let hint = if width >= 118 && height >= 37 { 9 } else { 0 };
        let wheel = height >= 27;
        let scale = if width >= 180 && height >= 66 { 2 } else { 1 };
        let line = scale * 11;
        let remaining = height - line - hint;
        let gap = if wheel { remaining / 5 } else { remaining / 2 };
        self.character_strip(field, cursor, top + gap, scale);
        if wheel {
            self.character_picker(
                field,
                top + gap + line + (remaining - gap) / 2,
                remaining - gap,
            );
        }
        if hint > 0 {
            self.ink = Role::Secondary;
            self.centered(top + height - hint, "HOLD 1:DEL 2/3:MOVE", 1);
        }
    }

    fn character_strip(&mut self, field: &TextField, cursor: usize, y: usize, scale: usize) {
        let width = self.grid.width;
        let stride = 8 * scale;
        let capacity = (width - 14) / stride;
        let first = cursor
            .saturating_sub(capacity / 2)
            .min(field.length.saturating_sub(capacity));
        let end = field.length.min(first + capacity);
        let start = (width - (end - first) * stride) / 2;
        self.ink = Role::Face;
        self.fill(1, y, width - 2, 11 * scale);
        self.ink = Role::Value;
        if first > 0 {
            self.glyph(1, y + (11 * scale - 7) / 2, b'<', 1);
        }
        if end < field.length {
            self.glyph(width - 6, y + (11 * scale - 7) / 2, b'>', 1);
        }
        for index in first..end {
            let x = start + (index - first) * stride;
            let baseline = y + 2 * scale;
            if index == cursor {
                self.ink = Role::Focus;
                self.fill(x, y, 7 * scale, 11 * scale);
                self.ink = Role::OnFocus;
                self.editor_glyph(x + scale, baseline, field.glyph.unwrap_or(b'*'), scale);
            } else if let Some(text) = &field.name {
                self.ink = Role::Label;
                self.glyph(x + scale, baseline, text.as_bytes()[index], scale);
            } else {
                self.ink = Role::Secondary;
                self.fill(x + 2 * scale, y + 5 * scale, 3 * scale, scale);
                self.fill(x + 3 * scale, y + 4 * scale, scale, 3 * scale);
            }
        }
    }

    fn character_picker(&mut self, field: &TextField, center_y: usize, height: usize) {
        let x = self.grid.width / 2;
        let scale = ((height - 2) / 7)
            .clamp(1, 3)
            .min(if x >= 55 { 3 } else { 1 });
        let offset = 5 * scale / 2;
        self.ink = Role::Value;
        self.editor_glyph(
            x - offset,
            center_y - 7 * scale / 2,
            field.glyph.unwrap_or(b'*'),
            scale,
        );
        let y = center_y - 3;
        self.ink = Role::Brand;
        self.glyph(x - offset - 9, y, b'<', 1);
        self.glyph(x + offset + 5, y, b'>', 1);
        if let Some(neighbors) = field.neighbors {
            let step = (x / 4).clamp(8, 17);
            for (i, glyph) in neighbors.into_iter().enumerate() {
                let outer = i == 0 || i == 3;
                let distance = offset + 10 + step * (1 + usize::from(outer));
                if distance + 3 > x {
                    continue;
                }
                self.ink = if outer { Role::Tick } else { Role::Secondary };
                self.editor_glyph(
                    if i < 2 {
                        x - distance - 2
                    } else {
                        x + distance - 2
                    },
                    y,
                    glyph,
                    1,
                );
            }
        } else if x >= 52 {
            let class = match field.glyph.unwrap_or_default() {
                0 => "MASK",
                b'A'..=b'Z' => "UPPER",
                b'a'..=b'z' => "LOWER",
                b'0'..=b'9' => "DIGIT",
                b' ' => "SPACE",
                _ => "SIGN",
            };
            self.ink = Role::Secondary;
            self.text(x + offset + 14, y, class, 5, 1);
            self.ink = Role::Edit;
            let lock = x - offset - 27;
            self.fill(lock + 1, y, 5, 4);
            self.fill(lock, y + 3, 7, 5);
            self.ink = Role::Background;
            self.fill(lock + 2, y + 1, 3, 2);
            self.fill(lock + 3, y + 4, 1, 2);
        }
    }

    fn editor_glyph(&mut self, x: usize, y: usize, glyph: u8, scale: usize) {
        if glyph == b' ' {
            self.fill(x, y + 5 * scale, 5 * scale, scale);
            self.fill(x, y + 4 * scale, scale, scale);
            self.fill(x + 4 * scale, y + 4 * scale, scale, scale);
        } else {
            self.glyph(x, y, glyph, scale);
        }
    }
}
