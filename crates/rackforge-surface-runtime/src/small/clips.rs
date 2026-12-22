//! A controller cursor is local. The host owns the clock and all sounding lanes.
mod demo;
#[cfg(test)]
mod tests;
mod transport;

use super::{Body, Section, SmallScreen, SoftKey, Viewport};
use crate::Input;
pub(super) use demo::ClipDemo;
use rackforge_performance_api::MAX_PART_PATTERN_BINDINGS;
pub use transport::Transport;

pub const VARIATIONS: usize = 4;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Boundary {
    Now,
    Beat,
    #[default]
    Bar,
}

impl Boundary {
    fn next(self) -> Self {
        match self {
            Self::Bar => Self::Beat,
            Self::Beat => Self::Now,
            Self::Now => Self::Bar,
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct ClipLane {
    pub slots: [Option<String>; VARIATIONS],
    pub active: usize,
    pub playing: bool,
    pub queued: bool,
    pub stopping: bool,
    pub muted: bool,
    pub recording: bool,
    pub following: bool,
}

impl ClipLane {
    pub(crate) fn status(&self, running: bool) -> &'static str {
        if self.stopping {
            "STOPPING"
        } else if self.queued {
            "QUEUED"
        } else if self.recording {
            "REC"
        } else if self.muted {
            "MUTED"
        } else if self.playing && running {
            "PLAYING"
        } else if self.playing {
            "PAUSED"
        } else if self.following {
            "FOLLOW"
        } else if self.slots.iter().any(Option::is_some) {
            "READY"
        } else {
            "EMPTY"
        }
    }

    fn can_stop(&self) -> bool {
        !self.stopping && (self.queued || self.playing || self.following)
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct ClipSession {
    pub transport: Transport,
    pub lanes: [ClipLane; MAX_PART_PATTERN_BINDINGS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipAction {
    Run(bool),
    Mute {
        lane: usize,
        muted: bool,
    },
    Launch {
        lane: usize,
        slot: usize,
        at: Boundary,
    },
    Stop {
        lane: usize,
        at: Boundary,
    },
    SetTempo {
        tenths: u16,
    },
    Leave,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Lanes,
    Slots(usize),
    Tempo {
        tenths: u16,
        original: u16,
    },
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct ClipLauncher {
    pub(crate) lane: usize,
    pub(crate) boundary: Boundary,
    pub(crate) page: Page,
    gallery: bool,
}

impl ClipLauncher {
    pub fn apply_input(&mut self, input: Input, session: &ClipSession) -> Option<ClipAction> {
        use Input::*;
        let lane = self.lane;
        let current = &session.lanes[lane];
        let clock = session.transport;
        match &mut self.page {
            Page::Lanes => match input {
                EncoderLeft => crate::move_wrapped(&mut self.lane, session.lanes.len(), -1),
                EncoderRight => crate::move_wrapped(&mut self.lane, session.lanes.len(), 1),
                Button4 if self.gallery => return Some(ClipAction::Leave),
                EncoderPress | Button4 => {
                    self.page = Page::Slots(current.active.min(VARIATIONS - 1))
                }
                Button1 => return Some(ClipAction::Run(!clock.running)),
                Button2 => {
                    return Some(ClipAction::Mute {
                        lane,
                        muted: !current.muted,
                    });
                }
                Button3 => {
                    self.page = Page::Tempo {
                        tenths: clock.tenths.clamp(200, 4000),
                        original: clock.tenths,
                    }
                }
                _ => {}
            },
            Page::Slots(slot) => match input {
                EncoderLeft => crate::move_wrapped(slot, VARIATIONS, -1),
                EncoderRight => crate::move_wrapped(slot, VARIATIONS, 1),
                EncoderPress | Button1 if current.slots[*slot].is_some() => {
                    return Some(ClipAction::Launch {
                        lane,
                        slot: *slot,
                        at: self.boundary,
                    });
                }
                Button2 if current.can_stop() => {
                    return Some(ClipAction::Stop {
                        lane,
                        at: self.boundary,
                    });
                }
                Button3 => self.boundary = self.boundary.next(),
                Button4 => self.page = Page::Lanes,
                _ => {}
            },
            Page::Tempo { tenths, original } => match input {
                EncoderPress | Button1 => {
                    let change =
                        (*tenths != *original).then_some(ClipAction::SetTempo { tenths: *tenths });
                    self.page = Page::Lanes;
                    return change;
                }
                Button4 => self.page = Page::Lanes,
                _ => {
                    let delta = match input {
                        EncoderLeft => -10,
                        EncoderRight => 10,
                        Button2 => -1,
                        Button3 => 1,
                        _ => return None,
                    };
                    *tenths = tenths.saturating_add_signed(delta).clamp(200, 4000);
                }
            },
        }
        None
    }

    pub fn screen(&self, viewport: Viewport, session: ClipSession) -> SmallScreen {
        use SoftKey::*;
        let current = &session.lanes[self.lane];
        let keys = match self.page {
            Page::Lanes => [
                if session.transport.running {
                    Pause
                } else {
                    Play
                },
                Mute(current.muted),
                Tempo,
                if self.gallery { Back } else { Slots },
            ],
            Page::Slots(slot) => [
                if current.slots[slot].is_some() {
                    Launch
                } else {
                    Unavailable
                },
                if current.can_stop() {
                    Stop
                } else {
                    Unavailable
                },
                Quantize(self.boundary),
                Back,
            ],
            Page::Tempo { tenths, .. } => SoftKey::edit_limits(tenths > 200, tenths < 4000),
        };
        SmallScreen {
            viewport,
            title: "CLIPS".into(),
            section: Section::Play,
            stage: None,
            feedback: None,
            keys,
            body: Body::Clips(Box::new(ClipFrame {
                cursor: self.clone(),
                session,
            })),
        }
    }

    pub fn unavailable(viewport: Viewport, reason: &str) -> SmallScreen {
        SmallScreen {
            viewport,
            title: "CLIPS".into(),
            section: Section::Play,
            stage: None,
            feedback: None,
            keys: [SoftKey::Unavailable; 4],
            body: Body::Message {
                first: "SEQUENCER".into(),
                second: reason.into(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipFrame {
    pub(crate) cursor: ClipLauncher,
    pub(crate) session: ClipSession,
}

impl ClipFrame {
    pub(crate) fn description(&self) -> String {
        let clock = self.session.transport;
        let lane = &self.session.lanes[self.cursor.lane];
        let detail = match self.cursor.page {
            Page::Tempo { tenths, .. } => {
                format!("Edit tempo {} BPM", Transport::tempo_label(tenths))
            }
            Page::Slots(slot) => format!(
                "Slot {} {}  {:?}",
                (b'A' + slot as u8) as char,
                lane.slots[slot].as_deref().unwrap_or("empty"),
                self.cursor.boundary
            ),
            Page::Lanes => lane
                .slots
                .get(lane.active)
                .and_then(Option::as_deref)
                .unwrap_or("empty")
                .into(),
        };
        format!(
            "{}  {} BPM  {}/{}  bar {} beat {}  lane {} {} {} {} {}",
            if clock.running { "Playing" } else { "Paused" },
            Transport::tempo_label(clock.tenths),
            clock.beats,
            clock.unit,
            clock.bar,
            clock.beat,
            self.cursor.lane + 1,
            lane.status(clock.running),
            if lane.muted { "M" } else { "" },
            if lane.recording { "REC" } else { "" },
            detail
        )
    }
}
