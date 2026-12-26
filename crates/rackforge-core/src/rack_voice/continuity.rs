//! Continuous Live playback. Only the foreground rack gets new attacks,
//! hardware audio and controller links. Older racks run from their own
//! voices and internal feedback until release and decay.
mod keys;

use super::{RackCapture, RackEngine, RenderPool, RenderTelemetry};
use crate::parameter_link::ControlLayers;
use anyhow::Result;
use keys::Keys;
use rackforge_midi_api::IngressMidiEvent;
use std::sync::Arc;

const MAX_OUTGOING: usize = 2;
const SILENCE_PEAK: f32 = 0.00001;

pub struct Layer<'a> {
    engine: RackEngine<'a>,
    keys: Keys,
    played: bool,
    released_frames: u64,
    quiet_frames: u64,
    finished: bool,
}

impl Layer<'_> {
    fn release(&mut self, event: IngressMidiEvent) {
        if self.keys.unrelated_release(event) {
            return;
        }
        self.keys.observe(event);
        // Reapply this rack's original input transforms, but never run a
        // second set of MIDI learn bindings for the same gesture.
        self.engine.route_performance(event);
    }
}

pub struct RackStage<'a> {
    active: Option<Box<Layer<'a>>>,
    // Oldest first, so repeated notes across a switch pair FIFO.
    retiring: [Option<Box<Layer<'a>>>; MAX_OUTGOING],
    scratch: Vec<f32>,
    sample_rate: u64,
}

impl<'a> RackStage<'a> {
    pub fn new(engine: RackEngine<'a>, sample_rate: u32) -> Self {
        let scratch = vec![0.; engine.max_frames * 2];
        Self {
            active: Some(Box::new(Layer {
                engine,
                keys: Keys::new(),
                played: false,
                released_frames: 0,
                quiet_frames: 0,
                finished: false,
            })),
            retiring: Default::default(),
            scratch,
            sample_rate: u64::from(sample_rate.max(1)),
        }
    }

    pub fn engine_mut(&mut self) -> &mut RackEngine<'a> {
        &mut self.active.as_mut().expect("active rack").engine
    }

    /// Called only inside a confirmed exchange. The previous stage, including
    /// any excess layers, goes back through the control side of the handoff.
    pub fn inherit(&mut self, previous: &mut Self) {
        let Some(old) = previous.active.as_ref() else {
            return;
        };
        let incoming = self.active.as_mut().expect("new stage");
        for pedal in old.keys.pedals() {
            incoming.release(pedal);
        }
        // Prefer a held voice over a decaying effect, then prefer recency.
        let mut selected = [false; MAX_OUTGOING + 1];
        let mut remaining = MAX_OUTGOING;
        for held in [true, false] {
            for (offset, entry) in previous
                .retiring
                .iter()
                .chain([&previous.active])
                .rev()
                .enumerate()
            {
                let index = MAX_OUTGOING - offset;
                if remaining == 0 {
                    break;
                }
                if let Some(layer) = entry
                    && !layer.finished
                    && layer.played
                    && layer.keys.sounding() == held
                {
                    selected[index] = true;
                    remaining -= 1;
                }
            }
        }
        let mut next = 0;
        for (index, entry) in previous
            .retiring
            .iter_mut()
            .chain([&mut previous.active])
            .enumerate()
        {
            if selected[index] {
                self.retiring[next] = entry.take();
                next += 1;
            }
        }
    }

    /// A new control link or conductor may claim a key that was already
    /// sounding. The old owner still needs its release in that case.
    pub fn release_previous(&mut self, event: IngressMidiEvent) -> bool {
        let [status, key, value] = event.packet.data;
        let family = status & 0xf0;
        if event.packet.length >= 3 {
            if family == 0x80 || (family == 0x90 && value == 0) {
                for layer in self.retiring.iter_mut().flatten() {
                    if !layer.finished && layer.keys.owns(event) {
                        layer.release(event);
                        return true;
                    }
                }
            } else if family == 0xb0 && matches!(key, 64 | 120 | 121 | 123) {
                for layer in self.retiring.iter_mut().flatten() {
                    if !layer.finished && layer.keys.has_channel(event) {
                        layer.release(event);
                    }
                }
            }
        }
        false
    }

    pub fn route(&mut self, event: IngressMidiEvent, layers: &mut ControlLayers) {
        if self.release_previous(event) {
            return;
        }
        let [status, _, value] = event.packet.data;
        let family = status & 0xf0;
        let active = self.active.as_mut().expect("active rack");
        if active.keys.unrelated_release(event) {
            active.engine.route_held(event, layers);
            return;
        }
        active.keys.observe(event);
        if family == 0x90 && value > 0 {
            active.played = true;
            active.quiet_frames = 0;
        }
        active.engine.route(event, None, layers);
    }

    pub fn reset(&mut self) {
        let active = self.active.as_mut().expect("active rack");
        active.engine.reset();
        active.keys.clear();
        active.played = false;
        for old in self.retiring.iter_mut().flatten() {
            old.finished = true;
        }
    }

    /// A full retirement queue keeps ownership here until the next block.
    pub fn reclaim(
        &mut self,
        mut send: impl FnMut(Box<Layer<'a>>) -> std::result::Result<(), Box<Layer<'a>>>,
    ) {
        for entry in &mut self.retiring {
            if entry.as_ref().is_some_and(|layer| layer.finished)
                && let Err(layer) = send(entry.take().unwrap())
            {
                *entry = Some(layer);
                break;
            }
        }
    }

    pub fn render(
        &mut self,
        pool: &mut RenderPool,
        telemetry: &Arc<RenderTelemetry>,
        frames: u32,
        deadline_ns: u64,
        capture: Option<RackCapture<'_>>,
        output: &mut [f32],
    ) -> Result<()> {
        let active = self.active.as_mut().expect("active rack");
        active
            .engine
            .render(pool, telemetry, frames, deadline_ns, capture, output)?;
        if active.keys.sounding() || output.iter().any(|v| v.abs() > SILENCE_PEAK) {
            active.quiet_frames = 0;
            active.played = true;
        } else if active.played {
            active.quiet_frames += u64::from(frames);
            if active.quiet_frames >= 2 * self.sample_rate {
                active.played = false;
            }
        }
        let scratch = &mut self.scratch[..output.len()];
        for layer in self.retiring.iter_mut().flatten().filter(|l| !l.finished) {
            if layer
                .engine
                .render(pool, telemetry, frames, deadline_ns, None, scratch)
                .is_err()
            {
                layer.finished = true;
                continue;
            }
            mix_release(layer, self.sample_rate, scratch, output);
        }
        Ok(())
    }
}

fn mix_release(layer: &mut Layer<'_>, rate: u64, source: &[f32], output: &mut [f32]) {
    let held = layer.keys.sounding();
    let limit = rate * 8;
    let fade = (rate / 25).max(1);
    for (input, mix) in source
        .as_chunks::<2>()
        .0
        .iter()
        .zip(output.as_chunks_mut::<2>().0)
    {
        let left = limit.saturating_sub(layer.released_frames);
        let gain = if held {
            1.
        } else {
            left.min(fade) as f32 / fade as f32
        };
        mix[0] += input[0] * gain;
        mix[1] += input[1] * gain;
        if !held {
            layer.released_frames += 1;
            if input[0].abs().max(input[1].abs()) < SILENCE_PEAK {
                layer.quiet_frames += 1;
            } else {
                layer.quiet_frames = 0;
            }
        }
    }
    // A delay may be completely quiet between repeats.
    layer.finished = !held && (layer.released_frames >= limit || layer.quiet_frames >= rate * 2);
}
