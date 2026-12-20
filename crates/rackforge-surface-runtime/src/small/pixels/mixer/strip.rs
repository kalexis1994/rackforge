use super::{Area, Canvas, Role, Strip};

impl Canvas {
    pub(super) fn channel_strip(&mut self, area: Area, strip: &Strip, selected: bool) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let tall = height >= 64;
        let accent = if strip.muted {
            Role::Peak
        } else if strip.solo {
            Role::Value
        } else {
            Role::Focus
        };
        self.ink = if selected {
            Role::Face
        } else {
            Role::Background
        };
        self.fill(x + 1, y, width - 1, height);
        self.ink = if selected { accent } else { Role::Strip };
        self.fill(x + 1, y + 1, width - 2, 9);
        self.ink = if selected {
            Role::OnFocus
        } else if strip.excluded {
            Role::Tick
        } else {
            Role::Label
        };
        if !selected && (strip.muted || strip.solo) {
            self.ink = accent;
        }
        self.label_in(x + 1, width - 2, y + 2, &strip.name, 1);
        if !tall && strip.solo {
            self.ink = Role::Value;
            self.fill(x + 1, y + 10, width - 2, 1);
        }
        self.pan_line(x + 4, y + 13, width - 8, strip.pan);
        let footer = if tall {
            21
        } else if height >= 45 {
            10
        } else {
            0
        };
        let track = Area {
            x: x + 2,
            y: y + 17,
            width: width - 4,
            height: height - 18 - footer,
        };
        let pair_width = ((track.width * 2 / 5).min(21)) | 1;
        if strip.excluded || strip.muted {
            self.ink = Role::Track;
            self.fill(track.x, track.y, pair_width, track.height);
            self.ink = if strip.muted {
                Role::Peak
            } else {
                Role::Secondary
            };
            let glyph = if strip.muted { b'M' } else { b'-' };
            self.glyph(
                track.x + pair_width / 2 - 2,
                track.y + (track.height - 7) / 2,
                glyph,
                1,
            );
        } else {
            self.stereo_pair(
                Area {
                    width: pair_width,
                    ..track
                },
                strip,
            );
        }
        self.mini_fader(
            Area {
                x: track.x + pair_width + 2,
                width: track.width - pair_width - 2,
                ..track
            },
            strip.level,
            selected,
        );
        if footer > 0 {
            self.ink = if selected {
                Role::Value
            } else {
                Role::Secondary
            };
            self.label_in(x, width, y + height - footer + 1, &strip.db_label(), 1);
        }
        if tall {
            let mid = x + width / 2;
            for (left, glyph, active, color) in [
                (mid - 14, b'M', strip.muted, Role::Peak),
                (mid + 1, b'S', strip.solo, Role::Value),
            ] {
                self.ink = if active { color } else { Role::Track };
                self.fill(left, y + height - 10, 13, 9);
                self.ink = if active {
                    Role::OnFocus
                } else {
                    Role::Secondary
                };
                self.glyph(left + 4, y + height - 9, glyph, 1);
            }
        }
    }

    pub(super) fn pan_line(&mut self, x: usize, y: usize, width: usize, pan: i16) {
        let center = x + width / 2;
        let position = x + (width - 1) * (1000 + pan) as usize / 2000;
        self.ink = Role::Track;
        self.fill(x, y, width, 1);
        self.ink = Role::Tick;
        for mark in [x, center, x + width - 1] {
            self.fill(mark, y - 1, 1, 3);
        }
        self.ink = if pan < 0 {
            Role::Brand
        } else if pan > 0 {
            Role::Edit
        } else {
            Role::Label
        };
        self.fill(center.min(position), y, center.abs_diff(position) + 1, 1);
        self.fill(position - 1, y - 1, 3, 3);
    }

    fn mini_fader(&mut self, area: Area, level: u16, selected: bool) {
        let center = area.x + area.width / 2;
        let half_height = if area.height >= 32 { 3 } else { 2 };
        let half_width = ((area.width - 3) / 2).clamp(4, 9);
        let bottom = area.y + area.height - 1 - half_height;
        let travel = area.height - 2 * half_height - 1;
        let thumb = bottom - travel * level as usize / 1000;
        self.ink = Role::Track;
        self.fill(center - 1, area.y, 3, area.height);
        self.ink = Role::Tick;
        let divisions = if area.height >= 32 { 8 } else { 4 };
        for step in 0..=divisions {
            let length = if step % 2 == 0 { 3 } else { 2 };
            let row = bottom - step * travel / divisions;
            self.fill(center - length - 2, row, length, 1);
            self.fill(center + 3, row, length, 1);
        }
        self.ink = if selected {
            Role::Brand
        } else {
            Role::Secondary
        };
        self.fill(center, thumb, 1, bottom - thumb + 1);
        self.ink = if selected { Role::Value } else { Role::Label };
        self.fill(
            center - half_width + 1,
            thumb - half_height,
            half_width * 2 - 1,
            half_height * 2 + 1,
        );
        self.fill(
            center - half_width,
            thumb - half_height + 1,
            half_width * 2 + 1,
            half_height * 2 - 1,
        );
        self.ink = Role::OnFocus;
        self.fill(center - half_width + 1, thumb, half_width * 2 - 1, 1);
    }
}
