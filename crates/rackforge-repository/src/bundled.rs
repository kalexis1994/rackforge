//! Startup installation for the trusted packages carried by a release.
use super::*;

/// A default instrument may be absent by choice. Its first-start marker
/// suppresses new installs, but never upgrades of an existing instrument.
pub fn install_bundled_plugin(
    store: &Path,
    bytes: &[u8],
    default_marker: Option<&Path>,
) -> Result<Option<InstalledPackage>, RepositoryError> {
    let root = ensure_real_directory(store)?;
    let inspection = inspect_local_archive(&root, bytes)?;
    let id = &inspection.plugin_id;
    let packages = ensure_real_child(&root, "packages")?;
    let package = packages.join(id);
    let records = ensure_real_child(&root, "records")?;
    let plugin_records = ensure_real_child(&records, id)?;
    let previous = plugin_records.join(format!("{}.previous", inspection.version));
    let known = previous.try_exists()?
        || package.try_exists()?
            && fs::read_dir(ensure_real_child(&packages, id)?)?
                .next()
                .transpose()?
                .is_some();
    let pending = plugin_records.join("enable-on-first-install");
    let resume = pending.try_exists()?;
    if let Some(marker) = default_marker
        && !known
        && !resume
        && !package.try_exists()?
        && (marker.try_exists()? || !installed_plugin_ids(&root)?.is_empty())
    {
        return Ok(None);
    }
    // Persist the intent before publishing. A restart after the package
    // rename must not confuse first activation with a user-disabled plugin.
    if !known && !resume {
        write_json_atomic(&pending, id)?;
    }
    let installed = install_official_archive(&root, bytes)?;
    if !known || resume {
        set_plugin_enabled(&root, id, true)?;
        fs::remove_file(pending)?;
    }
    if let Some(marker) = default_marker
        && !marker.try_exists()?
    {
        if let Some(parent) = marker.parent() {
            fs::create_dir_all(parent)?;
        }
        write_json_atomic(marker, &1)?;
    }
    Ok(Some(installed))
}

// A browser store is private to the page and has no OS file locks.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn lock_version(records: &Path, version: &str) -> Result<File, RepositoryError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(records.join(format!("{version}.lock")))?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

pub(super) fn discard_backup(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    }
}

/// Publish the record before the package becomes discoverable. A crash
/// with just a record is retryable. Never expose new bytes with old trust.
pub(super) fn publish(
    stage: &Path,
    destination: &Path,
    record_path: &Path,
    previous: &Path,
    record: &InstallationRecord,
    existing: Option<&InstallationRecord>,
) -> Result<(), RepositoryError> {
    let replacing = destination.try_exists()?;
    if replacing {
        discard_backup(previous);
        fs::rename(destination, previous)?;
    }
    if let Err(error) = write_json_atomic(record_path, record) {
        if replacing {
            fs::rename(previous, destination)?;
        }
        return Err(error);
    }
    if let Err(error) = fs::rename(stage, destination) {
        if let Some(old) = existing {
            write_json_atomic(record_path, old)?;
        } else {
            fs::remove_file(record_path)?;
        }
        if replacing {
            fs::rename(previous, destination)?;
        }
        return Err(error.into());
    }
    discard_backup(previous);
    Ok(())
}
