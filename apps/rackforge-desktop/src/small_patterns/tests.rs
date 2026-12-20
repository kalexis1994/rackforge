//! Integration at the document boundary, without a physical audio or MIDI device.
use rackforge_control_api::{SequencerCommand, SequencerQuantize};
use rackforge_core::SequencerEngine;
use rackforge_surface_runtime::{
    Input::*,
    small::{Body, PatternWorkspace, Viewport},
};

fn open_tool(workspace: &mut PatternWorkspace, name: &str) {
    workspace.apply_input(Button2, &[], None);
    for _ in 0..20 {
        let Body::List {
            rows,
            selected,
            first,
            ..
        } = workspace.screen(Viewport::KEYLAB, &[]).body
        else {
            panic!("Expected the tool browser")
        };
        if rows[selected - first].label == name {
            workspace.apply_input(EncoderPress, &[], None);
            return;
        }
        workspace.apply_input(EncoderRight, &[], None);
    }
    panic!("Missing tool {name}")
}

#[test]
fn small_pattern_arpeggio_and_swing_reach_the_engine_on_the_expected_frames() {
    let mut workspace = PatternWorkspace::default();
    workspace.apply_input(EncoderPress, &[], None);
    open_tool(&mut workspace, "Arpeggio");
    workspace.apply_input(Button1, &[], None);
    open_tool(&mut workspace, "Swing");
    for _ in 0..15 {
        workspace.apply_input(EncoderRight, &[], None);
    }
    workspace.apply_input(Button1, &[], None);
    workspace.apply_input(Button4, &[], None);
    let pattern = workspace
        .apply_input(Button1, &[], None)
        .expect("Confirmed save");
    pattern.validate().unwrap();
    assert_eq!(pattern.swing_percent, 65);
    assert_eq!(pattern.notes.len(), 16);
    let mut engine = SequencerEngine::new(48000.0).unwrap();
    engine
        .apply(&SequencerCommand::QueuePattern {
            lane: 0,
            pattern,
            quantize: SequencerQuantize::Now,
        })
        .unwrap();
    engine.apply(&SequencerCommand::TransportStart).unwrap();
    let mut onsets = vec![];
    for block in 0..2 {
        let mut midi = Vec::with_capacity(rackforge_core::sequencer::MAX_EVENTS_PER_BLOCK);
        engine.render_block(12000, &mut midi, &mut vec![], &mut vec![]);
        onsets.extend(
            midi.iter()
                .filter(|event| event.data[0] & 0xf0 == 0x90 && event.data[2] > 0)
                .map(|event| (block * 12000 + event.frame, event.data[1])),
        );
    }
    // At 120 BPM a pair of sixteenths lasts 12,000 frames. Its second
    // note falls at 65 percent of that interval.
    assert_eq!(onsets, [(0, 60), (7800, 63), (12000, 67), (19800, 70)]);
}
