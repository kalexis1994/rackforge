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
    pub messages: Vec<[u8; 3]>,
}
impl NoteBatch {
    /// Preserve edge order, including repeated strikes within one poll.
    pub fn decode(reply: &[u8]) -> Result<Self> {
        let tick = timestamp(reply, 21)?;
        ensure!(
            reply.len() >= 12 && reply.len().is_multiple_of(6),
            "Invalid note batch"
        );
        let lost = u16::from_le_bytes(reply[10..12].try_into()?);
        let mut messages = Vec::with_capacity(4);
        for entry in reply[12..].as_chunks::<6>().0 {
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
            messages.push(message);
        }
        Ok(Self {
            tick,
            lost,
            messages,
        })
    }
}

#[test]
fn keyboard_velocity_and_pad_edges_remain_in_scanner_order() {
    let mut reply = vec![82, 70, 1, 21, 30, 0, 4, 0, 0, 0, 2, 0];
    for event in [
        [0x90, 60, 15, 3, 1, 0],
        [0x99, 36, 105, 2, 5, 1],
        [0x89, 36, 0, 1, 0, 0],
        [0x80, 60, 0, 0, 0, 0],
    ] {
        reply.extend(event);
    }
    let batch = NoteBatch::decode(&reply).unwrap();
    assert_eq!(batch.lost, 2);
    assert_eq!(
        batch.messages,
        [
            [0x90, 60, 15],
            [0x99, 36, 105],
            [0x89, 36, 0],
            [0x80, 60, 0]
        ]
    );
    reply[31] = 120;
    assert!(NoteBatch::decode(&reply).is_err());
}
