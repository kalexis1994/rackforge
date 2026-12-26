//! Single-control detail views keep the knob and exact value in the same place.
use super::{Area, Canvas, Diagram, Face, Panel, PluginHome, Role};
use crate::small::Position;

impl Canvas {
    pub(super) fn focus_panel(&mut self, home: &PluginHome, panel: &Panel) {
        let (width, height, top) = (self.grid.width, self.grid.body, self.grid.top);
        let pad = (height / 20).clamp(1, 6);
        let split = width * 64 / 100;
        let caption = (height / 4).clamp(9, 21);
        let chart = Area {
            x: pad,
            y: top + pad,
            width: split - 2 * pad,
            height: height - 2 * pad,
        };
        let accent = if panel.diagram == Diagram::Tremolo {
            self.panel_scope(chart, panel, Role::Brand);
            Role::Brand
        } else {
            self.blend_path(chart, home, panel.levels[0]);
            Role::Value
        };
        let value = Area {
            x: split + pad,
            y: top + height - caption - pad,
            width: width - split - 2 * pad,
            height: caption,
        };
        self.accented_knob(
            Area {
                y: top + pad,
                height: height - caption - 3 * pad,
                ..value
            },
            panel.levels[0],
            Position::from_fraction(0.),
            accent,
        );
        self.rounded_panel(value, pad, accent);
        self.console_caption(value, &home.tiles[0].value, Role::OnFocus, Face::Title);
    }

    fn blend_path(&mut self, area: Area, home: &PluginHome, position: Position) {
        self.ink = Role::Face;
        self.fill(area.x, area.y, area.width, area.height);
        let pad = (area.height / 14).clamp(2, 6);
        let size = (area.height - 2 * pad).min(area.width / 3);
        let center = area.y + area.height / 2;
        for (i, symbol) in home.illustration_rows.iter().enumerate() {
            if let Some(frame) = symbol {
                self.symbol(
                    frame.drawing(),
                    Area {
                        x: if i == 0 {
                            area.x + pad
                        } else {
                            area.x + area.width - size - pad
                        },
                        y: center - size / 2,
                        width: size,
                        height: size,
                    },
                    if i == position.at(1) {
                        Role::Value
                    } else {
                        Role::Secondary
                    },
                );
            }
        }
        let left = area.x + size + pad;
        let span = area.width - 2 * (size + pad);
        let thickness = (span / 12).clamp(2, 5);
        let travel = span - thickness;
        let offset = position.at(travel);
        self.ink = Role::Secondary;
        self.fill(left, center, span, 1);
        self.ink = Role::Value;
        self.fill(left, center, offset, thickness / 2);
        self.fill(
            left + offset,
            center - 2 * thickness,
            thickness,
            4 * thickness + 1,
        );
    }
}
