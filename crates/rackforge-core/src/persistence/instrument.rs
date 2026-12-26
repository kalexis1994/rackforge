//! A resume image belongs to one plugin version and one selected program.
use crate::state_store::{MAX_PLUGIN_STATE_BYTES, write_replace_atomic};
use anyhow::{Context, Result, ensure};
use rackforge_plugin_api::validate_plugin_identifier;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Identity {
    schema: u32,
    plugin: String,
    version: String,
    program: Option<String>,
}

type AudioReply = std::sync::mpsc::Receiver<Result<Vec<u8>, String>>;

pub struct InstrumentState {
    response: Option<AudioReply>,
    directory: PathBuf,
    identity: Identity,
    bytes: Vec<u8>,
}

impl InstrumentState {
    pub fn new(
        dir: &Path,
        plugin: &str,
        version: &str,
        program: Option<&str>,
        bytes: Vec<u8>,
    ) -> Self {
        Self {
            response: None,
            directory: dir.to_owned(),
            identity: Identity {
                schema: 1,
                plugin: plugin.into(),
                version: version.into(),
                program: program.map(str::to_owned),
            },
            bytes,
        }
    }

    pub(super) fn plugin_id(&self) -> &str {
        &self.identity.plugin
    }

    pub fn pending(
        dir: &Path,
        plugin: &str,
        version: &str,
        program: Option<&str>,
        response: AudioReply,
    ) -> Self {
        let mut state = Self::new(dir, plugin, version, program, Vec::new());
        state.response = Some(response);
        state
    }

    pub(super) fn save(mut self) -> Result<()> {
        if let Some(reply) = self.response.take() {
            self.bytes = reply
                .recv_timeout(std::time::Duration::from_secs(1))
                .context("waiting for plugin state")?
                .map_err(anyhow::Error::msg)?;
        }
        validate_plugin_identifier(self.plugin_id())?;
        ensure!(
            (1..=MAX_PLUGIN_STATE_BYTES).contains(&self.bytes.len()),
            "invalid resume image size"
        );
        fs::create_dir_all(&self.directory)?;
        let mut data = serde_json::to_vec(&self.identity)?;
        ensure!(data.len() <= 8192, "resume metadata too large");
        data.push(b'\n');
        data.extend_from_slice(&self.bytes);
        data.extend_from_slice(&Sha256::digest(&data));
        write_replace_atomic(
            &self
                .directory
                .join(format!("{}.rfresume", self.plugin_id())),
            &data,
        )
    }

    pub(super) fn decode(path: &Path) -> Result<Self> {
        ensure!(
            fs::symlink_metadata(path)?.is_file()
                && fs::metadata(path)?.len() <= (MAX_PLUGIN_STATE_BYTES + 8225) as u64,
            "invalid resume file"
        );
        let mut bytes = fs::read(path)?;
        let end = bytes
            .len()
            .checked_sub(32)
            .context("truncated resume image")?;
        ensure!(
            Sha256::digest(&bytes[..end])[..] == bytes[end..],
            "damaged resume image"
        );
        bytes.truncate(end);
        let split = bytes
            .iter()
            .position(|&b| b == b'\n')
            .context("missing resume header")?;
        let identity: Identity = serde_json::from_slice(&bytes[..split])?;
        validate_plugin_identifier(&identity.plugin)?;
        ensure!(
            identity.schema == 1 && path.file_stem() == Some(identity.plugin.as_ref()),
            "resume owner or version mismatch"
        );
        let payload = bytes.split_off(split + 1);
        ensure!(
            (1..=MAX_PLUGIN_STATE_BYTES).contains(&payload.len()),
            "invalid resume image size"
        );
        Ok(Self {
            response: None,
            directory: path.parent().unwrap().to_owned(),
            identity,
            bytes: payload,
        })
    }

    pub fn read(
        dir: &Path,
        plugin: &str,
        version: &str,
        program: Option<&str>,
    ) -> Result<Option<Vec<u8>>> {
        validate_plugin_identifier(plugin)?;
        let path = dir.join(format!("{plugin}.rfresume"));
        if !path.try_exists()? {
            let legacy = dir.join(format!("{plugin}.rfstate"));
            return if legacy.try_exists()? {
                Ok(Some(fs::read(legacy)?))
            } else {
                Ok(None)
            };
        }
        let saved = Self::decode(&path)?;
        Ok(
            (saved.identity.version == version && saved.identity.program.as_deref() == program)
                .then_some(saved.bytes),
        )
    }
}
