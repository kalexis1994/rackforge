const FIRST_FADER: u8 = 105;
const FIRST_KNOB: u8 = 96;
/// Validate the complete reply before MIDI Learn or audio sees any changes.
/// A bridge cannot forward arbitrary MIDI, channel modes or SysEx here.
pub fn decode_changes(bytes: &[u8]) -> anyhow::Result<Vec<[u8; 3]>> {
    use anyhow::ensure;
    let (records, remainder) = bytes.as_chunks::<3>();
    ensure!(
        remainder.is_empty() && records.len() <= 21,
        "Invalid control batch"
    );
    let mut seen = 0u32;
    let mut messages = Vec::with_capacity(records.len());
    for &[index, low, high] in records {
        ensure!(
            index < 21 && seen & (1 << index) == 0,
            "Invalid or repeated control"
        );
        seen |= 1 << index;
        let value = u16::from_le_bytes([low, high]);
        ensure!(
            value <= if index == 9 { 16383 } else { 127 },
            "Invalid control value"
        );
        messages.push(match index {
            0..=8 => [0xb0, FIRST_FADER + index, low],
            9 => [0xe0, low & 127, (value >> 7) as u8],
            10 => [0xb0, 1, low],
            11 => [0xb0, 64, low],
            _ => {
                ensure!(low != 0 && low != 64, "Invalid relative turn");
                [0xb0, FIRST_KNOB + (index - 12), low]
            }
        });
    }
    Ok(messages)
}

#[cfg(test)]
#[test]
fn control_batches_are_bounded_unique_and_cannot_inject_notes() {
    let all: Vec<u8> = (0..21).flat_map(|i| [i, 1, 0]).collect();
    let messages = decode_changes(&all).unwrap();
    assert_eq!(messages.len(), 21);
    assert_eq!(messages[0], [0xb0, 105, 1]);
    assert_eq!(messages[8], [0xb0, 113, 1]);
    assert_eq!(messages[10], [0xb0, 1, 1]);
    assert_eq!(messages[11], [0xb0, 64, 1]);
    assert_eq!(messages[20], [0xb0, 104, 1]);
    assert_eq!(decode_changes(&[9, 0, 32]).unwrap(), [[0xe0, 0, 64]]);
    for invalid in [
        &[0, 1][..],
        &[0, 1, 0, 0, 2, 0],
        &[21, 1, 0],
        &[0, 128, 0],
        &[9, 0, 64],
        &[12, 0, 0],
        &[20, 64, 0],
        &[0x90, 60, 100],
    ] {
        assert!(decode_changes(invalid).is_err());
    }
}
