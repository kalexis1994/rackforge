//! A small reed piano with a rounded shell, twin grilles and a live control rail.
use super::{Area, Canvas, Panel, Role};
use crate::small::Position;

pub(super) const DIAL_COLORS: [Role; 3] = [Role::Meter, Role::Brand, Role::Value];

impl Canvas {
    // At LCD scale a tick ring merges with the pointer. Cut the pointer out
    // of a solid cap so it stays readable across the full 270-degree sweep.
    pub(super) fn miniature_dial(&mut self, area: Area, position: Position, color: Role) {
        let radius = (area.width.saturating_sub(1) / 2) as i32;
        let (sin, cos) =
            ((position.at(1000) as f64 / 500. - 1.) * std::f64::consts::PI * 0.75).sin_cos();
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy > radius * (radius + 1) {
                    continue;
                }
                let along = dx as f64 * sin - dy as f64 * cos;
                let offset = dx as f64 * cos + dy as f64 * sin;
                self.ink = if along >= 0. && offset.abs() < 0.56 {
                    Role::OnFocus
                } else {
                    color
                };
                self.fill(
                    area.x + (radius + dx) as usize,
                    area.y + (radius + dy) as usize,
                    1,
                    1,
                );
            }
        }
    }

    pub(super) fn piano_keys(
        &mut self,
        x: usize,
        top: usize,
        width: usize,
        keys: usize,
        trim: usize,
    ) {
        let whites = if width >= 120 {
            28
        } else if width >= 50 {
            14
        } else {
            7
        };
        // Square end cheeks meet the keys beneath the rounded hood.
        self.ink = Role::Rule;
        self.fill(x, top, width, keys);
        let left = x + 2 * trim;
        let span = width - 4 * trim;
        self.ink = Role::Background;
        self.fill(left, top, span, keys);
        for key in 0..whites {
            let start = left + key * span / whites;
            let end = left + (key + 1) * span / whites;
            self.ink = Role::Label;
            self.fill(start, top + trim, end - start - 1, keys - 2 * trim);
        }
        self.ink = Role::Background;
        for key in 1..whites {
            if !matches!(key % 7, 0 | 3) {
                let center = left + key * span / whites;
                let black = (span * 3 / (whites * 5)).max(2);
                self.fill(center - black.div_ceil(2), top, black, keys * 2 / 3);
            }
        }
    }

    pub(super) fn reed_piano(&mut self, area: Area, panel: &Panel, selected: usize) {
        let width = (area.width - 2).min(area.height * 2);
        let height = area.height.min(width * 3 / 4);
        let x = area.x + (area.width - width) / 2;
        let y = area.y + (area.height - height) / 2;
        let rail = height * 46 / 100;
        let keys = height * 31 / 100;
        let trim = (width / 60).max(1);
        let lip = y + rail + keys;
        self.rounded_panel(
            Area {
                x,
                y,
                width,
                height: rail + keys,
            },
            rail / 3,
            Role::Rule,
        );
        self.rounded_panel(
            Area {
                x: x + trim,
                y: y + trim,
                width: width - 2 * trim,
                height: rail,
            },
            rail / 3,
            Role::Background,
        );
        let grille = width / 6;
        let rows = if rail >= 24 { 5 } else { 3 };
        for edge in [x + 3 * trim, x + width - grille - 3 * trim] {
            for row in 1..=rows {
                self.ink = Role::Secondary;
                self.fill(edge, y + row * rail / (rows + 1), grille, trim);
            }
        }
        let pitch = (width - 2 * grille - 8 * trim) / 3;
        let size = (pitch - trim).min(rail - 2 * trim);
        for (i, color) in DIAL_COLORS.iter().copied().enumerate() {
            let center = x + width / 2 + i * pitch - pitch;
            let dial = Area {
                x: center - size / 2,
                y: y + (rail - size) / 2,
                width: size,
                height: size,
            };
            if size * self.grid.scale < 14 {
                self.miniature_dial(dial, panel.levels[i], color);
            } else {
                self.accented_knob(dial, panel.levels[i], Position::from_fraction(0.), color);
            }
            if selected == i {
                self.ink = color;
                self.fill(center - size / 4, y + rail - trim, size / 2, trim);
            }
        }
        self.piano_keys(x, y + rail, width, keys, trim);
        self.ink = Role::Secondary;
        for dy in 0..height - rail - keys {
            let inset = width / 8 - dy / 3;
            self.fill(x + inset, lip + dy, 2 * trim, 1);
            self.fill(x + width - inset - 2 * trim, lip + dy, 2 * trim, 1);
        }
    }
}
