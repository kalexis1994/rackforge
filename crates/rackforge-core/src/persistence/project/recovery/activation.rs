//! A durable decision precedes the first rename. Desktop starts only after replay.
use super::*;

fn move_document(from: &Path, to: &Path) -> Result<()> {
    check_entry(from)?;
    fs::rename(from, to)?;
    crate::state_store::sync_parent(to)?;
    crate::state_store::sync_parent(from)
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "phase", deny_unknown_fields)]
enum Decision {
    Idle,
    Queued {
        selected: String,
        expected: Files,
    },
    Installing {
        selected: String,
        expected: Files,
        previous: String,
        originals: Vec<String>,
    },
}

impl History {
    fn decision(&self) -> Result<Decision> {
        let path = self.directory.join("restore.json");
        if !path.try_exists()? {
            return Ok(Decision::Idle);
        }
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }

    fn commit(&self, decision: &Decision) -> Result<()> {
        write_replace_atomic(
            &self.directory.join("restore.json"),
            &serde_json::to_vec(decision)?,
        )
    }

    pub(super) fn pending(&self) -> Result<Option<String>> {
        match self.decision()? {
            Decision::Idle => Ok(None),
            Decision::Queued { selected, .. } => Ok(Some(selected)),
            Decision::Installing { .. } => bail!("project installation needs startup recovery"),
        }
    }

    pub fn queue(&self, id: &str) -> Result<()> {
        ensure!(self.pending()?.is_none(), "restore already queued");
        let expected = verified_files(&self.entry(id)?)?;
        self.commit(&Decision::Queued {
            selected: id.into(),
            expected,
        })
    }

    pub fn cancel(&self) -> Result<()> {
        self.pending()?;
        self.commit(&Decision::Idle)
    }

    pub fn activate(&self) -> Result<Option<String>> {
        self.resume(|_| Ok(()))
    }

    fn resume(&self, mut after_move: impl FnMut(&str) -> Result<()>) -> Result<Option<String>> {
        let decision = match self.decision()? {
            Decision::Idle => return Ok(None),
            Decision::Queued { selected, expected } => {
                let previous = format!("before-{}", timestamp()?);
                let work = self.entry(&previous)?;
                fs::create_dir(&work)?;
                fs::create_dir(work.join("data"))?;
                let new = work.join("incoming");
                restore(&self.entry(&selected)?, &new)?;
                ensure!(inventory(&new)? == expected, "selected backup changed");
                let mut originals = Vec::new();
                for &name in ROOTS {
                    let path = self.root.join(name);
                    if path.try_exists()? {
                        check_entry(&path)?;
                        originals.push(name.to_owned());
                    }
                }
                crate::state_store::sync_parent(&work)?;
                let installing = Decision::Installing {
                    selected,
                    expected,
                    previous,
                    originals,
                };
                self.commit(&installing)?;
                installing
            }
            installing => installing,
        };
        let Decision::Installing {
            expected,
            previous,
            originals,
            selected,
        } = decision
        else {
            unreachable!()
        };
        ensure!(previous.starts_with("before-"), "invalid safety directory");
        let work = self.entry(&previous)?;
        let old = work.join("data");
        let new = work.join("incoming");
        for path in [&work, &old, &new] {
            ensure!(check_entry(path)?.is_dir(), "missing transaction directory");
        }
        for &name in ROOTS {
            let active = self.root.join(name);
            let saved = old.join(name);
            let staged = new.join(name);
            if originals.iter().any(|s| s == name) && !saved.try_exists()? {
                move_document(&active, &saved)?;
                after_move(name)?;
            }
            if staged.try_exists()? {
                // DesktopPaths creates this empty directory before startup recovery runs.
                // remove_dir refuses a non-empty directory and never recurses.
                if name == "plugins" && active.try_exists()? && check_entry(&active)?.is_dir() {
                    fs::remove_dir(&active)
                        .context("unexpected files in the plugin staging destination")?;
                }
                ensure!(!active.try_exists()?, "unexpected project document {name}");
                move_document(&staged, &active)?;
                after_move(name)?;
            }
        }
        ensure!(
            inventory(&self.root)? == expected,
            "installed project differs from selected copy"
        );
        validation::validate(&self.root, &expected)?;
        // Preserve damaged projects too, but never advertise them as restorable.
        let valid = if let Ok(files) = inventory(&old)
            && validation::validate(&old, &files).is_ok()
        {
            write_replace_atomic(
                &work.join(MANIFEST),
                &serde_json::to_vec(&Manifest { schema: 1, files })?,
            )?;
            true
        } else {
            false
        };
        self.commit(&Decision::Idle)?;
        let _ = fs::remove_dir(new);
        Ok(Some(if valid {
            format!("Restored {selected}. Previous project saved as {previous}.")
        } else {
            format!(
                "Restored {selected}. Unverified previous files retained at {}",
                old.display()
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::tests::Fixture;
    #[test]
    fn interrupted_restore_replays_every_rename_and_keeps_previous_project() -> Result<()> {
        let f = Fixture::new();
        f.project()?;
        let root = f.data();
        let mut history = History::open(&root)?;
        assert!(History::open(&root).is_err());
        let settings = root.join("controller-settings.json");
        fs::write(&settings, r#"{"schema_version":1}"#)?;
        let original = inventory(&root)?;
        let id = history.save(false, || Ok(()))?.unwrap();
        fs::remove_file(&settings)?;
        fs::write(root.join("unmanaged"), "keep")?;
        fs::create_dir_all(root.join("controller-maps"))?;
        fs::write(root.join("controller-maps/metadata"), "local")?;
        let previous = inventory(&root)?;
        history.queue(&id)?;
        assert!(history.save(true, || Ok(())).is_err());
        let mut interruptions = 0;
        loop {
            match history.resume(|_| bail!("power cut")) {
                Err(e) if e.to_string() == "power cut" => {
                    interruptions += 1;
                    drop(history);
                    fs::create_dir_all(root.join("plugins"))?;
                    history = History::open(&root)?;
                }
                result => {
                    assert!(result?.is_some());
                    break;
                }
            }
        }
        assert!(interruptions >= 6);
        assert_eq!(inventory(&root)?, original);
        assert_eq!(fs::read(root.join("unmanaged"))?, b"keep");
        assert!(history.activate()?.is_none());
        let safety = history
            .entries()?
            .into_iter()
            .find(|s| s.starts_with("before-"))
            .unwrap();
        assert_eq!(verified_files(&history.entry(&safety)?)?, previous);
        Ok(())
    }
    #[test]
    fn managed_history_rejects_changes_invalid_ids_and_corruption() -> Result<()> {
        let f = Fixture::new();
        f.project()?;
        let h = History::open(&f.data())?;
        assert_eq!(h.status()?.minutes, 15);
        h.schedule(0)?;
        assert_eq!(h.status()?.minutes, 0);
        assert!(h.schedule(1).is_err());
        assert!(h.queue("../data").is_err());
        assert!(h.save(true, || bail!("concurrent edit")).is_err());
        assert!(h.entries()?.is_empty());
        let id = h.save(false, || Ok(()))?.unwrap();
        assert!(h.save(true, || Ok(()))?.is_none());
        h.queue(&id)?;
        h.cancel()?;
        assert!(h.activate()?.is_none());
        h.queue(&id)?;
        let before = inventory(&f.data())?;
        fs::write(
            h.entry(&id)?.join("data/controller-settings.json"),
            "changed",
        )?;
        assert!(h.activate().is_err());
        assert_eq!(inventory(&f.data())?, before);
        Ok(())
    }
}
