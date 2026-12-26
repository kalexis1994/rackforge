//! A scope and a bank of physical sliders share the same live parameter values.
use super::{
    Area, Canvas, Role,
    typography::{Align, Face},
};
use crate::small::{
    PluginHome,
    instrument_panel::{Diagram, Panel},
};

mod acoustic;
mod analog;
mod console;
mod drawing;
mod fm;
mod focus;
mod illustrated;
mod oscillator_mixer;
mod reed_piano;
mod scope;
mod tine_piano;

impl Canvas {
    pub(super) fn instrument_panel(&mut self, home: &PluginHome, panel: &Panel) {
        let (w, h, y) = (self.grid.width, self.grid.body, self.grid.top);
        let selected = &home.tiles[home.selected];
        self.header(
            if self.viewport.spacious() {
                &panel.title
            } else {
                panel.short_title.as_deref().unwrap_or(&panel.title)
            },
            &format!("{}/{}", panel.index + 1, panel.count),
        );
        if matches!(panel.diagram, Diagram::Illustrated | Diagram::Bellows) && w >= 100 && h >= 30 {
            self.illustrated_panel(home, panel);
            return;
        }
        if w >= 100 && h >= 30 {
            match panel.diagram {
                diagram if diagram.is_acoustic_panel() && h >= 32 => {
                    return self.illustrated_panel(home, panel);
                }
                Diagram::TinePiano
                | Diagram::Hammer
                | Diagram::Tonebar
                | Diagram::Pickup
                | Diagram::StereoPulse
                    if h >= 32 =>
                {
                    return self.illustrated_panel(home, panel);
                }
                Diagram::ReedPiano => return self.illustrated_panel(home, panel),
                Diagram::Tremolo | Diagram::Crossfade => return self.focus_panel(home, panel),
                _ => {}
            }
        }
        if panel.diagram == Diagram::OscillatorMixer && w >= 100 && h >= 30 {
            self.oscillator_mixer(home, panel);
            return;
        }
        if let Some(state) = panel.fm.filter(|_| w >= 110 && h >= 36) {
            self.fm_panel(home, panel, state);
            return;
        }
        if w < 118 || h < 34 {
            self.ink = Role::Label;
            self.portrait_text(0, w, y + (h - 14) / 2, &selected.label, 1);
            self.ink = Role::Value;
            self.portrait_text(0, w, y + (h - 14) / 2 + 7, &selected.value, 1);
            return;
        }
        if matches!(
            panel.diagram,
            Diagram::Rockers | Diagram::Scanner | Diagram::Rotor | Diagram::Dials
        ) {
            self.console_panel(home, panel);
            return;
        }
        if matches!(panel.diagram, Diagram::Analog | Diagram::Fm) {
            self.analog_strip(home, panel, 0, Role::Value);
            return;
        }
        let large = self.viewport.spacious();
        let pad = if large { (w / 40).clamp(4, 10) } else { 2 };
        let caption = if large { (h / 5).clamp(12, 19) } else { 10 };
        let bottom = y + h - pad;
        let split = if large {
            w * 40 / 100
        } else {
            (w * 41 / 100).min(w - 4 - home.tiles.len() * 14)
        };
        let accent = match panel.diagram {
            Diagram::WaveSelector | Diagram::WaveBank => Role::Value,
            Diagram::WaveLfo => Role::Edit,
            Diagram::Oscillator => Role::Brand,
            Diagram::LowPass => Role::Value,
            Diagram::Ads | Diagram::Adsr => Role::Peak,
            Diagram::Modulation => Role::Meter,
            Diagram::Stereo => Role::Edit,
            _ => return,
        };
        let chart = Area {
            x: pad,
            y: y + pad,
            width: split - pad,
            height: h - 2 * pad - caption - 1,
        };
        if panel.diagram == Diagram::WaveSelector {
            self.ink = Role::Face;
            self.fill(chart.x, chart.y, chart.width, chart.height);
            self.symbol(
                home.symbol.drawing(),
                Area {
                    x: chart.x + pad,
                    width: chart.width - 2 * pad,
                    ..chart
                },
                accent,
            );
        } else {
            self.panel_scope(chart, panel, accent);
        }
        self.ink = Role::Strip;
        self.fill(pad, bottom - caption, split - pad, caption);
        if large {
            self.typeset(
                Area {
                    x: pad,
                    y: bottom - caption,
                    width: split - pad,
                    height: caption,
                },
                &format!("{}  {}", selected.label, selected.value),
                Face::Title,
                accent,
                Align::Center,
            );
        } else {
            self.ink = Role::Value;
            self.portrait_text(pad, split - pad, bottom - caption + 1, &selected.value, 1);
        }
        let left = split + pad;
        if panel.rotary_controls {
            self.analog_strip(home, panel, left, accent);
            return;
        }
        let span = w - left - pad;
        let count = home.tiles.len();
        for (i, tile) in home.tiles.iter().enumerate() {
            let x = left + i * span / count;
            let width = left + (i + 1) * span / count - x;
            let mid = x + width / 2;
            let active = i == home.selected;
            let top = y + pad;
            let height = bottom - caption - top - 1;
            let cap = (width / 4).clamp(4, 8).min(height / 2);
            let half = (width / 3).clamp(3, 10);
            let offset = height - cap - panel.levels[i].at(height - cap);
            self.ink = if active { Role::Face } else { Role::Background };
            self.fill(x, top, width - 1, height);
            let steps = panel.steps[i];
            if steps >= 2 {
                let selected_step = panel.levels[i].at(steps - 1);
                let pitch = height / steps;
                let button_height = (pitch - 1).min(half + 1);
                for step in 0..steps {
                    let row = top + (steps - step - 1) * pitch + (pitch - button_height) / 2;
                    self.ink = if step == selected_step {
                        accent
                    } else {
                        Role::Rule
                    };
                    self.fill(mid - half, row, 2 * half + 1, button_height);
                    if step != selected_step && button_height > 2 {
                        self.ink = Role::Strip;
                        self.fill(mid - half + 1, row + 1, 2 * half - 1, button_height - 2);
                    }
                }
            } else {
                self.ink = if active { accent } else { Role::Rule };
                self.fill(mid, top + 1, 1, height - 2);
                if large {
                    for mark in 0..=8 {
                        self.ink = if mark % 4 == 0 {
                            Role::Rule
                        } else {
                            Role::Track
                        };
                        let tick = if mark % 4 == 0 { 3 } else { 1 };
                        self.fill(
                            mid - 2 - tick,
                            top + cap / 2 + mark * (height - cap) / 8,
                            tick,
                            1,
                        );
                    }
                }
                self.ink = if active { accent } else { Role::Label };
                self.fill(mid - half, top + offset, 2 * half + 1, cap);
                self.ink = Role::Background;
                self.fill(mid - half + 1, top + offset + cap / 2, 2 * half - 1, 1);
            }
            if active {
                self.ink = accent;
                self.fill(x, bottom - caption, width - usize::from(large), caption);
            }
            let ink = if active {
                Role::OnFocus
            } else {
                Role::Secondary
            };
            if large {
                let font_height = caption.min(width * 3 / 5);
                self.typeset(
                    Area {
                        x,
                        y: bottom - caption + (caption - font_height) / 2,
                        width: width - 1,
                        height: font_height,
                    },
                    &tile.label,
                    Face::Label,
                    ink,
                    Align::Center,
                );
            } else {
                self.ink = ink;
                let size = super::footer::condensed_width(&tile.label);
                if tile.label.len() > 1 && size < width && tile.label.is_ascii() {
                    self.condensed_text(x + (width - size) / 2, bottom - caption + 2, &tile.label);
                } else {
                    self.portrait_text(x, width - 1, bottom - caption + 1, &tile.label, 1);
                }
            }
        }
    }
}
