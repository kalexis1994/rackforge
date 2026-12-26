use super::*;
use crate::{
    Input, MenuCommand, Page, PlayPlugin,
    small::{Change, PixelFormat, RetainedSurface},
};

const TRIANGLE: &str = r#"<svg viewBox="0 0 20 20"><path d="M1 1L19 10L1 19Z"/></svg>"#;

fn instruments() -> Vec<PlayPlugin> {
    vec![
        PlayPlugin::new("a", "synth", "First synth")
            .with_symbol(PlaySymbol::from_svg(None, Some(TRIANGLE), None).unwrap()),
        PlayPlugin::new("b", "piano", "Concert Grand"),
    ]
}

fn play_menu() -> Menu {
    let mut menu = Menu::default();
    menu.set_play_plugins(instruments(), Some("a"));
    menu.apply_input(Input::Button3);
    menu.apply_input(Input::EncoderPress);
    assert_eq!(menu.page, Page::Play);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SetActiveMode {
            mode: crate::ActiveMode::Play
        })
    );
    menu
}

fn carousel(menu: &Menu) -> Box<PlayCarousel> {
    let Body::Play(frame) = menu.render_small().body else {
        panic!("expected Play")
    };
    frame
}

#[test]
fn focus_wraps_through_effects_without_selecting_a_plugin() {
    let mut menu = play_menu();
    let first = carousel(&menu);
    assert!(first.active);
    assert_ne!(first.symbol, PlaySymbol::default());
    assert_eq!(
        first.neighbors,
        Some([EFFECTS.clone(), PlaySymbol::default()])
    );
    assert_eq!(menu.render_small().keys, SoftKey::BROWSE);
    assert!(menu.render_small().description().contains("active"));
    menu.apply_input(Input::Button2);
    assert_eq!(carousel(&menu).label, "EFFECTS  0");
    assert_eq!(carousel(&menu).symbol, *EFFECTS);
    menu.apply_input(Input::EncoderRight);
    assert_eq!(first, carousel(&menu));
    menu.apply_input(Input::Button3);
    assert_eq!(carousel(&menu).symbol, PlaySymbol::default());
    assert!(!carousel(&menu).active);
    assert_eq!(menu.take_command(), None);
    menu.apply_input(Input::EncoderPress);
    assert_eq!(
        menu.take_command(),
        Some(MenuCommand::SelectPlugin {
            instance_id: "b".into()
        })
    );
}

#[test]
fn empty_catalog_keeps_effects_accessible_and_turns_off_both_arrows() {
    let mut menu = Menu {
        page: Page::Play,
        ..Menu::default()
    };
    let screen = menu.render_small();
    assert_eq!(screen.keys[1].light(), [0; 3]);
    assert_eq!(screen.keys[2].light(), [0; 3]);
    assert_eq!(carousel(&menu).neighbors, None);
    menu.apply_input(Input::Button1);
    assert_eq!(menu.page, Page::PlayEffects);
}

#[test]
fn retained_surface_tracks_replaced_symbols_and_reuses_compiled_ones() {
    let mut menu = play_menu();
    let mut retained = RetainedSurface::new(menu.render_small(), PixelFormat::MonoPages);
    let first = retained.pixels().to_vec();
    assert_eq!(
        retained.update(menu.render_small(), PixelFormat::MonoPages),
        Change::Unchanged
    );
    let mut plugins = instruments();
    plugins[0].symbol = PlaySymbol::default();
    menu.set_play_plugins(plugins, Some("a"));
    assert_eq!(
        retained.update(menu.render_small(), PixelFormat::MonoPages),
        Change::Repainted
    );
    assert_ne!(first, retained.pixels());
}

#[test]
fn adaptive_layout_keeps_the_same_selection_and_leaves_little_unchanged() {
    let menu = play_menu();
    let before = menu.render();
    for width in [64, 65, 88, 96, 128, 167, 240, 320, 1024] {
        for height in [32, 39, 40, 47, 48, 55, 56, 64, 96, 128, 176, 211, 512] {
            let viewport = Viewport::new(width, height).unwrap();
            let screen = menu.render_small_for(viewport);
            assert_eq!(screen.body, menu.render_small().body);
            let artwork = screen.artwork();
            for format in [PixelFormat::MonoPages, PixelFormat::Rgb888] {
                assert_eq!(artwork.encode(format).len(), format.frame_bytes(viewport));
            }
        }
    }
    assert_eq!(menu.render(), before);
}
