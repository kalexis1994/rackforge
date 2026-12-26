//! Native writers share one lock across validation, rotation and publication.
//! A temporary file is never evidence of a commit.
use super::{CHECKPOINT_SCHEMA_VERSION, SessionCheckpoint};
use anyhow::{Context, Result, bail};
use rackforge_session_api::SessionId;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::File;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub(super) const BACKUP: &str = "previous-rackforge-session";

pub(super) struct Committed {
    pub checkpoint: SessionCheckpoint,
    pub recovered: bool,
    bytes: Vec<u8>,
    damaged_primary: Option<Vec<u8>>,
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading checkpoint {}", path.display())),
    }
}

fn validate(checkpoint: &SessionCheckpoint, id: &SessionId, path: &Path) -> Result<()> {
    if !(1..=CHECKPOINT_SCHEMA_VERSION).contains(&checkpoint.schema_version) {
        bail!(
            "unsupported session checkpoint schema {} in {}",
            checkpoint.schema_version,
            path.display()
        );
    }
    if checkpoint.session_id != id.as_str() {
        bail!(
            "checkpoint session {:?} does not match {:?}",
            checkpoint.session_id,
            id.as_str()
        );
    }
    Ok(())
}

pub(super) fn read_committed(path: &Path, id: &SessionId) -> Result<Option<Committed>> {
    let primary = read_optional(path)?;
    if let Some(bytes) = primary {
        match serde_json::from_slice::<SessionCheckpoint>(&bytes) {
            Ok(checkpoint) => {
                validate(&checkpoint, id, path)?;
                return Ok(Some(Committed {
                    checkpoint,
                    recovered: false,
                    bytes,
                    damaged_primary: None,
                }));
            }
            Err(error) if error.is_syntax() || error.is_eof() => {
                // Only recover broken JSON. An unrecognized but well-formed document
                // may belong to a newer host and must never be downgraded.
                if serde_json::from_slice::<serde_json::Value>(&bytes).is_ok() {
                    return Err(error.into());
                }
                return read_backup(path, id, Some(bytes))?
                    .context("damaged session checkpoint has no backup")
                    .map(Some);
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("parsing checkpoint {}", path.display()));
            }
        }
    }
    read_backup(path, id, None)
}

fn read_backup(
    path: &Path,
    id: &SessionId,
    damaged_primary: Option<Vec<u8>>,
) -> Result<Option<Committed>> {
    let backup = path.with_extension(BACKUP);
    let Some(bytes) = read_optional(&backup)? else {
        return Ok(None);
    };
    let checkpoint = serde_json::from_slice(&bytes)
        .with_context(|| format!("parsing session backup {}", backup.display()))?;
    validate(&checkpoint, id, &backup)?;
    Ok(Some(Committed {
        checkpoint,
        recovered: true,
        bytes,
        damaged_primary,
    }))
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_added_extension("tmp");
    match fs::remove_file(&temporary) {
        Ok(()) => (),
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    write_new(&temporary, bytes)?;
    // Both names share a directory. Never move the committed file out of the way.
    fs::rename(&temporary, path)?;
    #[cfg(unix)]
    File::open(path.parent().context("missing checkpoint directory")?)?.sync_all()?;
    Ok(())
}

pub(super) fn save(path: &Path, id: &SessionId, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().context("missing checkpoint directory")?)?;
    #[cfg(not(target_arch = "wasm32"))]
    let _writer = {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        file.try_lock()
            .context("acquiring session checkpoint writer lock")?;
        file
    };
    if let Some(previous) = read_committed(path, id)? {
        if !previous.recovered {
            if previous.bytes == bytes {
                return Ok(());
            }
            publish(&path.with_extension(BACKUP), &previous.bytes)
                .context("preserving previous session checkpoint")?;
        } else if let Some(damaged) = previous.damaged_primary {
            let evidence = path.with_extension("json.damaged");
            if read_optional(&evidence)?.as_deref() != Some(damaged.as_slice()) {
                write_new(&evidence, &damaged).context("preserving damaged session checkpoint")?;
            }
        }
    }
    publish(path, bytes).context("publishing session checkpoint")
}
