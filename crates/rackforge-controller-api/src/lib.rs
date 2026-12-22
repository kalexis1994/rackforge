use rackforge_control_profile::{CONTROL_PROFILE_SCHEMA_VERSION, SemanticControlId, roles};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod small;

pub const LITTLE_V1: &str = "little@1";
pub const LITTLE_TEXT_COLUMNS: usize = 18;
pub const LITTLE_BODY_ROWS: usize = 2;
pub const LITTLE_SOFT_KEYS: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostControlTarget {
    MasterLevel,
    MasterPan,
}

/// Lanes the sequencer host actions may address. Mirrors the engine's deck.
pub const HOST_ACTION_LANES: u8 = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostActionTarget {
    KeyboardParts,
    /// Starts the host transport. Deliberately not a toggle: a controller's
    /// PLAY must never stop the show because a press was counted twice.
    TransportPlay,
    /// Stops the transport, holding position; sounding notes ring out.
    TransportStop,
    /// One tap of the shared tap-tempo fold. The host owns the timestamps.
    TapTempo,
    /// Relaunches the pattern the lane holds, quantised to the next bar.
    SequencerLaunchLane {
        lane: u8,
    },
    /// Stops the lane at the next bar; the lane keeps its pattern.
    SequencerStopLane {
        lane: u8,
    },
    /// Toggles the lane's mute against the host's current state.
    SequencerMuteLane {
        lane: u8,
    },
    /// Momentary FILL: press holds the performance switch, release clears
    /// it. Only bind this where the wire carries both button phases — a
    /// press-only path must leave it unmapped rather than invent a toggle
    /// that could strand FILL on mid-song.
    SequencerFill,
    /// One REC button for a per-lane machine: disarms whichever lane is
    /// capturing; otherwise arms the host's focus lane (the deck's open
    /// tab). A toggle on the press, safe for press-only wires.
    SequencerCaptureToggle,
}

impl HostActionTarget {
    pub fn validate(self) -> Result<(), String> {
        match self {
            Self::SequencerLaunchLane { lane }
            | Self::SequencerStopLane { lane }
            | Self::SequencerMuteLane { lane }
                if lane >= HOST_ACTION_LANES =>
            {
                Err(format!("lane {lane} is outside 0..{HOST_ACTION_LANES}"))
            }
            _ => Ok(()),
        }
    }
}

/// Mackie Control Universal, the de-facto transport standard over MIDI.
///
/// Most controllers with a DAW mode — Arturia, Novation, M-Audio, Nektar —
/// emit their transport section as MCU note-ons on a dedicated port rather
/// than as plain CCs. This module is the one shared translation from that
/// dialect to RackForge's host-action vocabulary, so every `.rfcontroller`
/// driver maps the same buttons the same way and none of them re-learns the
/// note table. A DAW lights those buttons by echoing the same notes back;
/// [`mcu::led_message`] builds that echo.
pub mod mcu {
    use super::{ButtonPhase, HostActionTarget};

    pub const NOTE_REWIND: u8 = 0x5b;
    pub const NOTE_FAST_FORWARD: u8 = 0x5c;
    pub const NOTE_STOP: u8 = 0x5d;
    pub const NOTE_PLAY: u8 = 0x5e;
    pub const NOTE_RECORD: u8 = 0x5f;
    pub const NOTE_CYCLE: u8 = 0x56;
    pub const NOTE_CLICK: u8 = 0x59;

    /// The host action an MCU transport message means, with its phase.
    /// MCU buttons are note-ons on channel 1: velocity 127 pressed, 0
    /// released. Unmapped transport notes answer `None` — drivers log them
    /// so new buttons can be claimed deliberately, never by accident.
    pub fn transport_action(message: &[u8]) -> Option<(HostActionTarget, ButtonPhase)> {
        let [status, note, velocity] = message else {
            return None;
        };
        if *status != 0x90 {
            return None;
        }
        let target = match *note {
            NOTE_PLAY => HostActionTarget::TransportPlay,
            NOTE_STOP => HostActionTarget::TransportStop,
            NOTE_CLICK => HostActionTarget::TapTempo,
            // The loop key doubles as the performance FILL: held, not
            // toggled - exactly how the surface's FILL key behaves.
            NOTE_CYCLE => HostActionTarget::SequencerFill,
            NOTE_RECORD => HostActionTarget::SequencerCaptureToggle,
            _ => return None,
        };
        let phase = if *velocity > 0 {
            ButtonPhase::Press
        } else {
            ButtonPhase::Release
        };
        Some((target, phase))
    }

