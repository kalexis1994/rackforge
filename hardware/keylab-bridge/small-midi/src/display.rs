//! process-v1 SMALL adapter. Only this driver knows the physical RF packets.
use super::{HELLO, NAME, POLL, parameters, session::Session};
use anyhow::{Context, Result, ensure};
use rackforge_controller_api::small::{
    DisplayFormat, DisplayReady, FrameHeader, FrameReply, Gesture, SMALL_V1, SmallDisplay,
};
use std::io::Write;
mod stream;
use stream::{DisplayEndpoint, FrameReader, send_performance};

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

pub fn serve_emulator(driver: &str, display: &SmallDisplay) -> Result<()> {
    ensure!(display.emulator, "Emulation is not enabled");
    let mut emulator = super::emulator::Emulator::connect()?;
    run(&mut emulator, driver, display)
}

fn run(endpoint: &mut impl DisplayEndpoint, driver: &str, display: &SmallDisplay) -> Result<()> {
    let caps = endpoint.exchange(HELLO)?;
    ensure!(
        matches!(caps.len(), 12 | 13) && caps[6..11] == [128, 64, 1, 4, 1],
        "Unexpected capabilities"
    );
    let controls_available = caps.get(12) == Some(&1);
    let mut action_count = 0;
    if controls_available
        && display.parameter_controls
        && let Some(mapping) = &display.mapping
        && let Some(layout) = &mapping.actions
        && let Some(actions) = endpoint.actions()
    {
        actions.configure(layout, mapping.layer.as_ref().map(|l| l.switch_cc))?;
        action_count = layout.controls.len();
    }
    let ready = DisplayReady {
        plugin_actions: action_count != 0,
        program_feedback: action_count != 0,
        driver: driver.into(),
        layout: SMALL_V1.into(),
        width: caps[6].into(),
        height: caps[7].into(),
        format: DisplayFormat::MonoPages,
        fps: caps[11].min(display.max_fps),
        parameter_controls: Some(controls_available && display.parameter_controls),
    };
    display
        .negotiate(&ready, driver)
        .map_err(anyhow::Error::msg)?;
    let mut output = std::io::stdout().lock();
    let input = FrameReader::spawn(action_count)?;
    writeln!(output, "{}", serde_json::to_string(&ready)?)?;
    output.flush()?;
    let mut panel = Panel::default();
    let mut live = false;
    while let Some((header, lights, pixels)) =
        input.next(live, || send_performance(&mut output, endpoint.notes()?))?
    {
        if let Some(actions) = endpoint.actions() {
            actions.present(lights);
            actions.program_light = header.program_light;
        }
        let sequence = header.sequence;
        let packet = panel.present(&header, pixels)?;
        let reply = endpoint.exchange(&packet)?;
        ensure!(
            reply.get(6..10) == Some(panel.sequence.to_le_bytes().as_slice()),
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
        let mut controls = if header.poll_controls && controls_available {
            let changes = endpoint.exchange(b"RF\x01\x40\0\0")?;
            parameters::decode_changes(&changes[6..])?
        } else {
            Vec::new()
        };
        live = endpoint.physical()
            && display.performance_midi
            && header.poll_controls
            && controls_available;
        if live {
            let mut batch = endpoint.notes()?;
            stream::separate_expression(&mut controls, &mut batch);
            send_performance(&mut output, batch)?;
        }
        let (actions, held_actions) = endpoint
            .actions()
            .map(|a| {
                (
                    a.finish(&mut controls),
                    if live { a.held_actions() } else { 0 },
                )
            })
            .unwrap_or_default();
        let response = FrameReply {
            open_programs: endpoint
                .actions()
                .is_some_and(|a| std::mem::take(&mut a.open_programs))
                && header.poll_controls,
            guide_held: header.poll_controls
                && endpoint.actions().is_some_and(|a| a.bank_button.held),
            layer_held: header.poll_controls
                && endpoint.actions().is_some_and(|a| a.layer_button.held),
            positions: if header.poll_controls && lights.enabled != 0 {
                endpoint.positions()
            } else {
                Vec::new()
            },
            actions,
            held_actions,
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
        program_light: Default::default(),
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
