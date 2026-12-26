use super::*;
use rackforge_core::rack_voice::continuity::RackStage;

struct Stage {
    rack: RackStage<'static>,
    pool: RenderPool,
    telemetry: std::sync::Arc<RenderTelemetry>,
}

fn build(value: f32, echo: bool) -> RackStage<'static> {
    let id = if echo {
        "org.rackforge.test.echo"
    } else {
        "org.rackforge.test.hold"
    };
    let plugins = BTreeMap::from([(id.to_owned(), instrument(id, value))]);
    let engine = RackEngine::build(
        &plugins,
        &[slot("rack.test/a", id, None)],
        48_000,
        FRAMES,
        2,
    )
    .unwrap();
    RackStage::new(engine, 48_000)
}

impl Stage {
    fn new(echo: bool) -> Self {
        let telemetry = RenderTelemetry::new(1);
        Self {
            rack: build(1., echo),
            pool: RenderPool::with_workers(0, telemetry.clone()),
            telemetry,
        }
    }
    fn change(&mut self, value: f32) {
        let mut next = build(value, false);
        next.inherit(&mut self.rack);
        self.rack = next;
    }
    fn send(&mut self, source: u32, data: [u8; 3]) {
        let mut event = note(data[0], data[1]);
        event.source = MidiSourceKey::new(source);
        event.packet.data = data;
        self.rack.route(event, &mut Default::default());
    }
    fn block(&mut self) -> [f32; FRAMES as usize * 2] {
        let mut output = [0.; FRAMES as usize * 2];
        self.rack
            .render(
                &mut self.pool,
                &self.telemetry,
                FRAMES,
                1_333_333,
                None,
                &mut output,
            )
            .unwrap();
        output
    }
    #[track_caller]
    fn expect(&mut self, level: f32) {
        let output = self.block();
        assert!(
            output.iter().all(|&v| v == level),
            "expected {level}, got {}",
            output[0]
        );
    }
}

#[test]
fn sustain_is_inherited_without_retrigger_and_pedal_up_reaches_both() {
    let mut stage = Stage::new(false);
    stage.send(1, [0x90, 60, 80]);
    stage.send(1, [0xb0, 64, 127]);
    stage.send(1, [0x80, 60, 0]);
    stage.expect(1.);
    stage.change(10.);
    stage.expect(1.);
    stage.send(1, [0x90, 62, 90]);
    stage.send(1, [0x80, 62, 0]);
    stage.expect(11.);
    stage.send(2, [0xb0, 64, 0]);
    stage.send(1, [0xb1, 64, 0]);
    stage.expect(11.);
    stage.send(1, [0xb0, 64, 0]);
    stage.expect(0.);
}

#[test]
fn repeated_pitch_releases_oldest_owner_across_three_racks() {
    let mut stage = Stage::new(false);
    stage.send(1, [0x90, 60, 100]);
    stage.expect(1.);
    stage.change(10.);
    stage.send(1, [0x90, 60, 100]);
    stage.expect(11.);
    stage.change(100.);
    stage.send(2, [0x90, 60, 90]);
    stage.expect(111.);
    stage.send(1, [0x90, 60, 0]);
    stage.expect(110.);
    stage.send(2, [0x80, 60, 40]);
    stage.expect(10.);
    stage.send(1, [0x80, 60, 30]);
    stage.expect(0.);
}

#[test]
fn sustain_engaged_after_switch_and_emergency_reset() {
    let mut stage = Stage::new(false);
    stage.send(3, [0x92, 61, 100]);
    stage.expect(1.);
    stage.change(10.);
    stage.send(3, [0xb2, 64, 100]);
    stage.send(3, [0x82, 61, 0]);
    stage.send(3, [0x92, 62, 80]);
    stage.expect(11.);
    stage.rack.reset();
    stage.expect(0.);
    stage.send(3, [0x92, 62, 80]);
    stage.send(3, [0x82, 62, 0]);
    stage.expect(0.);
}

#[test]
fn delay_repeats_after_silence_and_retirement_retries_when_full() {
    let mut stage = Stage::new(true);
    stage.send(1, [0x90, 60, 90]);
    stage.expect(1.);
    stage.change(10.);
    stage.send(1, [0x80, 60, 0]);
    stage.send(1, [0x90, 61, 90]);
    for level in [10., 10.5, 10.25, 10.125, 10.] {
        stage.expect(level);
    }
    stage
        .rack
        .reclaim(|_| panic!("retired before quiet window"));
    for _ in 0..1500 {
        stage.expect(10.);
    }
    let mut attempts = 0;
    stage.rack.reclaim(|layer| {
        attempts += 1;
        Err(layer)
    });
    stage.rack.reclaim(|_| {
        attempts += 1;
        Ok(())
    });
    stage.rack.reclaim(|_| panic!("retired twice"));
    assert_eq!(attempts, 2);
}

