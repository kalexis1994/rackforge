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

#[test]
fn restored_play_opens_the_instrument_before_browsing_programs() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    menu.sync_active_mode(crate::ActiveMode::Play);
    menu.show_small_active_mode();
    assert!(matches!(
        enter(&mut menu, &ui, &[]).body,
        Body::PluginHome(_)
    ));
    assert!(matches!(menu.render_small().body, Body::Play(_)));
    menu.open_small_programs();
    assert_eq!(
        menu.render_small().section,
        crate::small::Section::ProgramBrowser
    );
    menu.open_small_programs();
    assert!(matches!(
        enter(&mut menu, &ui, &[]).body,
        Body::PluginHome(_)
    ));
    assert_eq!(menu.plugin_active_sound_id.as_deref(), Some("init"));
    assert_eq!(menu.take_command(), None);
}

#[test]
fn startup_without_an_instrument_keeps_the_mode_entry_point() {
    use crate::ActiveMode;
    for (mode, page) in [
        (ActiveMode::Idle, Page::Home),
        (ActiveMode::Live, Page::Live),
        (ActiveMode::Play, Page::Play),
    ] {
        let mut menu = Menu::default();
        menu.sync_active_mode(mode);
        menu.show_small_active_mode();
        assert_eq!(menu.page, page);
    }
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
#[ignore = "requires the installed drawbar instrument metadata"]
fn inspect_drawbar_dashboard() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::path::PathBuf::from(std::env::var("RF_ORGAN_PACKAGE")?).join("metadata");
    let id = "org.rackforge.organ";
    let ui = PluginInterface::parse(
        &std::fs::read_to_string(path.join("small.json"))?,
        id,
        &PlaySymbol::default(),
    )?;
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path.join("parameters.json"))?)?;
    let mut menu = Menu::default();
    menu.set_play_plugins(vec![PlayPlugin::new("one", id, "RF-Organ")], Some("one"));
    menu.sync_active_plugin("one", id, "RF-Organ", vec![], None);
    let defaults = json["parameters"].as_array().unwrap().iter().map(|p| {
        let value = &p["kind"]["default"];
        (
            p["index"].as_u64().unwrap() as u32,
            value.as_f64().unwrap_or(if value.as_bool() == Some(true) {
                1.
            } else {
                0.
            }),
        )
    });
    menu.sync_plugin_parameters(serde_json::from_value(json.clone())?, defaults);
    menu.page = Page::Play;
    let preset = enter(&mut menu, &ui, &[EncoderPress]);
    let Body::PluginHome(home) = &preset.body else {
        panic!("{}", preset.description())
    };
    assert_eq!(home.panel.as_ref().unwrap().count, 5);
    assert_eq!(home.tiles.len(), 4);
    assert_eq!(home.tiles[0].drawbars.as_ref().unwrap().stops.len(), 9);
    assert_eq!(home.tiles[1].value, "Preset");
    enter(&mut menu, &ui, &[EncoderPress]);
    assert_eq!(menu.page, Page::PluginParameters);
    enter(&mut menu, &ui, &[Button4, EncoderRight, EncoderPress]);
    assert_eq!(menu.page, Page::PluginParameterValue);
    assert_eq!(menu.take_command(), None);
    assert_eq!(enter(&mut menu, &ui, &[Button4, EncoderLeft]), preset);
    for (title, parameter) in [
        ("Percussion", 20),
        ("Vibrato", 19),
        ("Rotary", 16),
        ("Console", 13),
    ] {
        let screen = enter(&mut menu, &ui, &[Button3]);
        assert_eq!(screen.title, title);
        enter(&mut menu, &ui, &[EncoderPress]);
        assert_eq!(menu.page, Page::PluginParameterValue);
        assert_eq!(
            menu.current_plugin_parameters()[menu.plugin_parameter_index].index,
            parameter
        );
        assert_eq!(screen, enter(&mut menu, &ui, &[Button4]));
    }
    assert_eq!(enter(&mut menu, &ui, &[Button3]), preset);
    menu.sync_instance_parameter("one", 101, 1.);
    let live = enter(&mut menu, &ui, &[]);
    assert!(live.description().contains("Live"));
    assert_ne!(
        preset.artwork().encode(PixelFormat::MonoPages),
        live.artwork().encode(PixelFormat::MonoPages)
    );
    for (w, h) in [(128, 64), (240, 128), (480, 272)] {
        let screen = menu.render_small_with_interface(Viewport::new(w, h).unwrap(), |_| Some(&ui));
        assert_eq!(
            screen.artwork().encode(PixelFormat::MonoPages).len(),
            w * h / 8
        );
    }
    Ok(())
}

#[test]
fn program_knobs_follow_the_live_instance_and_preserve_the_edit_target() {
    let spec = r#"{"schema_version":2,"plugin_id":"test",
      "home":{"layout":"dashboard","components":[{"type":"program"},
        {"type":"knob","parameter":"gain","label":"Volume"}]}}"#;
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    let before = enter(&mut menu, &ui, &[EncoderPress]);
    menu.sync_instance_parameter("one", 0, 0.9);
    let after = enter(&mut menu, &ui, &[]);
    let Body::PluginHome(home) = &after.body else {
        panic!("missing knob dashboard")
    };
    assert_eq!(home.knobs[0].position.at(100), 90);
    assert_ne!(
        before.artwork().encode(PixelFormat::MonoPages),
        after.artwork().encode(PixelFormat::MonoPages)
    );
    let focused = enter(&mut menu, &ui, &[Button3]);
    assert_eq!(focused.title, "Volume");
    let editor = enter(&mut menu, &ui, &[EncoderPress]);
    assert!(editor.description().contains("Gain"));
    assert_eq!(menu.page, Page::PluginParameterValue);
    assert_eq!(menu.take_command(), None);
    enter(&mut menu, &ui, &[EncoderLeft]);
    assert_eq!(
        menu.take_command(),
        Some(crate::MenuCommand::SetPluginParameter {
            instance_id: "one".into(),
            parameter_index: 0,
            value: 0.8,
        })
    );
    assert_eq!(focused, enter(&mut menu, &ui, &[Button4]));
    enter(&mut menu, &ui, &[EncoderPress, EncoderLeft, EncoderPress]);
    assert_eq!(menu.page, Page::PluginLibrary);
    assert_eq!(enter(&mut menu, &ui, &[]).title, "Volume");
    assert_eq!(menu.plugin_parameter_values[&0], 0.8);
    check_plugin_views(
        spec,
        &[EncoderPress, Button3, EncoderPress, Button4, Button1],
    );
    for id in ["enabled", "shape", "missing"] {
        let invalid = parse(&spec.replace("gain", id)).unwrap();
        assert!(matches!(
            enter(&mut instrument(), &invalid, &[EncoderPress]).body,
            Body::Play(_)
        ));
    }
}

