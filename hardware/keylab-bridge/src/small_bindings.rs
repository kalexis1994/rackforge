//! Preserve the stock program's links and adapt legacy SMALL control numbers.
use rackforge_midi_api::{
    MidiSourceDescriptor, MidiSourceId, ParameterLink, ParameterLinkMessage, RelativeEncoding,
};
pub const SOURCE_ID: &str = "rackforge.small.keylab";
// The package's program assigns consecutive CCs on channel one.
pub const FIRST_FADER: u8 = 105;
pub const FIRST_KNOB: u8 = 96;
const OLD_FADERS: [u8; 9] = [73, 75, 79, 72, 80, 81, 82, 83, 85];
const OLD_KNOBS: [u8; 9] = [74, 71, 76, 77, 93, 18, 19, 16, 17];

pub fn source() -> MidiSourceDescriptor {
    MidiSourceDescriptor {
        id: MidiSourceId::new(SOURCE_ID.to_owned()).expect("valid SMALL source"),
        name: "KeyLab SMALL".into(),
        primary: false,
    }
}

/// Translate links learned with the first SMALL preview in memory only.
pub fn configure_link(mut link: ParameterLink) -> ParameterLink {
    if link.source.source_id.as_str() == SOURCE_ID
        && let ParameterLinkMessage::ControlChange { controller } = &mut link.message
    {
        if let Some(index) = OLD_FADERS.iter().position(|cc| cc == controller) {
            *controller = FIRST_FADER + index as u8;
        } else if let Some(index) = OLD_KNOBS.iter().position(|cc| cc == controller) {
            *controller = FIRST_KNOB + index as u8;
        }
        if (FIRST_KNOB..FIRST_FADER).contains(controller) {
            link.transform.relative = Some(RelativeEncoding::TwosComplement);
        }
    }
    link
}

pub fn matches_stock_keyboard(name: &str) -> bool {
    crate::controller::is_main_midi_endpoint(name)
        && name.split_whitespace().any(|part| part == "61")
}
