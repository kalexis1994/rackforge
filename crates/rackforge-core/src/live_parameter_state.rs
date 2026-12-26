use anyhow::{Context, Result};
use rackforge_plugin_api::{ParameterKind, ParameterSchema};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const LIVE_PARAMETER_STATE_SCHEMA_VERSION: u32 = 1;
const LIVE_PARAMETER_STATE_FILE: &str = "live-parameters.json";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PluginParameterState {
    plugin_version: String,
    values: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct LiveParameterStateDocument {
    schema_version: u32,
    #[serde(default)]
    plugins: BTreeMap<String, PluginParameterState>,
}

impl Default for LiveParameterStateDocument {
    fn default() -> Self {
        Self {
            schema_version: LIVE_PARAMETER_STATE_SCHEMA_VERSION,
            plugins: BTreeMap::new(),
        }
    }
}

/// Host-owned checkpoint for public, live plugin parameters.
///
/// Presets remain plugin-owned. This document only records the user's hot
/// adjustments made after loading a preset, keyed by stable parameter ID so a
/// compatible plugin update may reorder numeric indexes safely.
pub struct LiveParameterStateStore {
    path: Option<PathBuf>,
    document: LiveParameterStateDocument,
    dirty: bool,
}

impl LiveParameterStateStore {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn validate_file(path: &Path) -> Result<()> {
        let document: LiveParameterStateDocument = serde_json::from_slice(&fs::read(path)?)?;
        anyhow::ensure!(
            document.schema_version == LIVE_PARAMETER_STATE_SCHEMA_VERSION,
            "unsupported live parameter schema"
        );
        Ok(())
    }
    pub fn open(data_root: Option<&Path>) -> Result<Self> {
        let path = data_root.map(|root| root.join("states").join(LIVE_PARAMETER_STATE_FILE));
        let document = match path.as_ref().filter(|path| path.exists()) {
            Some(path) => {
                let bytes = fs::read(path)
                    .with_context(|| format!("reading live parameter state {}", path.display()))?;
                match serde_json::from_slice::<LiveParameterStateDocument>(&bytes) {
                    Ok(document)
                        if document.schema_version == LIVE_PARAMETER_STATE_SCHEMA_VERSION =>
                    {
                        document
                    }
                    Ok(document) => {
                        eprintln!(
                            "LIVE_PARAMETER_STATE_IGNORED path={} schema={} expected={}",
                            path.display(),
                            document.schema_version,
                            LIVE_PARAMETER_STATE_SCHEMA_VERSION
                        );
                        LiveParameterStateDocument::default()
                    }
                    Err(error) => {
                        eprintln!(
                            "LIVE_PARAMETER_STATE_IGNORED path={} reason={error}",
                            path.display()
                        );
                        LiveParameterStateDocument::default()
                    }
                }
            }
            None => LiveParameterStateDocument::default(),
        };
        let store = Self {
            path,
            document,
            dirty: false,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let store = journal::recover(store)?;
        Ok(store)
    }

    pub fn restored_values(&self, plugin_id: &str, schema: &ParameterSchema) -> Vec<(u32, f64)> {
        let Some(plugin) = self.document.plugins.get(plugin_id) else {
            return Vec::new();
        };
        schema
            .parameters
            .iter()
            .filter(|parameter| persistent_parameter(parameter))
            .filter_map(|parameter| {
                let value = *plugin.values.get(&parameter.id)?;
                crate::validate_parameter_write(schema, parameter.index, value)
                    .ok()
                    .map(|_| (parameter.index, value))
            })
            .collect()
    }

    pub fn record(
        &mut self,
        plugin_id: &str,
        plugin_version: &str,
        schema: &ParameterSchema,
        parameter_index: u32,
        canonical_value: f64,
    ) -> Result<bool> {
        let parameter = crate::validate_parameter_write(schema, parameter_index, canonical_value)?;
        if !persistent_parameter(parameter) {
            return Ok(false);
        }
        let plugin = self
            .document
            .plugins
            .entry(plugin_id.to_owned())
            .or_default();
        plugin.plugin_version = plugin_version.to_owned();
        let changed =
            plugin.values.insert(parameter.id.clone(), canonical_value) != Some(canonical_value);
        self.dirty |= changed;
        Ok(changed)
    }

    pub fn clear_plugin(&mut self, plugin_id: &str) -> bool {
        let changed = self.document.plugins.remove(plugin_id).is_some();
        self.dirty |= changed;
        changed
    }

    pub fn flush(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let Some(path) = &self.path else {
            self.dirty = false;
            return Ok(());
        };
        let parent = path
            .parent()
            .context("live parameter state has no parent")?;
        fs::create_dir_all(parent)
            .with_context(|| format!("creating live parameter state dir {}", parent.display()))?;
        let temporary = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(&self.document)
            .context("serializing live parameter state")?;
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)
            .with_context(|| {
                format!(
                    "opening temporary live parameter state {}",
                    temporary.display()
                )
            })?;
        file.write_all(&bytes).with_context(|| {
            format!(
                "writing temporary live parameter state {}",
                temporary.display()
            )
        })?;
        file.sync_all().with_context(|| {
            format!(
                "syncing temporary live parameter state {}",
                temporary.display()
            )
        })?;
        drop(file);
        fs::rename(&temporary, path)
            .with_context(|| format!("committing live parameter state {}", path.display()))?;
        #[cfg(unix)]
        if let Ok(directory) = fs::File::open(parent) {
            let _ = directory.sync_all();
        }
        self.dirty = false;
        Ok(())
    }
}

fn persistent_parameter(parameter: &rackforge_plugin_api::ParameterDescriptor) -> bool {
    !parameter.flags.read_only
        && !matches!(
            parameter.kind,
            ParameterKind::Trigger | ParameterKind::Meter { .. }
        )
}

#[cfg(not(target_arch = "wasm32"))]
mod journal;
#[cfg(not(target_arch = "wasm32"))]
mod writer;

#[cfg(not(target_arch = "wasm32"))]
pub use writer::{LiveParameterTarget, LiveParameterWriter, LiveParameterWriterHandle};

#[cfg(test)]
mod tests {
    use super::*;
    use rackforge_plugin_api::ParameterTaper;
    use rackforge_plugin_api::{
        EnumChoice, PageDescriptor, ParameterDescriptor, ParameterFlags, SuggestedControl,
    };

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn process_exit_recovers_last_value_and_reset_without_flush() -> Result<()> {
        const ROOT: &str = "RACKFORGE_GESTURE_TEST";
        const ID: &str = "org.test.synth";
        let target = || LiveParameterTarget {
            plugin_id: ID.into(),
            plugin_version: "1".into(),
            schema: schema(7),
        };
        if let Some(root) = std::env::var_os(ROOT) {
            let root = PathBuf::from(root);
            let store = LiveParameterStateStore::open(Some(&root))?;
            let writer = LiveParameterWriter::start(store, vec![])?;
            let handle = writer.handle();
            let index = handle.register(target()).unwrap();
            assert_eq!(handle.register(target()), Some(index));
            handle.try_record(index, 99, 2.);
            handle.flush_checked()?;
            // Make the test independent of the worker's poll interval.
            fs::create_dir(root.join("states/live-parameters.json.tmp"))?;
            handle.clear(index);
            for n in 0..50000 {
                handle.try_record(index, 7, (n % 100) as f64 / 100.);
            }
            handle.try_record(index, 7, 0.625);
            handle.try_record(index, 7, f64::NAN);
            handle.try_record(index, 99, 1.);
            std::process::exit(73);
        }
        let root = std::env::temp_dir().join(format!("rf-gesture-test-{}", std::process::id()));
        fs::create_dir(&root)?;
        let case =
            "live_parameter_state::tests::process_exit_recovers_last_value_and_reset_without_flush";
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", case])
            .env(ROOT, &root)
            .status()?;
        assert_eq!(status.code(), Some(73));
        // Recovery itself may be interrupted by a full or read-only drive.
        let blocked = root.join("states/live-parameters.json.tmp");
        assert!(LiveParameterStateStore::open(Some(&root)).is_err());
        fs::remove_dir(blocked)?;
        for _ in 0..2 {
            let store = LiveParameterStateStore::open(Some(&root))?;
            assert_eq!(store.restored_values(ID, &schema(42)), vec![(42, 0.625)]);
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn backup_barrier_excludes_active_slots_and_retries_failed_flush() -> Result<()> {
        let root = std::env::temp_dir().join(format!("rf-gesture-backup-{}", std::process::id()));
        let data = root.join("data");
        let store = LiveParameterStateStore::open(Some(&data))?;
        let target = LiveParameterTarget {
            plugin_id: "org.test.synth".into(),
            plugin_version: "1".into(),
            schema: schema(7),
        };
        let writer = LiveParameterWriter::start(store, vec![target.clone(), target])?;
        let handle = writer.handle();
        let blocked = data.join("states/live-parameters.json.tmp");
        fs::create_dir(&blocked)?;
        handle.try_record(0, 7, 0.5);
        handle.try_record(1, 7, 0.75);
        // A second reader must not claim the active writer's pending file.
        let reader = LiveParameterStateStore::open(Some(&data))?;
        assert!(
            reader
                .restored_values("org.test.synth", &schema(7))
                .is_empty()
        );
        assert!(
            LiveParameterWriter::start(
                reader,
                vec![LiveParameterTarget {
                    plugin_id: "org.test.synth".into(),
                    plugin_version: "1".into(),
                    schema: schema(7),
                }]
            )
            .is_err()
        );
        assert!(handle.flush_checked().is_err());
        fs::remove_dir(blocked)?;
        handle.flush_checked()?;
        use rackforge_session_api::{DEFAULT_LIVE_SESSION_ID, SessionId, SessionState};
        crate::session_checkpoint::SessionCheckpointStore::live(&data).save(&SessionState::new(
            SessionId::new(DEFAULT_LIVE_SESSION_ID).unwrap(),
        ))?;
        let backup = root.join("backup");
        crate::persistence::project::backup(&data, &backup)?;
        let copy = backup.join("data");
        assert!(!copy.join("states/.gestures").exists());
        assert_eq!(
            LiveParameterStateStore::open(Some(&copy))?
                .restored_values("org.test.synth", &schema(7)),
            vec![(7, 0.75)]
        );
        drop(handle);
        drop(writer);
        assert!(
            fs::read_dir(data.join("states/.gestures"))?
                .next()
                .is_none()
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn schema(index: u32) -> ParameterSchema {
        ParameterSchema {
            schema_version: 1,
            display_decimals: None,
            pages: vec![PageDescriptor {
                id: "main".into(),
                name: "Main".into(),
                order: 0,
                header: None,
            }],
            parameters: vec![
                ParameterDescriptor {
                    index,
                    id: "filter.cutoff".into(),
                    name: "Cutoff".into(),
                    page: "main".into(),
                    group: None,
                    order: 0,
                    kind: ParameterKind::Float {
                        minimum: 0.0,
                        maximum: 1.0,
                        default: 0.5,
                        step: 0.01,
                        unit: None,
                        taper: ParameterTaper::Linear,
                    },
                    flags: ParameterFlags::default(),
                    suggested_control: SuggestedControl::Knob,
                },
                ParameterDescriptor {
                    index: 99,
                    id: "voice.mode".into(),
                    name: "Mode".into(),
                    page: "main".into(),
                    group: None,
                    order: 1,
                    kind: ParameterKind::Enum {
                        default: 0,
                        choices: vec![
                            EnumChoice {
                                value: 0,
                                name: "A".into(),
                            },
                            EnumChoice {
                                value: 2,
                                name: "B".into(),
                            },
                        ],
                    },
                    flags: ParameterFlags::default(),
                    suggested_control: SuggestedControl::List,
                },
            ],
            semantic_controls: Vec::new(),
        }
    }

    #[test]
    fn persists_and_restores_by_stable_parameter_id() {
        let root = std::env::temp_dir().join(format!(
            "rackforge-live-parameter-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let mut store = LiveParameterStateStore::open(Some(&root)).unwrap();
        store
            .record("org.test.synth", "1.0.0", &schema(7), 7, 0.75)
            .unwrap();
        store.flush().unwrap();

        let reopened = LiveParameterStateStore::open(Some(&root)).unwrap();
        assert_eq!(
            reopened.restored_values("org.test.synth", &schema(42)),
            vec![(42, 0.75)]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_invalid_values_and_clears_plugin_overrides() {
        let mut store = LiveParameterStateStore::open(None).unwrap();
        assert!(
            store
                .record("org.test.synth", "1", &schema(7), 99, 1.0)
                .is_err()
        );
        store
            .record("org.test.synth", "1", &schema(7), 99, 2.0)
            .unwrap();
        assert_eq!(
            store.restored_values("org.test.synth", &schema(7)),
            vec![(99, 2.0)]
        );
        assert!(store.clear_plugin("org.test.synth"));
        assert!(
            store
                .restored_values("org.test.synth", &schema(7))
                .is_empty()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn background_writer_coalesces_and_flushes_the_latest_value() {
        let root = std::env::temp_dir().join(format!(
            "rackforge-live-parameter-writer-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let store = LiveParameterStateStore::open(Some(&root)).unwrap();
        let writer = LiveParameterWriter::start(
            store,
            vec![LiveParameterTarget {
                plugin_id: "org.test.synth".into(),
                plugin_version: "1.0.0".into(),
                schema: schema(7),
            }],
        )
        .unwrap();
        let handle = writer.handle();
        handle.try_record(0, 7, 0.25);
        handle.try_record(0, 7, 0.9);
        handle.flush();
        drop(writer);

        let reopened = LiveParameterStateStore::open(Some(&root)).unwrap();
        assert_eq!(
            reopened.restored_values("org.test.synth", &schema(7)),
            vec![(7, 0.9)]
        );
        let _ = fs::remove_dir_all(root);
    }
}
