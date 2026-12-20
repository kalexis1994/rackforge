use super::*;
use crate::small::{PixelFormat, gallery};
use Input::*;
use rackforge_performance_api::MAX_PATTERN_NOTES;

fn adjust(editor: &mut PatternEditor, field: Field, delta: i32) {
    let composer = editor.composer.as_mut().unwrap();
    composer.focus = composer
        .kind
        .fields()
        .iter()
        .position(|&f| f == field)
        .unwrap();
    for _ in 0..delta.unsigned_abs() {
        composer.adjust(delta.signum() as i8);
    }
}

fn planned(editor: &PatternEditor) -> plan::Plan {
    editor.composer.as_ref().unwrap().plan(editor.pattern())
}

#[test]
fn inversions_raise_low_notes_without_changing_the_draft_until_apply() {
    let mut editor = PatternEditor::composition_example(Generator::Chord);
    let original = editor.pattern().clone();
    adjust(&mut editor, Field::Inversion, 1);
    let plan = planned(&editor);
    assert_eq!(
        plan.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
        [63, 67, 70, 72]
    );
    assert_eq!(editor.pattern(), &original);
    editor.apply_input(Button4);
    assert_eq!(editor.pattern(), &original);
    assert!(editor.previous.is_empty());
    editor.open_composer(Generator::Chord);
    adjust(&mut editor, Field::Inversion, 1);
    editor.apply_input(Button1);
    assert_eq!(editor.pattern().notes, plan.notes);
    assert_eq!(editor.previous.len(), 1);
    editor.apply_input(Button2);
    editor.apply_input(EncoderLeft);
    editor.apply_input(EncoderPress);
    assert_eq!(editor.pattern(), &original);
}

#[test]
fn arpeggios_follow_the_selected_chord_and_do_not_repeat_turning_points() {
    let mut editor = PatternEditor::composition_example(Generator::Chord);
    adjust(&mut editor, Field::Quality, -3);
    adjust(&mut editor, Field::Duration, -3);
    editor.apply_input(Button1);
    let chord = editor.pattern().clone();
    editor.open_composer(Generator::Arpeggio);
    assert_eq!(
        editor.composer.as_ref().unwrap().value(Field::Quality),
        "STEP"
    );
    adjust(&mut editor, Field::Octaves, -1);
    let plan = planned(&editor);
    assert_eq!(plan.skipped, 1);
    assert_eq!(
        plan.notes.iter().take(6).map(|n| n.key).collect::<Vec<_>>(),
        [64, 67, 64, 60, 64, 67]
    );
    editor.apply_input(Button1);
    assert_eq!(&editor.pattern().notes[..3], &chord.notes);
    assert_eq!(&editor.pattern().notes[3..], &plan.notes);
}

#[test]
fn triplets_and_gate_use_integer_ticks_and_stop_at_pattern_end() {
    let mut editor = PatternEditor::composition_example(Generator::Arpeggio);
    adjust(&mut editor, Field::Rate, -1);
    adjust(&mut editor, Field::Gate, -5);
    let plan = planned(&editor);
    assert_eq!(plan.notes.len(), 12);
    assert_eq!(plan.notes[1].tick, 320);
    assert_eq!(plan.notes[1].duration_ticks, 160);
    for _ in 0..5 {
        adjust(&mut editor, Field::Rate, 1);
        adjust(&mut editor, Field::Length, 32);
        for note in planned(&editor).notes {
            assert!(note.tick + note.duration_ticks <= editor.pattern().length_ticks);
        }
    }
}

#[test]
fn euclidean_rotations_distribute_exact_hit_counts_across_every_length() {
    let mut editor = PatternEditor::composition_example(Generator::Euclidean);
    editor.draft.pattern.length_ticks = 32 * STEP;
    editor.open_composer(Generator::Euclidean);
    for length in 1..=32 {
        for pulses in 1..=length {
            let composer = editor.composer.as_mut().unwrap();
            composer.length = length;
            composer.pulses = pulses;
            composer.rotation = length - 1;
            let plan = planned(&editor);
            assert_eq!(plan.notes.len(), pulses as usize);
            let times: Vec<_> = plan.notes.iter().map(|n| n.tick / STEP).collect();
            assert!(times.contains(&u32::from(length - 1)));
            let gaps: Vec<_> = times
                .iter()
                .zip(times.iter().cycle().skip(1))
                .map(|(&a, &b)| (b + u32::from(length) - a) % u32::from(length))
                .collect();
            assert!(gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 1);
        }
    }
}

