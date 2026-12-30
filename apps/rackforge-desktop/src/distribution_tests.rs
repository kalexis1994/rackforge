//! Offline rehearsal against the exact packages embedded in Standard.
use super::*;
use rackforge_repository::{InstallationRecord, install_official_archive};
use std::collections::BTreeMap;

const ORGAN: &str = "org.rackforge.organ";
const GRAND: &str = "org.rackforge.concert-grand";

fn options(root: &Path) -> Result<Options> {
    Ok(startup::options_from_layout(
        Default::default(),
        paths::DesktopPaths::initialize(root)?,
        vec![],
    ))
}

fn selected(options: &Options) -> Result<BTreeMap<String, String>> {
    let (packages, warnings) = discover_packages(options)?;
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(packages
        .into_iter()
        .map(|package| {
            let manifest = package.manifest();
            (manifest.id.clone(), manifest.version.clone())
        })
        .collect())
}

fn verify_standard(options: &Options) -> Result<BTreeMap<String, String>> {
    let store = options.plugin_store_root.as_deref().unwrap();
    let enabled = selected(options)?;
    let (packages, warnings) = PluginPackage::open_latest(all_versioned_package_roots(store)?);
    assert!(warnings.is_empty(), "{warnings:?}");
    let mut expected = BTreeMap::new();
    for bytes in BUNDLED_DEFAULT_PLUGIN
        .into_iter()
        .chain(BUNDLED_OFFICIAL_PLUGINS.iter().map(|(_, b)| *b))
    {
        let info = inspect_local_archive(store, bytes)?;
        let id = &info.plugin_id;
        let package = packages.iter().find(|p| &p.manifest().id == id).unwrap();
        assert_eq!(package.manifest().version, info.version, "{id}");
        let record: InstallationRecord = serde_json::from_slice(&fs::read(
            store
                .join("records")
                .join(id)
                .join(format!("{}.json", info.version)),
        )?)?;
        assert!(record.is_official());
        assert_eq!(record.artifact_sha256, info.artifact_sha256);
        let requires_small = package.manifest().kind == PluginKind::Instrument
            && id != "org.rackforge.rf-soundfonts";
        if requires_small || package.root().join("metadata/small.json").is_file() {
            let symbol = small_symbols::load(package.root(), id);
            assert!(
                small_symbols::load_interface(package.root(), id, &symbol).is_some(),
                "{id}"
            );
        }
        if plugin_is_enabled(store, id)? {
            expected.insert(id.clone(), info.version);
        }
    }
    assert_eq!(packages.len(), BUNDLED_OFFICIAL_PLUGINS.len() + 1);
    assert_eq!(enabled, expected);
    Ok(enabled)
}

#[test]
#[ignore = "requires the pinned Standard bundle"]
fn clean_install_and_offline_retry() -> Result<()> {
    let root = tempfile::tempdir()?;
    let setup = options(root.path())?;
    install_bundled_official_plugins(&setup)?;
    let original = verify_standard(&setup)?;
    assert_eq!(original.len(), BUNDLED_OFFICIAL_PLUGINS.len() + 1);
    assert!(original.contains_key("org.rackforge.rf-8"));
    let store = setup.plugin_store_root.as_deref().unwrap();
    set_plugin_enabled(store, ORGAN, false)?;
    let restart = options(root.path())?;
    install_bundled_official_plugins(&restart)?;
    let active = verify_standard(&restart)?;
    assert_eq!(active.len(), original.len() - 1);
    assert!(!active.contains_key(ORGAN));
    Ok(())
}

#[test]
#[ignore = "requires Standard and RACKFORGE_PREVIOUS_PACKAGES from a verified release"]
fn migrate_previous_distribution_and_restore_previous_store() -> Result<()> {
    let previous =
        PathBuf::from(std::env::var_os("RACKFORGE_PREVIOUS_PACKAGES").expect("previous packages"));
    let root = tempfile::tempdir()?;
    let setup = options(root.path())?;
    let store = setup.plugin_store_root.as_deref().unwrap();
    let snapshot = root.path().join("previous-store");
    let mut previous_count = 0;
    // Recreate both stores from verified archives, keeping the rollback copy offline.
    for entry in fs::read_dir(previous)? {
        let file = entry?.path();
        if file.extension().is_none_or(|e| e != "rfplugin") {
            continue;
        }
        let bytes = fs::read(file)?;
        previous_count += 1;
        for target in [store, snapshot.as_path()] {
            let installed = install_official_archive(target, &bytes)?;
            let id = installed.record.plugin_id;
            set_plugin_enabled(target, &id, id != ORGAN)?;
        }
    }
    let marker = root.path().join("state/bundled-default-initialized");
    fs::create_dir_all(marker.parent().unwrap())?;
    fs::write(marker, b"1")?;
    let user = setup.data_root.join("user-program.json");
    fs::create_dir_all(&setup.data_root)?;
    fs::write(&user, b"{}")?;
    let old = selected(&setup)?;
    assert_eq!(old.len() + 1, previous_count);
    assert!(old.contains_key(GRAND));
    assert!(!old.contains_key(ORGAN));
    install_bundled_official_plugins(&setup)?;
    let active = verify_standard(&setup)?;
    assert_ne!(
        old, active,
        "the migration fixture must change the selected packages"
    );
    assert!(active.contains_key(GRAND));
    assert_eq!(active.len(), BUNDLED_OFFICIAL_PLUGINS.len());
    assert!(!active.contains_key(ORGAN));
    for (id, version) in &old {
        PluginPackage::open(store.join("packages").join(id).join(version))?;
    }
    fs::rename(store, root.path().join("candidate-store"))?;
    fs::rename(snapshot, store)?;
    assert_eq!(selected(&options(root.path())?)?, old);
    assert_eq!(fs::read(user)?, b"{}");
    Ok(())
}
