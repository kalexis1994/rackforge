//! Portable and console electric pianos share a keybed and different electronics.
use super::{Area, Canvas, Diagram, Panel, Role};
use crate::small::Position;
mod mechanics;

pub(super) fn accent(diagram: Diagram) -> Role {
    match diagram {
        Diagram::Tonebar => Role::Brand,
        Diagram::Pickup => Role::Cancel,
        Diagram::StereoPulse => Role::Edit,
        _ => Role::Value,
    }
}

impl Canvas {
    pub(super) fn tine_panel(&mut self, area: Area, panel: &Panel, selected: usize) {
        match panel.diagram {
            Diagram::TinePiano => self.tine_keyboard(area, panel, selected),
            Diagram::StereoPulse => self.panel_scope(area, panel, Role::Edit),
            _ => self.tine_mechanism(area, panel),
        }
    }

    fn tine_keyboard(&mut self, area: Area, panel: &Panel, selected: usize) {
        let dials = panel.levels.len() - 1;
        let console = dials == 3;
        let w = (area.width - 2).min(area.height * 2);
        let h = area.height.min(w * 4 / 5);
        let x = area.x + (area.width - w) / 2;
        let y = area.y + (area.height - h) / 2;
        let trim = (w / 58).max(1);
        let rail = h * 38 / 100;
        let keys = h * 25 / 100;
        let base = y + rail + keys;
        let lower = h - rail - keys;
        let metal = if selected == dials {
            Role::Value
        } else {
            Role::Secondary
        };
        self.rounded_panel(
            Area {
                x,
                y,
                width: w,
                height: rail + keys,
            },
            rail / 3,
            metal,
        );
        self.ink = Role::Background;
        self.fill(x + trim, y + 3 * trim, w - 2 * trim, rail - 3 * trim);
        let pitch = (rail - 3 * trim).min(w / (dials + 2));
        let size = pitch.saturating_sub(2 * trim).max(1);
        for (i, level) in panel.levels.iter().take(dials).enumerate() {
            let dial = Area {
                x: x + 2 * trim + i * pitch,
                y: y + 4 * trim,
                width: size,
                height: size,
            };
            let ink = if selected == i {
                Role::Value
            } else {
                Role::Label
            };
            if size * self.grid.scale < 14 {
                self.miniature_dial(dial, *level, ink);
            } else {
                self.accented_knob(
                    dial,
                    *level,
                    Position::from_fraction(if console && i > 0 { 0.5 } else { 0. }),
                    ink,
                );
            }
        }
        let badge = x + w - 3 * trim - w / 4;
        self.ink = Role::Value;
        self.fill(badge, y + rail / 2, w / 4, trim);
        self.fill(
            badge + w / 12,
            y + rail / 2 + 2 * trim,
            w / 4 - w / 12,
            trim,
        );
        self.piano_keys(x, y + rail, w, keys, trim);
        self.ink = metal;
        self.fill(x, base, w, trim);
        if console {
            self.fill(x + 2 * trim, base + trim, w - 4 * trim, lower - 2 * trim);
            self.ink = Role::Background;
            self.fill(
                x + 3 * trim,
                base + 2 * trim,
                w - 6 * trim,
                lower - 4 * trim,
            );
            self.ink = Role::Rule;
            for i in (4 * trim..w - 4 * trim).step_by(3 * trim) {
                self.fill(x + i, base + 3 * trim, trim, lower.saturating_sub(6 * trim));
            }
        } else {
            for dy in 0..lower {
                let inset = w / 8 - dy / 3;
                self.fill(x + inset, base + dy, trim + 1, 1);
                self.fill(x + w - inset - trim - 1, base + dy, trim + 1, 1);
            }
            self.fill(x + w / 2, base, trim, lower);
            self.fill(x + w / 2 - w / 12, base + lower - trim, w / 6, trim);
        }
    }
}
