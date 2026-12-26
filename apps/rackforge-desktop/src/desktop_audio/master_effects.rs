//! One master insert per audio stream. Only the control thread reads the
//! recorder and computes spectra. Render publishes a single meter word.
use super::{AudioCommand, DesktopAudio, OutputRecorder};
use rackforge_dsp::{
    StereoFrame, StereoProcessor,
    effects::{MasterProcessor, PreparedEffects},
};
use rackforge_surface_runtime::{
    Input,
    small::{EffectsPanel, SmallScreen, Viewport},
};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

pub(super) struct Monitor {
    panel: EffectsPanel,
    meter: Arc<AtomicU32>,
}
pub(super) struct Insert {
    processor: MasterProcessor,
    meter: Arc<AtomicU32>,
}

pub(super) fn pair(rate: u32) -> (Monitor, Insert) {
    let meter = Arc::new(AtomicU32::default());
    (
        Monitor {
            panel: EffectsPanel::new(rate),
            meter: Arc::clone(&meter),
        },
        Insert {
            processor: MasterProcessor::new(rate),
            meter,
        },
    )
}

impl Insert {
    pub(super) fn set_target(&mut self, target: PreparedEffects) {
        self.processor.set_target(target);
    }

    pub(super) fn reset(&mut self) {
        self.processor.reset();
        self.meter.store(0, Ordering::Relaxed);
    }

    pub(super) fn process(&mut self, output: &mut [f32]) {
        if self.processor.bypassed() {
            return;
        }
        let mut peak = 0.0f32;
        for [left, right] in output.as_chunks_mut::<2>().0 {
            // Preserve the host's existing non-finite block diagnostics.
            if !left.is_finite() || !right.is_finite() {
                continue;
            }
            let frame = self.processor.process(StereoFrame::new(*left, *right));
            *left = frame.left;
            *right = frame.right;
            peak = peak.max(self.processor.detector_peak());
        }
        let input = (20.0 * peak.log10() + 90.0).round().clamp(0.0, 120.0) as u32;
        let reduction = (self.processor.reduction_db() * 10.0).round() as u32;
        self.meter
            .store((reduction << 16) | input, Ordering::Relaxed);
    }
}

impl Monitor {
    fn refresh(&mut self, recorder: &OutputRecorder) {
        let meter = self.meter.load(Ordering::Relaxed);
        self.panel
            .set_meter((meter as u16) as i16 - 90, (meter >> 16) as u16);
        if self.panel.wants_spectrum() {
            self.panel
                .analyze(&recorder.recent_stereo(self.panel.spectrum_window()));
        }
    }
}

impl DesktopAudio {
    pub(crate) fn effects_screen(
        &mut self,
        viewport: Viewport,
        input: Option<Input>,
    ) -> SmallScreen {
        if let Some(input) = input {
            let mut next = self.effects.panel.clone();
            next.apply_input(input);
            if next.settings() != self.effects.panel.settings() {
                let target = PreparedEffects::new(next.settings(), self.sample_rate);
                if self
                    .send_command(AudioCommand::SetMasterEffects(target))
                    .is_err()
                {
                    return EffectsPanel::message(viewport, "AUDIO BUSY");
                }
            }
            self.effects.panel = next;
        }
        self.effects.refresh(&self.recorder);
        self.effects.panel.screen(viewport)
    }
}

impl OutputRecorder {
    fn recent_stereo(&self, limit: usize) -> Vec<[f32; 2]> {
        let capacity = self.capacity_frames();
        let end = self.frames_written.load(Ordering::Acquire);
        let first = end.saturating_sub((limit as u64).min(capacity / 2));
        let frames = (first..end)
            .map(|index| {
                let offset = (index % capacity) as usize * 2;
                std::array::from_fn(|i| {
                    f32::from_bits(self.samples[offset + i].load(Ordering::Relaxed))
                })
            })
            .collect();
        // A suspended reader may have been overtaken by the writer.
        if self.frames_written.load(Ordering::Acquire) >= first + capacity {
            Vec::new()
        } else {
            frames
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rackforge_surface_runtime::small::Body;

    #[test]
    fn small_spectrum_reads_only_committed_stereo_frames_across_wrap() {
        let recorder = OutputRecorder::new(1000);
        for index in 0..recorder.capacity_frames() + 5 {
            recorder.record_frame(0, index as f32, -(index as f32));
            recorder.commit(1);
        }
        recorder.record_frame(0, 999.0, 888.0);
        let last = recorder.capacity_frames() as f32 + 4.0;
        assert_eq!(
            recorder.recent_stereo(2),
            vec![[last - 1.0, 1.0 - last], [last, -last]]
        );
    }

    #[test]
    fn small_insert_bypasses_until_enabled_and_publishes_reduction() {
        let (mut monitor, mut insert) = pair(48000);
        let mut output = vec![0.8; 9600];
        insert.process(&mut output);
        assert!(output.iter().all(|sample| *sample == 0.8));
        monitor.panel.apply_input(Input::Button3);
        monitor.panel.apply_input(Input::Button3);
        monitor.panel.apply_input(Input::Button1);
        insert.set_target(PreparedEffects::new(monitor.panel.settings(), 48000));
        insert.process(&mut output);
        assert!(output.last().unwrap() < &0.4);
        monitor.refresh(&OutputRecorder::new(48000));
        let Body::Effects(frame) = monitor.panel.screen(Viewport::KEYLAB).body else {
            panic!()
        };
        assert_eq!(frame.input_db, -2);
        assert!(frame.reduction_tenths > 100);
        insert.reset();
        assert_eq!(monitor.meter.load(Ordering::Relaxed), 0);
    }
}
