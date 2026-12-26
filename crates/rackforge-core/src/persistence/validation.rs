use super::instrument::InstrumentState;
use crate::{
    live_parameter_state::LiveParameterStateStore, performance::PerformanceRepository,
    session_checkpoint::SessionCheckpointStore, state_store::PluginStateStore,
    storage::RECOMMENDED_PROGRAM_SUFFIX,
};
use anyhow::{Context, Result, ensure};
use rackforge_plugin_api::{HostPreset, ProgramDocument};
use rackforge_session_api::{DEFAULT_LIVE_SESSION_ID, SessionId};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub(super) fn validate(root: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    let id = SessionId::new(DEFAULT_LIVE_SESSION_ID).map_err(|error| anyhow::anyhow!(error))?;
    let session = SessionCheckpointStore::live(root).restore(&id)?;
    ensure!(session.active_mode.is_some(), "no committed session");
    let repository = PerformanceRepository::inspect(root)?;
    let library = repository.library();
    if let Some(live) = session.live {
        live.validate(library)
            .context("session does not match the performance library")?;
    }
    for rack in &library.racks {
        for slot in &rack.slots {
            if let Some(reference) = &slot.state {
                ensure!(
                    reference.plugin_id == slot.plugin_id,
                    "rack slot owner mismatch"
                );
                PluginStateStore::inspect(root, reference).with_context(|| {
                    format!(
                        "unreadable state in rack {} slot {}",
                        rack.id.as_str(),
                        slot.id.as_str()
                    )
                })?;
            }
        }
    }
    let mut programs = BTreeSet::new();
    for key in files.keys() {
        let path = root.join(key);
        if key.starts_with("plugins/") && key.ends_with(RECOMMENDED_PROGRAM_SUFFIX) {
            let program: ProgramDocument = serde_json::from_slice(&fs::read(&path)?)?;
            program.validate()?;
            ensure!(
                key.split('/').nth(1) == Some(&program.plugin_id),
                "program owner mismatch in {key}"
            );
            ensure!(
                programs.insert((program.plugin_id, format!("custom.{}", program.id))),
                "duplicate program in {key}"
            );
        } else if key.starts_with("states/presets/") && key.ends_with(".json") {
            let preset: HostPreset = serde_json::from_slice(&fs::read(&path)?)?;
            preset.validate()?;
            ensure!(
                key == &format!("states/presets/{}/{}.json", preset.plugin_id, preset.id),
                "preset owner mismatch in {key}"
            );
            PluginStateStore::inspect(root, &preset.state)?;
        } else if key.starts_with("states/live/") && key.ends_with(".rfresume") {
            InstrumentState::decode(&path)?;
        } else if key == "controller-settings.json"
            || (key.starts_with("controller-maps/") && key.ends_with(".json"))
        {
            crate::controller_map_store::validate_project_file(&path, key)
                .with_context(|| format!("invalid {key}"))?;
        } else if key == "states/live-parameters.json" {
            LiveParameterStateStore::validate_file(&path)?;
        }
    }
    let check = |plugin: &str, sound: &str| -> Result<()> {
        if sound.starts_with("custom.") {
            ensure!(
                programs.contains(&(plugin.to_owned(), sound.to_owned())),
                "missing program {sound} for {plugin}"
            );
        }
        Ok(())
    };
    for (instance, sound) in &session.selected_sounds {
        if let Some(plugin) = instance
            .strip_prefix("desktop.")
            .or_else(|| instance.strip_prefix("play."))
        {
            check(plugin, sound)?;
        }
    }
    for chain in session.play_chains {
        chain.validate().map_err(|error| anyhow::anyhow!(error))?;
        for effect in chain.effects {
            if let Some(sound) = effect.program_id {
                check(&effect.plugin_id, &sound)?;
            }
        }
    }
    Ok(())
}
