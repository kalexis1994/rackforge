//! The declarative controller packages RackForge ships.
//!
//! Each one lives in `hardware/controllers/catalog/<family>/<model>/` beside
//! the `SOURCES.md` that says where every value came from: the
//! manufacturer's documentation, never a guess. They are compiled in, so
//! every host -- the appliance's controller host, the desktop, Android --
//! installs the same set, as RackForge's own, on start.
//!
//! A package only names a controller's controls and what they mean by
//! default; it has no driver and cannot own a screen, so it is safe to have
//! installed for hardware the player does not own: it attaches only when a
//! MIDI port it matches appears.

use rackforge_controller_package::{
    CONTROLLER_MANIFEST_FILE, ControllerPackageManifest, PackageStore, PackageTrust,
    stamp_bundled_manifest,
};
use std::fs;
use std::path::Path;

/// Uninstalled package templates offered by this build. Installed packages
/// are always discovered independently, including in a host-only build.
pub const PROCESS_MANIFESTS: &[&str] = &[
    #[cfg(feature = "bundled-controller")]
    include_str!(
        "../../../hardware/controllers/arturia-keylab-essential-mk3/package/rackforge-controller.toml"
    ),
];

#[cfg(feature = "desktop-host")]
pub fn little_fallback()
-> Option<&'static dyn rackforge_surface_runtime::little_adapter::LittleAdapter> {
    #[cfg(feature = "desktop-compat")]
    {
        Some(&bundled_driver::little_display::StockAdapter)
    }
    #[cfg(not(feature = "desktop-compat"))]
    {
        None
    }
}

/// One shipped package: where it lives in the catalog, and its manifest.
pub struct BundledController {
    pub path: &'static str,
    pub manifest: &'static str,
}

macro_rules! bundled {
    ($($path:literal),* $(,)?) => {
        &[$(BundledController {
            path: $path,
            manifest: include_str!(concat!(
                "../../../hardware/controllers/catalog/",
                $path,
                "/rackforge-controller.toml"
            )),
        }),*]
    };
}

/// Every package the catalog ships.
pub const BUNDLED: &[BundledController] = bundled![
    "novation-launchkey-mk3/25",
    "novation-launchkey-mk3/37",
    "novation-launchkey-mk3/49",
    "novation-launchkey-mk3/61",
    "novation-launchkey-mk3/88",
    "novation-launchkey-mini-mk3",
    "novation-launchkey-mk4/25",
    "novation-launchkey-mk4/37",
    "novation-launchkey-mk4/49",
    "novation-launchkey-mk4/61",
    "novation-launchkey-mini-mk4/25",
    "novation-launchkey-mini-mk4/37",
    "novation-launch-control-xl",
    "novation-launch-control-xl-3",
    "novation-flkey/mini",
    "novation-flkey/37",
    "novation-flkey/49",
    "novation-flkey/61",
    "novation-flkey-2/mini-25",
    "novation-flkey-2/37",
    "novation-flkey-2/49",
    "novation-flkey-2/61",
    "m-audio-oxygen-pro/25",
    "m-audio-oxygen-pro/49",
    "m-audio-oxygen-pro/61",
    "m-audio-hammer-88-pro",
    "m-audio-oxygen-pro-mini",
    "m-audio-oxygen-mkv/25",
    "m-audio-oxygen-mkv/49",
    "m-audio-oxygen-mkv/61",
    "m-audio-keystation-mk3/49",
    "m-audio-keystation-mk3/61",
    "m-audio-keystation-mk3/88",
    "akai-mpk-mini-mk3",
    "akai-mpk-mini-plus",
    "akai-mpk-mini-iv",
    "akai-mpk2/225",
    "akai-mpk2/249",
    "akai-mpk2/261",
    "akai-mpk-mini-play-mk3",
    "akai-apc-key-25-mk2",
    "akai-apc-mini-mk2",
    "akai-mpd218",
    "akai-apc40-mk2",
    "korg-nanokontrol2",
    "arturia-minilab-3",
    "arturia-minilab-37",
    "arturia-keylab-mkii/49",
    "arturia-keylab-mkii/61",
    "arturia-keylab-mkii/88",
    "arturia-keylab-essential",
    "arturia-keylab-mk3",
    "arturia-beatstep",
    "arturia-minilab-mkii",
    "akai-mpk-mini-mkii",
    "alesis-v",
    "akai-lpd8/lpd8",
    "akai-lpd8/lpd8-mk2",
    "novation-launchkey-mk2",
    "novation-launchkey-mini-mk2",
    "novation-launch-control",
    "novation-launch-control-3",
    "novation-sl-mkiii",
];

/// What installing the catalog did with one package.
#[derive(Debug)]
pub enum BundledInstall {
    Installed { id: String, version: String },
    Current { id: String },
    Failed { path: &'static str, error: String },
}

/// Installs every catalog package into the controller store at `root` as
/// RackForge's own, skipping the ones already installed at the same
/// version. A package that fails costs that package only.
///
/// The version each is installed under carries a digest of its manifest
/// (`+bundled.<digest>`), so a corrected manifest reaches players even when
/// its written version did not change.
pub fn install_bundled(root: &Path) -> Vec<BundledInstall> {
    let store = PackageStore::new(root);
    let installed = store.list().unwrap_or_default();
    let staging_root = root.join("staging").join("catalog");
    let results = BUNDLED
        .iter()
        .map(|bundled| {
            install_one(bundled, &store, &installed, &staging_root).unwrap_or_else(|error| {
                BundledInstall::Failed {
                    path: bundled.path,
                    error,
                }
            })
        })
        .collect();
    let _ = fs::remove_dir_all(&staging_root);
    results
}

fn install_one(
    bundled: &BundledController,
    store: &PackageStore,
    installed: &[rackforge_controller_package::InstalledController],
    staging_root: &Path,
) -> Result<BundledInstall, String> {
    let manifest_text =
        stamp_bundled_manifest(bundled.manifest, &[]).map_err(|error| error.to_string())?;
    let manifest: ControllerPackageManifest =
        toml::from_str(&manifest_text).map_err(|error| error.to_string())?;
    if installed.iter().any(|controller| {
        controller.record.id == manifest.id && controller.record.version == manifest.version
    }) {
        return Ok(BundledInstall::Current { id: manifest.id });
    }
    let staging = staging_root.join(&manifest.id);
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|error| error.to_string())?;
    }
    fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
    fs::write(staging.join(CONTROLLER_MANIFEST_FILE), &manifest_text)
        .map_err(|error| error.to_string())?;
    let result = store
        .install_directory(&staging, PackageTrust::Official)
        .map_err(|error| error.to_string())?;
    Ok(BundledInstall::Installed {
        id: result.record.id,
        version: result.record.version,
    })
}

