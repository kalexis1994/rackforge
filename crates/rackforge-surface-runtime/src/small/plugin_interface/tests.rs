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

#[test]
fn amplitude_gain_uses_db_without_changing_the_parameter() {
    let layout = parse(&SPEC.replace("percent", "gain_db")).unwrap();
    let mut schema = test_live_parameter_schema();
    let gain = &mut schema.parameters[0];
    if let ParameterKind::Float { unit, .. } = &mut gain.kind {
        *unit = Some("x".into());
    }
    for (input, expected) in [(0.0, "Muted"), (0.25, "-12.0 dB"), (1.0, "0.0 dB")] {
        let mut display = String::new();
        layout
            .page("level")
            .unwrap()
            .format_value(gain, input, &mut display);
        assert_eq!(display, expected);
    }
    let mut db = "0.25".to_owned();
    layout.page("level").unwrap().format_value(
        &test_live_parameter_schema().parameters[0],
        0.25,
        &mut db,
    );
    assert_eq!(db, "0.25");
}

#[test]
fn shared_symbols_choose_their_drawing_in_physical_pixels() {
    use rackforge_ui::symbols::OpticalSize::{Large, Medium, Small};
    let svg = |side| format!("<svg viewBox='0 0 10 10'><path d='M0 0H{side}V10H0Z'/></svg>");
    let mut doc: serde_json::Value = serde_json::from_str(SPEC).unwrap();
    doc["symbols"] = serde_json::json!([{
        "id":"tube", "small":svg(2), "medium":svg(5), "large":svg(9)
    }]);
    doc["pages"][0]["illustration"] = "@tube".into();
    doc["pages"][0]["controls"][0]["frames"] = serde_json::json!(["@tube"]);
    let ui = parse(&doc.to_string()).unwrap();
    let icon = ui.page_symbol("level");
    assert_eq!(icon, ui.page("level").unwrap().controls["gain"].frames[0]);
    for (size, variant) in [(22, Small), (30, Medium), (58, Large)] {
        assert_eq!(icon.drawing().rasterize(size).unwrap().variant, variant);
    }
    let duplicate = doc["symbols"][0].clone();
    doc["symbols"].as_array_mut().unwrap().push(duplicate);
    assert!(parse(&doc.to_string()).is_err());
    doc["symbols"] = serde_json::json!([{"id":"tube"}]);
    assert!(parse(&doc.to_string()).is_err());
    doc["symbols"] = serde_json::json!([]);
    assert!(parse(&doc.to_string()).is_err());
}

#[test]
fn optical_sets_and_inline_frames_share_a_bounded_drawing_budget() {
    let mut doc: serde_json::Value = serde_json::from_str(SPEC).unwrap();
    let svg = doc["pages"][0]["controls"][0]["frames"][0].clone();
    doc["symbols"] = (0..32)
        .map(|index| {
            serde_json::json!({
                "id": format!("control-{index}"), "small":svg, "medium":svg, "large":svg
            })
        })
        .collect();
    doc["pages"][0]["controls"][0]["frames"] = serde_json::json!(["@control-0", "@control-31"]);
    assert!(parse(&doc.to_string()).is_ok());
    doc["pages"][0]["controls"][0]["frames"][1] = svg;
    assert!(parse(&doc.to_string()).is_err());
}

#[test]
fn control_frames_accept_up_to_sixteen_positions() {
    let mut spec: serde_json::Value = serde_json::from_str(SPEC).unwrap();
    let frame = spec["pages"][0]["controls"][0]["frames"][0].clone();
    for (count, accepted) in [(16, true), (17, false)] {
        spec["pages"][0]["controls"][0]["frames"] = vec![frame.clone(); count].into();
        assert_eq!(parse(&spec.to_string()).is_ok(), accepted);
    }
}

#[test]
fn discrete_frames_follow_choice_order_and_require_matching_counts() {
    let ui = parse(SPEC).unwrap();
    let page = ui.page("level").unwrap();
    let portrait = |widget| page.portrait("gain", widget).unwrap();
    let first = portrait(Widget::Toggle { on: false });
    let second = portrait(Widget::Toggle { on: true });
    assert_ne!(first, second);
    assert_eq!(
        portrait(Widget::Selector {
            selected: 1,
            count: 2
        }),
        second
    );
    assert_eq!(
        portrait(Widget::Selector {
            selected: 1,
            count: 3
        }),
        first
    );
}

const STOPS: &str = r#"{"schema_version":1,"plugin_id":"org.example.test","pages":[
{"page":"level","title":"Stops","layout":"portrait","controls":[
{"parameter":"bass","label":"16'","drawbar":{"bank":"Upper B","cap":"brown"}},
{"parameter":"flute","label":"8'","drawbar":{"bank":"Upper B","cap":"white"}}
]}]}"#;

fn stop_manual() -> Menu {
    let mut menu = instrument();
    let mut schema = test_live_parameter_schema();
    schema.parameters.truncate(2);
    for (i, parameter) in schema.parameters.iter_mut().enumerate() {
        parameter.page = "level".into();
        parameter.id = ["bass", "flute"][i].into();
        parameter.order = i as i32;
        parameter.kind = ParameterKind::Integer {
            minimum: 0,
            maximum: 8,
            default: 0,
            step: 1,
            unit: None,
        };
    }
    menu.sync_plugin_parameters(schema, [(0, 8.), (1, 3.)]);
    menu.page = Page::PluginParameters;
    menu
}

