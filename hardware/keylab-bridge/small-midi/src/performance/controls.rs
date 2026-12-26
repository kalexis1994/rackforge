use super::*;
fn page(bytes: &[u8], kind: u8) -> Result<Option<u32>> {
    ensure!(
        bytes.len() == 36 && bytes[..6] == [b'R', b'F', 1, kind, 30, 0] && bytes[35] <= 1,
        "Invalid control page {kind}"
    );
    Ok((bytes[35] == 1).then_some(u32::from_le_bytes(bytes[6..10].try_into()?)))
}

fn words<const N: usize>(bytes: &[u8]) -> [u16; N] {
    std::array::from_fn(|i| u16::from_le_bytes([bytes[10 + i * 2], bytes[11 + i * 2]]))
}

pub(super) fn analog_sample(bytes: &[u8]) -> Result<Option<(u32, [u16; 12])>> {
    let Some(tick) = page(bytes, 25)? else {
        return Ok(None);
    };
    ensure!(bytes[34] == 0, "Control ADC fault {}", bytes[34]);
    let raw = words::<12>(bytes);
    ensure!(
        raw.iter().all(|&x| x <= 4095),
        "Invalid 12-bit control reading"
    );
    Ok(Some((tick, raw)))
}

pub(super) struct RotarySample {
    pub counters: [i16; 9],
}

pub(super) fn rotary_sample(bytes: &[u8]) -> Result<Option<RotarySample>> {
    let Some(_) = page(bytes, 27)? else {
        return Ok(None);
    };
    let invalid = u16::from_le_bytes(bytes[28..30].try_into()?);
    let phases = u32::from_le_bytes(bytes[30..34].try_into()?);
    ensure!(
        invalid < 512 && phases < 1 << 18 && bytes[34] == 0,
        "Invalid encoder report"
    );
    Ok(Some(RotarySample {
        counters: words::<9>(bytes).map(|v| v as i16),
    }))
}
