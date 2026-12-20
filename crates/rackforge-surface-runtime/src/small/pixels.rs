use super::{Artwork, Body, Role, SmallScreen, Viewport, font, viewport::Layout};

struct Canvas {
    viewport: Viewport,
    grid: Layout,
    roles: Vec<Role>,
    ink: Role,
}

impl SmallScreen {
    pub fn artwork(&self) -> Artwork {
        let mut lcd = Canvas {
            viewport: self.viewport,
            grid: self.viewport.layout(),
            roles: vec![Role::Background; self.viewport.width() * self.viewport.height()],
            ink: Role::Label,
        };
        match &self.body {
            Body::List {
                rows,
                first,
                selected,
                total,
            } => {
                lcd.header(&self.title, &format!("{}/{}", selected + 1, total));
                let height = lcd.grid.row_height;
                let start = lcd.grid.top + (lcd.grid.body - rows.len() * height) / 2;
                for (offset, row) in rows.iter().enumerate() {
                    let y = start + offset * height;
                    let focused = offset + first == *selected;
                    if focused {
                        lcd.ink = Role::Focus;
                        lcd.fill(0, y, lcd.grid.width - 3, height - 1);
                        lcd.ink = Role::OnFocus;
                        lcd.text(1, y + (height - 7) / 2, ">", 1, 1);
                    }
                    lcd.ink = if focused {
                        Role::OnFocus
                    } else if row.active {
                        Role::Active
                    } else {
                        Role::Label
                    };
                    if row.active {
                        lcd.fill(8, y + height / 2 - 2, 3, 3);
                    }
                    let columns = (lcd.grid.width - 17) / 6;
                    // Preserve the name when a short value fits beside it.
                    let label_len = row.label.chars().take(columns).count();
                    let preferred = (columns / 2).min(columns.saturating_sub(label_len + 1));
                    let value = clipped(&row.value, preferred.max(columns / 3));
                    let available = if value.is_empty() {
                        columns
                    } else {
                        columns - value.len() - 1
                    };
                    lcd.text(13, y + (height - 7) / 2, &row.label, available, 1);
                    lcd.ink = if focused { Role::OnFocus } else { Role::Value };
                    lcd.text(
                        lcd.grid.width - 4 - 6 * value.len(),
                        y + (height - 7) / 2,
                        &value,
                        value.len(),
                        1,
                    );
                }
                if *total > lcd.grid.rows {
                    let length = (lcd.grid.body * lcd.grid.rows / total).max(3);
                    let start =
                        lcd.grid.top + first * (lcd.grid.body - length) / (total - lcd.grid.rows);
                    lcd.ink = Role::Brand;
                    lcd.fill(lcd.grid.width - 2, start, 2, length);
                }
            }
            Body::Control {
                name,
                value,
                percent,
            } => lcd.control(&self.title, name, value, *percent),
            Body::Message { first, second } => {
                lcd.header(&self.title, "");
                let gap = (lcd.grid.body - 14) / 3;
                lcd.ink = Role::Label;
                lcd.centered(lcd.grid.top + gap, first.trim(), 1);
                lcd.ink = Role::Value;
                lcd.centered(lcd.grid.top + 7 + gap * 2, second.trim(), 1);
            }
        }
        lcd.footer(self.keys);
        Artwork {
            viewport: self.viewport,
            roles: lcd.roles,
        }
    }
}

fn clipped(text: &str, columns: usize) -> String {
    let mut chars = text.chars().map(|c| match c.to_ascii_uppercase() {
        'Á' | 'á' | 'ä' | 'à' => 'A',
        'É' | 'é' | 'è' => 'E',
        'Í' | 'í' => 'I',
        'Ó' | 'ó' | 'ö' => 'O',
        'Ú' | 'ú' | 'ü' => 'U',
        'ñ' | 'Ñ' => 'N',
        '−' | '–' => '-',
        '♯' => '#',
        c if c.is_ascii_graphic() || c == ' ' => c,
        _ => '?',
    });
    let mut result: String = chars.by_ref().take(columns).collect();
    if chars.next().is_some() && columns > 0 {
        result.pop();
        result.push('~');
    }
    result
}

