//! Identity is captured before a rack transposes or remaps channels.
use rackforge_midi_api::{IngressMidiEvent, MidiSourceKey};

// Eight full 16-channel sources playing simultaneously. Channels with no
// physical keys or pedal down immediately give their slot back.
const MAX_CHANNELS: usize = 128;

struct Channel {
    source: MidiSourceKey,
    channel: u8,
    keys: [u16; 128],
    down: usize,
    pedal: Option<IngressMidiEvent>,
    latched: bool,
}

impl Channel {
    fn matches(&self, event: IngressMidiEvent) -> bool {
        self.source == event.source && self.channel == event.packet.data[0] & 15
    }
}

pub(super) struct Keys(Vec<Channel>);
impl Keys {
    pub fn new() -> Self {
        Self(Vec::with_capacity(MAX_CHANNELS))
    }
    pub fn clear(&mut self) {
        self.0.clear()
    }
    pub fn sounding(&self) -> bool {
        self.0.iter().any(|c| c.down > 0 || c.latched)
    }
    pub fn pedals(&self) -> impl Iterator<Item = IngressMidiEvent> + '_ {
        self.0.iter().filter_map(|c| c.pedal).map(|mut event| {
            event.packet.frame = 0;
            event
        })
    }
    pub fn owns(&self, event: IngressMidiEvent) -> bool {
        self.0
            .iter()
            .any(|c| c.matches(event) && c.keys[usize::from(event.packet.data[1] & 127)] > 0)
    }
    pub fn has_channel(&self, event: IngressMidiEvent) -> bool {
        self.0.iter().any(|c| c.matches(event))
    }

    // A disconnect can emit pedal-up on every channel. Do not let a
    // release from an unrelated port cancel another player's sustain.
    pub fn unrelated_release(&self, event: IngressMidiEvent) -> bool {
        let [status, key, value] = event.packet.data;
        if event.packet.length < 3 {
            return false;
        }
        match status & 0xf0 {
            0xb0 if matches!(key, 120 | 121 | 123) => !self.has_channel(event) && self.sounding(),
            0xb0 if key == 64 && value == 0 => {
                self.0.iter().any(|c| c.pedal.is_some())
                    && !self.0.iter().any(|c| c.matches(event) && c.pedal.is_some())
            }
            0x80 | 0x90 if status & 0xf0 == 0x80 || value == 0 => {
                !self.owns(event)
                    && self
                        .0
                        .iter()
                        .any(|c| c.channel == status & 15 && c.keys[usize::from(key & 127)] > 0)
            }
            _ => false,
        }
    }

    pub fn observe(&mut self, event: IngressMidiEvent) {
        if event.packet.length < 3 {
            return;
        }
        let [status, key, value] = event.packet.data;
        let family = status & 0xf0;
        let index = match self.0.iter().position(|c| c.matches(event)) {
            Some(i) => i,
            None if self.0.len() < MAX_CHANNELS
                && ((family == 0x90 && value > 0)
                    || (family == 0xb0 && key == 64 && value > 0)) =>
            {
                self.0.push(Channel {
                    source: event.source,
                    channel: status & 15,
                    keys: [0; 128],
                    down: 0,
                    pedal: None,
                    latched: false,
                });
                self.0.len() - 1
            }
            None => return,
        };
        let channel = &mut self.0[index];
        let count = &mut channel.keys[usize::from(key & 127)];
        match family {
            0x90 if value > 0 => {
                if *count < u16::MAX {
                    *count += 1;
                    channel.down += 1;
                }
            }
            0x80 | 0x90 if *count > 0 => {
                *count -= 1;
                channel.down -= 1;
                channel.latched |= channel.pedal.is_some_and(|p| p.packet.data[2] >= 64);
            }
            0xb0 if key == 64 => {
                channel.pedal = (value > 0).then_some(event);
                if value < 64 {
                    channel.latched = false;
                }
            }
            0xb0 if key == 121 => {
                channel.pedal = None;
                channel.latched = false;
            }
            0xb0 if key == 120 || key == 123 => {
                channel.latched = key == 123
                    && (channel.latched || channel.down > 0)
                    && channel.pedal.is_some_and(|p| p.packet.data[2] >= 64);
                channel.keys.fill(0);
                channel.down = 0;
            }
            _ => {}
        }
        if channel.down == 0 && channel.pedal.is_none() {
            self.0.swap_remove(index);
        }
    }
}
