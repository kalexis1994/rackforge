use super::{Area, Canvas, Role};
use crate::small::Waveform;

impl Canvas {
    pub(super) fn waveform(&mut self, area: Area, shape: Waveform) {
        self.plot_grid(area);
        let cycles = if area.width >= 48 { 2.0 } else { 1.0 };
        let center = area.y + area.height / 2;
        let amplitude = (area.height / 2 - 3) as f64;
        let width = area.width - 5;
        let mut previous = None;
        self.ink = Role::Edit;
        for x in 0..=width {
            let phase = (cycles * x as f64 / width as f64).fract();
            let sample = match shape {
                Waveform::Sine => (phase * std::f64::consts::TAU).sin(),
                Waveform::Saw => 2.0 * phase - 1.0,
                Waveform::Square => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Waveform::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            };
            let point = (
                area.x + 2 + x,
                (center as f64 - sample * amplitude).round() as usize,
            );
            if let Some(start) = previous {
                self.trace(start, point, false, area.height >= 32);
            }
            previous = Some(point);
        }
    }
}
