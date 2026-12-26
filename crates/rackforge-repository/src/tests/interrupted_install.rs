use super::*;

const ID: &str = "org.rackforge.synth";

fn package() -> Vec<u8> {
    archive(&[
        ("rackforge-plugin.toml", portable_manifest()),
        ("component.wasm", b"\0asm\x01\0\0\0"),
        ("metadata/runtime.json", portable_runtime()),
        ("metadata/parameters.json", portable_parameters()),
        ("metadata/presets.json", portable_presets()),
    ])
}

fn isolated_store() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "rackforge-interrupt-{}-{}",
        writer_discriminator(),
        TEMP_SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    root
}

#[test]
fn retries_first_activation_and_preserves_a_later_disable() {
    let root = isolated_store();
    let bytes = package();
    let initial = install_official_archive(&root, &bytes).unwrap();
    let records = root.join("records").join(ID);
    let pending = records.join("enable-on-first-install");
    write_json_atomic(&pending, &ID).unwrap();
    assert!(!plugin_is_enabled(&root, ID).unwrap());
    let marker = root.join("state/initialized");
    let retry = || install_bundled_plugin(&root, &bytes, Some(&marker)).unwrap();
    assert!(retry().unwrap().already_installed);
    assert!(plugin_is_enabled(&root, ID).unwrap());
    assert!(!pending.exists());
    set_plugin_enabled(&root, ID, false).unwrap();
    // Crash after moving the previous directory out of discovery.
    let previous = records.join("1.2.3.previous");
    fs::rename(&initial.path, &previous).unwrap();
    assert!(!retry().unwrap().already_installed);
    assert!(!previous.exists());
    assert!(!plugin_is_enabled(&root, ID).unwrap());
    assert!(retry().unwrap().already_installed);
    uninstall_plugin(&root, ID).unwrap();
    assert!(retry().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_orphan_is_replaced_before_it_can_gain_official_trust() {
    let root = isolated_store();
    let bytes = package();
    let first = install_official_archive(&root, &bytes).unwrap();
    let record = root.join("records").join(ID).join("1.2.3.json");
    fs::remove_file(&record).unwrap();
    fs::write(first.path.join("component.wasm"), b"incomplete").unwrap();
    assert!(install_local_archive(&root, &bytes).is_err());
    assert!(
        !install_official_archive(&root, &bytes)
            .unwrap()
            .already_installed
    );
    assert_eq!(read_installation_record(&record).unwrap(), first.record);
    assert_eq!(
        fs::read(first.path.join("component.wasm")).unwrap(),
        b"\0asm\x01\0\0\0"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_publish_restores_the_previous_bytes_and_record() {
    let root = isolated_store();
    let first = install_local_archive(&root, &package()).unwrap();
    let records = root.join("records").join(ID);
    let record = records.join("1.2.3.json");
    let mut next = first.record.clone();
    next.repository_id = OFFICIAL_REPOSITORY_ID.into();
    assert!(
        bundled::publish(
            &root.join("missing-stage"),
            &first.path,
            &record,
            &records.join("1.2.3.previous"),
            &next,
            Some(&first.record)
        )
        .is_err()
    );
    assert_eq!(read_installation_record(&record).unwrap(), first.record);
    assert!(first.path.join("component.wasm").is_file());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_record_without_a_directory_can_be_retried_offline() {
    let root = isolated_store();
    let bytes = package();
    let installed = install_official_archive(&root, &bytes).unwrap();
    fs::remove_dir_all(&installed.path).unwrap();
    let retry = install_official_archive(&root, &bytes).unwrap();
    assert_eq!(installed.record, retry.record);
    assert!(!retry.already_installed);
    assert!(retry.path.join("component.wasm").is_file());
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn concurrent_publisher_cannot_change_the_same_record() {
    let root = isolated_store();
    let bytes = package();
    let first = install_local_archive(&root, &bytes).unwrap();
    let records = root.join("records").join(ID);
    let guard = bundled::lock_version(&records, "1.2.3").unwrap();
    assert!(install_official_archive(&root, &bytes).is_err());
    assert_eq!(
        read_installation_record(&records.join("1.2.3.json")).unwrap(),
        first.record
    );
    drop(guard);
    assert!(
        install_official_archive(&root, &bytes)
            .unwrap()
            .record
            .is_official()
    );
    fs::remove_dir_all(root).unwrap();
}
