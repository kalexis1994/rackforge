use super::*;
use crate::{
    performance::{PerformanceBootstrap, PerformanceRepository},
    state_store::PluginStateStore,
    storage::PluginStorage,
};
use rackforge_plugin_api::{PROGRAM_SCHEMA_VERSION, ProgramDocument};
use rackforge_session_api::{DEFAULT_LIVE_SESSION_ID, SessionId, SurfaceMode};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const ORGAN: &str = "org.rackforge.organ";
pub(super) struct Fixture(PathBuf);
impl Fixture {
    pub(super) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "rf-recovery-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    pub(super) fn data(&self) -> PathBuf {
        self.0.join("data")
    }
    fn session(&self) -> SessionState {
        let mut state = SessionState::new(SessionId::new(DEFAULT_LIVE_SESSION_ID).unwrap());
        state.active_mode = SurfaceMode::Play;
        state
    }
    pub(super) fn project(&self) -> Result<()> {
        let data = self.data();
        let mut states = PluginStateStore::new(Some(&data))?;
        let reference = states.put(
            ORGAN,
            "1.0.0",
            1,
            Some("factory.one".into()),
            b"organ state",
        )?;
        states.save_preset("Stage", reference.clone())?;
        let performance = PerformanceRepository::load_or_bootstrap(
            Some(&data),
            PerformanceBootstrap {
                plugin_id: ORGAN.into(),
                state: reference,
                name: "Concert".into(),
            },
        )?;
        let mut state = self.session();
        state.live = performance.initial_live_state();
        state.active_mode = SurfaceMode::Live;
        SessionCheckpointStore::live(&data).save(&state)?;
        PluginStorage::new(&data).save_program(
            std::path::Path::new("programs/warm.rackforge-program.json"),
            &ProgramDocument {
                schema_version: PROGRAM_SCHEMA_VERSION,
                id: "user.warm".into(),
                name: "Warm".into(),
                plugin_id: ORGAN.into(),
                plugin_version: "1.0.0".into(),
                plugin_state_version: 1,
                payload_version: 1,
                category: None,
                tags: Vec::new(),
                payload: serde_json::json!({"volume":7}),
            },
        )?;
        let path = data.join("sessions/live.main.json");
        let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        json["selected_sounds"][format!("desktop.{ORGAN}")] = "custom.user.warm".into();
        fs::write(path, serde_json::to_vec(&json)?)?;
        Ok(())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn burst_is_ordered_and_drop_drains_the_last_change() -> Result<()> {
    let f = Fixture::new();
    let store = SessionCheckpointStore::live(&f.data());
    let writer = SessionWriter::start(store.clone())?;
    let mut state = f.session();
    for index in 1..=200 {
        state.revision = Revision::new(index);
        state.active_mode = if index % 2 == 0 {
            SurfaceMode::Live
        } else {
            SurfaceMode::Play
        };
        writer.save(&state)?;
    }
    assert!(writer.save(&f.session()).is_err());
    writer.flush()?;
    assert_eq!(
        store.active_mode(&state.session_id)?,
        Some(SurfaceMode::Live)
    );
    state.revision = Revision::new(201);
    state.active_mode = SurfaceMode::Play;
    writer.save(&state)?;
    drop(writer);
    assert_eq!(
        store.active_mode(&state.session_id)?,
        Some(SurfaceMode::Play)
    );
    Ok(())
}

#[test]
fn failed_publication_reaches_the_host_and_a_later_save_recovers() -> Result<()> {
    let f = Fixture::new();
    fs::write(f.data(), b"blocked")?;
    let writer = SessionWriter::start(SessionCheckpointStore::live(&f.data()))?;
    writer.save(&f.session())?;
    assert!(writer.flush().is_err());
    assert!(writer.take_error().is_some());
    fs::remove_file(f.data())?;
    writer.save(&f.session())?;
    writer.flush()
}

#[test]
fn resume_rejects_other_programs_versions_and_damaged_bytes() -> Result<()> {
    let f = Fixture::new();
    let dir = f.data().join("states/live");
    let writer = SessionWriter::start(SessionCheckpointStore::live(&f.data()))?;
    for plugin in [ORGAN, "org.rackforge.piano"] {
        writer.save_instrument(InstrumentState::new(
            &dir,
            plugin,
            "1.0",
            Some("one"),
            plugin.as_bytes().to_vec(),
        ))?;
    }
    writer.flush()?;
    assert_eq!(
        InstrumentState::read(&dir, ORGAN, "1.0", Some("one"))?.unwrap(),
        ORGAN.as_bytes()
    );
    assert!(InstrumentState::read(&dir, ORGAN, "1.0", Some("two"))?.is_none());
    assert!(InstrumentState::read(&dir, ORGAN, "2.0", Some("one"))?.is_none());
    let path = dir.join(format!("{ORGAN}.rfresume"));
    let mut bytes = fs::read(&path)?;
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(path, bytes)?;
    assert!(InstrumentState::read(&dir, ORGAN, "1.0", Some("one")).is_err());
    Ok(())
}

#[test]
fn project_round_trip_keeps_the_rack_preset_program_and_session_together() -> Result<()> {
    let f = Fixture::new();
    f.project()?;
    let backup = f.0.join("backup");
    let restored = f.0.join("restored");
    fs::write(f.data().join("performance/racks/.test.json.tmp.1"), b"{")?;
    project::backup(&f.data(), &backup)?;
    project::verify(&backup)?;
    project::restore(&backup, &restored)?;
    let session = SessionCheckpointStore::live(&restored).restore(&f.session().session_id)?;
    assert_eq!(session.active_mode, Some(SurfaceMode::Live));
    assert_eq!(
        session.selected_sounds[&format!("desktop.{ORGAN}")],
        "custom.user.warm"
    );
    let library = PerformanceRepository::inspect(&restored)?;
    assert_eq!(library.library().songs.len(), 1);
    assert_eq!(library.library().setlists.len(), 1);
    let reference = library.library().racks[0].slots[0].state.as_ref().unwrap();
    let states = PluginStateStore::new(Some(&restored))?;
    assert_eq!(states.read(reference)?, b"organ state");
    assert_eq!(states.list_presets(ORGAN)?.len(), 1);
    assert_eq!(PluginStorage::new(&restored).list_programs(ORGAN)?.len(), 1);
    assert!(!restored.join("performance/racks/.test.json.tmp.1").exists());
    assert!(project::restore(&backup, &f.data()).is_err());
    assert!(project::backup(&f.data(), &f.data().join("recursive")).is_err());
    Ok(())
}

#[test]
fn corrupt_backup_cannot_publish_a_partial_project() -> Result<()> {
    let f = Fixture::new();
    f.project()?;
    let backup = f.0.join("backup");
    project::backup(&f.data(), &backup)?;
    fs::write(backup.join("data/sessions/live.main.json"), b"{}")?;
    let target = f.0.join("new");
    assert!(project::restore(&backup, &target).is_err());
    assert!(!target.exists());
    Ok(())
}

#[test]
fn broken_references_are_rejected_before_backup() -> Result<()> {
    for path in ["states/blobs", "plugins", "performance/racks"] {
        let f = Fixture::new();
        f.project()?;
        fs::rename(f.data().join(path), f.0.join("missing"))?;
        let backup = f.0.join("backup");
        assert!(project::backup(&f.data(), &backup).is_err(), "{path}");
        assert!(!backup.exists());
    }
    Ok(())
}

#[test]
fn asynchronous_audio_reply_is_bound_to_the_instrument_at_request_time() -> Result<()> {
    let f = Fixture::new();
    let dir = f.data().join("states/live");
    let writer = SessionWriter::start(SessionCheckpointStore::live(&f.data()))?;
    let (sender, receiver) = mpsc::sync_channel(1);
    writer.save_instrument(InstrumentState::pending(
        &dir,
        ORGAN,
        "1.0",
        Some("slow"),
        receiver,
    ))?;
    writer.save(&f.session())?;
    sender.send(Ok(vec![1, 2, 3])).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Some(flush) = writer.try_begin_flush()? {
            flush.recv_timeout(std::time::Duration::from_secs(5))??;
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(
        InstrumentState::read(&dir, ORGAN, "1.0", Some("slow"))?,
        Some(vec![1, 2, 3])
    );
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(sender);
    writer.save_instrument(InstrumentState::pending(
        &dir,
        ORGAN,
        "1.0",
        Some("fast"),
        receiver,
    ))?;
    assert!(writer.flush().is_err());
    assert_eq!(
        InstrumentState::read(&dir, ORGAN, "1.0", Some("fast"))?,
        None
    );
    assert_eq!(
        InstrumentState::read(&dir, ORGAN, "1.0", Some("slow"))?,
        Some(vec![1, 2, 3])
    );
    Ok(())
}

#[test]
fn queued_instrument_is_included_but_a_later_edit_rejects_the_snapshot() -> Result<()> {
    let f = Fixture::new();
    f.project()?;
    let history = project::recovery::History::open(&f.data())?;
    let writer = SessionWriter::start(SessionCheckpointStore::live(&f.data()))?;
    let dir = f.data().join("states/live");
    let save = |value| {
        writer.save_instrument(InstrumentState::new(
            &dir,
            ORGAN,
            "1.0",
            Some("custom.user.warm"),
            vec![value],
        ))
    };
    save(1)?;
    let stable = writer.stability_check();
    let files = history.stability_check()?;
    writer.flush()?;
    let id = history
        .save(false, || {
            files()?;
            stable()
        })?
        .unwrap();
    let stable = writer.stability_check();
    save(2)?;
    writer.flush()?;
    assert!(history.save(false, stable).is_err());
    assert_eq!(history.status()?.entries.len(), 1);
    drop(writer);
    history.queue(&id)?;
    history.activate()?;
    assert_eq!(
        InstrumentState::read(&dir, ORGAN, "1.0", Some("custom.user.warm"))?,
        Some(vec![1])
    );
    Ok(())
}
