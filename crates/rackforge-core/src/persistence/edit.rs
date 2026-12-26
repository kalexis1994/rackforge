//! Undo only the files touched by a compound edit. An installed journal means
//! rollback, even if every destination had already been written at process exit.
use super::{changes, project::check_entry};
use crate::state_store::sync_parent;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
};

const PENDING: &str = ".rackforge-edit.pending";
const MANIFEST: &str = "originals.bin";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Originals {
    schema: u32,
    files: BTreeMap<PathBuf, Option<String>>,
}

fn destination(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut parts = relative.components();
    let folder = parts.next().and_then(|c| c.as_os_str().to_str());
    ensure!(
        matches!(folder, Some("performance" | "sessions" | "plugins"))
            && relative.components().count() >= 2,
        "invalid edit destination"
    );
    if folder == Some("sessions") {
        ensure!(
            session_paths().iter().any(|p| relative == p),
            "invalid session destination"
        );
    }
    let mut path = root.to_owned();
    for part in relative.components() {
        ensure!(
            matches!(part, Component::Normal(_))
                && !part.as_os_str().to_string_lossy().contains(':'),
            "unsafe edit path"
        );
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                check_entry(&path)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}

fn digest(path: &Path) -> Result<String> {
    ensure!(check_entry(path)?.is_file(), "expected regular document");
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn unique_directory(root: &Path, kind: &str) -> Result<PathBuf> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    Ok(root.join(format!(
        ".rackforge-edit-{kind}-{}-{now}",
        std::process::id()
    )))
}

fn retire(root: &Path) -> Result<()> {
    let garbage = unique_directory(root, "finished")?;
    fs::rename(root.join(PENDING), &garbage)?;
    // The decision is final once the rename succeeds. Do not report an undo
    // to the host after the journal has already left the pending namespace.
    if let Err(error) = sync_parent(&garbage) {
        eprintln!("EDIT_DIRECTORY_SYNC_FAILED {error:#}");
    }
    if let Err(error) = fs::remove_dir_all(&garbage) {
        eprintln!("EDIT_CLEANUP_FAILED {} {error}", garbage.display());
    }
    Ok(())
}

pub(crate) fn ensure_clean(root: &Path) -> Result<()> {
    ensure!(
        !root.join(PENDING).try_exists()?,
        "unfinished project edit requires recovery"
    );
    Ok(())
}

/// Called under the Desktop lease, before snapshot activation or loading any document.
pub(crate) fn recover(root: &Path) -> Result<()> {
    if !root.join(PENDING).try_exists()? {
        return Ok(());
    }
    let _lease = lock(root)?;
    rollback(root)
}

fn lock(root: &Path) -> Result<File> {
    let lease = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".rackforge-edit.lock"))?;
    lease.try_lock().context("another project edit is active")?;
    Ok(lease)
}

fn rollback(root: &Path) -> Result<()> {
    let journal = root.join(PENDING);
    if !journal.try_exists()? {
        return Ok(());
    }
    ensure!(
        check_entry(&journal)?.is_dir(),
        "invalid project edit journal"
    );
    let manifest = journal.join(MANIFEST);
    check_entry(&manifest)?;
    let bytes = fs::read(manifest)?;
    ensure!(bytes.len() >= 32, "truncated edit journal");
    let (payload, checksum) = bytes.split_at(bytes.len() - 32);
    ensure!(
        Sha256::digest(payload)[..] == *checksum,
        "damaged edit journal"
    );
    let originals: Originals = serde_json::from_slice(payload)?;
    ensure!(originals.schema == 1, "unsupported edit journal");
    // Check every original before restoring any of them. A missing numbered
    // file is legal only when a previous recovery already moved it back.
    for (index, (relative, expected)) in originals.files.iter().enumerate() {
        let target = destination(root, relative)?;
        let source = journal.join(index.to_string());
        if let Some(expected) = expected {
            let original = if source.try_exists()? {
                &source
            } else {
                &target
            };
            ensure!(
                digest(original)? == *expected,
                "damaged original {}",
                relative.display()
            );
        }
    }
    for (index, (relative, expected)) in originals.files.iter().enumerate() {
        let target = destination(root, relative)?;
        let source = journal.join(index.to_string());
        if let Some(expected) = expected {
            if source.try_exists()? {
                if target.try_exists()? && digest(&target)? == *expected {
                    continue;
                }
                fs::rename(&source, &target)?;
                sync_parent(&target)?;
                sync_parent(&source)?;
            }
        } else if target.try_exists()? {
            fs::remove_file(&target)?;
            sync_parent(&target)?;
        }
    }
    retire(root)
}

pub(crate) fn session_paths() -> [PathBuf; 3] {
    [
        "live.main.json",
        "live.main.previous-rackforge-session",
        "live.main.json.damaged",
    ]
    .map(|name| Path::new("sessions").join(name))
}

pub(crate) struct Edit {
    root: PathBuf,
    active: bool,
    _write: changes::Write,
    _lease: File,
}

