use super::*;
#[cfg(feature = "bundled-controller")]
mod bundled;
use rackforge_midi_api::*;
use rackforge_plugin_api::{
    PARAMETER_SCHEMA_VERSION, ParameterDescriptor, ParameterFlags, ParameterKind, ParameterSchema,
    SuggestedControl,
};
fn level_schema() -> ParameterSchema {
    ParameterSchema {
        schema_version: PARAMETER_SCHEMA_VERSION,
        display_decimals: None,
        pages: vec![rackforge_plugin_api::PageDescriptor {
            id: "main".into(),
            name: "Main".into(),
            order: 0,
            header: None,
        }],
        parameters: vec![ParameterDescriptor {
            index: 3,
            id: "level".into(),
            name: "Level".into(),
            page: "main".into(),
            group: None,
            order: 0,
            kind: ParameterKind::Integer {
                minimum: 0,
                maximum: 127,
                default: 60,
                step: 1,
                unit: Some("%".into()),
            },
            flags: ParameterFlags {
                automatable: true,
                ..Default::default()
            },
            suggested_control: SuggestedControl::Knob,
        }],
        semantic_controls: vec![],
    }
}

pub(crate) fn example_surface(id: &str, encoding: Option<RelativeEncoding>) -> SurfaceProfile {
    use rackforge_controller_api::{
        ControllerProfile, SurfaceImplementation, SurfaceQuality,
        small::{DisplayFormat, MappingPolicy, RelativeControls, SMALL_V1, SmallDisplay},
    };
    let policy = MappingPolicy {
        relative: encoding
            .into_iter()
            .map(|encoding| RelativeControls {
                controllers: vec![23],
                encoding,
            })
            .collect(),
        ..Default::default()
    };
    resolve_surface(ControllerProfile {
        id: id.into(),
        driver_id: id.into(),
        name: format!("Controller {id}"),
        host_actions: vec![],
        host_controls: vec![],
        semantic_profile: None,
        surfaces: vec![SurfaceImplementation {
            layout_id: SMALL_V1.into(),
            quality: SurfaceQuality::Native,
            priority: 0,
            viewport: Default::default(),
            gestures: Default::default(),
            display: Some(SmallDisplay {
                width: 240,
                height: 135,
                format: DisplayFormat::Rgb565Be,
                max_fps: 60,
                soft_keys: 4,
                encoder: true,
                partial_updates: false,
                rgb_lights: 0,
                parameter_controls: true,
                emulator: false,
                performance_midi: false,
                mapping: Some(policy),
                dedicated_midi_port: None,
            }),
        }],
    })
    .unwrap()
}

#[test]
fn independent_small_packages_share_a_cc_without_sharing_a_map_or_encoding() {
    let rotary = example_surface("test.rotary", Some(RelativeEncoding::BinaryOffset));
    let absolute = example_surface("test.fader", None);
    assert_ne!(rotary.key, absolute.key);
    assert_eq!(absolute.source.id.as_str(), "rackforge.small.test.fader");
    let maps = [&rotary,&absolute].into_iter().map(|surface| {
        let id=&surface.package.driver_id;
        let map:controller_map::ControllerMap=serde_json::from_value(serde_json::json!({
            "schema_version":1,"controller_id":id,"controller_name":surface.source.name,
            "plugins":[{"plugin_id":"test.synth","plugin_name":"Synth","mappings":[
              {"id":"volume","input":{"id":"gain","name":"Gain","message":{"type":"control_change","controller":23}},"parameter_id":"level"}
            ]}]
        })).unwrap();
        (id.clone(),map)
    }).collect();
    let schema = level_schema();
    for instance in ["desktop.synth", "slot-a"] {
        let bind = |surface: &SurfaceProfile, overrides: &[ParameterLink]| {
            SurfaceBindings::new(surface, &maps, overrides).compile("test.synth", instance, &schema)
        };
        let links = bind(&rotary, &[]);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].source_key, rotary.key);
        assert_eq!(
            links[0].link.transform.relative,
            Some(RelativeEncoding::BinaryOffset)
        );
        let saved = std::slice::from_ref(&links[0].link);
        assert!(bind(&rotary, saved).is_empty());
        let independent = bind(&absolute, saved);
        assert_eq!(independent.len(), 1);
        assert_eq!(independent[0].source_key, absolute.key);
        assert_eq!(independent[0].link.transform.relative, None);
    }
}

#[test]
fn small_reconnect_keeps_new_source_when_old_connection_closes() {
    let mut active = ActiveSurfaces::default();
    let first = Arc::new(example_surface("test.keys", None));
    let second = Arc::new((*first).clone());
    assert!(active.attach(&first).unwrap());
    active.set_alternate_layer(&first, true);
    assert!(!active.attach(&first).unwrap());
    assert!(active.alternate_layer(&first));
    assert!(active.attach(&second).unwrap());
    active.set_alternate_layer(&first, true);
    assert!(!active.alternate_layer(&second));
    assert!(!active.detach(&first));
    let mut collision = example_surface("test.second", None);
    collision.key = first.key;
    assert!(active.attach(&Arc::new(collision)).is_err());
    assert_eq!(active.profiles().count(), 1);
    assert!(active.detach(&second));
    assert_eq!(active.profiles().count(), 0);
}