    /// The LED echo a host sends to light or clear one MCU button.
    pub fn led_message(note: u8, lit: bool) -> [u8; 3] {
        [0x90, note, if lit { 0x7f } else { 0x00 }]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MidiControlChangeBinding {
    pub channel: u8,
    pub controller: u8,
}

impl MidiControlChangeBinding {
    pub fn validate(self) -> Result<(), String> {
        if self.channel > 15 {
            return Err(format!("MIDI channel {} is outside 0..15", self.channel));
        }
        if self.controller > 119 {
            return Err(format!(
                "MIDI CC {} is a channel-mode message, not a continuous control",
                self.controller
            ));
        }
        Ok(())
    }

    pub fn value(self, message: &[u8]) -> Option<u8> {
        let [status, controller, value] = message else {
            return None;
        };
        (*status == (0xb0 | self.channel) && *controller == self.controller).then_some(*value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostControlBinding {
    pub target: HostControlTarget,
    pub midi_cc: MidiControlChangeBinding,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonPhase {
    Press,
    Release,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MidiButtonBinding {
    pub channel: u8,
    pub controller: u8,
    pub press_value: u8,
    pub release_value: u8,
}

impl MidiButtonBinding {
    pub fn validate(self) -> Result<(), String> {
        MidiControlChangeBinding {
            channel: self.channel,
            controller: self.controller,
        }
        .validate()?;
        if self.press_value > 127 || self.release_value > 127 {
            return Err("MIDI button values must be within 0..127".into());
        }
        if self.press_value == self.release_value {
            return Err("MIDI button press and release values must differ".into());
        }
        Ok(())
    }

    pub fn phase(self, message: &[u8]) -> Option<ButtonPhase> {
        let value = MidiControlChangeBinding {
            channel: self.channel,
            controller: self.controller,
        }
        .value(message)?;
        if value == self.press_value {
            Some(ButtonPhase::Press)
        } else if value == self.release_value {
            Some(ButtonPhase::Release)
        } else {
            None
        }
    }
}

/// A button that sends a note, as a grid controller's Play and Stop do: a
/// note-on with a velocity presses it, a note-off -- or a note-on at
/// velocity 0 -- releases it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MidiNoteButtonBinding {
    pub channel: u8,
    pub note: u8,
}

impl MidiNoteButtonBinding {
    pub fn validate(self) -> Result<(), String> {
        if self.channel > 15 {
            return Err("MIDI channel must be within 0..15".into());
        }
        if self.note > 127 {
            return Err("MIDI note must be within 0..127".into());
        }
        Ok(())
    }

    pub fn phase(self, message: &[u8]) -> Option<ButtonPhase> {
        let [status, note, velocity] = message else {
            return None;
        };
        if *note != self.note || status & 0x0f != self.channel {
            return None;
        }
        match status & 0xf0 {
            0x90 if *velocity > 0 => Some(ButtonPhase::Press),
            0x90 | 0x80 => Some(ButtonPhase::Release),
            _ => None,
        }
    }
}

/// A MIDI System Real Time message a controller sends from a button: some
/// keyboards' Play and Stop send these instead of a Control Change.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MidiRealtime {
    Start,
    Continue,
    Stop,
}

impl MidiRealtime {
    pub const fn byte(self) -> u8 {
        match self {
            Self::Start => 0xfa,
            Self::Continue => 0xfb,
            Self::Stop => 0xfc,
        }
    }

    /// The message, alone or at the head of a longer buffer.
    pub fn of(message: &[u8]) -> Option<Self> {
        match message.first()? {
            0xfa => Some(Self::Start),
            0xfb => Some(Self::Continue),
            0xfc => Some(Self::Stop),
            _ => None,
        }
    }
}

/// A control whose messages are the controller's alone: maps and host actions
/// read them, and no instrument or sequencer ever hears them, mapped or not.
/// A fader that sends pitch bend in a DAW protocol is one; a mixer button that
/// sends a note, another.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "message", rename_all = "snake_case", deny_unknown_fields)]
pub enum HeldControl {
    ControlChange { channel: u8, controller: u8 },
    Note { channel: u8, note: u8 },
    PitchBend { channel: u8 },
}

impl HeldControl {
    pub fn validate(self) -> Result<(), String> {
        let (channel, number) = match self {
            Self::ControlChange {
                channel,
                controller,
            } => (channel, controller),
            Self::Note { channel, note } => (channel, note),
            Self::PitchBend { channel } => (channel, 0),
        };
        if channel > 15 {
            return Err("MIDI channel must be within 0..15".into());
        }
        if number > 127 {
            return Err("MIDI note or controller must be within 0..127".into());
        }
        Ok(())
    }

    /// Whether the message is this control's, whatever its value: a held
    /// note's note-off and pressure are the control's as well.
    pub fn matches(self, message: &[u8]) -> bool {
        let Some(&status) = message.first() else {
            return false;
        };
        let data = message.get(1).copied();
        match self {
            Self::ControlChange {
                channel,
                controller,
            } => status == 0xb0 | channel && data == Some(controller),
            Self::Note { channel, note } => {
                matches!(status & 0xf0, 0x80 | 0x90 | 0xa0)
                    && status & 0x0f == channel
                    && data == Some(note)
            }
            Self::PitchBend { channel } => status == 0xe0 | channel,
        }
    }
}

/// A host action and the one MIDI message that triggers it: a button's
/// Control Change, its note, or a System Real Time message. Exactly one is
/// set.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostActionBinding {
    pub target: HostActionTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_cc: Option<MidiButtonBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_note: Option<MidiNoteButtonBinding>,
    /// A System Real Time message has no release: it only presses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_realtime: Option<MidiRealtime>,
}

impl HostActionBinding {
    pub fn control_change(target: HostActionTarget, midi_cc: MidiButtonBinding) -> Self {
        Self {
            target,
            midi_cc: Some(midi_cc),
            midi_note: None,
            midi_realtime: None,
        }
    }

    pub fn note(target: HostActionTarget, midi_note: MidiNoteButtonBinding) -> Self {
        Self {
            target,
            midi_cc: None,
            midi_note: Some(midi_note),
            midi_realtime: None,
        }
    }

    pub fn realtime(target: HostActionTarget, message: MidiRealtime) -> Self {
        Self {
            target,
            midi_cc: None,
            midi_note: None,
            midi_realtime: Some(message),
        }
    }

    pub fn validate(self) -> Result<(), String> {
        match (self.midi_cc, self.midi_note, self.midi_realtime) {
            (Some(midi_cc), None, None) => midi_cc.validate(),
            (None, Some(midi_note), None) => midi_note.validate(),
            (None, None, Some(_)) => Ok(()),
            _ => Err(
                "a host action has exactly one MIDI button, button note or real time message"
                    .into(),
            ),
        }
    }

    /// Whether a button with a release triggers it -- a Control Change or a
    /// note -- rather than a real time message, which only presses.
    pub fn has_release(self) -> bool {
        self.midi_cc.is_some() || self.midi_note.is_some()
    }

    /// Whether the message is the note this action's button sends, pressed
    /// or released: it is the host's, never an instrument's.
    pub fn reserves_note(self, message: &[u8]) -> bool {
        self.midi_note
            .is_some_and(|binding| binding.phase(message).is_some())
    }

    /// The channel and controller it reserves, when a Control Change
    /// triggers it.
    pub fn reserved_control_change(self) -> Option<(u8, u8)> {
        self.midi_cc
            .map(|binding| (binding.channel, binding.controller))
    }

    pub fn phase(self, message: &[u8]) -> Option<ButtonPhase> {
        if let Some(midi_cc) = self.midi_cc {
            return midi_cc.phase(message);
        }
        if let Some(midi_note) = self.midi_note {
            return midi_note.phase(message);
        }
        (self.midi_realtime.is_some() && self.midi_realtime == MidiRealtime::of(message))
            .then_some(ButtonPhase::Press)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeclarativeControllerInput {
    HostControl {
        target: HostControlTarget,
        value: u8,
    },
    HostAction {
        target: HostActionTarget,
        phase: ButtonPhase,
    },
    Semantic(SemanticControlInput),
}

/// The semantic controls exposed by one stable MIDI endpoint of a controller.
///
/// This declaration maps the device's physical MIDI dialect to RackForge's
/// transport-independent control vocabulary. It does not name a plugin or a
/// plugin parameter index.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticControlProfile {
    pub schema_version: u32,
    pub source_id: String,
    #[serde(default)]
    pub controls: Vec<SemanticControlBinding>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticControlBinding {
    pub role: SemanticControlId,
    pub midi_cc: MidiControlChangeBinding,
    #[serde(default)]
    pub invert: bool,
    /// How a physical reading changes its semantic destination.
    ///
    /// Absolute is appropriate for faders and ordinary knobs. Relative keeps
    /// the current RackForge value and moves it by the distance travelled by
    /// an absolute-reporting endless encoder, avoiding jumps after reconnect.
    #[serde(default)]
    pub mode: SemanticControlMode,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticControlMode {
    #[default]
    Absolute,
    Relative,
}

/// RackForge-owned parameters addressable by the public semantic control
/// vocabulary. Plugins never own these values and controllers do not receive
/// a private shortcut for them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RackForgeParameterId {
    MasterLevel,
    MasterPan,
}

impl RackForgeParameterId {
    pub fn from_role(role: &SemanticControlId) -> Option<Self> {
        match role.as_str() {
            roles::RACKFORGE_MASTER_LEVEL => Some(Self::MasterLevel),
            roles::RACKFORGE_MASTER_PAN => Some(Self::MasterPan),
            _ => None,
        }
    }

    pub const fn role(self) -> &'static str {
        match self {
            Self::MasterLevel => roles::RACKFORGE_MASTER_LEVEL,
            Self::MasterPan => roles::RACKFORGE_MASTER_PAN,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RackForgeParameterInput {
    pub parameter: RackForgeParameterId,
    pub value: u8,
    pub mode: SemanticControlMode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticControlInput {
    pub role: SemanticControlId,
    pub value: u8,
    pub mode: SemanticControlMode,
}

/// Observes every semantic control without deciding whether its MIDI message
/// is consumed. Plugin roles must continue through normal MIDI routing.
pub fn semantic_control_input(
    profile: &SemanticControlProfile,
    message: &[u8],
) -> Option<SemanticControlInput> {
    profile.controls.iter().find_map(|binding| {
        let value = binding.midi_cc.value(message)?;
        Some(SemanticControlInput {
            role: binding.role.clone(),
            value: if binding.invert { 127 - value } else { value },
            mode: binding.mode,
        })
    })
}

/// Compact, controller-independent feedback for LITTLE's 18-column header.
pub fn semantic_control_little_header(input: &SemanticControlInput) -> String {
    let label = match input.role.as_str() {
        roles::SYNTH_FILTER_CUTOFF => "FILTER CUTOFF",
        roles::SYNTH_FILTER_RESONANCE => "RESONANCE",
        roles::SYNTH_FILTER_ENVELOPE_AMOUNT => "FILTER ENV",
        roles::SYNTH_FILTER_LFO_AMOUNT => "FILTER LFO",
        roles::SYNTH_FILTER_KEY_TRACKING => "KEY TRACK",
        roles::SYNTH_AMP_ENVELOPE_ATTACK => "AMP ATTACK",
        roles::SYNTH_AMP_ENVELOPE_DECAY => "AMP DECAY",
        roles::SYNTH_AMP_ENVELOPE_SUSTAIN => "AMP SUSTAIN",
        roles::SYNTH_AMP_ENVELOPE_RELEASE => "AMP RELEASE",
        roles::SYNTH_LFO_RATE => "LFO RATE",
        roles::SYNTH_LFO_DEPTH => "LFO DEPTH",
        roles::SYNTH_LFO_DELAY => "LFO DELAY",
        roles::SYNTH_OSCILLATOR_PULSE_WIDTH => "PULSE WIDTH",
        roles::SYNTH_OSCILLATOR_SUB_LEVEL => "SUB LEVEL",
        roles::SYNTH_OSCILLATOR_NOISE_LEVEL => "NOISE LEVEL",
        roles::SYNTH_AMPLIFIER_LEVEL => "AMP LEVEL",
        roles::PLUGIN_OUTPUT_LEVEL => "PLUGIN LEVEL",
        roles::MIXER_CHANNEL_LEVEL => "CHANNEL LEVEL",
        roles::MIXER_CHANNEL_PAN => "CHANNEL PAN",
        roles::PERFORMANCE_MODULATION => "MODULATION",
        roles::PERFORMANCE_EXPRESSION => "EXPRESSION",
        roles::PERFORMANCE_SUSTAIN => "SUSTAIN",
        _ => input.role.as_str().rsplit('.').next().unwrap_or("CONTROL"),
    };
    let mut label = label
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == ' ')
        .flat_map(char::to_uppercase)
        .take(13)
        .collect::<String>();
    if label.is_empty() {
        label.push_str("CONTROL");
    }
    let value = if input.role.as_str() == roles::PERFORMANCE_SUSTAIN {
        if input.value >= 64 {
            "ON".into()
        } else {
            "OFF".into()
        }
    } else {
        format!("{}%", (u32::from(input.value) * 100 + 63) / 127)
    };
    format!("{label:<13}{value:>5}")
}

/// Resolves a raw MIDI message through the same semantic profile used for
/// plugin parameters, selecting only roles owned by RackForge itself.
pub fn rackforge_parameter_input(
    profile: &SemanticControlProfile,
    message: &[u8],
) -> Option<RackForgeParameterInput> {
    let input = semantic_control_input(profile, message)?;
    Some(RackForgeParameterInput {
        parameter: RackForgeParameterId::from_role(&input.role)?,
        value: input.value,
        mode: input.mode,
    })
}

impl SemanticControlProfile {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != CONTROL_PROFILE_SCHEMA_VERSION {
            return Err(format!(
                "unsupported semantic control profile {}",
                self.schema_version
            ));
        }
        validate_identifier(&self.source_id)?;
        if self.controls.is_empty() {
            return Err("semantic control profile has no controls".into());
        }
        let mut roles = BTreeSet::new();
        let mut midi = BTreeSet::new();
        for binding in &self.controls {
            binding.role.validate().map_err(|error| error.to_string())?;
            binding.midi_cc.validate()?;
            if !roles.insert(binding.role.as_str()) {
                return Err(format!("duplicate semantic control role {}", binding.role));
            }
            if !midi.insert((binding.midi_cc.channel, binding.midi_cc.controller)) {
                return Err(format!(
                    "duplicate semantic MIDI binding ch={} cc={}",
                    binding.midi_cc.channel, binding.midi_cc.controller
                ));
            }
        }
        Ok(())
    }

    pub fn validate_against_reserved(
        &self,
        controls: &[HostControlBinding],
        actions: &[HostActionBinding],
    ) -> Result<(), String> {
        self.validate()?;
        let reserved = controls
            .iter()
            .map(|binding| (binding.midi_cc.channel, binding.midi_cc.controller))
            .chain(
                actions
                    .iter()
                    .filter_map(|binding| binding.reserved_control_change()),
            )
            .collect::<BTreeSet<_>>();
        for binding in &self.controls {
            if reserved.contains(&(binding.midi_cc.channel, binding.midi_cc.controller)) {
                return Err(format!(
                    "semantic control {} reuses reserved MIDI binding ch={} cc={}",
                    binding.role, binding.midi_cc.channel, binding.midi_cc.controller
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceContract {
    pub id: String,
    pub navigation: NavigationCapabilities,
}

impl SurfaceContract {
    pub fn small_v1() -> Self {
        Self {
            id: small::SMALL_V1.into(),
            ..Self::little_v1()
        }
    }

    pub fn little_v1() -> Self {
        Self {
            id: LITTLE_V1.into(),
            navigation: NavigationCapabilities {
                previous: true,
                next: true,
                confirm: true,
                back: true,
            },
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_versioned_id(&self.id)?;
        if !self.navigation.is_complete() {
            return Err(format!("surface {:?} has incomplete capabilities", self.id));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationCapabilities {
    pub previous: bool,
    pub next: bool,
    pub confirm: bool,
    pub back: bool,
}

impl NavigationCapabilities {
    pub fn is_complete(self) -> bool {
        self.previous && self.next && self.confirm && self.back
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceQuality {
    Native,
    CertifiedCompatibility,
}

/// Physical text viewport used to project a semantic RackForge surface.
///
/// The layout ID describes navigation and meaning; geometry belongs to the
/// controller implementation. This lets two controllers implement `little@1`
/// at different sizes without inventing `medium@1` or `wide@1` contracts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceViewport {
    pub text_columns: u16,
    pub header_rows: u8,
    pub body_rows: u8,
    pub soft_keys: u8,
}

impl SurfaceViewport {
    pub const fn little_reference() -> Self {
        Self {
            text_columns: LITTLE_TEXT_COLUMNS as u16,
            header_rows: 1,
            body_rows: LITTLE_BODY_ROWS as u8,
            soft_keys: LITTLE_SOFT_KEYS as u8,
        }
    }

    pub fn validate(self) -> Result<(), String> {
        if self.text_columns == 0 || self.body_rows == 0 || self.soft_keys == 0 {
            return Err("surface viewport dimensions must all be greater than zero".into());
        }
        Ok(())
    }
}

impl Default for SurfaceViewport {
    fn default() -> Self {
        Self::little_reference()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GestureCapabilities {
    pub soft_key_long_press: bool,
    pub emergency_home_chord: bool,
}

impl GestureCapabilities {
    pub fn validate(self) -> Result<(), String> {
        if self.emergency_home_chord && !self.soft_key_long_press {
            return Err("emergency home chord requires soft-key long press detection".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceImplementation {
    pub layout_id: String,
    pub quality: SurfaceQuality,
    pub priority: u16,
    #[serde(default)]
    pub viewport: SurfaceViewport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<small::SmallDisplay>,
    #[serde(default)]
    pub gestures: GestureCapabilities,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerProfile {
    pub id: String,
    pub name: String,
    pub driver_id: String,
    pub surfaces: Vec<SurfaceImplementation>,
    #[serde(default)]
    pub host_controls: Vec<HostControlBinding>,
    #[serde(default)]
    pub host_actions: Vec<HostActionBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_profile: Option<SemanticControlProfile>,
}

impl ControllerProfile {
    pub fn validate(&self) -> Result<(), String> {
        self.validate_with_surface_requirement(true)
    }

    /// Validates a host-owned, manifest-only controller profile.
    ///
    /// Declarative controllers deliberately have no display surface: they
    /// translate ordinary MIDI controls into RackForge's semantic vocabulary
    /// and host actions without loading executable code.
    pub fn validate_declarative(&self) -> Result<(), String> {
        if !self.surfaces.is_empty() {
            return Err("declarative controller profiles cannot declare display surfaces".into());
        }
        self.validate_with_surface_requirement(false)
    }

    fn validate_with_surface_requirement(&self, require_surface: bool) -> Result<(), String> {
        validate_identifier(&self.id)?;
        validate_identifier(&self.driver_id)?;
        if self.name.trim().is_empty() {
            return Err("controller profile needs a name".into());
        }
        if require_surface && self.surfaces.is_empty() {
            return Err("controller profile needs at least one surface".into());
        }
        let mut ids = BTreeSet::new();
        let mut priorities = BTreeSet::new();
        for surface in &self.surfaces {
            validate_versioned_id(&surface.layout_id)?;
            match (&surface.display, surface.layout_id.as_str()) {
                (Some(display), small::SMALL_V1) => display.validate()?,
                (None, small::SMALL_V1) => {
                    return Err("small@1 requires a graphical display".into());
                }
                (Some(_), _) => return Err("Only small@1 declares a graphical display".into()),
                (None, _) => surface.viewport.validate()?,
            }
            surface.gestures.validate()?;
            if !ids.insert(surface.layout_id.as_str()) {
                return Err(format!("duplicate surface {:?}", surface.layout_id));
            }
            if !priorities.insert(surface.priority) {
                return Err(format!("duplicate surface priority {}", surface.priority));
            }
        }
        let mut targets = BTreeSet::new();
        let mut midi_bindings = BTreeSet::new();
        for binding in &self.host_controls {
            binding.midi_cc.validate()?;
            if !targets.insert(binding.target as u8) {
                return Err(format!(
                    "duplicate reserved host control {:?}",
                    binding.target
                ));
            }
            if !midi_bindings.insert((binding.midi_cc.channel, binding.midi_cc.controller)) {
                return Err(format!(
                    "duplicate reserved MIDI binding ch={} cc={}",
                    binding.midi_cc.channel, binding.midi_cc.controller
                ));
            }
        }
        let mut action_targets = BTreeSet::new();
        let mut realtime = BTreeSet::new();
        for binding in &self.host_actions {
            binding.validate()?;
            binding.target.validate()?;
            if !action_targets.insert(format!("{:?}", binding.target)) {
                return Err(format!(
                    "duplicate reserved host action {:?}",
                    binding.target
                ));
            }
            if let Some((channel, controller)) = binding.reserved_control_change()
                && !midi_bindings.insert((channel, controller))
            {
                return Err(format!(
                    "duplicate reserved MIDI binding ch={channel} cc={controller}"
                ));
            }
            if let Some(message) = binding.midi_realtime
                && !realtime.insert(message)
            {
                return Err(format!("duplicate reserved real time message {message:?}"));
            }
        }
        if let Some(profile) = &self.semantic_profile {
            profile.validate_against_reserved(&self.host_controls, &self.host_actions)?;
        }
        Ok(())
    }

    /// Interprets one short MIDI message without allocating or retaining
    /// device state. Profile validation guarantees that a MIDI binding cannot
    /// collide, so at most one semantic or host-owned input is returned.
    pub fn declarative_input(&self, message: &[u8]) -> Option<DeclarativeControllerInput> {
        if let Some((target, value)) = self
            .host_controls
            .iter()
            .find_map(|binding| Some((binding.target, binding.midi_cc.value(message)?)))
        {
            return Some(DeclarativeControllerInput::HostControl { target, value });
        }
        if let Some((target, phase)) = self
            .host_actions
            .iter()
            .find_map(|binding| Some((binding.target, binding.phase(message)?)))
        {
            return Some(DeclarativeControllerInput::HostAction { target, phase });
        }
        semantic_control_input(self.semantic_profile.as_ref()?, message)
            .map(DeclarativeControllerInput::Semantic)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NegotiatedSurface {
    pub layout_id: String,
    pub quality: SurfaceQuality,
}

/// Chooses a semantic surface contract implemented by the controller.
///
/// Physical size is deliberately not part of the layout ID. The selected
/// implementation's [`SurfaceViewport`] projects the shared model to the
/// actual display. Distinct IDs are reserved for genuinely different
/// interaction contracts, not breakpoints.
pub fn negotiate_surface(
    controller: &ControllerProfile,
    available_layouts: &[String],
) -> Option<NegotiatedSurface> {
    controller
        .surfaces
        .iter()
        .filter(|surface| available_layouts.contains(&surface.layout_id))
        .min_by_key(|surface| surface.priority)
        .map(|surface| NegotiatedSurface {
            layout_id: surface.layout_id.clone(),
            quality: surface.quality,
        })
}

pub trait ControllerDriver: Sync {
    fn profile(&self) -> &ControllerProfile;
    fn matches_display_output(&self, port_name: &str) -> bool;
    fn matches_surface_input(&self, port_name: &str) -> bool;
}

fn validate_identifier(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.starts_with('.')
        || value.ends_with('.')
        || value.contains("..")
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
        })
    {
        return Err(format!("invalid identifier {value:?}"));
    }
    Ok(())
}

fn validate_versioned_id(value: &str) -> Result<(), String> {
    let (id, version) = value
        .rsplit_once('@')
        .ok_or_else(|| format!("surface id {value:?} is not versioned"))?;
    validate_identifier(id)?;
    if version.is_empty() || !version.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid surface version in {value:?}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn medium_controller(with_little: bool) -> ControllerProfile {
        let mut surfaces = vec![SurfaceImplementation {
            layout_id: "medium@1".into(),
            quality: SurfaceQuality::Native,
            priority: 0,
            display: None,
            viewport: SurfaceViewport::default(),
            gestures: GestureCapabilities::default(),
        }];
        if with_little {
            surfaces.push(SurfaceImplementation {
                layout_id: LITTLE_V1.into(),
                quality: SurfaceQuality::CertifiedCompatibility,
                priority: 1,
                display: None,
                viewport: SurfaceViewport::default(),
                gestures: GestureCapabilities::default(),
            });
        }
        ControllerProfile {
            id: "example.medium".into(),
            name: "Example Medium".into(),
            driver_id: "org.rackforge.example-medium".into(),
            surfaces,
            host_controls: Vec::new(),
            host_actions: Vec::new(),
            semantic_profile: None,
        }
    }

    #[test]
    fn semantic_controls_cannot_collide_with_reserved_host_controls() {
        let mut controller = medium_controller(true);
        controller.host_controls.push(HostControlBinding {
            target: HostControlTarget::MasterLevel,
            midi_cc: MidiControlChangeBinding {
                channel: 0,
                controller: 113,
            },
        });
        controller.semantic_profile = Some(SemanticControlProfile {
            schema_version: CONTROL_PROFILE_SCHEMA_VERSION,
            source_id: "controller.example.midi".into(),
            controls: vec![SemanticControlBinding {
                role: SemanticControlId::new("plugin.output.level").unwrap(),
                midi_cc: MidiControlChangeBinding {
                    channel: 0,
                    controller: 113,
                },
                invert: false,
                mode: SemanticControlMode::Absolute,
            }],
        });
        assert!(controller.validate().is_err());
    }

    #[test]
    fn rackforge_parameters_are_resolved_from_the_semantic_profile() {
        let profile = SemanticControlProfile {
            schema_version: CONTROL_PROFILE_SCHEMA_VERSION,
            source_id: "controller.example.midi".into(),
            controls: vec![SemanticControlBinding {
                role: SemanticControlId::new(roles::RACKFORGE_MASTER_PAN).unwrap(),
                midi_cc: MidiControlChangeBinding {
                    channel: 0,
                    controller: 104,
                },
                invert: true,
                mode: SemanticControlMode::Relative,
            }],
        };
        assert_eq!(
            rackforge_parameter_input(&profile, &[0xb0, 104, 27]),
            Some(RackForgeParameterInput {
                parameter: RackForgeParameterId::MasterPan,
                value: 100,
                mode: SemanticControlMode::Relative,
            })
        );
        assert!(rackforge_parameter_input(&profile, &[0xb0, 103, 27]).is_none());
    }

    #[test]
    fn semantic_feedback_is_bounded_for_little() {
        let input = SemanticControlInput {
            role: SemanticControlId::new(roles::SYNTH_FILTER_CUTOFF).unwrap(),
            value: 127,
            mode: SemanticControlMode::Absolute,
        };
        let header = semantic_control_little_header(&input);
        assert_eq!(header, "FILTER CUTOFF 100%");
        assert_eq!(header.len(), LITTLE_TEXT_COLUMNS);
    }

    #[test]
    fn never_infers_little_from_a_larger_display() {
        let controller = medium_controller(false);
        assert_eq!(negotiate_surface(&controller, &[LITTLE_V1.into()]), None);
    }

    #[test]
    fn uses_only_explicit_certified_compatibility() {
        let controller = medium_controller(true);
        assert_eq!(
            negotiate_surface(&controller, &[LITTLE_V1.into()]),
            Some(NegotiatedSurface {
                layout_id: LITTLE_V1.into(),
                quality: SurfaceQuality::CertifiedCompatibility,
            })
        );
    }

    #[test]
    fn prefers_the_explicit_native_layout() {
        let controller = medium_controller(true);
        assert_eq!(
            negotiate_surface(&controller, &[LITTLE_V1.into(), "medium@1".into()]),
            Some(NegotiatedSurface {
                layout_id: "medium@1".into(),
                quality: SurfaceQuality::Native,
            })
        );
    }

    #[test]
    fn reserved_host_control_matches_only_its_exact_midi_cc() {
        let binding = MidiControlChangeBinding {
            channel: 0,
            controller: 82,
        };
        assert_eq!(binding.value(&[0xb0, 82, 91]), Some(91));
        assert_eq!(binding.value(&[0xb1, 82, 91]), None);
        assert_eq!(binding.value(&[0xb0, 83, 91]), None);
        assert!(
            MidiControlChangeBinding {
                channel: 16,
                controller: 82
            }
            .validate()
            .is_err()
        );
        assert!(
            MidiControlChangeBinding {
                channel: 0,
                controller: 123
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn momentary_host_action_has_explicit_press_and_release_values() {
        let binding = MidiButtonBinding {
            channel: 0,
            controller: 119,
            press_value: 127,
            release_value: 0,
        };
        assert_eq!(binding.phase(&[0xb0, 119, 127]), Some(ButtonPhase::Press));
        assert_eq!(binding.phase(&[0xb0, 119, 0]), Some(ButtonPhase::Release));
        assert_eq!(binding.phase(&[0xb0, 119, 64]), None);
        assert!(binding.validate().is_ok());
        assert!(
            MidiButtonBinding {
                press_value: 1,
                release_value: 1,
                ..binding
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn mcu_transport_translates_and_new_targets_round_trip() {
        assert_eq!(
            mcu::transport_action(&[0x90, mcu::NOTE_PLAY, 0x7f]),
            Some((HostActionTarget::TransportPlay, ButtonPhase::Press))
        );
        assert_eq!(
            mcu::transport_action(&[0x90, mcu::NOTE_STOP, 0x00]),
            Some((HostActionTarget::TransportStop, ButtonPhase::Release))
        );
        assert_eq!(
            mcu::transport_action(&[0x90, mcu::NOTE_CLICK, 0x7f]),
            Some((HostActionTarget::TapTempo, ButtonPhase::Press))
        );
        // Unmapped transport notes and non-note messages stay unclaimed.
        assert_eq!(
            mcu::transport_action(&[0x90, mcu::NOTE_CYCLE, 0x7f]),
            Some((HostActionTarget::SequencerFill, ButtonPhase::Press))
        );
        assert_eq!(
            mcu::transport_action(&[0x90, mcu::NOTE_CYCLE, 0x00]),
            Some((HostActionTarget::SequencerFill, ButtonPhase::Release))
        );
        assert_eq!(
            mcu::transport_action(&[0x90, mcu::NOTE_RECORD, 0x7f]),
            Some((HostActionTarget::SequencerCaptureToggle, ButtonPhase::Press))
        );
        assert_eq!(mcu::transport_action(&[0x90, mcu::NOTE_REWIND, 0x7f]), None);
        assert_eq!(mcu::transport_action(&[0xb0, 0x5e, 0x7f]), None);
        assert_eq!(mcu::led_message(mcu::NOTE_PLAY, true), [0x90, 0x5e, 0x7f]);

        // The manifest dialect: unit targets stay strings, lane targets
        // carry their lane — both shapes a rackforge-controller.toml writes.
        let play: HostActionTarget = serde_json::from_str("\"transport_play\"").unwrap();
        assert_eq!(play, HostActionTarget::TransportPlay);
        let launch: HostActionTarget =
            serde_json::from_str("{\"sequencer_launch_lane\":{\"lane\":2}}").unwrap();
        assert_eq!(launch, HostActionTarget::SequencerLaunchLane { lane: 2 });
        assert!(
            HostActionTarget::SequencerLaunchLane { lane: 8 }
                .validate()
                .is_err()
        );
        assert!(launch.validate().is_ok());
    }

    #[test]
    fn declarative_profile_interprets_host_and_semantic_cc_without_a_surface() {
        let profile = ControllerProfile {
            id: "example.declarative".into(),
            name: "Example Declarative".into(),
            driver_id: "org.example.declarative".into(),
            surfaces: Vec::new(),
            host_controls: vec![HostControlBinding {
                target: HostControlTarget::MasterLevel,
                midi_cc: MidiControlChangeBinding {
                    channel: 0,
                    controller: 7,
                },
            }],
            host_actions: vec![
                HostActionBinding::control_change(
                    HostActionTarget::KeyboardParts,
                    MidiButtonBinding {
                        channel: 0,
                        controller: 119,
                        press_value: 127,
                        release_value: 0,
                    },
                ),
                HostActionBinding::realtime(HostActionTarget::TransportPlay, MidiRealtime::Start),
            ],
            semantic_profile: Some(SemanticControlProfile {
                schema_version: CONTROL_PROFILE_SCHEMA_VERSION,
                source_id: "controller.example.declarative.main".into(),
                controls: vec![SemanticControlBinding {
                    role: SemanticControlId::new(roles::SYNTH_FILTER_CUTOFF).unwrap(),
                    midi_cc: MidiControlChangeBinding {
                        channel: 0,
                        controller: 74,
                    },
                    invert: false,
                    mode: SemanticControlMode::Absolute,
                }],
            }),
        };
        profile.validate_declarative().unwrap();
        assert_eq!(
            profile.declarative_input(&[0xb0, 7, 99]),
            Some(DeclarativeControllerInput::HostControl {
                target: HostControlTarget::MasterLevel,
                value: 99,
            })
        );
        assert_eq!(
            profile.declarative_input(&[0xb0, 119, 127]),
            Some(DeclarativeControllerInput::HostAction {
                target: HostActionTarget::KeyboardParts,
                phase: ButtonPhase::Press,
            })
        );
        assert!(matches!(
            profile.declarative_input(&[0xb0, 74, 64]),
            Some(DeclarativeControllerInput::Semantic(_))
        ));
        // A Play button that sends MIDI Start presses; Stop and the clock
        // are not it.
        assert_eq!(
            profile.declarative_input(&[0xfa]),
            Some(DeclarativeControllerInput::HostAction {
                target: HostActionTarget::TransportPlay,
                phase: ButtonPhase::Press,
            })
        );
        assert_eq!(profile.declarative_input(&[0xfc]), None);
        assert_eq!(profile.declarative_input(&[0xf8]), None);
    }

    #[test]
    fn a_host_action_has_exactly_one_trigger() {
        let button = MidiButtonBinding {
            channel: 15,
            controller: 115,
            press_value: 127,
            release_value: 0,
        };
        assert!(
            HostActionBinding::control_change(HostActionTarget::TransportPlay, button)
                .validate()
                .is_ok()
        );
        assert!(
            HostActionBinding::realtime(HostActionTarget::TransportStop, MidiRealtime::Stop)
                .validate()
                .is_ok()
        );
        let both = HostActionBinding {
            target: HostActionTarget::TransportPlay,
            midi_cc: Some(button),
            midi_note: None,
            midi_realtime: Some(MidiRealtime::Start),
        };
        assert!(both.validate().is_err());
        let neither = HostActionBinding {
            target: HostActionTarget::TransportPlay,
            midi_cc: None,
            midi_note: None,
            midi_realtime: None,
        };
        assert!(neither.validate().is_err());
    }

    /// A grid controller's Play sends a note: a note-on presses it, a
    /// note-off or a note-on at velocity 0 releases it, and another note or
    /// channel is not it.
    #[test]
    fn a_host_action_reads_a_button_that_sends_a_note() {
        let play = HostActionBinding::note(
            HostActionTarget::TransportPlay,
            MidiNoteButtonBinding {
                channel: 0,
                note: 91,
            },
        );
        assert!(play.validate().is_ok());
        assert!(play.has_release());
        assert_eq!(play.phase(&[0x90, 91, 127]), Some(ButtonPhase::Press));
        assert_eq!(play.phase(&[0x90, 91, 0]), Some(ButtonPhase::Release));
        assert_eq!(play.phase(&[0x80, 91, 64]), Some(ButtonPhase::Release));
        assert_eq!(play.phase(&[0x91, 91, 127]), None);
        assert_eq!(play.phase(&[0x90, 92, 127]), None);
        assert_eq!(play.phase(&[0xb0, 91, 127]), None);
        assert!(play.reserves_note(&[0x80, 91, 0]));
        assert_eq!(play.reserved_control_change(), None);
        let out_of_range = HostActionBinding::note(
            HostActionTarget::TransportPlay,
            MidiNoteButtonBinding {
                channel: 16,
                note: 91,
            },
        );
        assert!(out_of_range.validate().is_err());
    }

    #[test]
    fn a_control_change_host_action_keeps_its_wire_form() {
        // Drivers already running send `midi_cc` as an object; that stays.
        let binding: HostActionBinding = serde_json::from_str(
            r#"{"target":"transport_play","midi_cc":{"channel":15,"controller":115,"press_value":127,"release_value":0}}"#,
        )
        .unwrap();
        assert_eq!(binding.reserved_control_change(), Some((15, 115)));
        let realtime: HostActionBinding =
            serde_json::from_str(r#"{"target":"transport_stop","midi_realtime":"stop"}"#).unwrap();
        assert_eq!(realtime.midi_realtime, Some(MidiRealtime::Stop));
    }

    /// A held control is its message whatever the value: a fader's every
    /// bend on its channel, a button's note-on, note-off and pressure.
    #[test]
    fn a_held_control_is_its_message_whatever_its_value() {
        let fader = HeldControl::PitchBend { channel: 2 };
        assert!(fader.matches(&[0xe2, 0, 64]));
        assert!(fader.matches(&[0xe2, 127, 127]));
        assert!(!fader.matches(&[0xe0, 0, 64]));
        let button = HeldControl::Note {
            channel: 0,
            note: 94,
        };
        assert!(button.matches(&[0x90, 94, 127]));
        assert!(button.matches(&[0x80, 94, 0]));
        assert!(button.matches(&[0xa0, 94, 20]));
        assert!(!button.matches(&[0x90, 95, 127]));
        assert!(!button.matches(&[0x91, 94, 127]));
        let knob = HeldControl::ControlChange {
            channel: 0,
            controller: 16,
        };
        assert!(knob.matches(&[0xb0, 16, 65]));
        assert!(!knob.matches(&[0xb0, 17, 65]));
        assert!(!knob.matches(&[]));
        assert!(HeldControl::PitchBend { channel: 16 }.validate().is_err());
        let wire: HeldControl =
            serde_json::from_str(r#"{"message":"pitch_bend","channel":8}"#).unwrap();
        assert_eq!(wire, HeldControl::PitchBend { channel: 8 });
    }
}
