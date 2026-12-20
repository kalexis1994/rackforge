use super::{Body, PixelFormat, Viewport};
use crate::{
    Input, Menu, MenuCommand, Page, PlayPlugin, PlaySound, tests::test_live_parameter_schema,
};

fn instrument_menu() -> Menu {
    let mut menu = Menu::default();
    menu.set_play_plugins(
        vec![PlayPlugin::new("play.synth", "org.example.synth", "SYNTH")],
        Some("play.synth"),
    );
    assert!(menu.sync_active_plugin(
        "play.synth",
        "org.example.synth",
        "SYNTH",
        vec![
            PlaySound::new("init", "Init", "Factory", "P000"),
            PlaySound::new("bass", "Deep Bass", "Factory", "P001"),
        ],
        Some("init")
    ));
    menu.sync_plugin_parameters(
        test_live_parameter_schema(),
        [(0, 0.5), (1, 1.0), (2, 10.0), (3, 0.0)],
    );
    menu.page = Page::PluginLibrary;
    menu
}

#[test]
fn geometry_changes_rows_and_preserves_focus_and_padding() {
    let mut menu = Menu {
        page: Page::Config,
        ..Menu::default()
    };
    assert_eq!(Viewport::KEYLAB.visible_rows(), 3);
    assert_eq!(PixelFormat::MonoPages.frame_bytes(Viewport::KEYLAB), 1024);
    assert_eq!(Viewport::new(96, 32).unwrap().visible_rows(), 1);
    assert!(Viewport::new(240, 128).unwrap().visible_rows() >= 7);
    for i in 0..7 {
        menu.config_index = i;
        let original = menu.render();
        for (w, h) in [
            (64, 32),
            (65, 33),
            (95, 39),
            (96, 40),
            (127, 55),
            (128, 56),
            (128, 64),
            (160, 80),
            (240, 128),
            (288, 176),
            (317, 211),
            (320, 240),
            (1024, 512),
        ] {
            let viewport = Viewport::new(w, h).unwrap();
            let screen = menu.render_small_for(viewport);
            let Body::List {
                ref rows,
                first,
                selected,
                total,
            } = screen.body
            else {
                panic!("Expected settings")
            };
            assert_eq!(selected, i);
            assert_eq!(rows.len(), total.min(viewport.visible_rows()));
            assert_eq!(rows[i - first].label, crate::CONFIG_ITEMS[i]);
            let pages = screen.artwork().encode(PixelFormat::MonoPages);
            assert_eq!(pages.len(), w * h.div_ceil(8));
            assert!(pages.iter().any(|&b| b != 0));
            if h % 8 != 0 {
                assert!(pages[pages.len() - w..].iter().all(|b| b >> (h % 8) == 0));
            }
        }
        assert_eq!(menu.render(), original);
        assert_eq!(menu.take_command(), None);
    }
    for (w, h) in [
        (63, 32),
        (64, 31),
        (1025, 64),
        (128, 513),
        (usize::MAX, usize::MAX),
    ] {
        assert!(Viewport::new(w, h).is_none());
    }
}

#[test]
fn control_edit_and_undo_reach_the_same_host_instance_across_sizes() {
    let mut menu = instrument_menu();
    for input in [
        Input::Button3,
        Input::EncoderRight,
        Input::EncoderPress,
        Input::Button1,
        Input::EncoderPress,
    ] {
        menu.apply_input(input);
    }
    let initial = menu.render_small();
    assert!(matches!(initial.body, Body::Controls(ref panel) if panel.focused().value == "0.50"));
    menu.apply_input(Input::EncoderRight);
    for (w, h) in [(64, 32), (96, 39), (128, 64), (240, 128), (320, 240)] {
        let screen = menu.render_small_for(Viewport::new(w, h).unwrap());
        assert!(
            matches!(&screen.body,Body::Controls(panel) if panel.focused().name=="Gain" && panel.focused().value=="0.60")
        );
        assert_ne!(
            screen.artwork().encode(PixelFormat::MonoPages),
            vec![0; PixelFormat::MonoPages.frame_bytes(screen.viewport)]
        );
    }
    let expected = |value| {
        Some(MenuCommand::SetPluginParameter {
            instance_id: "play.synth".into(),
            parameter_index: 0,
            value,
        })
    };
    assert_eq!(menu.take_command(), expected(0.6));
    menu.apply_input(Input::Button4);
    assert_eq!(menu.take_command(), expected(0.5));
    assert_eq!(menu.page, Page::PluginParameters);
}

