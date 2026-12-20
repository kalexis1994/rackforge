//! A silent, deterministic clock for the component gallery.
use super::{Boundary, ClipAction, ClipLauncher, ClipSession};
use crate::Input;
use std::time::Duration;

pub(in crate::small) struct ClipDemo {
    pub(in crate::small) cursor: ClipLauncher,
    pub(in crate::small) session: ClipSession,
    last: Option<Duration>,
    position: f64,
    due: [Option<f64>; rackforge_performance_api::MAX_PART_PATTERN_BINDINGS],
}

impl Default for ClipDemo {
    fn default() -> Self {
        let mut session = ClipSession::default();
        session.transport.running = true;
        session.transport.tenths = 1240;
        for (index, names) in [
            ["Pulse", "Shuffle", "Break", "Finale"],
            ["Sub", "Octaves", "", "Glide"],
            ["Glass", "", "Clouds", ""],
            ["Chords", "Stabs", "", ""],
            ["", "Echo", "", "Orbit"],
            ["Lead", "Answer", "Rise", ""],
            ["Noise", "", "", "Sweep"],
            ["", "", "", ""],
        ]
        .iter()
        .enumerate()
        {
            let lane = &mut session.lanes[index];
            lane.slots = names.map(|name| (!name.is_empty()).then(|| name.into()));
            lane.active = [0, 1, 2, 0, 1, 0, 3, 0][index];
            lane.playing = index < 4;
            lane.muted = index == 3;
        }
        Self {
            cursor: ClipLauncher {
                gallery: true,
                ..Default::default()
            },
            session,
            last: None,
            position: 0.0,
            due: Default::default(),
        }
    }
}

impl ClipDemo {
    pub(in crate::small) fn advance(&mut self, now: Duration) {
        let elapsed = now.saturating_sub(self.last.replace(now).unwrap_or(now));
        let clock = &mut self.session.transport;
        if !clock.running {
            return;
        }
        self.position += elapsed.as_secs_f64() * f64::from(clock.tenths) / 600.0;
        clock.bar = self.position as u64 / u64::from(clock.beats) + 1;
        clock.beat = (self.position as u64 % u64::from(clock.beats)) as u8 + 1;
        clock.phase = (self.position.fract() * 1000.0) as u16;
        self.resolve();
    }

    fn resolve(&mut self) {
        for (lane, due) in self.session.lanes.iter_mut().zip(&mut self.due) {
            if due.is_some_and(|target| self.position >= target) {
                lane.playing = lane.queued;
                lane.queued = false;
                lane.stopping = false;
                *due = None;
            }
        }
    }

    pub(in crate::small) fn apply_input(&mut self, input: Input) -> bool {
        let Some(action) = self.cursor.apply_input(input, &self.session) else {
            return false;
        };
        match action {
            ClipAction::Leave => return true,
            ClipAction::Run(on) => self.session.transport.running = on,
            ClipAction::Mute { lane, muted } => self.session.lanes[lane].muted = muted,
            ClipAction::SetTempo { tenths } => self.session.transport.tenths = tenths,
            ClipAction::Launch { lane, at, .. } | ClipAction::Stop { lane, at } => {
                let target = &mut self.session.lanes[lane];
                if let ClipAction::Launch { slot, .. } = action {
                    target.active = slot;
                }
                target.queued = matches!(action, ClipAction::Launch { .. });
                target.stopping = !target.queued;
                let beats = f64::from(self.session.transport.beats);
                self.due[lane] = Some(match at {
                    Boundary::Now => self.position,
                    Boundary::Beat => self.position.ceil(),
                    Boundary::Bar => (self.position / beats).ceil() * beats,
                });
                if self.session.transport.running {
                    self.resolve();
                }
            }
        }
        false
    }
}
