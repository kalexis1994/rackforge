//! Plan a performance change against an isolated library and publish the
//! resulting documents, including indirect changes to the sequencer deck.
use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::persistence::SessionWriter;
use crate::{DocumentEdit, session_checkpoint::SessionCheckpointStore};
use rackforge_session_api::SessionState;
#[cfg(not(target_arch = "wasm32"))]
use rackforge_session_api::{EventEnvelope, SESSION_SCHEMA_VERSION, SessionEvent};
use std::collections::BTreeMap;

struct Document {
    collection: &'static str,
    id: String,
    content: Option<Vec<u8>>,
}

impl Document {
    fn path(&self) -> PathBuf {
        Path::new(PERFORMANCE_DIRECTORY)
            .join(self.collection)
            .join(format!("{}.json", self.id))
    }
    fn publish(&self, root: &Path) -> Result<()> {
        let directory = root.join(self.collection);
        if let Some(bytes) = &self.content {
            fs::create_dir_all(&directory)?;
            crate::state_store::write_replace_atomic(
                &directory.join(format!("{}.json", self.id)),
                bytes,
            )
        } else {
            delete_document(&directory, &self.id)
        }
    }
}

fn changes<T: Serialize + PartialEq>(
    result: &mut Vec<Document>,
    collection: &'static str,
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> String,
) -> Result<()> {
    let mut previous: BTreeMap<_, _> = before.iter().map(|v| (key(v), v)).collect();
    for value in after {
        let id = key(value);
        if previous.remove(&id) == Some(value) {
            continue;
        }
        let mut bytes = serde_json::to_vec_pretty(value)?;
        bytes.push(b'\n');
        anyhow::ensure!(
            bytes.len() as u64 <= MAX_DOCUMENT_BYTES,
            "{collection}/{id} exceeds the document read limit"
        );
        result.push(Document {
            collection,
            id,
            content: Some(bytes),
        });
    }
    for id in previous.into_keys() {
        result.push(Document {
            collection,
            id,
            content: None,
        });
    }
    Ok(())
}

fn documents(old: &PerformanceLibrary, new: &PerformanceLibrary) -> Result<Vec<Document>> {
    let mut result = Vec::new();
    changes(&mut result, "racks", &old.racks, &new.racks, |v| {
        v.id.as_str().into()
    })?;
    changes(&mut result, "songs", &old.songs, &new.songs, |v| {
        v.id.as_str().into()
    })?;
    changes(&mut result, "setlists", &old.setlists, &new.setlists, |v| {
        v.id.as_str().into()
    })?;
    changes(&mut result, "patterns", &old.patterns, &new.patterns, |v| {
        v.id.as_str().into()
    })?;
    changes(
        &mut result,
        "sequencer-tabs",
        &old.sequencer_tabs,
        &new.sequencer_tabs,
        |v| format!("lane-{:02}", v.lane),
    )?;
    Ok(result)
}

impl PerformanceRepository {
    pub(super) fn publish_candidate(
        &self,
        candidate: &PerformanceLibrary,
        checkpoint: Option<&SessionState>,
    ) -> Result<()> {
        self.publish_with_stage(candidate, checkpoint, || Ok(()))
    }

