//! A live illustration beside a stack of engraved nameplates.
use super::super::footer::condensed_width;
use super::{Align, Area, Canvas, Diagram, Face, Panel, PluginHome, Role};

impl Canvas {
    pub(super) fn illustrated_panel(&mut self, home: &PluginHome, panel: &Panel) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let spacious = self.viewport.spacious();
        let pad = if spacious {
            (height / 15).clamp(3, 8)
        } else {
            1
        };
        let tines = matches!(
            panel.diagram,
            Diagram::TinePiano
                | Diagram::Hammer
                | Diagram::Tonebar
                | Diagram::Pickup
                | Diagram::StereoPulse
        );
        let acoustic = panel.diagram.is_acoustic_panel();
        let split = if acoustic || tines {
            (width * 44 / 100).min(width.saturating_sub(59))
        } else if panel.diagram == Diagram::ReedPiano {
            (width * 46 / 100).min(width.saturating_sub(57))
        } else if spacious {
            width * 36 / 100
        } else {
            width / 3
        };
        let drawing = Area {
            x: pad,
            y: top + pad,
            width: split - 2 * pad,
            height: height - 2 * pad,
        };
        self.ink = Role::Face;
        self.fill(drawing.x, drawing.y, drawing.width, drawing.height);
        if acoustic {
            self.acoustic_panel(drawing, panel, home.selected);
        } else if tines {
            self.tine_panel(drawing, panel, home.selected);
        } else if panel.diagram == Diagram::ReedPiano {
            self.reed_piano(drawing, panel, home.selected);
        } else if panel.diagram == Diagram::Bellows {
            self.accordion_bellows(drawing, panel);
        } else {
            let inset = if spacious { pad } else { 1 };
            let size = drawing.width.min(drawing.height) - 2 * inset;
            self.symbol(
                home.symbol.drawing(),
                Area {
                    x: drawing.x + (drawing.width - size) / 2,
                    y: drawing.y + (drawing.height - size) / 2,
                    width: size,
                    height: size,
                },
                Role::Value,
            );
        }
        let rows = home.tiles.len();
        let gap = pad.min((height / rows).saturating_sub(7));
        for (index, tile) in home.tiles.iter().enumerate() {
            let active = index == home.selected;
            let y = top + index * height / rows;
            let line = Area {
                x: split + pad,
                y: y + gap / 2,
                width: width - split - 2 * pad,
                height: top + (index + 1) * height / rows - y - gap,
            };
            let accent = if acoustic {
                super::acoustic::accent(panel.diagram)
            } else if tines {
                super::tine_piano::accent(panel.diagram)
            } else if panel.diagram == Diagram::ReedPiano {
                super::reed_piano::DIAL_COLORS[index]
            } else {
                Role::Value
            };
            self.ink = if active { accent } else { Role::Strip };
            self.fill(line.x, line.y, line.width, line.height);
            let text = if active { Role::OnFocus } else { Role::Label };
            let legend = if active {
                Role::OnFocus
            } else {
                Role::Secondary
            };
            if spacious {
                let inset = (line.height / 6).max(2);
                let label_width = if acoustic {
                    line.width * 43 / 100
                } else if tines {
                    line.width / 2
                } else if panel.diagram == Diagram::ReedPiano {
                    line.width * 3 / 5
                } else {
                    line.width * 2 / 5
                };
                let cap = (line.height * 3 / 5).min(20);
                let caption = Area {
                    x: line.x + inset,
                    y: line.y + (line.height - cap) / 2,
                    width: label_width - inset,
                    height: cap,
                };
                self.typeset(
                    caption,
                    &tile.label.to_uppercase(),
                    Face::Label,
                    legend,
                    Align::Left,
                );
                self.typeset(
                    Area {
                        x: line.x + label_width,
                        width: line.width - label_width - inset,
                        ..caption
                    },
                    &tile.value,
                    Face::Title,
                    text,
                    Align::Right,
                );
            } else {
                self.compact_nameplate(line, &tile.label, &tile.value, legend, text);
            }
        }
    }

    fn compact_nameplate(
        &mut self,
        line: Area,
        label: &str,
        value: &str,
        legend: Role,
        text: Role,
    ) {
        let label = label.to_ascii_uppercase();
        let value = value.replace('³', "3").to_ascii_uppercase();
        let label_width = condensed_width(&label);
        let available = line.width.saturating_sub(label_width + 6);
        let show_label = condensed_width(&value) <= available;
        if show_label {
            self.ink = legend;
            self.condensed_text(line.x + 2, line.y + (line.height - 5) / 2, &label);
        }
        let room = if show_label {
            available
        } else {
            line.width - 4
        };
        self.ink = text;
        let end = line.x + line.width - 2;
        if value.len() * 6 <= room {
            self.text(
                end - value.len() * 6,
                line.y + (line.height - 7) / 2,
                &value,
                value.len(),
                1,
            );
        } else {
            let caption = super::super::stage::compact(&value, room);
            self.condensed_text(
                end - condensed_width(&caption),
                line.y + (line.height - 5) / 2,
                &caption,
            );
        }
    }

    /// The folds indicate the travel setting, not an estimated air pressure.
    fn accordion_bellows(&mut self, area: Area, panel: &Panel) {
        let mid = area.x + area.width / 2;
        let cap = (area.width / 5).min(area.height / 4);
        let extension = (area.width - 2 * cap) / 2;
        let half = (extension + panel.levels[2].at(extension)) / 2;
        let top = area.y + area.height / 4;
        let height = area.height * 2 / 3;
        let right = mid + half;
        let left = mid - half - cap;
        let unit = (height / 22).max(1);
        self.ink = Role::Peak;
        self.fill(left, top, cap, height);
        self.ink = Role::Label;
        self.fill(right, top, cap, height);
        self.ink = Role::Background;
        for row in 1..=5 {
            self.fill(right, top + height * row / 6, cap, unit);
            if row != 3 {
                self.fill(right, top + height * row / 6 - unit, cap * 3 / 5, 2 * unit);
            }
        }
        for row in 1..=4 {
            for column in 1..=2 {
                self.fill(
                    left + cap * column / 3,
                    top + height * row / 5 + column - 1,
                    unit + 1,
                    unit + 1,
                );
            }
        }
        self.ink = Role::Value;
        let folds = (half / 2).clamp(3, 7);
        for fold in 0..folds {
            let inset = 1 + (fold.min(folds - 1 - fold)) * unit;
            self.fill(
                mid - half + (2 * fold + 1) * half / folds,
                top + inset,
                (half / folds).max(1),
                height - 2 * inset,
            );
        }
        self.ink = Role::Brand;
        let push = panel.levels[0].at(1) != 0;
        let arrow = (area.height / 12).clamp(2, area.width / 8);
        for side in [-1isize, 1] {
            let center = mid as isize + side * (area.width / 4) as isize;
            let direction = if push { -side } else { side };
            for step in 0..=arrow {
                let x = center + direction * (arrow as isize / 2 - step as isize);
                self.fill(x as usize, area.y + arrow - step, unit, unit);
                self.fill(x as usize, area.y + arrow + step, unit, unit);
            }
        }
    }
}
