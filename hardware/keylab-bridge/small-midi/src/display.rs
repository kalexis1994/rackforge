//! process-v1 SMALL adapter. Only this driver knows the physical RF packets.
use super::{HELLO, NAME, POLL, parameters, session::Session};
use anyhow::{Context, Result, ensure};
use rackforge_controller_api::small::{
    DisplayFormat, DisplayReady, FrameHeader, FrameReply, Gesture, SMALL_V1, SmallDisplay,
};
use std::io::{Read, Write};

const GESTURES: [Gesture; 11] = [
    Gesture::Key1,
    Gesture::Key2,
    Gesture::Key3,
    Gesture::Key4,
    Gesture::Hold1,
    Gesture::Hold2,
    Gesture::Hold3,
    Gesture::Hold4,
    Gesture::Press,
    Gesture::Left,
    Gesture::Right,
];

#[derive(Default)]
struct Panel {
    sequence: u32,
    previous: Option<[u8; 1024]>,
    lights: [u8; 12],
}

impl Panel {
    fn present(&mut self, header: &FrameHeader, pixels: [u8; 1024]) -> Result<Vec<u8>> {
        let lights = header.lights.map(|rgb| rgb.map(|channel| channel >> 2));
        let lights: [u8; 12] = lights.as_flattened().try_into()?;
        let mut packet = vec![0; 23];
        for (page, bytes) in pixels.chunks_exact(128).enumerate() {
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

pub fn serve(driver: &str, display: &SmallDisplay) -> Result<()> {
    ensure!(
        display.width == 128
            && display.height == 64
            && display.format == DisplayFormat::MonoPages
            && display.dedicated_midi_port.as_deref() == Some(NAME),
        "Incorrect KeyLab profile"
    );
    let mut session = Session::open()?;
    let result = run(&mut session, driver, display);
    session.release();
    result
}

fn run(session: &mut Session, driver: &str, display: &SmallDisplay) -> Result<()> {
    let caps = session.exchange(HELLO)?;
    let ready = DisplayReady {
        driver: driver.into(),
        layout: SMALL_V1.into(),
        width: caps[6].into(),
        height: caps[7].into(),
        format: DisplayFormat::MonoPages,
        fps: caps[11],
    };
    display
        .negotiate(&ready, driver)
        .map_err(anyhow::Error::msg)?;
    let mut output = std::io::stdout().lock();
    let mut input = std::io::stdin().lock();
    writeln!(output, "{}", serde_json::to_string(&ready)?)?;
    output.flush()?;
    let mut panel = Panel::default();
    for sequence in 1..=u32::MAX {
        let mut raw = [0; FrameHeader::SIZE];
        if input.read(&mut raw[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut raw[1..])?;
        let header = FrameHeader::decode(raw, sequence).context("Unexpected frame header")?;
        let mut pixels = [0; 1024];
        input.read_exact(&mut pixels)?;
        let packet = panel.present(&header, pixels)?;
        let reply = session.exchange(&packet)?;
        ensure!(
            reply[6..10] == panel.sequence.to_le_bytes(),
            "Stale LCD acknowledgement"
        );
        let gestures = reply[10..]
            .iter()
            .map(|&code| {
                GESTURES
                    .get(usize::from(code).wrapping_sub(1))
                    .copied()
                    .context("Unknown gesture")
            })
            .collect::<Result<Vec<_>>>()?;
        let controls = if header.poll_controls {
            let changes = session.exchange(b"RF\x01\x40\0\0")?;
            parameters::decode_changes(&changes[6..])?
        } else {
            Vec::new()
        };
        let response = FrameReply {
            sequence,
            gestures,
            controls,
        };
        response.validate(&header).map_err(anyhow::Error::msg)?;
        writeln!(output, "{}", serde_json::to_string(&response)?)?;
        output.flush()?;
    }
    Ok(())
}

#[test]
fn polls_do_not_advance_the_device_sequence_and_leds_are_independent() {
    let mut panel = Panel::default();
    let mut header = FrameHeader {
        sequence: 1,
        poll_controls: false,
        lights: [[0; 3]; 4],
    };
    let mut pixels = [0; 1024];
    assert_eq!(panel.present(&header, pixels).unwrap().len(), 1047);
    assert_eq!(panel.present(&header, pixels).unwrap(), POLL);
    pixels[384] = 1;
    let delta = panel.present(&header, pixels).unwrap();
    assert_eq!(delta.len(), 151);
    assert_eq!(delta[10], 8);
    assert_eq!(&delta[6..10], &2u32.to_le_bytes());
    header.lights[1] = [255, 0, 0];
    let update = panel.present(&header, pixels).unwrap();
    assert_eq!(update.len(), 23);
    assert_eq!(update[14], 63);
}
