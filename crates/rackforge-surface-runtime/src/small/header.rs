//! Section identity and transient controller feedback are independent of
//! the menu body. The host owns the timeout and the takeover decision.
use super::Position;
use crate::{Page, ParameterDescriptor, little_parameter_display};
use rackforge_session_api::{MasterLevel, MasterPan, RackForgeParameterValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Home,
    Live,
    Play,
    Settings,
    Midi,
    Audio,
    Wifi,
    Plugin,
    ProgramBrowser,
    Program,
    Effects,
    Gallery,
}

impl Section {
    pub(super) fn for_page(page: Page) -> Self {
        use Page::*;
        match page {
            Home => Self::Home,
            Play => Self::Play,
            PlayEffect | PlayEffects | PlayEffectAdd => Self::Effects,
            Live | LiveRacks | LiveSongs | LiveSongParts | LiveSetlists | LiveSetlistEntries => {
                Self::Live
            }
            Midi | MidiDevices | MidiVelocityTarget | MidiVelocityPoints | MidiVelocityValue => {
                Self::Midi
            }
            Audio | AudioOutput | AudioRate | AudioBuffer | AudioBusy | AudioResult => Self::Audio,
            SystemWifi
            | SystemWifiNetworks
            | SystemWifiKnown
            | SystemWifiKnownActions
            | SystemWifiDiscovered
            | SystemWifiDiscoveredActions
            | SystemWifiPassword
            | SystemWifiBusy
            | SystemWifiResult => Self::Wifi,
            PluginLibrary | PluginPresets | PluginPresetName | PluginPresetBusy
            | PluginPresetResult | PluginParameterPages | PluginParameters
            | PluginParameterValue => Self::Plugin,
            PluginPrograms | PluginPlay => Self::ProgramBrowser,
            ProgramEditorRoot
            | ProgramEditorSection
            | ProgramEditorField
            | ProgramEditorSound
            | PluginCustomPrograms
            | PluginProgramSections
            | PluginName
            | PluginLayerMenu
            | PluginTimbre
            | PluginEnvelope
            | PluginPitchEnvelope
            | PluginRange
            | PluginLfo
            | PluginTuning
            | PluginLayerLevel
            | PluginSharedFx
            | PluginProgramOutput
            | PluginUnsavedChanges => Self::Program,
            _ => Self::Settings,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlFeedback {
    pub(super) name: String,
    pub(super) value: String,
    pub(super) position: Position,
    pub(super) pickup: Option<(Position, String)>,
    pub(super) fn_layer: bool,
}

impl ControlFeedback {
    pub fn bank(label: &str, second: bool) -> Self {
        Self {
            name: "Bank".into(),
            value: label.into(),
            position: Position::from_fraction(if second { 1.0 } else { 0.0 }),
            pickup: None,
            fn_layer: false,
        }
    }
    pub fn layer(alternate: bool) -> Self {
        Self {
            name: "Layer".into(),
            value: if alternate { "B" } else { "A" }.into(),
            position: Position::from_fraction(if alternate { 1.0 } else { 0.0 }),
            pickup: None,
            fn_layer: false,
        }
    }
    /// Values are in plugin units. Positions are in the mapped link's travel.
    pub fn parameter(
        parameter: &ParameterDescriptor,
        decimals: Option<u8>,
        control: f64,
        position: f64,
        pickup: Option<(f64, f64)>,
        fn_layer: bool,
    ) -> Self {
        let display = |value| little_parameter_display(parameter, value, decimals);
        Self {
            name: parameter.name.clone(),
            value: display(control),
            position: Position::from_fraction(position),
            pickup: pickup.map(|(value, target)| (Position::from_fraction(target), display(value))),
            fn_layer,
        }
    }

    pub fn master(parameter: RackForgeParameterValue) -> Self {
        let fraction = match parameter {
            RackForgeParameterValue::MasterLevel(level) => {
                f64::from(level.get()) / f64::from(MasterLevel::MAX)
            }
            RackForgeParameterValue::MasterPan(pan) => {
                (1.0 + f64::from(pan.get()) / f64::from(MasterPan::MAX)) / 2.0
            }
        };
        Self {
            name: parameter.label().into(),
            value: parameter.display_value(),
            position: Position::from_fraction(fraction),
            pickup: None,
            fn_layer: false,
        }
    }

    pub(super) fn description(&self) -> String {
        let layer = if self.fn_layer { "Fn " } else { "" };
        let status = self.pickup.as_ref().map_or_else(
            || "engaged".into(),
            |(target, value)| {
                let direction = if target.at(1000) > self.position.at(1000) {
                    "raise"
                } else {
                    "lower"
                };
                format!("{direction} to {value}")
            },
        );
        format!("{layer}{}  {}  {status}", self.name, self.value)
    }
}
