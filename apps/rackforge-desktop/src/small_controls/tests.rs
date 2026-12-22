use super::*;
use rackforge_core::{
    parameter_link::CompiledParameterLink,
    parameter_touch::{PARAMETER_TOUCHES, TouchPickup},
};
use rackforge_midi_api::*;
use rackforge_plugin_api::{
    PARAMETER_SCHEMA_VERSION, ParameterDescriptor, ParameterFlags, ParameterKind, ParameterSchema,
    SuggestedControl,
};
use rackforge_surface_runtime::{
    Menu,
    small::{ControlFeedback, PixelFormat, Viewport},
};

#[test]
fn control_batches_are_bounded_unique_and_cannot_inject_notes() {
    let all: Vec<u8> = (0..21).flat_map(|i| [i, 1, 0]).collect();
    let messages = decode_changes(&all).unwrap();
    assert_eq!(messages.len(), 21);
    assert_eq!(messages[0], [0xb0, 105, 1]);
    assert_eq!(messages[8], [0xb0, 113, 1]);
    assert_eq!(messages[10], [0xb0, 1, 1]);
    assert_eq!(messages[11], [0xb0, 64, 1]);
    assert_eq!(messages[20], [0xb0, 104, 1]);
    assert_eq!(decode_changes(&[9, 0, 32]).unwrap(), [[0xe0, 0, 64]]);
    for invalid in [
        &[0, 1][..],
        &[0, 1, 0, 0, 2, 0],
        &[21, 1, 0],
        &[0, 128, 0],
        &[9, 0, 64],
        &[12, 0, 0],
        &[20, 64, 0],
        &[0x90, 60, 100],
    ] {
        assert!(decode_changes(invalid).is_err());
    }
}

fn level_schema() -> ParameterSchema {
    ParameterSchema {
        schema_version: PARAMETER_SCHEMA_VERSION,
        display_decimals: None,
        pages: vec![rackforge_plugin_api::PageDescriptor {
            id: "main".into(),
            name: "Main".into(),
            order: 0,
            header: None,
        }],
        parameters: vec![ParameterDescriptor {
            index: 3,
            id: "level".into(),
            name: "Level".into(),
            page: "main".into(),
            group: None,
            order: 0,
            kind: ParameterKind::Integer {
                minimum: 0,
                maximum: 127,
                default: 60,
                step: 1,
                unit: Some("%".into()),
            },
            flags: ParameterFlags {
                automatable: true,
                ..Default::default()
            },
            suggested_control: SuggestedControl::Knob,
        }],
        semantic_controls: vec![],
    }
}

#[test]
fn package_map_follows_the_bridge_with_stock_session_overrides() {
    let package = keylab_essential_mk3::controller::package_profile();
    let map: controller_map::ControllerMap = serde_json::from_value(serde_json::json!({
        "schema_version":1, "controller_id":package.driver_id, "controller_name": package.name,
        "plugins":[{"plugin_id":"org.example.synth","plugin_name":"Synth","mappings":[
            {"id":"one","input":{"id":"fader-1","name":"Fader 1","message":{"type":"control_change","controller":105}},"parameter_id":"level"},
            {"id":"two","input":{"id":"encoder-1","name":"Knob 1","message":{"type":"control_change","controller":96}},"parameter_id":"tone"}
        ]}]
    })).unwrap();
    let maps = std::collections::BTreeMap::from([(package.driver_id.clone(), map)]);
    let mut schema = level_schema();
    for (index, id) in [(4, "tone"), (5, "drive")] {
        let mut parameter = schema.parameters[0].clone();
        parameter.id = id.into();
        parameter.index = index;
        schema.parameters.push(parameter);
    }
    let bind = |session: &[ParameterLink]| {
        KeyLabBindings::new(&maps, session).compile("org.example.synth", "desktop.main", &schema)
    };
    let defaults = bind(&[]);
    assert_eq!(defaults.len(), 2);
    assert_eq!(defaults[0].parameter_index(), 3);
    assert_eq!(
        defaults[1].link.transform.relative,
        Some(RelativeEncoding::TwosComplement)
    );
    let mut stock = link(105, &schema).link;
    let port = desktop_audio::midi_source_descriptor("KL Essential 61 mk3 MIDI").unwrap();
    stock.source = ParameterLinkSource {
        source_id: port.id,
        display_name: port.name,
    };
    stock.parameter_index = 5;
    let projected = bind(std::slice::from_ref(&stock));
    assert_eq!(projected.len(), 2);
    assert_eq!(projected[0].parameter_index(), 5);
    assert_eq!(projected[0].link.source.source_id, source().id);
    stock.source.display_name = "Another keyboard".into();
    assert_eq!(bind(&[stock])[0].parameter_index(), 3);
}

