//! A program nameplate and a row of live rotary controls.
use super::{
    Area, Canvas, Role,
    footer::condensed_width,
    stage::compact,
    typography::{Align, Face},
};
use crate::small::PluginHome;

impl Canvas {
    pub(super) fn knob_bank(&mut self, home: &PluginHome) {
        let width = self.grid.width;
        let height = self.grid.body;
        let spacious = self.viewport.spacious();
        let plate = if spacious {
            height / 3
        } else {
            (height / 3).min(height - 23)
        };
        self.knob_nameplate(home, plate);
        let gap = if spacious {
            (width / 45).clamp(3, 10)
        } else {
            1
        };
        let count = home.knobs.len();
        let top = self.grid.top + plate;
        let dial_inset = if spacious {
            (height / 24).clamp(2, 5)
        } else {
            0
        };
        let caption = if spacious {
            (height / 5).clamp(12, 22)
        } else {
            9
        };
        let bottom = top + height - plate - if spacious { gap } else { 0 };
        for (i, knob) in home.knobs.iter().enumerate() {
            let tile = &home.tiles[i + 1];
            let x = i * width / count + gap;
            let span = (i + 1) * width / count - gap - x;
            let selected = home.selected == i + 1;
            let area = Area {
                x,
                y: bottom - caption,
                width: span,
                height: caption,
            };
            let dial_height = area.y - top;
            self.knob(
                Area {
                    x,
                    y: top + dial_inset,
                    width: span,
                    height: dial_height - dial_inset,
                },
                knob.position,
                knob.origin,
            );
            if selected || spacious {
                self.symbol_tile(area, if selected { Role::Focus } else { Role::Strip });
            }
            let mut value = tile.value.replace(" %", "%");
            if spacious {
                let pad = (span / 15).clamp(2, 8);
                let available = span - 2 * pad;
                // Fit the value with its unit, including a possible negative sign.
                let scale = self.grid.scale;
                let min_size = (8 * scale).max(10);
                let measure = |text: &str| Face::Label.width(text, min_size).div_ceil(scale);
                if measure(&value) + measure(&tile.label) + 2 > available {
                    value = value.replace(".0 dB", "dB").replace(" dB", "dB");
                }
                let number = (available * 2 / 5)
                    .max(measure(&value))
                    .min(available * 3 / 5);
                let line = Area {
                    x: x + pad,
                    y: area.y + 1,
                    width: available - number - 2,
                    height: caption - 2,
                };
                self.typeset(
                    line,
                    &tile.label,
                    Face::Label,
                    if selected { Role::OnFocus } else { Role::Label },
                    Align::Left,
                );
                self.typeset(
                    Area {
                        x: x + span - pad - number,
                        width: number,
                        ..line
                    },
                    &value,
                    Face::Label,
                    if selected {
                        Role::OnFocus
                    } else {
                        Role::Active
                    },
                    Align::Right,
                );
            } else if !selected && span < 44 {
                self.ink = Role::Label;
                let caption = compact(&tile.label, span - 3);
                self.condensed_text(
                    x + (span - condensed_width(&caption)) / 2,
                    area.y + 2,
                    &caption,
                );
            } else {
                self.ink = if selected { Role::OnFocus } else { Role::Label };
                self.portrait_text(
                    x,
                    span,
                    area.y + 1,
                    if selected { &value } else { &tile.label },
                    1,
                );
            }
        }
    }

    fn knob_nameplate(&mut self, home: &PluginHome, height: usize) {
        let width = self.grid.width;
        let top = self.grid.top;
        let title = &home.tiles[0].value;
        if self.viewport.spacious() {
            let pad = (width / 20).clamp(6, 18);
            let side = (height - 3).min(width / 4);
            self.symbol(
                home.symbol.drawing(),
                Area {
                    x: width - pad - side,
                    y: top + (height - side) / 2,
                    width: side,
                    height: side,
                },
                Role::Value,
            );
            self.typeset(
                Area {
                    x: pad,
                    y: top + 1,
                    width: width - 3 * pad - side,
                    height: height - 2,
                },
                title,
                Face::Title,
                Role::Label,
                Align::Left,
            );
        } else {
            self.ink = Role::Value;
            self.portrait_text(1, width - 2, top + (height - 7) / 2, title, 1);
        }
    }
}