#[test]
fn drawbar_direction_changes_the_drawing_without_reversing_the_registration() {
    let menu = stop_manual();
    let render = |direction: &str, viewport: Viewport| {
        let spec = STOPS.replace(
            r#""layout":"portrait""#,
            &format!(r#""layout":"portrait","drawbar_direction":"{direction}""#),
        );
        let ui = parse(&spec).unwrap();
        let screen = menu.render_small_with_interface(viewport, |_| Some(&ui));
        let Body::Controls(panel) = &screen.body else {
            panic!()
        };
        assert_eq!(
            panel.drawbars.as_ref().unwrap().stops,
            [(8, Cap::Brown), (3, Cap::White)]
        );
        let artwork = screen.artwork();
        if viewport.spacious() {
            let grid = viewport.layout();
            let header = grid.top * grid.scale;
            let footer = (grid.top + grid.body) * grid.scale;
            assert!(
                artwork
                    .edges
                    .iter()
                    .any(|edge| { (header..footer).contains(&(edge.index / viewport.width())) })
            );
        }
        artwork.encode(PixelFormat::MonoPages)
    };
    for (width, height) in [(128, 64), (240, 128), (288, 176), (480, 272)] {
        let viewport = Viewport::new(width, height).unwrap();
        assert_ne!(render("up", viewport), render("down", viewport));
    }
}

#[test]
fn drawbar_bank_shows_siblings_and_edits_only_the_focused_stop() {
    let ui = parse(STOPS).unwrap();
    let mut menu = stop_manual();
    menu.apply_input(Input::EncoderRight);
    let render = |menu: &Menu| menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui));
    let screen = render(&menu);
    assert_eq!(screen.title, "Upper B");
    assert_eq!(screen.keys, menu.render_small().keys);
    let Body::Controls(panel) = &screen.body else {
        panic!()
    };
    assert_eq!(panel.focused().name, "8'");
    let bank = panel.drawbars.as_ref().unwrap();
    assert_eq!(bank.focus, 1);
    assert_eq!(bank.stops, [(8, Cap::Brown), (3, Cap::White)]);
    menu.complete_plugin_parameter_set(0, 0.);
    assert_ne!(
        screen.artwork().encode(PixelFormat::MonoPages),
        render(&menu).artwork().encode(PixelFormat::MonoPages)
    );
    menu.apply_input(Input::EncoderPress);
    menu.apply_input(Input::EncoderRight);
    assert!(matches!(
        menu.take_command(),
        Some(MenuCommand::SetPluginParameter {
            parameter_index: 1,
            value: 4.,
            ..
        })
    ));
    menu.complete_plugin_parameter_set(1, 4.);
    for (w, h) in [
        (64, 32),
        (96, 40),
        (96, 50),
        (98, 56),
        (128, 64),
        (240, 128),
        (1024, 512),
    ] {
        let vp = Viewport::new(w, h).unwrap();
        let screen = menu.render_small_with_interface(vp, |_| Some(&ui));
        assert_eq!(screen.keys, menu.render_small_for(vp).keys);
        for format in [PixelFormat::MonoPages, PixelFormat::Rgb888] {
            assert_eq!(
                screen.artwork().encode(format).len(),
                format.frame_bytes(vp)
            );
        }
    }
    menu.apply_input(Input::Button4);
    assert!(matches!(
        menu.take_command(),
        Some(MenuCommand::SetPluginParameter {
            parameter_index: 1,
            value: 3.,
            ..
        })
    ));
}

#[test]
fn drawbars_fail_locally_when_the_host_schema_differs() {
    let menu = stop_manual();
    for source in [
        STOPS.replace("flute", "missing"),
        STOPS
            .replace("flute", "first")
            .replace("bass", "flute")
            .replace("first", "bass"),
    ] {
        let ui = parse(&source).unwrap();
        let screen = menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(&ui));
        assert_eq!(screen.title, "Stops");
        let Body::Controls(panel) = screen.body else {
            panic!()
        };
        assert!(panel.drawbars.is_none());
        assert!(panel.portrait.is_some());
    }
    let ui = parse(STOPS).unwrap();
    let schema = test_live_parameter_schema();
    let mut incompatible = schema.parameters[0].clone();
    incompatible.id = "bass".into();
    let mut stops = menu.current_plugin_parameters();
    stops[0] = &incompatible;
    assert!(
        ui.page("level")
            .unwrap()
            .drawbars(&stops, 0, |_| 0.)
            .is_none()
    );
    assert!(parse(&STOPS.replacen("Upper B", "Solo", 1)).is_err());
    assert!(parse(&STOPS.replace("white", "purple")).is_err());
    assert!(parse(&STOPS.replace("\"drawbar\"", "\"format\":\"percent\",\"drawbar\"")).is_err());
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
        SPEC.replace("version\":1", "version\":3"),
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