/// Installs the catalog and says what it did, one line per change, for
/// hosts that log to standard output.
pub fn install_bundled_and_report(root: &Path) {
    for result in install_bundled(root) {
        match result {
            BundledInstall::Installed { id, version } => {
                println!("CATALOG_CONTROLLER_INSTALLED id={id} version={version}");
            }
            BundledInstall::Current { .. } => {}
            BundledInstall::Failed { path, error } => {
                eprintln!("CATALOG_CONTROLLER_FAILED path={path} error={error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rackforge_controller_package::{DriverRuntimeKind, IdentityReply};
    use std::path::PathBuf;

    struct TempRoot(PathBuf);

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_root(name: &str) -> TempRoot {
        let path = std::env::temp_dir().join(format!(
            "rackforge-controller-catalog-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        TempRoot(path)
    }

    fn installed_store(name: &str) -> (TempRoot, PackageStore) {
        let root = temp_root(name);
        for result in install_bundled(&root.0) {
            if let BundledInstall::Failed { path, error } = result {
                panic!("{path}: {error}");
            }
        }
        let store = PackageStore::new(&root.0);
        (root, store)
    }

    fn reply(hex: &str) -> IdentityReply {
        let bytes: Vec<u8> = hex
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect();
        IdentityReply::parse(&bytes).expect("a well-formed Identity Reply")
    }

    fn resolved(
        store: &PackageStore,
        port: &str,
        identity: Option<&IdentityReply>,
    ) -> Option<String> {
        store
            .resolve_identified_input(port, identity)
            .unwrap_or_else(|error| panic!("{port}: {error}"))
            .map(|binding| binding.controller_id)
    }

    #[test]
    fn every_package_is_valid_declarative_and_unique() {
        let mut ids = std::collections::BTreeSet::new();
        for bundled in BUNDLED {
            let stamped = stamp_bundled_manifest(bundled.manifest, &[])
                .unwrap_or_else(|error| panic!("{}: {error}", bundled.path));
            let manifest: ControllerPackageManifest = toml::from_str(&stamped).unwrap();
            assert_eq!(
                manifest.runtime.kind,
                DriverRuntimeKind::DeclarativeV1,
                "{}: the catalog ships no drivers",
                bundled.path
            );
            assert!(
                manifest.id.starts_with("org.rackforge."),
                "{}: RackForge's own id",
                bundled.path
            );
            assert!(ids.insert(manifest.id.clone()), "{} twice", manifest.id);
        }
    }

    #[test]
    fn installing_twice_changes_nothing_the_second_time() {
        let (root, _store) = installed_store("idempotent");
        for result in install_bundled(&root.0) {
            assert!(
                matches!(result, BundledInstall::Current { .. }),
                "{result:?}"
            );
        }
    }

    /// Every size answers with its documented Identity Reply
    /// (Programmer's Reference v1 p4) and is told apart by it; the DAW
    /// interface and the FLkey are never claimed, and the Launchkey Mini
    /// goes to its own package.
    #[test]
    fn a_launchkey_mk3_is_known_by_its_identity_reply() {
        let (_root, store) = installed_store("launchkey-mk3");
        for (size, dev_type) in [
            ("25", "34"),
            ("37", "35"),
            ("49", "36"),
            ("61", "37"),
            ("88", "40"),
        ] {
            let identity = reply(&format!(
                "F0 7E 00 06 02 00 20 29 {dev_type} 01 00 00 01 02 03 04 F7"
            ));
            let expected = format!("org.rackforge.novation-launchkey-mk3-{size}");
            // The port names below are how the systems are known to name the
            // two interfaces; Novation documents the interfaces, not these
            // names (see SOURCES.md). The matcher must hold for all of them.
            for port in [
                format!("Launchkey MK3 {size}"),
                format!("Launchkey MK3 {size}:Launchkey MK3 {size} LKMK3 MIDI Out 24:0"),
                format!("Launchkey MK3 {size} · Launchkey MK3 {size} LKMK3 MIDI Out"),
            ] {
                assert_eq!(
                    resolved(&store, &port, Some(&identity)).as_deref(),
                    Some(expected.as_str()),
                    "{port}"
                );
            }
            for port in [
                format!("MIDIIN2 (Launchkey MK3 {size})"),
                format!("Launchkey MK3 {size}:Launchkey MK3 {size} LKMK3 DAW Out 24:1"),
            ] {
                assert_eq!(resolved(&store, &port, Some(&identity)), None, "{port}");
            }
        }
        assert_eq!(
            resolved(
                &store,
                "KL Essential 61 mk3:KL Essential 61 mk3 MIDI 28:0",
                None
            ),
            None
        );
        // An FLkey never reaches a Launchkey MK3 package, whatever else
        // claims it.
        let flkey = resolved(&store, "FLkey 49 MK3", None);
        assert!(
            !flkey
                .as_deref()
                .is_some_and(|id| id.contains("launchkey-mk3")),
            "{flkey:?}"
        );
        for port in [
            "Launchkey Mini MK3 MIDI",
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 1 20:0",
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some("org.rackforge.novation-launchkey-mini-mk3"),
                "{port}: the Mini, not a Launchkey MK3"
            );
        }
    }

    /// The Mini documents no Identity Reply, so its port name alone must
    /// single it out: the MIDI interface on every system, never the DAW
    /// port (User Guide 1.1 p11), and never another Mini generation.
    #[test]
    fn a_launchkey_mini_mk3_is_known_by_its_port_name() {
        let (_root, store) = installed_store("launchkey-mini-mk3");
        let mini = "org.rackforge.novation-launchkey-mini-mk3";
        for port in [
            "Launchkey Mini MK3",
            "Launchkey Mini MK3 MIDI Port",
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 1 20:0",
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 20:0",
            "Launchkey Mini MK3 · Launchkey Mini MK3 MIDI Port",
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(mini),
                "{port}"
            );
        }
        for port in [
            "Launchkey Mini MK3 DAW Port",
            "Launchkey Mini MK3 (DAW Port)",
            "Launchkey Mini MIDI IN2",
            "MIDIIN2 (Launchkey Mini MK3)",
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 2 20:1",
            "MIDIIN2 (Launchkey Mini)",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
        for port in [
            "Launchkey Mini MK4 25 MIDI",
            "Launchkey Mini MK4 37:Launchkey Mini MK4 37 MIDI 1 20:0",
        ] {
            assert_ne!(
                resolved(&store, port, None).as_deref(),
                Some(mini),
                "{port}: a Mini MK4"
            );
        }
    }

    /// The MK4 documents no Identity Reply, but its port names carry the
    /// size ("Launchkey MK4 61 MIDI" on Windows, "Launchkey MK4 49 MIDI Out"
    /// on a Mac, in Novation's FL Studio setup article). Each size claims its
    /// own MIDI interface; the DAW interface and the Minis stay out, and a
    /// name without the size is not guessed.
    #[test]
    fn a_launchkey_mk4_is_known_by_the_size_in_its_port_name() {
        let (_root, store) = installed_store("launchkey-mk4");
        for size in ["25", "37", "49", "61"] {
            let expected = format!("org.rackforge.novation-launchkey-mk4-{size}");
            for port in [
                format!("Launchkey MK4 {size} MIDI"),
                format!("Launchkey MK4 {size} MIDI Out"),
                format!("Launchkey MK4 {size}:Launchkey MK4 {size} MIDI 1 25:0"),
                format!("Launchkey MK4 {size}:Launchkey MK4 {size} MIDI 20:0"),
            ] {
                assert_eq!(
                    resolved(&store, &port, None).as_deref(),
                    Some(expected.as_str()),
                    "{port}"
                );
            }
            for port in [
                format!("MIDIIN2 (Launchkey MK4 {size} MIDI)"),
                format!("Launchkey MK4 {size} MIDI (Port 2)"),
                format!("Launchkey MK4 {size} DAW Out"),
                format!("Launchkey MK4 {size}:Launchkey MK4 {size} MIDI 2 25:1"),
            ] {
                assert_eq!(resolved(&store, &port, None), None, "{port}");
            }
            let mini = format!("Launchkey Mini MK4 {size} MIDI");
            assert_ne!(
                resolved(&store, &mini, None).as_deref(),
                Some(expected.as_str()),
                "{mini}: a Mini"
            );
        }
        for port in ["Launchkey MK4 MIDI", "LKMK4 MIDI"] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
    }

    /// The Mini MK4's port names as Novation's Ableton Live setup article
    /// shows them: Windows ("Launchkey Mini MK4 25 MIDI", its DAW port as
    /// "MIDIIN2 (...)" or "... (Port 2)") and macOS ("Launchkey Mini MK4 37
    /// (MIDI Out)", "(DAW Out)"). Each size claims its own MIDI interface,
    /// and the Launchkey MK4 packages never do.
    #[test]
    fn a_launchkey_mini_mk4_is_known_by_the_size_in_its_port_name() {
        let (_root, store) = installed_store("launchkey-mini-mk4");
        for size in ["25", "37"] {
            let expected = format!("org.rackforge.novation-launchkey-mini-mk4-{size}");
            for port in [
                format!("Launchkey Mini MK4 {size} MIDI"),
                format!("Launchkey Mini MK4 {size} (MIDI Out)"),
                format!("Launchkey Mini MK4 {size}:Launchkey Mini MK4 {size} MIDI 1 20:0"),
                format!("Launchkey Mini MK4 {size}:Launchkey Mini MK4 {size} MIDI 20:0"),
            ] {
                assert_eq!(
                    resolved(&store, &port, None).as_deref(),
                    Some(expected.as_str()),
                    "{port}"
                );
            }
            for port in [
                format!("MIDIIN2 (Launchkey Mini MK4 {size} MIDI)"),
                format!("Launchkey Mini MK4 {size} MIDI (Port 2)"),
                format!("Launchkey Mini MK4 {size} (DAW Out)"),
                format!("Launchkey Mini MK4 {size}:Launchkey Mini MK4 {size} MIDI 2 20:1"),
            ] {
                assert_eq!(resolved(&store, &port, None), None, "{port}");
            }
        }
        for port in [
            "LKMK4 MIDI",
            "MIDIIN2 (LKMK4 MIDI)",
            "Launchkey Mini MK4 MIDI",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
    }

    /// The Launch Control XL's one MIDI port is "Launch Control XL", with the
    /// device ID after it from ID 2 on (Programmer's Reference v2 p3). Its
    /// second interface and the plain Launch Control are never claimed, and
    /// the Launch Control XL 3 ("LCXL3 1 MIDI") goes to its own package.
    #[test]
    fn a_launch_control_xl_is_known_by_its_port_name() {
        let (_root, store) = installed_store("launch-control-xl");
        let xl = "org.rackforge.novation-launch-control-xl";
        for port in [
            "Launch Control XL",
            "Launch Control XL 2",
            "Launch Control XL:Launch Control XL MIDI 1 20:0",
            "Launch Control XL:Launch Control XL MIDI 20:0",
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), Some(xl), "{port}");
        }
        for port in [
            "MIDIIN2 (Launch Control XL)",
            "Launch Control XL (HUI)",
            "Launch Control XL:Launch Control XL MIDI 2 20:1",
            "LCXL3 1 MIDI (Port 2)",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
        // The first Launch Control has its own package.
        assert_ne!(
            resolved(&store, "Launch Control", None).as_deref(),
            Some(xl)
        );
        assert_ne!(
            resolved(&store, "LCXL3 1 MIDI", None).as_deref(),
            Some(xl),
            "an XL 3"
        );
    }

    /// The Launch Control XL 3's MIDI interface as Novation's Ableton Live
    /// setup article shows it: "LCXL3 1 MIDI" on Windows, "LCXL3 1 (MIDI
    /// Out)" on macOS, the number being the device ID. Its DAW interface,
    /// the Launch Control 3 ("LC3 1 MIDI") and the XL MK1/MK2 stay out.
    #[test]
    fn a_launch_control_xl_3_is_known_by_its_port_name() {
        let (_root, store) = installed_store("launch-control-xl-3");
        let xl3 = "org.rackforge.novation-launch-control-xl-3";
        for port in [
            "LCXL3 1 MIDI",
            "LCXL3 2 MIDI",
            "LCXL3 1 (MIDI Out)",
            "LCXL3 1:LCXL3 1 MIDI 1 20:0",
            "LCXL3 1:LCXL3 1 MIDI 20:0",
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), Some(xl3), "{port}");
        }
        for port in [
            "LCXL3 1 MIDI (Port 2)",
            "MIDIIN2 (LCXL3 1 MIDI)",
            "LCXL3 1 (DAW Out)",
            "LCXL3 1:LCXL3 1 MIDI 2 20:1",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
        // The Launch Control 3 has its own package.
        assert_ne!(resolved(&store, "LC3 1 MIDI", None).as_deref(), Some(xl3));
        assert_ne!(
            resolved(&store, "Launch Control XL", None).as_deref(),
            Some(xl3),
            "an XL MK2"
        );
        // Its 24 encoders, 8 faders and 16 buttons never play.
        let binding = store
            .resolve_identified_input("LCXL3 1 MIDI", None)
            .unwrap()
            .unwrap();
        assert_eq!(binding.held_controls.len(), 48);
    }

    /// The first FLkey generation's MIDI interface as its user guides show
    /// it ("FLkey Mini MIDI Out", "FLkey 61 FLkey MIDI Out"). Each model
    /// claims its own; the DAW interface, the FLkey 2 ("FLkey MK2 49 MIDI
    /// Out") and the Launchkeys stay out.
    #[test]
    fn an_flkey_is_known_by_the_model_in_its_port_name() {
        let (_root, store) = installed_store("flkey");
        for (model, port) in [
            ("mini", "FLkey Mini MIDI Out"),
            ("mini", "FLkey Mini"),
            ("37", "FLkey 37 FLkey MIDI Out"),
            ("37", "FLkey 37"),
            ("49", "FLkey 49 FLkey MIDI Out"),
            ("49", "FLkey 49:FLkey 49 MIDI 1 20:0"),
            ("61", "FLkey 61 FLkey MIDI Out"),
            ("61", "FLkey 61:FLkey 61 MIDI 20:0"),
        ] {
            let expected = format!("org.rackforge.novation-flkey-{model}");
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(expected.as_str()),
                "{port}"
            );
        }
        for port in [
            "FLkey Mini DAW Out",
            "FLkey 37 FLkey DAW Out",
            "MIDIIN2 (FLkey 49)",
            "FLkey 61 (Port 2)",
            "FLkey 61:FLkey 61 MIDI 2 20:1",
            "FLkey MIDI Out",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
    }

    /// The FLkey 2's MIDI interface as its user guides show it ("FLkey Mini
    /// MK2 25 MIDI Out", "FLkey MK2 61 MIDI Out"). Each model claims its own,
    /// and neither generation claims the other's.
    #[test]
    fn an_flkey_2_is_known_by_the_model_in_its_port_name() {
        let (_root, store) = installed_store("flkey-2");
        for (model, port) in [
            ("mini-25", "FLkey Mini MK2 25 MIDI Out"),
            ("37", "FLkey MK2 37 MIDI Out"),
            ("49", "FLkey MK2 49 MIDI Out"),
            ("61", "FLkey MK2 61 MIDI Out"),
            ("61", "FLkey MK2 61:FLkey MK2 61 MIDI 20:0"),
        ] {
            let expected = format!("org.rackforge.novation-flkey-2-{model}");
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(expected.as_str()),
                "{port}"
            );
        }
        for port in [
            "FLkey Mini MK2 25 DAW Out",
            "FLkey MK2 37 DAW Out",
            "MIDIIN2 (FLkey MK2 49 MIDI)",
            "FLkey MK2 61 MIDI (Port 2)",
            "FLkey MK2 61:FLkey MK2 61 MIDI 2 20:1",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
        for (port, first) in [
            ("FLkey 61 FLkey MIDI Out", "org.rackforge.novation-flkey-61"),
            ("FLkey Mini MIDI Out", "org.rackforge.novation-flkey-mini"),
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(first),
                "{port}"
            );
        }
    }

    /// An Oxygen Pro is read on its third port, the one Ableton's and
    /// Bitwig's scripts read (User Guide v1.1 p110), and is put in their
    /// mode there; its other ports, the Mini and the Oxygen MKV are not its.
    #[test]
    fn an_oxygen_pro_is_read_and_set_up_on_its_third_port() {
        let (_root, store) = installed_store("oxygen-pro");
        for (size, port) in [
            ("25", "MIDIIN3 (Oxygen Pro 25)"),
            ("49", "MIDIIN3 (Oxygen Pro 49)"),
            ("49", "Oxygen Pro 49 Mackie/HUI"),
            ("61", "Oxygen Pro 61:Oxygen Pro 61 Mackie/HUI 24:2"),
        ] {
            let expected = format!("org.rackforge.m-audio-oxygen-pro-{size}");
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(expected.as_str()),
                "{port}"
            );
        }
        for port in [
            "Oxygen Pro 49",
            "Oxygen Pro 49 USB MIDI",
            "MIDIIN2 (Oxygen Pro 49)",
            "Oxygen Pro 49 MIDI DIN",
            "MIDIIN4 (Oxygen Pro 49)",
            "Oxygen Pro 49 EDITOR",
            "MIDIIN3 (Oxygen 49 MKV)",
            "Hammer 88 Pro",
            "MIDIIN2 (Hammer 88 Pro)",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
        // The Hammer 88 Pro and the Oxygen Pro Mini run the Oxygen Pro's
        // scripts: each its own package, on its own third port.
        for (port, expected) in [
            (
                "MIDIIN3 (Hammer 88 Pro)",
                "org.rackforge.m-audio-hammer-88-pro",
            ),
            (
                "Hammer 88 Pro Mackie/HUI",
                "org.rackforge.m-audio-hammer-88-pro",
            ),
            (
                "MIDIIN3 (Oxygen Pro Mini)",
                "org.rackforge.m-audio-oxygen-pro-mini",
            ),
            (
                "Oxygen Pro Mini:Oxygen Pro Mini Mackie/HUI 24:2",
                "org.rackforge.m-audio-oxygen-pro-mini",
            ),
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(expected),
                "{port}"
            );
        }
        for port in ["Oxygen Pro Mini USB MIDI", "Oxygen Pro Mini Editor"] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }

        let oxygen = store
            .resolve_identified_input("MIDIIN3 (Oxygen Pro 49)", None)
            .unwrap()
            .unwrap();
        let mode = |command: u8, value: u8| {
            vec![
                0xf0, 0x00, 0x01, 0x05, 0x7f, 0x00, 0x00, command, 0x00, 0x01, value, 0xf7,
            ]
        };
        assert_eq!(
            oxygen.setup_messages,
            vec![mode(0x6d, 2), mode(0x6e, 2), mode(0x6e, 7)]
        );
        let setup = oxygen.setup_output.as_ref().unwrap();
        let pick = |input: &str, outputs: &[&str]| {
            let outputs = outputs
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>();
            rackforge_controller_package::setup_output_port(setup, input, &outputs)
        };
        assert_eq!(
            pick(
                "MIDIIN3 (Oxygen Pro 49)",
                &[
                    "Oxygen Pro 49",
                    "MIDIOUT2 (Oxygen Pro 49)",
                    "MIDIOUT3 (Oxygen Pro 49)",
                    "MIDIOUT4 (Oxygen Pro 49)"
                ]
            )
            .as_deref(),
            Some("MIDIOUT3 (Oxygen Pro 49)")
        );
        assert_eq!(
            pick(
                "Oxygen Pro 49 Mackie/HUI",
                &[
                    "Oxygen Pro 49 USB MIDI",
                    "Oxygen Pro 49 MIDI DIN",
                    "Oxygen Pro 49 Mackie/HUI",
                    "Oxygen Pro 49 EDITOR"
                ]
            )
            .as_deref(),
            Some("Oxygen Pro 49 Mackie/HUI")
        );
    }

    /// An Oxygen MKV is read on its second port, the one Ableton's script
    /// reads, and never meets an Oxygen Pro of its size.
    #[test]
    fn an_oxygen_mkv_is_read_on_its_second_port() {
        let (_root, store) = installed_store("oxygen-mkv");
        for (size, port) in [
            ("25", "MIDIIN2 (Oxygen 25 MKV)"),
            ("49", "MIDIIN2 (Oxygen 49 MKV)"),
            ("49", "Oxygen 49 MKV Mackie/HUI"),
            ("61", "Oxygen 61 DAW"),
        ] {
            let expected = format!("org.rackforge.m-audio-oxygen-mkv-{size}");
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(expected.as_str()),
                "{port}"
            );
        }
        for port in ["Oxygen 49 MKV", "Oxygen 49 MKV USB MIDI"] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
        assert_eq!(
            resolved(&store, "MIDIIN3 (Oxygen Pro 49)", None).as_deref(),
            Some("org.rackforge.m-audio-oxygen-pro-49")
        );
        let mkv = store
            .resolve_identified_input("MIDIIN2 (Oxygen 49 MKV)", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            mkv.setup_messages[0],
            vec![
                0xf0, 0x00, 0x01, 0x05, 0x7f, 0x00, 0x00, 0x6d, 0x00, 0x01, 0x00, 0xf7
            ]
        );
    }

    /// A Keystation MK3 is read on its first port, by the size and the MK3
    /// in its name; its second port, the Mini 32 and older generations are
    /// not its.
    #[test]
    fn a_keystation_mk3_is_known_by_the_size_in_its_port_name() {
        let (_root, store) = installed_store("keystation-mk3");
        for (size, port) in [
            ("49", "Keystation 49 MK3"),
            ("61", "Keystation 61 MK3:Keystation 61 MK3 MIDI 1 24:0"),
            ("88", "Keystation 88 MK3"),
        ] {
            let expected = format!("org.rackforge.m-audio-keystation-{size}-mk3");
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some(expected.as_str()),
                "{port}"
            );
        }
        for port in [
            "MIDIIN2 (Keystation 49 MK3)",
            "Keystation 49 MK3 (Port 2)",
            "Keystation 61 MK3:Keystation 61 MK3 MIDI 2 24:1",
            "Keystation Mini 32 MK3",
            "Keystation 49 II",
            "Keystation 88 II",
        ] {
            assert_eq!(resolved(&store, port, None), None, "{port}");
        }
    }

    /// An MPK mini mk3 is known by "MPK mini 3" on every system; its sisters
    /// -- the first MPK mini, the mk2, Plus, IV and Play -- are not it.
    #[test]
    fn an_mpk_mini_mk3_is_known_by_its_port_name() {
        let (_root, store) = installed_store("mpk-mini-mk3");
        for port in [
            "MPK mini 3",
            "MPK mini 3:MPK mini 3 MIDI 1 20:0",
            "MPK mini 3 MIDI 1",
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some("org.rackforge.akai-mpk-mini-mk3"),
                "{port}"
            );
        }
        for port in [
            "MPK mini",
            "MPKmini2",
            "MPK mini Plus",
            "MPK mini Plus MIDI 1",
            "MPK mini IV MIDI Port",
            "MIDIIN2 (MPK mini IV)",
            "MPK mini Play mk3",
        ] {
            assert_ne!(
                resolved(&store, port, None).as_deref(),
                Some("org.rackforge.akai-mpk-mini-mk3"),
                "{port}"
            );
        }
    }

    /// An MPK mini Plus is read on its first port on every system; its
    /// 5-pin MIDI port and the MPK mini Plus II are not it.
    #[test]
    fn an_mpk_mini_plus_is_read_on_its_first_port() {
        let (_root, store) = installed_store("mpk-mini-plus");
        for port in [
            "MPK mini Plus",
            "MPK mini Plus Port 1",
            "MPK mini Plus Puerto 1",
            "MPK mini Plus:MPK mini Plus MIDI 1 20:0",
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some("org.rackforge.akai-mpk-mini-plus"),
                "{port}"
            );
        }
        for port in [
            "MIDIIN2 (MPK mini Plus)",
            "MPK mini Plus Port 2",
            "MPK mini Plus Anschluss 2",
            "MPK mini Plus:MPK mini Plus MIDI 2 20:1",
            "MPK mini Plus II MIDI Port",
            "MIDIIN2 (MPK mini Plus II)",
            "MPK mini 3",
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                (port == "MPK mini 3").then_some("org.rackforge.akai-mpk-mini-mk3"),
                "{port}"
            );
        }
    }

    /// An MPK mini IV is read on its DAW port, where its knobs turn, and is
    /// put in its DAW preset there; its other ports are not it.
    #[test]
    fn an_mpk_mini_iv_is_read_on_its_daw_port() {
        let (_root, store) = installed_store("mpk-mini-iv");
        for port in [
            "MPK mini IV DAW Port",
            "MPK mini IV:MPK mini IV MPK mini IV DAW Por 24:1",
            "MIDIIN2 (MPK mini IV)",
        ] {
            assert_eq!(
                resolved(&store, port, None).as_deref(),
                Some("org.rackforge.akai-mpk-mini-iv"),
                "{port}"
            );
        }
        for port in [
            "MPK mini IV MIDI Port",
            "MPK mini IV Plugin Port",
            "MPK mini IV",
            "MPK mini Plus II DAW Port",
            "MIDIIN2 (MPK mini Plus II)",
        ] {
            assert_ne!(
                resolved(&store, port, None).as_deref(),
                Some("org.rackforge.akai-mpk-mini-iv"),
                "{port}"
            );
        }
        let iv = store
            .resolve_identified_input("MPK mini IV DAW Port", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            iv.setup_messages,
            vec![vec![0xf0, 0x47, 0x7f, 0x5d, 0x2d, 0x00, 0x00, 0xf7]]
        );
    }

    /// An MPK2 keyboard is read on its Port A on every system; its Port B,
    /// 5-pin MIDI and Remote ports are not it, and the sizes never meet.
    #[test]
    fn an_mpk2_is_read_on_its_port_a() {
        let (_root, store) = installed_store("mpk2");
        for size in ["225", "249", "261"] {
            let expected = format!("org.rackforge.akai-mpk{size}");
            for port in [
                format!("MPK{size}"),
                format!("MPK{size} Port A"),
                format!("MPK{size}:MPK{size} MIDI 1 20:0"),
            ] {
                assert_eq!(
                    resolved(&store, &port, None).as_deref(),
                    Some(expected.as_str()),
                    "{port}"
                );
            }
            for port in [
                format!("MIDIIN2 (MPK{size})"),
                format!("MIDIIN3 (MPK{size})"),
                format!("MIDIIN4 (MPK{size})"),
                format!("MPK{size} Port B"),
                format!("MPK{size} MIDI"),
                format!("MPK{size} Remote"),
                format!("MPK{size}:MPK{size} MIDI 2 20:1"),
                format!("MPK{size}:MPK{size} MIDI 4 20:3"),
            ] {
                assert_eq!(resolved(&store, &port, None), None, "{port}");
            }
        }
    }

    /// Akai's MPK mini Play mk3, APC Key 25 mk2, APC mini mk2, MPD218 and APC40
    /// mkII
    /// are each read on the port their controls speak on, and never take a
    /// sister's or their own keys' port.
    #[test]
    fn akai_controllers_are_read_on_their_control_ports() {
        let (_root, store) = installed_store("akai-controllers");
        for (port, expected) in [
            (
                "MPK mini Play mk3",
                Some("org.rackforge.akai-mpk-mini-play-mk3"),
            ),
            (
                "MPK mini Play mk3 MIDI 1",
                Some("org.rackforge.akai-mpk-mini-play-mk3"),
            ),
            ("MPK mini 3", Some("org.rackforge.akai-mpk-mini-mk3")),
            (
                "APC Key 25 mk2 Control",
                Some("org.rackforge.akai-apc-key-25-mk2"),
            ),
            (
                "MIDIIN2 (APC Key 25 mk2)",
                Some("org.rackforge.akai-apc-key-25-mk2"),
            ),
            ("APC Key 25 mk2 Keys", None),
            ("APC Key 25 mk2", None),
            ("APC Key 25", None),
            (
                "APC mini mk2 Control",
                Some("org.rackforge.akai-apc-mini-mk2"),
            ),
            (
                "APC Mini mk2:APC Mini mk2 Control 24:0",
                Some("org.rackforge.akai-apc-mini-mk2"),
            ),
            ("APC mini mk2", Some("org.rackforge.akai-apc-mini-mk2")),
            ("APC mini mk2 Notes", None),
            ("MIDIIN2 (APC mini mk2)", None),
            ("APC MINI", None),
            ("MPD218", Some("org.rackforge.akai-mpd218")),
            ("MPD226", None),
            ("APC40 mkII", Some("org.rackforge.akai-apc40-mk2")),
            ("Akai APC40 MkII", Some("org.rackforge.akai-apc40-mk2")),
            (
                "APC40 mkII:APC40 mkII MIDI 1 24:0",
                Some("org.rackforge.akai-apc40-mk2"),
            ),
            ("Akai APC40", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        // Shift is the Fn button of each APC.
        for id in [
            "org.rackforge.akai-apc-key-25-mk2",
            "org.rackforge.akai-apc-mini-mk2",
            "org.rackforge.akai-apc40-mk2",
        ] {
            let manifest = BUNDLED
                .iter()
                .map(|bundled| {
                    toml::from_str::<ControllerPackageManifest>(bundled.manifest).unwrap()
                })
                .find(|manifest| manifest.id == id)
                .unwrap();
            assert_eq!(manifest.modifier_input().unwrap().id, "shift", "{id}");
        }
    }

    /// Korg's controllers are read on their input by the model in its name,
    /// and a sister -- the first of a line, a Studio -- is never taken.
    #[test]
    fn korg_controllers_are_known_by_the_model_in_their_port_names() {
        let (_root, store) = installed_store("korg-controllers");
        for (port, expected) in [
            (
                "nanoKONTROL2 SLIDER/KNOB",
                Some("org.rackforge.korg-nanokontrol2"),
            ),
            (
                "nanoKONTROL2 1 SLIDER/KNOB",
                Some("org.rackforge.korg-nanokontrol2"),
            ),
            ("nanoKONTROL2", Some("org.rackforge.korg-nanokontrol2")),
            (
                "nanoKONTROL2:nanoKONTROL2 MIDI 1 24:0",
                Some("org.rackforge.korg-nanokontrol2"),
            ),
            (
                "nanoKONTROL2:nanoKONTROL2 _ CTRL 20:0",
                Some("org.rackforge.korg-nanokontrol2"),
            ),
            ("nanoKONTROL", None),
            ("nanoKONTROL Studio", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
    }

    /// The MiniLab 3 and the MiniLab 37 are each read on their MIDI port on
    /// every system, never on the DIN Thru, MCU/HUI, ALV or DAW port, and
    /// never as each other.
    #[test]
    fn the_minilabs_are_read_on_their_midi_ports() {
        let (_root, store) = installed_store("arturia-controllers");
        for (port, expected) in [
            ("Minilab3", Some("org.rackforge.arturia-minilab-3")),
            ("Minilab3 MIDI", Some("org.rackforge.arturia-minilab-3")),
            ("2- Minilab3 MIDI", Some("org.rackforge.arturia-minilab-3")),
            (
                "Minilab3:Minilab3 Minilab3 MIDI 24:0",
                Some("org.rackforge.arturia-minilab-3"),
            ),
            ("MIDIIN2 (Minilab3)", None),
            ("Minilab3 DIN THRU", None),
            ("Minilab3:Minilab3 DINTHRU 24:1", None),
            ("Minilab3 MCU/HUI", None),
            ("Minilab3 ALV", None),
            ("Minilab37 MIDI", Some("org.rackforge.arturia-minilab-37")),
            (
                "2- Minilab37 MIDI",
                Some("org.rackforge.arturia-minilab-37"),
            ),
            (
                "Minilab37:Minilab37 Minilab37 MIDI 24:0",
                Some("org.rackforge.arturia-minilab-37"),
            ),
            ("Minilab37 DAW", None),
            ("Minilab37:Minilab37 Minilab37 DAW 24:1", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
    }

    /// A KeyLab mkII is read on its DAW port on every system, never on its
    /// keys' port, and each size is its own. Its faders, encoders and
    /// buttons never reach an instrument; its pads do.
    #[test]
    fn a_keylab_mkii_is_read_on_its_daw_port_and_holds_its_controls() {
        let (_root, store) = installed_store("keylab-mkii");
        for (port, expected) in [
            (
                "MIDIIN2 (KeyLab mkII 61)",
                Some("org.rackforge.arturia-keylab-mkii-61"),
            ),
            (
                "KeyLab mkII 61 DAW",
                Some("org.rackforge.arturia-keylab-mkii-61"),
            ),
            (
                "KeyLab mkII 49:KeyLab mkII 49 MIDI 2 24:1",
                Some("org.rackforge.arturia-keylab-mkii-49"),
            ),
            (
                "KeyLab mkII 88 DAW",
                Some("org.rackforge.arturia-keylab-mkii-88"),
            ),
            ("KeyLab mkII 61", None),
            ("KeyLab mkII 61 MIDI", None),
            ("KeyLab mkII 61:KeyLab mkII 61 MIDI 1 24:0", None),
            ("KeyLab Essential 61 DAW", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("KeyLab mkII 61 DAW", None)
            .unwrap()
            .unwrap();
        let held = &binding.held_controls;
        assert!(held.contains(&rackforge_controller_api::HeldControl::PitchBend { channel: 8 }));
        assert!(held.contains(&rackforge_controller_api::HeldControl::Note {
            channel: 0,
            note: 94
        }));
        assert!(!held.iter().any(|control| matches!(
            control,
            rackforge_controller_api::HeldControl::Note { channel: 9, .. }
        )));
        // Nine faders, nine encoders, the wheel and 31 buttons.
        assert_eq!(held.len(), 50);
    }

    /// The first KeyLab Essential is read on its DAW port whatever its size:
    /// Windows cuts the port's name before the size. Never on its keys'
    /// port, and neither the mkII nor the Essential mk3 is it.
    #[test]
    fn a_keylab_essential_is_read_on_its_daw_port_whatever_its_size() {
        let (_root, store) = installed_store("keylab-essential");
        for (port, expected) in [
            (
                "MIDIIN2 (Arturia KeyLab Essenti",
                Some("org.rackforge.arturia-keylab-essential"),
            ),
            (
                "Arturia KeyLab Essential 49 DAW In",
                Some("org.rackforge.arturia-keylab-essential"),
            ),
            (
                "Arturia KeyLab Essential 88MID #2",
                Some("org.rackforge.arturia-keylab-essential"),
            ),
            ("Arturia KeyLab Essential 61", None),
            ("Arturia KeyLab Essential 61 MIDI In", None),
            ("Arturia KeyLab Essential 61MID", None),
            ("KL Essential 61 mk3 MIDI", None),
            (
                "KeyLab mkII 61 DAW",
                Some("org.rackforge.arturia-keylab-mkii-61"),
            ),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("Arturia KeyLab Essential 49 DAW In", None)
            .unwrap()
            .unwrap();
        // Nine faders, eight encoders, the wheel and 20 buttons.
        assert_eq!(binding.held_controls.len(), 38);
    }

    /// A KeyLab mk3 of any size is read on its DAW port on every system;
    /// its MIDI port, the KeyLab Essential mk3 and the KeyLab mkII are not it.
    #[test]
    fn a_keylab_mk3_is_read_on_its_daw_port_whatever_its_size() {
        let (_root, store) = installed_store("keylab-mk3");
        for (port, expected) in [
            (
                "MIDIIN2 (KeyLab 49 mk3)",
                Some("org.rackforge.arturia-keylab-mk3"),
            ),
            (
                "2- MIDIIN2 (KeyLab 88 mk3)",
                Some("org.rackforge.arturia-keylab-mk3"),
            ),
            (
                "KeyLab 61 mk3 DAW",
                Some("org.rackforge.arturia-keylab-mk3"),
            ),
            (
                "KeyLab 61 mk3:KeyLab 61 mk3 DAW 16:1",
                Some("org.rackforge.arturia-keylab-mk3"),
            ),
            (
                "KeyLab 49 mk3 KeyLab 49 mk3 DAW",
                Some("org.rackforge.arturia-keylab-mk3"),
            ),
            ("KeyLab 49 mk3", None),
            ("KeyLab 61 mk3 MIDI", None),
            ("KeyLab 49 mk3 KeyLab 49 mk3 MID", None),
            ("KL Essential 61 mk3 MIDI", None),
            ("MIDIIN2 (KL Essential 61 mk3)", None),
            ("KeyLab Essential 61 mk3 MIDI", None),
            (
                "KeyLab mkII 61 DAW",
                Some("org.rackforge.arturia-keylab-mkii-61"),
            ),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("MIDIIN2 (KeyLab 61 mk3)", None)
            .unwrap()
            .unwrap();
        // Nothing on the DAW port plays: 9 encoders, 9 faders, 18 touches,
        // 13 buttons, 8 screen buttons, the main encoder and its press, and
        // the 12 pads of the DAW bank.
        assert_eq!(binding.held_controls.len(), 71);
    }

    /// An SL MkIII is read on its InControl port on every system; its MIDI
    /// and DIN ports, and the SL MkII, are not it.
    #[test]
    fn an_sl_mkiii_is_read_on_its_incontrol_port() {
        let (_root, store) = installed_store("sl-mkiii");
        for (port, expected) in [
            (
                "MIDIIN2 (Novation SL MkIII)",
                Some("org.rackforge.novation-sl-mkiii"),
            ),
            (
                "Novation SL MkIII SL MkIII InControl",
                Some("org.rackforge.novation-sl-mkiii"),
            ),
            (
                "Novation SL MkIII:Novation SL MkIII SL MkIII InCo 24:1",
                Some("org.rackforge.novation-sl-mkiii"),
            ),
            ("Novation SL MkIII", None),
            ("Novation SL MkIII SL MkIII MIDI", None),
            ("MIDIIN3 (Novation SL MkIII)", None),
            ("ZeRO SL MkII MIDI 1", None),
            ("MIDIIN2 (SL MkII)", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("MIDIIN2 (Novation SL MkIII)", None)
            .unwrap()
            .unwrap();
        // Nothing on the InControl port plays: 8 knobs, 8 faders, 24 soft
        // buttons, 21 other buttons and 16 pads.
        assert_eq!(binding.held_controls.len(), 77);
    }

    /// A BeatStep is read on its only port; the BeatStep Pro is not it. Its
    /// knobs never play, its drum pads do.
    #[test]
    fn a_beatstep_is_read_on_its_port_and_its_pads_play() {
        let (_root, store) = installed_store("beatstep");
        for (port, expected) in [
            ("Arturia BeatStep", Some("org.rackforge.arturia-beatstep")),
            (
                "Arturia BeatStep:Arturia BeatStep MIDI 1 24:0",
                Some("org.rackforge.arturia-beatstep"),
            ),
            ("Arturia BeatStep Pro", None),
            ("MIDIIN2 (Arturia BeatStep Pro)", None),
            ("Arturia BeatStep Pro Arturia BeatStepPro", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("Arturia BeatStep", None)
            .unwrap()
            .unwrap();
        // The sixteen knobs are held; the sixteen pads play.
        assert_eq!(binding.held_controls.len(), 16);
    }

    /// The community-sourced packages match their products' ports and no
    /// sister's, and hold nothing: they are keyboards, and their controls
    /// play when nothing maps them.
    #[test]
    fn the_community_packages_are_read_on_their_ports() {
        let (_root, store) = installed_store("community");
        for (port, expected) in [
            (
                "Arturia MiniLab mkII",
                Some("org.rackforge.arturia-minilab-mkii"),
            ),
            (
                "Arturia MiniLab mkII:Arturia MiniLab mkII MIDI 1 20:0",
                Some("org.rackforge.arturia-minilab-mkii"),
            ),
            ("Arturia MiniLab", None),
            ("MPKmini2", Some("org.rackforge.akai-mpk-mini-mkii")),
            (
                "MPKmini2:MPKmini2 MIDI 1 24:0",
                Some("org.rackforge.akai-mpk-mini-mkii"),
            ),
            ("MPK mini", None),
            ("V49", Some("org.rackforge.alesis-v")),
            ("V25:V25 MIDI 1 24:0", Some("org.rackforge.alesis-v")),
            ("V25:V25 MIDI 2 24:1", None),
            ("MIDIIN2 (V49)", None),
            ("V49 MKII", None),
            ("VI49", None),
            ("LPD8", Some("org.rackforge.akai-lpd8")),
            ("LPD8:LPD8 MIDI 1 24:0", Some("org.rackforge.akai-lpd8")),
            ("LPD8 mk2", Some("org.rackforge.akai-lpd8-mk2")),
            (
                "LPD8 mk2:LPD8 mk2 MIDI 1 24:0",
                Some("org.rackforge.akai-lpd8-mk2"),
            ),
            ("LPD8 Wireless", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        for port in ["Arturia MiniLab mkII", "MPKmini2", "V49"] {
            let binding = store.resolve_identified_input(port, None).unwrap().unwrap();
            assert!(binding.held_controls.is_empty(), "{port}");
        }
        // The LPDs have no keys: their knobs are held, their pads play.
        for port in ["LPD8", "LPD8 mk2"] {
            let binding = store.resolve_identified_input(port, None).unwrap().unwrap();
            assert_eq!(binding.held_controls.len(), 8, "{port}");
        }
    }

    /// A Launchkey MK2 of any size is read on its InControl port on every
    /// system, never on its MIDI port; the first Launchkey, the Minis and
    /// the MK3 are not it.
    #[test]
    fn a_launchkey_mk2_is_read_on_its_incontrol_port() {
        let (_root, store) = installed_store("launchkey-mk2");
        for (port, expected) in [
            (
                "MIDIIN2 (Launchkey MIDI)",
                Some("org.rackforge.novation-launchkey-mk2"),
            ),
            (
                "Launchkey MIDI:Launchkey MIDI MIDI 2 24:1",
                Some("org.rackforge.novation-launchkey-mk2"),
            ),
            (
                "LaunchKey InControl",
                Some("org.rackforge.novation-launchkey-mk2"),
            ),
            ("Launchkey MIDI", None),
            ("Launchkey MIDI:Launchkey MIDI MIDI 1 24:0", None),
            ("Launchkey 49 InControl", None),
            ("Launchkey Mini LK Mini InControl", None),
            ("MIDIIN2 (LKMK3 MIDI)", None),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("MIDIIN2 (Launchkey MIDI)", None)
            .unwrap()
            .unwrap();
        // Pots, sliders, their buttons, Track, the transport, InControl.
        assert_eq!(binding.held_controls.len(), 38);
    }

    /// The Launch Control 3 is read on its MIDI interface and put on Mode 8
    /// through its DAW port; the XL 3 and the first Launch Control are not it.
    #[test]
    fn a_launch_control_3_is_read_on_its_midi_port() {
        let (_root, store) = installed_store("launch-control-3");
        let lc3 = "org.rackforge.novation-launch-control-3";
        for (port, expected) in [
            ("LC3 1 MIDI", Some(lc3)),
            ("LC3 2 MIDI", Some(lc3)),
            ("MIDIIN2 (LC3 1 MIDI)", None),
            ("LC3 1 DAW Out", None),
            ("LC3 1:LC3 1 LC3 1 DAW Out 24:1", None),
            (
                "LCXL3 1 MIDI",
                Some("org.rackforge.novation-launch-control-xl-3"),
            ),
            (
                "Launch Control",
                Some("org.rackforge.novation-launch-control"),
            ),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("LC3 1 MIDI", None)
            .unwrap()
            .unwrap();
        // Sixteen encoders and eight buttons.
        assert_eq!(binding.held_controls.len(), 24);
    }

    /// The first Launch Control is read on its one port, whatever its device
    /// ID, and put on factory template 1; the XL, the XL 3 and the Launch
    /// Control 3 are not it. None of its controls plays.
    #[test]
    fn a_launch_control_is_read_on_its_port_and_holds_its_controls() {
        let (_root, store) = installed_store("launch-control");
        for (port, expected) in [
            (
                "Launch Control",
                Some("org.rackforge.novation-launch-control"),
            ),
            (
                "Launch Control 2",
                Some("org.rackforge.novation-launch-control"),
            ),
            (
                "Launch Control:Launch Control MIDI 1 24:0",
                Some("org.rackforge.novation-launch-control"),
            ),
            (
                "Launch Control XL",
                Some("org.rackforge.novation-launch-control-xl"),
            ),
            (
                "LC3 1 MIDI",
                Some("org.rackforge.novation-launch-control-3"),
            ),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
        let binding = store
            .resolve_identified_input("Launch Control", None)
            .unwrap()
            .unwrap();
        // Sixteen knobs, eight pads and four buttons.
        assert_eq!(binding.held_controls.len(), 28);
    }

    /// A Launchkey Mini, first or MK2, is read on its MIDI port, never on
    /// its InControl port; the Mini MK3 and MK4 and the Launchkey MK2 are
    /// not it.
    #[test]
    fn a_launchkey_mini_mk2_is_read_on_its_midi_port() {
        let (_root, store) = installed_store("launchkey-mini-mk2");
        for (port, expected) in [
            (
                "Launchkey Mini",
                Some("org.rackforge.novation-launchkey-mini-mk2"),
            ),
            (
                "Launchkey Mini LK Mini MIDI",
                Some("org.rackforge.novation-launchkey-mini-mk2"),
            ),
            (
                "Launchkey Mini:Launchkey Mini MIDI 1 24:0",
                Some("org.rackforge.novation-launchkey-mini-mk2"),
            ),
            ("MIDIIN2 (Launchkey Mini)", None),
            ("Launchkey Mini MIDI IN2", None),
            ("Launchkey Mini LK Mini InControl", None),
            ("Launchkey Mini:Launchkey Mini MIDI 2 24:1", None),
            (
                "Launchkey Mini MK3 MIDI Port",
                Some("org.rackforge.novation-launchkey-mini-mk3"),
            ),
            (
                "MIDIIN2 (Launchkey MIDI)",
                Some("org.rackforge.novation-launchkey-mk2"),
            ),
        ] {
            assert_eq!(resolved(&store, port, None).as_deref(), expected, "{port}");
        }
    }

    /// The Launch Control XL is put on User Template 1, the template its
    /// package describes, on its own port (Programmer's Reference v2 p8);
    /// the XL 3 on Mode 16, through its DAW port (PR 1.0 p16-17).
    #[test]
    fn a_launch_control_is_put_in_the_mode_its_package_describes() {
        let (_root, store) = installed_store("launch-control-setup");
        let xl = store
            .resolve_identified_input("Launch Control XL", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            xl.on_connect,
            vec![vec![0xf0, 0x00, 0x20, 0x29, 0x02, 0x11, 0x77, 0x00, 0xf7]]
        );
        assert!(xl.setup_messages.is_empty());

        let xl3 = store
            .resolve_identified_input("LCXL3 1 MIDI", None)
            .unwrap()
            .unwrap();
        assert!(xl3.on_connect.is_empty());
        assert_eq!(
            xl3.setup_messages,
            vec![vec![0x9f, 0x0b, 0x7f], vec![0xb6, 0x1e, 0x1d]]
        );
        let setup = xl3.setup_output.as_ref().unwrap();
        let pick = |input: &str, outputs: &[&str]| {
            let outputs = outputs
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>();
            rackforge_controller_package::setup_output_port(setup, input, &outputs)
        };
        // Windows, either driver's name; macOS; two units by their IDs; and
        // never a DIN output.
        assert_eq!(
            pick(
                "LCXL3 1 MIDI",
                &[
                    "LCXL3 1 MIDI",
                    "MIDIOUT2 (LCXL3 1 MIDI)",
                    "MIDIOUT3 (LCXL3 1 MIDI)"
                ]
            )
            .as_deref(),
            Some("MIDIOUT2 (LCXL3 1 MIDI)")
        );
        assert_eq!(
            pick("LCXL3 1 MIDI", &["LCXL3 1 MIDI", "LCXL3 1 MIDI (Port 2)"]).as_deref(),
            Some("LCXL3 1 MIDI (Port 2)")
        );
        assert_eq!(
            pick(
                "LCXL3 2 (MIDI Out)",
                &[
                    "LCXL3 1 (DAW In)",
                    "LCXL3 2 (DAW In)",
                    "LCXL3 2 (To DIN Out)",
                    "LCXL3 2 (To DIN Out 2)"
                ]
            )
            .as_deref(),
            Some("LCXL3 2 (DAW In)")
        );
    }

    /// The Launchkey MK4's Play and Stop send MIDI Start and Stop (PR 3.0
    /// p7), and the Mini's Shift + Play sends Stop: both take the transport.
    #[test]
    fn a_launchkey_mk4_plays_and_stops_the_transport_with_midi_start_and_stop() {
        use rackforge_controller_api::{ButtonPhase, DeclarativeControllerInput, HostActionTarget};
        for path in [
            "novation-launchkey-mk4/25",
            "novation-launchkey-mk4/61",
            "novation-launchkey-mini-mk4/25",
            "novation-launchkey-mini-mk4/37",
        ] {
            let bundled = BUNDLED.iter().find(|bundled| bundled.path == path).unwrap();
            let stamped = stamp_bundled_manifest(bundled.manifest, &[]).unwrap();
            let manifest: ControllerPackageManifest = toml::from_str(&stamped).unwrap();
            let profile = manifest.profile();
            for (message, target) in [
                (0xfa, HostActionTarget::TransportPlay),
                (0xfc, HostActionTarget::TransportStop),
            ] {
                assert_eq!(
                    profile.declarative_input(&[message]),
                    Some(DeclarativeControllerInput::HostAction {
                        target,
                        phase: ButtonPhase::Press,
                    }),
                    "{path}"
                );
            }
            assert_eq!(
                profile.declarative_input(&[0xf8]),
                None,
                "{path}: the clock"
            );
        }
    }

    /// Five sizes share one port name pattern: without an Identity Reply
    /// the store cannot choose, and says so rather than picking one.
    #[test]
    fn a_launchkey_mk3_that_does_not_answer_is_not_guessed() {
        let (_root, store) = installed_store("launchkey-mk3-silent");
        assert!(
            store
                .resolve_identified_input("Launchkey MK3 49", None)
                .is_err()
        );
    }
}
