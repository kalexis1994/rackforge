//! Fixed RF v1 performance messages shared by the MCU, emulator and host.
pub const EVENTS: &[u8] = b"RF\x01\x14\0\0";
pub const PAD_NOTES: [u8; 8] = [40, 41, 42, 43, 36, 37, 38, 39];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub attack: u16,
    pub release: u16,
}

impl Thresholds {
    pub fn packet(self) -> [u8; 10] {
        let [a, b] = self.attack.to_le_bytes();
        let [c, d] = self.release.to_le_bytes();
        [b'R', b'F', 1, 14, 4, 0, a, b, c, d]
    }
}
