use super::{Band, Filter, FilterMode, max_frequency};
use std::f64::consts::TAU;

/// Normalized numerator and denominator, shared by the response plot and stereo processor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub numerator: [f64; 3],
    pub feedback: [f64; 2],
}

impl Biquad {
    fn terms(hz: u32, q_hundredths: u16, rate: u32) -> (f64, f64) {
        let omega = TAU * hz.clamp(20, max_frequency(rate)) as f64 / rate.max(100) as f64;
        (
            omega.cos(),
            omega.sin() * 50.0 / q_hundredths.clamp(10, 2000) as f64,
        )
    }

    fn normalized(b: [f64; 3], c: f64, alpha: f64) -> Self {
        let a0 = 1.0 + alpha;
        Self {
            numerator: b.map(|v| v / a0),
            feedback: [-2.0 * c / a0, (1.0 - alpha) / a0],
        }
    }

    pub fn bell(band: Band, rate: u32) -> Self {
        let (c, alpha) = Self::terms(band.hz, band.q_hundredths, rate);
        let gain = 10f64.powf(band.gain_tenths.clamp(-180, 180) as f64 / 400.0);
        Self::normalized(
            [1.0 + alpha * gain, -2.0 * c, 1.0 - alpha * gain],
            c,
            alpha / gain,
        )
    }

    pub fn filter(filter: Filter, rate: u32) -> Self {
        let (c, alpha) = Self::terms(filter.hz, filter.q_hundredths, rate);
        let numerator = match filter.mode {
            FilterMode::LowPass => [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            FilterMode::HighPass => [(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0],
            FilterMode::BandPass => [alpha, 0.0, -alpha],
            FilterMode::Notch => [1.0, -2.0 * c, 1.0],
        };
        Self::normalized(numerator, c, alpha)
    }

    pub fn magnitude_db(self, hz: f64, rate: u32) -> f64 {
        let (sin, cos) = (TAU * hz / rate.max(100) as f64).sin_cos();
        let power = |[a, b, c]: [f64; 3]| ((a + c) * cos + b).powi(2) + ((a - c) * sin).powi(2);
        let [a1, a2] = self.feedback;
        10.0 * (power(self.numerator) / power([1.0, a1, a2]))
            .max(1e-12)
            .log10()
    }
}
