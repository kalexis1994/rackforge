use super::*;
use rackforge_core::{
    parameter_link::CompiledParameterLink,
    parameter_touch::{PARAMETER_TOUCHES, TouchPickup},
};
use rackforge_surface_runtime::{
    Menu,
    small::{ControlFeedback, PixelFormat, Viewport},
};

fn bundled() -> SurfaceProfile {
    let profile: rackforge_controller_package::ControllerPackageManifest =
        toml::from_str(rackforge_controller_catalog::PROCESS_MANIFESTS[0]).unwrap();
    resolve_surface(profile.profile()).unwrap()
}

#[test]
fn bundled_driver_updates_follow_release_precedence_and_content_identity() {
    use crate::keep_installed_controller as keep;
    let previous = "0.20.0+bundled.2473ec6aa116";
    let replacement = "0.20.0+bundled.1ce962a1b79a";
    assert!(!keep(previous, replacement));
    assert!(!keep(replacement, previous));
    assert!(keep(replacement, replacement));
    assert!(keep("0.20.0", replacement));
    assert!(keep("0.20.0+independent", replacement));
    assert!(keep("0.21.0+bundled.0000", replacement));
    assert!(!keep(previous, "0.21.0+bundled.0000"));
    assert!(!keep("0.20.0-rc.1", replacement));
}

#[test]
fn organ_ninth_fader_and_master_knob_are_independent_in_both_parts() {
    use rackforge_controller_api::rackforge_parameter_input;
    use rackforge_core::{
        controller_layouts::{bundled_layouts, factory_maps, slotted_controllers},
        parameter_link::ControlLayers,
    };
    use rackforge_session_api::RackForgeParameterId;

    let surface = bundled();
    let profile = surface.package.semantic_profile.as_ref().unwrap();
    assert!(rackforge_parameter_input(profile, &[176, 113, 64]).is_none());
    let master = rackforge_parameter_input(profile, &[176, 104, 1]).unwrap();
    assert_eq!(master.parameter, RackForgeParameterId::MasterLevel);
    let encoding = surface.policy.encoding(104).unwrap();
    assert_eq!(encoding.delta(1), 1);
    assert_eq!(encoding.delta(127), -1);

    let maps = factory_maps(&slotted_controllers(None), &bundled_layouts())
        .into_iter()
        .map(|map| (map.controller_id.clone(), map))
        .collect();
    let mut schema = level_schema();
    schema.parameters[0].id = "drawbar-1".into();
    let bindings = SurfaceBindings::new(&surface, &maps, &[]);
    let links = bindings.compile("org.rackforge.organ", "desktop.main", &schema);
    let event = |cc| IngressMidiEvent {
        source: surface.key,
        packet: MidiPacket::new(0, &[176, cc, 127]).unwrap(),
    };
    assert_eq!(links.len(), 1);
    assert!(links[0].hears(event(113)));
    assert_eq!(links[0].link.transform.relative, None);
    assert_eq!(links[0].layer(), MapLayer::Base);
    let mut layers = ControlLayers::default();
    layers.replace(vec![bindings.modifier().unwrap()]);
    assert!(layers.observe(event(115), std::time::Instant::now()));
    assert_eq!(
        layers.layer_for(event(113), &links, |_| true),
        MapLayer::Base
    );
}