#[test]
fn live_panel_choices_filter_knobs_and_keep_shortcuts_on_the_same_target() {
    let source = r#"{
      "schema_version":2, "plugin_id":"test",
      "home":{"layout":"dashboard","components":[
        {"type":"program"},
        {"type":"knob","label":"Level","parameter":"gain","when":{"parameter":"shape","value":10}}
      ]},
      "menu":{"layout":"carousel","items":[
        {"target":"programs"},
        {"target":"page:level","parameter":"gain","label":"Level","when":{"parameter":"shape","value":10}},
        {"target":"page:mode","parameter":"shape","label":"Panel"}
      ]}
    }"#;
    let ui = parse(source).unwrap();
    let mut menu = instrument();
    assert_eq!(
        enter(&mut menu, &ui, &[EncoderPress, Button3]).title,
        "Level"
    );
    menu.sync_instance_parameter("one", 2, 20.);
    let single = enter(&mut menu, &ui, &[]);
    assert_eq!(single.title, "Program");
    assert!(!single.keys[1].enabled());
    assert!(!single.description().contains("Level"));
    menu.sync_instance_parameter("one", 2, 10.);
    assert_eq!(enter(&mut menu, &ui, &[]).title, "Level");
    let panel = enter(&mut menu, &ui, &[Button1, Button3, Button3]);
    assert!(matches!(panel.body,Body::Play(c) if c.label=="Panel" && c.selected==2 && c.total==5));
    menu.sync_instance_parameter("one", 2, 20.);
    let compact = enter(&mut menu, &ui, &[]);
    assert!(
        matches!(compact.body,Body::Play(c) if c.label=="Panel" && c.selected==1 && c.total==4)
    );
    assert!(
        enter(&mut menu, &ui, &[EncoderPress])
            .description()
            .contains("Shape")
    );
    assert!(
        parse(&source.replace(
            r#""target":"programs""#,
            r#""target":"programs","when":{"parameter":"shape","value":10}"#
        ))
        .is_err()
    );
    let incompatible = parse(&source.replace(r#""value":10"#, r#""value":1"#)).unwrap();
    assert!(
        matches!(enter(&mut instrument(),&incompatible,&[EncoderPress]).body,Body::Play(c) if c.total==4)
    );
}

#[test]
fn knob_banks_require_a_plain_program_and_up_to_three_distinct_knobs() {
    let spec = |count: usize| {
        let mut components = vec![serde_json::json!({"type":"program"})];
        components.extend((0..count).map(
            |i| serde_json::json!({"type":"knob","parameter":format!("p{i}"),"label":"Level"}),
        ));
        serde_json::json!({"schema_version":2,"plugin_id":"test","home":{"layout":"dashboard","components":components}}).to_string()
    };
    assert!(parse(&spec(3)).is_ok());
    assert!(parse(&spec(4)).is_err());
    assert!(parse(&spec(2).replace("p1", "p0")).is_err());
    assert!(parse(&spec(2).replacen("knob", "indicator", 1)).is_err());
    assert!(parse(&spec(1).replace("program", "knob")).is_err());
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

const PROGRAMS: &str = r#"{
 "schema_version":2,"plugin_id":"test",
 "home":{"layout":"dashboard","components":[
    {"type":"program"}, {"type":"indicator","label":"Power","parameter":"enabled"}
 ]},
 "programs":{"layout":"vertical","items":[
    {"program":"init","illustration":"<svg viewBox='0 0 16 16'><path d='M2 2H14V14H2Z'/></svg>"}
 ]}
}"#;

#[test]
fn live_rows_keep_their_order_and_fall_back_together() {
    let mut spec: serde_json::Value = serde_json::from_str(PROGRAMS).unwrap();
    spec["home"]["components"][0]["illustration_rows"] = serde_json::json!([
        {"parameter":"shape","enabled_by":"enabled"}, {"parameter":"gain"}
    ]);
    let frames = serde_json::json!([
        "<svg viewBox='0 0 24 8'><path d='M0 0H12V8H0Z'/></svg>",
        "<svg viewBox='0 0 24 8'><path d='M12 0H24V8H12Z'/></svg>"
    ]);
    spec["pages"] = serde_json::json!([
        {"page":"mode","title":"Mode","layout":"portrait","controls":[{"parameter":"shape","frames":frames}]},
        {"page":"level","title":"Level","layout":"portrait","controls":[{"parameter":"gain","frames":frames}]}
    ]);
    let ui = parse(&spec.to_string()).unwrap();
    let mut menu = instrument();
    let render = |menu: &Menu, w, h| {
        menu.render_small_with_interface(Viewport::new(w, h).unwrap(), |_| Some(&ui))
            .artwork()
            .encode(PixelFormat::MonoPages)
    };
    enter(&mut menu, &ui, &[EncoderPress]);
    let initial = render(&menu, 128, 64);
    menu.sync_instance_parameter("one", 2, 20.);
    let changed = render(&menu, 128, 64);
    assert_ne!(initial, changed);
    menu.sync_instance_parameter("one", 1, 0.);
    let muted = render(&menu, 128, 64);
    assert_ne!(changed, muted);
    menu.sync_instance_parameter("one", 2, 10.);
    assert_eq!(muted, render(&menu, 128, 64));
    let rows = menu.plugin_dashboard(&ui).unwrap().illustration_rows;
    assert!(matches!(&rows[..], [None, Some(_)]));
    for (width, height) in [(64, 32), (64, 512), (96, 40), (128, 64), (240, 128)] {
        render(&menu, width, height);
    }
    spec["home"]["components"][0]["illustration_rows"][0]["enabled_by"] = "gain".into();
    let invalid = parse(&spec.to_string()).unwrap();
    assert!(
        menu.plugin_dashboard(&invalid)
            .unwrap()
            .illustration_rows
            .is_empty()
    );
    spec["home"]["components"][0]["illustration_parameter"] = "shape".into();
    assert!(parse(&spec.to_string()).is_err());
    spec["home"]["components"][0]["illustration_parameter"] = serde_json::Value::Null;
    spec["home"]["components"][0]["illustration_rows"][0]["parameter"] = "gain".into();
    assert!(parse(&spec.to_string()).is_err());
}

#[test]
fn switch_banks_follow_page_order_and_open_the_first_boolean() {
    let mut spec: serde_json::Value = serde_json::from_str(PROGRAMS).unwrap();
    spec["home"]["components"][1] =
        serde_json::json!({"type":"switch_bank","page":"mode","label":"Ops"});
    let ui = parse(&spec.to_string()).unwrap();
    let mut menu = instrument();
    assert!(menu.plugin_dashboard(&ui).is_none());
    for count in [1, 2, 6, 8, 9] {
        let mut schema = test_live_parameter_schema();
        let switch = schema.parameters[1].clone();
        schema.parameters.truncate(1);
        for index in (1..=count).rev() {
            let mut parameter = switch.clone();
            parameter.index = index;
            parameter.order = index as _;
            parameter.id = format!("switch{index}");
            parameter.name = format!("Switch {index}");
            schema.parameters.push(parameter);
        }
        menu.sync_plugin_parameters(schema, (1..=count).map(|index| (index, 1.)));
        if !(2..=8).contains(&count) {
            assert!(menu.plugin_dashboard(&ui).is_none());
            continue;
        }
        let initial = enter(&mut menu, &ui, &[EncoderPress, Button3]);
        assert_eq!(initial.title, "Ops");
        menu.sync_instance_parameter("one", 2, 0.);
        let changed = enter(&mut menu, &ui, &[]);
        assert!(changed.description().contains("Ops 1-"));
        assert_ne!(
            initial.artwork().encode(PixelFormat::MonoPages),
            changed.artwork().encode(PixelFormat::MonoPages)
        );
        for (w, h) in [(64, 32), (98, 56), (128, 64), (240, 128)] {
            let view = Viewport::new(w, h).unwrap();
            menu.render_small_with_interface(view, |_| Some(&ui))
                .artwork();
        }
        assert!(
            enter(&mut menu, &ui, &[EncoderPress])
                .description()
                .contains("Switch 1")
        );
        menu = instrument();
    }
    let components = spec["home"]["components"].as_array_mut().unwrap();
    components.push(components[1].clone());
    assert!(parse(&spec.to_string()).is_err());
}

#[test]
fn home_follows_live_choice_order_without_changing_program_art() {
    let mut spec: serde_json::Value = serde_json::from_str(PROGRAMS).unwrap();
    spec["home"]["components"][0]["illustration_parameter"] = "shape".into();
    spec["pages"] = serde_json::json!([{
        "page":"mode", "title":"Mode", "layout":"portrait",
        "controls":[{"parameter":"shape","frames":[
            "<svg viewBox='0 0 16 16'><path d='M0 0H8V16H0Z'/></svg>",
            "<svg viewBox='0 0 16 16'><path d='M8 0H16V16H8Z'/></svg>"
        ]}]
    }]);
    let ui = parse(&spec.to_string()).unwrap();
    let mut menu = instrument();
    let home_art = |menu: &Menu, ui: &PluginInterface| menu.plugin_dashboard(ui).unwrap().symbol;
    let first = home_art(&menu, &ui);
    assert_ne!(first, ui.program_symbol("init"));
    menu.sync_instance_parameter("one", 2, 20.);
    let second = home_art(&menu, &ui);
    assert_ne!(first, second);
    let browser = enter(&mut menu, &ui, &[EncoderPress, EncoderPress]);
    assert!(
        matches!(browser.body, Body::Program(card) if card.symbol == ui.program_symbol("init"))
    );
    spec["home"]["components"][0]["illustration_parameter"] = "missing".into();
    let fallback = parse(&spec.to_string()).unwrap();
    assert_eq!(home_art(&menu, &fallback), fallback.program_symbol("init"));
    spec["home"]["components"][0]["illustration_parameter"] = "".into();
    assert!(parse(&spec.to_string()).is_err());
}

#[test]
fn program_shortcut_focuses_active_sound_and_preserves_home_and_cancel_origin() {
    let ui = parse(SPEC).unwrap();
    let mut menu = instrument();
    menu.plugin_sounds
        .insert(0, PlaySound::new("new", "New", "Factory", ""));
    let home = enter(&mut menu, &ui, &[EncoderPress, EncoderRight]);
    menu.open_small_programs();
    assert_eq!(menu.page, Page::PluginPlay);
    assert_eq!(menu.plugin_play_index, 1);
    assert_eq!(home, enter(&mut menu, &ui, &[EncoderLeft, Button4]));
    assert_eq!(menu.take_command(), None);
    enter(&mut menu, &ui, &[EncoderPress]);
    assert_eq!(menu.page, Page::PluginParameterValue);
    menu.open_small_programs();
    menu.open_small_programs();
    assert_eq!(menu.page, Page::PluginParameterValue);
    menu.open_small_programs();
    assert_eq!(home, enter(&mut menu, &ui, &[EncoderLeft, EncoderPress]));
    assert_eq!(
        menu.take_command(),
        Some(crate::MenuCommand::SelectSound { id: "new".into() })
    );
}

#[test]
fn shortcut_works_without_a_dashboard_and_leaves_other_contexts_alone() {
    let mut menu = instrument();
    for origin in [Page::Home, Page::Play, Page::System] {
        menu.page = origin;
        menu.open_small_programs();
        assert_eq!(
            menu.render_small().section,
            crate::small::Section::ProgramBrowser
        );
        menu.open_small_programs();
        assert_eq!(menu.page, origin);
    }
    menu.page = Page::Play;
    menu.apply_small_input(Button1, |_| None);
    menu.plugin_sounds
        .push(PlaySound::new("other", "Other", "Other", ""));
    menu.open_small_programs();
    assert_eq!(menu.page, Page::PluginPlay);
    menu.apply_small_input(Button4, |_| None);
    assert_eq!(menu.page, Page::PluginPrograms);
    menu.apply_small_input(Button4, |_| None);
    assert_eq!(menu.page, Page::PluginLibrary);
    menu.plugin_play_context = PluginPlayContext::RackSlot;
    menu.open_small_programs();
    assert_eq!(menu.page, Page::PluginLibrary);
}

#[test]
fn instrument_sections_separate_page_turns_from_control_focus() {
    let ui=parse(r#"{"schema_version":2,"plugin_id":"test","home":{"layout":"instrument","sections":[
        {"title":"Wave","diagram":"modulation","controls":[{"parameter":"enabled","label":"On"},{"parameter":"shape","label":"Sh"}]},
        {"title":"FX","diagram":"stereo","controls":[{"parameter":"shape","label":"Ch"}]}
    ]}}"#).unwrap();
    let mut menu = instrument();
    let first = enter(&mut menu, &ui, &[EncoderPress]);
    assert_eq!(first.title, "Wave");
    let focused = enter(&mut menu, &ui, &[EncoderRight]);
    assert_eq!(focused.title, "Wave");
    menu.sync_instance_parameter("one", 1, 0.);
    let updated = enter(&mut menu, &ui, &[]);
    assert_ne!(
        focused.artwork().encode(PixelFormat::MonoPages),
        updated.artwork().encode(PixelFormat::MonoPages)
    );
    menu.sync_instance_parameter("one", 1, 1.);
    assert_ne!(focused, first);
    assert_eq!(enter(&mut menu, &ui, &[Button3]).title, "FX");
    enter(&mut menu, &ui, &[EncoderPress]);
    assert_eq!(menu.page, Page::PluginParameterValue);
    assert_eq!(enter(&mut menu, &ui, &[Button4]).title, "FX");
    assert_eq!(enter(&mut menu, &ui, &[Button2]), first);
}

