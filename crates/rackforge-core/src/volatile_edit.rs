//! WASI keeps the project in a virtual filesystem between IndexedDB commits.
//! Undo failed writes in that same filesystem before returning to JavaScript.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub(crate) struct Edit(Vec<(PathBuf, Option<Vec<u8>>)>);

impl Edit {
    pub(crate) fn begin(root: &Path, paths: impl IntoIterator<Item = PathBuf>) -> Result<Self> {
        let mut originals = Vec::new();
        for relative in paths {
            ensure!(
                relative
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
                "invalid document path"
            );
            let path = root.join(relative);
            let bytes = match fs::read(&path) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            originals.push((path, bytes));
        }
        Ok(Self(originals))
    }

    pub(crate) fn run<T>(self, apply: impl FnOnce() -> Result<T>) -> Result<T> {
        let result = apply();
        if result.is_err() {
            for (path, bytes) in self.0 {
                if let Some(bytes) = bytes {
                    crate::state_store::write_replace_atomic(&path, &bytes)
                        .context("restoring virtual document")?;
                } else if path.try_exists()? {
                    fs::remove_file(path)?;
                }
            }
        }
        result
    }
}
