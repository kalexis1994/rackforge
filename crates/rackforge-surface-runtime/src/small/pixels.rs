use super::{Artwork, Body, Role, SmallScreen, Viewport, font, viewport::Layout};

mod clips;
mod composer;
mod drawbars;
mod editor;
mod effects;
mod footer;
mod header;
mod home;
mod instrument_panel;
mod knob_bank;
mod list;
mod live;
mod loading;
mod mixer;
mod modal;
mod panel;
mod pattern;
mod play;
mod plugin_home;
mod portrait;
mod program_card;
mod program_memory;
mod program_rows;
mod shapes;
mod stage;
mod symbol;
mod typography;
mod widgets;

pub(super) use stage::status_travel;

#[derive(Clone, Copy)]
struct Area {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

struct Canvas {
    context_width: usize,
    section: super::Section,
    viewport: Viewport,
    grid: Layout,
    roles: Vec<Role>,
    edges: Vec<super::output::SymbolEdge>,
    ink: Role,
}

impl SmallScreen {
    pub fn artwork(&self) -> Artwork {
        let grid = self.viewport.layout();
        let context_width = if self.stage.is_some() {
            super::stage::context_width(grid.width)
        } else {
            grid.width
        };
        let mut lcd = Canvas {
            context_width,
            section: self.section,
            viewport: self.viewport,
            grid,
            roles: vec![Role::Background; self.viewport.width() * self.viewport.height()],
            edges: Vec::new(),
            ink: Role::Label,
        };
        match &self.body {
            Body::Home(item) => lcd.home(&self.title, *item),
            Body::LiveHome { selected } => lcd.live_home(&self.title, *selected),
            Body::List {
                rows,
                first,
                selected,
                total,
            } if self.section == super::Section::Live && lcd.grid.body >= 24 => {
                lcd.header(&self.title, &format!("{}/{}", selected + 1, total));
                lcd.live_cue(rows, selected - first, *selected, *total, self.keys[0]);
            }
            Body::Play(carousel) => lcd.play_carousel(&self.title, carousel),
            Body::PluginHome(home) => lcd.plugin_home(&self.title, home),
            Body::Program(card) => lcd.program_card(card),
            Body::List {
                rows,
                first,
                selected,
                total,
            } => {
                lcd.header(&self.title, &format!("{}/{}", selected + 1, total));
                let height = lcd.grid.row_height;
                let left = rows
                    .get(selected.saturating_sub(*first))
                    .and_then(|row| row.illustration.as_ref())
                    .filter(|_| lcd.grid.width >= 112 && lcd.grid.body >= 32)
                    .map_or(0, |symbol| lcd.list_illustration(symbol));
                let start = lcd.grid.top + (lcd.grid.body - rows.len() * height) / 2;
                for (offset, row) in rows.iter().enumerate() {
                    let y = start + offset * height;
                    let focused = offset + first == *selected;
                    if lcd.viewport.spacious() {
                        lcd.list_row(row, left, y, focused);
                        continue;
                    }
                    if focused {
                        lcd.ink = Role::Focus;
                        lcd.fill(left, y, lcd.grid.width - left - 3, height - 1);
                        lcd.ink = Role::OnFocus;
                        lcd.text(left + 1, y + (height - 7) / 2, ">", 1, 1);
                    }
                    lcd.ink = if focused {
                        Role::OnFocus
                    } else if row.active {
                        Role::Active
                    } else {
                        Role::Label
                    };
                    if row.active {
                        lcd.fill(left + 8, y + height / 2 - 2, 3, 3);
                    }
                    let columns = (lcd.grid.width - left - 17) / 6;
                    // Preserve the name when a short value fits beside it.
                    let label_len = row.label.chars().take(columns).count();
                    let preferred = (columns / 2).min(columns.saturating_sub(label_len + 1));
                    let value = clipped(&row.value, preferred.max(columns / 3));
                    let available = if value.is_empty() {
                        columns
                    } else {
                        columns - value.len() - 1
                    };
                    lcd.text(left + 13, y + (height - 7) / 2, &row.label, available, 1);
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
            Body::Clips(frame) => lcd.clips(frame),
            Body::Composition(frame) => lcd.composition(frame),
            Body::Pattern(frame) => lcd.pattern(frame),
            Body::Effects(frame) => lcd.effects(frame),
            Body::Mixer(bank) => lcd.mixer(bank),
            Body::Modal(modal) => lcd.modal(&self.title, modal),
            Body::Loading(loading) => lcd.loading(&self.title, loading, self.keys[3].enabled()),
            Body::Text(field) => lcd.text_field(&self.title, field),
            Body::Controls(panel) => lcd.panel(&self.title, panel),
            Body::Message { first, second } => {
                lcd.header(&self.title, "");
                let gap = (lcd.grid.body - 14) / 3;
                lcd.ink = Role::Label;
                lcd.centered(lcd.grid.top + gap, first.trim(), 1);
                lcd.ink = Role::Value;
                lcd.centered(lcd.grid.top + 7 + gap * 2, second.trim(), 1);
            }
        }
        let modal = matches!(self.body, Body::Modal(_) | Body::Loading(_));
        lcd.footer(self.keys, modal);
        if let Some(feedback) = &self.feedback
            && !modal
        {
            let start = lcd.grid.top * lcd.grid.scale * lcd.viewport.width();
            lcd.edges.retain(|edge| edge.index >= start);
            lcd.control_header(feedback);
        }
        if let Some(stage) = &self.stage {
            lcd.stage_header(stage);
        }
        Artwork {
            viewport: self.viewport,
            roles: lcd.roles,
            edges: lcd.edges,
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
        '\u{00b7}' => '-',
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
    fn centered(&mut self, y: usize, text: &str, scale: usize) {
        let columns = self.grid.width / (6 * scale);
        let width = text.chars().take(columns).count() * 6 * scale;
        self.text((self.grid.width - width) / 2, y, text, columns, scale);
    }

    fn text(&mut self, x: usize, y: usize, text: &str, columns: usize, scale: usize) {
        for (index, glyph) in clipped(text, columns).bytes().enumerate() {
            self.glyph(x + index * 6 * scale, y, glyph, scale);
        }
    }

    fn glyph(&mut self, x: usize, y: usize, glyph: u8, scale: usize) {
        for (column, bits) in font::columns(glyph).iter().enumerate() {
            for row in 0..7 {
                if bits & (1 << row) != 0 {
                    self.fill(x + column * scale, y + row * scale, scale, scale);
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