#[test]
fn package_map_follows_the_bridge_with_stock_session_overrides() {
    let surface = bundled();
    let package = &surface.package;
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
        SurfaceBindings::new(&surface, &maps, session).compile(
            "org.example.synth",
            "desktop.main",
            &schema,
        )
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
    assert_eq!(projected[0].link.source.source_id, surface.source.id);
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
    let surface = bundled();
    let bindings = SurfaceBindings::new(&surface, &maps, &links);
    let profile = &surface.package;
    let mut checked = 0;
    let mapped = maps[&profile.driver_id]
        .plugins
        .iter()
        .map(|p| &p.plugin_id);
    let defaults = surface
        .policy
        .layer
        .iter()
        .flat_map(|layer| layer.plugins.keys());
    for plugin_id in mapped
        .chain(defaults)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let Ok(folders) = fs::read_dir(root.join("plugin-store/packages").join(plugin_id)) else {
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
        let instance = format!("desktop.{plugin_id}");
        let compiled = bindings.compile(plugin_id, &instance, &schema);
        let mut targets = Vec::new();
        for cc in 0..120 {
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
        let alternate: Vec<_> = compiled
            .iter()
            .filter(|l| l.layer() == MapLayer::Fn)
            .filter_map(|l| {
                let ParameterLinkMessage::ControlChange { controller } = l.link.message else {
                    return None;
                };
                let parameter = schema
                    .parameters
                    .iter()
                    .find(|p| p.index == l.parameter_index())?;
                Some(format!("{controller}={}", parameter.id))
            })
            .collect();
        println!(
            "{} {} | Fn {}",
            plugin_id,
            targets.join(" "),
            alternate.join(" ")
        );
    }
    assert!(checked > 0);
    Ok(())
}

#[test]
#[ignore = "requires an installed factory map, RF-Organ and an embedded controller driver"]
fn preview_organ_factory_map_upgrade() -> anyhow::Result<()> {
    use rackforge_core::controller_map_store::ControllerMapStore;
    use std::{fs, path::PathBuf};
    let installed = PathBuf::from(std::env::var("RF_SMALL_INSPECT_ROOT")?);
    let preview = tempfile::tempdir()?;
    let surface = bundled();
    let id = &surface.package.driver_id;
    let data = preview.path().join("data");
    for directory in ["controller-maps", "controller-maps/factory"] {
        let file = format!("{directory}/{id}.json");
        fs::create_dir_all(data.join(directory))?;
        fs::copy(installed.join("data").join(&file), data.join(&file))?;
    }
    // Exercise an upgrade from the currently active driver, not just an empty store.
    let packages =
        rackforge_controller_package::PackageStore::new(preview.path().join("controllers"));
    let current = rackforge_controller_package::PackageStore::new(installed.join("controllers"))
        .resolve(id)?;
    packages.install_directory(current.package.root(), current.record.trust)?;
    crate::ensure_bundled_controller(preview.path());
    let upgraded = packages.resolve(id)?;
    let target = rackforge_controller_package::development_target();
    let binary = fs::read(upgraded.package.resolve_entrypoint(target)?)?;
    assert!(Some(binary.as_slice()) == crate::BUNDLED_CONTROLLER_DRIVER);
    let surface = resolve_surface(upgraded.package.manifest().profile()).unwrap();
    let layout = surface.policy.actions.as_ref().unwrap();
    assert_eq!(layout.second_bank["org.rackforge.organ"].len(), 8);
    assert_eq!(layout.plugins["org.rackforge.organ"].len(), 12);
    let store = ControllerMapStore::new(Some(&data));
    crate::offer_factory_controller_maps(&store, &[], preview.path())?;
    let maps = store.load_all()?;
    let session: serde_json::Value =
        serde_json::from_slice(&fs::read(installed.join("data/sessions/live.main.json"))?)?;
    let links: Vec<ParameterLink> = serde_json::from_value(session["parameter_links"].clone())?;
    let plugin = "org.rackforge.organ";
    let packages = installed.join("plugin-store/packages").join(plugin);
    let (version, folder) = fs::read_dir(packages)?
        .flatten()
        .filter_map(|dir| {
            Some((
                semver::Version::parse(dir.file_name().to_str()?).ok()?,
                dir.path(),
            ))
        })
        .max()
        .expect("RF-Organ is installed");
    let schema: ParameterSchema =
        serde_json::from_slice(&fs::read(folder.join("metadata/parameters.json"))?)?;
    let compiled = SurfaceBindings::new(&surface, &maps, &links).compile(
        plugin,
        "desktop.org.rackforge.organ",
        &schema,
    );
    assert!(!compiled.iter().any(|link| {
        link.layer() == MapLayer::Base
            && matches!(
                link.link.message,
                ParameterLinkMessage::ControlChange { controller: 104 }
            )
    }));
    let drive = schema
        .parameters
        .iter()
        .find(|p| p.id == "rotary-amp-drive")
        .unwrap();
    assert!(compiled.iter().any(|link| link.layer() == MapLayer::Base
        && link.parameter_index() == drive.index
        && link.link.message == ParameterLinkMessage::ControlChange { controller: 103 }));
    for (offset, harmonic) in ["16", "5-1-3", "8", "4", "2-2-3", "2", "1-3-5", "1-1-3", "1"]
        .iter()
        .enumerate()
    {
        let id = format!("drawbar-{harmonic}");
        let parameter = schema.parameters.iter().find(|p| p.id == id).unwrap();
        let messages: Vec<_> = compiled
            .iter()
            .filter(|link| {
                link.layer() == MapLayer::Base && link.parameter_index() == parameter.index
            })
            .map(|link| link.link.message)
            .collect();
        assert_eq!(
            messages,
            [ParameterLinkMessage::ControlChange {
                controller: 105 + offset as u8
            }],
            "{version} {id}"
        );
    }
    Ok(())
}

fn link(controller: u8, schema: &ParameterSchema) -> CompiledParameterLink {
    let surface = bundled();
    let descriptor = surface.source.clone();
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
    let mut compiled = CompiledParameterLink::new(surface.adapt(link, true), key, schema).unwrap();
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
        let message = [0xb0, if index == 0 { 105 } else { 96 }, value];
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

#[test]
fn base_fallbacks_require_both_a_free_control_and_a_free_parameter() {
    use rackforge_controller_api::small::BaseFallback;
    let mut surface = bundled();
    let layer = surface.policy.layer.as_mut().unwrap();
    let plugin = "org.example.synth";
    layer
        .plugins
        .insert(plugin.into(), vec!["other".into(); layer.controls.len()]);
    let fallback = BaseFallback {
        controller: 97,
        parameter: "level".into(),
    };
    layer
        .base_fallbacks
        .insert(plugin.into(), vec![fallback.clone()]);
    layer.validate().unwrap();
    let mut schema = level_schema();
    let mut tone = schema.parameters[0].clone();
    tone.index = 4;
    tone.id = "tone".into();
    schema.parameters.push(tone);
    let maps = Default::default();
    let compile = |session: &[ParameterLink]| {
        SurfaceBindings::new(&surface, &maps, session).compile(plugin, "desktop.main", &schema)
    };
    let defaults = compile(&[]);
    assert_eq!(defaults.len(), 1);
    assert_eq!(defaults[0].link.layer, MapLayer::Base);
    assert_eq!(
        defaults[0].link.transform.relative,
        Some(RelativeEncoding::TwosComplement)
    );
    // Session links are already compiled by the host and must not be duplicated.
    assert!(compile(&[link(105, &schema).link]).is_empty());
    let mut occupied = link(97, &schema).link;
    occupied.parameter_index = 4;
    assert!(compile(&[occupied]).is_empty());
    let layer = surface.policy.layer.as_mut().unwrap();
    layer.base_fallbacks.get_mut(plugin).unwrap().push(fallback);
    assert!(layer.validate().is_err());
}

#[test]
fn part_selects_only_assigned_controls_and_rearms_pickup() {
    let surface = bundled();
    let policy = surface.policy.layer.as_ref().unwrap();
    assert!(!policy.plugins.is_empty());
    for plugin in policy.plugins.keys() {
        check_part_switch(plugin);
    }
}

fn check_part_switch(plugin: &str) {
    use rackforge_core::parameter_link::ControlLayers;
    let surface = bundled();
    let policy = surface.policy.layer.as_ref().unwrap();
    let mut schema = level_schema();
    for (offset, id) in policy.plugins[plugin].iter().enumerate() {
        let mut parameter = schema.parameters[0].clone();
        parameter.id = id.clone();
        parameter.index = offset as u32 + 4;
        schema.parameters.push(parameter);
    }
    let maps = Default::default();
    let bindings = SurfaceBindings::new(&surface, &maps, &[]);
    let mut links = bindings.compile(plugin, "desktop.main", &schema);
    let assigned = &policy.controls[..policy.plugins[plugin].len()];
    assert_eq!(
        links.iter().filter(|l| l.layer() == MapLayer::Fn).count(),
        assigned.len()
    );
    let mut layers = ControlLayers::default();
    layers.replace(vec![bindings.modifier().unwrap()]);
    let event = |cc, value| IngressMidiEvent {
        source: surface.key,
        packet: MidiPacket::new(0, &[176, cc, value]).unwrap(),
    };
    let mut base = link(105, &schema);
    assert!(base.apply(event(105, 60), |_| Some(60.)).is_some());
    assert!(layers.observe(event(115, 127), std::time::Instant::now()));
    for cc in (96..=104).chain(105..=113) {
        let expected = if assigned.contains(&cc) {
            MapLayer::Fn
        } else {
            MapLayer::Base
        };
        assert_eq!(layers.layer_for(event(cc, 12), &links, |_| true), expected);
    }
    let knob = links.iter_mut().find(|l| l.hears(event(96, 1))).unwrap();
    assert_eq!(
        knob.link.transform.relative,
        Some(RelativeEncoding::TwosComplement)
    );
    base.release_inactive_pickup(event(105, 1));
    assert!(layers.observe(event(115, 0), std::time::Instant::now()));
    assert_eq!(
        layers.layer_for(event(105, 10), &links, |_| true),
        MapLayer::Base
    );
    assert!(base.apply(event(105, 10), |_| Some(60.)).is_none());
    assert!(base.apply(event(105, 64), |_| Some(60.)).is_some());
}

#[test]
#[ignore = "loads trusted installed instruments into isolated test instances"]
fn inspect_small_instrument_actions() -> anyhow::Result<()> {
    use rackforge_controller_api::small::ActionLights;
    use std::{fs, path::PathBuf};
    let store =
        PathBuf::from(std::env::var("RF_SMALL_INSPECT_ROOT")?).join("plugin-store/packages");
    let surface = bundled();
    let layout = surface.policy.actions.as_ref().unwrap();
    assert!(!layout.plugins.is_empty());
    let selected = std::env::var("RF_SMALL_INSPECT_PLUGIN").ok();
    if let Some(id) = selected.as_ref() {
        assert!(layout.plugins.contains_key(id), "Unknown instrument {id}");
    }
    let banks = [(false, &layout.plugins), (true, &layout.alternate_plugins)];
    for (alternate, (id, actions)) in banks
        .into_iter()
        .flat_map(|(alternate, bank)| bank.iter().map(move |assignment| (alternate, assignment)))
        .filter(|(_, (id, _))| selected.as_ref().is_none_or(|filter| filter == *id))
    {
        let (_, root) = fs::read_dir(store.join(id))?
            .flatten()
            .filter_map(|dir| {
                Some((
                    semver::Version::parse(dir.file_name().to_str()?).ok()?,
                    dir.path(),
                ))
            })
            .max()
            .unwrap();
        let data = tempfile::tempdir()?;
        let package = crate::PluginPackage::open(&root)?;
        assert_eq!(&package.manifest().id, id);
        let mut plugin = crate::load_desktop_plugin(&package, data.path())?;
        let schema = plugin.runtime.parameters().clone();
        let ui = plugin
            .small_interface
            .as_ref()
            .expect("Missing action metadata");
        let mut menu = Menu::default();
        menu.sync_active_plugin("test", id, id, vec![], None);
        let mut values = Vec::new();
        for parameter in &schema.parameters {
            if !matches!(
                parameter.kind,
                ParameterKind::Trigger | ParameterKind::Meter { .. }
            ) {
                values.push((
                    parameter.index,
                    plugin.instance.get_parameter(parameter.index)?,
                ));
            }
        }
        menu.sync_plugin_parameters(schema, values);
        if matches!(
            id.as_str(),
            "org.rackforge.rf-106"
                | "org.rackforge.organ"
                | "org.rackforge.musette"
                | "org.rackforge.rf7"
                | "org.rackforge.lab.rf-d-voice"
                | "org.rackforge.rf-epiano"
                | "org.rackforge.rftines"
                | "org.rackforge.concert-grand"
        ) {
            menu.sync_active_mode(rackforge_surface_runtime::ActiveMode::Play);
            menu.show_small_active_mode();
            let initial = menu.render_small_with_interface(Viewport::KEYLAB, |_| Some(ui));
            assert!(matches!(
                initial.body,
                rackforge_surface_runtime::small::Body::PluginHome(_)
            ));
        }
        if id == "org.rackforge.rf-106" {
            assert!(layout.actions_only.contains(id));
            assert!(!layout.second_bank.contains_key(id));
            let guide = menu.plugin_actions("test", ui, layout).unwrap();
            assert_eq!(guide.lights().enabled & 0xff, 0xff);
            for slot in 1..=8 {
                assert!(guide.edit(slot).is_some());
                assert!(
                    !guide
                        .help_screen(Viewport::KEYLAB, slot, 0)
                        .description()
                        .contains("Notes")
                );
            }
        }
        if id == "org.rackforge.organ" {
            use rackforge_controller_api::small::ActionColor::{Blue, Green, Red, Violet, White};
            // Read all linked indicators from the running instrument after each gesture.
            plugin.instance.set_parameter(16, 0.)?;
            menu.sync_instance_parameter("test", 16, 0.);
            for (slot, mode, active, speed) in [
                (3, 2., 0b0101, Blue),
                (4, 3., 0b1101, Green),
                (0, 2., 0b0101, Blue), // release the momentary override
                (3, 3., 0b0101, Green),
                (2, 1., 0b0011, Blue),
                (2, 3., 0b0101, Green),
                (1, 0., 0b0000, Blue),
                (1, 3., 0b0101, Green),
                (3, 2., 0b0101, Blue),
            ] {
                let guide = menu.plugin_actions("test", ui, layout).unwrap();
                assert!(guide.is_momentary(4));
                let edit = guide.edit(if slot == 0 { 4 } else { slot }).unwrap();
                plugin
                    .instance
                    .set_parameter(edit.index, if slot == 0 { 0. } else { edit.value })?;
                for index in [16, 102, 103, 104] {
                    menu.sync_instance_parameter(
                        "test",
                        index,
                        plugin.instance.get_parameter(index)?,
                    );
                }
                assert_eq!(plugin.instance.get_parameter(16)?, mode, "gesture {slot}");
                let lights = menu.plugin_actions("test", ui, layout).unwrap().lights();
                assert_eq!(lights.active & 15, active, "gesture {slot}");
                assert_eq!(lights.colors[..4], [White, Red, speed, Violet]);
            }
            let positions = [0, 16, 32, 48, 64, 79, 95, 111, 127];
            let guide = menu.plugin_actions("test", ui, layout).unwrap();
            assert!(
                layout
                    .controls
                    .iter()
                    .all(|control| control.input != "program")
            );
            assert_eq!(layout.controls[10].input, "save");
            assert!(guide.capture(11, &[0; 8]).is_none());
            assert!(guide.capture(11, &[128; 9]).is_none());
            let batch = guide.capture(11, &positions).unwrap();
            assert_eq!(batch.len(), 10);
            assert_eq!(batch[0], (101, 2.));
            assert!(guide.with_positions(8).unwrap().edit(11).is_none());
            for &(index, value) in &batch {
                plugin.instance.set_parameter(index, value)?;
                menu.sync_instance_parameter("test", index, plugin.instance.get_parameter(index)?);
            }
            for (step, &(index, _)) in batch[1..].iter().enumerate() {
                assert_eq!(plugin.instance.get_parameter(index)?, step as f64);
            }
            assert_eq!(plugin.instance.get_parameter(101)?, 0.);
            for part in [false, true] {
                for (slot, mode) in [(1, 1), (2, 2), (3, 3), (5, 4), (6, 5), (7, 6)] {
                    let guide = menu
                        .plugin_actions_for_bank("test", ui, layout, part, true)
                        .unwrap();
                    let edit = guide.edit(slot).unwrap();
                    assert_eq!(edit.value, f64::from(mode));
                    plugin.instance.set_parameter(edit.index, edit.value)?;
                    menu.sync_instance_parameter(
                        "test",
                        edit.index,
                        plugin.instance.get_parameter(edit.index)?,
                    );
                    let guide = menu
                        .plugin_actions_for_bank("test", ui, layout, part, true)
                        .unwrap();
                    assert_eq!(guide.lights().active & 0x77, 1 << (slot - 1));
                    let help = guide.help_screen(Viewport::KEYLAB, slot, 0);
                    assert!(help.description().contains("Bank 2"));
                    assert_eq!(help.artwork().encode(PixelFormat::MonoPages).len(), 1024);
                    for (pad, switch) in [(4, 9), (8, 10)] {
                        assert_eq!(
                            guide.edit(pad).unwrap().index,
                            guide.edit(switch).unwrap().index
                        );
                    }
                }
            }
        }
        for slot in 1..=actions.len() as u8 {
            let guide = menu
                .plugin_actions_for_layer("test", ui, layout, alternate)
                .expect("No assigned actions");
            let edit = guide.edit(slot).expect("Missing target");
            plugin.instance.set_parameter(edit.index, edit.value)?;
            let actual = plugin.instance.get_parameter(edit.index)?;
            assert!(
                (actual
                    - if actions[usize::from(slot - 1)] == "drawbar-sync" {
                        0.
                    } else {
                        edit.value
                    })
                .abs()
                    < 0.0001,
                "{id} slot {slot}: {actual}"
            );
            menu.sync_instance_parameter("test", edit.index, actual);
            let after = menu
                .plugin_actions_for_layer("test", ui, layout, alternate)
                .unwrap();
            let mut lights = after.lights();
            assert_eq!(lights.enabled.count_ones() as usize, actions.len());
            if matches!(
                plugin
                    .runtime
                    .parameters()
                    .parameters
                    .iter()
                    .find(|p| p.index == edit.index)
                    .map(|p| &p.kind),
                Some(ParameterKind::Boolean { .. })
            ) {
                let bit = 1u32 << (slot - 1);
                assert_eq!(lights.active & bit != 0, actual >= 0.5);
                assert_eq!((lights.active ^ guide.lights().active) & bit, bit);
                let next = after.edit(slot).expect("Switch must remain available");
                assert_eq!(next.index, edit.index);
                if guide.is_momentary(slot) {
                    assert_eq!((actual, next.value), (1., 1.));
                    plugin.instance.set_parameter(edit.index, 0.)?;
                    let released = plugin.instance.get_parameter(edit.index)?;
                    assert_eq!(released, 0.);
                    menu.sync_instance_parameter("test", edit.index, released);
                    let idle = menu
                        .plugin_actions_for_layer("test", ui, layout, alternate)
                        .unwrap();
                    assert_eq!(idle.lights().active & bit, 0);
                } else {
                    assert_eq!(next.value, 1.0 - actual);
                }
            }
            lights.focus = slot;
            assert_eq!(
                ActionLights::decode(lights.encode(), layout.controls.len()),
                Some(lights)
            );
            let screen = after.screen(Viewport::KEYLAB, slot);
            if layout.alternate_plugins.contains_key(id) {
                assert!(screen.description().contains(if alternate {
                    "Actions B"
                } else {
                    "Actions A"
                }));
            }
            println!(
                "{} {} {:?} {}",
                id,
                slot,
                lights.colors[usize::from(slot - 1)],
                screen.description()
            );
            assert_eq!(screen.artwork().encode(PixelFormat::MonoPages).len(), 1024);
            // A selector can remap slots already visited in this pass. Exercise
            // the newly exposed targets without changing the original settings.
            for changed in 1..slot {
                let old = guide.edit(changed).unwrap();
                let new = after.edit(changed).unwrap();
                if new.index == old.index {
                    continue;
                }
                let previous = plugin.instance.get_parameter(old.index)?;
                plugin.instance.set_parameter(new.index, new.value)?;
                let confirmed = plugin.instance.get_parameter(new.index)?;
                assert!((confirmed - new.value).abs() < 0.0001);
                assert_eq!(plugin.instance.get_parameter(old.index)?, previous);
                menu.sync_instance_parameter("test", new.index, confirmed);
                let refreshed = menu
                    .plugin_actions_for_layer("test", ui, layout, alternate)
                    .unwrap();
                assert_eq!(refreshed.edit(changed).unwrap().index, new.index);
                println!(
                    "{id} remapped {}",
                    refreshed.screen(Viewport::KEYLAB, changed).description()
                );
            }
        }
    }
    Ok(())
}
