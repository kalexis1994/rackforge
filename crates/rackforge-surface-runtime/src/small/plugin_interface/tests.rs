use super::*;
use crate::{
    Input, Menu, MenuCommand, Page, PlayPlugin, PlaySound,
    small::{Body, PixelFormat, Viewport},
    tests::test_live_parameter_schema,
};

const SPEC: &str = r#"{"schema_version":1,"plugin_id":"org.example.test","pages":[
{"page":"level","title":"Sound","layout":"portrait","controls":[
{"parameter":"gain","label":"Body","widget":"knob","format":"percent",
"frames":["<svg viewBox='0 0 10 10'><path d='M0 0H10V10Z'/></svg>","<svg viewBox='0 0 10 10'><path d='M0 0V10H10Z'/></svg>"]}
]}]}"#;

fn parse(text: &str) -> Result<PluginInterface, String> {
    PluginInterface::parse(text, "org.example.test", &PlaySymbol::default())
}

fn instrument() -> Menu {
    let mut menu = Menu::default();
    menu.set_play_plugins(
        vec![PlayPlugin::new("play.piano", "org.example.test", "Piano")],
        Some("play.piano"),
    );
    menu.sync_active_plugin(
        "play.piano",
        "org.example.test",
        "Piano",
        vec![PlaySound::new("init", "Concert", "Factory", "")],
        Some("init"),
    );
    menu.sync_plugin_parameters(
        test_live_parameter_schema(),
        [(0, 0.5), (1, 1.), (2, 10.), (3, 0.)],
    );
    menu.page = Page::PluginParameterPages;
    menu
}

#[test]
fn rejects_unknown_commands_mismatched_identity_duplicates_and_invalid_art() {
    for invalid in [
        SPEC.replace("org.example.test", "other"),
        SPEC.replace("version\":1", "version\":2"),
        SPEC.replace("\"layout\"", "\"command\":\"delete\",\"layout\""),
        SPEC.replace("portrait", "webview"),
        SPEC.replace("<path", "<script"),
        SPEC.replace("\"controls\":[", "\"controls\":[{\"parameter\":\"gain\"},"),
        SPEC.replace("\"label\"", "\"decimals\":7,\"label\""),
        " ".repeat(MAX_INTERFACE_BYTES + 1),
    ] {
        assert!(parse(&invalid).is_err());
    }
}

#[test]
fn projection_keeps_the_hosts_edit_target_and_little_screen() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    let render = |menu: &Menu| {
        menu.render_small_with_interface(Viewport::KEYLAB, |target| {
            assert_eq!(target, "play.piano");
            Some(&ui)
        })
    };
    let pages = render(&menu);
    assert_eq!(pages.title, "PAGES");
    assert!(pages.description().contains("Sound"));
    assert_ne!(
        pages.artwork().encode(PixelFormat::MonoPages),
        menu.render_small().artwork().encode(PixelFormat::MonoPages)
    );
    menu.apply_input(Input::EncoderPress);
    let original = menu.render();
    let screen = render(&menu);
    let Body::Controls(panel) = screen.body else {
        panic!()
    };
    assert!(panel.portrait.is_some());
    assert_eq!(panel.focused().name, "Body");
    assert_eq!(panel.focused().value, "50%");
    assert!(matches!(panel.focused().widget, Widget::Knob { .. }));
    assert_eq!(menu.render(), original);
    assert_eq!(menu.render_small().title, "Level");
    menu.apply_input(Input::EncoderPress);
    menu.apply_input(Input::EncoderRight);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SetPluginParameter {
            instance_id: "play.piano".into(),
            parameter_index: 0,
            value: 0.6
        })
    );
    menu.complete_plugin_parameter_set(0, 0.6);
    assert!(render(&menu).description().contains("60%"));
    menu.apply_input(Input::Button4);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SetPluginParameter {
            instance_id: "play.piano".into(),
            parameter_index: 0,
            value: 0.5
        })
    );
}

#[test]
fn fallback_is_local_to_each_page_and_instance() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    menu.page = Page::PluginParameters;
    menu.plugin_parameter_page_index = 1;
    assert_eq!(
        menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui)),
        menu.render_small()
    );
    menu.plugin_parameter_page_index = 0;
    menu.parameter_target = Some("effect.reverb".into());
    let frame = menu.render_small_with_interface(Viewport::KEYLAB, |target| {
        assert_eq!(target, "effect.reverb");
        None
    });
    assert_eq!(frame, menu.render_small());
}

#[test]
fn portrait_tracks_the_value_at_every_breakpoint_and_bank_keeps_host_navigation() {
    let ui = parse(SPEC).unwrap();
    let bank = parse(&SPEC.replace("portrait", "bank")).unwrap();
    let mut menu = instrument();
    menu.page = Page::PluginParameters;
    for (w, h) in [
        (64, 32),
        (96, 40),
        (98, 56),
        (127, 63),
        (128, 64),
        (160, 80),
        (240, 128),
        (288, 176),
        (1024, 512),
    ] {
        let vp = Viewport::new(w, h).unwrap();
        let view = |m: &Menu| m.render_small_with_interface(vp, |_| Some(&ui));
        menu.complete_plugin_parameter_set(0, 0.);
        let low = view(&menu);
        menu.complete_plugin_parameter_set(0, 1.);
        let high = view(&menu);
        for format in [
            PixelFormat::MonoPages,
            PixelFormat::Rgb565Be,
            PixelFormat::Rgb888,
        ] {
            let before = low.artwork().encode(format);
            let after = high.artwork().encode(format);
            assert_ne!(before, after);
            assert_eq!(before.len(), format.frame_bytes(vp));
        }
        let (Body::Controls(a), Body::Controls(b)) = (low.body, high.body) else {
            panic!()
        };
        assert_ne!(a.portrait, b.portrait);
        let bank_frame = menu.render_small_with_interface(vp, |_| Some(&bank));
        assert_eq!(bank_frame.keys, menu.render_small_for(vp).keys);
        let Body::Controls(panel) = bank_frame.body else {
            panic!()
        };
        assert!(panel.portrait.is_none());
        assert_eq!(panel.focused().name, "Body");
    }
}