#[test]
fn browsing_a_program_keeps_the_playing_marker_until_confirmation() {
    let mut menu = instrument_menu();
    for input in [
        Input::EncoderRight,
        Input::Button1, // A single bank opens directly on its programs.
        Input::EncoderRight,
    ] {
        menu.apply_input(input);
    }
    let screen = menu.render_small();
    let Body::List { selected, rows, .. } = screen.body else {
        panic!("Expected programs")
    };
    assert_eq!(selected, 1);
    assert!(rows[0].active);
    assert!(!rows[1].active);
    assert_eq!(menu.take_command(), None);
    menu.apply_input(Input::EncoderPress);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SelectSound { id: "bass".into() })
    );
}

#[test]
fn unavailable_pages_keep_the_message_and_loading_blocks_input() {
    let mut menu = instrument_menu();
    menu.page = Page::LiveRacks;
    assert!(matches!(menu.render_small().body, Body::Message { .. }));
    menu.page = Page::PluginLibrary;
    menu.begin_plugin_loading("play.synth");
    assert!(menu.render_small().keys.iter().all(|key| !key.enabled()));
    assert!(matches!(menu.render_small().body, Body::Loading(_)));
    assert!(menu.render_small().description().contains("SYNTH"));
}

#[test]
fn color_is_native_and_mono_uses_semantic_contrast_not_a_threshold() {
    use super::{Role, rackforge_color};
    let artwork = instrument_menu().render_small().artwork();
    let rgb = artwork.encode(PixelFormat::Rgb888);
    let rgb565 = artwork.encode(PixelFormat::Rgb565Be);
    let mono = artwork.encode(PixelFormat::MonoPages);
    assert_eq!((rgb.len(), rgb565.len(), mono.len()), (24576, 16384, 1024));
    assert_eq!(
        mono,
        artwork.encode_with(PixelFormat::MonoPages, |_| [0, 0, 0])
    );
    for role in [
        Role::Brand,
        Role::Focus,
        Role::OnFocus,
        Role::Label,
        Role::Value,
        Role::Cancel,
    ] {
        let index = artwork
            .roles
            .iter()
            .position(|r| *r == role)
            .expect("Expected role");
        let color = rackforge_color(role);
        assert_eq!(&rgb[3 * index..3 * index + 3], &color);
        let [r, g, b] = color.map(u16::from);
        let expected = (r & 248) << 8 | (g & 252) << 3 | b >> 3;
        assert_eq!(&rgb565[2 * index..2 * index + 2], &expected.to_be_bytes());
        let (x, y) = (index % 128, index / 128);
        assert_eq!(
            mono[y / 8 * 128 + x] & (1 << (y % 8)) != 0,
            role != Role::OnFocus
        );
    }
}

#[test]
fn palette_and_size_are_independent_even_for_a_single_visible_row() {
    let mut menu = instrument_menu();
    for input in [
        Input::Button3,
        Input::Button3,
        Input::Button1,
        Input::Button1,
        Input::Button1,
    ] {
        menu.apply_input(input);
    }
    for (w, h) in [(64, 32), (128, 64), (157, 89), (320, 240)] {
        let size = Viewport::new(w, h).unwrap();
        let screen = menu.render_small_for(size);
        let artwork = screen.artwork();
        for format in [
            PixelFormat::Rgb888,
            PixelFormat::Rgb565Be,
            PixelFormat::MonoPages,
        ] {
            assert_eq!(artwork.encode(format).len(), format.frame_bytes(size));
        }
        assert_eq!(screen.description(), "Level  Gain  0.50");
        assert_eq!(menu.take_command(), None);
    }
}

