use super::{Device, performance_protocol::*};
use anyhow::{Result, ensure};
mod controls;
mod live;
mod pedal;
mod timing;
pub(crate) use live::LiveControls;

fn arm(device: &mut Device, limits: Thresholds) -> Result<u8> {
    let mut command = limits.packet();
    let reply = device.exchange_raw(&command)?;
    command[3] = 15;
    command[4] = 5;
    ensure!(
        reply.len() == 11 && reply.starts_with(&command) && reply[10] <= 1,
        "Invalid performance handshake"
    );
    Ok(reply[10])
}

fn timestamp(reply: &[u8], kind: u8) -> Result<u32> {
    ensure!(
        (10..=36).contains(&reply.len())
            && reply.starts_with(&[b'R', b'F', 1, kind, (reply.len() - 6) as u8, 0]),
        "Invalid performance reply"
    );
    Ok(u32::from_le_bytes(reply[6..10].try_into()?))
}
pub(super) struct NoteBatch {
    pub tick: u32,
    pub lost: u16,
}
impl NoteBatch {
    /// LCD sessions consume no notes. A gap still matters for diagnostics,
    /// but cannot invalidate an independent panel or position snapshot.
    pub fn drain(reply: &[u8]) -> Result<Self> {
        let tick = timestamp(reply, 21)?;
        ensure!(
            reply.len() >= 12 && reply.len().is_multiple_of(6),
            "Invalid note batch"
        );
        let lost = u16::from_le_bytes(reply[10..12].try_into()?);
        for entry in reply[12..].chunks_exact(6) {
            let message: [u8; 3] = entry[..3].try_into()?;
            let [status, note, value] = message;
            let measurement = u16::from_le_bytes(entry[4..].try_into()?);
            let source = match status {
                0x90 | 0x80 => (36..=96).contains(&note),
                0x99 | 0x89 => PAD_NOTES.contains(&note) && measurement <= 4095,
                _ => false,
            };
            let valid_edge = if status & 0xf0 == 0x90 {
                (1..=127).contains(&value)
            } else {
                value == 0 && measurement == 0
            };
            ensure!(source && valid_edge, "Invalid note event");
        }
        Ok(Self { tick, lost })
    }
}
