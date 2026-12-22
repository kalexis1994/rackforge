//! One private, non-commercial MIDI SysEx per SMALL v1 packet.
pub const MAX_PACKET: usize = 1047;
pub const MAX_SYSEX: usize = MAX_PACKET + MAX_PACKET.div_ceil(7) + 6;
const PREFIX: &[u8] = &[0xf0, 0x7d, b'R', b'F'];

pub fn encode(packet: &[u8], wire: &mut [u8]) -> Option<usize> {
    if !(6..=MAX_PACKET).contains(&packet.len()) {
        return None;
    }
    wire.get_mut(..4)?.copy_from_slice(PREFIX);
    let mut cursor = 4;
    for group in packet.chunks(7) {
        let field = wire.get_mut(cursor..cursor + group.len() + 1)?;
        field[0] = 0;
        for (i, &byte) in group.iter().enumerate() {
            field[0] |= (byte >> 7) << i;
            field[i + 1] = byte & 127;
        }
        cursor += field.len();
    }
    // Include only packed data in the seven-bit transport checksum.
    let check = wire[4..cursor].iter().fold(0u8, |a, b| a.wrapping_sub(*b)) & 127;
    wire.get_mut(cursor..cursor + 2)?
        .copy_from_slice(&[check, 0xf7]);
    Some(cursor + 2)
}

pub fn decode(wire: &[u8], packet: &mut [u8]) -> Option<usize> {
    let data = wire.strip_prefix(PREFIX)?.strip_suffix(&[0xf7])?;
    if wire.len() > MAX_SYSEX
        || data.len() < 8
        || data.iter().any(|b| *b >= 128)
        || data.iter().fold(0u8, |a, b| a.wrapping_add(*b)) & 127 != 0
    {
        return None;
    }
    let mut used = 0;
    for group in data[..data.len() - 1].chunks(8) {
        let (&high, low) = group.split_first()?;
        if low.is_empty() || high >> low.len() != 0 {
            return None;
        }
        for (i, b) in low.iter().enumerate() {
            *packet.get_mut(used)? = *b | (((high >> i) & 1) << 7);
            used += 1;
        }
    }
    (used <= MAX_PACKET
        && packet[..3] == *b"RF\x01"
        && used == 6 + u16::from_le_bytes([packet[4], packet[5]]) as usize)
        .then_some(used)
}
