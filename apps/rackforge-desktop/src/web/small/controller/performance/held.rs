//! Only release messages that this connection actually sent to the audio engine.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct HeldPerformance {
    notes: BTreeMap<(u8, u8), u16>,
    sustain: BTreeSet<u8>,
    modulation: BTreeSet<u8>,
    pitch: BTreeSet<u8>,
}

impl HeldPerformance {
    pub fn observe(&mut self, [status, first, second]: [u8; 3]) {
        let channel = status & 15;
        match (status & 0xf0, first, second) {
            (0x80, _, _) | (0x90, _, 0) => {
                if let Some(count) = self.notes.get_mut(&(channel, first)) {
                    *count -= 1;
                    if *count == 0 {
                        self.notes.remove(&(channel, first));
                    }
                }
            }
            (0x90, _, _) => {
                let count = self.notes.entry((channel, first)).or_default();
                *count = count.saturating_add(1);
            }
            (0xb0, 120 | 123, _) => self.notes.retain(|(ch, _), _| *ch != channel),
            (0xb0, 121, _) => {
                self.sustain.remove(&channel);
                self.pitch.remove(&channel);
                self.modulation.remove(&channel);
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
            .chain(self.notes.iter().flat_map(|(&(ch, key), &count)| {
                std::iter::repeat_n([0x80 | ch, key, 0], usize::from(count))
            }))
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

#[test]
fn disconnect_releases_every_outstanding_attack_even_after_partial_cleanup() {
    let mut held = HeldPerformance::default();
    for message in [
        [0xb0, 64, 127],
        [0x90, 60, 100],
        [0x90, 60, 90],
        [0x90, 60, 80],
        [0x90, 60, 0],
        [0x91, 60, 60],
        [0xb1, 123, 0],
    ] {
        held.observe(message);
    }
    assert_eq!(
        held.releases(),
        [[0xb0, 64, 0], [0x80, 60, 0], [0x80, 60, 0]]
    );
    for event in held.releases().into_iter().take(2) {
        held.observe(event);
    }
    assert_eq!(held.releases(), [[0x80, 60, 0]]);
    held.observe([0x80, 60, 0]);
    assert!(held.releases().is_empty());
}
