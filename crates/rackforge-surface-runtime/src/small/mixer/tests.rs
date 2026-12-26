use super::*;
use crate::small::{PixelFormat, Role, gallery::example};
use Input::*;

fn live_mixer() -> Mixer {
    Mixer::new(vec![
        MixerChannel::new("Keys", 700, -100),
        MixerChannel::new("Bass", 600, 0),
        MixerChannel::new("Lead", 900, 400),
    ])
    .unwrap()
}

fn levels(mixer: &Mixer) -> Vec<u16> {
    mixer
        .channels()
        .iter()
        .map(|channel| channel.output().0)
        .collect()
}

#[test]
fn multiple_solos_keep_mutes_and_restore_the_other_channels() {
    let mut mixer = live_mixer();
    mixer.apply_input(Button2);
    assert_eq!(levels(&mixer), [700, 0, 0]);
    mixer.apply_input(EncoderRight);
    mixer.apply_input(Button2);
    assert_eq!(levels(&mixer), [700, 600, 0]);
    mixer.apply_input(Button1);
    assert_eq!(levels(&mixer), [700, 0, 0]);
    mixer.apply_input(Button2);
    mixer.apply_input(EncoderLeft);
    mixer.apply_input(Button2);
    assert_eq!(levels(&mixer), [700, 0, 900]);
    mixer.apply_input(EncoderRight);
    mixer.apply_input(Button1);
    assert_eq!(levels(&mixer), [700, 600, 900]);
}

#[test]
fn edit_clamps_and_cancel_restores_the_exact_original_value() {
    let mut mixer = Mixer::new(vec![MixerChannel::new("FX", 537, -25)]).unwrap();
    for (begin, turn, expected) in [
        (EncoderPress, EncoderLeft, (0, -25)),
        (EncoderPress, Button3, (1000, -25)),
        (Button3, EncoderLeft, (537, -1000)),
        (Button3, EncoderRight, (537, 1000)),
    ] {
        mixer.apply_input(begin);
        for _ in 0..250 {
            mixer.apply_input(turn);
        }
        assert_eq!(mixer.channels()[0].output(), expected);
        mixer.apply_input(Button4);
        assert_eq!(mixer.channels()[0].output(), (537, -25));
    }
    for input in [
        Button3,
        EncoderRight,
        Button1,
        EncoderPress,
        Button2,
        EncoderPress,
    ] {
        mixer.apply_input(input);
    }
    assert_eq!(mixer.channels()[0].output(), (527, -15));
}

#[test]
fn peak_hold_expires_by_time_and_is_independent_for_left_and_right() {
    let mut mixer = live_mixer();
    let channel = &mut mixer.channels_mut()[0];
    channel.observe(Duration::ZERO, [0.25, 0.1], [1.25, 0.50]);
    let [left, right] = channel.strip.meters;
    assert!(left.peak.clipped());
    assert!(!right.peak.clipped());
    assert_eq!(left.rms.label(), "-12.0");
    assert_eq!(right.peak.label(), "-6.0");
    channel.observe(Duration::from_millis(900), [0.0; 2], [0.0; 2]);
    assert_eq!(channel.strip.meters[0].peak, left.peak);
    channel.observe(Duration::from_millis(1900), [0.0; 2], [0.0; 2]);
    assert_eq!(channel.strip.meters[0].peak.label(), "-18.1");
    mixer.apply_input(Button4);
    assert_eq!(mixer.channels()[0].strip.meters, [Meter::SILENT; 2]);
}

#[test]
fn peak_tick_and_overload_survive_mono_and_silence_is_empty() {
    let mut mixer = live_mixer();
    let render = |m: &Mixer| m.screen(Viewport::KEYLAB).artwork();
    let silent = render(&mixer).encode(PixelFormat::MonoPages);
    mixer.channels_mut()[0].observe(Duration::ZERO, [0.0; 2], [0.9999, 0.0]);
    let peak = render(&mixer);
    assert!(!peak.roles.contains(&Role::Peak));
    assert_ne!(silent, peak.encode(PixelFormat::MonoPages));
    mixer.channels_mut()[0].observe(Duration::ZERO, [0.0; 2], [1.01, 0.0]);
    let clipped = render(&mixer);
    assert!(clipped.roles.contains(&Role::Peak));
    assert_ne!(
        peak.encode(PixelFormat::MonoPages),
        clipped.encode(PixelFormat::MonoPages)
    );
}

#[test]
fn browsing_crosses_banks_and_resizing_keeps_edits_and_focus() {
    let mut mixer = Mixer::demo();
    mixer.apply_input(EncoderLeft);
    mixer.apply_input(Button1);
    mixer.apply_input(Button3);
    mixer.apply_input(EncoderRight);
    for (w, h) in [(64, 32), (128, 64), (240, 128), (320, 240)] {
        let Body::Mixer(bank) = mixer.screen(Viewport::new(w, h).unwrap()).body else {
            panic!()
        };
        assert_eq!(bank.current().name, "Vox");
        assert_eq!(bank.focus, Focus::Pan);
        assert!(bank.current().muted);
        assert_eq!(bank.current().pan, 210);
    }
    mixer.apply_input(Button4);
    mixer.apply_input(EncoderRight);
    assert_eq!(mixer.selected, 0);
    for (w, h, count) in [(64, 32, 1), (128, 64, 4), (240, 128, 6), (320, 240, 4)] {
        let Body::Mixer(bank) = mixer.screen(Viewport::new(w, h).unwrap()).body else {
            panic!()
        };
        assert_eq!(bank.strips.len(), count);
    }
}

#[test]
fn animated_gallery_is_deterministic_and_live_meters_never_use_simulated_levels() {
    let mut demo = example("Mixer");
    let mut frame = demo.screen(Viewport::KEYLAB);
    let original = frame.clone();
    frame.set_animation_time(Duration::from_millis(420));
    assert_ne!(frame, original);
    frame.set_animation_time(Duration::ZERO);
    assert_eq!(frame, original);
    demo.apply_input(Button4);
    assert_eq!(demo.screen(Viewport::KEYLAB).title, "COMPONENTS");
    let mut live = live_mixer().screen(Viewport::KEYLAB);
    let original = live.clone();
    live.set_animation_time(Duration::from_millis(420));
    assert_eq!(live, original);
    assert!(
        Mixer::offline(Viewport::KEYLAB)
            .keys
            .iter()
            .all(|key| !key.enabled())
    );
}

#[test]
fn all_layout_breakpoints_fit_the_display_in_browse_and_edit_modes() {
    let mut mixer = Mixer::demo();
    for input in [Button2, Button1, Button3, Button4, EncoderPress] {
        mixer.apply_input(input);
        for (w, h) in [
            (64, 32),
            (65, 33),
            (92, 39),
            (96, 40),
            (127, 51),
            (128, 52),
            (129, 55),
            (132, 56),
            (144, 61),
            (160, 62),
            (161, 71),
            (165, 78),
            (192, 86),
            (240, 90),
            (256, 128),
            (287, 175),
            (288, 176),
            (320, 240),
            (1024, 512),
        ] {
            let viewport = Viewport::new(w, h).unwrap();
            let screen = mixer.screen(viewport);
            let art = screen.artwork();
            let grid = viewport.layout();
            let start = (grid.top + grid.body) * grid.scale * w;
            assert!(!art.roles[start..].contains(&Role::Meter));
            assert_eq!(
                art.encode(PixelFormat::MonoPages).len(),
                PixelFormat::MonoPages.frame_bytes(viewport)
            );
        }
    }
}
