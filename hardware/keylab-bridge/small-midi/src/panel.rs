use crate::POLL;
use anyhow::{Context, Result};
use rackforge_controller_api::small::FrameHeader;
#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) sequence: u32,
    previous: Option<[u8; 1024]>,
    lights: [u8; 12],
}

impl Panel {
    pub(crate) fn present(&mut self, header: &FrameHeader, pixels: [u8; 1024]) -> Result<Vec<u8>> {
        let lights = header.lights.map(|rgb| rgb.map(|channel| channel >> 2));
        let lights: [u8; 12] = lights.as_flattened().try_into()?;
        let mut packet = vec![0; 23];
        for (page, bytes) in pixels.as_chunks::<128>().0.iter().enumerate() {
            let start = page * 128;
            if self
                .previous
                .as_ref()
                .is_none_or(|old| old[start..start + 128] != *bytes)
            {
                packet[10] |= 1 << page;
                packet.extend(bytes);
            }
        }
        if packet[10] == 0 && self.lights == lights {
            return Ok(POLL.to_vec());
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .context("LCD sequence exhausted")?;
        let size = (packet.len() - 6) as u16;
        packet[..4].copy_from_slice(b"RF\x01\x03");
        packet[4..6].copy_from_slice(&size.to_le_bytes());
        packet[6..10].copy_from_slice(&self.sequence.to_le_bytes());
        packet[11..23].copy_from_slice(&lights);
        // A rejected request terminates this session and discards the base.
        self.previous = Some(pixels);
        self.lights = lights;
        Ok(packet)
    }
}
