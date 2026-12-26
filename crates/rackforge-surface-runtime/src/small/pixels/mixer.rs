use super::{Area, Canvas, Role};
use crate::small::{
    MixerBank, Position,
    mixer::{Focus, Strip},
};

mod meters;
mod strip;

impl Canvas {
    pub(super) fn mixer(&mut self, bank: &MixerBank) {
        self.mixer_header(bank);
        let height = self.grid.body;
        let width = self.grid.width;
        let top = self.grid.top;
        if height < 32 {
            self.compact_channel(bank.current(), bank.focus);
        } else if bank.strips.len() == 1 {
            self.channel_detail(bank.current(), bank.focus);
        } else {
            let count = bank.strips.len();
            for (index, strip) in bank.strips.iter().enumerate() {
                let x = index * width / count;
                let right = (index + 1) * width / count;
                self.channel_strip(
                    Area {
                        x,
                        y: top,
                        width: right - x,
                        height,
                    },
                    strip,
                    index + bank.first == bank.selected,
                );
            }
        }
    }

    fn mixer_header(&mut self, bank: &MixerBank) {
        if self.context_width < self.grid.width {
            let current = bank.current();
            let value = if bank.focus == Focus::Pan {
                current.pan_label()
            } else {
                current.level_label()
            };
            self.section_context(&current.name, &value);
            return;
        }
        let current = bank.current();
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 8) / 2;
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        self.ink = Role::Rule;
        self.fill(0, height - 1, width, 1);
        let mut x = 1;
        if width >= 92 {
            let channel = if width >= 144 {
                format!("{:02}/{}", bank.selected + 1, bank.total)
            } else {
                format!("{:02}", bank.selected + 1)
            };
            self.ink = if bank.solo_active {
                Role::Value
            } else {
                Role::Focus
            };
            let badge = channel.len() * 6 + 3;
            self.fill(0, 0, badge, height - 1);
            self.ink = Role::OnFocus;
            self.text(2, y, &channel, channel.len(), 1);
            x = badge + 3;
        }
        let name = match bank.focus {
            Focus::Channel => current.name.as_str(),
            Focus::Level => "LEVEL",
            Focus::Pan => "PAN",
        };
        let value = match bank.focus {
            Focus::Pan => current.pan_label(),
            Focus::Level if width >= 128 => {
                format!("{} {} DB", current.level_label(), current.db_label())
            }
            _ if width >= 116 => format!("{} {}", current.level_label(), current.pan_label()),
            _ => current.level_label(),
        };
        let right = width - value.len() * 6 - 1;
        self.ink = Role::Value;
        self.text(right, y, &value, value.len(), 1);
        let flag = if current.muted {
            Some(("M", Role::Peak))
        } else if current.solo {
            Some(("S", Role::Value))
        } else if current.excluded {
            Some(("-", Role::Secondary))
        } else {
            None
        };
        if let Some((mark, color)) = flag {
            self.ink = color;
            self.fill(x, y.saturating_sub(1), 9, 9.min(height - 1));
            self.ink = Role::OnFocus;
            self.text(x + 2, y, mark, 1, 1);
            x += 12;
        }
        self.ink = Role::Label;
        self.text(x, y, name, (right - x - 1) / 6, 1);
    }

    fn compact_channel(&mut self, strip: &Strip, focus: Focus) {
        let width = self.grid.width;
        let y = self.grid.top;
        let h = self.grid.body;
        // Keep a clear pixel between the right meter and the slider in mono.
        let lane_height = ((h - 7) / 2).min(9);
        let inset = (h - 5 - 2 * lane_height) / 2;
        for (side, meter) in strip.meters.iter().enumerate() {
            self.horizontal_meter(
                Area {
                    x: 2,
                    y: y + inset + side * (lane_height + 1),
                    width: width - 4,
                    height: lane_height,
                },
                *meter,
            );
        }
        let slider_y = y + h - 3;
        if focus == Focus::Pan {
            self.pan_line(3, slider_y, width - 6, strip.pan);
        } else {
            let end = if width >= 96 {
                width * 2 / 3
            } else {
                width - 3
            };
            self.ink = Role::Rule;
            self.fill(3, slider_y, end - 3, 1);
            self.ink = Role::Value;
            self.fill(
                1 + (end - 4) * strip.level as usize / 1000,
                slider_y - 1,
                5,
                3,
            );
            if width >= 96 {
                self.pan_line(end + 6, slider_y, width - end - 9, strip.pan);
            }
        }
    }

    fn channel_detail(&mut self, strip: &Strip, focus: Focus) {
        let width = self.grid.width;
        let height = self.grid.body;
        let y = self.grid.top;
        let meter_width = (width / 6).clamp(14, 36);
        let pan_height = if height >= 52 { 18 } else { 7 };
        let channel_width = width - meter_width;
        self.stereo_pair(
            Area {
                x: 1,
                y: y + 2,
                width: meter_width - 2,
                height: height - 4,
            },
            strip,
        );
        let fader_width = (channel_width / 3).clamp(24, 56);
        self.fader(
            Area {
                x: meter_width,
                y: y + 1,
                width: fader_width,
                height: height - pan_height - 2,
            },
            Position::from_fraction(strip.level as f64 / 1000.0),
            Position::from_fraction(0.0),
        );
        let x = meter_width + fader_width;
        let area = width - x;
        let readout = if focus == Focus::Pan {
            strip.pan_label()
        } else {
            strip.level_label()
        };
        let show_peak = height >= 60 && area >= 72;
        let scale = (area / (readout.len() * 6))
            .min((height - pan_height - 10 - usize::from(show_peak) * 11) / 7)
            .clamp(1, 4);
        let text_y = y + (height - pan_height - 7 * scale - 10 - usize::from(show_peak) * 11) / 2;
        self.ink = Role::Label;
        self.label_in(x, area, text_y, &strip.name, 1);
        self.ink = Role::Value;
        self.label_in(x, area, text_y + 10, &readout, scale);
        if show_peak {
            let peaks = strip.meters.map(|m| m.peak);
            self.ink = if peaks.iter().any(|p| p.clipped()) {
                Role::Peak
            } else {
                Role::Secondary
            };
            let [left, right] = peaks.map(|db| db.label());
            let label = if area >= 120 {
                format!("PEAK L {left} R {right}")
            } else if area >= 96 {
                format!("L {left} R {right}")
            } else {
                format!("{left} {right}")
            };
            self.label_in(x, area, text_y + 13 + 7 * scale, &label, 1);
        }
        if pan_height == 18 {
            self.pan(
                Area {
                    x: meter_width,
                    y: y + height - 18,
                    width: channel_width,
                    height: 18,
                },
                Position::from_fraction((strip.pan as f64 + 1000.0) / 2000.0),
            );
        } else {
            self.pan_line(
                meter_width + 4,
                y + height - 4,
                channel_width - 8,
                strip.pan,
            );
        }
    }
}
