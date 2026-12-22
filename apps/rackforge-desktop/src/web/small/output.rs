//! Desktop chooses a fresh loopback port at startup, so preferences belong to
//! the host's data directory and cannot depend on a WebView origin.
use super::{Source, Transport, WebState, controller};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::web) struct Preferences {
    enabled: bool,
    source: Source,
    #[serde(default)]
    transport: Transport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    controller: Option<String>,
}

const FILE: &str = "small-output.json";

fn load(directory: &Path) -> io::Result<Preferences> {
    match fs::read(directory.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(error) => Err(error),
    }
}

fn store(directory: &Path, settings: &Preferences) -> io::Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(directory)?;
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!("{FILE}.{}.{serial}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temporary)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec(settings)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, directory.join(FILE))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(in crate::web) async fn read(
    State(state): State<WebState>,
) -> Result<Json<Preferences>, StatusCode> {
    if !state.local_ui {
        return Err(StatusCode::FORBIDDEN);
    }
    load(&state.data_root.join("settings"))
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub(in crate::web) async fn save(
    State(state): State<WebState>,
    headers: HeaderMap,
    Json(settings): Json<Preferences>,
) -> Result<Json<Preferences>, StatusCode> {
    if !state.local_ui || !controller::same_origin(&headers) {
        return Err(StatusCode::FORBIDDEN);
    }
    let directory = state.data_root.join("settings");
    tokio::task::spawn_blocking(move || store(&directory, &settings).map(|()| Json(settings)))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[test]
fn small_output_persists_sources_and_rejects_unknown_values() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("rackforge-small-output-{}", std::process::id()));
    fs::create_dir(&root)?;
    assert_eq!(load(&root)?, Preferences::default());
    fs::write(root.join(FILE), br#"{"enabled":true,"source":"Session"}"#)?;
    assert_eq!(load(&root)?.transport, Transport::Usb);
    fs::write(
        root.join(FILE),
        br#"{"enabled":true,"source":"Session","transport":"other"}"#,
    )?;
    assert!(load(&root).is_err());
    for source in [
        Source::Session,
        Source::Mixer,
        Source::Clips,
        Source::Patterns,
        Source::Effects,
        Source::Components,
    ] {
        let settings = Preferences {
            enabled: true,
            source,
            transport: Transport::Usb,
            controller: Some("test.color".to_owned()),
        };
        store(&root, &settings)?;
        assert_eq!(load(&root)?, settings);
    }
    store(&root, &Preferences::default())?;
    assert!(!load(&root)?.enabled);
    fs::write(root.join(FILE), br#"{"enabled":true,"source":"Other"}"#)?;
    assert!(load(&root).is_err());
    fs::remove_file(root.join(FILE))?;
    fs::remove_dir(root)
}
