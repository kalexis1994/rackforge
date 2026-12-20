use super::spectrum::FLOOR;
use super::*;
use crate::small::{PixelFormat, gallery::example};
use rackforge_dsp::effects::FilterMode;
use std::f32::consts::TAU;

#[test]
fn edits_are_reversible_and_dry_keeps_the_dialed_settings() {
    let mut panel = EffectsPanel::new(32000);
    let initial = panel.settings();
    assert_eq!(initial, MasterEffects::default());
    for input in [
        Input::Button1,
        Input::Button2,
        Input::EncoderPress,
        Input::EncoderRight,
        Input::Button3,
    ] {
        panel.apply_input(input);
    }
    assert_eq!(panel.settings().bands[1].gain_tenths, 6);
    assert!(panel.settings().eq_enabled);
    panel.apply_input(Input::Button4);
    assert_eq!(panel.settings().bands, initial.bands);
    for input in [Input::EncoderRight, Input::EncoderPress] {
        panel.apply_input(input);
    }
    for _ in 0..300 {
        panel.apply_input(Input::EncoderRight);
    }
    panel.apply_input(Input::EncoderPress);
    assert_eq!(panel.settings().bands[1].hz, 15680);
    panel.apply_input(Input::Button3);
    for mode in [
        FilterMode::HighPass,
        FilterMode::BandPass,
        FilterMode::Notch,
        FilterMode::LowPass,
    ] {
        panel.apply_input(Input::Button2);
        assert_eq!(panel.settings().filter.mode, mode);
    }
    for input in [
        Input::Button1,
        Input::Button3,
        Input::Button1,
        Input::Button2,
        Input::EncoderRight,
        Input::Button1,
    ] {
        panel.apply_input(input);
    }
    assert!(panel.settings().compressor_enabled && panel.settings().filter_enabled);
    panel.apply_input(Input::Button4);
    let settings = panel.settings();
    assert!(!settings.eq_enabled && !settings.filter_enabled && !settings.compressor_enabled);
    assert_eq!(settings.compressor.threshold_db, -17);
    assert_eq!(settings.bands[1].hz, 15680);
}

#[test]
fn spectrum_preserves_opposite_polarity_and_holds_peaks_independently() {
    let mut panel = EffectsPanel::new(48000);
    for _ in 0..3 {
        panel.apply_input(Input::Button3);
    }
    let size = panel.spectrum_window();
    let signal: Vec<_> = (0..size)
        .map(|i| {
            let v = 0.5 * (TAU * 88.0 * i as f32 / size as f32).sin();
            [v, -v]
        })
        .collect();
    panel.analyze(&signal);
    let position = panel.frame.spectrum.selected;
    assert_eq!(panel.frame.spectrum.levels[position], -6);
    assert_eq!(*panel.frame.spectrum.levels.iter().max().unwrap(), -6);
    panel.apply_input(Input::Button1);
    assert!(!panel.screen(Viewport::KEYLAB).is_animated());
    panel.analyze(&[]);
    panel.apply_input(Input::EncoderLeft);
    assert_eq!(panel.frame.spectrum.levels[position], -6);
    assert_eq!(panel.frame.spectrum.selected, position - 1);
    panel.apply_input(Input::EncoderPress);
    panel.analyze(&[[f32::NAN, 0.0]]);
    assert!(panel.frame.spectrum.levels.iter().all(|v| *v == FLOOR));
    assert_eq!(panel.frame.spectrum.peaks[position], -6);
    panel.apply_input(Input::Button2);
    assert_eq!(panel.frame.spectrum.peaks, panel.frame.spectrum.levels);
}

#[test]
fn high_sample_rates_preserve_bass_and_right_only_input() {
    for rate in [48000, 96000, 192000, 384000] {
        let size = spectrum::window_size(rate);
        let samples: Vec<_> = (0..size)
            .map(|i| [0.0, 0.25 * (TAU * 4.0 * i as f32 / size as f32).sin()])
            .collect();
        let mut spectrum = Spectrum::default();
        spectrum.analyze(&samples, rate);
        assert_eq!(spectrum.levels[8], -12);
        assert!(spectrum.levels[0] < -70);
        assert!(spectrum.levels[24] < -70);
    }
}

#[test]
fn gallery_motion_is_isolated_and_frozen_frames_are_stable() {
    let mut gallery = example("Spectrum");
    let initial = gallery.screen(Viewport::KEYLAB);
    gallery.advance_to(std::time::Duration::from_millis(360));
    assert_ne!(initial, gallery.screen(Viewport::KEYLAB));
    gallery.apply_input(Input::EncoderPress);
    let frozen = gallery.screen(Viewport::KEYLAB);
    gallery.advance_to(std::time::Duration::from_millis(640));
    assert_eq!(frozen, gallery.screen(Viewport::KEYLAB));
    gallery.apply_input(Input::Button4);
    assert!(matches!(
        gallery.screen(Viewport::KEYLAB).body,
        Body::List { .. }
    ));
    assert_eq!(
        EffectsPanel::new(48000).settings(),
        MasterEffects::default()
    );
}

#[test]
fn every_editor_renders_at_layout_boundaries_and_scales() {
    let mut panel = EffectsPanel::demo();
    for _ in 0..4 {
        for _ in 0..panel.frame.fields().len() {
            for (width, height) in [
                (64, 32),
                (67, 41),
                (96, 56),
                (128, 64),
                (180, 64),
                (193, 103),
                (240, 128),
                (320, 240),
                (320, 80),
                (64, 215),
                (1024, 512),
            ] {
                let viewport = Viewport::new(width, height).unwrap();
                let screen = panel.screen(viewport);
                let art = screen.artwork();
                for format in [
                    PixelFormat::MonoPages,
                    PixelFormat::Rgb565Be,
                    PixelFormat::Rgb888,
                ] {
                    let pixels = art.encode(format);
                    assert_eq!(pixels.len(), format.frame_bytes(viewport));
                    assert!(pixels.iter().any(|b| *b != 0));
                }
            }
            panel.apply_input(Input::EncoderRight);
        }
        panel.apply_input(Input::Button3);
    }
}
