use super::*;
use crate::{
    Menu, Page,
    small::{ControlFeedback, PixelFormat, gallery::example},
    tests::test_performance_snapshot,
};
use rackforge_session_api::{
    MasterPan, PluginInstanceState, RackForgeParameterValue, SessionId, SoundSummary,
};

fn session() -> SessionState {
    SessionState::new(SessionId::new("test.stage").unwrap())
}

fn play_header() -> StageHeader {
    StageHeader::Play {
        plugin: "RF-106".into(),
        short_name: "RF-106".into(),
        sound: Some("A13 Trumpet".into()),
    }
}

#[test]
fn session_instance_and_confirmed_preset_take_precedence_over_browsing() {
    let mut state = session();
    let library = test_performance_snapshot().library;
    state.active_mode = SurfaceMode::Play;
    let id = InstanceId::new("play.synth").unwrap();
    state.active_instance_id = Some(id.clone());
    state.instances.push(PluginInstanceState {
        instance_id: id.clone(),
        plugin_id: "synth".into(),
        plugin_name: "RF-106".into(),
        plugin_short_name: "RF-106".into(),
        config_available: false,
        effect: false,
        ui_layouts: vec![],
        banks: vec![],
        sounds: vec![SoundSummary {
            id: "trumpet".into(),
            name: "A13 Trumpet".into(),
            bank: None,
            detail: None,
            category: None,
            tags: vec![],
            editable: false,
        }],
        selected_sound_id: Some("trumpet".into()),
    });
    assert_eq!(
        StageHeader::from_session(&state, &library, |_| None),
        play_header()
    );
    let saved = StageHeader::from_session(&state, &library, |active| {
        assert_eq!(*active, id);
        Some("Sunday Lead")
    });
    assert_eq!(saved.description(), "PLAY  RF-106  Sunday Lead");
    state.active_mode = SurfaceMode::Idle;
    assert_eq!(
        StageHeader::from_session(&state, &library, |_| unreachable!()),
        StageHeader::Idle
    );
}

#[test]
fn active_location_resolves_direct_racks_songs_and_setlist_entries() {
    let mut state = session();
    let snapshot = test_performance_snapshot();
    state.live = snapshot.live;
    let library = snapshot.library;
    let title = |state: &SessionState| {
        StageHeader::from_session(state, &library, |_| unreachable!()).description()
    };
    assert_eq!(title(&state), "LIVE  Stage Piano");
    let song = &library.songs[0];
    let part_id = song.parts[0].id.clone();
    state.live.active = Some(LiveLocation::Song {
        song_id: song.id.clone(),
        part_id: part_id.clone(),
    });
    assert_eq!(title(&state), "LIVE  Opener / Intro");
    let setlist = &library.setlists[0];
    state.live.active = Some(LiveLocation::Setlist {
        setlist_id: setlist.id.clone(),
        entry_id: setlist.entries[0].id.clone(),
        part_id,
    });
    assert_eq!(title(&state), "LIVE  Opener / Intro");
    state.live.active = None;
    state.live.active_rack_id = None;
    assert_eq!(title(&state), "LIVE  NO RACK");
}

#[test]
fn header_pixels_survive_page_changes_overlays_and_parameter_feedback() {
    let home = Menu::default();
    let menu = Menu {
        page: Page::Config,
        ..Menu::default()
    };
    let modal = example("Unsaved");
    for (width, height) in [
        (64, 32),
        (96, 40),
        (64, 41),
        (64, 42),
        (128, 64),
        (170, 87),
        (240, 128),
        (288, 176),
        (321, 245),
        (1024, 512),
    ] {
        let viewport = Viewport::new(width, height).unwrap();
        let staged = |mut screen: crate::small::SmallScreen| {
            screen.stage = Some(play_header().sample(viewport, std::time::Duration::ZERO));
            screen
        };
        let first = staged(home.render_small_for(viewport));
        let mut second = staged(menu.render_small_for(viewport));
        let alert = staged(modal.screen(viewport));
        let original = second.artwork().encode(PixelFormat::Rgb888);
        second.feedback = Some(ControlFeedback::master(RackForgeParameterValue::MasterPan(
            MasterPan::CENTER,
        )));
        let after = second.artwork().encode(PixelFormat::Rgb888);
        assert_ne!(original, after);
        let grid = viewport.layout();
        let start = context_width(grid.width) * grid.scale * 3;
        let status = grid.top * grid.scale * width * 3;
        for screen in [first, second, alert] {
            let art = screen.artwork();
            let rgb = art.encode(PixelFormat::Rgb888);
            for (row, expected) in rgb[..status]
                .chunks_exact(width * 3)
                .zip(original.chunks_exact(width * 3))
            {
                assert_eq!(&row[start..], &expected[start..]);
            }
            assert_eq!(rgb.len(), width * height * 3);
            assert_eq!(
                art.encode(PixelFormat::MonoPages).len(),
                width * height.div_ceil(8)
            );
            assert!(screen.description().contains("A13 Trumpet"));
        }
    }
}

