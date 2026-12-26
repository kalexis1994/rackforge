//! Host-independent channel selection, temporary edits and metering.
mod demo;
mod meter;
#[cfg(test)]
mod tests;
use super::{Body, Section, SmallScreen, SoftKey, Viewport};
use crate::Input;
use meter::PeakHold;
pub(crate) use meter::{Decibels, Meter};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    Channel,
    Level,
    Pan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Strip {
    pub(crate) name: String,
    pub(crate) level: u16,
    pub(crate) pan: i16,
    pub(crate) muted: bool,
    pub(crate) solo: bool,
    pub(crate) excluded: bool,
    pub(crate) meters: [Meter; 2],
}

impl Strip {
    pub(crate) fn pan_label(&self) -> String {
        if self.pan == 0 {
            "C".into()
        } else {
            format!(
                "{}{}",
                if self.pan < 0 { "L" } else { "R" },
                (self.pan.unsigned_abs() + 5) / 10
            )
        }
    }
    pub(crate) fn level_label(&self) -> String {
        format!("{}%", (self.level + 5) / 10)
    }
    pub(crate) fn db_label(&self) -> String {
        Decibels::from_amplitude(self.level as f32 / 1000.0).label()
    }
    fn audible_level(&self) -> u16 {
        if self.excluded || self.muted {
            0
        } else {
            self.level
        }
    }
}

pub struct MixerChannel {
    strip: Strip,
    hold: [PeakHold; 2],
}

impl MixerChannel {
    pub fn new(name: impl Into<String>, level: u16, pan: i16) -> Self {
        Self {
            strip: Strip {
                name: name.into(),
                level: level.min(1000),
                pan: pan.clamp(-1000, 1000),
                muted: false,
                solo: false,
                excluded: false,
                meters: [Meter::SILENT; 2],
            },
            hold: Default::default(),
        }
    }

    pub fn name(&self) -> &str {
        &self.strip.name
    }
    pub fn level(&self) -> u16 {
        self.strip.level
    }
    pub fn set_level(&mut self, level: u16) {
        self.strip.level = level.min(1000);
    }
    pub fn move_pan(&mut self, delta: i32) {
        self.strip.pan =
            (i32::from(self.strip.pan) + delta.clamp(-2000, 2000)).clamp(-1000, 1000) as i16;
    }
    pub fn mix_feedback(&self, pan: bool, physical: Option<u16>) -> super::ControlFeedback {
        let strip = &self.strip;
        let position = if pan {
            (1000. + f64::from(strip.pan)) / 2000.
        } else {
            f64::from(strip.level) / 1000.
        };
        let target = super::Position::from_fraction(position);
        super::ControlFeedback {
            name: format!("{} {}", if pan { "Pan" } else { "Vol" }, strip.name),
            value: physical.map_or_else(
                || {
                    if pan {
                        strip.pan_label()
                    } else {
                        strip.level_label()
                    }
                },
                |v| format!("{}%", (v + 5) / 10),
            ),
            position: physical.map_or(target, |v| {
                super::Position::from_fraction(f64::from(v) / 1000.)
            }),
            pickup: physical.map(|_| (target, strip.level_label())),
            fn_layer: false,
        }
    }

    pub fn output(&self) -> (u16, i16) {
        (self.strip.audible_level(), self.strip.pan)
    }

    pub fn observe(&mut self, now: Duration, rms: [f32; 2], peaks: [f32; 2]) {
        for side in 0..2 {
            self.strip.meters[side] = self.hold[side].update(now, rms[side], peaks[side]);
        }
    }
}

pub struct Mixer {
    channels: Vec<MixerChannel>,
    selected: usize,
    focus: Focus,
    original: i16,
    demo: bool,
}

impl Mixer {
    pub fn offline(viewport: Viewport) -> SmallScreen {
        SmallScreen {
            viewport,
            section: Section::Audio,
            stage: None,
            feedback: None,
            title: "MIXER".into(),
            body: Body::Message {
                first: "NO LIVE MIX".into(),
                second: "LOAD A RACK".into(),
            },
            keys: [SoftKey::Unavailable; 4],
        }
    }

    pub fn new(channels: Vec<MixerChannel>) -> Option<Self> {
        if channels.is_empty() {
            return None;
        }
        Some(Self {
            channels,
            selected: 0,
            focus: Focus::Channel,
            original: 0,
            demo: false,
        })
    }

    pub fn channels(&self) -> &[MixerChannel] {
        &self.channels
    }

    pub fn channels_mut(&mut self) -> &mut [MixerChannel] {
        &mut self.channels
    }

