use super::{
    Body, ComponentGallery, PixelFormat, SmallScreen, SoftKey, VelocityHandle, Viewport, Widget,
};
use crate::{Input, Menu, MenuCommand, Page, VelocityCurve};

fn example(index: usize) -> ComponentGallery {
    let mut gallery = ComponentGallery::default();
    gallery.apply_input(Input::Button4);
    for _ in 0..index {
        gallery.apply_input(Input::EncoderRight);
    }
    gallery.apply_input(Input::EncoderPress);
    gallery
}

fn focused(screen: &SmallScreen) -> &super::Control {
    let Body::Controls(panel) = &screen.body else {
        panic!("Expected an instrument in {}", screen.description())
    };
    panel.focused()
}

#[test]
fn gallery_edits_round_trip_through_the_real_rack_draft() {
    for (index, name, start, changed) in [
        (2, "LOW KEY", "C3", "C#3"),
        (3, "HIGH KEY", "C6", "C#6"),
        (4, "SPLIT KEY", "C4", "C#4"),
        (5, "LEVEL", "74%", "75%"),
        (6, "PAN", "L35", "L34"),
    ] {
        let mut gallery = example(index);
        let original = gallery.screen(Viewport::KEYLAB);
        assert_eq!(original.keys, SoftKey::EDIT);
        assert_eq!(focused(&original).name, name);
        assert_eq!(focused(&original).value, start);
        gallery.apply_input(Input::EncoderRight);
        assert_eq!(focused(&gallery.screen(Viewport::KEYLAB)).value, changed);
        gallery.apply_input(Input::Button4);
        assert_eq!(gallery.screen(Viewport::KEYLAB).title, "COMPONENTS");
        gallery.apply_input(Input::EncoderPress);
        assert_eq!(gallery.screen(Viewport::KEYLAB), original);
        gallery.apply_input(Input::Button3);
        gallery.apply_input(Input::Button1);
        gallery.apply_input(Input::EncoderPress);
        assert_eq!(focused(&gallery.screen(Viewport::KEYLAB)).value, changed);
        gallery.apply_input(Input::Button4Long);
        assert_eq!(
            gallery.screen(Viewport::KEYLAB),
            ComponentGallery::default().screen(Viewport::KEYLAB)
        );
    }
}

#[test]
fn velocity_preview_matches_commit_and_cancel_leaves_no_command() {
    let mut menu = Menu::default();
    let original = VelocityCurve {
        low: 8,
        mid_input: 48,
        mid_output: 86,
        high: 123,
    };
    menu.sync_midi_settings(vec![], original);
    menu.page = Page::MidiVelocityTarget;
    menu.apply_input(Input::EncoderPress);
    for handle in [
        VelocityHandle::Floor,
        VelocityHandle::BendInput,
        VelocityHandle::BendOutput,
        VelocityHandle::Ceiling,
    ] {
        let before = menu.render_small();
        menu.apply_input(Input::Button1);
        menu.apply_input(Input::EncoderLeft);
        let preview = menu.render_small();
        assert!(
            matches!(focused(&preview).widget,Widget::Velocity{handle:point,..} if point==handle)
        );
        assert_eq!(menu.shared_velocity_curve, original);
        assert_eq!(menu.take_command(), None);
        menu.apply_input(Input::Button4);
        assert_eq!(menu.render_small(), before);
        menu.apply_input(Input::EncoderRight);
    }
    menu.apply_input(Input::EncoderPress);
    for _ in 0..100 {
        menu.apply_input(Input::EncoderRight);
    }
    let Widget::Velocity { curve, .. } = focused(&menu.render_small()).widget else {
        panic!()
    };
    assert_eq!(curve, curve.sanitised());
    menu.apply_input(Input::Button1);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SetVelocityCurve {
            device: None,
            curve: Some(curve)
        })
    );
    assert_eq!(menu.shared_velocity_curve, curve);
    menu.apply_input(Input::EncoderLeft);
    assert_eq!(menu.render_small().keys[0], SoftKey::Reset);
    menu.apply_input(Input::Button1);
    assert_eq!(menu.shared_velocity_curve, original);
}

#[test]
fn key_ranges_keep_the_other_endpoint_and_pan_passes_through_center() {
    let mut low = example(2);
    for _ in 0..128 {
        low.apply_input(Input::EncoderRight);
    }
    assert_eq!(focused(&low.screen(Viewport::KEYLAB)).value, "C6");
    let mut high = example(3);
    for _ in 0..128 {
        high.apply_input(Input::EncoderLeft);
    }
    assert_eq!(focused(&high.screen(Viewport::KEYLAB)).value, "C3");
    let mut pan = example(6);
    for (turns, direction, label) in [
        (100, Input::EncoderLeft, "L100"),
        (100, Input::EncoderRight, "CENTER"),
        (100, Input::EncoderRight, "R100"),
    ] {
        for _ in 0..turns {
            pan.apply_input(direction);
        }
        assert_eq!(focused(&pan.screen(Viewport::KEYLAB)).value, label);
    }
}

#[test]
fn every_keyboard_note_has_a_distinct_cursor_in_mono() {
    let mut split = example(4);
    for _ in 0..64 {
        split.apply_input(Input::EncoderLeft);
    }
    let mut last = None;
    for note in 1..=127 {
        let screen = split.screen(Viewport::KEYLAB);
        assert!(
            matches!(focused(&screen).widget,Widget::KeyRange{cursor,split:true,..} if cursor==note)
        );
        let bytes = screen.artwork().encode(PixelFormat::MonoPages);
        // Compare the keybed and overview only, excluding the text readout.
        let graphic = bytes[4 * 128..6 * 128].to_vec();
        assert_ne!(last.as_ref(), Some(&graphic), "MIDI note {note}");
        last = Some(graphic);
        split.apply_input(Input::EncoderRight);
    }
}

#[test]
fn diagram_layouts_fit_tiny_odd_and_scaled_displays() {
    for example_index in 1..=6 {
        let gallery = example(example_index);
        for (width, height) in [
            (64, 32),
            (95, 42),
            (88, 49),
            (90, 54),
            (96, 55),
            (99, 56),
            (116, 60),
            (128, 64),
            (191, 67),
            (240, 128),
            (320, 240),
            (1024, 512),
        ] {
            let viewport = Viewport::new(width, height).unwrap();
            let screen = gallery.screen(viewport);
            let artwork = screen.artwork();
            for format in [
                PixelFormat::MonoPages,
                PixelFormat::Rgb565Be,
                PixelFormat::Rgb888,
            ] {
                assert_eq!(artwork.encode(format).len(), format.frame_bytes(viewport));
            }
            assert_eq!(
                screen.description(),
                gallery.screen(Viewport::KEYLAB).description()
            );
        }
    }
}
