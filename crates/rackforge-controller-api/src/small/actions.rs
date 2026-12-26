//! Host-authorized switches. Drivers can report a slot but never a plugin parameter.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionLayout {
    pub guide: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<LiveLayout>,
    pub controls: Vec<ActionControl>,
    /// For a known instrument use stable action IDs in physical order.
    /// Otherwise use the instrument's suggested order.
    #[serde(default)]
    pub plugins: BTreeMap<String, Vec<String>>,
    /// Optional second assignment for the same slots, selected by the control layer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub alternate_plugins: BTreeMap<String, Vec<String>>,
    /// Skip the MIDI note bank. A second action bank, when declared, still works.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub actions_only: BTreeSet<String>,
    /// A second set of action IDs for the first physical slots. Independent of Part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub second_bank: BTreeMap<String, Vec<String>>,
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

/// LIVE uses the same slot addresses as Play, with independent host-owned targets.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LiveLayout {
    pub pads: Vec<String>,
    pub transport: BTreeMap<String, LiveSwitch>,
    pub levels: Vec<u8>,
    pub pans: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum LiveSwitch {
    Previous,
    Next,
    Play,
    Stop,
    Capture,
    Tap,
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
        if self
            .actions_only
            .iter()
            .any(|id| !self.plugins.contains_key(id))
        {
            return Err("Action-only pads require a base mapping".into());
        }
        if let Some(live) = &self.live {
            let mut slots = BTreeSet::new();
            let mut ccs = BTreeSet::new();
            if live.pads.is_empty()
                || live.pads.iter().chain(live.transport.keys()).any(|input| {
                    !slots.insert(input) || !self.controls.iter().any(|c| &c.input == input)
                })
                || live.transport.values().collect::<BTreeSet<_>>().len() != live.transport.len()
                || live
                    .levels
                    .iter()
                    .chain(&live.pans)
                    .any(|&cc| cc > 127 || !ccs.insert(cc))
            {
                return Err("Invalid SMALL live assignments".into());
            }
        }
        for (plugin, actions) in &self.alternate_plugins {
            if self.plugins.get(plugin).map(Vec::len) != Some(actions.len()) {
                return Err("Alternate SMALL actions require matching base slots".into());
            }
        }
        for (plugin, actions) in &self.second_bank {
            if self
                .plugins
                .get(plugin)
                .is_none_or(|base| actions.len() > base.len())
            {
                return Err("Second bank requires matching base slots".into());
            }
        }
        for (plugin, actions) in self
            .plugins
            .iter()
            .chain(&self.alternate_plugins)
            .chain(&self.second_bank)
        {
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
    White,
    /// Reserve a silent control without passing an unassigned pad to MIDI.
    #[serde(skip)]
    Off,
}

impl ActionColor {
    const COLORS: [Self; 8] = [
        Self::Green,
        Self::Cyan,
        Self::Amber,
        Self::Violet,
        Self::Blue,
        Self::Red,
        Self::White,
        Self::Off,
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

/// One ordered row of physical controls, including those shared between layers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ControlGroup {
    pub label: String,
    pub prefix: String,
    pub controllers: Vec<u8>,
}

/// A physical latch publishes a dedicated CC with its absolute state.
/// Targets follow the source CC order. A shorter list leaves the tail on Base.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ControlLayer {
    pub switch_cc: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guide_groups: Vec<ControlGroup>,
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
        let mut addresses = BTreeSet::from([self.switch_cc]);
        if self.guide_groups.len() > 8
            || self.guide_groups.iter().any(|group| {
                group.label.trim().is_empty()
                    || group.label.chars().any(char::is_control)
                    || group.label.len() > 20
                    || !(1..=3).contains(&group.prefix.len())
                    || !group.prefix.bytes().all(|c| c.is_ascii_alphanumeric())
                    || !(1..=32).contains(&group.controllers.len())
                    || group
                        .controllers
                        .iter()
                        .any(|&cc| cc >= 120 || !addresses.insert(cc))
            })
        {
            return Err("Invalid layer guide groups".into());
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
