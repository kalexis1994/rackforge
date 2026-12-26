use super::*;

fn display(format: DisplayFormat) -> SmallDisplay {
    SmallDisplay {
        width: 320,
        height: 181,
        format,
        max_fps: 60,
        soft_keys: 4,
        encoder: true,
        partial_updates: true,
        rgb_lights: 4,
        parameter_controls: true,
        emulator: false,
        performance_midi: false,
        mapping: None,
        dedicated_midi_port: None,
    }
}

#[test]
fn negotiates_a_color_display_without_keylab_geometry() {
    let mut profile = display(DisplayFormat::Rgb565Be);
    let mut ready = DisplayReady {
        driver: "test.color".into(),
        layout: SMALL_V1.into(),
        width: 320,
        height: 181,
        format: profile.format,
        fps: 30,
        parameter_controls: None,
        plugin_actions: false,
        program_feedback: false,
    };
    assert_eq!(profile.negotiate(&ready, "test.color"), Ok(30));
    ready.parameter_controls = Some(false);
    assert_eq!(profile.negotiate(&ready, "test.color"), Ok(30));
    profile.parameter_controls = false;
    ready.parameter_controls = Some(true);
    assert!(profile.negotiate(&ready, "test.color").is_err());
    ready.parameter_controls = None;
    assert_eq!(profile.frame_bytes(), 320 * 181 * 2);
    assert_eq!(display(DisplayFormat::Rgb888).frame_bytes(), 320 * 181 * 3);
    assert_eq!(display(DisplayFormat::MonoPages).frame_bytes(), 320 * 23);
    assert!(profile.negotiate(&ready, "test.other").is_err());
    ready.fps = 61;
    assert!(profile.negotiate(&ready, "test.color").is_err());
    ready.fps = 30;
    ready.format = DisplayFormat::MonoPages;
    assert!(profile.negotiate(&ready, "test.color").is_err());
    profile.width = 0;
    assert!(profile.validate().is_err());
}

#[test]
fn program_feedback_preserves_polling_and_rejects_unknown_flags() {
    for poll_controls in [false, true] {
        for program_light in [
            ProgramLight::Off,
            ProgramLight::Available,
            ProgramLight::Browsing,
        ] {
            let frame = FrameHeader {
                sequence: 1,
                poll_controls,
                program_light,
                lights: [[0; 3]; 4],
            };
            let mut bytes = frame.encode();
            assert_eq!(FrameHeader::decode(bytes, 1), Some(frame));
            bytes[4] = 6;
            assert!(FrameHeader::decode(bytes, 1).is_none());
        }
    }
}

#[test]
fn stale_frames_and_unsolicited_input_are_rejected() {
    let mut header = FrameHeader {
        sequence: 3,
        poll_controls: false,
        program_light: ProgramLight::Off,
        lights: [[14, 26, 55]; 4],
    };
    assert_eq!(FrameHeader::decode(header.encode(), 2), None);
    assert_eq!(FrameHeader::decode(header.encode(), 3).unwrap(), header);
    let mut reply = FrameReply {
        positions: Vec::new(),
        open_programs: false,
        guide_held: false,
        layer_held: false,
        held_actions: 0,
        actions: vec![],
        sequence: 3,
        controls: vec![[176, 100, 9]],
        gestures: vec![Gesture::Key1],
    };
    assert!(reply.validate(&header).is_err());
    reply.controls.clear();
    reply.open_programs = true;
    assert!(reply.validate(&header).is_err());
    reply.open_programs = false;
    reply.guide_held = true;
    assert!(reply.validate(&header).is_err());
    reply.guide_held = false;
    reply.layer_held = true;
    assert!(reply.validate(&header).is_err());
    reply.layer_held = false;
    reply.positions = vec![127; 9];
    assert!(reply.validate(&header).is_err());
    reply.positions.clear();
    assert!(
        !serde_json::to_string(&reply)
            .unwrap()
            .contains("held_actions")
    );
    reply.held_actions = 1;
    assert!(reply.validate(&header).is_err());
    reply.held_actions = 0;
    reply.controls.push([176, 100, 9]);
    header.poll_controls = true;
    for invalid in [vec![128], vec![0; 17]] {
        reply.positions = invalid;
        assert!(reply.validate(&header).is_err());
    }
    reply.positions = vec![127; 9];
    reply.validate(&header).unwrap();
    for item in [
        [144, 60, 127],
        [176, 120, 0],
        [176, 2, 128],
        [240, 0, 0],
        [176, 100, 10],
    ] {
        reply.controls.push(item);
        assert!(reply.validate(&header).is_err());
        reply.controls.pop();
    }
    reply.sequence = 2;
    assert!(reply.validate(&header).is_err());
}

