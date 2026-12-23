use super::*;
use crate::{
    Menu,
    small::{PixelFormat, Role, Viewport},
};
use rackforge_ui::symbols::OpticalSize;

#[test]
fn vector_actions_have_ink_and_keep_their_direction_when_disabled() {
    use crate::small::{Boundary, SoftKey::*};
    for key in [
        Menu,
        Confirm,
        Apply,
        AddNote,
        RemoveNote,
        Tools,
        View,
        Point,
        Play,
        Pause,
        Launch,
        Stop,
        Quantize(Boundary::Beat),
        Tempo,
        Slots,
        Mute(true),
        Solo(true),
        Pan,
        Power(true),
        Freeze(false),
        Mode,
        Band,
        Dry,
        ClearPeaks,
        Save,
        Discard,
        Delete,
        Cancel,
        Install,
        Retry,
        Previous,
        Next,
        Up,
        Down,
        Back,
        Edit,
        Trigger,
        Done,
        Decrease,
        Increase,
        Undo,
        Reset,
        Unavailable,
    ] {
        for edge in [8, 10, 24, 52] {
            let mask = key.vector_icon().rasterize(edge).unwrap();
            let ink = mask.coverage().iter().filter(|&&v| v >= 128).count();
            assert!((3..edge * edge).contains(&ink), "{key:?} at {edge}");
        }
    }
    for (active, disabled) in [
        (Up, DisabledUp),
        (Down, DisabledDown),
        (Previous, DisabledPrevious),
        (Next, DisabledNext),
        (Increase, DisabledIncrease),
        (Decrease, DisabledDecrease),
    ] {
        assert!(std::ptr::eq(active.vector_icon(), disabled.vector_icon()));
        assert_eq!(disabled.light(), [0; 3]);
    }
    let arrow = Next.vector_icon().rasterize(24).unwrap();
    assert!(arrow.coverage().iter().any(|&v| v > 0 && v < 255));
}

#[test]
fn all_nine_drawings_survive_one_bit_output() {
    for (size, variant) in [
        (20, OpticalSize::Small),
        (31, OpticalSize::Medium),
        (61, OpticalSize::Large),
    ] {
        let masks = [&LIVE, &PLAY, &SETTINGS].map(|symbol| {
            let mask = symbol.rasterize(size).unwrap();
            assert_eq!(mask.variant, variant);
            let pixels: Vec<_> = mask.coverage().iter().map(|&alpha| alpha >= 128).collect();
            let ink = pixels.iter().filter(|&&pixel| pixel).count();
            assert!((size * size / 8..size * size * 3 / 4).contains(&ink));
            pixels
        });
        assert_ne!(masks[0], masks[1]);
        assert_ne!(masks[1], masks[2]);
        assert_ne!(masks[2], masks[0]);
    }
}

#[test]
fn waveform_gains_bars_at_larger_physical_sizes() {
    // The last viewport has a two-pixel grid. Its logical icon is medium.
    for (width, height, bars) in [
        (64, 32, 5),
        (128, 64, 5),
        (160, 80, 7),
        (240, 128, 15),
        (320, 240, 15),
    ] {
        let viewport = Viewport::new(width, height).unwrap();
        let art = Menu::default().render_small_for(viewport).artwork();
        let strokes = art
            .roles
            .chunks_exact(width)
            .skip(viewport.layout().top * viewport.layout().scale)
            .take(viewport.layout().body * viewport.layout().scale / 2 + 1)
            .map(|row| {
                row[..width / 3]
                    .windows(2)
                    .filter(|pair| pair[0] != Role::OnFocus && pair[1] == Role::OnFocus)
                    .count()
            })
            .max()
            .unwrap();
        assert_eq!(strokes, bars, "{width}x{height}");
    }
}

#[test]
fn color_blends_edges_using_the_final_palette_while_mono_keeps_its_ink() {
    let art = Menu::default().render_small().artwork();
    let white_on_black = |role| if role == Role::Edit { [255; 3] } else { [0; 3] };
    let rgb = art.encode_with(PixelFormat::Rgb888, white_on_black);
    assert!(rgb.iter().any(|&value| value != 0 && value != 255));
    let packed = art.encode_with(PixelFormat::Rgb565Be, white_on_black);
    let (pixels, _) = rgb.as_chunks::<3>();
    let (words, _) = packed.as_chunks::<2>();
    for (pixel, word) in pixels.iter().zip(words) {
        let value = pixel[0] as u16;
        assert_eq!(
            *word,
            ((value >> 3) << 11 | (value >> 2) << 5 | (value >> 3)).to_be_bytes()
        );
    }
    let mono = PixelFormat::MonoPages;
    assert_eq!(art.encode(mono), art.encode_with(mono, white_on_black));
}

#[test]
fn brand_layers_keep_their_shared_aspect_and_scale_independently_of_the_tiles() {
    use OpticalSize::*;
    for (scale, expected) in [(1, Small), (2, Medium), (3, Large), (4, Large)] {
        for layer in [&BOWL, &LEG, &ARM] {
            let mask = layer.rasterize_in(23 * scale, 10 * scale).unwrap();
            assert_eq!(mask.variant, expected);
            assert_eq!((mask.width, mask.height), (23 * scale, 10 * scale));
            assert!(mask.coverage().iter().any(|&alpha| alpha >= 128));
        }
    }
}

#[test]
fn the_large_output_ring_covers_the_blue_leg_in_both_color_formats() {
    for (width, height) in [(480, 272), (640, 360)] {
        let viewport = Viewport::new(width, height).unwrap();
        let scale = viewport.layout().scale;
        let arm = ARM.rasterize_in(23 * scale, 10 * scale).unwrap();
        let art = Menu::default().render_small_for(viewport).artwork();
        let isolate_leg = |role| {
            if role == Role::Brand {
                [255; 3]
            } else {
                [0; 3]
            }
        };
        for format in [PixelFormat::Rgb888, PixelFormat::Rgb565Be] {
            let frame = art.encode_with(format, isolate_leg);
            let channels = if format == PixelFormat::Rgb888 { 3 } else { 2 };
            for (index, &alpha) in arm.coverage().iter().enumerate() {
                let x = index % arm.width;
                let y = index / arm.width;
                let inside_ring = (x as f32 + 0.5 - 16.0625 * scale as f32)
                    .hypot(y as f32 + 0.5 - 4.875 * scale as f32)
                    < 0.75 * scale as f32;
                if alpha == 255 || inside_ring {
                    let top = (viewport.layout().top - 10) / 2;
                    let start = ((y + top * scale) * width + x + 4 * scale) * channels;
                    assert!(
                        frame[start..start + channels]
                            .iter()
                            .all(|&channel| channel == 0),
                        "blue under the ring at {x},{y} in {width}x{height} {format:?}"
                    );
                }
            }
        }
    }
}
