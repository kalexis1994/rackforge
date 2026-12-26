//! RF v1 row timing control for the 61-key scanner. Values are microseconds.
pub const READ_TIMING: &[u8] = b"RF\x01\x16\0\0";
pub const MAX_US: u8 = 20;

pub fn write_timing(microseconds: u8) -> Option<[u8; 7]> {
    (1..=MAX_US)
        .contains(&microseconds)
        .then_some([b'R', b'F', 1, 22, 1, 0, microseconds])
}
