//! Rotary pots and latching switches on an analog instrument fascia.
use super::{Area, Canvas, Diagram, Face, Panel, PluginHome, Role};
use crate::small::Position;

#[derive(Clone, Copy)]
enum SwitchMark {
    Saw,
    Pulse,
    Triangle,
    Lamp,
}

impl SwitchMark {
    fn for_binding(diagram: Diagram, index: usize) -> Self {
        match (diagram, index) {
            (Diagram::WaveBank | Diagram::WaveLfo, 1) => Self::Saw,
            (Diagram::WaveBank, 2) | (Diagram::WaveLfo, 3) => Self::Pulse,
            (Diagram::WaveBank, 4) | (Diagram::WaveLfo, 2) => Self::Triangle,
            _ => Self::Lamp,
        }
    }
}

impl Canvas {
    pub(super) fn analog_strip(
        &mut self,
        home: &PluginHome,
        panel: &Panel,
        left: usize,
        accent: Role,
    ) {
        let large = self.viewport.spacious();
        let padding = if large {
            (self.grid.width / 40).clamp(4, 10)
        } else {
            2
        };
        let top = self.grid.top + padding;
        let height = self.grid.body - 2 * padding;
        let caption = if large {
            (height / 5).clamp(10, 19)
        } else {
            10
        };
        let count = home.tiles.len();
        let show_values = left == 0 || large && height >= 42;
        let start = left.max(padding);
        let span = self.grid.width - padding - start;
        for (index, tile) in home.tiles.iter().enumerate() {
            let x = start + index * span / count;
            let width = start + (index + 1) * span / count - x;
            let selected = home.selected == index;
            let label = Area {
                x,
                y: top + height - caption,
                width: width - 1,
                height: caption,
            };
            let readout = if show_values {
                caption.min(height / 3)
            } else {
                0
            };
            let inset = if large { (width / 16).max(1) } else { 0 };
            let graphic = Area {
                x: x + inset,
                y: top + readout,
                width: width - 1 - 2 * inset,
                height: height - caption - readout - 1,
            };
            if show_values {
                let compact;
                let value = if tile.value.ends_with(" %") || tile.value.ends_with(" ms") {
                    compact = tile.value.replace(' ', "");
                    &compact
                } else {
                    &tile.value
                };
                self.console_caption(
                    Area {
                        y: top,
                        height: readout,
                        ..label
                    },
                    value,
                    if selected { accent } else { Role::Secondary },
                    Face::Title,
                );
            }
            let position = panel.levels[index];
            if panel.steps[index] == 2 {
                self.latching_button(
                    graphic,
                    position.at(1) != 0,
                    SwitchMark::for_binding(panel.diagram, index),
                );
            } else {
                self.accented_knob(graphic, position, Position::from_fraction(0.), accent);
            }
            self.ink = if selected { accent } else { Role::Strip };
            self.fill(x, label.y, label.width, caption);
            self.console_caption(
                label,
                &tile.label,
                if selected { Role::OnFocus } else { Role::Label },
                Face::Label,
            );
        }
    }

    fn latching_button(&mut self, area: Area, on: bool, mark: SwitchMark) {
        let size = (area.width * 3 / 4).min(area.height * 4 / 5);
        if size < 5 {
            return;
        }
        let x = area.x + (area.width - size) / 2;
        let y = area.y + (area.height - size) / 2;
        let lamp = (size / 5).max(1);
        self.ink = if on { Role::Peak } else { Role::Rule };
        self.fill(x, y, size, size);
        self.ink = if on { Role::Peak } else { Role::Face };
        self.fill(x + 1, y + 1, size - 2, size - 2);
        if matches!(mark, SwitchMark::Lamp) || size < 9 {
            self.ink = if on { Role::OnFocus } else { Role::Track };
            self.fill(x + size / 4, y + lamp, size / 2, lamp);
        } else {
            self.ink = if on { Role::OnFocus } else { Role::Secondary };
            let span = size - 2 * lamp - 1;
            let rise = span / 2;
            let top = y + (size - rise) / 2 - 1;
            let weight = (size / 16).max(1);
            for col in 0..=span {
                let offset = match mark {
                    SwitchMark::Saw if col == span => 0,
                    SwitchMark::Saw => rise - col * rise / span,
                    SwitchMark::Pulse => {
                        if col < span / 2 {
                            0
                        } else {
                            rise
                        }
                    }
                    SwitchMark::Triangle => (2 * col).abs_diff(span) * rise / span,
                    SwitchMark::Lamp => unreachable!(),
                };
                let edge = matches!(mark, SwitchMark::Saw) && col == span
                    || matches!(mark, SwitchMark::Pulse) && col == span / 2;
                if edge {
                    self.fill(x + lamp + col, top, weight, rise + weight);
                } else {
                    self.fill(x + lamp + col, top + offset, weight, weight);
                }
            }
        }
        if size >= 12 {
            self.ink = Role::Background;
            self.fill(x + 1, y + size - lamp, size - 2, lamp - 1);
        }
    }
}
