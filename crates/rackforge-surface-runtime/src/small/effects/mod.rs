//! Temporary master processing. The gallery owns a separate panel with synthetic levels.
mod parameters;
mod spectrum;
#[cfg(test)]
mod tests;

use super::{Body, Section, SmallScreen, SoftKey, Viewport};
use crate::{Input, move_wrapped};
use rackforge_dsp::effects::{MasterEffects, max_frequency};
pub use spectrum::Spectrum;
pub(crate) use spectrum::frequency;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectPage {
    Equalizer,
    Filter,
    Compressor,
    Spectrum,
}

impl EffectPage {
    fn next(self) -> Self {
        match self {
            Self::Equalizer => Self::Filter,
            Self::Filter => Self::Compressor,
            Self::Compressor => Self::Spectrum,
            Self::Spectrum => Self::Equalizer,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Equalizer => "PARAMETRIC EQ",
            Self::Filter => "RESONANT FILTER",
            Self::Compressor => "COMPRESSOR",
            Self::Spectrum => "SPECTRUM",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectsFrame {
    pub page: EffectPage,
    pub settings: MasterEffects,
    pub rate: u32,
    pub band: usize,
    pub selected: usize,
    pub editing: bool,
    pub input_db: i16,
    pub reduction_tenths: u16,
    pub spectrum: Spectrum,
}

#[derive(Clone)]
pub struct EffectsPanel {
    frame: EffectsFrame,
    original: Option<MasterEffects>,
    demo: bool,
}

impl EffectsPanel {
    pub fn offline(viewport: Viewport) -> SmallScreen {
        Self::message(viewport, "NO AUDIO")
    }

    pub fn message(viewport: Viewport, detail: &str) -> SmallScreen {
        SmallScreen {
            viewport,
            title: "MASTER FX".into(),
            section: Section::Effects,
            stage: None,
            feedback: None,
            body: Body::Message {
                first: detail.into(),
                second: String::new(),
            },
            keys: [SoftKey::Unavailable; 4],
        }
    }

    pub fn new(rate: u32) -> Self {
        let rate = rate.max(100);
        let mut settings = MasterEffects::default();
        let limit = max_frequency(rate);
        for band in &mut settings.bands {
            band.hz = band.hz.min(limit);
        }
        settings.filter.hz = settings.filter.hz.min(limit);
        Self {
            frame: EffectsFrame {
                page: EffectPage::Equalizer,
                settings,
                rate,
                band: 0,
                selected: 0,
                editing: false,
                input_db: -90,
                reduction_tenths: 0,
                spectrum: Default::default(),
            },
            original: None,
            demo: false,
        }
    }

    pub fn settings(&self) -> MasterEffects {
        self.frame.settings
    }

    pub fn spectrum_window(&self) -> usize {
        spectrum::window_size(self.frame.rate)
    }

    pub fn wants_spectrum(&self) -> bool {
        self.frame.page == EffectPage::Spectrum && !self.frame.spectrum.frozen
    }

    pub fn analyze(&mut self, frames: &[[f32; 2]]) {
        if self.wants_spectrum() {
            self.frame.spectrum.analyze(frames, self.frame.rate);
        }
    }

    pub fn set_meter(&mut self, input_db: i16, reduction_tenths: u16) {
        self.frame.input_db = input_db;
        self.frame.reduction_tenths = reduction_tenths;
    }

    pub(super) fn demo() -> Self {
        let mut panel = Self::new(48000);
        panel.demo = true;
        let fx = &mut panel.frame.settings;
        fx.eq_enabled = true;
        fx.filter_enabled = true;
        fx.compressor_enabled = true;
        for (band, gain) in fx.bands.iter_mut().zip([65, -80, 95, -40]) {
            band.gain_tenths = gain;
        }
        fx.filter.q_hundredths = 320;
        panel.sample_demo(0.0);
        panel
    }

    pub(super) fn sample_demo(&mut self, time: f32) {
        let input = -14.0 + 10.0 * (3.5 * time + 1.2).sin();
        let fx = self.frame.settings;
        let reduction = if fx.compressor_enabled {
            fx.compressor.reduction_db(input)
        } else {
            0.0
        };
        self.set_meter(input.round() as i16, (10.0 * reduction).round() as u16);
        if !self.frame.spectrum.frozen {
            let levels = std::array::from_fn(|i| {
                let x = i as f32;
                let envelope = -34.0 - 0.56 * x + 18.0 * (-((x - 16.0) / 9.0).powi(2)).exp();
                (envelope
                    + 9.0 * (x * 0.62 + time * 3.0).sin()
                    + 7.0 * (x * 2.46 - time * 6.0).cos()
                    + 6.0 * (x * 0.31 + time).cos())
                .round()
                .min(0.0) as i16
            });
            self.frame.spectrum.update(levels);
        }
    }

    pub(super) fn open(&mut self, page: EffectPage) {
        self.frame.page = page;
        self.frame.selected = 0;
    }

    /// Return true only when the gallery should return to its list.
    pub fn apply_input(&mut self, input: Input) -> bool {
        use Input::*;
        let frame = &mut self.frame;
        if let Some(original) = self.original {
            match input {
                EncoderLeft | EncoderRight | Button2 | Button3 => {
                    frame.adjust(
                        if matches!(input, EncoderLeft | Button2) {
                            -1
                        } else {
                            1
                        },
                        matches!(input, Button2 | Button3),
                    );
                    return false;
                }
                Button4 => frame.settings = original,
                Button1 | EncoderPress => {}
                _ => return false,
            }
            self.original = None;
            frame.editing = false;
            return false;
        }
        match input {
            Button3 => {
                frame.page = frame.page.next();
                frame.selected = 0;
            }
            Button4 if self.demo => return true,
            Button4 => {
                frame.settings.eq_enabled = false;
                frame.settings.filter_enabled = false;
                frame.settings.compressor_enabled = false;
            }
            _ if frame.page == EffectPage::Spectrum => {
                let spectrum = &mut frame.spectrum;
                match input {
                    Button1 | EncoderPress => spectrum.frozen = !spectrum.frozen,
                    Button2 => spectrum.peaks = spectrum.levels,
                    EncoderLeft => spectrum.selected = spectrum.selected.saturating_sub(1),
                    EncoderRight => {
                        spectrum.selected = (spectrum.selected + 1).min(spectrum.levels.len() - 1)
                    }
                    _ => {}
                }
            }
            EncoderLeft | EncoderRight => {
                let count = frame.fields().len();
                move_wrapped(
                    &mut frame.selected,
                    count,
                    if input == EncoderLeft { -1 } else { 1 },
                );
            }
            Button1 => {
                let fx = &mut frame.settings;
                let enabled = match frame.page {
                    EffectPage::Equalizer => &mut fx.eq_enabled,
                    EffectPage::Filter => &mut fx.filter_enabled,
                    EffectPage::Compressor => &mut fx.compressor_enabled,
                    EffectPage::Spectrum => unreachable!(),
                };
                *enabled = !*enabled;
            }
            Button2 if frame.page == EffectPage::Equalizer => {
                frame.band = (frame.band + 1) % frame.settings.bands.len()
            }
            Button2 if frame.page == EffectPage::Filter => frame.cycle_mode(),
            EncoderPress | Button2 => {
                self.original = Some(frame.settings);
                frame.editing = true;
            }
            _ => {}
        }
        false
    }

    pub fn screen(&self, viewport: Viewport) -> SmallScreen {
        let frame = &self.frame;
        let (first, second) = match frame.page {
            EffectPage::Equalizer => (SoftKey::Power(frame.settings.eq_enabled), SoftKey::Band),
            EffectPage::Filter => (SoftKey::Power(frame.settings.filter_enabled), SoftKey::Mode),
            EffectPage::Compressor => (
                SoftKey::Power(frame.settings.compressor_enabled),
                SoftKey::Edit,
            ),
            EffectPage::Spectrum => (SoftKey::Freeze(frame.spectrum.frozen), SoftKey::ClearPeaks),
        };
        // Inactive meters must not invalidate a retained or frozen frame.
        let mut visible = frame.clone();
        if frame.page != EffectPage::Compressor || !frame.enabled() {
            visible.input_db = -90;
            visible.reduction_tenths = 0;
        }
        if frame.page != EffectPage::Spectrum {
            visible.spectrum = Spectrum::default();
        }
        SmallScreen {
            viewport,
            title: frame.page.title().into(),
            section: Section::Effects,
            stage: None,
            feedback: None,
            body: Body::Effects(Box::new(visible)),
            keys: if frame.editing {
                SoftKey::EDIT
            } else {
                [
                    first,
                    second,
                    SoftKey::View,
                    if self.demo {
                        SoftKey::Back
                    } else {
                        SoftKey::Dry
                    },
                ]
            },
        }
    }
}
