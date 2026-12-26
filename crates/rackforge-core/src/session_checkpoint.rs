use anyhow::{Context, Result};
use rackforge_session_api::{
    LivePerformanceState, ParameterLink, PlayChainState, SessionId, SessionState, SurfaceMode,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[path = "session_checkpoint/publication.rs"]
mod publication;

const CHECKPOINT_SCHEMA_VERSION: u32 = 4;
const CHECKPOINT_DIRECTORY: &str = "sessions";
const LIVE_CHECKPOINT_FILE: &str = "live.main.json";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionCheckpoint {
    schema_version: u32,
    session_id: String,
    active_mode: SurfaceMode,
    #[serde(default)]
    master_level: rackforge_session_api::MasterLevel,
    #[serde(default)]
    master_pan: rackforge_session_api::MasterPan,
    #[serde(default)]
    live: LivePerformanceState,
    #[serde(default)]
    active_instance_id: Option<String>,
    #[serde(default)]
    selected_sounds: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parameter_links: Vec<ParameterLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    play_chains: Vec<PlayChainState>,
}

impl SessionCheckpoint {
    fn from_state(state: &SessionState) -> Self {
        Self {
            schema_version: CHECKPOINT_SCHEMA_VERSION,
            session_id: state.session_id.as_str().to_owned(),
            active_mode: state.active_mode,
            master_level: state.master_level,
            master_pan: state.master_pan,
            live: state.live.clone(),
            active_instance_id: state
                .active_instance_id
                .as_ref()
                .map(|instance_id| instance_id.as_str().to_owned()),
            selected_sounds: state
                .instances
                .iter()
                .filter_map(|instance| {
                    instance.selected_sound_id.as_ref().map(|sound_id| {
                        (instance.instance_id.as_str().to_owned(), sound_id.clone())
                    })
                })
                .collect(),
            parameter_links: state.parameter_links.clone(),
            play_chains: state.play_chains.clone(),
        }
    }
}

/// A single validated generation shared by every startup consumer.
#[derive(Debug, Default)]
pub struct RestoredSession {
    pub recovered_from_backup: bool,
    pub active_mode: Option<SurfaceMode>,
    pub active_instance_id: Option<String>,
    pub selected_sounds: BTreeMap<String, String>,
    pub master_level: Option<rackforge_session_api::MasterLevel>,
    pub master_pan: Option<rackforge_session_api::MasterPan>,
    pub live: Option<LivePerformanceState>,
    pub parameter_links: Vec<ParameterLink>,
    pub play_chains: Vec<PlayChainState>,
}

#[derive(Clone, Debug)]
pub struct SessionCheckpointStore {
    path: PathBuf,
    // Revisions are scoped to this host lifetime. A fresh process starts at zero.
    last_published: Arc<Mutex<rackforge_session_api::Revision>>,
}

pub(crate) struct PendingCheckpoint {
    pub revision: rackforge_session_api::Revision,
    id: SessionId,
    document: SessionCheckpoint,
}

impl PendingCheckpoint {
    pub fn capture(state: &SessionState) -> Self {
        Self {
            revision: state.revision,
            id: state.session_id.clone(),
            document: SessionCheckpoint::from_state(state),
        }
    }
}

impl SessionCheckpointStore {
    pub fn live(data_root: &Path) -> Self {
        Self {
            path: data_root
                .join(CHECKPOINT_DIRECTORY)
                .join(LIVE_CHECKPOINT_FILE),
            last_published: Default::default(),
        }
    }

    pub fn active_mode(&self, session_id: &SessionId) -> Result<Option<SurfaceMode>> {
        Ok(self.restore(session_id)?.active_mode)
    }

    pub fn active_instance_id(&self, session_id: &SessionId) -> Result<Option<String>> {
        Ok(self.restore(session_id)?.active_instance_id)
    }

    pub fn selected_sound(
        &self,
        session_id: &SessionId,
        instance_id: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .restore(session_id)?
            .selected_sounds
            .remove(instance_id))
    }

    pub fn master_level(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<rackforge_session_api::MasterLevel>> {
        Ok(self.restore(session_id)?.master_level)
    }

    pub fn master_pan(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<rackforge_session_api::MasterPan>> {
        Ok(self.restore(session_id)?.master_pan)
    }

    pub fn live_state(&self, session_id: &SessionId) -> Result<Option<LivePerformanceState>> {
        Ok(self.restore(session_id)?.live)
    }

    pub fn parameter_links(&self, session_id: &SessionId) -> Result<Vec<ParameterLink>> {
        Ok(self.restore(session_id)?.parameter_links)
    }

    pub fn play_chains(&self, session_id: &SessionId) -> Result<Vec<PlayChainState>> {
        Ok(self.restore(session_id)?.play_chains)
    }

    pub fn save(&self, state: &SessionState) -> Result<()> {
        self.publish(&PendingCheckpoint::capture(state))
    }

    pub(crate) fn publish(&self, pending: &PendingCheckpoint) -> Result<()> {
        let mut bytes = serde_json::to_vec_pretty(&pending.document)
            .context("serializing session checkpoint")?;
        bytes.push(b'\n');
        // Control clients take snapshots under the session lock and release it
        // before disk I/O. Their saves can therefore arrive out of order.
        let mut published = self
            .last_published
            .lock()
            .map_err(|_| anyhow::anyhow!("session checkpoint writer poisoned"))?;
        if pending.revision < *published {
            anyhow::bail!(
                "session revision {} was superseded by {}",
                pending.revision.get(),
                published.get()
            );
        }
        publication::save(&self.path, &pending.id, &bytes)
            .with_context(|| format!("saving session checkpoint {}", self.path.display()))?;
        *published = pending.revision;
        Ok(())
    }

    pub fn restore(&self, session_id: &SessionId) -> Result<RestoredSession> {
        let Some(entry) = publication::read_committed(&self.path, session_id)? else {
            return Ok(RestoredSession::default());
        };
        let checkpoint = entry.checkpoint;
        Ok(RestoredSession {
            recovered_from_backup: entry.recovered,
            active_mode: Some(checkpoint.active_mode),
            active_instance_id: checkpoint.active_instance_id,
            selected_sounds: checkpoint.selected_sounds,
            master_level: Some(checkpoint.master_level),
            master_pan: Some(checkpoint.master_pan),
            live: (checkpoint.schema_version >= 2).then_some(checkpoint.live),
            parameter_links: checkpoint.parameter_links,
            play_chains: checkpoint.play_chains,
        })
    }
}

#[cfg(test)]
#[path = "session_checkpoint/recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use rackforge_midi_api::{
        MidiSourceId, PARAMETER_LINK_SCHEMA_VERSION, ParameterLinkChannel, ParameterLinkId,
        ParameterLinkMessage, ParameterLinkPassThrough, ParameterLinkSource,
        ParameterLinkTransform,
    };
    use rackforge_session_api::{
        DEFAULT_LIVE_INSTANCE_ID, DEFAULT_LIVE_SESSION_ID, InstanceId, PluginInstanceState,
        Revision, SESSION_SCHEMA_VERSION, SoundSummary,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    pub(super) fn session(mode: SurfaceMode, selected: &str) -> SessionState {
        let instance_id = InstanceId::new(DEFAULT_LIVE_INSTANCE_ID).unwrap();
        SessionState {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: SessionId::new(DEFAULT_LIVE_SESSION_ID).unwrap(),
            revision: Revision::ZERO,
            active_mode: mode,
            master_level: rackforge_session_api::MasterLevel::new(725).unwrap(),
            master_pan: rackforge_session_api::MasterPan::new(-250).unwrap(),
            live: rackforge_session_api::LivePerformanceState::default(),
            active_instance_id: Some(instance_id.clone()),
            instances: vec![PluginInstanceState {
                instance_id,
                plugin_id: "org.rackforge.rf-dls".into(),
                plugin_name: "RF-DLS".into(),
                plugin_short_name: "RF-DLS".into(),
                ui_layouts: vec!["little@1".into()],
                config_available: true,
                effect: false,
                banks: Vec::new(),
                sounds: vec![SoundSummary {
                    id: selected.into(),
                    name: "Test".into(),
                    bank: None,
                    detail: None,
                    category: None,
                    tags: Vec::new(),
                    editable: false,
                }],
                selected_sound_id: Some(selected.into()),
            }],
            audition: None,
            program_draft: None,
            parameter_links: Vec::new(),
            play_chains: Vec::new(),
        }
    }

    pub(super) fn temporary_data_root(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "rackforge-checkpoint-{name}-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn round_trips_only_stable_session_context() {
        let root = temporary_data_root("round-trip");
        let store = SessionCheckpointStore::live(&root);
        let mut state = session(SurfaceMode::Play, "custom.user.stage-piano");
        state.parameter_links.push(ParameterLink {
            schema_version: PARAMETER_LINK_SCHEMA_VERSION,
            id: ParameterLinkId::new("link.cutoff").unwrap(),
            instance_id: DEFAULT_LIVE_INSTANCE_ID.into(),
            parameter_index: 17,
            source: ParameterLinkSource {
                source_id: MidiSourceId::new("alsa.stage-controller").unwrap(),
                display_name: "Stage Controller".into(),
            },
            channel: ParameterLinkChannel::Omni,
            message: ParameterLinkMessage::ControlChange { controller: 74 },
            transform: ParameterLinkTransform {
                invert: true,
                relative: None,
            },
            pass_through: ParameterLinkPassThrough::PassThrough,
            // A mode is session state like the rest of the link.
            mode: rackforge_midi_api::ParameterLinkMode::Toggle {
                first: rackforge_midi_api::LinkValue::new(1.0).unwrap(),
                second: rackforge_midi_api::LinkValue::new(2.0).unwrap(),
            },
            layer: rackforge_midi_api::MapLayer::Base,
        });

        store.save(&state).unwrap();

        assert_eq!(
            store.active_mode(&state.session_id).unwrap(),
            Some(SurfaceMode::Play)
        );
        assert_eq!(
            store
                .active_instance_id(&state.session_id)
                .unwrap()
                .as_deref(),
            Some(DEFAULT_LIVE_INSTANCE_ID)
        );
        assert_eq!(
            store.master_level(&state.session_id).unwrap(),
            Some(rackforge_session_api::MasterLevel::new(725).unwrap())
        );
        assert_eq!(
            store.master_pan(&state.session_id).unwrap(),
            Some(rackforge_session_api::MasterPan::new(-250).unwrap())
        );
        assert_eq!(
            store
                .selected_sound(&state.session_id, DEFAULT_LIVE_INSTANCE_ID)
                .unwrap()
                .as_deref(),
            Some("custom.user.stage-piano")
        );
        assert_eq!(
            store.parameter_links(&state.session_id).unwrap(),
            state.parameter_links
        );
        assert!(!store.path.with_extension("json.tmp").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replacing_a_checkpoint_publishes_the_latest_play_context() {
        let root = temporary_data_root("replace");
        let store = SessionCheckpointStore::live(&root);
        let first = session(SurfaceMode::Live, "factory.piano-1");
        store.save(&first).unwrap();

        let latest = session(SurfaceMode::Play, "factory.piano-3");
        store.save(&latest).unwrap();

        assert_eq!(
            store.active_mode(&latest.session_id).unwrap(),
            Some(SurfaceMode::Play)
        );
        assert_eq!(
            store
                .selected_sound(&latest.session_id, DEFAULT_LIVE_INSTANCE_ID)
                .unwrap()
                .as_deref(),
            Some("factory.piano-3")
        );
        let backup = fs::read(store.path.with_extension(publication::BACKUP)).unwrap();
        assert_eq!(
            serde_json::from_slice::<SessionCheckpoint>(&backup).unwrap(),
            SessionCheckpoint::from_state(&first)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_checkpoint_is_a_clean_first_start() {
        let root = temporary_data_root("missing");
        let store = SessionCheckpointStore::live(&root);
        let session_id = SessionId::new(DEFAULT_LIVE_SESSION_ID).unwrap();

        assert_eq!(store.active_mode(&session_id).unwrap(), None);
        assert_eq!(
            store
                .selected_sound(&session_id, DEFAULT_LIVE_INSTANCE_ID)
                .unwrap(),
            None
        );
    }
}
