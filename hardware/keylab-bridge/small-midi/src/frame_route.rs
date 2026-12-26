//! Desktop counts UI frames. The USB device also counts live indicator overrides.
use super::{mapping::Mapping, *};

#[derive(Default)]
pub struct FrameRoute {
    pub desktop_sequence: u32,
    logical: [u8; 12],
    sent: [u8; 12],
}

impl FrameRoute {
    pub fn soft_key_colors(&self) -> &[u8; 12] {
        &self.sent
    }

    pub fn forward(
        &mut self,
        packet: &[u8],
        mapping: &Mapping,
        device_sequence: u32,
    ) -> Result<Vec<u8>> {
        if packet != POLL {
            ensure!(
                packet.starts_with(b"RF\x01\x03")
                    && packet.len() >= 23
                    && packet.len() == 23 + packet[10].count_ones() as usize * 128
                    && packet.len() == 6 + u16::from_le_bytes([packet[4], packet[5]]) as usize
                    && packet[11..23].iter().all(|v| *v <= 63),
                "Invalid desktop frame"
            );
            ensure!(
                self.desktop_sequence != 0 || packet[10] == 255,
                "Initial update must include all pages"
            );
            ensure!(
                Some(u32::from_le_bytes(packet[6..10].try_into()?))
                    == self.desktop_sequence.checked_add(1),
                "Desktop frame out of order"
            );
            self.desktop_sequence += 1;
            self.logical.copy_from_slice(&packet[11..23]);
        }
        ensure!(self.desktop_sequence > 0, "Expected initial frame");
        let desired = mapping.lights(&self.logical);
        if packet == POLL && self.sent == desired {
            return Ok(POLL.to_vec());
        }
        let mut request = packet.to_vec();
        if packet == POLL {
            request.resize(23, 0);
            request[3..6].copy_from_slice(&[3, 17, 0]);
        }
        request[6..10].copy_from_slice(
            &device_sequence
                .checked_add(1)
                .context("Sequence exhausted")?
                .to_le_bytes(),
        );
        request[11..23].copy_from_slice(&desired);
        // Any subsequent USB failure tears down this entire session.
        self.sent = desired;
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_override_during_poll_only_advances_the_physical_sequence() -> Result<()> {
        let mut route = FrameRoute::default();
        let normal = Mapping::default();
        let mut frame = vec![0; 1047];
        frame[..11].copy_from_slice(b"RF\x01\x03\x11\x04\x01\0\0\0\xff");
        frame[11] = 1;
        assert!(route.forward(POLL, &normal, 0).is_err());
        assert_eq!(route.forward(&frame, &normal, 0)?, frame);
        let edited =
            Mapping::parse(&include_str!("../panel.txt").replace("colors=auto", "colors=FF0000"))?;
        let update = route.forward(POLL, &edited, 1)?;
        assert_eq!(update.len(), 23);
        assert_eq!(&update[6..14], &[2, 0, 0, 0, 0, 63, 0, 0]);
        assert_eq!(route.desktop_sequence, 1);
        assert_eq!(route.forward(POLL, &edited, 2)?, POLL);
        frame[6] = 2;
        assert_eq!(route.forward(&frame, &normal, 2)?[6], 3);
        assert_eq!(route.desktop_sequence, 2);
        assert!(route.forward(&frame, &normal, 3).is_err());
        Ok(())
    }
}
