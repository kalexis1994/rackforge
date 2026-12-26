use super::synthesis::Reading;
use super::{
    Body, ComponentGallery, Control, Envelope, PixelFormat, Position, SoftKey, Stage, Viewport,
    Waveform, Widget,
};
use crate::{Input, Menu, MenuCommand, ProgramEditorValue};

use super::gallery::example;

fn focus(gallery: &ComponentGallery) -> Control {
    let Body::Controls(panel) = gallery.screen(Viewport::KEYLAB).body else {
        panic!("Expected a control")
    };
    panel.focused().clone()
}

#[test]
fn envelope_uses_whole_group_even_across_bank_boundaries() {
    let mut gallery = example("Envelope");
    for stage in [Stage::Attack, Stage::Decay, Stage::Sustain, Stage::Release] {
        let original = focus(&gallery);
        assert_eq!(
            original.widget,
            Widget::Envelope(Envelope {
                attack_ms: Some(120),
                decay_ms: Some(320),
                sustain: Some(Position::from_fraction(0.58)),
                release_ms: Some(640),
                focus: stage,
            })
        );
        gallery.apply_input(Input::EncoderPress);
        gallery.apply_input(Input::EncoderRight);
        let changed = focus(&gallery);
        assert_ne!(original.widget, changed.widget);
        for (w, h) in [
            (64, 32),
            (69, 48),
            (96, 55),
            (100, 56),
            (128, 64),
            (240, 128),
            (320, 240),
        ] {
            let frame = gallery.screen(Viewport::new(w, h).unwrap());
            assert_eq!(frame.keys, SoftKey::EDIT);
            let Body::Controls(ref panel) = frame.body else {
                panic!()
            };
            assert_eq!(panel.focused(), &changed);
            let art = frame.artwork();
            for format in [
                PixelFormat::Rgb888,
                PixelFormat::Rgb565Be,
                PixelFormat::MonoPages,
            ] {
                assert_eq!(art.encode(format).len(), format.frame_bytes(frame.viewport));
            }
        }
        gallery.apply_input(Input::Button4);
        assert_eq!(focus(&gallery), original);
        gallery.apply_input(Input::EncoderRight);
    }
    gallery.apply_input(Input::EncoderPress);
    gallery.apply_input(Input::EncoderRight);
    gallery.apply_input(Input::EncoderPress);
    assert_eq!(focus(&gallery).value, "130 ms");
    gallery.apply_input(Input::Button4);
    gallery.apply_input(Input::Button1);
    assert_eq!(focus(&gallery).value, "130 ms");
}

#[test]
fn oscillator_choices_are_distinct_in_one_bit_without_their_labels() {
    let mut gallery = example("Waveform");
    gallery.apply_input(Input::EncoderLeft);
    let mut shapes = Vec::new();
    for expected in [
        Waveform::Sine,
        Waveform::Saw,
        Waveform::Square,
        Waveform::Triangle,
    ] {
        let actual = focus(&gallery);
        assert_eq!(actual.widget, Widget::Waveform(expected));
        let mut frame = gallery.screen(Viewport::KEYLAB);
        let Body::Controls(ref mut panel) = frame.body else {
            panic!()
        };
        panel.visible[0].value = "same".into();
        let mono = frame.artwork().encode(PixelFormat::MonoPages);
        assert!(!shapes.contains(&mono));
        shapes.push(mono);
        gallery.apply_input(Input::EncoderRight);
    }
    gallery.apply_input(Input::Button4);
    gallery.apply_input(Input::Button1);
    assert_eq!(focus(&gallery).widget, Widget::Waveform(Waveform::Saw));
}

#[test]
fn only_recognized_groups_and_units_get_a_specialized_picture() {
    let mut fields = [
        ("layer.a.amp.attack", 0.23, "s"),
        ("layer.a.amp.decay", 300.0, "ms"),
        ("layer.a.amp.sustain", 0.45, "x"),
        ("layer.a.amp.release", 0.5, "s"),
    ];
    fn resolve(fields: &[(&str, f64, &str)]) -> Option<Envelope> {
        Envelope::resolve(
            fields[0].0,
            fields.iter(),
            |f| f.0,
            |f| {
                Some(Reading {
                    value: Some(f.1),
                    unit: f.2,
                })
            },
        )
    }
    assert_eq!(resolve(&fields).unwrap().attack_ms, Some(230));
    assert!(resolve(&fields[..3]).is_none());
    fields[1].2 = "Hz";
    assert!(resolve(&fields).is_none());
    fields[1] = ("layer.b.amp.decay", 0.23, "s");
    assert!(resolve(&fields).is_none());
    assert!(Waveform::choice("preset", ["sine", "triangle"].into_iter(), 0).is_none());
    assert!(Waveform::choice("wave", ["sine", "custom"].into_iter(), 0).is_none());
}

