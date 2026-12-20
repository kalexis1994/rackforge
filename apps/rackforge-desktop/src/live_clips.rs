//! Desktop translates SMALL gestures into the same commands as the session grid.
//! Only a sequencer snapshot may mark a clip as playing or queued.
use super::desktop_audio::DesktopAudio;
use rackforge_control_api::{SequencerCommand, SequencerQuantize, SequencerStatusV1};
use rackforge_surface_runtime::{
    Input,
    small::{Boundary, ClipAction, ClipLauncher, ClipSession, SmallScreen, Transport, Viewport},
};

pub(super) fn screen(
    audio: Option<&DesktopAudio>,
    cursor: &mut ClipLauncher,
    viewport: Viewport,
    input: Option<Input>,
) -> SmallScreen {
    let Some(audio) = audio else {
        return ClipLauncher::unavailable(viewport, "NO AUDIO");
    };
    let read = || audio.sequencer_status().map(project);
    let Ok(mut session) = read() else {
        return ClipLauncher::unavailable(viewport, "OFFLINE");
    };
    if let Some(input) = input
        && let Some(action) = cursor.apply_input(input, &session)
        && let Some(command) = command(action)
    {
        match audio.sequencer_command(command) {
            Ok(Ok(())) => match read() {
                Ok(updated) => session = updated,
                Err(_) => return ClipLauncher::unavailable(viewport, "OFFLINE"),
            },
            Ok(Err(_)) => return ClipLauncher::unavailable(viewport, "REJECTED"),
            Err(_) => return ClipLauncher::unavailable(viewport, "NO REPLY"),
        }
    }
    cursor.screen(viewport, session)
}

fn project(status: SequencerStatusV1) -> ClipSession {
    let mut session = ClipSession {
        transport: Transport {
            running: status.running,
            tenths: (status.tempo_bpm * 10.0).round() as u16,
            beats: status.beats_per_bar,
            unit: status.beat_unit,
            bar: status.bar,
            beat: status.beat_in_bar,
            phase: (status.beat_phase * 1000.0) as u16,
        },
        ..Default::default()
    };
    for (lane, state) in session.lanes.iter_mut().zip(status.lanes) {
        lane.active = usize::from(state.active_slot).min(lane.slots.len() - 1);
        for (target, name) in lane.slots.iter_mut().zip(state.slots) {
            *target = name;
        }
        lane.playing = state.playing;
        lane.queued = state.queued;
        lane.stopping = state.stopping;
        lane.muted = state.muted;
        lane.recording = state.capturing;
        lane.following = state.following;
    }
    session
}

fn quantize(at: Boundary) -> SequencerQuantize {
    match at {
        Boundary::Now => SequencerQuantize::Now,
        Boundary::Beat => SequencerQuantize::NextBeat,
        Boundary::Bar => SequencerQuantize::NextBar,
    }
}

fn command(action: ClipAction) -> Option<SequencerCommand> {
    Some(match action {
        ClipAction::Run(true) => SequencerCommand::TransportStart,
        ClipAction::Run(false) => SequencerCommand::TransportStop,
        ClipAction::Launch { lane, slot, at } => SequencerCommand::LaunchSlot {
            lane: lane as u8,
            slot: slot as u8,
            quantize: quantize(at),
        },
        ClipAction::Stop { lane, at } => SequencerCommand::StopLane {
            lane: lane as u8,
            quantize: quantize(at),
        },
        ClipAction::Mute { lane, muted } => SequencerCommand::SetLaneMuted {
            lane: lane as u8,
            muted,
        },
        ClipAction::SetTempo { tenths } => SequencerCommand::SetTempo {
            bpm: f64::from(tenths) / 10.0,
        },
        ClipAction::Leave => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rackforge_core::SequencerEngine;
    use rackforge_surface_runtime::Input::*;

    #[test]
    fn small_clips_launch_and_stop_obey_the_engine_clock() {
        use rackforge_core::sequencer::TICKS_PER_BEAT;
        use rackforge_performance_api::{FollowAction, PatternDefinition, PatternId};
        let mut engine = SequencerEngine::new(48000.0).unwrap();
        engine
            .apply(&SequencerCommand::LoadSlot {
                lane: 0,
                slot: 1,
                pattern: PatternDefinition {
                    id: PatternId::new("pattern.small").unwrap(),
                    name: "Bridge".into(),
                    length_ticks: 4 * TICKS_PER_BEAT,
                    notes: vec![],
                    view: Default::default(),
                    swing_percent: 50,
                    root_key: 48,
                    follow_after: 0,
                    follow_action: FollowAction::None,
                },
            })
            .unwrap();
        let mut cursor = ClipLauncher::default();
        let mut input = |engine: &mut SequencerEngine, gesture| {
            let session = project(engine.status());
            if let Some(command) = cursor.apply_input(gesture, &session).and_then(command) {
                engine.apply(&command).unwrap();
            }
        };
        let block = |engine: &mut SequencerEngine| {
            engine.render_block(12000, &mut vec![], &mut vec![], &mut vec![]);
        };
        input(&mut engine, Button1);
        block(&mut engine);
        for gesture in [EncoderPress, EncoderRight, EncoderPress] {
            input(&mut engine, gesture);
        }
        let queued = project(engine.status());
        assert_eq!(queued.lanes[0].active, 1);
        assert!(queued.lanes[0].queued);
        for _ in 0..6 {
            block(&mut engine);
        }
        assert!(!engine.status().lanes[0].playing);
        block(&mut engine);
        block(&mut engine);
        let playing = project(engine.status());
        assert!(playing.lanes[0].playing && !playing.lanes[0].queued);
        input(&mut engine, Button3);
        input(&mut engine, Button2);
        assert!(project(engine.status()).lanes[0].stopping);
        block(&mut engine);
        block(&mut engine);
        assert!(!engine.status().lanes[0].playing);
    }

    #[test]
    fn small_clips_tracks_the_engine_without_moving_the_capture_focus() {
        let mut engine = SequencerEngine::new(48000.0).unwrap();
        let mut cursor = ClipLauncher::default();
        for gesture in [
            EncoderRight,
            Button1,
            Button2,
            Button3,
            EncoderRight,
            Button3,
            EncoderPress,
        ] {
            let snapshot = project(engine.status());
            if let Some(command) = cursor.apply_input(gesture, &snapshot).and_then(command) {
                engine.apply(&command).unwrap();
            }
        }
        let status = engine.status();
        assert!(status.running);
        assert_eq!(status.focus_lane, 0);
        assert!(status.lanes[1].muted);
        assert_eq!(status.tempo_bpm, 121.1);
        assert_eq!(
            status.lanes[1].slots.len(),
            rackforge_surface_runtime::small::VARIATIONS
        );
        assert_eq!(project(status).transport.tenths, 1211);
    }
}