#[test]
fn keys_have_no_tail_timeout_but_continuous_output_fades_after_release() {
    let mut stage = Stage::new(false);
    stage.send(1, [0x90, 60, 100]);
    stage.expect(1.);
    stage.change(10.);
    let limit = 8 * 48000 / FRAMES;
    for _ in 0..=limit {
        stage.expect(1.);
    }
    // This fixture deliberately ignores CC123. The host must still
    // bound any remaining audio, including self-oscillating feedback.
    stage.send(1, [0xb0, 123, 0]);
    for _ in 0..limit - 1 {
        stage.block();
    }
    let fade = stage.block();
    assert!(fade[0] > 0. && fade[0] < 0.05);
    assert!(fade.windows(2).all(|w| w[0] >= w[1]));
    stage.expect(0.);
}

#[test]
fn rapid_switch_retains_keys_before_effects_and_bounds_overlap() {
    let mut stage = Stage::new(false);
    stage.send(1, [0x90, 60, 90]);
    stage.expect(1.);
    stage.change(10.);
    stage.send(1, [0x90, 61, 90]);
    stage.expect(11.);
    stage.send(1, [0xb0, 123, 0]);
    // CC123 also releases the first rack. Play new notes in the next two.
    stage.change(100.);
    stage.send(1, [0x90, 62, 90]);
    stage.expect(111.);
    stage.change(1000.);
    stage.send(1, [0x90, 63, 90]);
    stage.expect(1110.);
    stage.change(10000.);
    stage.expect(1100.);
    stage.send(1, [0x80, 62, 0]);
    stage.expect(1000.);
    stage.send(1, [0x80, 63, 0]);
    stage.expect(0.);
}

#[test]
fn a_new_conductor_can_claim_the_key_without_losing_its_release() {
    let mut stage = Stage::new(false);
    let mut key = note(0x90, 60);
    stage.rack.route(key, &mut Default::default());
    stage.expect(1.);
    stage.change(10.);
    key.packet.data[0] = 0x80;
    assert!(stage.rack.release_previous(key));
    stage.expect(0.);
}

#[test]
#[ignore = "manual release-profile timing under three simultaneous Live racks"]
fn measure_overlapping_racks() {
    use std::time::Instant;
    let mut stage = Stage::new(false);
    let mut expected = 0.;
    for (key, value) in [(60, 1.), (61, 10.), (62, 100.)] {
        if key != 60 {
            stage.change(value);
        }
        stage.send(1, [0x90, key, 100]);
        expected += value;
        for _ in 0..128 {
            stage.expect(expected);
        }
        let mut samples = Vec::with_capacity(10_000);
        for _ in 0..10000 {
            let start = Instant::now();
            let block = stage.block();
            samples.push(start.elapsed().as_nanos());
            assert!(block.iter().all(|&sample| sample == expected));
        }
        samples.sort_unstable();
        let overruns = samples.iter().filter(|&&ns| ns > 1_333_333).count();
        eprintln!(
            "racks={} p50_ns={} p99_ns={} max_ns={} overruns={overruns}",
            key - 59,
            samples[5000],
            samples[9900],
            samples[9999]
        );
    }
}

#[test]
fn repeated_disconnects_across_racks_keep_the_other_keyboard_playing() {
    let mut stage = Stage::new(false);
    for generation in 0..48 {
        let port = 10 + generation;
        stage.send(port, [0xb0, 64, 127]);
        stage.send(port, [0x90, 60, 80]);
        stage.expect(1.);
        stage.change(10.);
        stage.send(port, [0x90, 60, 90]);
        stage.expect(11.);
        stage.change(100.);
        stage.send(2, [0x90, 60, 100]);
        stage.expect(111.);
        // The controller disconnects with both attacks and the pedal down.
        stage.send(port, [0xb0, 64, 0]);
        stage.send(port, [0x80, 60, 0]);
        stage.send(port, [0x80, 60, 0]);
        stage.expect(100.);
        stage.send(2, [0x90, 60, 0]);
        stage.expect(0.);
        stage.change(1.);
        stage.expect(0.);
    }
}
