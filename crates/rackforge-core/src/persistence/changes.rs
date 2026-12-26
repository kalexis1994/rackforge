//! Optimistic read transactions. Writers never wait for filesystem copies.
use anyhow::{Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};

static PROJECTS: Mutex<Vec<Weak<Changes>>> = Mutex::new(Vec::new());

pub(super) struct Changes {
    paths: [PathBuf; 2],
    active: AtomicUsize,
    generation: AtomicUsize,
}

impl Changes {
    pub(super) fn register(path: &Path) -> Result<Arc<Self>> {
        let changes = Arc::new(Self {
            paths: [std::path::absolute(path)?, path.canonicalize()?],
            active: 0.into(),
            generation: 0.into(),
        });
        let mut projects = PROJECTS.lock().unwrap();
        projects.retain(|p| p.strong_count() > 0);
        projects.push(Arc::downgrade(&changes));
        Ok(changes)
    }
    pub fn begin(&self) -> Result<usize> {
        let generation = self.generation.load(SeqCst);
        ensure!(self.active.load(SeqCst) == 0, "project write in progress");
        Ok(generation)
    }
    pub fn check(&self, generation: usize) -> Result<()> {
        ensure!(self.begin()? == generation, "project changed during backup");
        Ok(())
    }
}

pub struct Write(Vec<Arc<Changes>>);
/// Hold across a compound domain operation, including its final session update.
#[must_use]
pub fn writing(path: &Path) -> Write {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let mut active = Vec::new();
    for project in PROJECTS.lock().unwrap().iter().filter_map(Weak::upgrade) {
        if project.paths.iter().any(|root| absolute.starts_with(root)) {
            project.active.fetch_add(1, SeqCst);
            active.push(project);
        }
    }
    Write(active)
}
impl Drop for Write {
    fn drop(&mut self) {
        for p in &self.0 {
            p.generation.fetch_add(1, SeqCst);
            p.active.fetch_sub(1, SeqCst);
        }
    }
}
