use super::{Biquad, Compressor, MasterEffects};
use crate::{StereoFrame, StereoProcessor};

#[derive(Clone, Copy, PartialEq)]
struct Dynamics {
    settings: Compressor,
    attack: f32,
    release: f32,
}

/// Prepared on the control thread. Disabled sections consume no filter slots.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct PreparedEffects {
    filters: [Option<Biquad>; 5],
    dynamics: Option<Dynamics>,
}

impl PreparedEffects {
    pub fn new(settings: MasterEffects, rate: u32) -> Self {
        let mut result = Self::default();
        if settings.eq_enabled {
            for (slot, band) in result.filters.iter_mut().zip(settings.bands) {
                if band.gain_tenths != 0 {
                    *slot = Some(Biquad::bell(band, rate));
                }
            }
        }
        if settings.filter_enabled {
            result.filters[4] = Some(Biquad::filter(settings.filter, rate));
        }
        if settings.compressor_enabled {
            let mut comp = settings.compressor;
            comp.makeup_tenths = comp.makeup_tenths.clamp(-120, 120);
            comp.threshold_db = comp.threshold_db.clamp(-60, 0);
            comp.ratio_tenths = comp.ratio_tenths.clamp(10, 200);
            comp.knee_db = comp.knee_db.min(24);
            let coefficient = |ms: u16| -(-1000.0 / (rate.max(100) as f32 * ms as f32)).exp_m1();
            result.dynamics = Some(Dynamics {
                settings: comp,
                attack: coefficient(comp.attack_ms.clamp(1, 200)),
                release: coefficient(comp.release_ms.clamp(10, 2000)),
            });
        }
        result
    }
}

#[derive(Clone, Copy, Default)]
struct Delay {
    first: f64,
    second: f64,
}

impl Delay {
    fn process(&mut self, filter: Biquad, input: f64) -> f64 {
        let [b0, b1, b2] = filter.numerator;
        let [a1, a2] = filter.feedback;
        let output = input * b0 + self.first;
        self.first = input * b1 - output * a1 + self.second;
        self.second = input * b2 - output * a2;
        if self.first.abs() + self.second.abs() < 1e-30 {
            *self = Self::default();
        }
        output
    }
}

#[derive(Clone, Copy, Default)]
struct Chain {
    prepared: PreparedEffects,
    delays: [[Delay; 2]; 5],
    reduction: f32,
    detector: f32,
}

impl Chain {
    fn replace(&mut self, next: PreparedEffects) {
        for (i, slot) in next.filters.iter().enumerate() {
            if self.prepared.filters[i] != *slot {
                self.delays[i] = Default::default();
            }
        }
        if next.dynamics.is_none() {
            self.reduction = 0.0;
        }
        self.prepared = next;
    }

    fn run(&mut self, input: StereoFrame) -> StereoFrame {
        let mut left = input.left as f64;
        let mut right = input.right as f64;
        for (filter, delays) in self.prepared.filters.iter().zip(&mut self.delays) {
            if let Some(filter) = filter {
                left = delays[0].process(*filter, left);
                right = delays[1].process(*filter, right);
            }
        }
        let mut result = StereoFrame::new(left as f32, right as f32);
        self.detector = result.left.abs().max(result.right.abs());
        if let Some(dynamics) = self.prepared.dynamics {
            let settings = dynamics.settings;
            let input_db = 20.0 * self.detector.max(1e-8).log10();
            let target = settings.reduction_db(input_db);
            let speed = if target > self.reduction {
                dynamics.attack
            } else {
                dynamics.release
            };
            self.reduction += (target - self.reduction) * speed;
            if self.reduction < 1e-15 {
                self.reduction = 0.0;
            }
            let gain = 10f32.powf((settings.makeup_tenths as f32 * 0.1 - self.reduction) * 0.05);
            result.left *= gain;
            result.right *= gain;
        }
        result
    }
}

/// Keep at most two stable chains during a 10 ms crossfade. Rapid gestures
/// replace the pending target without interrupting a transition mid-sample.
pub struct MasterProcessor {
    active: Chain,
    previous: Chain,
    target: PreparedEffects,
    fade_frames: u32,
    remaining: u32,
    pending: bool,
}

impl MasterProcessor {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            active: Chain::default(),
            previous: Chain::default(),
            target: PreparedEffects::default(),
            fade_frames: (sample_rate / 100).max(1),
            remaining: 0,
            pending: false,
        }
    }

    pub fn set_target(&mut self, target: PreparedEffects) {
        self.target = target;
        self.pending = self.active.prepared != target;
    }

    pub fn bypassed(&self) -> bool {
        self.remaining == 0 && !self.pending && self.active.prepared == PreparedEffects::default()
    }

    pub fn detector_peak(&self) -> f32 {
        self.active.detector
    }
    pub fn reduction_db(&self) -> f32 {
        self.active.reduction
    }
}

impl StereoProcessor for MasterProcessor {
    fn reset(&mut self) {
        self.active = Chain {
            prepared: self.target,
            ..Default::default()
        };
        self.previous = Chain::default();
        self.remaining = 0;
        self.pending = false;
    }

    fn process(&mut self, input: StereoFrame) -> StereoFrame {
        if !input.left.is_finite() || !input.right.is_finite() {
            return StereoFrame::default();
        }
        if self.remaining == 0 && self.pending {
            self.previous = self.active;
            self.active.replace(self.target);
            self.remaining = self.fade_frames;
            self.pending = false;
        }
        let mut result = self.active.run(input);
        if self.remaining != 0 {
            let old = self.previous.run(input);
            let mix = self.remaining as f32 / self.fade_frames as f32;
            result.left += (old.left - result.left) * mix;
            result.right += (old.right - result.right) * mix;
            self.remaining -= 1;
        }
        if result.left.is_finite() && result.right.is_finite() {
            result
        } else {
            self.reset();
            StereoFrame::default()
        }
    }
}
