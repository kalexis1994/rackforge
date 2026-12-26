//! Resolve the same physical inputs as the audio engine, including explicit
//! SMALL assignments and controls that stay on Base when Part B is selected.
use super::{DesktopApp, GuideRequest, SurfaceProfile};
use crate::{SurfaceMode, small_controls::SurfaceBindings};
use rackforge_core::parameter_link::CompiledParameterLink;
use rackforge_midi_api::{MapLayer, MidiChannel, ParameterLink, ParameterLinkMessage};
use rackforge_session_api::{RackForgeParameterId, RackForgeParameterValue};
use rackforge_surface_runtime::small::{LayerTarget, SmallScreen};

fn mapped_parameter<'a>(
    links: impl Iterator<Item = &'a ParameterLink> + Clone,
    cc: u8,
    alternate: bool,
) -> Option<u32> {
    let channel = MidiChannel::from_zero_based(0).ok()?;
    let find = |layer| {
        links
            .clone()
            .find(|link| {
                link.layer == layer
                    && link.message == ParameterLinkMessage::ControlChange { controller: cc }
                    && link.matches_channel(channel)
            })
            .map(|link| link.parameter_index)
    };
    if alternate && let Some(target) = find(MapLayer::Fn) {
        return Some(target);
    }
    find(MapLayer::Base)
}

pub(super) fn master_target(
    profile: &SurfaceProfile,
    cc: u8,
    level: rackforge_session_api::MasterLevel,
    pan: rackforge_session_api::MasterPan,
) -> Option<LayerTarget> {
    let semantic = profile.package.semantic_profile.as_ref()?;
    let input = crate::rackforge_parameter_input(semantic, &[0xb0, cc, 1])?;
    Some(LayerTarget::Master(match input.parameter {
        RackForgeParameterId::MasterLevel => RackForgeParameterValue::MasterLevel(level),
        RackForgeParameterId::MasterPan => RackForgeParameterValue::MasterPan(pan),
    }))
}

impl DesktopApp {
    pub(super) fn layer_help_screen(&self, request: &GuideRequest) -> Option<SmallScreen> {
        let cursor = request.layer_help?;
        let profile = &request.profile;
        let groups = &profile.policy.layer.as_ref()?.guide_groups;
        let session = self.session.read().ok()?;
        if session.active_mode != SurfaceMode::Play {
            return None;
        }
        let instance = session.active_instance_id.as_ref()?.as_str();
        let plugin = self.plugins.iter().find(|p| p.instance_id == instance)?;
        let schema = plugin.runtime.parameters();
        let alternate = self.small_surfaces.alternate_layer(profile);
        let bindings =
            SurfaceBindings::new(profile, &self.controller_maps, &session.parameter_links);
        let compiled = bindings.compile(&plugin.plugin_id, instance, schema);
        // The main session compiles explicit assignments separately from map defaults.
        let explicit: Vec<_> = session
            .parameter_links
            .iter()
            .filter(|link| {
                link.instance_id == instance && link.source.source_id == profile.source.id
            })
            .filter_map(|link| {
                CompiledParameterLink::new(profile.adapt(link.clone(), true), profile.key, schema)
                    .ok()
            })
            .collect();
        let links = explicit.iter().chain(&compiled).map(|entry| &entry.link);
        let mut screen = cursor.render(request.viewport, groups, alternate, |cc| {
            let target = mapped_parameter(links.clone(), cc, alternate)
                .map(LayerTarget::Parameter)
                .or_else(|| master_target(profile, cc, session.master_level, session.master_pan))
                .unwrap_or(LayerTarget::Unassigned);
            self.menu
                .layer_target_label(instance, plugin.small_interface.as_ref(), target)
        })?;
        drop(session);
        screen.stage = Some(
            self.web_servers
                .controller_stage(self.small_stage(), request.viewport),
        );
        Some(screen)
    }
}

#[cfg(all(test, feature = "bundled-controller"))]
mod tests {
    use super::*;
    use crate::small_controls::resolve_surface;
    use rackforge_surface_runtime::{
        Menu,
        small::{LayerCursor, PixelFormat, Viewport},
    };

    #[test]
    fn guide_respects_base_fallback_and_master_volume() {
        let manifest: rackforge_controller_package::ControllerPackageManifest =
            toml::from_str(rackforge_controller_catalog::PROCESS_MANIFESTS[0]).unwrap();
        let profile = resolve_surface(manifest.profile()).unwrap();
        let groups = &profile.policy.layer.as_ref().unwrap().guide_groups;
        assert_eq!(groups[0].controllers, (105..=113).collect::<Vec<_>>());
        assert_eq!(groups[1].controllers, (96..=104).collect::<Vec<_>>());
        let mut cursor = LayerCursor::default();
        cursor.follow(groups, &[[176, 104, 1]]);
        let menu = Menu::default();
        let screen = cursor
            .render(Viewport::KEYLAB, groups, true, |cc| {
                let target = master_target(&profile, cc, Default::default(), Default::default())
                    .unwrap_or(LayerTarget::Unassigned);
                menu.layer_target_label("test", None, target)
            })
            .unwrap();
        assert!(
            screen.description().contains("K9 MASTER VOL"),
            "{}",
            screen.description()
        );
        assert_eq!(screen.artwork().encode(PixelFormat::MonoPages).len(), 1024);
    }
}
