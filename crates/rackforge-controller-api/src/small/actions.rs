//! Host-authorized switches. Drivers can report a slot but never a plugin parameter.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionLayout {
    pub guide: String,
    pub controls: Vec<ActionControl>,
    /// For a known instrument use stable action IDs in physical order.
    /// Otherwise use the instrument's suggested order.
    #[serde(default)]
    pub plugins: BTreeMap<String, Vec<String>>,
    /// Optional second assignment for the same slots, selected by the control layer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub alternate_plugins: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionControl {
    pub input: String,
    pub label: String,
    /// The driver reports the physical down state in every frame while assigned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reports_hold: bool,
}

impl ActionLayout {
    pub fn hold_mask(&self) -> u32 {
        self.controls
            .iter()
            .take(32)
            .enumerate()
            .fold(0, |mask, (i, control)| {
                mask | (u32::from(control.reports_hold) << i)
            })
    }

    pub fn validate(&self) -> Result<(), String> {
        let valid = |id: &str| {
            !id.is_empty()
                && id.len() <= 96
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        };
        let mut inputs = BTreeSet::from([&self.guide]);
        if !valid(&self.guide)
            || !(1..=32).contains(&self.controls.len())
            || self.plugins.len() > 128
            || self.controls.iter().any(|c| {
                !valid(&c.input)
                    || !inputs.insert(&c.input)
                    || c.label.trim().is_empty()
                    || c.label.len() > 20
                    || c.label.chars().any(char::is_control)
            })
        {
            return Err("Invalid SMALL action controls".into());
        }
        for (plugin, actions) in &self.alternate_plugins {
            if self.plugins.get(plugin).map(Vec::len) != Some(actions.len()) {
                return Err("Alternate SMALL actions require matching base slots".into());
            }
        }
        for (plugin, actions) in self.plugins.iter().chain(&self.alternate_plugins) {
            let mut ids = BTreeSet::new();
            if !valid(plugin)
                || actions.is_empty()
                || actions.len() > self.controls.len()
                || actions.iter().any(|id| !valid(id) || !ids.insert(id))
            {
                return Err("Invalid SMALL action assignment".into());
            }
        }
        Ok(())
    }
}

/// The instrument suggests a color family. Each device owns brightness and calibration.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionColor {
    #[default]
    Green,
    Cyan,
    Amber,
    Violet,
    Blue,
    Red,
}

impl ActionColor {
    const COLORS: [Self; 6] = [
        Self::Green,
        Self::Cyan,
        Self::Amber,
        Self::Violet,
        Self::Blue,
        Self::Red,
    ];
}

/// One byte per physical slot on negotiated sessions. Zero leaves the normal
/// function untouched. A nonzero color may be active, focused, or both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionLights {
    pub enabled: u32,
    pub active: u32,
    pub focus: u8,
    pub colors: [ActionColor; 32],
}

impl ActionLights {
    pub const SIZE: usize = 32;
    pub fn encode(self) -> [u8; Self::SIZE] {
        std::array::from_fn(|i| {
            if self.enabled & (1 << i) == 0 {
                return 0;
            }
            (self.colors[i] as u8 + 1)
                | (u8::from(self.active & (1 << i) != 0) << 6)
                | (u8::from(self.focus == i as u8 + 1) << 7)
        })
    }
    pub fn decode(bytes: [u8; Self::SIZE], count: usize) -> Option<Self> {
        if count > Self::SIZE {
            return None;
        }
        let mut result = Self::default();
        for (i, byte) in bytes.into_iter().enumerate() {
            if byte == 0 {
                continue;
            }
            if i >= count {
                return None;
            }
            result.colors[i] =
                *ActionColor::COLORS.get(usize::from((byte & 63).checked_sub(1)?))?;
            result.enabled |= 1 << i;
            if byte & 64 != 0 {
                result.active |= 1 << i;
            }
            if byte & 128 != 0 {
                if result.focus != 0 {
                    return None;
                }
                result.focus = i as u8 + 1;
            }
        }
        Some(result)
    }
    pub fn accepts(self, slot: u8) -> bool {
        slot == 0 || (slot <= 32 && self.enabled & (1 << (slot - 1)) != 0)
    }
}

/// A possible destination for an otherwise unassigned base control.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BaseFallback {
    pub controller: u8,
    pub parameter: String,
}

/// A physical latch publishes a dedicated CC with its absolute state.
/// Targets follow the source CC order. A shorter list leaves the tail on Base.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ControlLayer {
    pub switch_cc: u8,
    pub controls: Vec<u8>,
    pub plugins: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub base_fallbacks: BTreeMap<String, Vec<BaseFallback>>,
}
impl ControlLayer {
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::from([self.switch_cc]);
        if self.switch_cc >= 120
            || !(1..=64).contains(&self.controls.len())
            || self
                .controls
                .iter()
                .any(|&cc| cc >= 120 || !seen.insert(cc))
            || self.plugins.len() > 128
        {
            return Err("Invalid layer controller addresses".into());
        }
        for (id, parameters) in &self.plugins {
            if id.trim().is_empty()
                || !(1..=self.controls.len()).contains(&parameters.len())
                || parameters.iter().any(|p| {
                    p.trim().is_empty() || p.len() > 128 || p.chars().any(char::is_control)
                })
            {
                return Err("Invalid layer parameter assignments".into());
            }
        }
        for (id, entries) in &self.base_fallbacks {
            let mut controllers = BTreeSet::new();
            let mut targets = BTreeSet::new();
            if !self.plugins.contains_key(id)
                || entries.iter().any(|entry| {
                    !self.controls.contains(&entry.controller)
                        || !controllers.insert(entry.controller)
                        || entry.parameter.trim().is_empty()
                        || entry.parameter.len() > 128
                        || entry.parameter.chars().any(char::is_control)
                        || !targets.insert(&entry.parameter)
                })
            {
                return Err("Invalid base layer fallback".into());
            }
        }
        Ok(())
    }
}
