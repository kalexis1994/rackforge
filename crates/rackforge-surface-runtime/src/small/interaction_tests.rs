use super::{
    Body, ControlFeedback, PixelFormat, Position, Role, Section, SoftKey, Viewport, font,
    gallery::example,
};
use crate::{Input, Menu, Page};
use rackforge_session_api::{MasterPan, RackForgeParameterValue};

#[test]
fn all_name_editors_keep_the_menu_cursor_and_cancel_the_draft() {
    for page in [
        Page::ConfigRackName,
        Page::ConfigSongName,
        Page::ConfigSetlistName,
        Page::ConfigRackSlotName,
        Page::ConfigSongPartName,
        Page::PluginName,
    ] {
        let mut menu = Menu {
            page,
            ..Menu::default()
        };
        let original = menu.render_small();
        assert_eq!(original.keys[0], SoftKey::Edit);
        assert!(!original.keys[1].enabled());
        menu.apply_input(Input::EncoderPress);
        menu.apply_input(Input::EncoderRight);
        let screen = menu.render_small();
        let Body::Text(field) = &screen.body else {
            panic!("Expected name editor")
        };
        assert!(field.cursor.is_some());
        assert_eq!(screen.keys[3], SoftKey::Undo);
        menu.apply_input(Input::Button4);
        assert_eq!(menu.render_small(), original);
    }
}

#[test]
fn gallery_text_handles_holds_and_reaches_the_field_limit() {
    let mut gallery = example("Text");
    for _ in 0..26 {
        gallery.apply_input(Input::Button3Long);
    }
    let screen = gallery.screen(Viewport::KEYLAB);
    assert!(screen.description().contains("24 of 24"));
    gallery.apply_input(Input::Button2Long);
    gallery.apply_input(Input::EncoderRight);
    gallery.apply_input(Input::Button1Long);
    let screen = gallery.screen(Viewport::KEYLAB);
    assert!(screen.description().contains("23 of 24  length 23"));
    gallery.apply_input(Input::EncoderPress);
    assert_eq!(gallery.screen(Viewport::KEYLAB).section, Section::Gallery);
}

#[test]
fn password_pixels_only_depend_on_the_current_glyph_and_mask_on_idle() {
    let mut first = example("Password");
    let mut second = example("Password");
    first.apply_input(Input::EncoderRight);
    for gallery in [&mut first, &mut second] {
        gallery.apply_input(Input::Button3Long);
    }
    let mut upper = first.screen(Viewport::KEYLAB);
    assert_eq!(upper, second.screen(Viewport::KEYLAB));
    for _ in 0..32 {
        first.apply_input(Input::EncoderRight);
    }
    let mut lower = first.screen(Viewport::KEYLAB);
    assert_ne!(upper.artwork().roles, lower.artwork().roles);
    assert_eq!(upper.description(), lower.description());
    assert_eq!(format!("{upper:?}"), format!("{lower:?}"));
    upper.mask_password_cursor();
    lower.mask_password_cursor();
    assert_eq!(upper, lower);
    assert_eq!(upper.artwork().roles, lower.artwork().roles);
    for input in [Input::Button4, Input::EncoderPress] {
        first.apply_input(input);
        assert_eq!(first.screen(Viewport::KEYLAB).section, Section::Gallery);
        first.apply_input(Input::EncoderPress);
        assert_eq!(
            first.screen(Viewport::KEYLAB),
            example("Password").screen(Viewport::KEYLAB)
        );
    }
}

#[test]
fn every_printable_ascii_character_has_a_distinct_shape() {
    let mut shapes = std::collections::HashSet::new();
    for glyph in b' '..=b'~' {
        assert!(
            shapes.insert(font::columns(glyph)),
            "duplicate glyph {}",
            char::from(glyph)
        );
    }
}

#[test]
fn pickup_stays_at_the_target_until_the_fader_reaches_it() {
    let mut gallery = example("Pickup");
    for i in 0..=10 {
        let screen = gallery.screen(Viewport::KEYLAB);
        let feedback = screen.feedback.unwrap();
        assert_eq!(feedback.position.at(100), 20 + 5 * i);
        assert_eq!(
            feedback.pickup.map(|(target, _)| target.at(100)),
            (i < 9).then_some(65)
        );
        gallery.apply_input(Input::EncoderRight);
    }
    gallery.apply_input(Input::Button4);
    assert!(gallery.screen(Viewport::KEYLAB).feedback.is_none());
}

#[test]
fn feedback_only_changes_the_header_across_display_breakpoints() {
    let gallery = example("Password");
    for (w, h) in [
        (64, 32),
        (65, 39),
        (92, 40),
        (96, 55),
        (104, 56),
        (118, 61),
        (128, 64),
        (160, 80),
        (192, 100),
        (240, 128),
        (320, 240),
        (1024, 512),
    ] {
        let viewport = Viewport::new(w, h).unwrap();
        let mut screen = gallery.screen(viewport);
        let original = screen.artwork();
        let grid = viewport.layout();
        let end = w * grid.top * grid.scale;
        let mut feedback =
            ControlFeedback::master(RackForgeParameterValue::MasterPan(MasterPan::CENTER));
        assert_eq!(feedback.position.at(100), 50);
        feedback.fn_layer = true;
        for fraction in [0.0, 1.0] {
            feedback.pickup = Some((Position::from_fraction(fraction), "R 100%".into()));
            screen.feedback = Some(feedback.clone());
            let art = screen.artwork();
            assert_eq!(art.roles[end..], original.roles[end..]);
            assert!(art.roles[..end].contains(&Role::Value));
            assert_ne!(
                art.encode(PixelFormat::MonoPages),
                original.encode(PixelFormat::MonoPages)
            );
        }
    }
}
