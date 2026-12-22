//! The USB bridge is a dedicated, link-only source. Its raw controls must
//! never play a synth or change an unassigned parameter.
mod bindings;
pub(super) use bindings::KeyLabBindings;
#[cfg(test)]
mod tests;

use super::{DesktopApp, desktop_audio};
use rackforge_midi_api::{
    MidiSourceDescriptor, MidiSourceId, ParameterLink, ParameterLinkMessage, RelativeEncoding,
};
use std::time::Instant;

const SOURCE_ID: &str = "rackforge.small.keylab";
// The package's program assigns consecutive CCs on channel one.
const FIRST_FADER: u8 = 105;
const FIRST_KNOB: u8 = 96;
const OLD_FADERS: [u8; 9] = [73, 75, 79, 72, 80, 81, 82, 83, 85];
const OLD_KNOBS: [u8; 9] = [74, 71, 76, 77, 93, 18, 19, 16, 17];

/// Validate the complete reply before MIDI Learn or audio sees any changes.
/// A bridge cannot forward arbitrary MIDI, channel modes or SysEx here.
pub(crate) fn decode_changes(bytes: &[u8]) -> anyhow::Result<Vec<[u8; 3]>> {
    use anyhow::ensure;
    let (records, remainder) = bytes.as_chunks::<3>();
    ensure!(
        remainder.is_empty() && records.len() <= 21,
        "Invalid control batch"
    );
    let mut seen = 0u32;
    let mut messages = Vec::with_capacity(records.len());
    for &[index, low, high] in records {
        ensure!(
            index < 21 && seen & (1 << index) == 0,
            "Invalid or repeated control"
        );
        seen |= 1 << index;
        let value = u16::from_le_bytes([low, high]);
        ensure!(
            value <= if index == 9 { 16383 } else { 127 },
            "Invalid control value"
        );
        messages.push(match index {
            0..=8 => [0xb0, FIRST_FADER + index, low],
            9 => [0xe0, low & 127, (value >> 7) as u8],
            10 => [0xb0, 1, low],
            11 => [0xb0, 64, low],
            _ => {
                ensure!(low != 0 && low != 64, "Invalid relative turn");
                [0xb0, FIRST_KNOB + (index - 12), low]
            }
        });
    }
    Ok(messages)
}

pub(super) fn source() -> MidiSourceDescriptor {
    MidiSourceDescriptor {
        id: MidiSourceId::new(SOURCE_ID.to_owned()).expect("valid SMALL source"),
        name: "KeyLab SMALL".into(),
        primary: false,
    }
}

/// Translate links learned with the first SMALL preview in memory only.
pub(super) fn configure_link(mut link: ParameterLink) -> ParameterLink {
    if link.source.source_id.as_str() == SOURCE_ID
        && let ParameterLinkMessage::ControlChange { controller } = &mut link.message
    {
        if let Some(index) = OLD_FADERS.iter().position(|cc| cc == controller) {
            *controller = FIRST_FADER + index as u8;
        } else if let Some(index) = OLD_KNOBS.iter().position(|cc| cc == controller) {
            *controller = FIRST_KNOB + index as u8;
        }
        if (FIRST_KNOB..FIRST_FADER).contains(controller) {
            link.transform.relative = Some(RelativeEncoding::TwosComplement);
        }
    }
    link
}

impl DesktopApp {
    pub(super) fn with_small_controller(
        &self,
        mut controllers: Vec<super::RegisteredController>,
    ) -> Vec<super::RegisteredController> {
        if self
            .small_controls_seen
            .is_some_and(|last| last.elapsed().as_secs() < 2)
        {
            let id = &keylab_essential_mk3::controller::package_profile().driver_id;
            controllers.retain(|registered| registered.controller_id != *id);
            controllers.push(super::RegisteredController {
                controller_id: id.clone(),
                source: Some(source()),
                connected: true,
                identified: false,
            });
        }
        controllers
    }

    pub(super) fn accept_small_controls(&mut self, messages: Vec<[u8; 3]>) {
        let now = Instant::now();
        self.small_controls_seen = Some(now);
        if messages.is_empty() {
            return;
        }
        let descriptor = source();
        let key = desktop_audio::stable_midi_source_key_from_id(&descriptor.id);
        for &message in &messages {
            self.observe_midi_learn_from_source(descriptor.clone(), 3, message, now);
            self.apply_small_master_control(message);
        }
        if let Some(audio) = &self.audio
            && let Err(error) = audio.inject_midi_messages_from(key, messages)
        {
            self.status = error.to_string();
        }
    }

    fn apply_small_master_control(&mut self, message: [u8; 3]) {
        use rackforge_session_api::{
            MasterLevel, MasterPan, RackForgeParameterId, RackForgeParameterValue,
        };
        let package = keylab_essential_mk3::controller::package_profile();
        let Some(input) = package
            .semantic_profile
            .as_ref()
            .and_then(|profile| super::rackforge_parameter_input(profile, &message))
        else {
            return;
        };
        let current = {
            let state = self.session.read().expect("session lock poisoned");
            let cc = ParameterLinkMessage::ControlChange {
                controller: message[1],
            };
            // A personal assignment of a master control must not also move the mix.
            if state.parameter_links.iter().any(|link| {
                (link.source.source_id.as_str() == SOURCE_ID || bindings::is_original_port(link))
                    && configure_link(link.clone()).message == cc
                    && (state
                        .active_instance_id
                        .as_ref()
                        .is_some_and(|id| id.as_str() == link.instance_id)
                        || self.staged_slots.borrow().iter().any(|(slot, _)| {
                            rackforge_core::rack_graph::voice_matches_link_target(
                                slot,
                                &link.instance_id,
                            )
                        }))
            }) {
                return;
            }
            let mapped = |plugin_id: &str| {
                self.controller_maps
                    .get(&package.driver_id)
                    .and_then(|map| map.plugin(plugin_id))
                    .is_some_and(|plugin| {
                        plugin
                            .mappings
                            .iter()
                            .any(|mapping| mapping.input.message == cc)
                    })
            };
            let slots = self.staged_slots.borrow();
            if slots
                .iter()
                .any(|(_, plugin)| mapped(&plugin.manifest().id))
                || (slots.is_empty()
                    && self.plugins.iter().any(|plugin| {
                        state
                            .active_instance_id
                            .as_ref()
                            .is_some_and(|id| id.as_str() == plugin.instance_id)
                            && mapped(&plugin.plugin_id)
                    }))
            {
                return;
            }
            state.master_pan
        };
        let parameter = match input.parameter {
            RackForgeParameterId::MasterLevel => {
                RackForgeParameterValue::MasterLevel(MasterLevel::from_midi(input.value))
            }
            RackForgeParameterId::MasterPan => {
                // The bridge already reports signed deltas, not absolute readings.
                let turn = RelativeEncoding::TwosComplement.delta(input.value);
                let limit = i32::from(MasterPan::MAX);
                let next = (i32::from(current.get()) + turn * 2 * limit / 127).clamp(-limit, limit);
                RackForgeParameterValue::MasterPan(
                    MasterPan::new(next as i16).expect("clamped pan"),
                )
            }
        };
        self.apply_controller_master_value(parameter);
    }
}