#[test]
fn small_mapping_rejects_colliding_controls_and_preserves_other_ports() {
    let mut policy = MappingPolicy {
        source_id: Some("windows.midir.other".into()),
        ..Default::default()
    };
    assert!(policy.validate().is_err());
    policy.source_id = None;
    policy.stock_ports.push("Studio 61 MIDI".into());
    assert!(policy.matches_stock_port("Studio 61 MIDI 12:0"));
    assert!(!policy.matches_stock_port("Studio 61 MIDI DAW"));
    policy.legacy_cc.push(NumberChange { from: 1, to: 23 });
    assert!(policy.validate().is_ok());
    assert_eq!(policy.current_cc(1), 23);
    policy.legacy_cc.push(NumberChange { from: 23, to: 24 });
    assert!(policy.validate().is_err());
    policy.legacy_cc.clear();
    policy.relative.push(RelativeControls {
        controllers: vec![9, 9],
        encoding: rackforge_midi_api::RelativeEncoding::SignMagnitude,
    });
    assert!(policy.validate().is_err());
    policy.relative[0].controllers = vec![120];
    assert!(policy.validate().is_err());
}

#[test]
fn white_uses_the_next_free_color_code() {
    let mut lights = ActionLights {
        enabled: 3,
        ..Default::default()
    };
    lights.colors[0] = ActionColor::Red;
    lights.colors[1] = ActionColor::White;
    assert_eq!(&lights.encode()[..2], &[6, 7]);
    assert_eq!(ActionLights::decode(lights.encode(), 2), Some(lights));
}

#[test]
fn guide_masks_cannot_authorize_unknown_inputs() {
    let lights = ActionLights {
        enabled: 5,
        active: 4,
        ..Default::default()
    };
    assert_eq!(ActionLights::decode(lights.encode(), 3), Some(lights));
    assert!(ActionLights::decode(lights.encode(), 2).is_none());
    let mut malformed = lights.encode();
    malformed[1] = 64;
    assert!(ActionLights::decode(malformed, 3).is_none());
    malformed[1] = 9;
    assert!(ActionLights::decode(malformed, 3).is_none());
    malformed[1] = 129;
    malformed[2] = 130;
    assert!(ActionLights::decode(malformed, 3).is_none());
    assert!(lights.accepts(0) && lights.accepts(1) && lights.accepts(3));
    assert!(!lights.accepts(2) && !lights.accepts(33));
    let policy = MappingPolicy {
        actions: Some(ActionLayout {
            guide: "bank".into(),
            live: None,
            controls: vec![ActionControl {
                reports_hold: false,
                input: "bank".into(),
                label: "Bank".into(),
            }],
            plugins: Default::default(),
            alternate_plugins: Default::default(),
            actions_only: Default::default(),
            second_bank: Default::default(),
        }),
        ..Default::default()
    };
    assert!(policy.validate().is_err());
}

#[test]
fn guide_groups_include_shared_controls_but_never_the_layer_switch() {
    let mut layer: ControlLayer = serde_json::from_str(
        r#"{
        "switch_cc":115,"controls":[105,106],"plugins":{},
        "guide_groups":[{"label":"Faders","prefix":"F","controllers":[105,106,113]}]
    }"#,
    )
    .unwrap();
    layer.validate().unwrap();
    for invalid in [vec![], vec![105, 105], vec![115], vec![120]] {
        layer.guide_groups[0].controllers = invalid;
        assert!(layer.validate().is_err());
    }
}

#[test]
fn alternate_controls_accept_only_nonempty_prefixes() {
    let mut layer = ControlLayer {
        switch_cc: 115,
        guide_groups: vec![],
        controls: vec![105, 106, 96],
        plugins: [("p".into(), vec!["gain".into()])].into(),
        base_fallbacks: Default::default(),
    };
    layer.validate().unwrap();
    for invalid in [vec![], vec![String::new()], vec!["gain".into(); 4]] {
        layer.plugins.insert("p".into(), invalid);
        assert!(layer.validate().is_err());
    }
}

#[test]
fn alternate_actions_require_matching_slots_and_layer() {
    let mut policy: MappingPolicy = serde_json::from_str(
        r#"{
        "actions": {
            "guide":"bank", "controls":[{"input":"pad","label":"Pad"}],
            "plugins":{"p":["solo"]}, "alternate_plugins":{"p":["mute"]}
        }
    }"#,
    )
    .unwrap();
    assert!(policy.validate().is_err());
    policy.layer = Some(ControlLayer {
        switch_cc: 115,
        guide_groups: vec![],
        controls: vec![105],
        plugins: [("p".into(), vec!["gain".into()])].into(),
        base_fallbacks: Default::default(),
    });
    policy.validate().unwrap();
    let layout = policy.actions.as_mut().unwrap();
    for ids in [
        vec![],
        vec!["bad id".into()],
        vec!["mute".into(), "pan".into()],
    ] {
        layout.alternate_plugins.insert("p".into(), ids);
        assert!(layout.validate().is_err());
    }
}
