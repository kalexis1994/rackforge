//! Offline bootstrap for a verified release directory on managed hosts.
use rackforge_repository::install_bundled_plugin;
use std::{fs, path::Path};

const DEFAULT: &str = "RF-Concert-Grand.rfplugin";

pub(super) fn install(directory: &Path, root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let store = root.join("plugin-store");
    let marker = root.join("state/bundled-default-initialized");
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry
            .path()
            .extension()
            .is_some_and(|ext| ext == "rfplugin")
        {
            if !entry.file_type()?.is_file() {
                return Err(
                    format!("expected a regular package: {}", entry.path().display()).into(),
                );
            }
            paths.push(entry.path());
        }
    }
    // The default must see the original store before other newcomers arrive.
    paths.sort_by_key(|path| (path.file_name().unwrap() != DEFAULT, path.clone()));
    let mut ids = Vec::new();
    for path in paths {
        let default = (path.file_name().unwrap() == DEFAULT).then_some(marker.as_path());
        if let Some(installed) = install_bundled_plugin(&store, &fs::read(path)?, default)? {
            eprintln!(
                "PLUGIN_INSTALLED id={} version={} existing={}",
                installed.record.plugin_id, installed.record.version, installed.already_installed
            );
            ids.push(installed.record.plugin_id);
        }
    }
    println!(
        "{}",
        if ids.is_empty() {
            "none".to_owned()
        } else {
            ids.join(",")
        }
    );
    Ok(())
}
