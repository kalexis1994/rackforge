use super::*;
use crate::{StereoFrame, StereoProcessor};

#[test]
fn bell_and_resonant_modes_have_their_advertised_response() {
    let band = Band {
        hz: 1000,
        gain_tenths: 90,
        q_hundredths: 250,
    };
    let bell = Biquad::bell(band, 48000);
    assert!((bell.magnitude_db(1000.0, 48000) - 9.0).abs() < 1e-6);
    for mode in [
        FilterMode::LowPass,
        FilterMode::HighPass,
        FilterMode::BandPass,
        FilterMode::Notch,
    ] {
        let filter = Biquad::filter(
            Filter {
                mode,
                hz: 1200,
                q_hundredths: 200,
            },
            48000,
        );
        let db = |hz| filter.magnitude_db(hz, 48000);
        match mode {
            FilterMode::LowPass => assert!(db(1200.0) > 6.0 && db(12000.0) < -40.0),
            FilterMode::HighPass => assert!(db(1200.0) > 6.0 && db(100.0) < -40.0),
            FilterMode::BandPass => assert!(db(1200.0).abs() < 1e-6 && db(100.0) < -20.0),
            FilterMode::Notch => assert!(db(1200.0) < -90.0 && db(100.0) > -0.1),
        }
    }
}

#[test]
fn measured_stereo_gain_matches_combined_response_at_multiple_rates() {
    let mut fx = MasterEffects {
        eq_enabled: true,
        filter_enabled: true,
        ..Default::default()
    };
    fx.bands[2].gain_tenths = 75;
    fx.bands[1].gain_tenths = -65;
    for rate in [32000, 44100, 48000, 96000, 192000] {
        let mut processor = MasterProcessor::new(rate);
        processor.set_target(PreparedEffects::new(fx, rate));
        processor.reset();
        for hz in [100.0, 1000.0, 2400.0, 9000.0] {
            let expected = fx
                .bands
                .iter()
                .map(|b| Biquad::bell(*b, rate).magnitude_db(hz, rate))
                .sum::<f64>()
                + Biquad::filter(fx.filter, rate).magnitude_db(hz, rate);
            let length = rate / 10;
            let mut sum = 0.0;
            for i in 0..length * 2 {
                let sine = (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin();
                let frame = processor.process(StereoFrame::new(sine as f32, 0.0));
                assert_eq!(frame.right, 0.0);
                if i >= length {
                    sum += (frame.left as f64).powi(2);
                }
            }
            let measured = 10.0 * (2.0 * sum / length as f64).log10();
            assert!(
                (measured - expected).abs() < 0.01,
                "{rate} {hz} {measured} {expected}"
            );
        }
    }
}

#[test]
fn linked_gain_reduction_follows_attack_and_release() {
    let fx = MasterEffects {
        compressor_enabled: true,
        ..Default::default()
    };
    let mut processor = MasterProcessor::new(48000);
    processor.set_target(PreparedEffects::new(fx, 48000));
    processor.reset();
    let input = StereoFrame::new(1.0, -0.25);
    for _ in 0..480 {
        let result = processor.process(input);
        assert_eq!(result.left, -4.0 * result.right);
    }
    assert!((processor.reduction_db() - 13.5 * (1.0 - (-1.0f32).exp())).abs() < 0.01);
    for _ in 0..4800 {
        processor.process(input);
    }
    assert!((processor.reduction_db() - 13.5).abs() < 0.01);
    for _ in 0..7200 {
        processor.process(StereoFrame::default());
    }
    assert!((processor.reduction_db() - 13.5 * (-1.0f32).exp()).abs() < 0.01);
}

#[test]
fn fast_changes_settle_on_the_latest_target_and_reset_clears_tails() {
    let mut processor = MasterProcessor::new(48000);
    let input = StereoFrame::new(0.3, -0.5);
    assert!(processor.bypassed());
    assert_eq!(processor.process(input), input);
    let mut fx = MasterEffects {
        filter_enabled: true,
        ..Default::default()
    };
    fx.filter.q_hundredths = u16::MAX;
    fx.filter.hz = u32::MAX;
    processor.set_target(PreparedEffects::new(fx, 48000));
    assert!((processor.process(input).left - input.left).abs() < 1e-6);
    processor.set_target(PreparedEffects::default());
    for _ in 0..960 {
        assert!(processor.process(input).right.is_finite());
    }
    assert!(processor.bypassed());
    assert_eq!(processor.process(input), input);
    processor.set_target(PreparedEffects::new(fx, 48000));
    processor.reset();
    processor.process(input);
    processor.reset();
    assert_eq!(
        processor.process(StereoFrame::default()),
        StereoFrame::default()
    );
    assert_eq!(
        processor.process(StereoFrame::splat(f32::NAN)),
        StereoFrame::default()
    );
}
