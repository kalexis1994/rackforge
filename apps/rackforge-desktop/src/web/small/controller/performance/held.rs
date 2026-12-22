//! Only release messages that this connection actually sent to the audio engine.
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct HeldPerformance {
    notes: BTreeSet<(u8, u8)>,
    sustain: BTreeSet<u8>,
    modulation: BTreeSet<u8>,
    pitch: BTreeSet<u8>,
}

impl HeldPerformance {
    pub fn observe(&mut self, [status, first, second]: [u8; 3]) {
        let channel = status & 15;
        match (status & 0xf0, first, second) {
            (0x80, _, _) | (0x90, _, 0) => {
                self.notes.remove(&(channel, first));
            }
            (0x90, _, _) => {
                self.notes.insert((channel, first));
            }
            (0xb0, 64, _) => set(&mut self.sustain, channel, second != 0),
            (0xb0, 1, _) => set(&mut self.modulation, channel, second != 0),
            (0xe0, _, _) => set(&mut self.pitch, channel, (first, second) != (0, 64)),
            _ => {}
        }
    }

    pub fn releases(&self) -> Vec<[u8; 3]> {
        self.sustain
            .iter()
            .map(|ch| [0xb0 | ch, 64, 0])
            .chain(self.notes.iter().map(|(ch, key)| [0x80 | ch, *key, 0]))
            .chain(self.pitch.iter().map(|ch| [0xe0 | ch, 0, 64]))
            .chain(self.modulation.iter().map(|ch| [0xb0 | ch, 1, 0]))
            .collect()
    }
}

fn set(channels: &mut BTreeSet<u8>, channel: u8, active: bool) {
    if active {
        channels.insert(channel);
    } else {
        channels.remove(&channel);
    }
}
