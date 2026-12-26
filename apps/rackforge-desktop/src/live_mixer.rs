//! Desktop-only monitor and temporary main-send controls for the staged rack.
use rackforge_core::rack_voice::{MainSendControl, RackEngine};
use rackforge_performance_api::RackDefinition;
use rackforge_surface_runtime::{
    Input,
    small::{Mixer, MixerChannel, SmallScreen, Viewport},
};
use std::time::{Duration, Instant};

mod surface;
pub(super) use surface::MixTarget;

pub(super) struct LiveMixer {
    pickup: surface::Pickup,
    sends: Vec<MainSendControl>,
    mixer: Mixer,
    started: Instant,
    last_read: Option<Duration>,
}

impl LiveMixer {
    pub(super) fn attach(
        engine: &mut RackEngine<'_>,
        rack: &RackDefinition,
        sample_rate: u32,
    ) -> Option<Self> {
        let sends = engine.attach_main_sends(sample_rate);
        let channels = sends
            .iter()
            .map(|send| {
                let id = send.slot_id.rsplit('/').next().unwrap_or_default();
                let name = rack
                    .slots
                    .iter()
                    .find(|slot| slot.id.as_str() == id && send.slot_id.matches('/').count() == 1)
                    .map_or(id, |slot| slot.name.as_str());
                MixerChannel::new(name, send.initial_level, send.initial_pan)
            })
            .collect();
        Some(Self {
            pickup: Default::default(),
            sends,
            mixer: Mixer::new(channels)?,
            started: Instant::now(),
            last_read: None,
        })
    }

    pub(super) fn screen(&mut self, viewport: Viewport, input: Option<Input>) -> SmallScreen {
        let now = self.started.elapsed();
        let previous = self.last_read.replace(now);
        let stale = previous.is_none_or(|at| now.saturating_sub(at) > Duration::from_secs(1));
        // Do not replay old peaks or apply a gesture from a retired rack.
        if stale {
            self.mixer.clear_peaks();
        }
        for (channel, send) in self.mixer.channels_mut().iter_mut().zip(&self.sends) {
            let (rms, peak) = send.take_levels();
            channel.observe(now, rms, if stale { rms } else { peak });
        }
        if let Some(input) = input
            && previous.is_some()
        {
            self.mixer.apply_input(input);
            for (channel, send) in self.mixer.channels().iter().zip(&self.sends) {
                let (level, pan) = channel.output();
                send.set_mix(level, pan);
            }
        }
        self.mixer.screen(viewport)
    }
}
