//! SMALL over a virtual ordered byte stream. No USB or Web framing here.
use anyhow::{Result, bail, ensure};
use rackforge_surface_runtime::{
    Input,
    small::{PixelFormat, RetainedSurface, SmallScreen, Viewport, rackforge_color},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const HELLO: u8 = 1;
const CAPABILITIES: u8 = 2;
const PRESENT: u8 = 3;
const POLL: u8 = 4;
const ACK: u8 = 5;
const READ_CONTROLS: u8 = 0x40;
const CONTROL_CHANGES: u8 = 0x41;
const CONTROL_COUNT: usize = 21;
const PAGE: usize = 128;
const MAX_EVENTS: usize = 32;

pub(super) struct Terminal {
    stream: TcpStream,
    sequence: u32,
    previous: Option<RetainedSurface>,
    lights: [u8; 12],
    pub(super) viewport: Viewport,
    pub(super) fps: u8,
    pub(super) controls: bool,
}

impl Terminal {
    pub(super) async fn acquire(mut stream: TcpStream) -> Result<Self> {
        stream.set_nodelay(true)?;
        let caps = request(&mut stream, HELLO, &[], CAPABILITIES).await?;
        ensure!(
            (caps.len() == 6 || (caps.len() == 7 && caps[6] == 1))
                && caps[..5] == [128, 64, 1, 4, 1]
                && caps[5] > 0,
            "Incompatible KeyLab capabilities"
        );
        Ok(Self {
            stream,
            viewport: Viewport::KEYLAB,
            controls: caps.len() == 7,
            fps: caps[5].min(30),
            sequence: 0,
            previous: None,
            lights: [0; 12],
        })
    }

    #[cfg(desktop_host)]
    pub(super) async fn read_controls(&mut self) -> Result<Vec<[u8; 3]>> {
        ensure!(self.controls, "Bridge does not support auxiliary controls");
        let changes = request(&mut self.stream, READ_CONTROLS, &[], CONTROL_CHANGES).await?;
        crate::small_controls::decode_changes(&changes)
    }

    /// Only one outstanding frame. Any failure drops this session and its
    /// delta base. Reconnection always starts with all eight pages.
    pub(super) async fn sync(&mut self, screen: SmallScreen) -> Result<Vec<Input>> {
        ensure!(screen.viewport == self.viewport, "Incorrect LCD geometry");
        let lights = screen.keys.map(|key| {
            if key.enabled() {
                rackforge_color(key.accent()).map(|channel| channel >> 2)
            } else {
                [0; 3]
            }
        });
        let lights: [u8; 12] = lights.as_flattened().try_into()?;
        let mut old = [0; 1024];
        let first = self.previous.is_none();
        let current = if let Some(previous) = self.previous.as_mut() {
            old.copy_from_slice(previous.pixels());
            previous.update(screen, PixelFormat::MonoPages);
            previous
        } else {
            self.previous
                .insert(RetainedSurface::new(screen, PixelFormat::MonoPages))
        };
        let mut mask = 0u8;
        let mut pages = Vec::new();
        for (index, (before, after)) in old
            .as_chunks::<PAGE>()
            .0
            .iter()
            .zip(current.pixels().as_chunks::<PAGE>().0)
            .enumerate()
        {
            if first || before != after {
                mask |= 1 << index;
                pages.extend_from_slice(after);
            }
        }
        let reply = if mask != 0 || self.lights != lights {
            let Some(next) = self.sequence.checked_add(1) else {
                bail!("Frame sequence exhausted")
            };
            self.sequence = next;
            self.lights = lights;
            let mut body = Vec::with_capacity(17 + pages.len());
            body.extend(next.to_le_bytes());
            body.push(mask);
            body.extend(lights);
            body.extend(pages);
            request(&mut self.stream, PRESENT, &body, ACK).await?
        } else {
            request(&mut self.stream, POLL, &[], ACK).await?
        };
        decode_events(&reply, self.sequence)
    }
}

fn decode_events(reply: &[u8], sequence: u32) -> Result<Vec<Input>> {
    ensure!(
        (4..=4 + MAX_EVENTS).contains(&reply.len()) && reply[..4] == sequence.to_le_bytes(),
        "Invalid LCD acknowledgement"
    );
    reply[4..]
        .iter()
        .map(|code| {
            Ok(match code {
                1 => Input::Button1,
                2 => Input::Button2,
                3 => Input::Button3,
                4 => Input::Button4,
                5 => Input::Button1Long,
                6 => Input::Button2Long,
                7 => Input::Button3Long,
                8 => Input::Button4Long,
                9 => Input::EncoderPress,
                10 => Input::EncoderLeft,
                11 => Input::EncoderRight,
                _ => bail!("Unknown input code"),
            })
        })
        .collect()
}

async fn request(stream: &mut TcpStream, kind: u8, body: &[u8], expected: u8) -> Result<Vec<u8>> {
    let mut packet = Vec::with_capacity(6 + body.len());
    packet.extend([b'R', b'F', 1, kind]);
    packet.extend((body.len() as u16).to_le_bytes());
    packet.extend(body);
    stream.write_all(&packet).await?;
    let mut header = [0; 6];
    stream.read_exact(&mut header).await?;
    let length = u16::from_le_bytes([header[4], header[5]]) as usize;
    let limit = if expected == CONTROL_CHANGES {
        CONTROL_COUNT * 3
    } else {
        4 + MAX_EVENTS
    };
    ensure!(
        header[..4] == [b'R', b'F', 1, expected] && length <= limit,
        "Unexpected KeyLab response"
    );
    let mut reply = vec![0; length];
    stream.read_exact(&mut reply).await?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_keylab_validates_batch_before_dispatching_any_inputs() {
        assert_eq!(
            decode_events(&[3, 0, 0, 0, 4, 9, 11, 11, 7], 3).unwrap(),
            vec![
                Input::Button4,
                Input::EncoderPress,
                Input::EncoderRight,
                Input::EncoderRight,
                Input::Button3Long
            ]
        );
        for invalid in [
            &[3u8, 0, 0][..],
            &[4, 0, 0, 0, 1],
            &[3, 0, 0, 0, 1, 255],
            &[0; 37],
        ] {
            assert!(decode_events(invalid, 3).is_err());
        }
    }
}
