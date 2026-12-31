use super::super::{MidiEvent, PortableEngine, RuntimeLimits};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};

/// Compare a streamed bank against one standalone resident instrument.
/// The two files must map the same preset. Exercise sustained loops, a
/// chord, staggered releases and independent instance state at wall time.
#[test]
#[ignore = "requires RF_STREAM_COMPONENT, RF_STREAM_BANK, RF_STREAM_REFERENCE and RF_STREAM_PRESET"]
fn paged_audio_matches_a_resident_reference() -> Result<()> {
    let component = std::fs::read(std::env::var("RF_STREAM_COMPONENT")?)?;
    let engine = PortableEngine::new(RuntimeLimits {
        maximum_memory_bytes: 512 * 1024 * 1024,
        ..RuntimeLimits::default()
    })?;
    let module = engine.compile(&component)?.into_wasm().unwrap();
    let mut stream = module.instantiate()?;
    let mut reference = module.instantiate()?;
    reference.sample_decoder = None;
    let started = Instant::now();
    stream.prepare(48000.0, 128, 0, 2)?;
    if let Ok(path) = std::env::var("RF_STREAM_FACTORY") {
        stream.load_resource_file("factory-soundfont", path)?;
    }
    stream.load_resource_file("user-soundfont", std::env::var("RF_STREAM_BANK")?)?;
    ensure!(stream.sample_pages.is_some(), "paging was not enabled");
    let catalog = String::from_utf8(stream.preset_catalog()?.unwrap())?;
    eprintln!(
        "loaded in {:?}, memory {:.2} MiB, {} presets",
        started.elapsed(),
        stream.memory.data_size(&stream.store) as f64 / 1048576.0,
        catalog.matches("\"bank\":").count()
    );
    reference.prepare(48000.0, 128, 0, 2)?;
    reference.load_resource_file("user-soundfont", std::env::var("RF_STREAM_REFERENCE")?)?;
    let id = std::env::var("RF_STREAM_PRESET")?;
    stream.load_preset(&id)?;
    reference.load_preset(&id)?;
    let started = Instant::now();
    let keys = if std::env::var_os("RF_STREAM_POLYPHONY_TEST").is_some() {
        (48u8..72).collect::<Vec<_>>()
    } else {
        vec![60, 64, 67, 72]
    };
    let mut peak = 0.0f32;
    let mut max_diff = 0.0f32;
    let mut differing = 0usize;
    let mut max_delay = Duration::ZERO;
    let mut first_difference = None;
    let mut tail_peak = 0.0f32;
    for block in 0..2400 {
        let events = match block {
            0 => keys
                .iter()
                .copied()
                .map(|key| MidiEvent::new(0, &[144, key, 100]).unwrap())
                .collect::<Vec<_>>(),
            1500 => vec![MidiEvent::new(13, &[128, 67, 0]).unwrap()],
            2200 => vec![MidiEvent::new(0, &[176, 123, 0]).unwrap()],
            _ => Vec::new(),
        };
        let mut played = [0.0; 256];
        let mut expected = [0.0; 256];
        stream.process_interleaved_with_midi2(&[], &mut played, 128, &events, &[], &[])?;
        reference.process_interleaved_with_midi2(&[], &mut expected, 128, &events, &[], &[])?;
        for (actual, want) in played.into_iter().zip(expected) {
            ensure!(actual.is_finite() && want.is_finite(), "nonfinite output");
            let delta = (actual - want).abs();
            if delta > 1e-6 {
                first_difference.get_or_insert(block);
                differing += 1;
            }
            max_diff = max_diff.max(delta);
            peak = peak.max(actual.abs());
            if (400..900).contains(&block) {
                tail_peak = tail_peak.max(actual.abs())
            }
        }
        let deadline = Duration::from_secs_f64(f64::from(block + 1) * 128.0 / 48000.0);
        max_delay = max_delay.max(started.elapsed().saturating_sub(deadline));
        std::thread::sleep(deadline.saturating_sub(started.elapsed()));
    }
    let misses = stream.sample_decoder.clone().unwrap().misses(&mut stream)?;
    eprintln!(
        "missed reads {misses}, first differing block {first_difference:?}, longest scheduling delay {max_delay:?}"
    );
    ensure!(misses == 0, "page underrun");
    eprintln!("peak {peak} tail {tail_peak} max error {max_diff}, {differing} differing samples");
    ensure!(
        peak > 0.0 && tail_peak > 0.0 && max_diff < 1e-6,
        "audio differs from resident reference"
    );
    Ok(())
}
