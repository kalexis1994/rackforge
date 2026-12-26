//! Reserve dedicated protocol ports before ordinary MIDI and clock discovery.
use rackforge_controller_package::{PackageStore, supervise};
use std::{collections::BTreeSet, path::Path, sync::RwLock};

static PORTS: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

pub(crate) fn refresh(root: &Path) {
    let installed = match PackageStore::new(root).list() {
        Ok(packages) => packages,
        Err(error) => {
            eprintln!("Cannot read reserved controller ports: {error}");
            return;
        }
    };
    update(&installed);
}

pub(crate) fn update(installed: &[rackforge_controller_package::InstalledController]) {
    let names = installed
        .iter()
        .filter(|p| supervise::ensure_executable(p, false).is_ok())
        .flat_map(|p| &p.package.manifest().surfaces)
        .filter_map(|s| s.display.as_ref()?.dedicated_midi_port.clone())
        .collect();
    *PORTS.write().unwrap_or_else(|error| error.into_inner()) = names;
}

pub(crate) fn reserved(port: &str) -> bool {
    PORTS
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .contains(port)
}