#[test]
fn retained_surface_invalidates_only_the_stages_that_changed() {
    use super::{Change, RetainedSurface};
    let mut menu = Menu::default();
    let mut frame = RetainedSurface::new(menu.render_small(), PixelFormat::Rgb888);
    let pixels = frame.pixels().as_ptr();
    assert_eq!(
        frame.update(menu.render_small(), PixelFormat::Rgb888),
        Change::Unchanged
    );
    assert_eq!(frame.pixels().as_ptr(), pixels);
    assert_eq!(frame.revision(), 1);
    assert_eq!(
        frame.update(menu.render_small(), PixelFormat::MonoPages),
        Change::Reencoded
    );
    assert_eq!(frame.pixels().len(), 1024);
    assert_eq!(frame.revision(), 2);
    menu.apply_input(Input::EncoderRight);
    assert_eq!(
        frame.update(menu.render_small(), PixelFormat::MonoPages),
        Change::Repainted
    );
    assert_eq!(frame.revision(), 3);
    let resized = menu.render_small_for(Viewport::new(96, 32).unwrap());
    assert_eq!(
        frame.update(resized, PixelFormat::MonoPages),
        Change::Repainted
    );
    assert_eq!(frame.pixels().len(), 384);
    assert!(frame.screen().description().contains("PLAY"));
}

#[test]
fn playing_part_matches_the_specific_setlist_entry_even_when_a_song_repeats() {
    let mut menu = Menu::default();
    let mut snapshot = crate::tests::test_performance_snapshot();
    let list = &mut snapshot.library.setlists[0];
    let mut encore = list.entries[0].clone();
    encore.id = rackforge_performance_api::SetlistEntryId::new("entry.encore").unwrap();
    list.entries.push(encore);
    menu.sync_performance_snapshot(snapshot);
    menu.page = Page::LiveSetlistEntries;
    menu.live_performance.active = menu.focused_live_location();
    menu.live_setlist_entry_index = 1;
    let screen = menu.render_small();
    let Body::List { rows, selected, .. } = screen.body else {
        panic!("Expected setlist")
    };
    assert_eq!(selected, 1);
    assert_eq!(rows[1].label, "Opener");
    assert_eq!(rows[1].value, "Intro");
    assert!(rows[0].active);
    assert!(!rows[1].active);
    menu.page = Page::LiveSongParts;
    menu.live_performance.active = menu.focused_live_location();
    let Body::List { rows, .. } = menu.render_small().body else {
        panic!("Expected parts")
    };
    assert!(rows[0].active);
    assert_eq!(rows[0].label, "Intro");
}

#[test]
fn parameter_actions_follow_the_schema_without_consulting_the_legend() {
    use super::SoftKey;
    let mut menu = instrument_menu();
    menu.page = Page::PluginParameters;
    assert_eq!(menu.render_small().keys[0], SoftKey::Edit);
    menu.plugin_parameter_schema.as_mut().unwrap().parameters[0]
        .flags
        .read_only = true;
    assert_eq!(menu.render_small().keys[0], SoftKey::Unavailable);
    menu.apply_input(Input::Button1);
    assert_eq!(menu.page, Page::PluginParameters);
    assert_eq!(menu.take_command(), None);
    menu.plugin_parameter_page_index = 1;
    menu.plugin_parameter_index = 2;
    assert_eq!(menu.render_small().keys[0], SoftKey::Trigger);
    menu.apply_input(Input::Button1);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::TriggerPluginParameter {
            instance_id: "play.synth".into(),
            parameter_index: 3
        })
    );
}

#[test]
fn extra_horizontal_space_reveals_detail_without_changing_navigation() {
    let mut menu = Menu {
        page: Page::Config,
        config_index: 3,
        ..Menu::default()
    };
    for width in [96, 128, 240] {
        let screen = menu.render_small_for(Viewport::new(width, 64).unwrap());
        let Body::List {
            rows,
            first,
            selected,
            ..
        } = screen.body
        else {
            panic!("Expected settings")
        };
        let focused = &rows[selected - first];
        assert_eq!(focused.label, "PLUGINS");
        assert_eq!(
            focused.value,
            if width >= 192 { "Plugin settings" } else { "" }
        );
    }
    menu.page = Page::Audio;
    let Body::List { rows, .. } = menu.render_small().body else {
        panic!("Expected audio settings")
    };
    assert_eq!(rows[0].value, menu.render().line_2.trim());
}