fn program() -> Menu {
    let mut menu = Menu::default();
    menu.sync_program_edit(
        Some(crate::tests::draft(17, "dls.b00000000.p00000000")),
        Some(7),
    );
    menu
}

#[test]
fn program_editor_projects_inherited_stages_and_the_real_preview_command() {
    let mut menu = program();
    assert!(matches!(menu.render_small().body, Body::List { .. }));
    for input in [
        Input::EncoderRight,
        Input::EncoderPress,
        Input::EncoderRight,
        Input::EncoderPress,
    ] {
        menu.apply_input(input);
    }
    let before = menu.render_small();
    let Body::Controls(ref view) = before.body else {
        panic!("Expected envelope")
    };
    assert!(matches!(
        view.focused().widget,
        Widget::Envelope(Envelope {
            attack_ms: None,
            ..
        })
    ));
    assert_eq!(view.focused().value, "INHERIT");
    menu.apply_input(Input::EncoderPress);
    menu.apply_input(Input::EncoderRight);
    let screen = menu.render_small();
    let Body::Controls(ref panel) = screen.body else {
        panic!()
    };
    assert!(matches!(
        panel.focused().widget,
        Widget::Envelope(Envelope {
            attack_ms: Some(10),
            ..
        })
    ));
    assert_eq!(screen.keys, SoftKey::EDIT);
    assert_ne!(
        before.artwork().encode(PixelFormat::MonoPages),
        screen.artwork().encode(PixelFormat::MonoPages)
    );
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::EditProgramDraftField {
            draft_id: 17,
            field_id: "layer.a.amp.attack".into(),
            value: ProgramEditorValue::Integer(1),
            preview: true
        })
    );
    menu.apply_input(Input::Button4);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::RestoreProgramDraftPreview { draft_id: 17 })
    );
    assert_eq!(menu.render_small(), before);
}

#[test]
fn disabled_program_fields_are_inert_and_save_stays_explicit() {
    let mut menu = program();
    for _ in 0..3 {
        menu.apply_input(Input::EncoderRight);
    }
    menu.apply_input(Input::EncoderPress);
    assert_eq!(menu.render_small().keys[0], SoftKey::Unavailable);
    menu.apply_input(Input::EncoderPress);
    assert_eq!(menu.take_command(), None);
    menu.apply_input(Input::Button4);
    menu.apply_input(Input::EncoderRight);
    menu.apply_input(Input::EncoderRight);
    assert!(menu.render_small().description().contains("SAVE"));
    assert_eq!(menu.take_command(), None);
    menu.apply_input(Input::Button1);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SaveProgramDraft { draft_id: 17 })
    );
}

#[test]
fn inactive_layers_keep_their_enable_switch_and_correct_command() {
    let mut menu = program();
    for input in [
        Input::EncoderRight,
        Input::EncoderRight,
        Input::EncoderPress,
    ] {
        menu.apply_input(input);
    }
    let frame = menu.render_small();
    let Body::Controls(panel) = frame.body else {
        panic!("Expected enable switch")
    };
    assert_eq!(panel.focused().widget, Widget::Toggle { on: false });
    assert_eq!(frame.keys[0], SoftKey::Confirm);
    menu.apply_input(Input::EncoderPress);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::EditProgramDraftField {
            draft_id: 17,
            field_id: "layer.b.enabled".into(),
            value: ProgramEditorValue::Boolean(true),
            preview: false
        })
    );
}

#[test]
fn ordinary_choice_and_numeric_editors_follow_the_draft() {
    let mut menu = program();
    for input in [
        Input::EncoderRight,
        Input::EncoderPress,
        Input::EncoderRight,
        Input::EncoderRight,
        Input::EncoderRight,
        Input::EncoderPress,
        Input::EncoderPress,
        Input::EncoderRight,
    ] {
        menu.apply_input(input);
    }
    let Body::Controls(frame) = menu.render_small().body else {
        panic!("Expected mode selector")
    };
    assert_eq!(
        frame.focused().widget,
        Widget::Selector {
            selected: 1,
            count: 3
        }
    );
    for input in [Input::Button4, Input::EncoderRight, Input::EncoderPress] {
        menu.apply_input(input);
    }
    assert!(matches!(menu.render_small().body,Body::Message{ref second,..} if second=="INHERIT"));
    menu.apply_input(Input::EncoderRight);
    let Body::Controls(frame) = menu.render_small().body else {
        panic!("Expected rate knob")
    };
    assert!(matches!(frame.focused().widget, Widget::Knob { .. }));
}
