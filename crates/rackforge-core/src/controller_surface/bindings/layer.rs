//! Package defaults only fill vacant Fn slots, preserving the player's map.
use super::*;
use crate::parameter_link::CompiledModifier;
use rackforge_midi_api::{
    MapLayer, PARAMETER_LINK_SCHEMA_VERSION, ParameterLinkId, ParameterLinkMessage,
    ParameterLinkSource,
};

impl SurfaceBindings<'_> {
    pub fn modifier(&self) -> Option<CompiledModifier> {
        self.map
            .and_then(|map| CompiledModifier::from_map(map, self.surface.key))
            .or_else(|| {
                self.surface.policy.layer.as_ref().map(|layer| {
                    CompiledModifier::absolute_switch(self.surface.key, layer.switch_cc)
                })
            })
    }

    pub(super) fn append_layer(
        &self,
        compiled: &mut Vec<CompiledParameterLink>,
        overrides: &[ParameterLink],
        plugin_id: &str,
        instance_id: &str,
        schema: &ParameterSchema,
    ) {
        let Some(layer) = &self.surface.policy.layer else {
            return;
        };
        let Some(ids) = layer.plugins.get(plugin_id) else {
            return;
        };
        if self.map.is_some_and(|map| map.modifier.is_some()) {
            return;
        }
        for (&controller, id) in layer.controls.iter().zip(ids) {
            let message = ParameterLinkMessage::ControlChange { controller };
            let Some(parameter) = schema.parameters.iter().find(|p| p.id == *id) else {
                continue;
            };
            if overrides.iter().any(|l| {
                l.layer == MapLayer::Fn
                    && (l.message == message || l.parameter_index == parameter.index)
            }) {
                continue;
            }
            let Ok(id) = ParameterLinkId::new(format!("small.fn.{controller}.{}", parameter.index))
            else {
                continue;
            };
            let link = ParameterLink {
                schema_version: PARAMETER_LINK_SCHEMA_VERSION,
                id,
                instance_id: instance_id.into(),
                parameter_index: parameter.index,
                source: ParameterLinkSource {
                    source_id: self.surface.source.id.clone(),
                    display_name: self.surface.source.name.clone(),
                },
                channel: Default::default(),
                message,
                transform: Default::default(),
                pass_through: Default::default(),
                mode: Default::default(),
                layer: MapLayer::Fn,
            };
            if let Ok(link) = CompiledParameterLink::new(link, self.surface.key, schema) {
                compiled.push(link);
            }
        }
    }
}
