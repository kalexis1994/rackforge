use super::{Area, Canvas, Role, Strip};
use crate::small::mixer::{Decibels, Meter};

fn segment_color(index: usize, length: usize) -> Role {
    if index * 100 >= length * 95 {
        Role::Peak
    } else if index * 100 >= length * 82 {
        Role::Value
    } else {
        Role::Meter
    }
}

impl Canvas {
    pub(super) fn stereo_pair(&mut self, area: Area, strip: &Strip) {
        let gap = if area.width >= 14 { 2 } else { 1 };
        let width = (area.width - gap) / 2;
        for (side, meter) in strip.meters.iter().enumerate() {
            let x = area.x + side * (width + gap);
            let height = area.height;
            self.ink = Role::Track;
            self.fill(x, area.y, width, height);
            let bottom = area.y + height;
            let bar = meter.rms.pixels(height);
            let step = if height >= 48 { 4 } else { 3 };
            for offset in 0..bar {
                if offset % step == step - 1 {
                    continue;
                }
                self.ink = segment_color(offset, height);
                self.fill(x, bottom - 1 - offset, width, 1);
            }
            if meter.peak.clipped() {
                self.ink = Role::Peak;
                self.fill(x, area.y, width, 3);
                self.ink = Role::OnFocus;
                self.fill(x + width / 2, area.y + 1, 1, 1);
            } else if let Some(offset) = peak_tick(meter.peak, height) {
                self.ink = Role::Label;
                self.fill(x, bottom - offset, width, 1);
            }
        }
    }

    pub(super) fn horizontal_meter(&mut self, area: Area, meter: Meter) {
        self.ink = Role::Track;
        self.fill(area.x, area.y, area.width, area.height);
        for offset in 0..meter.rms.pixels(area.width) {
            if offset % 4 == 3 {
                continue;
            }
            self.ink = segment_color(offset, area.width);
            self.fill(area.x + offset, area.y, 1, area.height);
        }
        if meter.peak.clipped() {
            self.ink = Role::Peak;
            self.fill(area.x + area.width - 3, area.y, 3, area.height);
            self.ink = Role::OnFocus;
            self.fill(area.x + area.width - 2, area.y + area.height / 2, 1, 1);
        } else if let Some(offset) = peak_tick(meter.peak, area.width) {
            self.ink = Role::Label;
            self.fill(area.x + offset - 1, area.y, 1, area.height);
        }
    }
}

fn peak_tick(peak: Decibels, length: usize) -> Option<usize> {
    let tick = peak.pixels(length);
    (tick > 0).then_some(tick)
}
