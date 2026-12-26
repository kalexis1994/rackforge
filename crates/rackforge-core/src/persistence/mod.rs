//! Disk work for native hosts. Only stable session fields cross the thread boundary.
use crate::session_checkpoint::{PendingCheckpoint, SessionCheckpointStore};
use anyhow::{Context, Result, bail};
use rackforge_session_api::{Revision, SessionState};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
};

pub mod changes;
pub(crate) mod edit;
pub mod instrument;
pub mod project;
mod validation;
use instrument::InstrumentState;

#[derive(Default)]
struct Pending {
    generation: u64,
    revision: Revision,
    session: Option<PendingCheckpoint>,
    instruments: BTreeMap<String, InstrumentState>,
    error: Option<String>,
}

enum Request {
    Publish,
    Flush(SyncSender<Result<()>>),
    Stop,
}

pub struct SessionWriter {
    pending: Arc<Mutex<Pending>>,
    wake: SyncSender<Request>,
    worker: Option<JoinHandle<()>>,
}

impl SessionWriter {
    pub fn start(store: SessionCheckpointStore) -> Result<Self> {
        let pending = Arc::new(Mutex::new(Pending::default()));
        let shared = Arc::clone(&pending);
        let (wake, requests) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("session-writer".into())
            .spawn(move || {
                let mut failures = BTreeMap::new();
                while let Ok(request) = requests.recv() {
                    let (states, session) = {
                        let mut queue = shared.lock().unwrap();
                        (std::mem::take(&mut queue.instruments), queue.session.take())
                    };
                    let mut publish = |key: String, result: Result<()>| match result {
                        Ok(()) => {
                            failures.remove(&key);
                        }
                        Err(error) => {
                            let message = format!("{key}: {error:#}");
                            eprintln!("SESSION_WRITE_FAILED {message}");
                            shared.lock().unwrap().error = Some(message.clone());
                            failures.insert(key, message);
                        }
                    };
                    for (id, state) in states {
                        publish(format!("instrument {id}"), state.save());
                    }
                    if let Some(snapshot) = session {
                        publish("session".to_owned(), store.publish(&snapshot));
                    }
                    match request {
                        Request::Publish => (),
                        Request::Flush(reply) => {
                            let result = match failures.values().next() {
                                None => Ok(()),
                                Some(message) => Err(anyhow::anyhow!("{message}")),
                            };
                            let _ = reply.send(result);
                        }
                        Request::Stop => break,
                    }
                }
            })
            .context("starting session writer")?;
        Ok(Self {
            pending,
            wake,
            worker: Some(worker),
        })
    }

    pub fn stability_check(&self) -> impl FnOnce() -> Result<()> + Send + 'static + use<> {
        let queue = self.pending.clone();
        let generation = queue.lock().unwrap().generation;
        move || {
            anyhow::ensure!(
                queue.lock().unwrap().generation == generation,
                "session changed during backup"
            );
            Ok(())
        }
    }

    fn notify(&self) -> Result<()> {
        // A queued wake or barrier will also collect the latest values.
        match self.wake.try_send(Request::Publish) {
            Ok(()) | Err(TrySendError::Full(_)) => Ok(()),
            Err(TrySendError::Disconnected(_)) => bail!("session writer stopped"),
        }
    }

    /// Serialize a synchronous multi-document decision against delayed checkpoint producers.
    pub(crate) fn commit_revision(
        &self,
        revision: Revision,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.flush()?;
        let mut pending = self.pending.lock().unwrap();
        anyhow::ensure!(
            pending.session.is_none() && revision >= pending.revision,
            "session changed before the project edit"
        );
        commit()?;
        pending.revision = revision;
        pending.generation += 1;
        Ok(())
    }

    pub fn save(&self, state: &SessionState) -> Result<()> {
        let snapshot = PendingCheckpoint::capture(state);
        {
            let mut pending = self.pending.lock().unwrap();
            if snapshot.revision < pending.revision {
                bail!(
                    "session revision {} was superseded by {}",
                    snapshot.revision.get(),
                    pending.revision.get()
                );
            }
            pending.revision = snapshot.revision;
            pending.generation += 1;
            pending.session = Some(snapshot);
        }
        self.notify()
    }

    pub fn save_instrument(&self, state: InstrumentState) -> Result<()> {
        {
            let mut pending = self.pending.lock().unwrap();
            pending.generation += 1;
            pending.instruments.insert(state.plugin_id().into(), state);
        }
        self.notify()
    }

    pub fn take_error(&self) -> Option<String> {
        self.pending.lock().unwrap().error.take()
    }

    /// Shutdown polls this barrier so that the window can keep painting.
    pub fn try_begin_flush(&self) -> Result<Option<mpsc::Receiver<Result<()>>>> {
        let (sender, receiver) = mpsc::sync_channel(1);
        match self.wake.try_send(Request::Flush(sender)) {
            Ok(()) => Ok(Some(receiver)),
            Err(TrySendError::Full(_)) => Ok(None),
            Err(TrySendError::Disconnected(_)) => bail!("session writer stopped"),
        }
    }

    /// Wait only at an explicit durability boundary, never in an audio callback.
    pub fn flush(&self) -> Result<()> {
        let (sender, receiver) = mpsc::sync_channel(1);
        self.wake
            .send(Request::Flush(sender))
            .map_err(|_| anyhow::anyhow!("session writer stopped"))?;
        receiver
            .recv()
            .context("session writer stopped before flush")?
    }
}

impl Drop for SessionWriter {
    fn drop(&mut self) {
        let _ = self.wake.send(Request::Stop);
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            eprintln!("SESSION_WRITER_JOIN_FAILED");
        }
    }
}

#[cfg(test)]
mod tests;
