"""Check the Windows checkpoint recovery contract in a disposable Cargo harness."""
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

PROBE = r'''
#[test]
fn restart_after_writer_exits_without_cleanup() {
    use std::process::Command;
    const CHILD: &str = "RACKFORGE_REHEARSAL_WRITER";
    let root = std::env::current_dir().unwrap().join("abandoned-writer");
    let store = SessionCheckpointStore::live(&root);
    let id = SessionId::new("audit.session").unwrap();
    let mut state = SessionState::new(id.clone());
    state.active_mode = SurfaceMode::Live;
    let pending = store.path.with_extension("json.tmp");
    if std::env::var_os(CHILD).is_some() {
        let writer = fs::File::options().write(true).open(store.path.with_extension("lock")).unwrap();
        writer.try_lock().unwrap();
        fs::write(&pending, b"{").unwrap();
        // Exit without dropping the lock or running any cleanup code.
        std::process::exit(23);
    }
    assert!(!root.exists());
    store.save(&state).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "restart_after_writer_exits_without_cleanup"])
        .env(CHILD, "1")
        .status().unwrap();
    assert_eq!(status.code(), Some(23));
    assert_eq!(fs::read(&pending).unwrap(), b"{");
    let restarted = SessionCheckpointStore::live(&root);
    assert_eq!(restarted.active_mode(&id).unwrap(), Some(SurfaceMode::Live));
    state.active_mode = SurfaceMode::Play;
    restarted.save(&state).unwrap();
    assert_eq!(restarted.active_mode(&id).unwrap(), Some(SurfaceMode::Play));
    assert!(!pending.exists());
}

#[test]
fn restart_between_backup_and_publish() {
    let dir = std::env::current_dir().unwrap().join("fixture");
    assert!(!dir.exists());
    let store = SessionCheckpointStore::live(&dir);
    let id = SessionId::new("audit.session").unwrap();
    let mut state = SessionState::new(id.clone());
    state.active_mode = SurfaceMode::Live;
    store.save(&state).unwrap();
    let before = store.active_mode(&id).unwrap();
    assert_eq!(before, Some(SurfaceMode::Live));

    // Simulate the exact filesystem state after the first rename. The
    // pending file has a different mode so accidental promotion is visible.
    let pending = SessionCheckpointStore::live(&dir.join("pending"));
    state.active_mode = SurfaceMode::Play;
    pending.save(&state).unwrap();
    fs::copy(&pending.path, store.path.with_extension("json.tmp")).unwrap();
    let backup = store.path.with_extension("previous-rackforge-session");
    fs::rename(&store.path, &backup).unwrap();
    let after = SessionCheckpointStore::live(&dir).active_mode(&id).unwrap();
    println!("committed={before:?}, restart={after:?}, backup exists={}", backup.exists());
    assert_eq!(after, before, "restart should find the last committed mode");
}
'''


def main():
    if sys.platform != "win32":
        raise SystemExit("This rehearsal targets the Windows two-rename protocol.")
    output = ROOT / "target" / "audit-v1"
    output.mkdir(exist_ok=True, parents=True)
    source = ROOT / "crates/rackforge-core/src/session_checkpoint.rs"
    protocol = source.with_suffix("") / "publication.rs"
    if "previous-rackforge-session" not in protocol.read_text(encoding="utf-8"):
        raise SystemExit("Checkpoint protocol changed. Review the simulated interruption.")
    with tempfile.TemporaryDirectory(dir=output) as directory:
        work = Path(directory)
        shutil.copyfile(ROOT / "Cargo.lock", work / "Cargo.lock")
        (work / "Cargo.toml").write_text(
            """[workspace]
[package]
name = "checkpoint-rehearsal"
version = "0.0.0"
edition = "2024"
[lib]
path = "probe.rs"
[dependencies]
rackforge-session-api = {path="../../../crates/rackforge-session-api"}
rackforge-midi-api = {path="../../../crates/rackforge-midi-api"}
serde = {version="1",features=["derive"]}
serde_json="1"
anyhow="1"
""", encoding="utf-8")
        (work / "probe.rs").write_text(
            f'include!({json.dumps(source.as_posix(), ensure_ascii=False)});\n' + PROBE,
            encoding="utf-8")
        return subprocess.run(
            ["cargo", "+1.98.0-x86_64-pc-windows-msvc", "test", "--offline",
             "--manifest-path", str(work / "Cargo.toml"),
             "--target-dir", str(output / "checkpoint-build"), "--", "--nocapture"],
            cwd=ROOT, check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
