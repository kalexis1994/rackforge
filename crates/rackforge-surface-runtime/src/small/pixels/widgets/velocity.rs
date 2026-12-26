use super::{Area, Canvas, Role};
use crate::small::VelocityHandle;
use rackforge_midi_api::velocity_curve::VelocityCurve;

impl Canvas {
    /// Sample the host curve at display resolution. Connect steep runs so
    /// even an almost vertical bend stays continuous on a one-bit display.
    pub(super) fn velocity_curve(
        &mut self,
        area: Area,
        curve: VelocityCurve,
        handle: VelocityHandle,
    ) {
        let curve = curve.sanitised();
        let left = area.x + 3;
        let width = area.width - 7;
        let height = area.height - 7;
        let bottom = area.y + 3 + height;
        self.ink = Role::Face;
        self.fill(area.x, area.y, area.width, area.height);
        self.ink = Role::Tick;
        for step in 1..4 {
            for dx in (0..=width).step_by(4) {
                self.fill(left + dx, bottom - step * height / 4, 1, 1);
            }
        }
        let point = |input: u8, output: u8| {
            (
                left + (input as usize * width + 63) / 127,
                bottom - (output as usize * height + 63) / 127,
            )
        };
        let anchors = [
            point(0, curve.low),
            point(curve.mid_input, curve.mid_output),
            point(127, curve.high),
        ];
        let focused = match handle {
            VelocityHandle::Floor => 0,
            VelocityHandle::Ceiling => 2,
            _ => 1,
        };
        let (fx, fy) = anchors[focused];
        self.ink = Role::Edit;
        if handle == VelocityHandle::BendInput {
            for y in (area.y + 2..=bottom).step_by(2) {
                self.fill(fx, y, 1, 1);
            }
        } else {
            for x in (left..=left + width).step_by(2) {
                self.fill(x, fy, 1, 1);
            }
        }
        let mut previous = anchors[0].1;
        for dx in 0..=width {
            let value = curve.evaluate(dx as f64 / width as f64);
            let y = bottom - (value * height as f64).round() as usize;
            self.ink = Role::Brand;
            self.fill(left + dx, y.min(previous), 1, 1 + y.abs_diff(previous));
            previous = y;
        }
        self.ink = Role::Label;
        for (x, y) in anchors {
            self.fill(x - 1, y - 1, 3, 3);
        }
        self.ink = Role::Background;
        self.fill(fx - 3, fy - 3, 7, 7);
        self.ink = Role::Value;
        self.fill(fx - 2, fy - 2, 5, 5);
        self.ink = Role::OnFocus;
        self.fill(fx - 1, fy - 1, 3, 3);
    }
}
