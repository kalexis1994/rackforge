use super::*;
use crate::{PlayPlugin, PlaySound, small::PixelFormat, tests::test_live_parameter_schema};
use Input::*;

const SPEC: &str = r#"{
 "schema_version":2,"plugin_id":"test",
 "home":{"layout":"dashboard","components":[
    {"type":"indicator","label":"Power","parameter":"enabled"},
    {"type":"indicator","label":"Tone","parameter":"shape"}
 ]},
 "menu":{"layout":"carousel","items":[
    {"target":"programs"},
    {"target":"page:mode","parameter":"shape","label":"Tone"},
    {"target":"page:missing"}
 ]}
}"#;

fn parse(text: &str) -> Result<PluginInterface, String> {
    PluginInterface::parse(text, "test", &PlaySymbol::default())
}

fn instrument() -> Menu {
    let mut menu = Menu::default();
    menu.set_play_plugins(
        vec![PlayPlugin::new("one", "test", "Instrument")],
        Some("one"),
    );
    menu.sync_active_plugin(
        "one",
        "test",
        "Instrument",
        vec![PlaySound::new("init", "Init", "Factory", "")],
        Some("init"),
    );
    menu.sync_plugin_parameters(test_live_parameter_schema(), [(0, 0.5), (1, 1.), (2, 10.)]);
    menu.page = Page::Play;
    menu
}

fn enter(menu: &mut Menu, ui: &PluginInterface, inputs: &[Input]) -> SmallScreen {
    for input in inputs {
        menu.apply_small_input(*input, |id| {
            assert_eq!(id, "one");
            Some(ui)
        });
    }
    menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(ui))
}

#[test]
fn dashboard_shortcuts_preserve_the_entry_point_and_live_instance() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    let home = enter(&mut menu, &ui, &[EncoderPress]);
    assert!(matches!(home.body, Body::PluginHome(_)));
    assert_eq!(home.keys[0], SoftKey::Menu);
    assert!(home.description().contains("Power ON"));
    menu.sync_instance_parameter("two", 1, 0.);
    assert_eq!(home, enter(&mut menu, &ui, &[]));
    menu.sync_instance_parameter("one", 1, 0.);
    assert!(
        enter(&mut menu, &ui, &[])
            .description()
            .contains("Power OFF")
    );
    let tone = enter(&mut menu, &ui, &[Button3]);
    assert_eq!(tone.title, "Tone");
    let shortcut = enter(&mut menu, &ui, &[EncoderPress]);
    assert!(shortcut.description().contains("Shape"));
    assert_eq!(menu.plugin_parameter_index, 1);
    assert_eq!(tone, enter(&mut menu, &ui, &[Button4]));
    enter(&mut menu, &ui, &[Button4]);
    assert_eq!(menu.page, Page::Play);
    assert_eq!(enter(&mut menu, &ui, &[Button1]).title, "Power");
    assert_eq!(menu.take_command(), None);
}

#[test]
fn partial_carousel_appends_host_entries_and_returns_to_the_selected_item() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    let home = enter(&mut menu, &ui, &[Button1]);
    let first = enter(&mut menu, &ui, &[Button1]);
    assert!(first.description().contains("1 of 4  PROGRAMS"));
    let shortcut = enter(&mut menu, &ui, &[EncoderRight]);
    assert!(shortcut.description().contains("2 of 4  Tone"));
    enter(&mut menu, &ui, &[EncoderPress]);
    assert_eq!(menu.page, Page::PluginParameters);
    assert_eq!(menu.plugin_parameter_index, 1);
    assert_eq!(shortcut, enter(&mut menu, &ui, &[Button4]));
    enter(&mut menu, &ui, &[Button3, Button1]);
    assert_eq!(menu.page, Page::PluginPresets);
    enter(&mut menu, &ui, &[Button4, Button3, EncoderPress]);
    assert_eq!(menu.page, Page::PluginParameterPages);
    assert_eq!(first, enter(&mut menu, &ui, &[Button4, Button3]));
    enter(&mut menu, &ui, &[EncoderPress]);
    assert_eq!(menu.page, Page::PluginPlay);
    assert_eq!(home, enter(&mut menu, &ui, &[Button4, Button4]));
}

#[test]
fn generic_menu_and_older_schemas_need_no_home() {
    let mut menu = instrument();
    menu.apply_small_input(Button1, |_| None);
    let generic = menu.render_small();
    assert!(matches!(&generic.body,Body::Play(c) if c.total==3));
    assert_eq!(generic.keys, SoftKey::BROWSE);
    menu.apply_small_input(Button4, |_| None);
    assert_eq!(menu.page, Page::Play);
    let v1 = parse(r#"{"schema_version":1,"plugin_id":"test","pages":[{"page":"level","title":"Level","layout":"bank"}]}"#).unwrap();
    assert_eq!(generic, enter(&mut menu, &v1, &[Button1]));
    let missing = parse(&SPEC.replace("enabled", "unknown")).unwrap();
    assert!(matches!(
        enter(&mut menu, &missing, &[]).body,
        Body::Play(_)
    ));
    menu.plugin_parameter_schema = None;
    assert!(matches!(enter(&mut menu,&missing,&[]).body,Body::Play(c) if c.total==2));
    menu.plugin_play_context = PluginPlayContext::RackSlot;
    assert!(matches!(
        enter(&mut menu, &missing, &[]).body,
        Body::List { .. }
    ));
}

#[test]
fn loading_and_invalid_declarations_cannot_dispatch_shortcuts() {
    for invalid in [
        SPEC.replace("programs", "external"),
        SPEC.replace("page:missing", "programs"),
        SPEC.replace("dashboard", "script"),
        SPEC.replace("schema_version\":2", "schema_version\":1"),
        SPEC.replace("enabled", "shape"),
    ] {
        assert!(parse(&invalid).is_err());
    }
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    menu.page = Page::PluginLibrary;
    menu.begin_plugin_loading("one");
    let frame = enter(&mut menu, &ui, &[EncoderRight, EncoderPress, Button1]);
    assert!(matches!(frame.body, Body::Loading(_)));
    assert_eq!(menu.take_command(), None);
}

#[test]
fn plugin_views_fit_small_odd_and_scaled_displays() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    for input in [Button1, Button3, Button1, Button3, Button3, Button3] {
        enter(&mut menu, &ui, &[input]);
        for (w, h) in [
            (64, 32),
            (96, 40),
            (98, 55),
            (98, 56),
            (127, 63),
            (128, 64),
            (240, 128),
            (288, 176),
            (1024, 512),
        ] {
            let viewport = Viewport::new(w, h).unwrap();
            let screen = menu.render_small_with_interface(viewport, |_| Some(&ui));
            for format in [PixelFormat::MonoPages, PixelFormat::Rgb888] {
                assert_eq!(
                    screen.artwork().encode(format).len(),
                    format.frame_bytes(viewport)
                );
            }
        }
    }
}
