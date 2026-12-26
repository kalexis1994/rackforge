//! A guide belongs to one display connection and one playing instrument.
use super::{DesktopApp, SurfaceProfile};
use crate::{ControlResponse, InstanceId, SurfaceMode};
use rackforge_controller_api::small::{ActionLayout, ActionLights};
use rackforge_surface_runtime::{
    Input,
    small::{ActionGuide, SmallScreen, Viewport},
};
use std::sync::Arc;

mod holds;
mod layer_help;
mod live;
pub(super) use holds::HeldActions;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PadBanks {
    ActionsOnly,
    TwoActionBanks,
    ActionsAndNotes,
}

impl PadBanks {
    fn for_plugin(layout: &ActionLayout, id: &str) -> Self {
        if layout.second_bank.contains_key(id) {
            Self::TwoActionBanks
        } else if layout.actions_only.contains(id) {
            Self::ActionsOnly
        } else {
            Self::ActionsAndNotes
        }
    }

    fn initial_second(self, previous: Option<bool>) -> bool {
        self != Self::ActionsOnly && previous.unwrap_or(self == Self::ActionsAndNotes)
    }

    fn tap(self, second: bool) -> Option<&'static str> {
        match self {
            Self::ActionsOnly => None,
            Self::TwoActionBanks => Some(if second { "1" } else { "2" }),
            Self::ActionsAndNotes => Some(if second { "Actions" } else { "Notes" }),
        }
    }

    fn notes(self, second: bool) -> bool {
        self == Self::ActionsAndNotes && second
    }
}

#[derive(Clone, Copy)]
struct Bank {
    alternate: bool,
    second: bool,
}

pub(crate) struct Guide {
    instance: Option<InstanceId>,
    live: Option<live::Transport>,
    alternate: bool,
    selected: u8,
    second: bool,
    pub lights: ActionLights,
}

pub(crate) struct GuideRequest {
    pub profile: Arc<SurfaceProfile>,
    pub viewport: Viewport,
    pub previous: Option<Guide>,
    pub session_visible: bool,
    pub open_programs: bool,
    pub help: bool,
    pub layer_help: Option<rackforge_surface_runtime::small::LayerCursor>,
    pub actions: Vec<u8>,
    pub positions: Vec<u8>,
    pub held_actions: u32,
    pub inputs: Vec<Input>,
    pub reply: tokio::sync::oneshot::Sender<(Option<Guide>, Option<SmallScreen>)>,
}

impl DesktopApp {
    pub(crate) fn action_guide(&mut self, mut request: GuideRequest) {
        if request.reply.is_closed() || !request.session_visible {
            self.release_action_holds(&request.profile, 0);
            let _ = request.reply.send((None, None));
            return;
        }
        if self
            .session
            .read()
            .is_ok_and(|s| s.active_mode == SurfaceMode::Live)
            && request
                .profile
                .policy
                .actions
                .as_ref()
                .is_some_and(|layout| layout.live.is_some())
        {
            self.release_action_holds(&request.profile, 0);
            let (guide, screen) = self.live_actions(&mut request);
            let _ = request.reply.send((Some(guide), Some(screen)));
            return;
        }
        let (guide, overlay) = match self.resolve_actions(&request) {
            Some((guide, screen)) => (Some(guide), screen),
            None => {
                self.release_action_holds(&request.profile, 0);
                (None, None)
            }
        };
        let overlay = overlay.or_else(|| self.layer_help_screen(&request));
        if request.open_programs
            && overlay.is_none()
            && self
                .session
                .read()
                .is_ok_and(|s| s.active_mode == SurfaceMode::Play)
        {
            self.menu.open_small_programs();
        }
        let screen = overlay.unwrap_or_else(|| {
            self.apply_small_gestures(
                crate::web::SmallTarget::Session,
                request.viewport,
                &request.inputs,
            )
        });
        if request.reply.send((guide, Some(screen))).is_err() {
            self.release_action_holds(&request.profile, 0);
        }
    }

    fn instrument_actions(
        &self,
        id: &InstanceId,
        layout: &ActionLayout,
        bank: Bank,
    ) -> Option<ActionGuide> {
        let plugin = self.plugins.iter().find(|p| p.instance_id == id.as_str())?;
        self.menu.plugin_actions_for_bank(
            id.as_str(),
            plugin.small_interface.as_ref()?,
            layout,
            bank.alternate,
            bank.second,
        )
    }

    fn activate_slot(
        &mut self,
        id: &InstanceId,
        profile: &Arc<SurfaceProfile>,
        bank: Bank,
        guide: &mut ActionGuide,
        positions: &[u8],
        slot: u8,
    ) -> Option<()> {
        let edit = guide.edit(slot)?;
        let momentary = guide.is_momentary(slot);
        if momentary && guide.lights().active & (1 << (slot - 1)) != 0 {
            // A gate that was already on belongs to another source.
            return Some(());
        }
        if let Some(batch) = guide.capture(slot, positions) {
            match self.audio.as_ref()?.apply_position_bank(id.as_str(), batch) {
                Ok(values) => {
                    self.live_state_dirty = Some(std::time::Instant::now());
                    self.show_small_parameter(id.as_str(), edit.index, edit.value);
                    for (index, value) in values {
                        self.menu.sync_instance_parameter(id.as_str(), index, value);
                    }
                }
                Err(error) => {
                    self.status = error.to_string();
                    return None;
                }
            }
        } else if let ControlResponse::Error { message, .. } =
            self.set_plugin_parameter(id, edit.index, edit.value)
        {
            self.status = message;
        } else if momentary {
            self.small_surfaces
                .holds
                .press(profile, id, slot, edit.index);
        }
        *guide = self
            .instrument_actions(id, profile.policy.actions.as_ref()?, bank)?
            .with_positions(positions.len())?;
        Some(())
    }

