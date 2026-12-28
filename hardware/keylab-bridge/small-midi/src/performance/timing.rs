use super::*;
use crate::settling_protocol::*;
use anyhow::Context;
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;
#[derive(Debug, PartialEq, Eq)]
struct Timing {
    active: u8,
    requested: u8,
    peak_cycles: u16,
    scans: u32,
    first_only: u64,
    second_only: u64,
}

impl Timing {
    fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() == 32 && bytes.starts_with(b"RF\x01\x17\x1a\0"),
            "Unexpected timing response"
        );
        let report = Self {
            active: bytes[6],
            requested: bytes[7],
            peak_cycles: u16::from_le_bytes(bytes[10..12].try_into()?),
            scans: u32::from_le_bytes(bytes[12..16].try_into()?),
            first_only: u64::from_le_bytes(bytes[16..24].try_into()?),
            second_only: u64::from_le_bytes(bytes[24..32].try_into()?),
        };
        ensure!(
            write_timing(report.active).is_some()
                && write_timing(report.requested).is_some()
                && report.peak_cycles < 16000
                && (report.first_only | report.second_only) >> 61 == 0,
            "Invalid row timing data"
        );
        let timeouts = u16::from_le_bytes(bytes[8..10].try_into()?);
        ensure!(timeouts == 0, "Row timer stalled {timeouts} times");
        Ok(report)
    }
}
pub(super) fn set_delay(device: &mut Device, delay: u8) -> Result<bool> {
    let request = write_timing(delay).context("Invalid delay")?;
    let mut timing = Timing::decode(&device.exchange_raw(&request)?)?;
    // The firmware applies the setting only when the capture queue is
    // empty and all keys are released. Allow a quiet interval to catch up.
    for wait_ms in [100, 300] {
        ensure!(timing.requested == delay, "Unconfirmed row timing");
        if timing.active == delay {
            return Ok(true);
        }
        #[cfg(not(target_family = "wasm"))]
        std::thread::sleep(Duration::from_millis(wait_ms));
        #[cfg(target_family = "wasm")]
        crate::browser::delay(wait_ms);
        timing = Timing::decode(&device.exchange_raw(READ_TIMING)?)?;
    }
    ensure!(timing.requested == delay, "Unconfirmed row timing");
    Ok(timing.active == delay)
}