    fn publish_with_stage(
        &self,
        candidate: &PerformanceLibrary,
        checkpoint: Option<&SessionState>,
        activate: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let Some(directory) = &self.root else {
            return activate();
        };
        let root = directory.parent().context("missing project root")?;
        let changes = documents(&self.library, candidate)?;
        if changes.is_empty() && checkpoint.is_none() {
            return activate();
        }
        let paths = changes.iter().map(Document::path);
        #[cfg(not(target_arch = "wasm32"))]
        let paths = paths.chain(
            checkpoint
                .into_iter()
                .flat_map(|_| crate::persistence::edit::session_paths()),
        );
        DocumentEdit::begin(root, paths)?.run(|| {
            for change in &changes {
                change.publish(directory)?
            }
            if let Some(state) = checkpoint {
                SessionCheckpointStore::live(root).save(state)?;
            }
            // A rejected audio exchange is still inside the undo journal.
            activate()
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl PerformanceRepository {
    /// Desktop holds the session write lock throughout this explicit edit.
    /// No user-visible revision changes until the whole write set commits.
    pub fn commit_live_edits(
        &mut self,
        expected: &LibraryRevision,
        edits: impl IntoIterator<Item = PerformanceEdit>,
        session: &mut SessionState,
        writer: &SessionWriter,
    ) -> Result<()> {
        self.commit_staged_edits(expected, edits, session, writer, |_, _| {
            Ok(None::<fn() -> Result<()>>)
        })
    }

    /// Prepare before touching disk. Run the returned exchange after all writes
    /// and before retiring the journal. A staged rack also checkpoints its
    /// current target when the edit did not change the session revision.
    pub fn commit_staged_edits<F: FnOnce() -> Result<()>>(
        &mut self,
        expected: &LibraryRevision,
        edits: impl IntoIterator<Item = PerformanceEdit>,
        session: &mut SessionState,
        writer: &SessionWriter,
        prepare: impl FnOnce(&PerformanceLibrary, &SessionState) -> Result<Option<F>>,
    ) -> Result<()> {
        let (candidate, live) = self.prepare_live_edits(expected, edits, &session.live)?;
        let updated = if session.live != live {
            let mut state = session.clone();
            let revision = state.revision.next().map_err(|e| anyhow::anyhow!("{e}"))?;
            state
                .apply(&EventEnvelope {
                    schema_version: SESSION_SCHEMA_VERSION,
                    revision,
                    command: None,
                    event: SessionEvent::LiveStateReconciled { live },
                })
                .map_err(anyhow::Error::msg)?;
            Some(state)
        } else {
            None
        };
        let next = updated.as_ref().unwrap_or(session);
        if let Some(activate) = prepare(&candidate, next)? {
            writer.commit_revision(next.revision, || {
                self.publish_with_stage(&candidate, Some(next), activate)
            })?;
            self.library = candidate;
        } else {
            self.commit_candidate(candidate, updated.as_ref(), Some(writer))?;
        }
        if let Some(state) = updated {
            *session = state
        }
        Ok(())
    }

    pub(crate) fn prepare_live_edits(
        &self,
        expected: &LibraryRevision,
        edits: impl IntoIterator<Item = PerformanceEdit>,
        current: &LivePerformanceState,
    ) -> Result<(PerformanceLibrary, LivePerformanceState)> {
        anyhow::ensure!(self.revision() == *expected, "performance library conflict");
        let edits: Vec<_> = edits.into_iter().collect();
        let candidate = self.library.edited(&edits)?;
        for edit in edits {
            if let PerformanceEdit::PutRack { rack } = edit
                && let Some(root) = self.root.as_deref().and_then(Path::parent)
            {
                for slot in rack.slots {
                    if let Some(reference) = slot.state {
                        anyhow::ensure!(
                            reference.plugin_id == slot.plugin_id,
                            "state owner mismatch"
                        );
                        crate::state_store::PluginStateStore::inspect(root, &reference)?;
                    }
                }
            }
        }
        let mut live = current.clone();
        live.reconcile(&candidate);
        live.validate(&candidate)?;
        Ok((candidate, live))
    }

    pub(crate) fn commit_candidate(
        &mut self,
        candidate: PerformanceLibrary,
        state: Option<&SessionState>,
        writer: Option<&SessionWriter>,
    ) -> Result<()> {
        if let (Some(writer), Some(state)) = (writer, state) {
            writer.commit_revision(state.revision, || {
                self.publish_candidate(&candidate, Some(state))
            })?;
        } else {
            self.publish_candidate(&candidate, None)?;
        }
        self.library = candidate;
        Ok(())
    }
}
