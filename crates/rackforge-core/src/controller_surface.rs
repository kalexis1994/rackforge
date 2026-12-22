//! A package owns the logical input program used while SMALL is connected.
//! Hosts supply their platform-specific MIDI identities. The same mapping
//! rules apply to all packages and to both instruments and Rack slots.
mod bindings;
pub use bindings::SurfaceBindings;
use rackforge_controller_api::{
    ControllerProfile,
    small::{MappingPolicy, SMALL_V1},
};
use rackforge_midi_api::{
    MidiSourceDescriptor, MidiSourceId, MidiSourceKey, ParameterLink, ParameterLinkMessage,
};

#[derive(Clone, Debug)]
pub struct SurfaceProfile {
    pub package: ControllerProfile,
    pub source: MidiSourceDescriptor,
    pub key: MidiSourceKey,
    pub policy: MappingPolicy,
    port_id: fn(&str) -> anyhow::Result<MidiSourceId>,
}

impl SurfaceProfile {
    pub fn resolve(
        package: ControllerProfile,
        source_key: fn(&MidiSourceId) -> MidiSourceKey,
        port_id: fn(&str) -> anyhow::Result<MidiSourceId>,
    ) -> anyhow::Result<Self> {
        let display = package
            .surfaces
            .iter()
            .find(|s| s.layout_id == SMALL_V1)
            .and_then(|s| s.display.as_ref())
            .filter(|d| d.parameter_controls)
            .ok_or_else(|| anyhow::anyhow!("No SMALL parameter controls"))?;
        display.validate().map_err(anyhow::Error::msg)?;
        let policy = display.mapping.clone().unwrap_or_default();
        let source = MidiSourceDescriptor {
            id: policy
                .source_id(&package.driver_id)
                .map_err(anyhow::Error::msg)?,
            name: policy
                .source_name
                .clone()
                .unwrap_or_else(|| format!("{} SMALL", package.name)),
            primary: false,
        };
        let key = source_key(&source.id);
        Ok(Self {
            package,
            source,
            key,
            policy,
            port_id,
        })
    }

    pub fn inherits(&self, link: &ParameterLink) -> bool {
        let id = &link.source.source_id;
        let name = &link.source.display_name;
        (self.policy.inherit_controller_links
            && self
                .package
                .semantic_profile
                .as_ref()
                .is_some_and(|profile| profile.source_id == id.as_str()))
            || (self.policy.matches_stock_port(name)
                && (self.port_id)(name).is_ok_and(|expected| expected == *id))
    }

    /// Only saved links learned on the former SMALL program use legacy CCs.
    pub fn adapt(&self, mut link: ParameterLink, legacy: bool) -> ParameterLink {
        if link.source.source_id == self.source.id
            && let ParameterLinkMessage::ControlChange { controller } = &mut link.message
        {
            if legacy {
                *controller = self.policy.current_cc(*controller);
            }
            if let Some(encoding) = self.policy.encoding(*controller) {
                link.transform.relative = Some(encoding);
            }
        }
        link
    }
}