    /// Return true only when leaving the example browser's mixer.
    pub fn apply_input(&mut self, input: Input) -> bool {
        use Input::*;
        if self.focus != Focus::Channel {
            self.edit(input);
            return false;
        }
        let channel = &mut self.channels[self.selected].strip;
        match input {
            EncoderLeft => crate::move_wrapped(&mut self.selected, self.channels.len(), -1),
            EncoderRight => crate::move_wrapped(&mut self.selected, self.channels.len(), 1),
            EncoderPress => {
                self.focus = Focus::Level;
                self.original = channel.level as i16;
            }
            Button1 => channel.muted = !channel.muted,
            Button2 => {
                channel.solo = !channel.solo;
                let active = self.channels.iter().any(|channel| channel.strip.solo);
                for channel in &mut self.channels {
                    channel.strip.excluded = active && !channel.strip.solo;
                }
            }
            Button3 => {
                self.focus = Focus::Pan;
                self.original = channel.pan;
            }
            Button4 if self.demo => return true,
            Button4 => self.clear_peaks(),
            _ => {}
        }
        false
    }

    pub fn clear_peaks(&mut self) {
        for channel in &mut self.channels {
            channel.hold = Default::default();
            for meter in &mut channel.strip.meters {
                meter.peak = meter.rms;
            }
        }
    }

    fn edit(&mut self, input: Input) {
        use Input::*;
        let strip = &mut self.channels[self.selected].strip;
        let change = match input {
            EncoderLeft | Button2 => -10,
            EncoderRight | Button3 => 10,
            Button1 | EncoderPress => {
                self.focus = Focus::Channel;
                return;
            }
            Button4 => {
                match self.focus {
                    Focus::Level => strip.level = self.original as u16,
                    Focus::Pan => strip.pan = self.original,
                    Focus::Channel => {}
                }
                self.focus = Focus::Channel;
                return;
            }
            _ => return,
        };
        match self.focus {
            Focus::Level => strip.level = (strip.level as i16 + change).clamp(0, 1000) as u16,
            Focus::Pan => strip.pan = (strip.pan + change).clamp(-1000, 1000),
            Focus::Channel => {}
        }
    }

    pub fn screen(&self, viewport: Viewport) -> SmallScreen {
        let grid = viewport.layout();
        let capacity = if grid.body < 32 || self.focus != Focus::Channel {
            1
        } else {
            (grid.width / if grid.body >= 64 { 39 } else { 32 }).clamp(1, 8)
        };
        let first = self.selected / capacity * capacity;
        let selected = &self.channels[self.selected].strip;
        let mut bank = MixerBank {
            strips: self.channels[first..(first + capacity).min(self.channels.len())]
                .iter()
                .map(|c| c.strip.clone())
                .collect(),
            first,
            selected: self.selected,
            total: self.channels.len(),
            focus: self.focus,
            demo: self.demo,
            solo_active: self.channels.iter().any(|c| c.strip.solo),
        };
        if self.demo {
            bank.sample_demo(Duration::ZERO);
        }
        let keys = match self.focus {
            Focus::Channel => [
                SoftKey::Mute(selected.muted),
                SoftKey::Solo(selected.solo),
                SoftKey::Pan,
                if self.demo {
                    SoftKey::Back
                } else {
                    SoftKey::ClearPeaks
                },
            ],
            Focus::Level => SoftKey::edit_limits(selected.level > 0, selected.level < 1000),
            Focus::Pan => SoftKey::edit_limits(selected.pan > -1000, selected.pan < 1000),
        };
        SmallScreen {
            viewport,
            section: Section::Audio,
            stage: None,
            feedback: None,
            title: "MIXER".into(),
            body: Body::Mixer(bank),
            keys,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixerBank {
    pub(crate) strips: Vec<Strip>,
    pub(crate) first: usize,
    pub(crate) selected: usize,
    pub(crate) total: usize,
    pub(crate) focus: Focus,
    pub(crate) solo_active: bool,
    demo: bool,
}

impl MixerBank {
    pub(crate) fn current(&self) -> &Strip {
        &self.strips[self.selected - self.first]
    }
    pub(super) fn description(&self) -> String {
        let strip = self.current();
        let mode = match self.focus {
            Focus::Level => "edit level",
            Focus::Pan => "edit pan",
            Focus::Channel => "channel",
        };
        format!(
            "{mode} {} of {}  {}  {}  pan {}{}{}{}  L {} R {} dBFS  peaks {} {}",
            self.selected + 1,
            self.total,
            strip.name,
            strip.level_label(),
            strip.pan_label(),
            if strip.muted { " muted" } else { "" },
            if strip.solo { " solo" } else { "" },
            if strip.excluded {
                " excluded by solo"
            } else {
                ""
            },
            strip.meters[0].rms.label(),
            strip.meters[1].rms.label(),
            strip.meters[0].peak.label(),
            strip.meters[1].peak.label()
        )
    }
}
