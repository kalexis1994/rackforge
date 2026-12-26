//! Desktop owns a single managed history beside its data directory.
use super::*;
use crate::state_store::write_replace_atomic;
use std::time::{SystemTime, UNIX_EPOCH};
mod activation;

pub struct History {
    changes: std::sync::Arc<crate::persistence::changes::Changes>,
    root: PathBuf,
    directory: PathBuf,
    _lease: File,
}

#[derive(Serialize)]
pub struct Status {
    pub minutes: u32,
    pub pending: Option<String>,
    pub entries: Vec<String>,
}

fn timestamp() -> Result<u128> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())
}

fn valid_id(id: &str) -> bool {
    id.split_once('-').is_some_and(|(kind, time)| {
        matches!(kind, "manual" | "auto" | "before")
            && time.len() == 13
            && time.bytes().all(|b| b.is_ascii_digit())
    })
}

impl History {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let changes = crate::persistence::changes::Changes::register(root)?;
        let root = root.canonicalize()?;
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .context("expected named data directory")?;
        let directory = root.with_file_name(format!(".{name}.recovery"));
        fs::create_dir_all(&directory)?;
        ensure!(
            check_entry(&directory)?.is_dir(),
            "unsafe recovery directory"
        );
        let lease = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("desktop.lock"))?;
        lease
            .try_lock()
            .context("another Desktop instance owns this project")?;
        crate::persistence::edit::recover(&root)?;
        Ok(Self {
            changes,
            root,
            directory,
            _lease: lease,
        })
    }

    fn entry(&self, id: &str) -> Result<PathBuf> {
        ensure!(valid_id(id), "invalid backup identifier");
        Ok(self.directory.join(id))
    }

    fn entries(&self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if valid_id(&id)
                && check_entry(&entry.path()).is_ok_and(|m| m.is_dir())
                && entry.path().join(MANIFEST).is_file()
            {
                ids.push(id);
            }
        }
        ids.sort_by_key(|id| std::cmp::Reverse(id.split_once('-').unwrap().1.to_owned()));
        Ok(ids)
    }

    pub fn status(&self) -> Result<Status> {
        let path = self.directory.join("interval.json");
        let minutes = match fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<u32>(&bytes) {
                Ok(n @ (0 | 5 | 15 | 30 | 60)) => n,
                _ => {
                    eprintln!("Invalid backup schedule. Automatic backups disabled.");
                    0
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => 15,
            Err(error) => return Err(error.into()),
        };
        Ok(Status {
            minutes,
            pending: self.pending()?,
            entries: self.entries()?,
        })
    }

    pub fn schedule(&self, minutes: u32) -> Result<()> {
        ensure!(
            matches!(minutes, 0 | 5 | 15 | 30 | 60),
            "invalid automatic backup interval"
        );
        write_replace_atomic(
            &self.directory.join("interval.json"),
            &serde_json::to_vec(&minutes)?,
        )
    }

    pub fn verify(&self, id: &str) -> Result<()> {
        super::verify(&self.entry(id)?)
    }

    /// Fence compound changes from the Desktop writer barrier onward.
    pub fn stability_check(&self) -> Result<impl FnOnce() -> Result<()> + Send + 'static + use<>> {
        let changes = self.changes.clone();
        let generation = changes.begin()?;
        Ok(move || changes.check(generation))
    }

    pub fn save(
        &self,
        automatic: bool,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<Option<String>> {
        crate::persistence::edit::ensure_clean(&self.root)?;
        let generation = self.changes.begin()?;
        let check = || {
            self.changes.check(generation)?;
            check()
        };
        ensure!(self.pending()?.is_none(), "restore already queued");
        if automatic
            && let Some(latest) = self.entries()?.first()
            && let Ok(files) = verified_files(&self.entry(latest)?)
            && inventory(&self.root)? == files
        {
            check()?;
            return Ok(None);
        }
        let kind = if automatic { "auto" } else { "manual" };
        let id = format!("{kind}-{}", timestamp()?);
        let destination = self.entry(&id)?;
        capture(&self.root, &destination, check)?;
        if automatic {
            // Only rotate verified, explicitly managed copies. Never prune manual or safety copies.
            File::create_new(destination.join(".automatic"))?.sync_all()?;
            for old in self
                .entries()?
                .into_iter()
                .filter(|s| s.starts_with("auto-"))
                .skip(3)
            {
                let path = self.entry(&old)?;
                if path.join(".automatic").is_file() && super::verify(&path).is_ok() {
                    fs::remove_dir_all(path)?;
                }
            }
        }
        Ok(Some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::tests::Fixture;

    #[test]
    fn automatic_rotation_keeps_manual_history_and_survives_restart() -> Result<()> {
        let f = Fixture::new();
        f.project()?;
        let h = History::open(&f.data())?;
        h.schedule(30)?;
        let manual = h.save(false, || Ok(()))?.unwrap();
        for version in 0..4 {
            fs::write(f.data().join("plugins/version"), [version])?;
            assert!(h.save(true, || Ok(()))?.is_some());
        }
        drop(h);
        let h = History::open(&f.data())?;
        let status = h.status()?;
        assert_eq!(status.minutes, 30);
        assert_eq!(status.entries.len(), 4);
        h.verify(&manual)?;
        Ok(())
    }

    #[test]
    fn reject_writes_even_when_the_bytes_return_to_the_original_value() -> Result<()> {
        let f = Fixture::new();
        f.project()?;
        let h = History::open(&f.data())?;
        let token = h.changes.begin()?;
        let path = f.data().join("plugins");
        let write = crate::persistence::changes::writing(&path);
        assert!(h.save(false, || Ok(())).is_err());
        drop(write);
        assert!(h.changes.check(token).is_err());
        fs::write(f.data().join("controller-settings.json"), "{}")?;
        assert!(h.save(false, || Ok(())).is_err());
        assert!(h.entries()?.is_empty());
        Ok(())
    }
}
