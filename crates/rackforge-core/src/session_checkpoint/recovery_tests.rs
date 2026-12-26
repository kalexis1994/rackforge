use super::tests::{session, temporary_data_root};
use super::*;
use rackforge_session_api::{DEFAULT_LIVE_INSTANCE_ID, DEFAULT_LIVE_SESSION_ID};

#[test]
fn two_restarts_ignore_pending_play_in_the_legacy_windows_gap() {
    let root = temporary_data_root("restart");
    let store = SessionCheckpointStore::live(&root);
    let live = session(SurfaceMode::Live, "organ");
    store.save(&live).unwrap();
    let backup = store.path.with_extension(publication::BACKUP);
    fs::rename(&store.path, &backup).unwrap();
    let pending = session(SurfaceMode::Play, "piano");
    fs::write(
        store.path.with_extension("json.tmp"),
        serde_json::to_vec(&SessionCheckpoint::from_state(&pending)).unwrap(),
    )
    .unwrap();
    for _ in 0..2 {
        let restored = SessionCheckpointStore::live(&root)
            .restore(&live.session_id)
            .unwrap();
        assert!(restored.recovered_from_backup);
        assert_eq!(restored.active_mode, Some(SurfaceMode::Live));
        assert_eq!(restored.selected_sounds[DEFAULT_LIVE_INSTANCE_ID], "organ");
    }
    store.save(&pending).unwrap();
    let current = store.restore(&live.session_id).unwrap();
    assert!(!current.recovered_from_backup);
    assert_eq!(current.active_mode, Some(SurfaceMode::Play));
    assert_eq!(current.selected_sounds[DEFAULT_LIVE_INSTANCE_ID], "piano");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pending_first_save_is_never_a_committed_session() {
    let root = temporary_data_root("pending");
    let store = SessionCheckpointStore::live(&root);
    let state = session(SurfaceMode::Play, "piano");
    store.save(&state).unwrap();
    fs::rename(&store.path, store.path.with_extension("json.tmp")).unwrap();
    assert_eq!(store.restore(&state.session_id).unwrap().active_mode, None);
    store.save(&state).unwrap();
    assert_eq!(
        store.active_mode(&state.session_id).unwrap(),
        Some(SurfaceMode::Play)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn truncated_primary_recovers_and_retains_evidence_on_next_save() {
    let root = temporary_data_root("truncated");
    let store = SessionCheckpointStore::live(&root);
    let live = session(SurfaceMode::Live, "organ");
    let play = session(SurfaceMode::Play, "piano");
    store.save(&live).unwrap();
    store.save(&play).unwrap();
    let damaged = br#"{"schema_version":4,"session_id":"#;
    fs::write(&store.path, damaged).unwrap();
    let snapshot = store.restore(&live.session_id).unwrap();
    assert!(snapshot.recovered_from_backup);
    store.save(&play).unwrap();
    assert_eq!(
        fs::read(store.path.with_extension("json.damaged")).unwrap(),
        damaged
    );
    assert_eq!(snapshot.active_mode, Some(SurfaceMode::Live));
    assert_eq!(snapshot.selected_sounds[DEFAULT_LIVE_INSTANCE_ID], "organ");
    assert_eq!(
        store.active_mode(&live.session_id).unwrap(),
        Some(SurfaceMode::Play)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_or_foreign_documents_are_never_overwritten_by_defaults() {
    let root = temporary_data_root("protected");
    let store = SessionCheckpointStore::live(&root);
    let state = session(SurfaceMode::Live, "organ");
    let backup = store.path.with_extension(publication::BACKUP);
    store.save(&state).unwrap();
    let valid = fs::read(&store.path).unwrap();
    let mut future = SessionCheckpoint::from_state(&state);
    future.schema_version += 1;
    let mut foreign = SessionCheckpoint::from_state(&state);
    foreign.session_id = "other.session".into();
    for bytes in [
        serde_json::to_vec(&future).unwrap(),
        serde_json::to_vec(&foreign).unwrap(),
        b"{}".to_vec(),
    ] {
        fs::write(&backup, &valid).unwrap();
        fs::write(&store.path, &bytes).unwrap();
        assert!(store.restore(&state.session_id).is_err());
        assert!(store.save(&state).is_err());
        assert_eq!(fs::read(&store.path).unwrap(), bytes);
        fs::remove_file(&store.path).unwrap();
        fs::write(&backup, &bytes).unwrap();
        assert!(store.restore(&state.session_id).is_err());
        assert!(store.save(&state).is_err());
        assert_eq!(fs::read(&backup).unwrap(), bytes);
    }
    fs::remove_file(backup).unwrap();
    fs::write(&store.path, b"{").unwrap();
    assert!(store.save(&state).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), b"{");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn all_supported_versions_restore_with_their_original_live_semantics() {
    let root = temporary_data_root("schema");
    let store = SessionCheckpointStore::live(&root);
    let state = session(SurfaceMode::Play, "piano");
    store.save(&state).unwrap();
    for version in 1..=CHECKPOINT_SCHEMA_VERSION {
        let document = serde_json::json!({
            "schema_version": version, "session_id": DEFAULT_LIVE_SESSION_ID, "active_mode": SurfaceMode::Play
        });
        fs::write(&store.path, serde_json::to_vec(&document).unwrap()).unwrap();
        let restored = store.restore(&state.session_id).unwrap();
        assert_eq!(restored.active_mode, Some(SurfaceMode::Play));
        assert_eq!(restored.live.is_some(), version >= 2);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_staging_keeps_the_current_session_readable() {
    let root = temporary_data_root("blocked");
    let store = SessionCheckpointStore::live(&root);
    let state = session(SurfaceMode::Play, "piano");
    store.save(&state).unwrap();
    fs::create_dir(store.path.with_extension("json.tmp")).unwrap();
    assert!(store.save(&session(SurfaceMode::Live, "organ")).is_err());
    assert_eq!(
        store.active_mode(&state.session_id).unwrap(),
        Some(SurfaceMode::Play)
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn competing_writer_leaves_the_staged_file_untouched() {
    let root = temporary_data_root("writer");
    let store = SessionCheckpointStore::live(&root);
    let state = session(SurfaceMode::Play, "piano");
    store.save(&state).unwrap();
    let writer = fs::File::options()
        .write(true)
        .open(store.path.with_extension("lock"))
        .unwrap();
    writer.try_lock().unwrap();
    let staged = store.path.with_extension("json.tmp");
    fs::write(&staged, b"pending").unwrap();
    let next = session(SurfaceMode::Live, "organ");
    assert!(store.save(&next).is_err());
    assert_eq!(fs::read(staged).unwrap(), b"pending");
    assert_eq!(
        store.active_mode(&state.session_id).unwrap(),
        Some(SurfaceMode::Play)
    );
    drop(writer);
    store.save(&next).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_sharing_violation_preserves_the_committed_file_until_retry() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = temporary_data_root("sharing");
    let store = SessionCheckpointStore::live(&root);
    let live = session(SurfaceMode::Live, "organ");
    let play = session(SurfaceMode::Play, "piano");
    store.save(&live).unwrap();
    let committed = fs::read(&store.path).unwrap();
    // A reader that permits other reads but denies replacement.
    let reader = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&store.path)
        .unwrap();
    assert!(store.save(&play).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), committed);
    assert_eq!(
        store.active_mode(&live.session_id).unwrap(),
        Some(SurfaceMode::Live)
    );
    drop(reader);
    store.save(&play).unwrap();
    assert_eq!(
        store.active_mode(&play.session_id).unwrap(),
        Some(SurfaceMode::Play)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_lingering_backup_never_overrides_a_newer_commit_or_rotates_on_a_noop() {
    let root = temporary_data_root("primary");
    let store = SessionCheckpointStore::live(&root);
    let live = session(SurfaceMode::Live, "organ");
    let play = session(SurfaceMode::Play, "piano");
    store.save(&live).unwrap();
    let original = fs::read(&store.path).unwrap();
    store.save(&play).unwrap();
    store.save(&play).unwrap();
    assert_eq!(
        fs::read(store.path.with_extension(publication::BACKUP)).unwrap(),
        original
    );
    let restored = store.restore(&play.session_id).unwrap();
    assert!(!restored.recovered_from_backup);
    assert_eq!(restored.active_mode, Some(SurfaceMode::Play));
    assert_eq!(restored.selected_sounds[DEFAULT_LIVE_INSTANCE_ID], "piano");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn delayed_snapshot_cannot_replace_a_newer_commit_in_the_same_host() {
    use rackforge_session_api::Revision;
    let root = temporary_data_root("out-of-order");
    let store = SessionCheckpointStore::live(&root);
    let delayed = store.clone();
    let mut old = session(SurfaceMode::Live, "organ");
    old.revision = Revision::new(4);
    let mut new = session(SurfaceMode::Play, "piano");
    new.revision = Revision::new(5);
    store.save(&new).unwrap();
    assert!(delayed.save(&old).is_err());
    assert_eq!(
        store.active_mode(&new.session_id).unwrap(),
        Some(SurfaceMode::Play)
    );
    let restarted = SessionCheckpointStore::live(&root);
    old.revision = Revision::ZERO;
    restarted.save(&old).unwrap();
    assert_eq!(
        restarted.active_mode(&old.session_id).unwrap(),
        Some(SurfaceMode::Live)
    );
    fs::remove_dir_all(root).unwrap();
}
