use super::{Area, Canvas, EffectPage, EffectsFrame, Role, vertical};
use crate::small::effects::frequency;
use rackforge_dsp::effects::{Biquad, max_frequency};

fn column(area: Area, hz: u32, rate: u32) -> usize {
    let position = (hz as f64 / 20.0).ln() / (max_frequency(rate) as f64 / 20.0).ln();
    area.x + ((area.width - 1) as f64 * position.clamp(0.0, 1.0)).round() as usize
}

impl Canvas {
    pub(super) fn decibel_scale(
        &mut self,
        mut area: Area,
        low: i16,
        high: i16,
        labels: &[i16],
    ) -> Area {
        if area.width >= 100 && area.height >= 52 {
            self.ink = Role::Secondary;
            for &db in labels {
                let y = vertical(area, db as f64, low as f64, high as f64)
                    .saturating_sub(2)
                    .clamp(area.y, area.y + area.height - 5);
                let label = db.to_string();
                self.mini_label(area.x + 12 - label.len() * 4, y, &label, label.len());
            }
            area.x += 15;
            area.width -= 15;
        }
        area
    }

    pub(super) fn frequency_grid(
        &mut self,
        mut area: Area,
        rate: u32,
        scale: (i16, i16, &[i16]),
    ) -> Area {
        let labels = area.height >= 48;
        if labels {
            area.height -= 9;
        }
        area = self.decibel_scale(area, scale.0, scale.1, scale.2);
        self.ink = Role::Face;
        self.fill(area.x, area.y, area.width, area.height);
        let mut last = area.x;
        for (hz, label) in [
            (50, "50"),
            (100, "100"),
            (200, "200"),
            (500, "500"),
            (1000, "1K"),
            (2000, "2K"),
            (5000, "5K"),
            (10000, "10K"),
        ] {
            if hz >= max_frequency(rate) {
                break;
            }
            let x = column(area, hz, rate);
            if area.height >= 25 || matches!(hz, 100 | 1000 | 10000) {
                self.guide(area, x);
            }
            if labels && x >= last + label.len() * 2 && x + label.len() * 2 < area.x + area.width {
                self.ink = Role::Secondary;
                self.mini_label(
                    x - label.len() * 2,
                    area.y + area.height + 2,
                    label,
                    label.len(),
                );
                last = x + label.len() * 2 + 5;
            }
        }
        area
    }

    pub(super) fn response_plot(&mut self, area: Area, frame: &EffectsFrame) {
        let eq = frame.page == EffectPage::Equalizer;
        let scale: (i16, i16, &[i16]) = if eq {
            (-20, 20, &[18, 9, 0, -9, -18])
        } else {
            (-42, 24, &[18, 0, -18, -36])
        };
        let area = self.frequency_grid(area, frame.rate, scale);
        let bands = frame.settings.bands;
        let filter = frame.settings.filter;
        let bells = bands.map(|band| Biquad::bell(band, frame.rate));
        let resonant = Biquad::filter(filter, frame.rate);
        let response = |hz| {
            if eq {
                bells.iter().map(|b| b.magnitude_db(hz, frame.rate)).sum()
            } else {
                resonant.magnitude_db(hz, frame.rate)
            }
        };
        let (floor, ceiling) = (scale.0 as f64, scale.1 as f64);
        let y = |db| vertical(area, db, floor, ceiling);
        let zero = y(0.0);
        let selected_hz = if eq { bands[frame.band].hz } else { filter.hz };
        let focus = column(area, selected_hz, frame.rate);
        let mut previous = None;
        for i in 0..area.width {
            let x = area.x + i;
            let hz = frequency(i as f64 / (area.width - 1) as f64, frame.rate);
            let db = response(hz);
            let row = y(db);
            self.ink = Role::Track;
            self.fill(x, row.min(zero), 1, row.abs_diff(zero));
            if i % 4 < 2 {
                self.ink = Role::Secondary;
                self.fill(x, zero, 1, 1);
            }
            if let Some(last) = previous {
                self.ink = if !frame.enabled() {
                    Role::Secondary
                } else if db < -0.1 {
                    Role::Edit
                } else {
                    Role::Brand
                };
                self.trace(last, (x, row), false, area.height > 55);
            }
            previous = Some((x, row));
        }
        self.ink = if frame.editing {
            Role::Edit
        } else {
            Role::Value
        };
        for row in (area.y..area.y + area.height).step_by(3) {
            self.fill(focus, row, 1, 1);
        }
        let radius = if area.height >= 30 { 3 } else { 2 };
        let mut mark = |hz, selected| {
            let r = if selected { radius } else { radius - 1 };
            let x = column(area, hz, frame.rate).clamp(area.x + r, area.x + area.width - r - 1);
            let row = y(response(hz as f64)).clamp(area.y + r, area.y + area.height - r - 1);
            self.node(x, row, if selected { Role::Value } else { Role::Label }, r);
        };
        if eq {
            for (i, band) in bands.iter().enumerate() {
                if i != frame.band {
                    mark(band.hz, false);
                }
            }
        }
        mark(selected_hz, true);
    }
}
