use std::time::Duration;

/// Tenths of a dBFS. Keep headroom beyond 0 dB for the clip flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Decibels(i16);

impl Decibels {
    const FLOOR: Self = Self(-600);
    pub(crate) fn from_amplitude(value: f32) -> Self {
        if !value.is_finite() || value <= 0.0 {
            return Self::FLOOR;
        }
        let tenths = (200.0 * value.log10()).round() as i16;
        Self(if value >= 1.0 {
            tenths.max(0)
        } else {
            tenths.clamp(-600, -1)
        })
    }
    pub(crate) fn clipped(self) -> bool {
        self.0 >= 0
    }
    pub(crate) fn label(self) -> String {
        if self == Self::FLOOR {
            return "-INF".into();
        }
        format!("{:.1}", self.0 as f32 / 10.0)
    }
    /// Reserve the top two thirds of the scale for -24..0 dBFS.
    pub(crate) fn pixels(self, height: usize) -> usize {
        let units = if self.0 < -240 {
            (self.0 + 600) as usize
        } else {
            360 + 3 * (self.0.min(0) + 240) as usize
        };
        (height * units + 540) / 1080
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Meter {
    pub(crate) rms: Decibels,
    pub(crate) peak: Decibels,
}

impl Meter {
    pub(super) const SILENT: Self = Self {
        rms: Decibels::FLOOR,
        peak: Decibels::FLOOR,
    };
    pub(super) fn read(rms: f32, peak: f32) -> Self {
        Self {
            rms: Decibels::from_amplitude(rms),
            peak: Decibels::from_amplitude(peak.max(rms)),
        }
    }
}

#[derive(Default)]
pub(super) struct PeakHold {
    amplitude: f32,
    until: Duration,
    last: Duration,
}

impl PeakHold {
    pub(super) fn update(&mut self, now: Duration, rms: f32, peak: f32) -> Meter {
        let elapsed = now.saturating_sub(self.last.max(self.until));
        if !elapsed.is_zero() {
            self.amplitude *= 10.0_f32.powf(-elapsed.as_secs_f32()); // 20 dB per second
        }
        if peak.is_finite() && peak >= self.amplitude {
            self.amplitude = peak;
            self.until = now + Duration::from_millis(900);
        }
        self.last = now;
        Meter::read(rms, self.amplitude)
    }
}
