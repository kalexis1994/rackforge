//! Offline, verified data-root snapshots. The original project is never modified.
pub mod recovery;
use super::validation;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

const ROOTS: &[&str] = &[
    "sessions",
    "performance",
    "states",
    "plugins",
    "controller-maps",
    "controller-settings.json",
];
const MANIFEST: &str = "rackforge-project.json";
type Files = BTreeMap<String, String>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    files: Files,
}

pub fn command(args: &[String]) -> Result<()> {
    match args {
        [action, source, destination] if action == "backup" => {
            backup(Path::new(source), Path::new(destination))?
        }
        [action, source] if action == "verify" => verify(Path::new(source))?,
        [action, source, destination] if action == "restore" => {
            restore(Path::new(source), Path::new(destination))?
        }
        _ => bail!(
            "project backup DATA NEW_BACKUP | project verify BACKUP | project restore BACKUP NEW_DATA"
        ),
    }
    println!("PROJECT_OK {}", args[0]);
    Ok(())
}

pub(crate) fn check_entry(path: &Path) -> Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() || metadata.is_dir(),
        "unsupported entry {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "reparse point {}",
            path.display()
        );
    }
    Ok(metadata)
}

fn staging_file(relative: &str, name: &str) -> bool {
    if relative.starts_with("sessions/") && (name.ends_with(".tmp") || name.ends_with(".lock")) {
        return true;
    }
    if relative.starts_with("controller-maps/")
        && name
            .rsplit_once(".json.new-")
            .is_some_and(|(_, pid)| pid.parse::<u32>().is_ok())
    {
        return true;
    }
    if relative == "states/live-parameters.json.tmp" {
        return true;
    }
    if name.starts_with('.') {
        if let Some((_, suffix)) = name.rsplit_once(".tmp.") {
            return suffix.parse::<u64>().is_ok();
        }
        if let Some((_, suffix)) = name.rsplit_once(".tmp-")
            && let Some((pid, serial)) = suffix.split_once('-')
        {
            return pid.parse::<u64>().is_ok() && serial.parse::<u64>().is_ok();
        }
    }
    false
}

fn collect(root: &Path, path: &Path, files: &mut Files) -> Result<()> {
    let metadata = check_entry(path)?;
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            collect(root, &entry?.path(), files)?;
        }
        return Ok(());
    }
    let relative = path
        .strip_prefix(root)?
        .to_str()
        .context("project paths must be UTF-8")?;
    #[cfg(not(windows))]
    ensure!(!relative.contains('\\'), "ambiguous project path");
    let key = relative.replace('\\', "/");
    if staging_file(&key, path.file_name().unwrap().to_str().unwrap()) {
        return Ok(());
    }
    if key.starts_with("states/.gestures/") {
        if !key.ends_with(".pending") {
            return Ok(());
        }
        // An active writer has already drained its slots through the backup
        // barrier. An abandoned journal belongs to an offline snapshot.
        let lease = File::open(path)?;
        match lease.try_lock_shared() {
            Err(fs::TryLockError::WouldBlock) => return Ok(()),
            Err(error) => return Err(error.into()),
            Ok(()) => {}
        }
    }
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    files.insert(key, format!("{:x}", digest.finalize()));
    Ok(())
}

fn inventory(root: &Path) -> Result<Files> {
    ensure!(
        check_entry(root)?.is_dir(),
        "project root must be a directory"
    );
    let mut files = Files::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if ROOTS.iter().any(|name| entry.file_name() == *name) {
            collect(root, &entry.path(), &mut files)?;
        }
    }
    Ok(files)
}

fn verified_files(backup: &Path) -> Result<Files> {
    ensure!(check_entry(backup)?.is_dir(), "expected backup directory");
    let path = backup.join(MANIFEST);
    ensure!(check_entry(&path)?.is_file(), "missing project manifest");
    let manifest: Manifest = serde_json::from_reader(File::open(path)?)?;
    ensure!(manifest.schema == 1, "unsupported project format");
    let data = backup.join("data");
    let files = inventory(&data)?;
    ensure!(
        files == manifest.files,
        "project files differ from manifest"
    );
    validation::validate(&data, &files)?;
    Ok(files)
}

pub fn verify(backup: &Path) -> Result<()> {
    verified_files(backup).map(|_| ())
}

pub fn backup(source: &Path, destination: &Path) -> Result<()> {
    capture(source, destination, || Ok(()))
}

fn capture(source: &Path, destination: &Path, check: impl FnOnce() -> Result<()>) -> Result<()> {
    super::edit::ensure_clean(source)?;
    let files = inventory(source)?;
    validation::validate(source, &files)?;
    stage(source, destination, |work| {
        let data = work.join("data");
        fs::create_dir(&data)?;
        copy_files(source, &data, &files)?;
        ensure!(inventory(source)? == files, "source changed during backup");
        let mut manifest = File::create_new(work.join(MANIFEST))?;
        serde_json::to_writer_pretty(&mut manifest, &Manifest { schema: 1, files })?;
        manifest.sync_all()?;
        verify(work)?;
        super::edit::ensure_clean(source)?;
        check()
    })
}

pub fn restore(backup: &Path, destination: &Path) -> Result<()> {
    let files = verified_files(backup)?;
    stage(backup, destination, |work| {
        copy_files(&backup.join("data"), work, &files)?;
        ensure!(
            inventory(work)? == files,
            "restored data differs from backup"
        );
        validation::validate(work, &files)
    })
}

fn copy_files(source: &Path, destination: &Path, files: &Files) -> Result<()> {
    // Only use paths enumerated from disk, never names supplied by a manifest.
    for key in files.keys() {
        let target = destination.join(key);
        fs::create_dir_all(target.parent().unwrap())?;
        let mut output = File::create_new(&target)?;
        io::copy(&mut File::open(source.join(key))?, &mut output)?;
        output.sync_all()?;
    }
    Ok(())
}

#[cfg(unix)]
fn sync_tree(path: &Path) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?
        }
    }
    File::open(path)?.sync_all()?;
    Ok(())
}

fn stage(source: &Path, target: &Path, action: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let absolute = std::path::absolute(target)?;
    let parent = absolute
        .parent()
        .context("destination needs an existing parent")?
        .canonicalize()?;
    ensure!(
        !parent.starts_with(source.canonicalize()?),
        "destination inside source"
    );
    let destination = parent.join(absolute.file_name().context("missing destination name")?);
    ensure!(!destination.try_exists()?, "destination must be new");
    let work: PathBuf = parent.join(format!(
        ".rackforge-project-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&work)?;
    let result = action(&work).and_then(|()| {
        #[cfg(unix)]
        sync_tree(&work)?;
        ensure!(!destination.try_exists()?, "destination exists");
        fs::rename(&work, &destination)?;
        crate::state_store::sync_parent(&destination)
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    result
}
