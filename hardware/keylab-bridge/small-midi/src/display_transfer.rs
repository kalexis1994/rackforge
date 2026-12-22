//! Bound the time the firmware spends writing SPI before servicing its
//! scanner. The host gets one acknowledgement for all parts of a frame.
use super::{Device, POLL, Result, ensure};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct DisplayTransfer {
    gestures: VecDeque<u8>,
}

impl DisplayTransfer {
    pub(super) fn exchange(
        &mut self,
        device: &mut Device,
        request: &[u8],
        scanning: bool,
    ) -> Result<Vec<u8>> {
        // The first frame must be complete. Scanning starts after that frame.
        let parts =
            if scanning && !device.refresh && request != POLL && request[10].count_ones() > 4 {
                Some(split(request)?)
            } else {
                None
            };
        let mut reply = if let Some([first, second]) = parts {
            let ack = device.request(&first)?;
            self.gestures.extend(&ack[10..]);
            device.request(&second)?
        } else {
            device.request(request)?
        };
        self.merge(&mut reply)?;
        Ok(reply)
    }

    fn merge(&mut self, ack: &mut Vec<u8>) -> Result<()> {
        self.gestures.extend(ack.drain(10..));
        ensure!(self.gestures.len() <= 128, "Panel gesture queue full");
        // Leave room for console and surface bindings in the Desktop batch.
        ack.extend(self.gestures.drain(..self.gestures.len().min(26)));
        ack[4] = (ack.len() - 6) as u8;
        Ok(())
    }
}

/// The frame router has already validated the mask and page payload.
/// The second transfer consumes one extra USB sequence, invisible to Desktop.
pub(crate) fn split(request: &[u8]) -> Result<[Vec<u8>; 2]> {
    let mut remaining = request[10];
    for _ in 0..4 {
        remaining &= remaining - 1;
    }
    let sequence = u32::from_le_bytes(request[6..10].try_into()?);
    let next = sequence
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Sequence exhausted"))?;
    let (head, tail) = request.split_at(23 + 4 * 128);
    let mut first = head.to_vec();
    first[10] ^= remaining;
    let mut second = request[..23].to_vec();
    second.extend(tail);
    second[10] = remaining;
    second[6..10].copy_from_slice(&next.to_le_bytes());
    for part in [&mut first, &mut second] {
        let length = (part.len() - 6) as u16;
        part[4..6].copy_from_slice(&length.to_le_bytes());
    }
    Ok([first, second])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_frames_reassemble_in_order_with_independent_sequences() {
        for mask in (0u8..=255).filter(|m| m.count_ones() > 4) {
            let mut frame = b"RF\x01\x03\0\0\x09\0\0\0".to_vec();
            frame.push(mask);
            frame.extend([21; 12]);
            for page in 0..8 {
                if mask & (1 << page) != 0 {
                    frame.extend([page; 128]);
                }
            }
            let [first, second] = split(&frame).unwrap();
            assert_eq!(first[10].count_ones(), 4);
            assert_eq!(first[10] & second[10], 0);
            assert_eq!(first[10] | second[10], mask);
            assert_eq!(first[6], 9);
            assert_eq!(second[6], 10);
            assert_eq!([&first[23..], &second[23..]].concat(), frame[23..]);
            for packet in [first, second] {
                assert_eq!(
                    packet.len(),
                    6 + u16::from_le_bytes([packet[4], packet[5]]) as usize
                );
                assert_eq!(packet[11..23], [21; 12]);
            }
        }
    }

    #[test]
    fn inputs_from_both_acks_survive_the_packet_limit() {
        let mut display = DisplayTransfer::default();
        display.gestures.extend([10; 24]);
        let mut ack = vec![0; 10];
        ack.extend([11; 10]);
        display.merge(&mut ack).unwrap();
        assert_eq!(ack[10..34], [10; 24]);
        assert_eq!(ack[34..], [11; 2]);
        ack.truncate(10);
        display.merge(&mut ack).unwrap();
        assert_eq!(ack[10..], [11; 8]);
    }
}