#[test]
fn occupied_notes_keep_their_channel_timing_and_locks() {
    let mut editor = PatternEditor::example();
    let index = editor.draft.selected().unwrap();
    let authored = &mut editor.draft.pattern.notes[index];
    authored.tick += 13;
    authored.channel = 9;
    let original = editor.pattern().clone();
    editor.open_composer(Generator::Chord);
    let plan = planned(&editor);
    assert_eq!(plan.skipped, 1);
    assert_eq!(plan.notes.len(), 3);
    assert!(
        plan.notes
            .iter()
            .all(|n| n.channel == 9 && n.tick == original.notes[index].tick)
    );
    editor.apply_input(Button1);
    assert_eq!(
        &editor.pattern().notes[..original.notes.len()],
        &original.notes
    );
    editor.pattern().validate().unwrap();
}

#[test]
fn invalid_ranges_and_full_patterns_cannot_commit_partial_notes() {
    let mut editor = PatternEditor::composition_example(Generator::Chord);
    adjust(&mut editor, Field::Root, 100);
    assert_eq!(planned(&editor).error, Some("MIDI RANGE"));
    assert!(!editor.screen(Viewport::KEYLAB).keys[0].enabled());
    editor.apply_input(Button1);
    assert!(editor.pattern().notes.is_empty());
    adjust(&mut editor, Field::Root, -67);
    let mut other = planned(&editor).notes[0].clone();
    other.channel = 2;
    editor.draft.pattern.notes = vec![other; MAX_PATTERN_NOTES - 2];
    assert_eq!(planned(&editor).error, Some("NOTE LIMIT"));
    editor.apply_input(Button1);
    assert_eq!(editor.pattern().notes.len(), MAX_PATTERN_NOTES - 2);
    assert!(editor.previous.is_empty());
}

#[test]
fn swing_preserves_note_positions_and_clamps_to_host_limits() {
    let mut editor = PatternEditor::example();
    let original = editor.pattern().clone();
    editor.open_composer(Generator::Swing);
    adjust(&mut editor, Field::Swing, 100);
    editor.apply_input(Button1);
    assert_eq!(editor.pattern().swing_percent, 75);
    assert_eq!(editor.pattern().notes, original.notes);
    editor.open_composer(Generator::Swing);
    adjust(&mut editor, Field::Swing, -90);
    editor.apply_input(Button1);
    assert_eq!(editor.pattern(), &original);
}

#[test]
fn gallery_tools_are_responsive_and_all_have_distinct_monochrome_previews() {
    for (w, h) in [
        (64, 32),
        (65, 33),
        (96, 40),
        (112, 55),
        (128, 64),
        (160, 80),
        (202, 103),
        (240, 128),
        (320, 240),
        (1024, 512),
    ] {
        let viewport = Viewport::new(w, h).unwrap();
        let mut images = std::collections::HashSet::new();
        for name in ["Chord", "Arpeggio", "Euclidean", "Swing"] {
            let mut demo = gallery::example(name);
            let screen = demo.screen(viewport);
            assert!(matches!(screen.body, Body::Composition(_)));
            let image = screen.artwork();
            assert!(images.insert(image.encode(PixelFormat::MonoPages)));
            assert_eq!(image.encode(PixelFormat::Rgb565Be).len(), w * h * 2);
            demo.apply_input(EncoderRight);
            assert_ne!(
                demo.screen(viewport)
                    .artwork()
                    .encode(PixelFormat::MonoPages),
                screen.artwork().encode(PixelFormat::MonoPages)
            );
            demo.apply_input(Button1);
            assert!(matches!(demo.screen(viewport).body, Body::Pattern(_)));
        }
    }
}