impl Canvas {
    fn header(&mut self, title: &str, counter: &str) {
        let width = self.grid.width;
        let y = (self.grid.top - 8) / 2;
        self.ink = Role::Strip;
        self.fill(0, 0, width, self.grid.top);
        self.ink = Role::Brand;
        let inset = if width >= 100 {
            for (i, h) in [4, 7, 5, 3].into_iter().enumerate() {
                self.fill(1 + i * 3, y + 7 - h, 2, h);
            }
            16
        } else {
            1
        };
        let columns = (width - inset) / 6;
        let reserved = if counter.is_empty() || counter.len() + 5 > columns {
            0
        } else {
            counter.len() + 1
        };
        self.text(inset, y, title, columns - reserved, 1);
        self.ink = if counter == "EDIT" {
            Role::Edit
        } else {
            Role::Secondary
        };
        if reserved > 0 {
            self.text(width - 6 * counter.len(), y, counter, counter.len(), 1);
        }
        self.ink = Role::Rule;
        self.fill(0, self.grid.top - 1, width, 1);
    }

    fn control(&mut self, title: &str, name: &str, value: &str, percent: u8) {
        let body = self.grid.body;
        let top = self.grid.top;
        if body < 23 {
            self.header(name, "");
            self.ink = Role::Value;
            self.centered(top + (body - 7) / 2, value, 1);
            return;
        }
        self.header(title, "EDIT");
        self.ink = Role::Label;
        self.centered(top + 1, name, 1);
        let glyphs = value.chars().count().max(1);
        let scale = ((body - 16) / 7)
            .min(self.grid.width / (glyphs * 6))
            .clamp(1, 4);
        self.ink = Role::Value;
        self.centered(top + 9 + (body - 16 - scale * 7) / 2, value, scale);
        let segments = (self.grid.width - 6) / 5;
        for i in 0..segments {
            let h = if i % 6 == 0 { 6 } else { 4 };
            let filled = i * 100 < usize::from(percent) * segments;
            self.ink = if filled { Role::Meter } else { Role::Tick };
            self.fill(3 + i * 5, top + body - h - 1, if filled { 4 } else { 1 }, h);
        }
    }

    fn footer(&mut self, keys: [super::SoftKey; 4]) {
        let top = self.grid.top + self.grid.body;
        self.ink = Role::Strip;
        self.fill(0, top, self.grid.width, self.grid.height - top);
        self.ink = Role::Rule;
        self.fill(0, top, self.grid.width, 1);
        let y = top + 1 + (self.grid.height - top - 8) / 2;
        for (i, key) in keys.into_iter().enumerate() {
            let left = i * self.grid.width / 4;
            let width = (i + 1) * self.grid.width / 4 - left;
            self.ink = Role::Rule;
            if i > 0 {
                self.fill(left, y, 1, 7);
            }
            let (label, role) = key.fit(width);
            self.ink = role;
            self.text(
                left + (width - label.len() * 6) / 2 + 1,
                y,
                label,
                label.len(),
                1,
            );
        }
    }

    fn centered(&mut self, y: usize, text: &str, scale: usize) {
        let columns = self.grid.width / (6 * scale);
        let width = text.chars().take(columns).count() * 6 * scale;
        self.text((self.grid.width - width) / 2, y, text, columns, scale);
    }

    fn text(&mut self, x: usize, y: usize, text: &str, columns: usize, scale: usize) {
        for (index, glyph) in clipped(text, columns).bytes().enumerate() {
            for (column, bits) in font::columns(glyph).iter().enumerate() {
                for row in 0..7 {
                    if bits & (1 << row) != 0 {
                        self.fill(
                            x + (index * 6 + column) * scale,
                            y + row * scale,
                            scale,
                            scale,
                        );
                    }
                }
            }
        }
    }

    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let scale = self.grid.scale;
        for row in y * scale..((y + h) * scale).min(self.viewport.height()) {
            for col in x * scale..((x + w) * scale).min(self.viewport.width()) {
                self.roles[row * self.viewport.width() + col] = self.ink;
            }
        }
    }
}
