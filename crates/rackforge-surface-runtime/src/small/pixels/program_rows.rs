//! Numbered live portraits share the editor's frames and keep inactive slots in place.
use super::typography::{Align, Face};
use super::{Area, Canvas, Role};
use crate::small::PlaySymbol;

impl Canvas {
    pub(super) fn program_rows(&mut self, area: Area, rows: &[Option<PlaySymbol>]) {
        let pitch = area.height / rows.len();
        let top = area.y + (area.height - pitch * rows.len()) / 2;
        let scale = (pitch / 10).min(area.width / 24).clamp(1, 3);
        let spacious = self.viewport.spacious();
        let inset = if spacious {
            (area.width / 4).clamp(9, 20)
        } else if pitch >= 9 {
            8 * scale
        } else {
            6
        };
        for (index, frame) in rows.iter().enumerate() {
            let y = top + index * pitch;
            self.ink = if frame.is_some() {
                Role::Brand
            } else {
                Role::Secondary
            };
            if spacious {
                self.typeset(
                    Area {
                        x: area.x,
                        y,
                        width: inset - 3,
                        height: pitch,
                    },
                    &(index + 1).to_string(),
                    Face::Label,
                    self.ink,
                    Align::Center,
                );
            } else if pitch >= 9 {
                self.glyph(
                    area.x,
                    y + (pitch - 7 * scale) / 2,
                    b'1' + index as u8,
                    scale,
                );
            } else {
                self.condensed_text(area.x, y + (pitch - 5) / 2, &(index + 1).to_string());
            }
            let gap = if spacious { (pitch / 5).max(2) } else { 2 };
            let width = (area.width - inset).min(3 * (pitch - gap));
            let x = area.x + inset + (area.width - inset - width) / 2;
            if let Some(frame) = frame {
                self.symbol(
                    frame.drawing(),
                    Area {
                        x,
                        y: y + gap / 2,
                        width,
                        height: pitch - gap,
                    },
                    if spacious {
                        [Role::Value, Role::Brand, Role::Edit, Role::Active][index]
                    } else {
                        Role::Value
                    },
                );
            } else {
                for offset in (0..width).step_by(5 * scale) {
                    self.fill(
                        x + offset,
                        y + pitch / 2,
                        (2 * scale).min(width - offset),
                        scale,
                    );
                }
            }
        }
    }
}
