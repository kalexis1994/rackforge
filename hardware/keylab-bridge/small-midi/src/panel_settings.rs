//! SMALL MIDI volatile panel configuration shared by the ARM and PC builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelSettings {
    pub hold_ms: u16,
    pub transitions: u8,
    pub reverse: bool,
    pub brightness: u8,
}

impl Default for PanelSettings {
    fn default() -> Self {
        Self {
            hold_ms: 650,
            transitions: 2,
            reverse: false,
            brightness: 63,
        }
    }
}

impl PanelSettings {
    pub fn parse(packet: &[u8]) -> Option<Self> {
        let [
            b'R',
            b'F',
            1,
            6,
            5,
            0,
            lo,
            hi,
            step @ (1 | 2 | 4),
            reverse @ 0..=1,
            brightness @ 0..=63,
        ] = *packet
        else {
            return None;
        };
        let hold_ms = u16::from_le_bytes([lo, hi]);
        (150..=2000).contains(&hold_ms).then_some(Self {
            hold_ms,
            transitions: step,
            reverse: reverse != 0,
            brightness,
        })
    }

    pub fn packet(self) -> [u8; 11] {
        let [lo, hi] = self.hold_ms.to_le_bytes();
        [
            b'R',
            b'F',
            1,
            6,
            5,
            0,
            lo,
            hi,
            self.transitions,
            self.reverse as u8,
            self.brightness,
        ]
    }
}
