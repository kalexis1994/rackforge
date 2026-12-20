use super::*;
use crate::small::{Body, PixelFormat, gallery};
use Input::*;
use rackforge_performance_api::{MAX_NOTE_LOCKS, MAX_PATTERN_TICKS, ParameterLockSpec};

fn play(editor: &mut PatternEditor, gestures: &[Input]) {
    for &input in gestures {
        assert!(!editor.apply_input(input));
    }
}

fn tool(editor: &mut PatternEditor, name: &str) {
    play(editor, &[Button2]);
    for _ in 0..16 {
        let Body::List {
            rows,
            first,
            selected,
            ..
        } = editor.screen(Viewport::KEYLAB).body
        else {
            panic!("Tools menu expected")
        };
        if rows[selected - first].label == name {
            play(editor, &[EncoderPress]);
            return;
        }
        play(editor, &[EncoderRight]);
    }
    panic!("Missing {name}")
}

#[test]
fn lenses_share_one_note_and_preserve_unrelated_metadata() {
    let mut editor = PatternEditor::example();
    let index = editor.draft.selected().unwrap();
    let note = &mut editor.draft.pattern.notes[index];
    note.tick += 21;
    note.channel = 8;
    note.probability = 44;
    let mut expected = editor.pattern().clone();
    expected.notes[index].key += 1;
    expected.notes[index].velocity -= 1;
    play(
        &mut editor,
        &[
            Button3,
            EncoderPress,
            EncoderRight,
            EncoderPress,
            Button3,
            Button1,
            Button2,
            Button1,
        ],
    );
    assert_eq!(editor.pattern(), &expected);
    play(&mut editor, &[Button3, EncoderPress, EncoderRight, Button4]);
    assert_eq!(editor.pattern(), &expected);
    tool(&mut editor, "Undo");
    assert_eq!(editor.pattern().notes[index].velocity, 104);
    tool(&mut editor, "Redo");
    assert_eq!(editor.pattern(), &expected);
}

#[test]
fn inserting_and_cancelling_a_voice_keeps_the_rest_of_the_chord() {
    let mut editor = PatternEditor::example();
    let initial = editor.pattern().clone();
    tool(&mut editor, "Add note");
    play(&mut editor, &[EncoderRight, Button4]);
    assert_eq!(editor.pattern(), &initial);
    tool(&mut editor, "Add note");
    play(&mut editor, &[EncoderRight, EncoderPress]);
    assert_eq!(editor.draft.indices().count(), 2);
    tool(&mut editor, "Next note");
    assert_eq!(editor.draft.voice, 0);
    tool(&mut editor, "Next note");
    play(&mut editor, &[Button1]);
    assert_eq!(editor.pattern(), &initial);
    play(
        &mut editor,
        &[EncoderRight, Button3, EncoderPress, EncoderRight, Button4],
    );
    assert_eq!(editor.pattern(), &initial);
}

#[test]
fn bounded_values_and_partial_last_step_remain_valid() {
    let mut pattern = PatternEditor::example().pattern().clone();
    pattern.notes.clear();
    pattern.length_ticks = MAX_PATTERN_TICKS - STEP + 1;
    let mut editor = PatternEditor::new(pattern, None).unwrap();
    play(&mut editor, &[EncoderLeft, Button1]);
    assert_eq!(editor.pattern().notes[0].duration_ticks, 1);
    for (lens, expected) in [(PatternLens::Piano, 0), (PatternLens::Velocity, 1)] {
        editor.select_view(lens);
        play(&mut editor, &[EncoderPress]);
        play(&mut editor, &[EncoderLeft; 140]);
        play(&mut editor, &[EncoderPress]);
        let note = &editor.pattern().notes[0];
        assert_eq!(
            if lens == PatternLens::Piano {
                note.key
            } else {
                note.velocity
            },
            expected
        );
        editor.pattern().validate().unwrap();
    }
    editor.select_view(PatternLens::Automation);
    assert!(!editor.screen(Viewport::KEYLAB).keys[0].enabled());
}

#[test]
fn curve_preview_and_fill_respect_log_travel_and_do_not_add_notes() {
    let mut editor = PatternEditor::example();
    editor.select_view(PatternLens::Automation);
    let initial = editor.pattern().clone();
    assert_eq!(Curve::Hold.sample(0, 1000, 0.5), 0);
    assert_eq!(Curve::Linear.sample(0, 1000, 0.25), 250);
    assert_eq!(Curve::Smooth.sample(0, 1000, 0.25), 156);
    tool(&mut editor, "Fill curve");
    let notes = &editor.pattern().notes;
    assert_eq!(notes.len(), initial.notes.len());
    assert!(notes.iter().all(|note| note.locks.len() == 1));
    let midpoint = notes[1].locks[0].value;
    assert!((midpoint - (0.22f64 * 12.0).sqrt()).abs() < 0.02);
    assert_eq!(notes[0], initial.notes[0]);
    tool(&mut editor, "Undo");
    assert_eq!(editor.pattern(), &initial);
    tool(&mut editor, "Clear point");
    assert!(editor.pattern().notes[3].locks.is_empty());
    tool(&mut editor, "Parameter");
    play(
        &mut editor,
        &[
            EncoderRight,
            EncoderPress,
            EncoderPress,
            EncoderRight,
            EncoderPress,
        ],
    );
    assert_eq!(
        editor.pattern().notes[3].locks[0],
        ParameterLockSpec {
            parameter: 1,
            value: 66.0
        }
    );
}

