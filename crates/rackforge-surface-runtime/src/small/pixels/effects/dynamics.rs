use super::{Area, Canvas, EffectsFrame, Role, vertical};

impl Canvas {
    pub(super) fn dynamics_plot(&mut self, mut area: Area, frame: &EffectsFrame) {
        let comp = frame.settings.compressor;
        let wide = area.width >= 96 && area.height >= 28;
        let meter_width = if wide { 38 } else { 9 };
        area.width -= meter_width + 3;
        area = self.decibel_scale(area, -60, 6, &[0, -12, -24, -36, -48, -60]);
        let x = |db: f32| {
            area.x
                + ((area.width - 1) as f32 * ((db + 60.0) / 60.0).clamp(0.0, 1.0)).round() as usize
        };
        let y = |db: f32| vertical(area, db as f64, -60.0, 6.0);
        self.ink = Role::Face;
        self.fill(area.x, area.y, area.width, area.height);
        let threshold = x(comp.threshold_db as f32);
        let mut previous = None;
        for i in 0..area.width {
            let input = 60.0 * i as f32 / (area.width - 1) as f32 - 60.0;
            let col = area.x + i;
            let row = y(comp.output_db(input));
            self.ink = Role::Track;
            self.fill(col, row.min(y(input)), 1, row.abs_diff(y(input)));
            if i % 3 == 0 {
                self.ink = Role::Tick;
                self.fill(col, y(input), 1, 1);
            }
            if let Some(last) = previous {
                self.ink = if !frame.enabled() {
                    Role::Secondary
                } else if col < threshold {
                    Role::Brand
                } else {
                    Role::Edit
                };
                self.trace(last, (col, row), false, area.height > 55);
            }
            previous = Some((col, row));
        }
        self.ink = Role::Value;
        for row in (area.y..area.y + area.height).step_by(3) {
            self.fill(threshold, row, 1, 1);
        }
        if frame.enabled() && frame.input_db >= -60 {
            let input = frame.input_db as f32;
            let output = input + (comp.makeup_tenths as f32 - frame.reduction_tenths as f32) * 0.1;
            let r = if wide { 3 } else { 2 };
            self.node(
                x(input).clamp(area.x + r, area.x + area.width - r - 1),
                y(output).clamp(area.y + r, area.y + area.height - r - 1),
                Role::Meter,
                r,
            );
        }
        let left = area.x + area.width + 3;
        self.ink = Role::Strip;
        self.fill(left, area.y, meter_width, area.height);
        let reduction = frame.reduction_tenths as usize;
        if wide {
            self.ink = Role::Secondary;
            self.text(left + 4, area.y + 3, "GR", 2, 1);
            self.ink = Role::Value;
            let value = format!("{:.1}", reduction as f32 / 10.0);
            self.text(left + 3, area.y + area.height - 10, &value, value.len(), 1);
        }
        for row in 0..area.height {
            let level = 240 * row / area.height;
            self.ink = if level >= reduction {
                Role::Track
            } else if level >= 120 {
                Role::Peak
            } else if level >= 60 {
                Role::Value
            } else {
                Role::Meter
            };
            if row % 4 != 3 {
                self.fill(left + meter_width - 7, area.y + row, 6, 1);
            }
        }
    }
}
