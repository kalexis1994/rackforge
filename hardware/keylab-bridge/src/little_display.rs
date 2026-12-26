//! Stock MIDI display fallback for hosts without a running package supervisor.
use crate::protocol as keylab_protocol;
use anyhow::{Context, Result};
use midir::{MidiOutput, MidiOutputConnection};
use rackforge_surface_runtime::ScreenUpdate;
use std::{thread, time::Duration};

pub struct KeyLabDisplay {
    connection: MidiOutputConnection,
    switched_to_daw: bool,
    connected: bool,
}

impl KeyLabDisplay {
    pub fn open(port_name: &str) -> Result<Self> {
        let midi = MidiOutput::new("rackforge-desktop-keylab")
            .context("opening the Arturia display MIDI client")?;
        let port = midi
            .ports()
            .into_iter()
            .find(|port| midi.port_name(port).as_deref() == Ok(port_name))
            .with_context(|| format!("Arturia display output {port_name:?} disappeared"))?;
        let connection = midi
            .connect(&port, "rackforge-desktop-keylab-display")
            .map_err(|error| {
                anyhow::anyhow!("connecting Arturia display {port_name:?}: {error}")
            })?;
        let mut display = Self {
            connection,
            switched_to_daw: false,
            connected: false,
        };
        display.switched_to_daw = true;
        display.connected = true;
        let acquire = keylab_protocol::acquire_messages().map_err(anyhow::Error::msg)?;
        if let Err(error) = display.send_messages(acquire) {
            display.restore_best_effort();
            return Err(error);
        }
        println!("DESKTOP_KEYLAB_LITTLE_ACQUIRED name={port_name:?}");
        Ok(display)
    }

    fn send(&mut self, message: &[u8]) -> Result<()> {
        self.connection
            .send(message)
            .map_err(|error| anyhow::anyhow!("sending Arturia SysEx: {error}"))
    }

    fn send_messages(
        &mut self,
        messages: impl IntoIterator<Item = keylab_protocol::OutboundMessage>,
    ) -> Result<()> {
        for message in messages {
            self.send(&message.bytes)?;
            if message.settle_after_ms != 0 {
                thread::sleep(Duration::from_millis(u64::from(message.settle_after_ms)));
            }
        }
        Ok(())
    }

    pub fn render(&mut self, update: &ScreenUpdate) -> Result<()> {
        let messages =
            keylab_protocol::render_update_messages(update).map_err(anyhow::Error::msg)?;
        self.send_messages(messages)
    }

    pub fn restore_best_effort(&mut self) {
        if self.connected || self.switched_to_daw {
            if let Ok(messages) = keylab_protocol::restore_messages() {
                let _ = self.send_messages(messages);
            }
            self.connected = false;
            self.switched_to_daw = false;
        }
    }
}

use rackforge_surface_runtime::little_adapter::{InputPhase, LittleAdapter, TextDisplay};

pub struct StockAdapter;

impl LittleAdapter for StockAdapter {
    fn profile(&self) -> &'static rackforge_controller_api::ControllerProfile {
        crate::controller::package_profile()
    }

    fn owns_endpoint(&self, name: &str) -> bool {
        crate::controller::is_keylab_endpoint(name)
    }

    fn is_display_port(&self, name: &str) -> bool {
        crate::controller::little_driver(name).is_some()
    }

    fn decode(&self, message: &[u8]) -> Option<(rackforge_surface_runtime::Input, InputPhase)> {
        let keylab_protocol::ControllerEvent::Surface { input, phase } =
            keylab_protocol::parse_input(message)?;
        Some((input, phase))
    }

    fn open(&self, port: &str) -> Result<Box<dyn TextDisplay>, String> {
        let display = KeyLabDisplay::open(port).map_err(|error| error.to_string())?;
        Ok(Box::new(display))
    }
}

impl TextDisplay for KeyLabDisplay {
    fn render(&mut self, update: &ScreenUpdate) -> Result<(), String> {
        self.render(update).map_err(|error| error.to_string())
    }

    fn restore_best_effort(&mut self) {
        KeyLabDisplay::restore_best_effort(self);
    }
}
