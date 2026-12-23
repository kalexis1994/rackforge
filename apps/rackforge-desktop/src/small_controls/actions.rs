//! A guide belongs to one display connection and one playing instrument.
use super::{DesktopApp, SurfaceProfile};
use crate::{ControlResponse, InstanceId, SurfaceMode};
use rackforge_controller_api::small::{ActionLayout, ActionLights};
use rackforge_surface_runtime::{
    Input,
    small::{ActionGuide, SmallScreen, Viewport},
};
use std::sync::Arc;

pub(crate) struct Guide {
    instance: InstanceId,
    selected: u8,
    pub screen: SmallScreen,
    pub lights: ActionLights,
}

pub(crate) struct GuideRequest {
    pub profile: Arc<SurfaceProfile>,
    pub viewport: Viewport,
    pub previous: Option<Guide>,
    pub actions: Vec<u8>,
    pub inputs: Vec<Input>,
    pub reply: tokio::sync::oneshot::Sender<Option<Guide>>,
}

impl DesktopApp {
    pub(crate) fn action_guide(&mut self, request: GuideRequest) {
        if !request.reply.is_closed() {
            let guide = self.resolve_actions(&request);
            let _ = request.reply.send(guide);
        }
    }

    fn instrument_actions(
        &self,
        id: &InstanceId,
        layout: &ActionLayout,
        alternate: bool,
    ) -> Option<ActionGuide> {
        let plugin = self.plugins.iter().find(|p| p.instance_id == id.as_str())?;
        self.menu.plugin_actions_for_layer(
            id.as_str(),
            plugin.small_interface.as_ref()?,
            layout,
            alternate,
        )
    }

    fn activate_slot(
        &mut self,
        id: &InstanceId,
        layout: &ActionLayout,
        alternate: bool,
        guide: &mut ActionGuide,
        slot: u8,
    ) -> Option<()> {
        let edit = guide.edit(slot)?;
        if let ControlResponse::Error { message, .. } =
            self.set_plugin_parameter(id, edit.index, edit.value)
        {
            self.status = message;
        }
        *guide = self.instrument_actions(id, layout, alternate)?;
        Some(())
    }

    fn resolve_actions(&mut self, request: &GuideRequest) -> Option<Guide> {
        let layout = request.profile.policy.actions.as_ref()?;
        self.refresh_small_readback();
        let id = {
            let session = self.session.read().ok()?;
            if session.active_mode != SurfaceMode::Play {
                return None;
            }
            session.active_instance_id.clone()?
        };
        if request.previous.as_ref().is_some_and(|g| g.instance != id) {
            return None;
        }
        let opening = request.previous.is_none();
        let alternate = self.small_surfaces.alternate_layer(&request.profile);
        let mut guide = self.instrument_actions(&id, layout, alternate)?;
        let mut selected = guide.select(request.previous.as_ref().map_or(0, |g| g.selected), 0);
        if !opening {
            for &slot in &request.actions {
                if slot == 0 {
                    return None;
                }
                self.activate_slot(&id, layout, alternate, &mut guide, slot)?;
                selected = slot;
            }
            for &input in &request.inputs {
                match input {
                    Input::Button4 | Input::Button4Long => return None,
                    Input::EncoderLeft | Input::Button2 => selected = guide.select(selected, -1),
                    Input::EncoderRight | Input::Button3 => selected = guide.select(selected, 1),
                    Input::EncoderPress | Input::Button1 => {
                        self.activate_slot(&id, layout, alternate, &mut guide, selected)?;
                    }
                    _ => {}
                }
            }
        }
        let mut screen = guide.screen(request.viewport, selected);
        screen.stage = Some(
            self.web_servers
                .controller_stage(self.small_stage(), request.viewport),
        );
        Some(Guide {
            instance: id,
            selected,
            screen,
            lights: ActionLights {
                focus: selected,
                ..guide.lights()
            },
        })
    }
}
