use super::{Area, Canvas, Role};
use crate::small::{Modal, Severity, SoftKey};

impl Severity {
    fn badge(self) -> (Role, [u16; 9]) {
        match self {
            Self::Question => (Role::Value, [124, 130, 313, 261, 281, 273, 257, 146, 124]),
            Self::Warning => (Role::Cancel, [16, 40, 40, 84, 84, 146, 130, 273, 511]),
            Self::Success => (Role::Active, [124, 130, 257, 261, 329, 305, 257, 130, 124]),
            Self::Error => (Role::Peak, [124, 130, 325, 297, 273, 297, 325, 130, 124]),
        }
    }
}

impl Canvas {
    pub(super) fn modal(&mut self, title: &str, modal: &Modal) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let (accent, badge) = modal.severity.badge();
        let heading = if modal.heading.len() * 6 + 8 <= width {
            &modal.heading
        } else {
            match modal.choices {
                Some([SoftKey::Save, _]) => "SAVE?",
                Some([SoftKey::Delete, _]) => "DELETE?",
                Some([_, SoftKey::Install]) => "RESTART?",
                _ if modal.primary == SoftKey::Retry => "FAILED",
                _ => &modal.heading,
            }
        };
        if height < 27 {
            self.header(heading, "");
            if let Some(choices) = modal.choices {
                self.choices(
                    Area {
                        x: 1,
                        y: top + (height - 11) / 2,
                        width: width - 2,
                        height: 11,
                    },
                    choices,
                    modal.primary,
                );
            } else {
                self.ink = accent;
                let detail = if modal.primary == SoftKey::Retry && width < 6 * modal.detail.len() {
                    "RETRY?"
                } else {
                    &modal.detail
                };
                self.centered(top + (height - 7) / 2, detail, 1);
            }
            return;
        }
        self.header(title, "");
        let wide = width >= 180 && height >= 66;
        let card_width = (width - 4).min(292);
        let card_height = (height - 2).min(104);
        let card = Area {
            x: (width - card_width) / 2,
            y: top + (height - card_height) / 2,
            width: card_width,
            height: card_height,
        };
        self.rounded(card, accent);
        self.rounded(
            Area {
                x: card.x + 1,
                y: card.y + 1,
                width: card.width - 2,
                height: card.height - 2,
            },
            Role::Face,
        );
        let padding = if wide { 6 } else { 3 };
        let mut text_height = card.height;
        if let Some(choices) = modal.choices {
            let choice_height = if wide { 17 } else { 11 };
            text_height -= choice_height + padding;
            self.choices(
                Area {
                    x: card.x + padding,
                    y: card.y + text_height,
                    width: card.width - 2 * padding,
                    height: choice_height,
                },
                choices,
                modal.primary,
            );
        }
        let heading_scale = if wide && heading.len() * 12 + 34 <= card.width {
            2
        } else {
            1
        };
        let heading_height = 9 * heading_scale;
        let line_count = text_height.saturating_sub(heading_height + 4) / 9;
        let columns = (card.width - 6) / 6;
        let lines = wrap(&modal.detail, columns, line_count);
        let y = card.y + (text_height - heading_height - 9 * lines.len()) / 2;
        let show_badge = heading.len() * 6 * heading_scale + 14 * heading_scale <= card.width - 4;
        let badge_width = if show_badge { 14 * heading_scale } else { 0 };
        let heading_columns = (card.width - badge_width - 4) / (6 * heading_scale);
        let x = card.x
            + (card.width - badge_width - heading.len().min(heading_columns) * 6 * heading_scale)
                / 2;
        self.ink = accent;
        if show_badge {
            for (row, bits) in badge.into_iter().enumerate() {
                for col in 0..9 {
                    if bits & (256 >> col) != 0 {
                        self.fill(
                            x + col * heading_scale,
                            y + row * heading_scale,
                            heading_scale,
                            heading_scale,
                        );
                    }
                }
            }
        }
        self.text(
            x + badge_width,
            y + heading_scale,
            heading,
            heading_columns,
            heading_scale,
        );
        self.ink = Role::Label;
        for (index, line) in lines.iter().enumerate() {
            self.label_in(
                card.x + 3,
                card.width - 6,
                y + heading_height + 2 + 9 * index,
                line,
                1,
            );
        }
    }

    fn choices(&mut self, area: Area, choices: [SoftKey; 2], selected: SoftKey) {
        let gap = 3;
        let cell_width = (area.width - gap) / 2;
        let required = choices
            .iter()
            .map(|key| key.label().len() * 6 + 3)
            .max()
            .unwrap_or(0);
        if cell_width < required {
            self.rounded(area, selected.accent());
            self.ink = Role::OnFocus;
            self.label_in(
                area.x,
                area.width,
                area.y + (area.height - 7) / 2,
                selected.label(),
                1,
            );
            if area.width < selected.label().len() * 6 + 16 {
                return;
            }
            self.glyph(area.x + 2, area.y + (area.height - 7) / 2, b'<', 1);
            self.glyph(
                area.x + area.width - 7,
                area.y + (area.height - 7) / 2,
                b'>',
                1,
            );
            return;
        }
        let scale = if area.height >= 17 && cell_width >= 2 * required - 3 {
            2
        } else {
            1
        };
        for (index, choice) in choices.into_iter().enumerate() {
            let cell = Area {
                x: area.x + index * (cell_width + gap),
                width: cell_width,
                ..area
            };
            if choice == selected {
                self.rounded(cell, choice.accent());
                self.ink = Role::OnFocus;
            } else {
                self.rounded(cell, Role::Track);
                self.ink = Role::Label;
            }
            self.label_in(
                cell.x,
                cell.width,
                cell.y + (cell.height - 7 * scale) / 2,
                choice.label(),
                scale,
            );
        }
    }

    fn rounded(&mut self, area: Area, role: Role) {
        self.ink = role;
        for row in 0..area.height {
            let inset = 2usize.saturating_sub(row.min(area.height - row - 1));
            self.fill(area.x + inset, area.y + row, area.width - 2 * inset, 1);
        }
    }
}

/// Keep words intact when possible. The last line uses the normal
/// truncation mark if a message exceeds the available space.
fn wrap(detail: &str, columns: usize, limit: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut remaining = detail.trim();
    while !remaining.is_empty() && lines.len() < limit {
        if lines.len() + 1 == limit {
            lines.push(remaining.to_owned());
            break;
        }
        let Some((end, _)) = remaining.char_indices().nth(columns) else {
            lines.push(remaining.to_owned());
            break;
        };
        let split = remaining[..end]
            .rfind(char::is_whitespace)
            .filter(|_| !remaining[end..].starts_with(char::is_whitespace))
            .unwrap_or(end);
        lines.push(remaining[..split].to_owned());
        remaining = remaining[split..].trim_start();
    }
    lines
}
