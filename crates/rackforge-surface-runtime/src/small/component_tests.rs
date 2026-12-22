use super::{
    Body, ComponentGallery, ControlPanel, PixelFormat, Position, SmallScreen, SoftKey, Viewport,
    Widget,
};
use crate::Input;

fn panel(screen: &SmallScreen) -> &ControlPanel {
    let Body::Controls(panel) = &screen.body else {
        panic!("Expected control bank")
    };
    panel
}

#[test]
fn list_navigation_uses_vertical_legends_without_changing_button_actions() {
    let mut gallery = ComponentGallery::default();
    let studio = gallery.screen(Viewport::KEYLAB);
    assert_eq!(
        studio.keys.map(SoftKey::label),
        ["EDIT", "PREV", "NEXT", "BACK"]
    );
    gallery.apply_input(Input::Button4);
    let mut down = SoftKey::Up.icon();
    down.reverse();
    assert_eq!(SoftKey::Down.icon(), down);
    for (width, height) in [(64, 32), (128, 64), (240, 128), (320, 240)] {
        let list = gallery.screen(Viewport::new(width, height).unwrap());
        assert_eq!(list.keys.map(SoftKey::label), ["OK", "UP", "DOWN", "RESET"]);
        assert_eq!(list.keys[1].accent(), super::Role::Disabled);
        assert!(!list.keys[1].enabled());
        assert_eq!(list.keys[2].accent(), studio.keys[2].accent());
    }
    gallery.apply_input(Input::Button3);
    assert!(matches!(
        gallery.screen(Viewport::KEYLAB).body,
        Body::List { selected: 1, .. }
    ));
    gallery.apply_input(Input::Button2);
    gallery.apply_input(Input::EncoderPress);
    assert_eq!(gallery.screen(Viewport::KEYLAB).keys, studio.keys);
}

#[test]
fn studio_bank_preserves_widget_identity_and_focus_when_reflowing() {
    let wide = Viewport::new(240, 128).unwrap();
    let mut gallery = ComponentGallery::default();
    let original = gallery.screen(wide);
    let controls = panel(&original).controls();
    assert_eq!(controls.len(), 6);
    assert!(matches!(controls[0].widget,Widget::Knob{position,..} if position.at(100)==60));
    assert!(matches!(controls[1].widget,Widget::Fader{position,..} if position.at(100)==65));
    assert_eq!(controls[2].widget, Widget::Toggle { on: true });
    assert_eq!(controls[3].widget, Widget::Waveform(super::Waveform::Saw));
    assert_eq!(controls[4].widget, Widget::Trigger);
    assert_eq!(
        controls[5].widget,
        Widget::Meter {
            level: Position::from_fraction(0.8)
        }
    );
    for expected in controls {
        for (w, h) in [
            (64, 32),
            (88, 42),
            (115, 61),
            (116, 62),
            (128, 64),
            (160, 80),
            (237, 125),
            (240, 128),
            (320, 240),
            (1024, 512),
        ] {
            let viewport = Viewport::new(w, h).unwrap();
            let screen = gallery.screen(viewport);
            assert_eq!(panel(&screen).focused(), expected);
            assert_eq!(screen.keys[0], expected.action);
            if w == 128 {
                assert_eq!(panel(&screen).controls().len(), 2);
            }
            let artwork = screen.artwork();
            for format in [
                PixelFormat::MonoPages,
                PixelFormat::Rgb888,
                PixelFormat::Rgb565Be,
            ] {
                assert_eq!(artwork.encode(format).len(), format.frame_bytes(viewport));
            }
        }
        gallery.apply_input(Input::EncoderRight);
    }
}

