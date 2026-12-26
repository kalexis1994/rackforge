use super::*;
use crate::small::{PixelFormat, gallery::example};
use Input::*;
use std::time::Duration;

#[test]
fn browsing_wraps_and_launch_only_accepts_loaded_slots() {
    let mut session = ClipSession::default();
    let mut cursor = ClipLauncher::default();
    let last = session.lanes.len() - 1;
    session.lanes[last].slots[3] = Some("Solo".into());
    for input in [EncoderLeft, EncoderPress, EncoderPress, Button1, Button2] {
        assert_eq!(cursor.apply_input(input, &session), None);
    }
    let keys = cursor.screen(Viewport::KEYLAB, session.clone()).keys;
    assert!(!keys[0].enabled() && !keys[1].enabled());
    cursor.apply_input(EncoderLeft, &session);
    for at in [Boundary::Bar, Boundary::Beat, Boundary::Now, Boundary::Bar] {
        assert_eq!(
            cursor.apply_input(EncoderPress, &session),
            Some(ClipAction::Launch {
                lane: last,
                slot: 3,
                at
            })
        );
        assert!(!session.lanes[last].playing);
        session.lanes[last].queued = true;
        assert_eq!(
            cursor.apply_input(Button2, &session),
            Some(ClipAction::Stop { lane: last, at })
        );
        cursor.apply_input(Button3, &session);
    }
}

#[test]
fn tempo_is_a_bounded_draft_and_cancel_never_writes_a_value() {
    let mut session = ClipSession::default();
    let mut cursor = ClipLauncher::default();
    for input in [
        Button3,
        EncoderLeft,
        Button2,
        Button4,
        Button3,
        EncoderRight,
        Button3,
    ] {
        assert_eq!(cursor.apply_input(input, &session), None);
    }
    assert_eq!(
        cursor.apply_input(EncoderPress, &session),
        Some(ClipAction::SetTempo { tenths: 1211 })
    );
    for (initial, gesture, limit) in [(203, EncoderLeft, 200), (3999, EncoderRight, 4000)] {
        session.transport.tenths = initial;
        cursor.apply_input(Button3, &session);
        cursor.apply_input(gesture, &session);
        assert_eq!(
            cursor.apply_input(Button1, &session),
            Some(ClipAction::SetTempo { tenths: limit })
        );
    }
    cursor.apply_input(Button3, &session);
    assert_eq!(cursor.apply_input(Button1, &session), None);
}

#[test]
fn gallery_honors_bar_boundaries_and_freezes_pending_launches_on_pause() {
    let mut gallery = example("Clips");
    gallery.advance_to(Duration::ZERO);
    gallery.advance_to(Duration::from_millis(400));
    for input in [EncoderPress, EncoderRight, EncoderPress, Button4, Button1] {
        gallery.apply_input(input);
    }
    let paused = gallery.screen(Viewport::KEYLAB);
    assert!(!paused.is_animated());
    assert!(paused.description().contains("QUEUED"));
    gallery.advance_to(Duration::from_millis(7400));
    assert_eq!(gallery.screen(Viewport::KEYLAB), paused);
    gallery.apply_input(Button1);
    gallery.advance_to(Duration::from_millis(8900));
    assert!(
        gallery
            .screen(Viewport::KEYLAB)
            .description()
            .contains("QUEUED")
    );
    gallery.advance_to(Duration::from_millis(9000));
    let playing = gallery.screen(Viewport::KEYLAB);
    assert!(playing.description().contains("PLAYING"));
    assert!(playing.description().contains("Shuffle"));
    assert!(playing.description().contains("bar 2 beat 1"));
    gallery.apply_input(Button4);
    assert_eq!(gallery.screen(Viewport::KEYLAB).title, "COMPONENTS");
}

#[test]
fn state_symbols_and_cursor_survive_one_bit_encoding() {
    let mut session = ClipSession::default();
    session.transport.running = true;
    session.lanes[0].slots[0] = Some("Break".into());
    let mut cursor = ClipLauncher::default();
    let render = |cursor: &ClipLauncher, s: &ClipSession| {
        cursor
            .screen(Viewport::KEYLAB, s.clone())
            .artwork()
            .encode(PixelFormat::MonoPages)
    };
    let mut symbols = std::collections::HashSet::new();
    for i in 0..7 {
        let lane = &mut session.lanes[0];
        lane.playing = i == 1;
        lane.queued = i == 2;
        lane.stopping = i == 3;
        lane.muted = i == 4;
        lane.recording = i == 5;
        lane.following = i == 6;
        assert!(symbols.insert(render(&cursor, &session)));
    }
    cursor.apply_input(EncoderPress, &session);
    let selected = render(&cursor, &session);
    cursor.apply_input(EncoderRight, &session);
    assert_ne!(selected, render(&cursor, &session));
}

#[test]
fn all_pages_fit_short_screens_odd_sizes_and_large_bar_numbers() {
    let mut session = ClipSession {
        transport: Transport {
            running: true,
            tenths: 4000,
            beats: 32,
            unit: 32,
            bar: u64::MAX,
            beat: 32,
            phase: 999,
        },
        ..Default::default()
    };
    session.lanes[0].slots[0] = Some("A long variation name".into());
    let mut cursor = ClipLauncher::default();
    for input in [Button2, EncoderPress, EncoderRight, Button4, Button3] {
        cursor.apply_input(input, &session);
        for (width, height) in [
            (64, 32),
            (65, 33),
            (83, 39),
            (94, 46),
            (96, 48),
            (100, 55),
            (116, 60),
            (128, 64),
            (144, 72),
            (160, 82),
            (168, 88),
            (184, 90),
            (240, 128),
            (287, 175),
            (288, 176),
            (320, 240),
            (1024, 512),
        ] {
            let viewport = Viewport::new(width, height).unwrap();
            let screen = cursor.screen(viewport, session.clone());
            let art = screen.artwork();
            for format in [
                PixelFormat::MonoPages,
                PixelFormat::Rgb565Be,
                PixelFormat::Rgb888,
            ] {
                assert_eq!(art.encode(format).len(), format.frame_bytes(viewport));
            }
        }
    }
}