#[test]
fn switching_variant_keeps_the_selector_focused_and_hides_inactive_pages() {
    let ui = parse(r#"{"schema_version":2,"plugin_id":"test","home":{"layout":"instrument","sections":[
        {"title":"Soft","diagram":"analog","when":{"parameter":"shape","value":10},
         "controls":[{"parameter":"gain","label":"Vol"},{"parameter":"shape","label":"Panel"}]},
        {"title":"Hard","diagram":"analog","when":{"parameter":"shape","value":20},
         "controls":[{"parameter":"gain","label":"Vol"},{"parameter":"enabled","label":"On"},{"parameter":"shape","label":"Panel"}]},
        {"title":"Extra","diagram":"analog","when":{"parameter":"shape","value":20},
         "controls":[{"parameter":"gain","label":"Vol"},{"parameter":"enabled","label":"On"}]}
    ]}}"#).unwrap();
    let mut menu = instrument();
    assert_eq!(
        enter(&mut menu, &ui, &[EncoderPress, EncoderRight]).title,
        "Soft"
    );
    menu.sync_instance_parameter("one", 2, 20.);
    let home = menu.plugin_dashboard(&ui).unwrap();
    assert_eq!(home.tiles[home.selected].label, "Panel");
    assert_eq!(enter(&mut menu, &ui, &[Button3]).title, "Extra");
    menu.sync_instance_parameter("one", 2, 10.);
    assert_eq!(enter(&mut menu, &ui, &[]).title, "Soft");
    assert_eq!(menu.plugin_dashboard(&ui).unwrap().panel.unwrap().count, 1);
}

