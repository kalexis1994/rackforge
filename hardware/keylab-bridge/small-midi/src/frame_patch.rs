//! Encode only against the last confirmed physical LCD. Each USB session
//! starts with a raw, complete image. The TCP protocol stays unchanged.
use crate::refresh_protocol::{INVERT_COLUMNS, PATCH};

#[derive(Default)]
pub(super) struct CommittedFrame {
    pixels: Option<[u8; 1024]>,
}

fn selected_pages(frame: &[u8]) -> impl Iterator<Item = (usize, &[u8; 128])> {
    (0..8)
        .filter(|page| frame[10] & (1 << page) != 0)
        .zip(frame[23..].as_chunks::<128>().0)
}

impl CommittedFrame {
    pub fn commit(&mut self, frame: &[u8]) {
        let pixels = self.pixels.get_or_insert([0; 1024]);
        for (page, data) in selected_pages(frame) {
            pixels[page * 128..][..128].copy_from_slice(data);
        }
    }

    pub fn encode(&self, frame: &[u8]) -> Option<Vec<u8>> {
        let pixels = self.pixels.as_ref()?;
        let mut packet = frame[..23].to_vec();
        for (page, data) in selected_pages(frame) {
            encode_page(&pixels[page * 128..][..128], data, &mut packet);
            if packet.len() >= frame.len() {
                return None;
            }
        }
        if frame[10] == 0 {
            return None;
        }
        packet[3] = PATCH;
        let length = (packet.len() - 6) as u16;
        packet[4..6].copy_from_slice(&length.to_le_bytes());
        Some(packet)
    }
}

fn encode_page(base: &[u8], page: &[u8], output: &mut Vec<u8>) {
    let mut index = 0;
    while index < 128 {
        let start = index;
        while index < 128 && page[index] == base[index] {
            index += 1;
        }
        if index != start {
            output.push((index - start - 1) as u8);
            continue;
        }
        // Moving a selection toggles the same rows across different glyphs.
        let mask = base[start] ^ page[start];
        let mut end = start + 1;
        while end < 128 && base[end] ^ page[end] == mask {
            end += 1;
        }
        if end - start >= 4 {
            output.extend([INVERT_COLUMNS, (end - start - 1) as u8, mask]);
            index = end;
            continue;
        }
        let limit = (index + 64).min(128);
        while index < limit && page[index] == page[start] && page[index] != base[index] {
            index += 1;
        }
        if index - start >= 3 {
            output.extend([192 + (index - start - 1) as u8, page[start]]);
            continue;
        }
        while index < limit && page[index] != base[index] {
            if index + 2 < 128 && page[index..index + 3] == [page[index]; 3] {
                break;
            }
            index += 1;
        }
        output.push(128 + (index - start - 1) as u8);
        output.extend_from_slice(&page[start..index]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refresh_protocol::{FULL_WIDTH, expand};

    fn screen(step: u8) -> [u8; 1024] {
        std::array::from_fn(|i| {
            if i % 128 < step as usize {
                0xff
            } else {
                (i % 17) as u8
            }
        })
    }

    fn frame(mask: u8, pixels: [u8; 1024]) -> Vec<u8> {
        let mut request = vec![0; 23];
        request[..4].copy_from_slice(b"RF\x01\x03");
        request[10] = mask;
        for (i, page) in pixels.as_chunks::<128>().0.iter().enumerate() {
            if mask & (1 << i) != 0 {
                request.extend(page);
            }
        }
        let length = (request.len() - 6) as u16;
        request[4..6].copy_from_slice(&length.to_le_bytes());
        request
    }

    #[test]
    fn every_page_mask_round_trips_against_the_acknowledged_base() {
        let mut base = CommittedFrame::default();
        let first = frame(255, screen(0));
        assert!(base.encode(&first).is_none());
        base.commit(&first);
        let mut pixels = screen(0);
        for mask in 0..=255 {
            let current = screen(mask % 100);
            let raw = frame(mask, current);
            let Some(patch) = base.encode(&raw) else {
                assert_eq!(mask, 0);
                continue;
            };
            assert!(patch.len() < raw.len());
            assert_eq!(base.pixels.unwrap(), pixels);
            let mut expanded = [0; 1047];
            let mut spans = FULL_WIDTH;
            let n = expand(&patch, &pixels, &mut expanded, &mut spans).unwrap();
            assert_eq!(&expanded[..n], raw);
            for (i, (start, end)) in spans.into_iter().enumerate() {
                if mask & (1 << i) == 0 {
                    continue;
                }
                let range = i * 128 + start as usize..i * 128 + end as usize;
                pixels[range.clone()].copy_from_slice(&current[range]);
                assert_eq!(pixels[i * 128..][..128], current[i * 128..][..128]);
            }
            base.commit(&raw);
            assert_eq!(base.pixels.unwrap(), pixels);
        }
        base.commit(&frame(255, [0; 1024]));
        assert!(
            base.encode(&frame(255, std::array::from_fn(|i| (i % 127 + 1) as u8)))
                .is_none()
        );
    }

    #[test]
    fn rejects_truncated_runs_overflow_trailing_data_and_missing_pages() {
        for bytes in [
            &[127, 1][..],
            &[INVERT_COLUMNS, 127],
            &[INVERT_COLUMNS, 128, 255],
            &[126, 1],
            &[255],
            &[129, 1],
            &[254, 1, 255, 2],
            &[],
        ] {
            let mut data = frame(1, [0; 1024]);
            data.truncate(23);
            data[3] = PATCH;
            data[4] = (17 + bytes.len()) as u8;
            data.extend(bytes);
            let mut spans = FULL_WIDTH;
            assert!(expand(&data, &[0; 1024], &mut [0; 1047], &mut spans).is_none());
        }
    }
}
