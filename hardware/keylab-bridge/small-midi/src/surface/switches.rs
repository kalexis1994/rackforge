use super::*;
use crate::panel_protocol::*;

pub(super) struct Snapshot {
    pub tick: u32,
    pub raw: u32,
    pub down: u32,
    pub held: u32,
    pub events: Vec<u8>,
}
impl Snapshot {
    pub fn parse(reply: &[u8]) -> Result<Self> {
        ensure!(
            (24..=24 + EVENT_BYTES).contains(&reply.len())
                && reply.starts_with(b"RF\x01\x09")
                && reply[4] as usize == reply.len() - 6
                && reply[5] == 0,
            "Invalid panel report"
        );
        let word = |n: usize| u32::from_le_bytes(reply[n..n + 4].try_into().unwrap());
        let lost = u16::from_le_bytes(reply[22..24].try_into()?);
        ensure!(lost == 0, "Lost {lost} switch events. Reconnect to resync.");
        let report = Self {
            tick: word(6),
            raw: word(10),
            down: word(14),
            held: word(18),
            events: reply[24..].to_vec(),
        };
        ensure!(
            (report.raw | report.down) >> SWITCH_COUNT == 0 && report.held & !report.down == 0,
            "Invalid switch masks"
        );
        ensure!(
            report
                .events
                .iter()
                .all(|code| (1..=SWITCH_COUNT).contains(&((code & 63) as usize))
                    && code & 0xc0 != 0xc0),
            "Invalid switch event"
        );
        Ok(report)
    }
}

impl Device {
    pub(super) fn switches(&mut self) -> Result<Snapshot> {
        Snapshot::parse(&self.exchange_raw(SNAPSHOT)?)
    }

    pub(super) fn set_lights(&mut self, colors: &Colors) -> Result<u32> {
        ensure!(
            valid_frame(colors.as_flattened()),
            "Invalid surface lighting"
        );
        let mut request = [0; 6 + FRAME_BYTES];
        request[..6].copy_from_slice(&[b'R', b'F', 1, 10, FRAME_BYTES as u8, 0]);
        request[6..].copy_from_slice(colors.as_flattened());
        let reply = self.exchange_raw(&request)?;
        ensure!(
            reply.len() == 10 && reply[..6] == *b"RF\x01\x0b\x04\0",
            "Invalid lighting acknowledgement"
        );
        Ok(u32::from_le_bytes(reply[6..].try_into()?))
    }
}
