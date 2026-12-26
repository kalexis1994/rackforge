use super::{Area, Canvas, EffectsFrame, Role, vertical};

impl Canvas {
    pub(super) fn spectrum_plot(&mut self, area: Area, frame: &EffectsFrame) {
        let area = self.frequency_grid(area, frame.rate, (-90, 0, &[0, -18, -36, -54, -72, -90]));
        let spectrum = &frame.spectrum;
        let bins = spectrum.levels.len();
        let count = bins.min(area.width / 3);
        let bottom = area.y + area.height;
        let y = |db: i16| vertical(area, db as f64, -90.0, 0.0);
        for i in 0..count {
            let first = i * bins / count;
            let end = (i + 1) * bins / count;
            let selected = (first..end).contains(&spectrum.selected);
            let max = |levels: &[i16]| {
                if selected {
                    levels[spectrum.selected]
                } else {
                    *levels[first..end].iter().max().unwrap()
                }
            };
            let level = max(&spectrum.levels);
            let peak = max(&spectrum.peaks);
            let x = area.x + i * area.width / count;
            let width = area.x + (i + 1) * area.width / count - x - 1;
            if selected {
                self.ink = Role::Track;
                self.fill(x, area.y, width, area.height);
                self.ink = Role::Value;
                self.fill(x - 1, area.y, width + 2, 1);
                self.fill(x + width / 2, area.y + 1, 1, 2);
            }
            for row in y(level)..bottom - 1 {
                self.ink = if selected {
                    Role::Value
                } else if row <= y(-6) {
                    Role::Peak
                } else if row <= y(-18) {
                    Role::Value
                } else if row <= y(-36) {
                    Role::Meter
                } else if row <= y(-60) {
                    Role::Brand
                } else {
                    Role::Edit
                };
                self.fill(x, row, width, 1);
            }
            if peak > -90 {
                self.ink = if peak >= 0 { Role::Peak } else { Role::Label };
                self.fill(x, y(peak).saturating_sub(2).max(area.y), width, 1);
            }
        }
    }
}
