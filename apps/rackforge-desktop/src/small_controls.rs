//! Parameter events from the negotiated controller never enter the musical MIDI path.
pub(crate) mod actions;
pub(super) mod ports;
mod registry;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) use rackforge_core::controller_surface::{SurfaceBindings, SurfaceProfile};
pub(crate) use registry::ActiveSurfaces;

use super::{DesktopApp, desktop_audio};
use rackforge_midi_api::ParameterLinkMessage;
use std::{sync::Arc, time::Instant};

pub(crate) fn resolve_surface(
    package: rackforge_controller_api::ControllerProfile,
) -> anyhow::Result<SurfaceProfile> {
    SurfaceProfile::resolve(
        package,
        desktop_audio::stable_midi_source_key_from_id,
        desktop_audio::stable_midi_source_id,
    )
}

impl DesktopApp {
    pub(super) fn with_small_controller(
        &self,
        mut controllers: Vec<super::RegisteredController>,
    ) -> Vec<super::RegisteredController> {
        for profile in self.small_surfaces.profiles() {
            let id = &profile.package.driver_id;
            controllers.retain(|registered| registered.controller_id != *id);
            controllers.push(super::RegisteredController {
                controller_id: id.clone(),
                source: Some(profile.source.clone()),
                connected: true,
                identified: false,
            });
        }
        controllers
    }

    fn refresh_surface_links(&mut self) -> Result<(), String> {
        if self.audio.is_none() {
            return Ok(());
        }
        let links = self
            .session
            .read()
            .expect("session lock poisoned")
            .parameter_links
            .clone();
        self.replace_parameter_links(links)
    }

    pub(super) fn release_small_controls(&mut self, profile: Arc<SurfaceProfile>) {
        self.release_action_holds(&profile, 0);
        if let Some(mixer) = self.live_mixer.borrow_mut().as_mut() {
            mixer.release_faders(profile.key);
        }
        if self.small_surfaces.detach(&profile)
            && let Err(error) = self.refresh_surface_links()
        {
            self.status = error;
        }
    }

    pub(super) fn accept_small_controls(
        &mut self,
        profile: Arc<SurfaceProfile>,
        mut messages: Vec<[u8; 3]>,
    ) {
        match self.small_surfaces.attach(&profile) {
            Err(error) => {
                self.status = error.to_string();
                return;
            }
            Ok(true) => {
                if let Err(error) = self.refresh_surface_links() {
                    self.small_surfaces.detach(&profile);
                    self.status = error;
                    return;
                }
            }
            Ok(false) => {}
        }
        let now = Instant::now();
        if messages.is_empty() {
            return;
        }
        let live = profile
            .policy
            .actions
            .as_ref()
            .and_then(|layout| layout.live.as_ref())
            .filter(|_| {
                self.session
                    .read()
                    .is_ok_and(|s| s.active_mode == crate::SurfaceMode::Live)
            });
        if let Some(layer) = &profile.policy.layer {
            let custom = self
                .controller_maps
                .get(&profile.package.driver_id)
                .is_some_and(|map| map.modifier.is_some());
            messages.retain(|&[status, cc, value]| {
                if status != 0xb0 || cc != layer.switch_cc {
                    return true;
                }
                if custom && live.is_none() {
                    return false;
                }
                let alternate = value >= 64;
                if self.small_surfaces.alternate_layer(&profile) != alternate
                    && let Some(mixer) = self.live_mixer.borrow_mut().as_mut()
                {
                    mixer.release_faders(profile.key);
                }
                self.small_surfaces.set_alternate_layer(&profile, alternate);
                self.show_controller_host_value(
                    if alternate { "Layer B" } else { "Layer A" }.into(),
                    super::ControlFeedback::layer(alternate),
                );
                true
            });
        }
        if let Some(layout) = live {
            let alternate = self.small_surfaces.alternate_layer(&profile);
            messages.retain(|&message| {
                let [status, cc, value] = message;
                if status != 0xb0 {
                    return true;
                }
                let Some(target) = crate::live_mixer::MixTarget::resolve(layout, cc, alternate)
                else {
                    return true;
                };
                // Explicit links on a staged slot take precedence over the default mix.
                if self.session.read().is_ok_and(|state| {
                    state.parameter_links.iter().any(|link| {
                        let control = ParameterLinkMessage::ControlChange { controller: cc };
                        ((link.source.source_id == profile.source.id
                            && profile.adapt(link.clone(), true).message == control)
                            || (profile.inherits(link) && link.message == control))
                            && self.staged_slots.borrow().iter().any(|(slot, _)| {
                                rackforge_core::rack_graph::voice_matches_link_target(
                                    slot,
                                    &link.instance_id,
                                )
                            })
                    })
                }) {
                    return true;
                }
                self.observe_midi_learn_from_source(profile.source.clone(), 3, message, now);
                let delta = profile
                    .policy
                    .encoding(cc)
                    .map_or(0, |encoding| encoding.delta(value));
                let feedback = self
                    .live_mixer
                    .borrow_mut()
                    .as_mut()
                    .and_then(|m| m.adjust(profile.key, target, value, delta));
                if let Some((name, feedback)) = feedback {
                    self.show_controller_host_value(name, feedback);
                }
                false
            });
            if messages.is_empty() {
                return;
            }
        }
        for &message in &messages {
            if profile
                .policy
                .layer
                .as_ref()
                .is_some_and(|layer| message[0] == 0xb0 && message[1] == layer.switch_cc)
            {
                continue;
            }
            self.observe_midi_learn_from_source(profile.source.clone(), 3, message, now);
            self.apply_small_master_control(&profile, message);
        }
        if let Some(audio) = &self.audio
            && let Err(error) = audio.inject_parameter_controls(profile.key, messages)
        {
            self.status = error.to_string();
        }
    }

    fn apply_small_master_control(&mut self, surface: &SurfaceProfile, message: [u8; 3]) {
        use rackforge_session_api::{
            MasterLevel, MasterPan, RackForgeParameterId, RackForgeParameterValue,
        };
        let package = &surface.package;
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
                ((link.source.source_id == surface.source.id
                    && surface.adapt(link.clone(), true).message == cc)
                    || (surface.inherits(link) && link.message == cc))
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
            (state.master_level, state.master_pan)
        };
        let delta = surface
            .policy
            .encoding(message[1])
            .map(|mode| mode.delta(input.value));
        let parameter = match input.parameter {
            RackForgeParameterId::MasterLevel => {
                let level = if let Some(turn) = delta {
                    let limit = i32::from(MasterLevel::MAX);
                    let next = (i32::from(current.0.get()) + turn * limit / 127).clamp(0, limit);
                    MasterLevel::new(next as u16).expect("clamped level")
                } else {
                    MasterLevel::from_midi(input.value)
                };
                RackForgeParameterValue::MasterLevel(level)
            }
            RackForgeParameterId::MasterPan => {
                let Some(turn) = delta else {
                    self.apply_controller_master_value(RackForgeParameterValue::MasterPan(
                        MasterPan::from_midi_with_center_snap(input.value),
                    ));
                    return;
                };
                let limit = i32::from(MasterPan::MAX);
                let next =
                    (i32::from(current.1.get()) + turn * 2 * limit / 127).clamp(-limit, limit);
                RackForgeParameterValue::MasterPan(
                    MasterPan::new(next as i16).expect("clamped pan"),
                )
            }
        };
        self.apply_controller_master_value(parameter);
    }
}
