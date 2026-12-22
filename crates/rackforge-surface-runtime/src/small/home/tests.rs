use super::*;
use crate::{Input, Menu, Page, small::PixelFormat};

#[test]
fn tiles_follow_the_same_cursor_and_actions_as_the_host() {
    for (index, (item, destination)) in [
        (HomeItem::Live, Page::Live),
        (HomeItem::Play, Page::Play),
        (HomeItem::Settings, Page::Config),
    ]
    .into_iter()
    .enumerate()
    {
        for (advance, confirm) in [
            (Input::EncoderRight, Input::EncoderPress),
            (Input::Button3, Input::Button1),
        ] {
            let mut menu = Menu::default();
            for _ in 0..index {
                menu.apply_input(advance);
            }
            let screen = menu.render_small();
            assert_eq!(screen.body, Body::Home(item));
            assert_eq!(
                screen.description(),
                format!("RACKFORGE  {} of 3  {}", index + 1, item.label())
            );
            menu.apply_input(confirm);
            assert_eq!(menu.page, destination);
        }
    }
}

#[test]
fn orientation_changes_key_legends_without_resetting_the_wrapped_selection() {
    let mut menu = Menu::default();
    menu.apply_input(Input::Button2);
    let horizontal = menu.render_small();
    assert_eq!(horizontal.body, Body::Home(HomeItem::Settings));
    assert_eq!(horizontal.keys, SoftKey::BROWSE);
    let vertical = menu.render_small_for(Viewport::new(96, 160).unwrap());
    assert_eq!(vertical.body, horizontal.body);
    assert_eq!(vertical.keys, SoftKey::BROWSE_LIST);
    menu.apply_input(Input::EncoderRight);
    assert_eq!(menu.render_small().body, Body::Home(HomeItem::Live));
}

#[test]
fn selection_inverts_only_the_focused_tile_even_on_one_bit_displays() {
    for (width, height) in [
        (64, 32),
        (96, 40),
        (115, 55),
        (116, 56),
        (128, 64),
        (64, 116),
        (96, 160),
        (160, 80),
        (240, 128),
        (317, 211),
        (1024, 512),
    ] {
        let viewport = Viewport::new(width, height).unwrap();
        let grid = viewport.layout();
        let mut menu = Menu::default();
        let frames = HomeItem::ALL.map(|_| {
            let artwork = menu.render_small_for(viewport).artwork();
            menu.apply_input(Input::EncoderRight);
            for format in [PixelFormat::Rgb565Be, PixelFormat::Rgb888] {
                assert_eq!(artwork.encode(format).len(), format.frame_bytes(viewport));
            }
            artwork.encode(PixelFormat::MonoPages)
        });
        // Classify pixel centers in the logical grid, excluding any outer
        // padding left over when the viewport is scaled.
        let stacked = viewport.stacked_home();
        let mut inverted = [0; 3];
        for y in grid.top * grid.scale..(grid.top + grid.body) * grid.scale {
            for x in 0..grid.width * grid.scale {
                let (offset, length) = if stacked {
                    (y / grid.scale - grid.top, grid.body)
                } else {
                    (x / grid.scale, grid.width)
                };
                let tile = (2 * offset + 1) * 3 / (2 * length);
                let lit = |index: usize| frames[index][y / 8 * width + x] & (1 << (y % 8)) != 0;
                let inactive = lit((tile + 1) % 3);
                assert_eq!(inactive, lit((tile + 2) % 3), "{width}x{height} at {x},{y}");
                inverted[tile] += usize::from(inactive != lit(tile));
            }
        }
        for count in inverted {
            assert!(
                count > width * grid.body * grid.scale / 8,
                "{width}x{height}"
            );
        }
    }
}
