//! Host-owned scenes and bindings for the dedicated 0.0.11 USB profile.
pub(crate) mod actions;
mod profile;
mod switches;
#[cfg(test)]
mod tests;
use super::*;
use crate::panel_protocol::{HOLD, INHERIT, LAMP_COUNT, RELEASE};
use profile::Profile;
use std::{collections::VecDeque, time::Instant};
#[cfg(test)]
use switches::Snapshot;

type Color = [u8; 3];
type Colors = [Color; LAMP_COUNT];
const LAMPS: [&str; LAMP_COUNT] = [
    "midi_channel",
    "bank",
    "transpose_down",
    "transpose_up",
    "octave_down",
    "octave_up",
    "program",
    "part",
    "arp",
    "chord",
    "scale",
    "hold",
    "save",
    "quantize",
    "undo",
    "redo",
    "loop",
    "rewind",
    "forward",
    "metronome",
    "stop",
    "play",
    "record",
    "tap",
    "soft1",
    "soft2",
    "soft3",
    "soft4",
    "pad1",
    "pad2",
    "pad3",
    "pad4",
    "pad5",
    "pad6",
    "pad7",
    "pad8",
];
const ACTIONS: [&str; 11] = [
    "confirm",
    "previous",
    "next",
    "back",
    "hold_confirm",
    "hold_previous",
    "hold_next",
    "hold_back",
    "push",
    "left",
    "right",
];

#[derive(Default)]
struct Bindings {
    down: u32,
    consumed: u32,
    modifiers: [u32; 24],
}
impl Bindings {
    fn event(&mut self, profile: &Profile, code: u8) -> Option<u8> {
        let index = (code & 63) as usize - 1;
        if index >= 24 {
            return None;
        }
        let bit = 1 << index;
        let modifiers = self.modifiers[index];
        match code & 0xc0 {
            HOLD => {
                if self.down & bit == 0 || self.consumed & bit != 0 {
                    return None;
                }
                self.consumed |= bit;
                profile.action(true, index, modifiers)
            }
            RELEASE => {
                let active = self.down & bit != 0 && self.consumed & bit == 0;
                self.down &= !bit;
                self.consumed &= !bit;
                if active {
                    profile.action(false, index, modifiers)
                } else {
                    None
                }
            }
            _ => {
                let chord = self.down;
                self.modifiers[index] = 0;
                if chord != 0
                    && (profile.action(false, index, chord).is_some()
                        || profile.action(true, index, chord).is_some())
                {
                    self.modifiers[index] = chord;
                    self.consumed |= chord;
                }
                self.down |= bit;
                None
            }
        }
    }
}

#[derive(Default)]
pub(super) struct LiveSurface {
    pub actions: actions::Actions,
    checked: Option<Instant>,
    previous: Option<String>,
    profile: Profile,
    bindings: Bindings,
    pending: VecDeque<u8>,
    sent: Option<Colors>,
}
impl LiveSurface {
    pub fn reset_bindings(&mut self) {
        self.bindings = Bindings::default();
        self.pending.clear();
    }
    fn reload(&mut self) -> Result<()> {
        if self
            .checked
            .is_some_and(|time| time.elapsed() < Duration::from_millis(300))
        {
            return Ok(());
        }
        self.checked = Some(Instant::now());
        let path = crate::profile_path("surface.txt");
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                include_str!("../../surface.txt").to_owned()
            }
            Err(error) => return Err(error.into()),
        };
        if self.previous.as_ref() == Some(&text) {
            return Ok(());
        }
        match Profile::parse(&text) {
            Ok(profile) => {
                self.profile = profile;
                self.reset_bindings();
            }
            Err(error) => eprintln!("Ignoring invalid surface profile: {error:#}"),
        }
        self.previous = Some(text);
        Ok(())
    }

    pub fn sync(
        &mut self,
        device: &mut Device,
        reply: &mut Vec<u8>,
        soft_keys: &[u8; 12],
    ) -> Result<()> {
        self.reload()?;
        let report = device.switches()?;
        for event in report.events {
            self.actions.switch(&self.profile, event);
            if let Some(action) = self.bindings.event(&self.profile, event) {
                ensure!(self.pending.len() < 64, "SMALL action queue full");
                self.pending.push_back(action);
            }
        }
        let mut colors = self.profile.colors(report.tick, report.down);
        self.actions.illuminate(&self.profile, &mut colors);
        respect_inactive_keys(&mut colors, soft_keys);
        if self.sent.as_ref() != Some(&colors) {
            device.set_lights(&colors)?;
            self.sent = Some(colors);
        }
        let count = self.pending.len().min(42 - reply.len());
        reply.extend(self.pending.drain(..count));
        Ok(())
    }
}

fn respect_inactive_keys(colors: &mut Colors, soft_keys: &[u8; 12]) {
    // A profile may set a steady color or a blink pattern. A dark logical key
    // must still inherit the zero sent with the current display frame.
    for (light, rgb) in colors[24..28].iter_mut().zip(soft_keys.as_chunks::<3>().0) {
        if *rgb == [0; 3] {
            *light = INHERIT;
        }
    }
}
