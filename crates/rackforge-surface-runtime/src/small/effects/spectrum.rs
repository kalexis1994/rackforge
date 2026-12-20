//! One complex FFT packs the two real channels. Unpack before taking the
//! maximum so a stereo signal with opposite polarity never disappears.
use rackforge_dsp::effects::max_frequency;
use std::f32::consts::TAU;

/// Keep the bin spacing below 12 Hz at every supported desktop rate.
pub(super) fn window_size(rate: u32) -> usize {
    match rate {
        ..=48_000 => 4096,
        48_001..=96_000 => 8192,
        96_001..=192_000 => 16_384,
        _ => 32_768,
    }
}

pub(super) const BINS: usize = 64;
pub(super) const FLOOR: i16 = -90;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spectrum {
    pub levels: [i16; BINS],
    pub peaks: [i16; BINS],
    pub selected: usize,
    pub frozen: bool,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self {
            levels: [FLOOR; BINS],
            peaks: [FLOOR; BINS],
            selected: 36,
            frozen: false,
        }
    }
}

pub(crate) fn frequency(position: f64, rate: u32) -> f64 {
    20.0 * (max_frequency(rate) as f64 / 20.0).powf(position)
}

impl Spectrum {
    pub fn cursor_hz(&self, rate: u32) -> u32 {
        frequency(self.selected as f64 / (BINS - 1) as f64, rate).round() as u32
    }

    pub(super) fn update(&mut self, levels: [i16; BINS]) {
        self.levels = levels;
        for (peak, level) in self.peaks.iter_mut().zip(levels) {
            *peak = (*peak).max(level);
        }
    }

    pub(super) fn analyze(&mut self, frames: &[[f32; 2]], rate: u32) {
        if self.frozen {
            return;
        }
        let size = window_size(rate);
        let mut bins = vec![[0.0; 2]; size];
        let count = frames.len().min(size);
        for (i, frame) in frames[frames.len() - count..].iter().enumerate() {
            let index = size - count + i;
            let window = 0.5 - 0.5 * (TAU * index as f32 / size as f32).cos();
            let reversed = index.reverse_bits() >> (usize::BITS - size.ilog2());
            bins[reversed] = frame.map(|v| if v.is_finite() { v * window } else { 0.0 });
        }
        transform(&mut bins);
        let amplitude = |bin: usize| {
            let [a, b] = bins[bin];
            let [c, d] = bins[size - bin];
            let left = (a + c).hypot(b - d);
            let right = (b + d).hypot(c - a);
            left.max(right) * 2.0 / size as f32
        };
        // Use the strongest line inside each logarithmic band. At the bass
        // end neighboring display bands can share a single FFT line.
        self.update(std::array::from_fn(|i| {
            let edge = |offset: f64| {
                let hz = frequency(
                    ((i as f64 + offset) / (BINS - 1) as f64).clamp(0.0, 1.0),
                    rate,
                );
                (hz * size as f64 / rate as f64).clamp(1.0, (size / 2 - 1) as f64)
            };
            let first = edge(-0.5).ceil() as usize;
            let end = edge(0.5).ceil() as usize;
            let peak = if first == end {
                amplitude(edge(0.0).round() as usize)
            } else {
                (first..end).map(amplitude).fold(0.0, f32::max)
            };
            ((20.0 * peak.log10()).round() as i16).clamp(FLOOR, 12)
        }));
    }
}

fn transform(bins: &mut [[f32; 2]]) {
    for stage in 1..=bins.len().ilog2() {
        let size = 1 << stage;
        let (sin, cos) = (-TAU / size as f32).sin_cos();
        for block in bins.chunks_exact_mut(size) {
            let (mut real, mut imaginary) = (1.0, 0.0);
            let (even, odd) = block.split_at_mut(size / 2);
            for (a, b) in even.iter_mut().zip(odd) {
                let x = real * b[0] - imaginary * b[1];
                let y = imaginary * b[0] + real * b[1];
                *b = [a[0] - x, a[1] - y];
                a[0] += x;
                a[1] += y;
                (real, imaginary) = (real * cos - imaginary * sin, real * sin + imaginary * cos);
            }
        }
    }
}
