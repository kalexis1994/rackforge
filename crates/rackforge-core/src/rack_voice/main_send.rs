//! Optional live trims for the final stereo sends. Inter-slot cables and
//! plugin state are unaffected. Only the control thread constructs handles.
use super::RackEngine;
use rackforge_audio_api::OutputMeter;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
};

#[derive(Default)]
struct Shared {
    target: AtomicU32,
    meter_request: AtomicU32,
    power: AtomicU64,
    peaks: OutputMeter,
}

pub struct MainSendControl {
    pub slot_id: String,
    pub initial_level: u16,
    pub initial_pan: i16,
    shared: Arc<Shared>,
}

impl MainSendControl {
    /// One word keeps level and balance coherent across a block boundary.
    pub fn set_mix(&self, level: u16, pan: i16) {
        let target = u32::from(level.min(1000)) | (((pan.clamp(-1000, 1000) + 1000) as u32) << 16);
        self.shared.target.store(target, Relaxed);
    }

    /// Smoothed RMS and the maximum sample since the previous read, L/R.
    pub fn take_levels(&self) -> ([f32; 2], [f32; 2]) {
        self.shared.meter_request.fetch_add(1, Relaxed);
        let power = self.shared.power.load(Relaxed);
        let rms = [power as u32, (power >> 32) as u32].map(|bits| f32::from_bits(bits).sqrt());
        let peaks = self.shared.peaks.take();
        (rms, [peaks.left_peak, peaks.right_peak])
    }
}

pub(super) struct MainSend {
    shared: Arc<Shared>,
    gain: [f32; 2],
    destination: [f32; 2],
    ramp_frames: usize,
    remaining: usize,
    meter_request: u32,
    meter_frames: usize,
    integration_frames: f32,
    power: [f32; 2],
}

impl RackEngine<'_> {
    /// Call once before transferring this rack to the audio thread.
    pub fn attach_main_sends(&mut self, sample_rate: u32) -> Vec<MainSendControl> {
        let mut controls = Vec::new();
        self.main_sends = self
            .voices
            .iter()
            .map(|voice| {
                if !voice.sends_to_main {
                    return None;
                }
                let (send, control) =
                    MainSend::new(voice.slot_id.clone(), voice.level, voice.pan, sample_rate);
                controls.push(control);
                Some(send)
            })
            .collect();
        controls
    }
}

impl MainSend {
    fn new(slot_id: String, level: f32, pan: f32, sample_rate: u32) -> (Self, MainSendControl) {
        let shared = Arc::new(Shared::default());
        let gain = gains(level, pan);
        let control = MainSendControl {
            slot_id,
            initial_level: (level * 1000.0).round() as u16,
            initial_pan: (pan * 1000.0).round() as i16,
            shared: Arc::clone(&shared),
        };
        control.set_mix(control.initial_level, control.initial_pan);
        (
            Self {
                shared,
                gain,
                destination: gain,
                ramp_frames: (sample_rate as usize / 200).max(1),
                remaining: 0,
                meter_request: 0,
                meter_frames: 0,
                integration_frames: sample_rate as f32 * 0.3,
                power: [0.0; 2],
            },
            control,
        )
    }

    pub(super) fn silence_meter(&mut self) {
        self.power = [0.0; 2];
        self.shared.power.store(0, Relaxed);
    }