#[test]
fn real_gallery_edits_undo_commit_pulse_and_reset_stay_in_the_preview() {
    let mut gallery = ComponentGallery::default();
    let screen = |gallery: &ComponentGallery| gallery.screen(Viewport::KEYLAB);
    let first = screen(&gallery);
    for _ in 0..4 {
        let before = screen(&gallery);
        gallery.apply_input(Input::EncoderPress);
        let editing = screen(&gallery);
        assert!(panel(&editing).editing());
        assert_eq!(panel(&editing).controls().len(), 1);
        let old = panel(&editing).focused().widget;
        let expected = match old {
            Widget::Toggle { on } => SoftKey::edit_limits(on, !on),
            _ => SoftKey::EDIT,
        };
        assert_eq!(editing.keys, expected);
        let adjust = if old == (Widget::Toggle { on: true }) {
            Input::EncoderLeft
        } else {
            Input::EncoderRight
        };
        gallery.apply_input(adjust);
        let changed = screen(&gallery);
        assert_ne!(panel(&changed).focused().widget, old);
        gallery.apply_input(Input::Button4);
        assert_eq!(screen(&gallery), before);
        gallery.apply_input(Input::Button1);
        gallery.apply_input(adjust);
        gallery.apply_input(Input::EncoderPress);
        assert_eq!(
            panel(&screen(&gallery)).focused(),
            panel(&changed).focused()
        );
        gallery.apply_input(Input::Button3);
    }
    let pulse = screen(&gallery);
    assert_eq!(pulse.keys[0], SoftKey::Trigger);
    gallery.apply_input(Input::Button1);
    assert_ne!(
        panel(&screen(&gallery)).controls()[1],
        panel(&pulse).controls()[1]
    );
    gallery.apply_input(Input::Button3);
    let output = screen(&gallery);
    assert_eq!(output.keys[0], SoftKey::Unavailable);
    gallery.apply_input(Input::EncoderPress);
    assert_eq!(screen(&gallery), output);
    gallery.apply_input(Input::Button4);
    assert_eq!(screen(&gallery).keys[3], SoftKey::Reset);
    gallery.apply_input(Input::Button4);
    assert_eq!(screen(&gallery), first);
}

#[test]
fn display_positions_clamp_and_track_endpoints_in_both_palettes() {
    assert_eq!(Position::from_fraction(-0.25).at(99), 0);
    assert_eq!(Position::from_fraction(1.2).at(99), 99);
    for widget in [
        |position| Widget::Knob {
            position,
            origin: Position::from_fraction(0.5),
        },
        |position| Widget::Fader {
            position,
            origin: Position::from_fraction(0.5),
        },
        |level| Widget::Meter { level },
    ] {
        let screen = |position| {
            SmallScreen {
                section: Default::default(),
                stage: None,
                feedback: None,
                title: "Level".into(),
                viewport: Viewport::KEYLAB,
                keys: SoftKey::EDIT,
                body: Body::Controls(
                    ControlPanel::new(Viewport::KEYLAB, 1, 0, true, |_| super::Control {
                        name: "Pan".into(),
                        value: "0".into(),
                        widget: widget(Position::from_fraction(position)),
                        action: SoftKey::Edit,
                    })
                    .unwrap(),
                ),
            }
            .artwork()
        };
        for format in [PixelFormat::Rgb888, PixelFormat::MonoPages] {
            assert_ne!(screen(0.0).encode(format), screen(0.5).encode(format));
            assert_ne!(screen(0.5).encode(format), screen(1.0).encode(format));
            assert_ne!(screen(0.0).encode(format), screen(1.0).encode(format));
        }
    }
}

#[test]
fn soft_keys_are_open_tabs_with_rounded_tops_and_straight_sides() {
    use super::Role;
    let mut screen = ComponentGallery::default().screen(Viewport::KEYLAB);
    for (width, height) in [
        (64, 32),
        (99, 41),
        (128, 64),
        (163, 91),
        (240, 128),
        (320, 240),
    ] {
        let viewport = Viewport::new(width, height).unwrap();
        let grid = viewport.layout();
        screen.viewport = viewport;
        screen.body = Body::Message {
            first: String::new(),
            second: String::new(),
        };
        for keys in [
            SoftKey::BROWSE,
            SoftKey::BROWSE_LIST,
            SoftKey::EDIT,
            [
                SoftKey::Unavailable,
                SoftKey::Edit,
                SoftKey::Trigger,
                SoftKey::Reset,
            ],
        ] {
            screen.keys = keys;
            let artwork = screen.artwork();
            let mono = artwork.encode(PixelFormat::MonoPages);
            let ink = |x: usize, y: usize| {
                let (x, y) = (x * grid.scale, y * grid.scale);
                mono[y / 8 * width + x] & (1 << (y % 8)) != 0
            };
            let top = grid.top + grid.body + usize::from(grid.height > grid.top + grid.body + 9);
            let bottom = grid.height - 1;
            let gutter = if viewport.spacious() || grid.width >= 192 {
                2
            } else {
                1
            };
            for (i, key) in keys.iter().enumerate() {
                let left = i * grid.width / 4 + gutter;
                let right = (i + 1) * grid.width / 4 - gutter - 1;
                assert!(!ink(left, top) && !ink(right, top));
                assert!(ink((left + right) / 2, top));
                assert!(ink(left, bottom) && ink(right, bottom));
                let primary = i == 0 && key.enabled();
                assert_eq!(ink((left + right) / 2, bottom), primary);
                let base =
                    &artwork.roles[bottom * grid.scale * width..(bottom * grid.scale + 1) * width];
                let face = if primary { key.accent() } else { Role::Face };
                assert!(
                    base[(left + 1) * grid.scale..right * grid.scale]
                        .iter()
                        .all(|role| *role == face)
                );
                assert!(!ink(left - 1, bottom) && !ink(right + 1, bottom));
                let accent = key.accent();
                assert!(
                    artwork
                        .roles
                        .chunks_exact(width)
                        .skip(top * grid.scale)
                        .any(|row| row[left * grid.scale..(right + 1) * grid.scale]
                            .contains(&accent))
                );
            }
        }
    }
}

