//! Shared units and transfer functions for the audio host and control surfaces.
mod processor;
mod response;
pub use processor::{MasterProcessor, PreparedEffects};
#[cfg(test)]
mod tests;
pub use response::Biquad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub hz: u32,
    pub gain_tenths: i16,
    pub q_hundredths: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode {
    LowPass,
    HighPass,
    BandPass,
    Notch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    pub mode: FilterMode,
    pub hz: u32,
    pub q_hundredths: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compressor {
    pub threshold_db: i16,
    pub ratio_tenths: u16,
    pub attack_ms: u16,
    pub release_ms: u16,
    pub makeup_tenths: i16,
    pub knee_db: u16,
}

impl Compressor {
    /// Positive attenuation before makeup, with a quadratic soft knee.
    pub fn reduction_db(self, input_db: f32) -> f32 {
        let over = input_db - self.threshold_db as f32;
        let knee = self.knee_db as f32;
        let slope = 1.0 - 10.0 / self.ratio_tenths.max(10) as f32;
        if over <= -knee * 0.5 {
            0.0
        } else if over >= knee * 0.5 {
            slope * over
        } else {
            slope * (over + knee * 0.5).powi(2) / (2.0 * knee)
        }
    }

    pub fn output_db(self, input_db: f32) -> f32 {
        input_db - self.reduction_db(input_db) + self.makeup_tenths as f32 * 0.1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MasterEffects {
    pub eq_enabled: bool,
    pub bands: [Band; 4],
    pub filter_enabled: bool,
    pub filter: Filter,
    pub compressor_enabled: bool,
    pub compressor: Compressor,
}

impl Default for MasterEffects {
    fn default() -> Self {
        Self {
            eq_enabled: false,
            bands: [100, 480, 2400, 9500].map(|hz| Band {
                hz,
                gain_tenths: 0,
                q_hundredths: 100,
            }),
            filter_enabled: false,
            filter: Filter {
                mode: FilterMode::LowPass,
                hz: 4200,
                q_hundredths: 100,
            },
            compressor_enabled: false,
            compressor: Compressor {
                threshold_db: -18,
                ratio_tenths: 40,
                attack_ms: 10,
                release_ms: 150,
                makeup_tenths: 0,
                knee_db: 6,
            },
        }
    }
}

pub fn max_frequency(sample_rate: u32) -> u32 {
    (sample_rate.saturating_mul(49) / 100).clamp(21, 20_000)
}
