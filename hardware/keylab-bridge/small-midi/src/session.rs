//! Translate one ordered Desktop conversation into device requests.
use super::*;

pub(super) struct Session {
    device: Device,
    profile: mapping::Profile,
    route: frame_route::FrameRoute,
    pub surface: surface::LiveSurface,
    controls: performance::LiveControls,
    display: display_transfer::DisplayTransfer,
    linked: bool,
}

impl Session {
    pub fn open() -> Result<Self> {
        #[cfg(target_family = "wasm")]
        let device = Device {
            sequence: 0,
            refresh: false,
            base: Default::default(),
        };
        #[cfg(not(target_family = "wasm"))]
        let device = Device::open(
            MidiInput::new("SMALL input")?,
            MidiOutput::new("SMALL output")?,
        )?;
        Ok(Self {
            device,
            profile: mapping::Profile::new()?,
            route: Default::default(),
            surface: Default::default(),
            controls: Default::default(),
            display: Default::default(),
            linked: false,
        })
    }

    pub fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let device = &mut self.device;
        if !self.linked {
            ensure!(packet == HELLO, "Expected SMALL handshake");
            let mut reply = device.request(HELLO)?;
            // Advertise auxiliary controls only to the local Desktop terminal.
            reply[4] += 1;
            reply.push(1);
            self.linked = true;
            return Ok(reply);
        }
        if packet == b"RF\x01\x40\0\0" {
            return self.controls.poll(device);
        }
        let old = self.profile.active.settings;
        self.profile.reload(device)?;
        let new = self.profile.active.settings;
        if (old.hold_ms, old.transitions, old.reverse)
            != (new.hold_ms, new.transitions, new.reverse)
        {
            self.surface.reset_bindings();
        }
        let request = self
            .route
            .forward(packet, &self.profile.active, device.sequence)?;
        let mut reply = self
            .display
            .exchange(device, &request, self.controls.armed())?;
        reply[6..10].copy_from_slice(&self.route.desktop_sequence.to_le_bytes());
        for event in &mut reply[10..] {
            *event = self.profile.active.event(*event);
        }
        self.surface
            .sync(device, &mut reply, self.route.soft_key_colors())?;
        reply[4] = (reply.len() - 6) as u8;
        Ok(reply)
    }

    pub fn fader_positions(&self) -> Vec<u8> {
        self.controls.fader_positions()
    }

    pub fn notes(&mut self) -> Result<rackforge_controller_api::small::PerformanceBatch> {
        let mut batch = self.controls.notes(&mut self.device)?;
        self.surface.actions.notes(&mut batch);
        Ok(batch)
    }

    pub fn release(&mut self) {
        if self.linked {
            // HELLO resets the firmware scanner and restores its idle screen.
            let _ = self.device.request(HELLO);
        }
    }
}
