//! PC-side adapter for the dedicated SMALL display, never the vendor MIDI ports.
use anyhow::{Context, Result, bail, ensure};
#[cfg(not(target_family = "wasm"))]
use midir::{Ignore, MidiInput, MidiOutput};
#[cfg(not(target_family = "wasm"))]
use std::sync::mpsc;
use std::time::Duration;

#[cfg(target_family = "wasm")]
mod browser;
mod control_protocol;
#[cfg(not(target_family = "wasm"))]
mod display;
mod display_transfer;
#[cfg(not(target_family = "wasm"))]
mod emulator;
mod frame_patch;
mod frame_route;
mod mapping;
mod panel;
mod panel_protocol;
mod panel_settings;
mod parameters;
mod performance;
mod performance_protocol;
mod refresh_protocol;
mod session;
mod settling_protocol;
mod surface;
mod wire;
pub use parameters::decode_changes;

#[cfg(not(target_family = "wasm"))]
pub use display::{serve, serve_emulator};
use panel_settings::PanelSettings;

pub fn is_controller_port(name: &str) -> bool {
    name == NAME
}

const NAME: &str = "RackForge SMALL MIDI";
const HELLO: &[u8] = b"RF\x01\x01\0\0";
const PANEL_CAPS: &[u8] = b"RF\x01\x02\x06\0\x80\x40\x01\x04\x01\x0f";
const POLL: &[u8] = b"RF\x01\x04\0\0";

struct Device {
    #[cfg(not(target_family = "wasm"))]
    _input: midir::MidiInputConnection<()>,
    #[cfg(not(target_family = "wasm"))]
    output: midir::MidiOutputConnection,
    #[cfg(not(target_family = "wasm"))]
    responses: mpsc::Receiver<Vec<u8>>,
    sequence: u32,
    refresh: bool,
    base: frame_patch::CommittedFrame,
}
impl Device {
    #[cfg(not(target_family = "wasm"))]
    fn open(mut input: MidiInput, output: MidiOutput) -> Result<Self> {
        let sources: Vec<_> = input
            .ports()
            .into_iter()
            .filter(|p| {
                input
                    .port_name(p)
                    .is_ok_and(|name| is_controller_port(&name))
            })
            .collect();
        let sinks: Vec<_> = output
            .ports()
            .into_iter()
            .filter(|p| {
                output
                    .port_name(p)
                    .is_ok_and(|name| is_controller_port(&name))
            })
            .collect();
        let ([source], [sink]) = (sources.as_slice(), sinks.as_slice()) else {
            bail!("Expected exactly one RackForge SMALL MIDI pair")
        };
        input.ignore(Ignore::None);
        let (send, responses) = mpsc::sync_channel(1);
        let listener = input
            .connect(
                source,
                "SMALL replies",
                move |_, bytes, _| {
                    let mut packet = [0; 42];
                    if let Some(n) = wire::decode(bytes, &mut packet) {
                        let _ = send.try_send(packet[..n].to_vec());
                    }
                },
                (),
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let connection = output
            .connect(sink, "SMALL requests")
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Self {
            _input: listener,
            output: connection,
            responses,
            sequence: 0,
            refresh: false,
            base: Default::default(),
        })
    }
    #[cfg(not(target_family = "wasm"))]
    fn exchange_raw(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let mut data = [0; wire::MAX_SYSEX];
        let n = wire::encode(packet, &mut data).context("Invalid SMALL packet")?;
        self.output
            .send(&data[..n])
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(self.responses.recv_timeout(Duration::from_millis(900))?)
    }
    fn request(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let config = PanelSettings::parse(packet);
        ensure!(
            packet == HELLO
                || config.is_some()
                || packet == POLL
                || (packet.starts_with(b"RF\x01\x03")
                    && packet.len() >= 23
                    && packet.len() == 23 + 128 * packet[10].count_ones() as usize
                    && packet.len() == 6 + u16::from_le_bytes([packet[4], packet[5]]) as usize),
            "Invalid SMALL request"
        );
        let patch = if self.refresh && packet[3] == 3 {
            self.base.encode(packet)
        } else {
            None
        };
        let reply = self.exchange_raw(patch.as_deref().unwrap_or(packet))?;
        if packet == HELLO {
            self.base = Default::default();
            self.sequence = 0;
            self.refresh = [
                refresh_protocol::CAPABILITIES,
                refresh_protocol::STREAM_CAPABILITIES,
                refresh_protocol::DMA_CAPABILITIES,
                refresh_protocol::TUNING_CAPABILITIES,
            ]
            .contains(&reply.as_slice());
            ensure!(
                self.refresh || reply == control_protocol::CAPABILITIES,
                "Unsupported SMALL firmware capabilities"
            );
            let mut caps = PANEL_CAPS.to_vec();
            caps[11] = reply[11];
            return Ok(caps);
        } else if let Some(settings) = config {
            let mut expected = settings.packet();
            expected[3] = 7;
            ensure!(reply == expected, "Panel settings not confirmed");
        } else {
            ensure!(
                (10..=36).contains(&reply.len())
                    && usize::from(reply[4]) + 6 == reply.len()
                    && reply[5] == 0
                    && reply[..4] == *b"RF\x01\x05"
                    && reply[10..].iter().all(|code| (1..=11).contains(code)),
                "Panel rejected the update or sent invalid gestures"
            );
            let expected = if packet == POLL {
                self.sequence
            } else {
                u32::from_le_bytes(packet[6..10].try_into()?)
            };
            ensure!(reply[6..10] == expected.to_le_bytes(), "Wrong sequence");
            if self.refresh && packet != POLL {
                self.base.commit(packet);
            }
            self.sequence = expected;
        }
        Ok(reply)
    }
}

fn profile_path(name: &str) -> std::path::PathBuf {
    std::env::var_os("RACKFORGE_SURFACE_PROFILES")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join(name)
}