    fn resolve_actions(&mut self, request: &GuideRequest) -> Option<(Guide, Option<SmallScreen>)> {
        let layout = request.profile.policy.actions.as_ref()?;
        self.refresh_small_readback();
        let id = {
            let session = self.session.read().ok()?;
            if session.active_mode != SurfaceMode::Play {
                return None;
            }
            session.active_instance_id.clone()?
        };
        if request
            .previous
            .as_ref()
            .is_some_and(|g| g.instance.as_ref() != Some(&id))
        {
            return None;
        }
        let opening = request.previous.is_none();
        let alternate = self.small_surfaces.alternate_layer(&request.profile);
        let changed_layer = request
            .previous
            .as_ref()
            .is_some_and(|g| g.alternate != alternate);
        let plugin = self.plugins.iter().find(|p| p.instance_id == id.as_str())?;
        let banks = PadBanks::for_plugin(layout, &plugin.plugin_id);
        let mut bank = Bank {
            alternate,
            second: banks.initial_second(request.previous.as_ref().map(|g| g.second)),
        };
        let positions = if alternate {
            &[][..]
        } else {
            request.positions.as_slice()
        };
        self.release_action_holds(
            &request.profile,
            if changed_layer {
                0
            } else {
                request.held_actions
            },
        );
        // Resolve feedback and any new press against the released gate.
        let mut guide = self
            .instrument_actions(&id, layout, bank)?
            .with_positions(positions.len())?;
        let mut selected = guide.select(request.previous.as_ref().map_or(0, |g| g.selected), 0);
        if !opening && !changed_layer {
            // A tap and a pad can arrive in one poll. Apply them in reported order.
            for &slot in &request.actions {
                if slot == 0 {
                    let Some(label) = banks.tap(bank.second) else {
                        continue;
                    };
                    self.release_action_holds(&request.profile, 0);
                    bank.second = !bank.second;
                    guide = self
                        .instrument_actions(&id, layout, bank)?
                        .with_positions(positions.len())?;
                    selected = guide.select(0, 0);
                    self.show_controller_host_value(
                        format!("Bank {label}"),
                        crate::ControlFeedback::bank(label, bank.second),
                    );
                } else if guide.edit(slot).is_some()
                    && (!banks.notes(bank.second) || layout.hold_mask() & (1 << (slot - 1)) == 0)
                {
                    self.activate_slot(&id, &request.profile, bank, &mut guide, positions, slot)?;
                    selected = slot;
                }
            }
        }
        let notes = banks.notes(bank.second);
        let mut lights = guide.lights();
        if notes {
            lights.enabled &= !layout.hold_mask();
            lights.active &= lights.enabled;
        }
        let screen = request.help.then(|| {
            for &input in &request.inputs {
                match input {
                    Input::EncoderLeft | Input::Button2 => selected = guide.select(selected, -1),
                    Input::EncoderRight | Input::Button3 => selected = guide.select(selected, 1),
                    _ => {}
                }
            }
            if lights.accepts(selected) {
                lights.focus = selected;
            }
            let mut screen = guide.help_screen(
                request.viewport,
                selected,
                if notes { layout.hold_mask() } else { 0 },
            );
            screen.stage = Some(
                self.web_servers
                    .controller_stage(self.small_stage(), request.viewport),
            );
            screen
        });
        Some((
            Guide {
                instance: Some(id),
                live: None,
                alternate,
                second: bank.second,
                selected,
                lights,
            },
            screen,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_only_ignores_taps_until_a_second_action_bank_exists() {
        let mut layout: ActionLayout = serde_json::from_str(
            r#"{
            "guide":"bank","controls":[{"input":"pad1","label":"One","reports_hold":true}],
            "plugins":{"keys":["pulse"],"other":["tone"]},"actions_only":["keys"]
        }"#,
        )
        .unwrap();
        layout.validate().unwrap();
        let single = PadBanks::for_plugin(&layout, "keys");
        for previous in [None, Some(false), Some(true)] {
            let bank = single.initial_second(previous);
            assert!(!bank && !single.notes(bank));
            assert_eq!(single.tap(bank), None);
        }
        let other = PadBanks::for_plugin(&layout, "other");
        assert!(other.notes(other.initial_second(None)));
        assert_eq!(other.tap(true), Some("Actions"));
        layout.second_bank.insert("keys".into(), vec!["saw".into()]);
        layout.validate().unwrap();
        let dual = PadBanks::for_plugin(&layout, "keys");
        assert!(!dual.initial_second(None));
        assert_eq!(dual.tap(false), Some("2"));
        assert_eq!(dual.tap(true), Some("1"));
        assert!(!dual.notes(true));
        layout.actions_only.insert("unassigned".into());
        assert!(layout.validate().is_err());
    }
}
