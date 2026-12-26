//! Each mixer channel pairs its source switch with a pre-switch level.
//! The bar indicates the knob position, even when the source is muted.
use super::{Area, Canvas, Face, Panel, PluginHome, Role};

impl Canvas {
    pub(super) fn oscillator_mixer(&mut self, home: &PluginHome, panel: &Panel) {
        let width = self.grid.width;
        let height = self.grid.body;
        let space = (height / 24).clamp(1, 4);
        let label = width / 5 + space * 2;
        let wave = width / 4 - space;
        let readout = width / 5 + space * 2;
        for (channel, frame) in home.illustration_rows.iter().enumerate() {
            let switch = 2 * channel;
            let level = switch + 1;
            let focused = home.selected == switch;
            let editing_level = home.selected == level;
            let on = frame.is_some();
            let accent = if on { Role::Value } else { Role::Secondary };
            let top = self.grid.top + channel * height / 3;
            let strip = Area {
                x: 0,
                y: top + space,
                width: label,
                height: (channel + 1) * height / 3 - channel * height / 3 - 2 * space,
            };
            self.ink = if focused { Role::Value } else { Role::Strip };
            self.fill(0, strip.y, label, strip.height);
            self.console_caption(
                strip,
                &home.tiles[switch].label,
                if focused { Role::OnFocus } else { accent },
                Face::Label,
            );
            let drawing = Area {
                x: label + space,
                width: wave - 2 * space,
                ..strip
            };
            if let Some(symbol) = frame {
                self.symbol(symbol.drawing(), drawing, Role::Brand);
            } else {
                self.console_caption(drawing, "OFF", Role::Disabled, Face::Label);
            }
            let value = Area {
                x: width - readout,
                width: readout,
                ..strip
            };
            self.ink = if editing_level {
                Role::Value
            } else {
                Role::Face
            };
            self.fill(value.x, value.y, value.width, value.height);
            let position = panel.levels[level];
            self.console_caption(
                value,
                &format!("{}%", position.at(100)),
                if editing_level {
                    Role::OnFocus
                } else {
                    Role::Label
                },
                Face::Title,
            );
            let start = label + wave + space;
            let span = value.x - start - space;
            let y = strip.y + strip.height / 2;
            let bar = (strip.height / 3).max(2);
            self.ink = Role::Rule;
            self.fill(start, y, span, 1);
            self.ink = if on { Role::Meter } else { Role::Disabled };
            self.fill(start, y - bar / 2, position.at(span), bar);
            let marker = start + position.at(span - space - 1);
            self.ink = if editing_level {
                Role::Value
            } else {
                Role::Label
            };
            self.fill(marker, y - bar, space + 1, 2 * bar + 1);
        }
    }
}
