//! Resolve each controller independently. Session overrides win over maps and semantic defaults.
use super::SurfaceProfile;
mod layer;
use crate::{
    CompiledParameterLink, ControllerMapLinkContext, SemanticParameterLinkContext,
    compile_controller_map_links, compile_semantic_parameter_links,
};
use rackforge_midi_api::{ParameterLink, controller_map::ControllerMap};
use rackforge_plugin_api::ParameterSchema;
use std::collections::BTreeMap;

pub struct SurfaceBindings<'a> {
    map: Option<&'a ControllerMap>,
    surface: &'a SurfaceProfile,
    session: &'a [ParameterLink],
}

impl<'a> SurfaceBindings<'a> {
    pub fn new(
        surface: &'a SurfaceProfile,
        maps: &'a BTreeMap<String, ControllerMap>,
        session: &'a [ParameterLink],
    ) -> Self {
        Self {
            map: maps.get(&surface.package.driver_id),
            surface,
            session,
        }
    }

    pub fn compile(
        &self,
        plugin_id: &str,
        instance_id: &str,
        schema: &ParameterSchema,
    ) -> Vec<CompiledParameterLink> {
        let mut compiled = Vec::new();
        let mut overrides: Vec<_> = self
            .session
            .iter()
            .filter(|link| {
                link.instance_id == instance_id && link.source.source_id == self.surface.source.id
            })
            .cloned()
            .map(|link| self.surface.adapt(link, true))
            .collect();

        // A session binding learned on a declared stock port follows the same control.
        // A newer explicit SMALL binding wins over a projected one.
        for original in self
            .session
            .iter()
            .filter(|link| link.instance_id == instance_id && self.surface.inherits(link))
        {
            if overrides.iter().any(|link| {
                link.source.source_id == self.surface.source.id
                    && link.layer == original.layer
                    && (link.parameter_index == original.parameter_index
                        || link.message == original.message)
            }) {
                continue;
            }
            let mut projected = original.clone();
            projected.source.source_id = self.surface.source.id.clone();
            projected
                .source
                .display_name
                .clone_from(&self.surface.source.name);
            if let Ok(link) = CompiledParameterLink::new(
                self.surface.adapt(projected, false),
                self.surface.key,
                schema,
            ) {
                overrides.push(link.link.clone());
                compiled.push(link);
            }
        }

        if let Some(map) = self.map {
            let mapped = compile_controller_map_links(ControllerMapLinkContext {
                map,
                plugin_id,
                instance_id,
                schema,
                runtime_source_id: &self.surface.source.id,
                source_name: &self.surface.source.name,
                source_key: self.surface.key,
                explicit_links: &overrides,
            });
            overrides.extend(mapped.links.iter().map(|link| link.link.clone()));
            compiled.extend(mapped.links);
        }
        let package = &self.surface.package;
        if let Some(profile) = &package.semantic_profile {
            match compile_semantic_parameter_links(SemanticParameterLinkContext {
                controller_id: &package.driver_id,
                controller_name: &self.surface.source.name,
                profile,
                instance_id,
                schema,
                runtime_source_id: &self.surface.source.id,
                source_key: self.surface.key,
                explicit_links: &overrides,
            }) {
                Ok(links) => {
                    overrides.extend(links.iter().map(|link| link.link.clone()));
                    compiled.extend(links);
                }
                Err(error) => {
                    eprintln!("SMALL_PROFILE_PENDING plugin={plugin_id} reason={error:#}")
                }
            }
        }

        self.append_layer(&mut compiled, &overrides, plugin_id, instance_id, schema);

        // A physical knob can change its encoding between programs.
        // Validate the adapted mode before it can enter the audio engine.
        compiled
            .into_iter()
            .filter_map(|compiled| {
                let link = self.surface.adapt(compiled.link, false);
                CompiledParameterLink::new(link, self.surface.key, schema)
                    .map_err(|error| {
                        eprintln!("SMALL_MAPPING_PENDING plugin={plugin_id} reason={error:#}");
                    })
                    .ok()
            })
            .collect()
    }
}