#[test]
fn bounded_gallery_stops_the_encoder_and_buttons_and_restores_each_light() {
    let mut gallery = ComponentGallery::default();
    gallery.apply_input(Input::Button4);
    let screen = |gallery: &ComponentGallery| gallery.screen(Viewport::KEYLAB);
    let start = screen(&gallery);
    let Body::List { total, .. } = start.body else {
        panic!("Expected list")
    };
    assert_eq!(start.keys[1].light(), [0; 3]);
    assert_ne!(start.keys[2].light(), [0; 3]);
    for input in [Input::Button2, Input::EncoderLeft] {
        gallery.apply_input(input);
        assert_eq!(screen(&gallery), start);
    }
    for i in 1..total {
        gallery.apply_input(Input::Button3);
        let keys = screen(&gallery).keys;
        assert_ne!(keys[1].light(), [0; 3]);
        assert_eq!(keys[2].light() == [0; 3], i == total - 1);
    }
    let end = screen(&gallery);
    for input in [Input::Button3, Input::EncoderRight] {
        gallery.apply_input(input);
        assert_eq!(screen(&gallery), end);
    }
    gallery.apply_input(Input::EncoderLeft);
    assert_ne!(screen(&gallery).keys[2].light(), [0; 3]);
}

#[test]
fn disabled_legends_survive_mono_and_color_while_looping_lists_stay_lit() {
    use super::keys::ListNavigation::{Bounded, Circular};
    for mode in [Bounded, Circular] {
        assert_eq!(
            SoftKey::list(mode.neighbors(0, 1)).map(SoftKey::enabled),
            [true, false, false, true]
        );
    }
    for index in [0, 2] {
        assert_eq!(
            SoftKey::list(Circular.neighbors(index, 3)),
            SoftKey::BROWSE_LIST
        );
    }
    let mut gallery = ComponentGallery::default();
    gallery.apply_input(Input::Button4);
    for size in [(64, 32), (128, 64), (240, 128), (320, 240)] {
        let mut screen = gallery.screen(Viewport::new(size.0, size.1).unwrap());
        let muted = screen.artwork();
        assert!(muted.roles.contains(&super::Role::Disabled));
        assert_eq!(screen.keys[1].icon(), SoftKey::Up.icon());
        assert_eq!(screen.keys[1].label(), "UP");
        screen.keys[1] = SoftKey::Up;
        let active = screen.artwork();
        for format in [
            PixelFormat::Rgb888,
            PixelFormat::Rgb565Be,
            PixelFormat::MonoPages,
        ] {
            assert_ne!(muted.encode(format), active.encode(format));
        }
    }
}

#[test]
fn reaching_a_rack_limit_preserves_the_minus_and_plus_legends() {
    let mut gallery = super::gallery::example("Level");
    for (input, inactive) in [(Input::Button3, 2), (Input::Button2, 1)] {
        for _ in 0..100 {
            gallery.apply_input(input);
        }
        let screen = gallery.screen(Viewport::KEYLAB);
        assert_eq!(
            screen.keys.map(SoftKey::label),
            SoftKey::EDIT.map(SoftKey::label)
        );
        assert_eq!(screen.keys[inactive].light(), [0; 3]);
        assert_ne!(screen.keys[3 - inactive].light(), [0; 3]);
        gallery.apply_input(input);
        assert_eq!(gallery.screen(Viewport::KEYLAB), screen);
    }
}
