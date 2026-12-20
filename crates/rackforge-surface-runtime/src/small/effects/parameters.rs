use super::{EffectPage, EffectsFrame, max_frequency};
use rackforge_dsp::effects::FilterMode;

impl EffectsFrame {
    pub fn enabled(&self) -> bool {
        match self.page {
            EffectPage::Equalizer => self.settings.eq_enabled,
            EffectPage::Filter => self.settings.filter_enabled,
            EffectPage::Compressor => self.settings.compressor_enabled,
            EffectPage::Spectrum => !self.spectrum.frozen,
        }
    }

    pub fn filter_name(&self) -> &'static str {
        match self.settings.filter.mode {
            FilterMode::LowPass => "LOW PASS",
            FilterMode::HighPass => "HIGH PASS",
            FilterMode::BandPass => "BAND PASS",
            FilterMode::Notch => "NOTCH",
        }
    }

    pub fn short_title(&self) -> String {
        match self.page {
            EffectPage::Equalizer => format!("EQ{}", self.band + 1),
            EffectPage::Filter => match self.settings.filter.mode {
                FilterMode::LowPass => "LP",
                FilterMode::HighPass => "HP",
                FilterMode::BandPass => "BP",
                FilterMode::Notch => "NOTCH",
            }
            .into(),
            EffectPage::Compressor => "COMP".into(),
            EffectPage::Spectrum => if self.spectrum.frozen { "HOLD" } else { "FFT" }.into(),
        }
    }

    pub(super) fn cycle_mode(&mut self) {
        use FilterMode::*;
        let mode = &mut self.settings.filter.mode;
        *mode = match *mode {
            LowPass => HighPass,
            HighPass => BandPass,
            BandPass => Notch,
            Notch => LowPass,
        };
    }

    pub fn fields(&self) -> Vec<(&'static str, String)> {
        let band = self.settings.bands[self.band];
        let filter = self.settings.filter;
        let comp = self.settings.compressor;
        let spectrum = &self.spectrum;
        let db = |value: i16| format!("{:+.1}DB", value as f32 / 10.0);
        let quality = |q: u16| format!("{:.2}", q as f32 / 100.0);
        match self.page {
            EffectPage::Equalizer => vec![
                ("GAIN", db(band.gain_tenths)),
                ("FREQ", format!("{}HZ", band.hz)),
                ("Q", quality(band.q_hundredths)),
            ],
            EffectPage::Filter => vec![
                ("CUT", format!("{}HZ", filter.hz)),
                ("Q", quality(filter.q_hundredths)),
            ],
            EffectPage::Compressor => vec![
                ("THR", format!("{}DB", comp.threshold_db)),
                ("RATIO", format!("{:.1}:1", comp.ratio_tenths as f32 / 10.0)),
                ("ATK", format!("{}MS", comp.attack_ms)),
                ("REL", format!("{}MS", comp.release_ms)),
                ("KNEE", format!("{}DB", comp.knee_db)),
                ("MAKE", db(comp.makeup_tenths)),
            ],
            EffectPage::Spectrum => vec![
                ("FREQ", format!("{}HZ", spectrum.cursor_hz(self.rate))),
                ("LEVEL", level(spectrum.levels[spectrum.selected])),
                ("PEAK", level(spectrum.peaks[spectrum.selected])),
            ],
        }
    }

    pub fn description(&self) -> String {
        let status = if self.page == EffectPage::Spectrum {
            if self.spectrum.frozen {
                "FROZEN"
            } else {
                "LIVE"
            }
        } else if self.enabled() {
            "ON"
        } else {
            "OFF"
        };
        let mut result = format!("{} {status}", self.short_title());
        for (i, (label, value)) in self.fields().iter().enumerate() {
            result.push_str(if i == self.selected {
                if self.editing { " EDIT " } else { " > " }
            } else {
                "  "
            });
            result.push_str(&format!("{label} {value}"));
        }
        if self.page == EffectPage::Compressor {
            result.push_str(&format!(
                "  GR {:.1}DB",
                self.reduction_tenths as f32 / 10.0
            ));
        }
        result
    }

    pub(super) fn adjust(&mut self, delta: i16, fine: bool) {
        let step = |normal, small| if fine { small } else { normal };
        let adjust = |v: u16, normal: i16, small: i16, min: u16, max: u16| {
            v.saturating_add_signed(delta * step(normal, small))
                .clamp(min, max)
        };
        let frequency = |hz: u32| {
            let target = if fine {
                hz.saturating_add_signed(delta as i32)
            } else {
                (hz as f64 * 2f64.powf(delta as f64 / 12.0)).round() as u32
            };
            target.clamp(20, max_frequency(self.rate))
        };
        let band = &mut self.settings.bands[self.band];
        let filter = &mut self.settings.filter;
        let comp = &mut self.settings.compressor;
        match self.page {
            EffectPage::Equalizer => match self.selected {
                0 => band.gain_tenths = (band.gain_tenths + delta * step(5, 1)).clamp(-180, 180),
                1 => band.hz = frequency(band.hz),
                _ => band.q_hundredths = adjust(band.q_hundredths, 10, 1, 20, 1200),
            },
            EffectPage::Filter => match self.selected {
                0 => filter.hz = frequency(filter.hz),
                _ => filter.q_hundredths = adjust(filter.q_hundredths, 10, 1, 20, 1200),
            },
            EffectPage::Compressor => match self.selected {
                0 => comp.threshold_db = (comp.threshold_db + delta).clamp(-60, 0),
                1 => comp.ratio_tenths = adjust(comp.ratio_tenths, 5, 1, 10, 200),
                2 => comp.attack_ms = adjust(comp.attack_ms, 5, 1, 1, 200),
                3 => comp.release_ms = adjust(comp.release_ms, 25, 1, 10, 2000),
                4 => comp.knee_db = adjust(comp.knee_db, 1, 1, 0, 24),
                _ => {
                    comp.makeup_tenths = (comp.makeup_tenths + delta * step(5, 1)).clamp(-120, 120)
                }
            },
            EffectPage::Spectrum => {}
        }
    }
}

fn level(db: i16) -> String {
    if db <= super::spectrum::FLOOR {
        "<-90DB".into()
    } else {
        format!("{db}DB")
    }
}
