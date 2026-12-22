//! Bind the KeyLab's logical controls to the SMALL transport without
//! changing saved ports, controller maps or the stock driver's bindings.
use super::{SOURCE_ID, configure_link, desktop_audio, source};
use keylab_essential_mk3::controller::{is_main_midi_endpoint, package_profile};
use rackforge_core::{
    CompiledParameterLink, ControllerMapLinkContext, SemanticParameterLinkContext,
    compile_controller_map_links, compile_semantic_parameter_links,
};
use rackforge_midi_api::{
    MidiSourceDescriptor, MidiSourceKey, ParameterLink, controller_map::ControllerMap,
};
use rackforge_plugin_api::ParameterSchema;
use std::collections::BTreeMap;

pub(in crate::small_controls) fn is_original_port(link: &ParameterLink) -> bool {
    let name = &link.source.display_name;
    let id = &link.source.source_id;
    let package = package_profile();
    package
        .semantic_profile
        .as_ref()
        .is_some_and(|p| p.source_id == id.as_str())
        || (is_main_midi_endpoint(name)
            && name.split_whitespace().any(|part| part == "61")
            && desktop_audio::stable_midi_source_id(name).is_ok_and(|port| port == *id))
}

pub(crate) struct KeyLabBindings<'a> {
    map: Option<&'a ControllerMap>,
    source: MidiSourceDescriptor,
    key: MidiSourceKey,
    session: &'a [ParameterLink],
}

impl<'a> KeyLabBindings<'a> {
    pub(crate) fn new(
        maps: &'a BTreeMap<String, ControllerMap>,
        session: &'a [ParameterLink],
    ) -> Self {
        let source = source();
        Self {
            map: maps.get(&package_profile().driver_id),
            key: desktop_audio::stable_midi_source_key_from_id(&source.id),
            source,
            session,
        }
    }

    pub(crate) fn compile(
        &self,
        plugin_id: &str,
        instance_id: &str,
        schema: &ParameterSchema,
    ) -> Vec<CompiledParameterLink> {
        let mut compiled = Vec::new();
        let mut overrides: Vec<_> = self
            .session
            .iter()
            .filter(|link| link.instance_id == instance_id)
            .cloned()
            .map(configure_link)
            .collect();

        // A session binding learned on the stock 61 follows the same control.
        // A newer explicit SMALL binding wins over a projected one.
        for original in self
            .session
            .iter()
            .filter(|link| link.instance_id == instance_id && is_original_port(link))
        {
            if overrides.iter().any(|link| {
                link.source.source_id.as_str() == SOURCE_ID
                    && link.layer == original.layer
                    && (link.parameter_index == original.parameter_index
                        || link.message == original.message)
            }) {
                continue;
            }
            let mut projected = original.clone();
            projected.source.source_id = self.source.id.clone();
            projected.source.display_name.clone_from(&self.source.name);
            if let Ok(link) =
                CompiledParameterLink::new(configure_link(projected), self.key, schema)
            {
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
                runtime_source_id: &self.source.id,
                source_name: &self.source.name,
                source_key: self.key,
                explicit_links: &overrides,
            });
            overrides.extend(mapped.links.iter().map(|link| link.link.clone()));
            compiled.extend(mapped.links);
        }
        let package = package_profile();
        if let Some(profile) = &package.semantic_profile {
            match compile_semantic_parameter_links(SemanticParameterLinkContext {
                controller_id: &package.driver_id,
                controller_name: &self.source.name,
                profile,
                instance_id,
                schema,
                runtime_source_id: &self.source.id,
                source_key: self.key,
                explicit_links: &overrides,
            }) {
                Ok(links) => compiled.extend(links),
                Err(error) => {
                    eprintln!("SMALL_PROFILE_PENDING plugin={plugin_id} reason={error:#}")
                }
            }
        }

        // The original program reports absolute pots. SMALL reports turns.
        // Validate the adapted mode before it can enter the audio engine.
        compiled
            .into_iter()
            .filter_map(|compiled| {
                let link = configure_link(compiled.link);
                CompiledParameterLink::new(link, self.key, schema)
                    .map_err(|error| {
                        eprintln!("SMALL_MAPPING_PENDING plugin={plugin_id} reason={error:#}");
                    })
                    .ok()
            })
            .collect()
    }
}
