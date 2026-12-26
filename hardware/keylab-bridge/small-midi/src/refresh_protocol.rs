//! 0.0.15. The host can also send a normal PRESENT when the patch is larger.
//! Each selected page expands to exactly 128 bytes before the LCD is touched.
pub const CAPABILITIES: &[u8] =
    b"RF\x01\x02\x12\0\x80\x40\x01\x04\x01\x1e\x0e\x1d\x24\x01\x3d\x08\x01\x01\x09\x09\x03\x01";
pub const PATCH: u8 = 28;
pub const INVERT_COLUMNS: u8 = 192;
#[cfg(test)]
pub const FULL_WIDTH: [(u8, u8); 8] = [(0, 128); 8];

/// The mask, sequence and key colors retain the PRESENT layout. Commands
/// 0..127 copy 1..128 base bytes, 128..191 append 1..64 literal bytes and
/// 193..255 repeat the following byte 2..64 times. Command 192 toggles a
/// selection using a count minus one and a bit mask. Runs cannot cross pages.
#[cfg(test)]
pub fn expand(
    packet: &[u8],
    base: &[u8; 1024],
    present: &mut [u8; 1047],
    spans: &mut [(u8, u8); 8],
) -> Option<usize> {
    let header = packet.get(..23)?;
    if header[..4] != [b'R', b'F', 1, PATCH]
        || usize::from(u16::from_le_bytes([header[4], header[5]])) + 6 != packet.len()
        || header[10] == 0
    {
        return None;
    }
    present[..23].copy_from_slice(header);
    let mut stream = &packet[23..];
    let mut used = 23;
    for (index, span) in spans.iter_mut().enumerate() {
        if header[10] & (1 << index) == 0 {
            continue;
        }
        let page = &mut present[used..used + 128];
        page.copy_from_slice(&base[index * 128..][..128]);
        let mut cursor = 0;
        let mut first = 128;
        let mut end = 0;
        while cursor < 128 {
            let (&code, rest) = stream.split_first()?;
            stream = rest;
            if code < 128 {
                cursor += usize::from(code) + 1;
                if cursor > 128 {
                    return None;
                }
                continue;
            }
            first = first.min(cursor);
            if code == INVERT_COLUMNS {
                let (&[length, mask], rest) = stream.split_first_chunk::<2>()?;
                end = cursor + usize::from(length) + 1;
                for column in page.get_mut(cursor..end)? {
                    *column ^= mask;
                }
                stream = rest;
                cursor = end;
                continue;
            }
            end = cursor + usize::from(code & 63) + 1;
            let dest = page.get_mut(cursor..end)?;
            if code < 192 {
                let (bytes, rest) = stream.split_at_checked(dest.len())?;
                dest.copy_from_slice(bytes);
                stream = rest;
            } else {
                let (&value, rest) = stream.split_first()?;
                dest.fill(value);
                stream = rest;
            }
            cursor = end;
        }
        *span = (first.min(end) as u8, end as u8);
        used += 128;
    }
    if !stream.is_empty() {
        return None;
    }
    present[3] = 3;
    present[4..6].copy_from_slice(&((used - 6) as u16).to_le_bytes());
    Some(used)
}

pub const STREAM_CAPABILITIES: &[u8] =
    b"RF\x01\x02\x13\0\x80\x40\x01\x04\x01\x1e\x0e\x1d\x24\x01\x3d\x08\x01\x01\x09\x09\x03\x01\x01";

pub const DMA_CAPABILITIES: &[u8] =
    b"RF\x01\x02\x14\0\x80\x40\x01\x04\x01\x1e\x0e\x1d\x24\x01\x3d\x08\x01\x01\x09\x09\x03\x01\x01\x01";

pub const TUNING_CAPABILITIES: &[u8] =
    b"RF\x01\x02\x15\0\x80\x40\x01\x04\x01\x1e\x0e\x1d\x24\x01\x3d\x08\x01\x01\x09\x09\x03\x01\x01\x01\x01";
