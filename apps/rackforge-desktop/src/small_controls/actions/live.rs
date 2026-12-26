//! LIVE surface ownership lasts for a single negotiated session.
use super::{DesktopApp, Guide, GuideRequest};
use crate::{HostActionTarget, live_mixer::MixTarget, web::SmallTarget};
use rackforge_controller_api::small::{
    ActionColor as Color, ActionLayout, ActionLights, LiveLayout, LiveSwitch,
};
use rackforge_surface_runtime::{
    Input,
    small::{LivePads, SmallScreen},
};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Transport {
    pending: Option<Receiver<rackforge_control_api::SequencerStatusV1>>,
    last: Option<Instant>,
    running: bool,
    recording: bool,
}

impl Transport {
    // Never wait for a status round trip on the display refresh path.
    fn poll(&mut self, app: &DesktopApp) {
        let Some(audio) = app.audio.as_ref() else {
            *self = Self::default();
            return;
        };
        if let Some(reply) = &self.pending {
            match reply.try_recv() {
                Ok(status) => {
                    self.running = status.running;
                    self.recording = status.lanes.iter().any(|lane| lane.capturing);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    *self = Self::default();
                    return;
                }
            }
            self.pending = None;
        }
        if self
            .last
            .is_none_or(|time| time.elapsed() >= Duration::from_millis(150))
        {
            self.pending = audio.request_sequencer_status().ok();
            self.last = Some(Instant::now());
        }
    }
}

fn lamps(
    layout: &ActionLayout,
    live: &LiveLayout,
    bank: Option<&LivePads>,
    state: &Transport,
    online: bool,
) -> ActionLights {
    let mut lights = ActionLights::default();
    for (i, button) in layout.controls.iter().enumerate() {
        let (color, active) = if let Some(pad) =
            live.pads.iter().position(|input| input == &button.input)
        {
            match bank.and_then(|b| b.rows.get(pad).map(|row| (row.active, b.selected == pad))) {
                Some((active, focused)) => {
                    if focused {
                        lights.focus = (i + 1) as u8;
                    }
                    (
                        if active {
                            Color::Green
                        } else if focused {
                            Color::Amber
                        } else {
                            Color::Blue
                        },
                        active,
                    )
                }
                None => (Color::Off, false),
            }
        } else {
            let Some(switch) = live.transport.get(&button.input) else {
                continue;
            };
            match switch {
                LiveSwitch::Previous if bank.is_some_and(|b| b.first + b.selected > 0) => {
                    (Color::Cyan, false)
                }
                LiveSwitch::Next if bank.is_some_and(|b| b.first + b.selected + 1 < b.total) => {
                    (Color::Cyan, false)
                }
                LiveSwitch::Play if online => (Color::Green, state.running),
                LiveSwitch::Stop if online => (Color::White, !state.running),
                LiveSwitch::Capture if online => (Color::Red, state.recording),
                LiveSwitch::Tap if online => (Color::Violet, false),
                _ => continue,
            }
        };
        lights.enabled |= 1 << i;
        if active {
            lights.active |= 1 << i;
        }
        lights.colors[i] = color;
    }
    lights
}

impl DesktopApp {
    fn live_switch(&mut self, key: LiveSwitch) {
        let action = match key {
            LiveSwitch::Previous | LiveSwitch::Next => {
                if self.menu.live_pads(1).is_some() {
                    self.menu.apply_small_input(
                        if key == LiveSwitch::Next {
                            Input::Button3
                        } else {
                            Input::Button2
                        },
                        |_| None,
                    );
                }
                return;
            }
            LiveSwitch::Play => HostActionTarget::TransportPlay,
            LiveSwitch::Stop => HostActionTarget::TransportStop,
            LiveSwitch::Tap => HostActionTarget::TapTempo,
            LiveSwitch::Capture => HostActionTarget::SequencerCaptureToggle,
        };
        self.apply_controller_host_action(action);
    }

