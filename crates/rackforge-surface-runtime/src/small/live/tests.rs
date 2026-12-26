use super::*;
use crate::{
    Input, MenuCommand,
    small::{PixelFormat, StageHeader},
    tests::test_performance_snapshot,
};
use rackforge_performance_api::SongPartId;

fn show() -> Menu {
    let mut snapshot = test_performance_snapshot();
    let song = &mut snapshot.library.songs[0];
    for name in ["Verse", "Chorus", "Bridge"] {
        let mut part = song.parts[0].clone();
        part.id = SongPartId::new(format!("part.{}", name.to_lowercase())).unwrap();
        part.name = name.into();
        song.parts.push(part);
    }
    let mut menu = Menu::default();
    menu.sync_performance_snapshot(snapshot);
    menu.page = Page::Live;
    menu
}

#[test]
fn browsing_does_not_launch_or_predict_confirmation() {
    let mut menu = show();
    menu.page = Page::LiveSongParts;
    menu.live_performance.active = menu.focused_live_location();
    let original = menu.live_performance.active.clone();
    menu.apply_small_input(Input::Button3, |_| None);
    assert_eq!(menu.take_command(), None);
    let screen = menu.render_small();
    assert_eq!(screen.keys[0], SoftKey::Launch);
    assert!(screen.description().contains("Verse"));
    let location = menu.focused_live_location().unwrap();
    menu.apply_small_input(Input::EncoderPress, |_| None);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::ActivateLiveTarget { location })
    );
    assert_eq!(menu.live_performance.active, original);
    menu.apply_small_input(Input::Button4, |_| None);
    assert_eq!(menu.page, Page::LiveSongs);
    assert_eq!(menu.render_small().keys[0], SoftKey::Confirm);
}

#[test]
fn a_setlist_stops_at_both_ends_on_buttons_and_encoder() {
    let mut menu = show();
    menu.page = Page::LiveSetlistEntries;
    assert!(!menu.render_small().keys[1].enabled());
    for input in [Input::Button2, Input::EncoderLeft] {
        menu.apply_small_input(input, |_| None);
        assert_eq!(menu.live_setlist_entry_index, 0);
    }
    for _ in 0..4 {
        menu.apply_small_input(Input::EncoderRight, |_| None);
    }
    menu.apply_small_input(Input::Button3, |_| None);
    assert_eq!(menu.live_setlist_entry_index, 3);
    assert_eq!(menu.render_small().keys[2].light(), [0; 3]);
    assert_eq!(menu.take_command(), None);
}

#[test]
fn empty_collections_only_light_back() {
    for page in [Page::LiveRacks, Page::LiveSongs, Page::LiveSetlists] {
        let mut menu = Menu::default();
        menu.page = page;
        assert_eq!(
            menu.render_small().keys.map(SoftKey::enabled),
            [false, false, false, true]
        );
    }
}

#[test]
fn live_panels_fit_small_color_and_portrait_displays() {
    let mut menu = show();
    for (w, h) in [
        (64, 32),
        (80, 47),
        (128, 64),
        (192, 104),
        (140, 270),
        (320, 180),
        (480, 272),
    ] {
        let viewport = Viewport::new(w, h).unwrap();
        let mut frames = std::collections::BTreeSet::new();
        for (i, page) in [
            Page::Live,
            Page::Live,
            Page::Live,
            Page::LiveRacks,
            Page::LiveSongs,
            Page::LiveSongParts,
            Page::LiveSetlists,
            Page::LiveSetlistEntries,
        ]
        .into_iter()
        .enumerate()
        {
            menu.page = page;
            menu.live_index = i.min(2);
            menu.live_setlist_entry_index = 1;
            let mut screen = menu.render_small_with_interface(viewport, |_| None);
            screen.stage = Some(
                StageHeader::Live {
                    name: Some("Stage Piano".into()),
                }
                .sample(viewport, Default::default()),
            );
            let format = if w == 128 {
                PixelFormat::MonoPages
            } else {
                PixelFormat::Rgb888
            };
            let frame = screen.artwork().encode(format);
            if i < 3 {
                assert!(frames.insert(frame.clone()));
            }
            if let Some(dir) = std::env::var_os("RF_LIVE_PREVIEW") {
                std::fs::write(
                    std::path::PathBuf::from(dir).join(format!("{i}-{w}.raw")),
                    frame,
                )
                .unwrap();
            }
        }
    }
}