#[test]
fn mixer_requires_matching_waveform_switches_in_channel_order() {
    let spec = r#"{"schema_version":2,"plugin_id":"test","home":{"layout":"instrument","sections":[
        {"title":"Mixer","diagram":"oscillator_mixer","illustration_rows":[
            {"parameter":"a","enabled_by":"switch1"},{"parameter":"b","enabled_by":"switch2"},{"parameter":"c","enabled_by":"switch3"}],
         "controls":[{"parameter":"switch1","label":"A"},{"parameter":"level1","label":"Vol"},
                     {"parameter":"switch2","label":"B"},{"parameter":"level2","label":"Vol"},
                     {"parameter":"switch3","label":"C"},{"parameter":"level3","label":"Vol"}]},
        {"title":"Tone","diagram":"ads","controls":[{"parameter":"a","label":"Atk"},{"parameter":"b","label":"Dec"},{"parameter":"c","label":"Sus"}]}
    ]}}"#;
    assert!(parse(spec).is_ok());
    assert!(parse(&spec.replacen("switch2", "switch1", 1)).is_err());
    assert!(parse(&spec.replace("oscillator_mixer", "analog")).is_err());
}

#[test]
fn bellows_bind_direction_and_travel_to_the_drawing() {
    let spec = r#"{"schema_version":2,"plugin_id":"test","home":{"layout":"instrument","sections":[
        {"title":"Air","diagram":"bellows","controls":[{"parameter":"enabled","label":"Dir"},{"parameter":"shape","label":"Air"},{"parameter":"gain","label":"Travel"}]},
        {"title":"Tone","diagram":"illustrated","controls":[{"parameter":"shape","label":"Type"},{"parameter":"enabled","label":"On"},{"parameter":"gain","label":"Level"}]}
    ]}}"#;
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    let image = |menu: &Menu| {
        let screen = menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui));
        let bytes = screen.artwork().encode(PixelFormat::MonoPages);
        bytes
            .as_chunks::<128>()
            .0
            .iter()
            .flat_map(|row| row[..40].iter().copied())
            .collect::<Vec<_>>()
    };
    enter(&mut menu, &ui, &[EncoderPress]);
    let initial = image(&menu);
    menu.sync_instance_parameter("one", 1, 0.);
    let reversed = image(&menu);
    assert_ne!(initial, reversed);
    menu.sync_instance_parameter("one", 0, 1.);
    assert_ne!(reversed, image(&menu));
    assert_eq!(enter(&mut menu, &ui, &[Button3]).title, "Tone");
    assert_eq!(menu.take_command(), None);
}

