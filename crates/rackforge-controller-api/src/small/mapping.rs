//! Optional adaptations between a controller's normal MIDI program and SMALL.
use rackforge_midi_api::{MidiSourceId, RelativeEncoding};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MappingPolicy {
    /// Preserve an existing source identity across package upgrades.
    pub source_id: Option<String>,
    pub source_name: Option<String>,
    pub inherit_controller_links: bool,
    pub stock_ports: Vec<String>,
    pub relative: Vec<RelativeControls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<super::ActionLayout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<super::ControlLayer>,
    pub legacy_cc: Vec<NumberChange>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelativeControls {
    pub controllers: Vec<u8>,
    pub encoding: RelativeEncoding,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberChange {
    pub from: u8,
    pub to: u8,
}

impl MappingPolicy {
    pub fn source_id(&self, package_id: &str) -> Result<MidiSourceId, String> {
        let id = self
            .source_id
            .clone()
            .unwrap_or_else(|| format!("rackforge.small.{package_id}"));
        if !id.starts_with("rackforge.small.") {
            return Err("SMALL source IDs must use the rackforge.small namespace".into());
        }
        MidiSourceId::new(id).map_err(|e| e.to_string())
    }

    pub fn validate(&self) -> Result<(), String> {
        self.source_id("default")?;
        if let Some(actions) = &self.actions {
            actions.validate()?;
            if let Some(live) = &actions.live
                && (live.levels.iter().any(|&cc| self.encoding(cc).is_some())
                    || live.pans.iter().any(|&cc| self.encoding(cc).is_none())
                    || self.layer.as_ref().is_some_and(|l| {
                        live.levels.contains(&l.switch_cc) || live.pans.contains(&l.switch_cc)
                    }))
            {
                return Err("LIVE levels require absolute CCs and pans require relative CCs independent of the layer switch".into());
            }
            if actions.alternate_plugins.keys().any(|id| {
                !self
                    .layer
                    .as_ref()
                    .is_some_and(|layer| layer.plugins.contains_key(id))
            }) {
                return Err(
                    "Alternate SMALL actions require a control layer for the plugin".into(),
                );
            }
        }
        if let Some(layer) = &self.layer {
            layer.validate()?;
        }
        let mut names = BTreeSet::new();
        for value in self.source_name.iter().chain(&self.stock_ports) {
            if value.trim().is_empty()
                || value.trim() != value
                || value.len() > 128
                || value.chars().any(char::is_control)
                || !names.insert(value.to_ascii_lowercase())
            {
                return Err("Invalid or repeated SMALL source name".into());
            }
        }
        let mut controls = BTreeSet::new();
        for group in &self.relative {
            if group.controllers.is_empty()
                || group
                    .controllers
                    .iter()
                    .any(|&cc| cc >= 120 || !controls.insert(cc))
            {
                return Err("Invalid or repeated relative SMALL controller".into());
            }
        }
        let mut old = BTreeSet::new();
        let mut new = BTreeSet::new();
        for change in &self.legacy_cc {
            if change.from >= 120
                || change.to >= 120
                || !old.insert(change.from)
                || !new.insert(change.to)
            {
                return Err("Invalid or repeated SMALL CC migration".into());
            }
        }
        if !old.is_disjoint(&new) || !old.is_disjoint(&controls) {
            return Err("Legacy CCs cannot overlap current controls".into());
        }
        Ok(())
    }

    pub fn encoding(&self, cc: u8) -> Option<RelativeEncoding> {
        self.relative
            .iter()
            .find(|group| group.controllers.contains(&cc))
            .map(|group| group.encoding)
    }

    pub fn current_cc(&self, cc: u8) -> u8 {
        self.legacy_cc
            .iter()
            .find(|change| change.from == cc)
            .map_or(cc, |change| change.to)
    }

    pub fn matches_stock_port(&self, port: &str) -> bool {
        // ALSA appends a numeric client:port address to a device name.
        let name = port
            .trim()
            .rsplit_once(' ')
            .filter(|(_, suffix)| {
                suffix.split_once(':').is_some_and(|(client, port)| {
                    client.parse::<u16>().is_ok() && port.parse::<u16>().is_ok()
                })
            })
            .map_or(port.trim(), |(name, _)| name);
        self.stock_ports
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(name))
    }
}
