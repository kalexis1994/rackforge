//! The host renders SMALL. A controller owns physical transfer, input and feedback.
mod actions;
pub use actions::{
    ActionColor, ActionControl, ActionLayout, ActionLights, BaseFallback, ControlGroup,
    ControlLayer, LiveLayout, LiveSwitch,
};
mod mapping;
mod performance;
pub use mapping::{MappingPolicy, NumberChange, RelativeControls};
pub use performance::{DriverMessage, PerformanceBatch};
use serde::{Deserialize, Serialize};

pub const SMALL_V1: &str = "small@1";
pub const DRIVER_COMMAND: &str = "small-stdio";
pub const EMULATOR_COMMAND: &str = "small-emulator-stdio";
pub const MAX_REPLY_BYTES: usize = 4096;
pub const MAX_GESTURES: usize = 32;
pub const MAX_CONTROLS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayFormat {
    MonoPages,
    Rgb565Be,
    Rgb888,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmallDisplay {
    pub width: u16,
    pub height: u16,
    pub format: DisplayFormat,
    pub max_fps: u8,
    /// The same driver can open a local emulator through the SMALL frame protocol.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub emulator: bool,
    /// Ordered live MIDI between frame acknowledgements when the host is polling.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub performance_midi: bool,
    pub soft_keys: u8,
    pub encoder: bool,
    #[serde(default)]
    pub partial_updates: bool,
    #[serde(default)]
    pub rgb_lights: u16,
    #[serde(default)]
    pub parameter_controls: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapping: Option<MappingPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_midi_port: Option<String>,
}

impl SmallDisplay {
    pub fn validate(&self) -> Result<(), String> {
        if !(64..=1024).contains(&self.width) || !(32..=512).contains(&self.height) {
            return Err("SMALL geometry outside the renderer limits".into());
        }
        if !(1..=120).contains(&self.max_fps) || self.soft_keys != 4 {
            return Err("small@1 requires four logical keys and 1..120 FPS".into());
        }
        if self.performance_midi && !self.parameter_controls {
            return Err("Live MIDI requires an active control poll".into());
        }
        if let Some(mapping) = &self.mapping {
            if !self.parameter_controls {
                return Err("SMALL mappings require parameter controls".into());
            }
            mapping.validate()?;
        }
        if let Some(name) = &self.dedicated_midi_port
            && (name.trim().is_empty()
                || name.trim() != name
                || name.len() > 128
                || name.chars().any(char::is_control))
        {
            return Err("Invalid dedicated MIDI port".into());
        }
        Ok(())
    }

    pub fn frame_bytes(&self) -> usize {
        let (w, h) = (usize::from(self.width), usize::from(self.height));
        match self.format {
            DisplayFormat::MonoPages => w * h.div_ceil(8),
            DisplayFormat::Rgb565Be => w * h * 2,
            DisplayFormat::Rgb888 => w * h * 3,
        }
    }

    pub fn negotiate(&self, ready: &DisplayReady, expected_driver: &str) -> Result<u8, String> {
        self.validate()?;
        if ready.layout != SMALL_V1
            || ready.driver != expected_driver
            || (ready.parameter_controls == Some(true) && !self.parameter_controls)
            || (ready.plugin_actions
                && (ready.parameter_controls == Some(false)
                    || self.mapping.as_ref().is_none_or(|p| p.actions.is_none())))
            || ready.fps == 0
            || ready.fps > self.max_fps
            || ready.width != self.width
            || ready.height != self.height
            || ready.format != self.format
        {
            return Err("Driver does not match its declared SMALL display".into());
        }
        Ok(ready.fps)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayReady {
    pub driver: String,
    pub layout: String,
    pub width: u16,
    pub height: u16,
    pub format: DisplayFormat,
    pub fps: u8,
    /// A specific connection can decline a feature advertised by its package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter_controls: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plugin_actions: bool,
    /// The driver understands program navigation in frame flag bits 1 and 2.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub program_feedback: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ProgramLight {
    #[default]
    Off = 0,
    Available = 1,
    Browsing = 2,
}

/// Binary header followed by exactly one negotiated framebuffer.
#[derive(Debug, PartialEq, Eq)]
pub struct FrameHeader {
    pub sequence: u32,
    pub poll_controls: bool,
    pub program_light: ProgramLight,
    pub lights: [[u8; 3]; 4],
}

impl FrameHeader {
    pub const SIZE: usize = 17;
    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[..4].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[4] = u8::from(self.poll_controls) | ((self.program_light as u8) << 1);
        bytes[5..].copy_from_slice(self.lights.as_flattened());
        bytes
    }

    pub fn decode(bytes: [u8; Self::SIZE], expected: u32) -> Option<Self> {
        let sequence = u32::from_le_bytes(bytes[..4].try_into().ok()?);
        if sequence == 0 || sequence != expected {
            return None;
        }
        Some(Self {
            sequence,
            poll_controls: bytes[4] & 1 != 0,
            program_light: match bytes[4] >> 1 {
                0 => ProgramLight::Off,
                1 => ProgramLight::Available,
                2 => ProgramLight::Browsing,
                _ => return None,
            },
            lights: std::array::from_fn(|index| {
                bytes[5 + 3 * index..8 + 3 * index].try_into().unwrap()
            }),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gesture {
    Key1,
    Key2,
    Key3,
    Key4,
    Hold1,
    Hold2,
    Hold3,
    Hold4,
    Press,
    Left,
    Right,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameReply {
    pub sequence: u32,
    pub gestures: Vec<Gesture>,
    pub controls: Vec<[u8; 3]>,
    /// Current physical positions in bank order. Never replay these as MIDI.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<u8>,
    /// Open the playing instrument's programs without issuing a plugin action.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_programs: bool,
    /// True only while the dedicated help switch is held past its threshold.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guide_held: bool,
    /// The layer switch has crossed its hold threshold and is still down.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer_held: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<u8>,
    /// Snapshot of held slots. A bit alone never starts an action.
    #[serde(default, skip_serializing_if = "no_held_actions")]
    pub held_actions: u32,
}

fn no_held_actions(mask: &u32) -> bool {
    *mask == 0
}

impl FrameReply {
    /// The surface channel cannot submit notes, SysEx or channel-mode messages.
    pub fn validate(&self, header: &FrameHeader) -> Result<(), String> {
        if self.sequence != header.sequence
            || self.gestures.len() > MAX_GESTURES
            || self.actions.len() > MAX_GESTURES
            || self.actions.iter().any(|&slot| slot > 32)
            || (!header.poll_controls && (!self.actions.is_empty() || self.held_actions != 0))
            || self.positions.len() > 16
            || self.positions.iter().any(|&value| value > 127)
            || (!header.poll_controls
                && (self.open_programs
                    || self.guide_held
                    || self.layer_held
                    || !self.positions.is_empty()))
            || self.controls.len() > MAX_CONTROLS
            || (!header.poll_controls && !self.controls.is_empty())
        {
            return Err("Unexpected SMALL acknowledgement".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        for &[status, first, second] in &self.controls {
            let address = match status {
                0xb0..=0xbf if first < 120 => (status, first),
                0xe0..=0xef if first < 128 => (status, 0),
                _ => return Err("Unexpected SMALL control type".into()),
            };
            if second > 127 || !seen.insert(address) {
                return Err("Invalid or repeated SMALL control".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