#[test]
fn large_status_text_is_antialiased_and_stays_inside_its_window() {
    use std::time::Duration;
    for (width, height) in [
        (192, 104),
        (241, 129),
        (288, 176),
        (480, 272),
        (800, 480),
        (1024, 512),
    ] {
        let viewport = Viewport::new(width, height).unwrap();
        let grid = viewport.layout();
        let left = (context_width(grid.width) + 5) * grid.scale;
        let right = (grid.width - grid.top - 2) * grid.scale;
        let bottom = grid.top * grid.scale;
        let status = StageHeader::Live {
            name: Some(
                "Órgano del teatro · Instrumental / Second movement / Final reprise · Largo".into(),
            ),
        };
        let render = |ms| {
            let mut screen = Menu::default().render_small_for(viewport);
            screen.stage = Some(status.clone().sample(viewport, Duration::from_millis(ms)));
            screen.artwork()
        };
        let first = render(0);
        let next = render(2500);
        assert!(first.edges.iter().any(
            |edge| edge.index < width * bottom && (left..right).contains(&(edge.index % width))
        ));
        assert_ne!(
            first.encode(PixelFormat::MonoPages),
            next.encode(PixelFormat::MonoPages)
        );
        for (format, channels) in [(PixelFormat::Rgb888, 3), (PixelFormat::Rgb565Be, 2)] {
            let a = first.encode(format);
            let b = next.encode(format);
            assert_ne!(a, b);
            let stride = width * channels;
            assert!(a[bottom * stride..] == b[bottom * stride..]);
            for (a, b) in a
                .chunks_exact(stride)
                .zip(b.chunks_exact(stride))
                .take(bottom)
            {
                assert_eq!(&a[..left * channels], &b[..left * channels]);
                assert_eq!(&a[right * channels..], &b[right * channels..]);
            }
        }
    }
}

#[test]
fn long_status_moves_only_between_the_context_and_the_mode_badge() {
    use std::time::Duration;
    let viewport = Viewport::new(128, 64).unwrap();
    let mut screen = Menu::default().render_small_for(viewport);
    let original = screen.artwork().encode(PixelFormat::Rgb888);
    let mut first = None::<Vec<u8>>;
    for (time, offset) in [
        (0, 0),
        (1200, 0),
        (2400, 24),
        (3600, 48),
        (4800, 48),
        (6000, 24),
        (7200, 0),
    ] {
        let strip = play_header().sample(viewport, Duration::from_millis(time));
        assert_eq!(strip.offset, offset);
        screen.stage = Some(strip);
        let pixels = screen.artwork().encode(PixelFormat::Rgb888);
        let reference = first.get_or_insert_with(|| pixels.clone());
        assert_eq!(pixels == *reference, offset == 0);
        let top = viewport.layout().top;
        assert_eq!(&pixels[top * 384..], &original[top * 384..]);
        let (rows, _) = pixels.as_chunks::<384>();
        let (reference_rows, _) = reference.as_chunks::<384>();
        for (row, start) in rows.iter().zip(reference_rows).take(top) {
            assert_eq!(&row[..55 * 3], &start[..55 * 3]);
            assert_eq!(&row[114 * 3..], &start[114 * 3..]);
        }
    }
}

#[test]
fn proportional_status_travel_depends_on_the_glyphs_not_the_character_count() {
    use std::time::Duration;
    for (width, height) in [(240, 128), (480, 272)] {
        let viewport = Viewport::new(width, height).unwrap();
        let sample = |glyph: &str, seconds| {
            StageHeader::Live {
                name: Some(glyph.repeat(19)),
            }
            .sample(viewport, Duration::from_secs(seconds))
        };
        assert_eq!(sample("i", 0), sample("i", 2));
        assert_ne!(sample("W", 0), sample("W", 2));
    }
}

#[test]
fn exact_fit_stays_still_and_large_displays_use_the_full_name() {
    use std::time::Duration;
    let viewport = Viewport::new(128, 64).unwrap();
    let stage = StageHeader::Play {
        plugin: "RackForge Seven".into(),
        short_name: "RF-7".into(),
        sound: Some("Brass".into()),
    };
    assert_eq!(stage.label(59), "RF-7|Brass");
    assert_eq!(stage.label(155), "RackForge Seven|Brass");
    assert_eq!(
        stage.clone().sample(viewport, Duration::ZERO),
        stage.sample(viewport, Duration::from_secs(2))
    );
}