#[test]
#[ignore = "renders an external instrument package into a local preview directory"]
fn preview_instrument_sections() {
    use std::{fs, path::PathBuf};
    let dir = PathBuf::from(std::env::var("RF_PANEL_PREVIEW").unwrap());
    let text = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
    let source = text("small.json");
    let spec: serde_json::Value = serde_json::from_str(&source).unwrap();
    let id = spec["plugin_id"].as_str().unwrap();
    let ui = PluginInterface::parse(&source, id, &PlaySymbol::default()).unwrap();
    let schema = serde_json::from_str(&text("parameters.json")).unwrap();
    let values: Vec<(u32, f64)> = serde_json::from_str(&text("values.json")).unwrap();
    let mut menu = Menu::default();
    let name = std::env::var("RF_PANEL_NAME").unwrap_or_else(|_| "RF-106".into());
    menu.sync_active_plugin("one", id, &name, vec![], None);
    menu.sync_plugin_parameters(schema, values);
    menu.page = Page::PluginLibrary;
    let sections: Vec<_> = ui
        .sections
        .iter()
        .filter(|section| {
            section
                .when
                .as_ref()
                .is_none_or(|c| menu.matches_choice(c) == Some(true))
        })
        .collect();
    assert!(!sections.is_empty());
    for (i, section) in sections.into_iter().enumerate() {
        for (w, h) in [(64, 32), (108, 56), (128, 64), (240, 128), (480, 272)] {
            let viewport = Viewport::new(w, h).unwrap();
            let mut screen = menu.render_small_with_interface(viewport, |_| Some(&ui));
            assert_eq!(screen.title, section.title);
            screen.stage = Some(
                crate::small::StageHeader::Play {
                    plugin: name.clone(),
                    short_name: name.clone(),
                    sound: std::env::var("RF_PANEL_SOUND")
                        .ok()
                        .or_else(|| Some("Brass".into())),
                }
                .sample(viewport, Default::default()),
            );
            let format = if w == 128 {
                PixelFormat::MonoPages
            } else {
                PixelFormat::Rgb888
            };
            fs::write(
                dir.join(format!("{i}-{w}.raw")),
                screen.artwork().encode(format),
            )
            .unwrap();
        }
        use crate::small::instrument_panel::Diagram;
        if matches!(
            section.diagram,
            Diagram::ReedPiano | Diagram::Tremolo | Diagram::Crossfade | Diagram::GrandPiano
        ) {
            let grand = section.diagram == Diagram::GrandPiano;
            let animated = if grand {
                &section.controls[..1]
            } else {
                &section.controls[..]
            };
            for control in animated {
                let schema = menu.plugin_parameter_schema.as_ref().unwrap();
                let parameter = schema
                    .parameters
                    .iter()
                    .find(|p| p.id == control.parameter)
                    .unwrap();
                let index = parameter.index;
                let original = menu.plugin_parameter_value(parameter);
                let mut drawings = std::collections::BTreeSet::new();
                let settings = if grand {
                    let positions: Vec<_> = spec["actions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|action| action["parameter"] == control.parameter)
                        .map(|action| action["value"].as_f64().unwrap())
                        .collect();
                    assert_eq!(positions.len(), 4);
                    positions
                } else {
                    vec![0., 0.5, 1.]
                };
                for setting in settings {
                    menu.sync_instance_parameter("one", index, setting);
                    let screen = menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui));
                    let frame = screen.artwork().encode(PixelFormat::MonoPages);
                    // Compare only the illustration, excluding text, dial readouts and footer.
                    let width = if grand || section.diagram == Diagram::ReedPiano {
                        56
                    } else {
                        80
                    };
                    let drawing: Vec<_> = frame
                        .as_chunks::<128>()
                        .0
                        .iter()
                        .skip(2)
                        .take(4)
                        .flat_map(|page| &page[..width])
                        .copied()
                        .collect();
                    assert!(
                        drawings.insert(drawing),
                        "static drawing for {}",
                        control.parameter
                    );
                }
                menu.sync_instance_parameter("one", index, original);
            }
        }
        for row in &section.illustration_rows {
            let schema = menu.plugin_parameter_schema.as_ref().unwrap();
            let wave = schema
                .parameters
                .iter()
                .find(|p| p.id == row.parameter)
                .unwrap();
            let switch = schema
                .parameters
                .iter()
                .find(|p| Some(&p.id) == row.enabled_by.as_ref())
                .unwrap()
                .index;
            let crate::ParameterKind::Enum { choices, .. } = &wave.kind else {
                continue;
            };
            let choices: Vec<_> = choices.iter().map(|c| f64::from(c.value)).collect();
            let index = wave.index;
            let previous_wave = menu.plugin_parameter_value(wave);
            let previous_switch = menu.plugin_parameter_values[&switch];
            let render = |menu: &Menu| {
                menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui))
                    .artwork()
                    .encode(PixelFormat::MonoPages)
            };
            let mut images = std::collections::BTreeSet::new();
            menu.sync_instance_parameter("one", switch, 1.);
            for value in choices {
                menu.sync_instance_parameter("one", index, value);
                assert!(
                    images.insert(render(&menu)),
                    "indistinguishable waveform in {}",
                    row.parameter
                );
            }
            menu.sync_instance_parameter("one", switch, 0.);
            assert!(
                images.insert(render(&menu)),
                "muted waveform in {}",
                row.parameter
            );
            menu.sync_instance_parameter("one", index, previous_wave);
            menu.sync_instance_parameter("one", switch, previous_switch);
        }
        if let Some(spec) = &section.fm {
            let schema = menu.plugin_parameter_schema.as_ref().unwrap();
            let index = schema
                .parameters
                .iter()
                .find(|p| p.id == spec.algorithm)
                .unwrap()
                .index;
            let mut diagrams = std::collections::BTreeSet::new();
            for number in 1..=spec.routes.len() {
                menu.sync_instance_parameter("one", index, number as f64);
                let screen = menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui));
                let frame = screen.artwork().encode(PixelFormat::MonoPages);
                fs::write(dir.join(format!("fm-{number}.raw")), &frame).unwrap();
                // Exclude the algorithm label: the wiring alone must distinguish routes.
                let wiring: Vec<_> = frame
                    .as_chunks::<128>()
                    .0
                    .iter()
                    .flat_map(|page| &page[..78])
                    .copied()
                    .collect();
                assert!(
                    diagrams.insert(wiring),
                    "duplicate routing for algorithm {number}"
                );
            }
        }
        if section.diagram.is_acoustic_panel()
            || section.uses_rotary_controls()
            || matches!(
                section.diagram,
                Diagram::TinePiano
                    | Diagram::Hammer
                    | Diagram::Tonebar
                    | Diagram::Pickup
                    | Diagram::StereoPulse
                    | crate::small::instrument_panel::Diagram::Illustrated
                    | crate::small::instrument_panel::Diagram::ReedPiano
                    | crate::small::instrument_panel::Diagram::Tremolo
                    | crate::small::instrument_panel::Diagram::Crossfade
                    | crate::small::instrument_panel::Diagram::OscillatorMixer
                    | crate::small::instrument_panel::Diagram::Fm
                    | crate::small::instrument_panel::Diagram::Bellows
            )
        {
            for binding in &section.controls {
                if binding.optional
                    && !menu
                        .plugin_parameter_schema
                        .as_ref()
                        .unwrap()
                        .parameters
                        .iter()
                        .any(|p| p.id == binding.parameter)
                {
                    continue;
                }
                enter(&mut menu, &ui, &[EncoderPress]);
                assert_eq!(
                    menu.page,
                    Page::PluginParameterValue,
                    "{}",
                    binding.parameter
                );
                assert_eq!(
                    menu.current_plugin_parameters()[menu.plugin_parameter_index].id,
                    binding.parameter
                );
                enter(&mut menu, &ui, &[Button4, EncoderRight]);
                assert_eq!(menu.page, Page::PluginLibrary);
            }
        }
        menu.apply_small_input(Button3, |_| Some(&ui));
    }
}

#[test]
fn program_browser_keeps_the_active_sound_until_confirmation() {
    let ui = parse(PROGRAMS).unwrap();
    let mut menu = instrument();
    menu.plugin_sounds
        .insert(0, PlaySound::new("baby", "Baby Grand 150", "Factory", ""));
    let home = enter(&mut menu, &ui, &[EncoderPress]);
    assert!(home.description().contains("Program Init"));
    let active = enter(&mut menu, &ui, &[EncoderPress]);
    assert!(
        matches!(&active.body,Body::Program(c) if c.selected == 1 && c.active && c.symbol != PlaySymbol::default())
    );
    assert_eq!(active.keys, SoftKey::BROWSE_LIST);
    let preview = enter(&mut menu, &ui, &[Button3]);
    assert!(
        matches!(&preview.body,Body::Program(c) if c.selected == 0 && !c.active && c.name == "Baby Grand 150" && c.symbol == PlaySymbol::default())
    );
    assert_eq!(menu.take_command(), None);
    assert_eq!(active, enter(&mut menu, &ui, &[EncoderLeft]));
    assert_eq!(home, enter(&mut menu, &ui, &[Button4]));
    enter(&mut menu, &ui, &[EncoderPress, Button2, EncoderPress]);
    assert_eq!(
        menu.take_command(),
        Some(crate::MenuCommand::SelectSound { id: "baby".into() })
    );
}

