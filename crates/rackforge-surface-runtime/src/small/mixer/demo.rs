use super::{Meter, Mixer, MixerBank, MixerChannel};
use std::time::Duration;

impl Mixer {
    pub(in crate::small) fn demo() -> Self {
        let channels = [
            ("Keys", 820, -180),
            ("Bass", 730, 0),
            ("Pads", 610, 420),
            ("Lead", 900, 140),
            ("Kit", 760, -80),
            ("Vox", 680, 200),
        ]
        .into_iter()
        .map(|(name, level, pan)| MixerChannel::new(name, level, pan))
        .collect();
        let mut mixer = Self::new(channels).expect("The gallery has channels");
        mixer.demo = true;
        mixer
    }
}

impl MixerBank {
    /// Reconstruct the last 900 ms of the rhythmic sample at any frame
    /// so polling or switching display sizes cannot change the peak hold.
    pub(crate) fn sample_demo(&mut self, elapsed: Duration) {
        if !self.demo {
            return;
        }
        let tick = (elapsed.as_millis() / 60 % 4096) as usize;
        for (offset, strip) in self.strips.iter_mut().enumerate() {
            let index = self.first + offset;
            let level = strip.audible_level() as f32 / 1000.0;
            let pan = strip.pan as f32 / 1000.0;
            for (side, gain) in [level * (1.0 - pan.max(0.0)), level * (1.0 + pan.min(0.0))]
                .into_iter()
                .enumerate()
            {
                let signal = |age: usize| {
                    let time = (tick + 4096 - age) % 4096;
                    let beat = (time + index * 7 + side * 3) % [8, 16, 32, 16, 8, 32][index];
                    let attack = (-0.16 * beat as f32).exp();
                    let wave =
                        0.5 + 0.5 * (time as f32 * 0.17 + index as f32 * 1.7 + side as f32).sin();
                    gain * (0.06 + 0.94 * attack) * (0.35 + 0.65 * wave)
                };
                let peak = (0..=15).map(signal).fold(0.0_f32, f32::max) * 1.35;
                strip.meters[side] = Meter::read(signal(0) * 0.78, peak);
            }
        }
    }
}
