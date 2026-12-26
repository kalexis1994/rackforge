//! Manual CPU budget rehearsal, independent of audio hardware and user data.
use super::{FRAMES, Harness, both_slots, note};
use rackforge_core::{
    performance::PerformanceRepository, persistence::SessionWriter,
    session_checkpoint::SessionCheckpointStore,
};
use rackforge_performance_api::PerformanceEdit;
use rackforge_session_api::{DEFAULT_LIVE_SESSION_ID, SessionId, SessionState, SurfaceMode};
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

fn report(label: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    let n = samples.len();
    assert!(n > 0);
    eprintln!(
        "{label}: n={n} p50={:?} p95={:?} p99={:?} max={:?}",
        samples[n / 2],
        samples[n * 95 / 100],
        samples[n * 99 / 100],
        samples[n - 1]
    );
}

#[test]
#[ignore = "manual Live write and render budget measurement"]
fn measure_live_publication() -> anyhow::Result<()> {
    let root = std::env::temp_dir().join(format!("rackforge-budget-{}", std::process::id()));
    fs::create_dir(&root)?;
    let mut repository = PerformanceRepository::load_or_empty(Some(&root))?;
    let writer = SessionWriter::start(SessionCheckpointStore::live(&root))?;
    let mut session = SessionState::new(SessionId::new(DEFAULT_LIVE_SESSION_ID).unwrap());
    session.active_mode = SurfaceMode::Live;
    let mut rack = Harness::new(&both_slots(), 0);
    rack.engine
        .route(note(0x90, 60), None, &mut Default::default());
    for _ in 0..128 {
        assert_eq!(rack.block(FRAMES), 11.0);
    }
    const BLOCKS: usize = 3000;
    let budget = Duration::from_secs_f64(FRAMES as f64 / 48_000.);
    for publish in [false, true] {
        let stop = AtomicBool::new(false);
        let mut samples = Vec::with_capacity(BLOCKS);
        let mut output = [0.; FRAMES as usize * 2];
        let mut late = 0;
        thread::scope(|scope| -> anyhow::Result<()> {
            let publisher = scope.spawn(|| -> anyhow::Result<Vec<Duration>> {
                let mut writes = Vec::new();
                while publish && !stop.load(Ordering::Acquire) {
                    let start = Instant::now();
                    publish_edit(&mut repository, &mut session, &writer, writes.len())?;
                    writes.push(start.elapsed());
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(writes)
            });
            let mut next = Instant::now();
            for _ in 0..BLOCKS {
                while Instant::now() < next {
                    std::hint::spin_loop();
                }
                let start = Instant::now();
                let result = rack.engine.render(
                    &mut rack.pool,
                    &rack.telemetry,
                    FRAMES,
                    1_000_000,
                    None,
                    &mut output,
                );
                let end = Instant::now();
                samples.push(end - start);
                next += budget;
                if end > next {
                    late += 1;
                    next = end;
                }
                if result.is_err() || output.iter().any(|&v| v != 11.0) {
                    stop.store(true, Ordering::Release);
                    anyhow::bail!("render failed or changed under load");
                }
            }
            stop.store(true, Ordering::Release);
            let writes = publisher.join().unwrap()?;
            if publish {
                report("pattern + checkpoint", writes);
            }
            Ok(())
        })?;
        eprintln!(
            "publish={publish} budget={budget:?} render_overruns={} late_including_scheduling={late}",
            samples.iter().filter(|&&s| s > budget).count()
        );
        report("render", samples);
    }
    drop(writer);
    let restored = SessionCheckpointStore::live(&root);
    assert_eq!(
        restored.master_level(&session.session_id)?,
        Some(session.master_level)
    );
    assert_eq!(
        PerformanceRepository::load_or_empty(Some(&root))?.revision(),
        repository.revision()
    );
    fs::remove_dir_all(root)?;
    Ok(())
}

fn publish_edit(
    repository: &mut PerformanceRepository,
    session: &mut SessionState,
    writer: &SessionWriter,
    number: usize,
) -> anyhow::Result<()> {
    let pattern = serde_json::from_value(serde_json::json!({
        "id": "pattern.test",
        "name": format!("Live {number}"),
        "length_ticks": 960,
    }))?;
    repository.commit_live_edits(
        &repository.revision(),
        [PerformanceEdit::PutPattern { pattern }],
        session,
        writer,
    )?;
    // A revision alone can be deduplicated. Change a serialized field every time.
    session.master_level = rackforge_session_api::MasterLevel::from_midi(90 + (number % 2) as u8);
    session.revision = session.revision.next().unwrap();
    writer.save(session)?;
    writer.flush()
}