#[test]
fn program_addresses_keep_the_bank_marker_and_the_catalog_selection() {
    let numbered = |address: &str| {
        PROGRAMS.replace(
            r#""program":"init""#,
            &format!(r#""program":"init","address":"{address}""#),
        )
    };
    for invalid in ["1", ".12", "2..3", "45.6", "1.2.", "U1", "Ù£"] {
        assert!(parse(&numbered(invalid)).is_err());
    }
    let mut pictures = Vec::new();
    for address in ["11", "1.1", "11."] {
        let ui = parse(&numbered(address)).unwrap();
        let mut menu = instrument();
        menu.set_play_sounds(
            vec![
                PlaySound::new("first", "1-1 Flute", "First", ""),
                PlaySound::new("other", "1-2 Organ", "First", ""),
                PlaySound::new("previous", "1-8 Strings", "Second", ""),
                PlaySound::new("init", "1-1 Brass", "Second", ""),
            ],
            Some("init"),
        );
        let home = enter(&mut menu, &ui, &[EncoderPress]);
        assert!(home.description().contains("1-1 Brass"));
        pictures.push(home.artwork().encode(PixelFormat::MonoPages));
        let banks = enter(&mut menu, &ui, &[EncoderPress]);
        assert!(banks.description().contains("Second"));
        let playing = enter(&mut menu, &ui, &[EncoderPress]);
        assert!(
            matches!(&playing.body,Body::Program(c) if c.active && c.selected==1 && c.name=="1-1 Brass")
        );
        let other = enter(&mut menu, &ui, &[Button4, Button2, Button1]);
        assert!(
            matches!(&other.body,Body::Program(c) if !c.active && c.selected==0 && c.memory.is_none())
        );
        assert_eq!(menu.take_command(), None);
    }
    assert_ne!(pictures[0], pictures[1]);
    assert_ne!(pictures[1], pictures[2]);
    assert_ne!(pictures[0], pictures[2]);
    check_plugin_views(&numbered("5.8"), &[Button1, EncoderPress, Button4, Button3]);
}

#[test]
fn grouped_programs_follow_the_patch_column_without_changing_sound() {
    let mut spec: serde_json::Value = serde_json::from_str(PROGRAMS).unwrap();
    let icon = spec["programs"]["items"][0]["illustration"].clone();
    spec["programs"]["patch_buttons"] = 8.into();
    let codes = ["A11", "A12", "A21", "A22", "B11", "B12"];
    spec["programs"]["items"] = codes
        .iter()
        .map(|id| serde_json::json!({"program":id,"address":id,"illustration":icon}))
        .collect();
    let ui = parse(&spec.to_string()).unwrap();
    let mut menu = instrument();
    let mut sounds: Vec<_> = codes
        .iter()
        .map(|id| PlaySound::new(*id, format!("{id} Brass"), "Factory", ""))
        .collect();
    sounds.insert(2, PlaySound::new("extra", "Custom", "Factory", ""));
    sounds.push(PlaySound::new("external", "Other", "User", ""));
    menu.set_play_sounds(sounds, Some("A12"));
    let home = enter(&mut menu, &ui, &[EncoderPress]);
    assert!(home.description().contains("A12 Brass"));
    let active = enter(&mut menu, &ui, &[EncoderPress, EncoderPress]);
    for (input, expected) in [
        (Button3Long, "A22"),
        (Button3Long, "B12"),
        (Button3Long, "A12"),
        (Button2Long, "B12"),
        (Button2, "B11"),
    ] {
        let preview = enter(&mut menu, &ui, &[input]);
        assert!(preview.description().contains(expected));
        assert_eq!(menu.take_command(), None);
    }
    enter(&mut menu, &ui, &[Button1]);
    assert_eq!(
        menu.take_command(),
        Some(crate::MenuCommand::SelectSound { id: "B11".into() })
    );
    assert_eq!(active, enter(&mut menu, &ui, &[Button4, EncoderPress]));
    let custom = enter(&mut menu, &ui, &[Button3]);
    assert!(matches!(&custom.body,Body::Program(card) if card.memory.is_none()));
    assert_eq!(custom, enter(&mut menu, &ui, &[Button3Long]));

    for invalid in ["A10", "A19", "a11", "A1.", "A111", "11"] {
        spec["programs"]["items"][0]["address"] = invalid.into();
        assert!(parse(&spec.to_string()).is_err());
    }
    spec["programs"]["items"][0]["address"] = "A11".into();
    for invalid in [0, 1, 10, 255] {
        spec["programs"]["patch_buttons"] = invalid.into();
        assert!(parse(&spec.to_string()).is_err());
    }
    spec["programs"]["patch_buttons"] = 8.into();
    spec["programs"]["items"][0]["program"] = "init".into();
    check_plugin_views(
        &spec.to_string(),
        &[Button1, EncoderPress, Button4, Button3],
    );
}

#[test]
fn program_art_is_optional_and_cannot_replace_the_catalog() {
    let mut spec: serde_json::Value = serde_json::from_str(PROGRAMS).unwrap();
    let item = spec["programs"]["items"][0].clone();
    spec["programs"]["items"] = serde_json::json!([item, item]);
    assert!(parse(&spec.to_string()).is_err());
    spec["programs"]["items"] = serde_json::json!([{"program":"init","illustration":"@missing"}]);
    assert!(parse(&spec.to_string()).is_err());
    for invalid in [
        PROGRAMS.replace("vertical", "script"),
        PROGRAMS.replace("schema_version\":2", "schema_version\":1"),
    ] {
        assert!(parse(&invalid).is_err());
    }
    let mut menu = instrument();
    let ui = parse(SPEC).unwrap();
    assert!(matches!(
        enter(&mut menu, &ui, &[Button1, Button1, Button1]).body,
        Body::List { .. }
    ));
}

#[test]
fn plugin_views_fit_small_odd_and_scaled_displays() {
    check_plugin_views(
        SPEC,
        &[Button1, Button3, Button1, Button3, Button3, Button3],
    );
    check_plugin_views(PROGRAMS, &[Button1, EncoderPress, Button4, Button3]);
}

fn check_plugin_views(spec: &str, inputs: &[Input]) {
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    menu.plugin_sounds[0].display_name =
        "Very long program with multiple words and digits 105".into();
    for &input in inputs {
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

#[test]
fn value_actions_follow_the_live_parameter_and_leave_unavailable_slots_unused() {
    use rackforge_controller_api::small::{ActionColor, ActionLayout};
    let spec = r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"warm","label":"Warm","parameter":"gain","value":0.3,"color":"amber"},
        {"id":"natural","label":"Natural","parameter":"gain","value":0.5,"color":"amber"},
        {"id":"invalid","label":"High","parameter":"gain","value":1.2},
        {"id":"wrong-kind","label":"Wrong","parameter":"enabled","value":1.0}
    ]}"#;
    let layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank","controls":[
        {"input":"pad1","label":"Pad 1"},{"input":"pad2","label":"Pad 2"},
        {"input":"pad3","label":"Pad 3"},{"input":"pad4","label":"Pad 4"}
    ]}"#,
    )
    .unwrap();
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    let guide = |menu: &Menu| menu.plugin_actions("one", &ui, &layout).unwrap();
    let initial = guide(&menu);
    assert_eq!(initial.lights().enabled, 0b11);
    assert_eq!(initial.lights().active, 0b10);
    assert_eq!(initial.lights().colors[0], ActionColor::Amber);
    assert!(initial.edit(3).is_none() && initial.edit(4).is_none());
    let edit = initial.edit(1).unwrap();
    assert_eq!((edit.index, edit.value), (0, 0.3));
    menu.sync_instance_parameter("one", edit.index, 0.30000001);
    assert_eq!(guide(&menu).lights().active, 0b01);
    menu.sync_instance_parameter("one", edit.index, 0.4);
    assert_eq!(guide(&menu).lights().active, 0);
    assert!(parse(&spec.replace(r#""value":0.3"#, r#""choice":1,"value":0.3"#)).is_err());
}

#[test]
fn momentary_actions_require_a_boolean_and_a_control_that_reports_release() {
    use rackforge_controller_api::small::ActionLayout;
    let spec = r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"gate","label":"Gate","parameter":"enabled","momentary":true}
    ]}"#;
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    let mut layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank","controls":[{"input":"pad","label":"Pad","reports_hold":true}]}"#,
    )
    .unwrap();
    for current in [0., 1., 0.] {
        menu.sync_instance_parameter("one", 1, current);
        let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
        assert!(guide.is_momentary(1));
        assert_eq!(guide.edit(1).unwrap().value, 1.);
        assert_eq!(guide.lights().active, current as u32);
        let label = if current == 1. { "ON" } else { "HOLD" };
        assert!(
            guide
                .screen(Viewport::KEYLAB, 1)
                .description()
                .contains(label)
        );
    }
    assert_eq!(layout.hold_mask(), 1);
    let wrong = parse(&spec.replace("enabled", "gain")).unwrap();
    assert!(menu.plugin_actions("one", &wrong, &layout).is_none());
    assert!(parse(&spec.replace(r#""momentary":true"#, r#""momentary":true,"choice":0"#)).is_err());
    layout.controls[0].reports_hold = false;
    assert_eq!(layout.hold_mask(), 0);
    assert!(menu.plugin_actions("one", &ui, &layout).is_none());
}

#[test]
fn numeric_cycles_follow_faders_and_wrap_without_claiming_a_preset_between_stops() {
    use rackforge_controller_api::small::{ActionColor, ActionLayout};
    let spec = r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"level","label":"Level","parameter":"gain","color":"cyan",
         "cycle":[{"value":0.2,"color":"blue"},{"value":0.5,"color":"green"},{"value":0.8,"color":"amber"}]},
        {"id":"depth","label":"Depth","parameter":"gain","value":0.3,"off_value":0}
    ]}"#;
    let layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank","controls":[
        {"input":"pad1","label":"Pad 1"},{"input":"pad2","label":"Pad 2"}]}"#,
    )
    .unwrap();
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    for (current, next, color, active) in [
        (0., 0.2, ActionColor::Cyan, 1),
        (0.20000001, 0.5, ActionColor::Blue, 3),
        (0.5, 0.8, ActionColor::Green, 2),
        (0.65, 0.8, ActionColor::Cyan, 3),
        (0.8, 0.2, ActionColor::Amber, 3),
    ] {
        menu.sync_instance_parameter("one", 0, current);
        let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
        assert_eq!(guide.edit(1).unwrap().value, next);
        assert_eq!(
            guide.edit(2).unwrap().value,
            if current == 0. { 0.3 } else { 0. }
        );
        assert_eq!(guide.lights().active, active);
        assert_eq!(guide.lights().colors[0], color);
    }
    for invalid in [
        spec.replace("0.8", "0.2"),
        spec.replace(r#""value":0.8"#, r#""choice":2"#),
        spec.replace(r#""off_value":0"#, r#""off_value":0.3"#),
        spec.replace(r#""value":0.3,"#, ""),
    ] {
        assert!(parse(&invalid).is_err());
    }
}

#[test]
fn integer_actions_respect_signed_ranges_and_step_alignment() {
    use rackforge_controller_api::small::ActionLayout;
    let ui = parse(
        r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"lower","label":"Lower","parameter":"gain","value":-12},
        {"id":"toggle","label":"Toggle","parameter":"gain","value":6,"off_value":0},
        {"id":"cycle","label":"Cycle","parameter":"gain","cycle":[{"value":-12},{"value":12}]},
        {"id":"fraction","label":"Fraction","parameter":"gain","value":0.5},
        {"id":"misaligned","label":"Off Grid","parameter":"gain","value":5},
        {"id":"outside","label":"Outside","parameter":"gain","cycle":[{"value":0},{"value":14}]}
    ]}"#,
    )
    .unwrap();
    let layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank","controls":[
        {"input":"p1","label":"1"},{"input":"p2","label":"2"},{"input":"p3","label":"3"},
        {"input":"p4","label":"4"},{"input":"p5","label":"5"},{"input":"p6","label":"6"}]}"#,
    )
    .unwrap();
    let mut menu = instrument();
    let mut schema = test_live_parameter_schema();
    schema.parameters[0].kind = crate::ParameterKind::Integer {
        minimum: -12,
        maximum: 12,
        default: 0,
        step: 2,
        unit: None,
    };
    menu.sync_plugin_parameters(schema, [(0, 0.)]);
    let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
    assert_eq!(guide.lights().enabled, 7);
    assert_eq!(guide.edit(1).unwrap().value, -12.);
    assert_eq!(guide.edit(2).unwrap().value, 6.);
    assert_eq!(guide.edit(3).unwrap().value, 12.);
    menu.sync_instance_parameter("one", 0, -12.);
    let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
    assert_eq!(guide.lights().active, 7);
    assert_eq!(guide.edit(2).unwrap().value, 0.);
}