    pub(super) fn mix(&mut self, output: &mut [f32], source: &[f32]) {
        let target = self.shared.target.load(Relaxed);
        let level = (target & 0xffff) as f32 / 1000.0;
        let pan = ((target >> 16) as f32 - 1000.0) / 1000.0;
        let next = gains(level, pan);
        if next != self.destination {
            self.destination = next;
            self.remaining = self.ramp_frames;
        }
        // After the preview stops polling, keep the trim but return to
        // the usual mixing loop without metering or per-sample branches.
        let request = self.shared.meter_request.load(Relaxed);
        if request != self.meter_request {
            self.meter_request = request;
            self.meter_frames = (2.0 * self.integration_frames) as usize;
        }
        if self.meter_frames == 0 && self.remaining == 0 {
            super::mix_rack_slot(output, source, 2, level, pan);
            return;
        }
        let (input_frames, _) = source.as_chunks::<2>();
        let (output_frames, _) = output.as_chunks_mut::<2>();
        let frames = output_frames.len();
        self.meter_frames = self.meter_frames.saturating_sub(frames);
        let mut sum = [0.0; 2];
        let mut peak = [0.0_f32; 2];
        for (input, out) in input_frames.iter().zip(output_frames) {
            if self.remaining > 0 {
                for (gain, target) in self.gain.iter_mut().zip(self.destination) {
                    *gain += (target - *gain) / self.remaining as f32;
                }
                self.remaining -= 1;
            }
            for side in 0..2 {
                let sample = input[side] * self.gain[side];
                out[side] += sample;
                if sample.is_finite() {
                    peak[side] = peak[side].max(sample.abs());
                    sum[side] += sample * sample;
                }
            }
        }
        let denominator = self.integration_frames + frames as f32;
        for (power, sum) in self.power.iter_mut().zip(sum) {
            *power += (sum - *power * frames as f32) / denominator;
            if *power < 1e-12 || !power.is_finite() {
                *power = 0.0;
            }
        }
        if self.meter_frames == 0 {
            self.silence_meter();
            return;
        }
        let [left, right] = self.power.map(f32::to_bits);
        self.shared
            .power
            .store(u64::from(left) | (u64::from(right) << 32), Relaxed);
        self.shared.peaks.observe_stereo(peak[0], peak[1]);
    }
}

fn gains(level: f32, pan: f32) -> [f32; 2] {
    [level * (1.0 - pan.max(0.0)), level * (1.0 + pan.min(0.0))]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metering_preserves_the_original_mix_and_does_not_clip_overload_readings() {
        let (mut send, control) = MainSend::new("lead".into(), 0.8, -0.5, 48000);
        control.take_levels();
        let source = [1.5, -1.0, 0.5, 2.0];
        let mut expected = [0.1; 4];
        let mut actual = expected;
        super::super::mix_rack_slot(&mut expected, &source, 2, 0.8, -0.5);
        send.mix(&mut actual, &source);
        assert_eq!(expected, actual);
        let (rms, peak) = control.take_levels();
        assert_eq!(peak, [1.2, 0.8]);
        assert!(rms[0] > rms[1] && rms[1] > 0.0);
        assert_eq!(control.take_levels().1, [0.0; 2]);
        send.silence_meter();
        assert_eq!(control.take_levels().0, [0.0; 2]);
    }

    #[test]
    fn a_closed_meter_keeps_the_mix_without_accumulating_peaks() {
        let (mut send, control) = MainSend::new("kit".into(), 0.5, 0.0, 1000);
        let mut output = [0.0; 4];
        send.mix(&mut output, &[1.0; 4]);
        assert_eq!(output, [0.5; 4]);
        assert_eq!(control.take_levels(), ([0.0; 2], [0.0; 2]));
        send.mix(&mut output, &[1.0; 4]);
        assert_eq!(control.take_levels().1, [0.5; 2]);
        send.mix(&mut [0.0; 1200], &[0.0; 1200]);
        send.mix(&mut output, &[1.0; 4]);
        assert_eq!(control.take_levels(), ([0.0; 2], [0.0; 2]));
        assert_eq!(output, [1.5; 4]);
    }

    #[test]
    fn gain_changes_ramp_across_blocks_and_reach_silence() {
        let (mut send, control) = MainSend::new("lead".into(), 1.0, 0.0, 1000);
        control.set_mix(0, 0);
        let mut first = [0.0; 4];
        send.mix(&mut first, &[1.0; 4]);
        assert!(1.0 > first[0] && first[0] > first[2]);
        let mut second = [0.0; 8];
        send.mix(&mut second, &[1.0; 8]);
        assert_eq!(&second[4..], &[0.0; 4]);
        control.set_mix(1000, 1000);
        let mut out = [0.0; 12];
        send.mix(&mut out, &[1.0; 12]);
        assert_eq!(&out[10..], &[0.0, 1.0]);
    }
}
