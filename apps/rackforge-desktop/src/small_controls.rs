//! The USB bridge is a dedicated, link-only source. Its raw controls must
//! never play a synth or change an unassigned parameter.
mod bindings;
pub(super) use bindings::KeyLabBindings;
#[cfg(test)]
mod tests;

use super::{DesktopApp, desktop_audio};
use rackforge_midi_api::{
    MidiSourceDescriptor, MidiSourceId, ParameterLinkMessage, RelativeEncoding,
};
use std::time::Instant;

use keylab_essential_mk3::small_bindings::SOURCE_ID;
#[cfg(test)]
use keylab_essential_mk3::small_bindings::{FIRST_FADER, FIRST_KNOB};
pub(super) use keylab_essential_mk3::small_bindings::{configure_link, source};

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

    pub(super) fn accept_small_controls(&mut self, controller_id: &str, messages: Vec<[u8; 3]>) {
        if controller_id != keylab_essential_mk3::controller::package_profile().driver_id {
            // Forward only to this driver's registered, approved runtime source.
            if messages.is_empty() {
                return;
            }
            let Some(registration) = self.controller_semantic_profiles.get(controller_id) else {
                return;
            };
            let Some(id) = registration
                .runtime_source_id
                .clone()
                .and_then(|id| MidiSourceId::new(id).ok())
            else {
                return;
            };
            let key = desktop_audio::stable_midi_source_key_from_id(&id);
            let descriptor = MidiSourceDescriptor {
                id,
                name: registration
                    .runtime_source_name
                    .clone()
                    .unwrap_or_else(|| controller_id.to_owned()),
                primary: false,
            };
            for &message in &messages {
                self.observe_midi_learn_from_source(descriptor.clone(), 3, message, Instant::now());
            }
            if let Some(audio) = &self.audio
                && let Err(error) = audio.inject_midi_messages_from(key, messages)
            {
                self.status = error.to_string();
            }
            return;
        }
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