impl Edit {
    pub(crate) fn begin(root: &Path, paths: impl IntoIterator<Item = PathBuf>) -> Result<Self> {
        let write = changes::writing(root);
        fs::create_dir_all(root)?;
        let lease = lock(root)?;
        ensure_clean(root)?;
        let stage = unique_directory(root, "preparing")?;
        fs::create_dir(&stage)?;
        let prepare = || -> Result<()> {
            let mut files = BTreeMap::new();
            for relative in paths {
                destination(root, &relative)?;
                files.insert(relative, None);
            }
            for (index, (relative, original)) in files.iter_mut().enumerate() {
                let target = destination(root, relative)?;
                if !target.try_exists()? {
                    continue;
                }
                ensure!(
                    check_entry(&target)?.is_file(),
                    "cannot replace {}",
                    target.display()
                );
                let saved = stage.join(index.to_string());
                let mut copy = File::create_new(&saved)?;
                io::copy(&mut File::open(&target)?, &mut copy)?;
                copy.sync_all()?;
                *original = Some(digest(&saved)?);
            }
            let mut file = File::create_new(stage.join(MANIFEST))?;
            use std::io::Write;
            let payload = serde_json::to_vec(&Originals { schema: 1, files })?;
            file.write_all(&payload)?;
            file.write_all(&Sha256::digest(&payload))?;
            file.sync_all()?;
            drop(file);
            sync_parent(&stage.join(MANIFEST))?;
            fs::rename(&stage, root.join(PENDING))?;
            sync_parent(&stage)
        };
        if let Err(e) = prepare() {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
        Ok(Self {
            root: root.to_owned(),
            active: true,
            _write: write,
            _lease: lease,
        })
    }

    pub(crate) fn run<T>(mut self, apply: impl FnOnce() -> Result<T>) -> Result<T> {
        let result = apply().and_then(|value| {
            retire(&self.root)?;
            Ok(value)
        });
        self.active = false;
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                if let Err(undo) = rollback(&self.root) {
                    bail!("edit failed ({error:#}), rollback requires restart ({undo:#})")
                }
                Err(error)
            }
        }
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        if self.active
            && let Err(error) = rollback(&self.root)
        {
            eprintln!("EDIT_ROLLBACK_FAILED {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::{project::recovery::History, tests::Fixture};
    #[test]
    fn process_exit_before_and_after_the_decision() -> Result<()> {
        const ROOT: &str = "RACKFORGE_DISPOSABLE_EDIT_TEST";
        let relative = PathBuf::from("plugins/test/value");
        if let Some(root) = std::env::var_os(ROOT) {
            let root = PathBuf::from(root);
            let file = root.join(&relative);
            ensure!(fs::read(&file)? == b"before", "unexpected fixture");
            Edit::begin(&root, [relative])?.run(|| {
                fs::write(&file, "after")?;
                if std::env::var_os("RACKFORGE_EXIT_BEFORE_COMMIT").is_some() {
                    std::process::exit(73);
                }
                Ok(())
            })?;
            std::process::exit(74);
        }
        for committed in [false, true] {
            let f = Fixture::new();
            let root = f.data();
            fs::create_dir_all(root.join("plugins/test"))?;
            fs::write(root.join(&relative), "before")?;
            let mut child = std::process::Command::new(std::env::current_exe()?);
            child
                .args([
                    "--exact",
                    "persistence::edit::tests::process_exit_before_and_after_the_decision",
                ])
                .env(ROOT, &root)
                .env_remove("RACKFORGE_EXIT_BEFORE_COMMIT");
            if !committed {
                child.env("RACKFORGE_EXIT_BEFORE_COMMIT", "1");
            }
            assert_eq!(
                child.status()?.code(),
                Some(if committed { 74 } else { 73 })
            );
            recover(&root)?;
            recover(&root)?;
            assert_eq!(
                fs::read_to_string(root.join(&relative))?,
                if committed { "after" } else { "before" }
            );
        }
        Ok(())
    }

    #[test]
    fn reopening_resumes_partial_undo_before_loading_history() -> Result<()> {
        let f = Fixture::new();
        f.project()?;
        let root = f.data();
        let a = PathBuf::from("performance/racks/rack.imported.current.json");
        let b = PathBuf::from("performance/songs/song.imported.current.json");
        let first = fs::read(root.join(&a))?;
        let second = fs::read(root.join(&b))?;
        let mut pending = Edit::begin(&root, [a.clone(), b.clone()])?;
        assert!(Edit::begin(&root, [a.clone()]).is_err());
        fs::write(root.join(&a), "modified")?;
        fs::remove_file(root.join(&b))?;
        // Simulate termination after the first rename during undo.
        fs::rename(root.join(PENDING).join("0"), root.join(&a))?;
        pending.active = false;
        drop(pending);
        let history = History::open(&root)?;
        assert_eq!(fs::read(root.join(a))?, first);
        assert_eq!(fs::read(root.join(b))?, second);
        ensure_clean(&root)?;
        history.save(false, || Ok(()))?;
        Ok(())
    }

    #[test]
    fn unsafe_or_corrupt_journal_never_overwrites_the_project() -> Result<()> {
        let f = Fixture::new();
        f.project()?;
        let root = f.data();
        assert!(Edit::begin(&root, ["plugins/../../foreign".into()]).is_err());
        let session = session_paths()[0].clone();
        let mut edit = Edit::begin(&root, [session.clone()])?;
        edit.active = false;
        drop(edit);
        fs::write(root.join(PENDING).join("0"), "broken")?;
        let before = fs::read(root.join(&session))?;
        assert!(History::open(&root).is_err());
        assert_eq!(fs::read(root.join(session))?, before);
        Ok(())
    }
}