#[test]
#[ignore = "requires a local RackForge data root and installed plugin schemas"]
fn inspect_small_controller_maps() -> anyhow::Result<()> {
    use std::{fs, path::PathBuf};
    let root = PathBuf::from(std::env::var("RF_SMALL_INSPECT_ROOT")?);
    let data = root.join("data");
    let maps =
        rackforge_core::controller_map_store::ControllerMapStore::new(Some(&data)).load_all()?;
    let session: serde_json::Value =
        serde_json::from_slice(&fs::read(data.join("sessions/live.main.json"))?)?;
    let links: Vec<ParameterLink> = serde_json::from_value(session["parameter_links"].clone())?;
    let bindings = KeyLabBindings::new(&maps, &links);
    let profile = keylab_essential_mk3::controller::package_profile();
    let mut checked = 0;
    for plugin in &maps[&profile.driver_id].plugins {
        let Ok(folders) = fs::read_dir(root.join("plugin-store/packages").join(&plugin.plugin_id))
        else {
            continue;
        };
        let Some((_, path)) = folders
            .flatten()
            .filter_map(|dir| {
                Some((
                    semver::Version::parse(dir.file_name().to_str()?).ok()?,
                    dir.path(),
                ))
            })
            .max()
        else {
            continue;
        };
        let path = path.join("metadata/parameters.json");
        if !path.is_file() {
            continue;
        }
        let schema: ParameterSchema = serde_json::from_slice(&fs::read(path)?)?;
        let instance = format!("desktop.{}", plugin.plugin_id);
        let compiled = bindings.compile(&plugin.plugin_id, &instance, &schema);
        let mut targets = Vec::new();
        for cc in FIRST_KNOB..=FIRST_FADER + 8 {
            for link in compiled.iter().filter(|l| {
                l.link.layer == MapLayer::Base
                    && l.link.message == ParameterLinkMessage::ControlChange { controller: cc }
            }) {
                let parameter = schema
                    .parameters
                    .iter()
                    .find(|p| p.index == link.parameter_index())
                    .unwrap();
                targets.push(format!("{cc}={}", parameter.id));
            }
        }
        checked += targets.len();
        println!("{} {}", plugin.plugin_id, targets.join(" "));
    }
    assert!(checked > 0);
    Ok(())
}

fn link(controller: u8, schema: &ParameterSchema) -> CompiledParameterLink {
    let descriptor = source();
    let key = desktop_audio::stable_midi_source_key_from_id(&descriptor.id);
    let link = ParameterLink {
        schema_version: PARAMETER_LINK_SCHEMA_VERSION,
        id: ParameterLinkId::new("small.level").unwrap(),
        instance_id: "desktop.main".into(),
        parameter_index: 3,
        source: ParameterLinkSource {
            source_id: descriptor.id,
            display_name: descriptor.name,
        },
        channel: Default::default(),
        message: ParameterLinkMessage::ControlChange { controller },
        transform: Default::default(),
        pass_through: ParameterLinkPassThrough::Consume,
        mode: ParameterLinkMode::Direct,
        layer: MapLayer::Base,
    };
    let mut compiled = CompiledParameterLink::new(configure_link(link), key, schema).unwrap();
    compiled.set_takeover(ControlTakeover::Pickup);
    compiled
}

#[test]
fn mapped_motion_reaches_the_parameter_and_only_repaints_the_header() {
    let schema = level_schema();
    let mut fader = link(73, &schema);
    let mut knob = link(74, &schema);
    let mut seen = PARAMETER_TOUCHES.current_sequence();
    let mut screen = Menu::default().render_small_for(Viewport::KEYLAB);
    let original = screen.artwork().encode(PixelFormat::MonoPages);
    let mut previous = original.clone();
    let mut actual = 60.0;
    for (index, value, expected) in [
        (0, 10, None),
        (0, 80, Some(80.0)),
        (12, 1, Some(81.0)),
        (12, 127, Some(80.0)),
    ] {
        let message = decode_changes(&[index, value, 0]).unwrap()[0];
        let link = if index == 0 { &mut fader } else { &mut knob };
        let event = IngressMidiEvent {
            source: link.source_key,
            packet: MidiPacket::new(0, &message).unwrap(),
        };
        let output = link
            .apply(event, |_| Some(actual))
            .map(|out| out.event.value);
        assert_eq!(output, expected);
        actual = output.unwrap_or(actual);
        let touch = PARAMETER_TOUCHES.latest(&mut seen).unwrap();
        assert_eq!(touch.value, actual);
        assert_eq!(touch.pickup == TouchPickup::Engaged, output.is_some());
        screen.feedback = Some(ControlFeedback::parameter(
            &schema.parameters[0],
            None,
            touch.control,
            touch.control_position.into(),
            output
                .is_none()
                .then_some((touch.value, touch.parameter_position.into())),
            false,
        ));
        let lcd = screen.artwork().encode(PixelFormat::MonoPages);
        assert_ne!(lcd, previous);
        assert_eq!(lcd[256..], original[256..]);
        previous = lcd;
    }
}
