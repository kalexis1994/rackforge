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
    };
    assert_eq!(profile.negotiate(&ready, "test.color"), Ok(30));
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
fn stale_frames_and_unsolicited_input_are_rejected() {
    let mut header = FrameHeader {
        sequence: 3,
        poll_controls: false,
        lights: [[14, 26, 55]; 4],
    };
    assert_eq!(FrameHeader::decode(header.encode(), 2), None);
    assert_eq!(FrameHeader::decode(header.encode(), 3).unwrap(), header);
    let mut reply = FrameReply {
        sequence: 3,
        controls: vec![[176, 100, 9]],
        gestures: vec![Gesture::Key1],
    };
    assert!(reply.validate(&header).is_err());
    header.poll_controls = true;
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