#[test]
fn contextual_actions_follow_confirmed_choices_without_renumbering_slots() {
    use rackforge_controller_api::small::{ActionColor, ActionLayout};
    let spec = r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"voice","selector":"shape","cases":[
          {"choice":10,"target":{"parameter":"gain","value":0.5,"label":"Body","color":"amber"}},
          {"choice":20,"target":{"parameter":"enabled","label":"Motion","color":"violet"}}
        ]},
        {"id":"level","label":"Level","parameter":"gain","value":0.9}
    ]}"#;
    let layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank","controls":[{"input":"one","label":"One"},{"input":"two","label":"Two"}],
        "plugins":{"test":["voice","level"]}}"#,
    )
    .unwrap();
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    for (choice, index, value, color, name) in [
        (10., 0, 0.5, ActionColor::Amber, "Body"),
        (20., 1, 0., ActionColor::Violet, "Motion"),
        (10., 0, 0.5, ActionColor::Amber, "Body"),
    ] {
        menu.sync_instance_parameter("one", 2, choice);
        let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
        let edit = guide.edit(1).unwrap();
        assert_eq!((edit.index, edit.value), (index, value));
        assert_eq!(guide.lights().colors[0], color);
        assert_eq!(guide.lights().active, 1);
        assert!(
            guide
                .screen(Viewport::KEYLAB, 1)
                .description()
                .contains(name)
        );
    }
    for invalid in [
        spec.replace("shape", "gain"),
        spec.replace("shape", "unknown"),
        spec.replace("10,", "99,"),
    ] {
        let partial = parse(&invalid).unwrap();
        let guide = menu.plugin_actions("one", &partial, &layout).unwrap();
        assert_eq!(guide.lights().enabled, 2);
        assert!(guide.edit(1).is_none());
        assert_eq!(guide.edit(2).unwrap().value, 0.9);
    }
    for malformed in [
        spec.replace("20,", "10,"),
        spec.replace(r#""selector":"#, r#""label":"Both","selector":"#),
        spec.replace(r#""enabled","#, r#""enabled","momentary":true,"#),
        spec.replace(r#""label":"Body""#, r#""label":"""#),
    ] {
        assert!(parse(&malformed).is_err(), "{malformed}");
    }
}

#[test]
fn action_cycles_follow_live_enum_values_and_reject_ambiguous_steps() {
    use rackforge_controller_api::small::{ActionColor, ActionLayout};
    let spec = r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"mode","label":"Mode","parameter":"shape","color":"green",
         "cycle":[{"choice":10},{"choice":20,"color":"violet"}]}
    ]}"#;
    let layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank",
        "controls":[{"input":"pad1","label":"Pad 1"}]}"#,
    )
    .unwrap();
    let ui = parse(spec).unwrap();
    let mut menu = instrument();
    for (current, next, color, active, label) in [
        (10., 20., ActionColor::Green, 0, "Soft"),
        (20., 10., ActionColor::Violet, 1, "Hard"),
        (10., 20., ActionColor::Green, 0, "Soft"),
    ] {
        menu.sync_instance_parameter("one", 2, current);
        let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
        assert_eq!(guide.edit(1).unwrap().value, next);
        let lights = guide.lights();
        assert_eq!(lights.colors[0], color);
        assert_eq!(lights.active, active);
        assert!(
            guide
                .screen(Viewport::KEYLAB, 1)
                .description()
                .contains(label)
        );
    }
    let unknown = parse(&spec.replace("20,", "99,")).unwrap();
    assert!(menu.plugin_actions("one", &unknown, &layout).is_none());
    assert!(parse(&spec.replace("20,", "10,")).is_err());
    assert!(parse(&spec.replace(r#""cycle":"#, r#""choice":10,"cycle":"#)).is_err());
    assert!(parse(&spec.replace(r#""cycle":"#, r#""value":1,"cycle":"#)).is_err());
    assert!(parse(&spec.replace(r#"{"choice":10},"#, "")).is_err());
}

#[test]
fn physical_pad_bank_overrides_only_the_assigned_slots_in_both_parts() {
    use rackforge_controller_api::small::ActionLayout;
    let menu = instrument();
    let ui = parse(
        r#"{"schema_version":2,"plugin_id":"test","actions":[
        {"id":"power","label":"Power","parameter":"enabled"},
        {"id":"voice","label":"Voice","parameter":"shape","choice":20}
    ]}"#,
    )
    .unwrap();
    let mut layout: ActionLayout = serde_json::from_str(
        r#"{"guide":"bank",
        "controls":[{"input":"pad1","label":"Pad 1"},{"input":"scale","label":"Scale"}],
        "plugins":{"test":["voice","power"]},
        "alternate_plugins":{"test":["power","voice"]},
        "second_bank":{"test":["power"]}}"#,
    )
    .unwrap();
    layout.validate().unwrap();
    for part in [false, true] {
        let base = menu
            .plugin_actions_for_bank("one", &ui, &layout, part, false)
            .unwrap();
        let second = menu
            .plugin_actions_for_bank("one", &ui, &layout, part, true)
            .unwrap();
        assert_eq!(second.edit(1).unwrap().index, 1);
        assert_eq!(second.edit(2).unwrap().index, base.edit(2).unwrap().index);
        for (guide, title) in [(&base, "Bank 1"), (&second, "Bank 2")] {
            let mut slot = 1;
            for expected in [1, 2] {
                let page = guide.help_screen(Viewport::KEYLAB, slot, 0);
                assert_eq!(page.title, title);
                assert!(matches!(page.body, Body::List { total: 2, .. }));
                assert_eq!(slot, expected);
                slot = guide.select(slot, 1);
            }
            assert_eq!(slot, 1);
        }
        let help = second.help_screen(Viewport::KEYLAB, 1, 0);
        assert!(help.description().contains("Pad 1 Power"));
        assert!(help.description().contains("ON"));
        let notes = second.help_screen(Viewport::KEYLAB, 1, 1);
        assert!(notes.description().contains("Pad 1 Note"));
        assert!(!notes.description().contains("Pad 1 Power"));
    }
    layout
        .second_bank
        .get_mut("test")
        .unwrap()
        .extend(["other".into(), "extra".into()]);
    assert!(layout.validate().is_err());
}

#[test]
fn instrument_actions_follow_ids_without_renumbering_missing_controls() {
    use rackforge_controller_api::small::{ActionLayout, ActionLights};
    let spec = r#"{"schema_version":2,"plugin_id":"test","actions":[
    {"id":"power","label":"Power","parameter":"enabled"},
    {"id":"voice","label":"Voice","parameter":"shape","choice":20,"alternate":10}
    ]}"#;
    let mut menu = instrument();
    let ui = parse(spec).unwrap();
    let mut layout:ActionLayout=serde_json::from_str(r#"{"guide":"bank",
        "controls":[{"input":"pad1","label":"Pad 1"},{"input":"pad2","label":"Pad 2"},{"input":"pad3","label":"Pad 3"}],
        "plugins":{"test":["voice","missing","power"]}}"#).unwrap();
    layout.validate().unwrap();
    assert!(menu.plugin_actions("two", &ui, &layout).is_none());
    let guide = menu.plugin_actions("one", &ui, &layout).unwrap();
    assert_eq!(
        guide.lights(),
        ActionLights {
            enabled: 5,
            active: 4,
            ..Default::default()
        }
    );
    assert_eq!(guide.edit(1).unwrap().value, 20.);
    assert!(guide.edit(2).is_none());
    assert_eq!(guide.select(1, 1), 3);
    assert_eq!(guide.edit(3).unwrap().value, 0.);
    let unchanged = menu
        .plugin_actions_for_layer("one", &ui, &layout, true)
        .unwrap();
    assert_eq!(unchanged.lights(), guide.lights());
    layout.alternate_plugins.insert(
        "test".into(),
        vec!["power".into(), "missing".into(), "voice".into()],
    );
    layout.validate().unwrap();
    let bank_b = menu
        .plugin_actions_for_layer("one", &ui, &layout, true)
        .unwrap();
    assert_eq!(bank_b.lights().active, 1);
    assert_eq!(bank_b.edit(1).unwrap().index, 1);
    assert!(bank_b.edit(2).is_none());
    assert_eq!(bank_b.edit(3).unwrap().value, 20.);
    assert!(
        bank_b
            .screen(Viewport::KEYLAB, 1)
            .description()
            .contains("Actions B")
    );
    let bank_a = menu.plugin_actions("one", &ui, &layout).unwrap();
    assert_eq!(bank_a.lights(), guide.lights());
    assert!(
        bank_a
            .screen(Viewport::KEYLAB, 1)
            .description()
            .contains("Actions A")
    );
    layout.alternate_plugins.clear();
    for (w, h) in [(128, 64), (240, 128), (480, 272)] {
        let screen = guide.screen(Viewport::new(w, h).unwrap(), 1);
        assert!(screen.description().contains("Pad 1"));
        assert!(!screen.artwork().encode(PixelFormat::MonoPages).is_empty());
    }
    menu.sync_instance_parameter("one", 2, 20.);
    assert_eq!(
        menu.plugin_actions("one", &ui, &layout)
            .unwrap()
            .edit(1)
            .unwrap()
            .value,
        10.
    );
    layout.plugins.clear();
    assert_eq!(
        menu.plugin_actions("one", &ui, &layout)
            .unwrap()
            .edit(1)
            .unwrap()
            .index,
        1
    );
    let ui = parse(&spec.replace("20,", "99,")).unwrap();
    assert_eq!(
        menu.plugin_actions("one", &ui, &layout)
            .unwrap()
            .lights()
            .enabled,
        1
    );
    assert!(parse(&spec.replace("voice", "power")).is_err());
}
