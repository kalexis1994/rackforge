use super::*;

#[test]
fn small_controller_rejects_nonlocal_origins() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "127.0.0.1:40000".parse().unwrap());
    assert!(!same_origin(&headers));
    headers.insert(header::ORIGIN, "http://127.0.0.1:40001".parse().unwrap());
    assert!(!same_origin(&headers));
    headers.insert(header::ORIGIN, "http://127.0.0.1:40000".parse().unwrap());
    assert!(same_origin(&headers));
}

/// Run against the actual Cortex-M image built by the independent firmware lab.
#[cfg(desktop_host)]
mod packaged_emulator;

#[test]
fn small_diagnostic_socket_cannot_claim_physical_devices() {
    let request =
        |query: &str| Query::<LinkRequest>::try_from_uri(&format!("/?{query}").parse().unwrap());
    assert!(request("source=Session").is_err());
    assert!(request("source=Session&transport=usb").is_err());
    assert_eq!(
        request("source=Session&transport=emulator")
            .unwrap()
            .transport,
        Transport::Emulator
    );
    assert!(request("source=Session&transport=unknown").is_err());
}

/// Exercise the real installed process-v1 driver without changing the user store.
#[cfg(desktop_host)]
#[tokio::test]
#[ignore = "requires an idle RackForge SMALL MIDI controller"]
async fn small_usb_package_roundtrip() -> Result<()> {
    use rackforge_surface_runtime::small::ComponentGallery;
    let mut gallery = ComponentGallery::default();
    let root = std::env::temp_dir().join(format!(
        "rf-small-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&root)?;
    if let Some(package) = std::env::var_os("RACKFORGE_TEST_SMALL_PACKAGE") {
        use rackforge_controller_package::{PackageStore, PackageTrust};
        PackageStore::new(root.join("controllers"))
            .install_directory(std::path::Path::new(&package), PackageTrust::Local)?;
    } else {
        crate::ensure_bundled_controller(&root);
    }
    let candidates = package::available(root.join("controllers")).await?;
    assert_eq!(candidates.len(), 1);
    println!(
        "Testing {} {}",
        candidates[0].record.id, candidates[0].record.version
    );
    let mut previous_source = None;
    let seconds = std::env::var("RACKFORGE_TEST_PLAY_SECONDS")
        .ok()
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(4)
        .clamp(1, 180);
    let passes = if seconds == 4 { 2 } else { 1 };
    for pass in 1..=passes {
        let mut terminal = timeout(
            Duration::from_secs(5),
            package::Driver::open(root.join("controllers"), None, Transport::Usb),
        )
        .await??;
        assert!(terminal.controls);
        let surface = crate::small_controls::resolve_surface(terminal.profile.clone())?;
        assert_eq!(surface.package.driver_id, candidates[0].record.id);
        if let Some(source) = previous_source.replace(surface.source.id.clone()) {
            assert_eq!(source, surface.source.id);
        }
        println!("Negotiated mapping source {}", surface.source.id);
        let (control, _receiver) = crate::web::control_channel();
        let state = crate::web::tests::driver_panel_state(control, true);
        let (audio, packets) = std::sync::mpsc::sync_channel(4096);
        *state.injected_midi.lock().unwrap() = Some(audio);
        terminal.start_performance(&state, std::sync::Arc::new(surface))?;
        let viewport = terminal.viewport;
        let mut interval = time::interval(Duration::from_secs_f64(1.0 / f64::from(terminal.fps)));
        let mut gestures = 0;
        let mut changes = 0;
        let frames = u32::from(terminal.fps) * seconds;
        let mut messages = 0;
        println!("Listening for {seconds} seconds");
        for _ in 0..frames {
            interval.tick().await;
            let (events, controls) =
                timeout(DEADLINE, terminal.sync(gallery.screen(viewport), true)).await??;
            gestures += events.len();
            for event in events {
                gallery.apply_input(event);
            }
            changes += controls.len();
            for packet in packets.try_iter() {
                assert!(!packet.link_only);
                messages += 1;
                if seconds != 4 {
                    println!(
                        "MIDI {:02x} {} {}",
                        packet.data[0], packet.data[1], packet.data[2]
                    );
                }
            }
        }
        println!(
            "USB pass {pass}: {frames} acknowledgements, {gestures} gestures, {changes} controls, {messages} MIDI messages"
        );
        drop(terminal);
        time::sleep(Duration::from_millis(700)).await;
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(desktop_host, feature = "bundled-controller"))]
#[tokio::test]
async fn small_bundled_driver_uses_the_installed_mapping_profile() -> Result<()> {
    if crate::BUNDLED_CONTROLLER_DRIVER.is_none() {
        return Ok(());
    }
    let root = std::env::temp_dir().join(format!(
        "rf-small-catalog-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&root)?;
    crate::ensure_bundled_controller(&root);
    let controllers = root.join("controllers");
    let available = package::available(controllers.clone()).await?;
    let [installed] = available.as_slice() else {
        anyhow::bail!("Expected the bundled SMALL package");
    };
    let profile = crate::small_controls::resolve_surface(installed.package.manifest().profile())?;
    let catalog = rackforge_core::controller_layouts::known_controller_packages(Some(&controllers));
    let matching: Vec<_> = catalog
        .iter()
        .filter(|p| p.id == profile.package.driver_id)
        .collect();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].profile(), profile.package);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