    pub(super) fn live_actions(&mut self, request: &mut GuideRequest) -> (Guide, SmallScreen) {
        let layout = request.profile.policy.actions.as_ref().unwrap();
        let live = layout.live.as_ref().unwrap();
        let width = live.pads.len();
        let previous = request.previous.take().filter(|g| g.live.is_some());
        let mut selected = previous.as_ref().map_or(0, |g| g.selected);
        let linked = previous.is_some();
        let mut transport = previous.and_then(|g| g.live).unwrap_or_default();
        if linked {
            for &slot in &request.actions {
                if slot == 0 {
                    self.menu.preview_live_pad(width, None);
                } else if let Some(button) = layout.controls.get(usize::from(slot) - 1) {
                    if let Some(index) = live.pads.iter().position(|input| input == &button.input) {
                        self.menu.preview_live_pad(width, Some(index));
                        selected = index as u8;
                    } else if let Some(&switch) = live.transport.get(&button.input) {
                        self.live_switch(switch);
                        transport.last = None;
                    }
                }
            }
        }
        let alternate = self.small_surfaces.alternate_layer(&request.profile);
        let overlay = if request.help {
            self.menu.live_pads(width).and_then(|bank| {
                let count = bank.rows.len() as i32;
                selected = selected.min((count - 1) as u8);
                for input in &request.inputs {
                    let delta = match input {
                        Input::Button2 | Input::EncoderLeft => -1,
                        Input::Button3 | Input::EncoderRight => 1,
                        _ => 0,
                    };
                    selected = (i32::from(selected) + delta).rem_euclid(count) as u8;
                }
                bank.help(request.viewport, selected as usize)
            })
        } else if let Some(cursor) = request.layer_help
            && let Some(layer) = &request.profile.policy.layer
        {
            let mixer = self.live_mixer.borrow();
            cursor.render(request.viewport, &layer.guide_groups, alternate, |cc| {
                if let Some(target) = MixTarget::resolve(live, cc, alternate) {
                    return mixer
                        .as_ref()
                        .and_then(|m| m.binding(target))
                        .unwrap_or_default();
                }
                let session = self.session.read().unwrap();
                super::layer_help::master_target(
                    &request.profile,
                    cc,
                    session.master_level,
                    session.master_pan,
                )
                .map(|target| self.menu.layer_target_label("", None, target))
                .unwrap_or_default()
            })
        } else {
            None
        };
        let screen = if let Some(mut screen) = overlay {
            screen.stage = Some(
                self.web_servers
                    .controller_stage(self.small_stage(), request.viewport),
            );
            screen
        } else {
            self.apply_small_gestures(SmallTarget::Session, request.viewport, &request.inputs)
        };
        transport.poll(self);
        let lights = lamps(
            layout,
            live,
            self.menu.live_pads(width).as_ref(),
            &transport,
            self.audio.is_some(),
        );
        (
            Guide {
                instance: None,
                live: Some(transport),
                alternate,
                selected,
                second: false,
                lights,
            },
            screen,
        )
    }
}

#[cfg(all(test, feature = "bundled-controller"))]
#[test]
fn live_profile_maps_two_mixer_banks_and_separates_playing_and_previewed_cues() {
    let manifest: rackforge_controller_package::ControllerPackageManifest =
        toml::from_str(rackforge_controller_catalog::PROCESS_MANIFESTS[0]).unwrap();
    let profile = crate::small_controls::resolve_surface(manifest.profile()).unwrap();
    let layout = profile.policy.actions.as_ref().unwrap();
    let live = layout.live.as_ref().unwrap();
    assert_eq!(
        MixTarget::resolve(live, 105, false),
        Some(MixTarget::Level(0))
    );
    assert_eq!(
        MixTarget::resolve(live, 112, true),
        Some(MixTarget::Level(15))
    );
    assert_eq!(MixTarget::resolve(live, 96, true), Some(MixTarget::Pan(8)));
    assert_eq!(MixTarget::resolve(live, 104, true), None);
    let row = |active| rackforge_surface_runtime::small::Row {
        label: "Intro".into(),
        value: "EP".into(),
        illustration: None,
        active,
    };
    let bank = LivePads {
        first: 0,
        selected: 1,
        total: 2,
        rows: vec![row(true), row(false)],
    };
    let state = Transport {
        running: true,
        recording: true,
        ..Default::default()
    };
    let lights = lamps(layout, live, Some(&bank), &state, true);
    assert_eq!(lights.focus, 2);
    assert_eq!(
        &lights.colors[..3],
        &[Color::Green, Color::Amber, Color::Off]
    );
    assert_eq!(lights.active & 255, 1);
    assert_eq!(lights.enabled & 255, 255);
    let bit = |input: &str| {
        1u32 << layout
            .controls
            .iter()
            .position(|c| c.input == input)
            .unwrap()
    };
    assert_ne!(lights.enabled & bit("rewind"), 0);
    assert_eq!(lights.enabled & bit("forward"), 0);
    assert_ne!(lights.active & bit("play"), 0);
    assert_ne!(lights.active & bit("record"), 0);
    assert_eq!(lights.active & bit("stop"), 0);
    assert_eq!(
        ActionLights::decode(lights.encode(), layout.controls.len()),
        Some(lights)
    );
    let mut invalid = profile.policy.clone();
    invalid
        .actions
        .as_mut()
        .unwrap()
        .live
        .as_mut()
        .unwrap()
        .levels
        .push(96);
    assert!(invalid.validate().is_err());
}
