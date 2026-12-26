//! The cursor previews a cue. Only the confirmed location earns the ON badge.
use super::{
    Area, Canvas, Role,
    footer::condensed_width,
    stage::compact,
    typography::{Align, Face},
};
use crate::small::{Row, SoftKey};

impl Canvas {
    pub(super) fn live_cue(
        &mut self,
        rows: &[Row],
        cursor: usize,
        index: usize,
        total: usize,
        key: SoftKey,
    ) {
        let row = &rows[cursor];
        let w = self.grid.width;
        let h = self.grid.body;
        let top = self.grid.top;
        let pad = (w / 40).clamp(2, 8);
        let cue = key == SoftKey::Launch;
        let (badge, accent) = if row.active {
            ("ON", Role::Active)
        } else if cue {
            ("CUE", Role::Value)
        } else {
            ("OPEN", Role::Brand)
        };
        let footer = if h >= 34 && total > 1 {
            (h / 4).max(10)
        } else {
            0
        };
        let card = h - footer;
        let badge_width = (w / 5).clamp(21, 60);
        let gutter = pad.min(card / 12);
        let tile = Area {
            x: pad,
            y: top + gutter,
            width: badge_width,
            height: card - 2 * gutter,
        };
        self.symbol_tile(tile, accent);
        let number = format!("{:02}", index + 1);
        let split = tile.height * 3 / 5;
        self.cue_text(
            Area {
                height: split,
                ..tile
            },
            &number,
            Role::OnFocus,
            true,
            true,
        );
        self.cue_text(
            Area {
                y: tile.y + split,
                height: tile.height - split,
                ..tile
            },
            badge,
            Role::OnFocus,
            false,
            true,
        );

        let x = tile.x + tile.width + pad;
        let width = w - x - pad;
        let split = card * 3 / 5;
        let main = Area {
            x,
            y: top,
            width,
            height: split,
        };
        if self.viewport.spacious() {
            self.display_title(main, &row.label);
        } else {
            self.cue_text(main, &row.label, Role::Label, true, false);
        }
        self.cue_text(
            Area {
                y: top + split,
                height: card - split,
                ..main
            },
            &row.value,
            accent,
            false,
            false,
        );
        if footer > 0 {
            let y = top + card;
            self.ink = Role::Strip;
            self.fill(0, y, w, footer);
            let hint = Area {
                x: pad,
                y,
                width: badge_width,
                height: footer,
            };
            if let Some(next) = rows.get(cursor + 1) {
                self.cue_text(hint, "NEXT", Role::Secondary, false, true);
                let text = if cue && next.label == row.label && next.value != row.value {
                    next.value.clone()
                } else if cue && next.value != row.value && !next.value.is_empty() {
                    format!("{} / {}", next.label, next.value)
                } else {
                    next.label.clone()
                };
                self.cue_text(Area { x, width, ..hint }, &text, Role::Label, false, false);
            } else {
                self.cue_text(hint, "END", Role::Secondary, false, true);
                self.ink = Role::Rule;
                self.fill(x, y + footer / 2, width, 1);
            }
        }
    }

    fn cue_text(&mut self, area: Area, text: &str, ink: Role, primary: bool, center: bool) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        if self.viewport.spacious() {
            let face = if primary { Face::Title } else { Face::Label };
            let align = if center { Align::Center } else { Align::Left };
            let size = height.min(if primary {
                28
            } else if center {
                11
            } else {
                14
            });
            self.typeset(
                Area {
                    height: size,
                    y: y + (height - size) / 2,
                    ..area
                },
                text,
                face,
                ink,
                align,
            );
            return;
        }
        self.ink = ink;
        let scale = if primary && !center && height >= 16 && text.chars().count() * 12 <= width {
            2
        } else {
            1
        };
        let len = text.chars().count() * 6 * scale;
        if primary && len <= width {
            let offset = if center { (width - len) / 2 } else { 0 };
            self.text(
                x + offset,
                y + (height - 7 * scale) / 2,
                text,
                width / (6 * scale),
                scale,
            );
        } else {
            let label = compact(text, width);
            let offset = if center {
                (width - condensed_width(&label)) / 2
            } else {
                0
            };
            self.condensed_text(x + offset, y + (height - 5) / 2, &label);
        }
    }
}
