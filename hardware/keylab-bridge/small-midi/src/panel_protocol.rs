//! Private SMALL v1 extensions. All counts and indices are logical, never GPIO addresses.
pub const SWITCH_COUNT: usize = 29;
pub const LAMP_COUNT: usize = 36;
pub const SNAPSHOT: &[u8] = b"RF\x01\x08\0\0";
pub const INHERIT: [u8; 3] = [255; 3];
pub const HOLD: u8 = 0x40;
pub const RELEASE: u8 = 0x80;
pub const EVENT_BYTES: usize = 12;
pub const FRAME_BYTES: usize = LAMP_COUNT * 3;

pub fn valid_frame(payload: &[u8]) -> bool {
    payload.len() == FRAME_BYTES
        && payload
            .as_chunks::<3>()
            .0
            .iter()
            .all(|rgb| *rgb == INHERIT || rgb.iter().all(|&c| c <= 63))
}