#[test]
fn lock_limit_rejects_entire_fill_without_partial_changes() {
    let mut editor = PatternEditor::example();
    editor.select_view(PatternLens::Automation);
    editor.draft.pattern.notes[5].locks = (1..=MAX_NOTE_LOCKS as u32)
        .map(|parameter| ParameterLockSpec {
            parameter,
            value: 1.0,
        })
        .collect();
    let initial = editor.pattern().clone();
    tool(&mut editor, "Fill curve");
    assert_eq!(editor.pattern(), &initial);
    assert!(
        editor
            .screen(Viewport::KEYLAB)
            .description()
            .contains("LOCK LIMIT")
    );
}

#[test]
fn workspace_requires_confirmation_and_keeps_the_draft_after_conflicts() {
    let mut workspace = PatternWorkspace::default();
    let mut library = vec![PatternEditor::example().pattern().clone()];
    for gesture in [EncoderPress, Button1, Button4, Button4, Button4] {
        assert!(workspace.apply_input(gesture, &library, None).is_none());
    }
    assert!(matches!(
        workspace.screen(Viewport::KEYLAB, &library).body,
        Body::Modal(_)
    ));
    library[0].name = "Changed".into();
    assert!(
        workspace
            .apply_input(EncoderPress, &library, None)
            .is_none()
    );
    assert!(
        workspace
            .screen(Viewport::KEYLAB, &library)
            .description()
            .contains("DRAFT KEPT")
    );
    workspace.apply_input(Button1, &library, None);
    library[0].name = "Afterglow".into();
    workspace.apply_input(Button4, &library, None);
    let saved = workspace.apply_input(Button1, &library, None).unwrap();
    assert_eq!(saved.notes.len() + 1, library[0].notes.len());
    workspace.complete_save(false);
    workspace.apply_input(Button1, &library, None);
    assert!(matches!(
        workspace.screen(Viewport::KEYLAB, &library).body,
        Body::Pattern(_)
    ));
}

#[test]
fn new_patterns_have_unique_ids_and_can_be_discarded() {
    let mut workspace = PatternWorkspace::default();
    workspace.apply_input(EncoderPress, &[], None);
    workspace.apply_input(Button4, &[], None);
    let first = workspace.apply_input(Button1, &[], None).unwrap();
    first.validate().unwrap();
    let library = vec![first];
    workspace.complete_save(true);
    for gesture in [Button1, EncoderRight, Button1, Button4] {
        assert!(workspace.apply_input(gesture, &library, None).is_none());
    }
    let second = workspace.apply_input(Button1, &library, None).unwrap();
    assert_ne!(library[0].id, second.id);
    workspace.complete_save(true);
    for gesture in [Button1, Button1, Button4, Button2, Button1] {
        assert!(workspace.apply_input(gesture, &library, None).is_none());
    }
    assert!(matches!(
        workspace.screen(Viewport::KEYLAB, &library).body,
        Body::List { .. }
    ));
}

#[test]
fn gallery_renders_distinct_pages_in_each_format_across_breakpoints() {
    let mut gallery = gallery::example("Steps");
    for (w, h) in [
        (64, 32),
        (65, 33),
        (95, 39),
        (100, 41),
        (111, 49),
        (112, 56),
        (128, 64),
        (144, 75),
        (160, 80),
        (180, 90),
        (240, 128),
        (248, 142),
        (288, 176),
        (320, 240),
        (1024, 512),
    ] {
        let viewport = Viewport::new(w, h).unwrap();
        let mut images = std::collections::HashSet::new();
        for _ in 0..4 {
            let screen = gallery.screen(viewport);
            let Body::Pattern(frame) = &screen.body else {
                panic!()
            };
            assert_eq!(frame.step, 4);
            let artwork = screen.artwork();
            for format in [
                PixelFormat::MonoPages,
                PixelFormat::Rgb565Be,
                PixelFormat::Rgb888,
            ] {
                let pixels = artwork.encode(format);
                assert_eq!(pixels.len(), format.frame_bytes(viewport));
                if format == PixelFormat::MonoPages {
                    assert!(images.insert(pixels));
                }
            }
            gallery.apply_input(Button3);
        }
    }
}
