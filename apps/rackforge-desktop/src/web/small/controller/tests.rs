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
#[tokio::test]
#[ignore = "requires the KeyLab lab small_roundtrip example"]
async fn small_arm_roundtrip() -> Result<()> {
    use rackforge_surface_runtime::{
        Input,
        small::{ComponentGallery, PixelFormat, Viewport},
    };
    use std::{
        fs,
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let peer = std::env::var_os("KEYLAB_SMALL_PEER").expect("Path to small_roundtrip");
    let directory =
        std::env::temp_dir().join(format!("rackforge-small-arm-{}", std::process::id()));
    fs::create_dir(&directory)?;
    let mut process = Command::new(peer)
        .arg(&directory)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut output = BufReader::new(process.stdout.take().unwrap());
    let mut port = String::new();
    output.read_line(&mut port)?;
    let endpoint = (Ipv4Addr::LOCALHOST, port.trim().parse::<u16>()?);
    let (control, receiver) = crate::web::control_channel();
    let state = crate::web::tests::driver_panel_state(control, true);
    let cache = Cache::default();
    let terminal = Terminal::acquire(TcpStream::connect(endpoint).await?).await?;
    let mut terminal = Connection::Emulator(terminal);
    let result = timeout(
        Duration::from_millis(2200),
        drive(&mut terminal, &state, &cache, Source::Components),
    )
    .await;
    drop(terminal);
    assert!(result.is_err(), "Unexpected disconnect: {result:?}");
    assert!(receiver.try_recv().is_err(), "Gallery must remain isolated");
    assert_eq!(
        cache
            .gallery
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .screen(Viewport::KEYLAB)
            .title,
        "SPECTRUM"
    );
    let mut expected = ComponentGallery::default();
    let pixels = |gallery: &ComponentGallery| {
        gallery
            .screen(Viewport::KEYLAB)
            .artwork()
            .encode(PixelFormat::MonoPages)
    };
    let studio = pixels(&expected);
    let mut second = Terminal::acquire(TcpStream::connect(endpoint).await?).await?;
    assert!(
        second
            .sync(expected.screen(Viewport::KEYLAB))
            .await?
            .is_empty()
    );
    assert!(process.wait()?.success());
    for line in output.lines() {
        println!("{}", line?);
    }
    assert_eq!(fs::read(directory.join("resumed.raw"))?, studio);
    for index in 0..8 {
        let received = fs::read(directory.join(format!("frame-{index}.raw")))?;
        assert_eq!(received, pixels(&expected), "LCD mismatch at frame {index}");
        match index {
            0 => expected.apply_input(Input::Button4),
            1 => {
                // The gallery stops at both ends. Move forward from Studio to EQ.
                for _ in 0..23 {
                    expected.apply_input(Input::EncoderRight);
                }
            }
            2 | 3 => expected.apply_input(Input::EncoderPress),
            4 => {
                for _ in 0..2 {
                    expected.apply_input(Input::EncoderRight);
                }
            }
            5 => expected.apply_input(Input::Button4),
            6 => expected.apply_input(Input::Button3),
            _ => {}
        }
    }
    // Keep failed snapshots for diagnosis. Remove only the files this peer produced.
    for name in ["waiting.png", "eq.png", "spectrum.png", "resumed.raw"] {
        fs::remove_file(directory.join(name))?;
    }
    for index in 0..10 {
        fs::remove_file(directory.join(format!("frame-{index}.raw")))?;
    }
    fs::remove_dir(directory)?;
    Ok(())
}

#[cfg(desktop_host)]
#[tokio::test]
async fn small_controls_use_a_separate_negotiated_poll() -> Result<()> {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let peer = tokio::spawn(async move {
        let (mut connection, _) = listener.accept().await.unwrap();
        let mut request = [0; 6];
        connection.read_exact(&mut request).await.unwrap();
        assert_eq!(&request, b"RF\x01\x01\0\0");
        connection
            .write_all(b"RF\x01\x02\x07\0\x80\x40\x01\x04\x01\x0f\x01")
            .await
            .unwrap();
        connection.read_exact(&mut request).await.unwrap();
        assert_eq!(&request, b"RF\x01\x40\0\0");
        connection
            .write_all(b"RF\x01\x41\x06\0\0\x3c\0\x0c\x7f\0")
            .await
            .unwrap();
    });
    let mut terminal = Terminal::acquire(TcpStream::connect(address).await?).await?;
    assert!(terminal.controls);
    assert_eq!(
        terminal.read_controls().await?,
        [[0xb0, 105, 60], [0xb0, 96, 127]]
    );
    peer.await?;
    Ok(())
}

#[tokio::test]
async fn small_session_uses_only_dirty_pages_and_stops_on_stale_ack() -> Result<()> {
    use crate::web::{DesktopControlCall, SmallTarget};
    use rackforge_surface_runtime::{
        Input, Menu,
        small::{PixelFormat, Viewport},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let device = tokio::spawn(async move {
        let (mut connection, _) = listener.accept().await.unwrap();
        let mut header = [0; 6];
        connection.read_exact(&mut header).await.unwrap();
        assert_eq!(&header, b"RF\x01\x01\0\0");
        connection.write_all(b"RF\x01\x02\x06\0").await.unwrap();
        connection.write_all(&[128, 64, 1, 4, 1, 30]).await.unwrap();
        let mut shadow = [0u8; 1024];
        let mut menu = Menu::default();
        for number in 1..=3 {
            connection.read_exact(&mut header).await.unwrap();
            let length = u16::from_le_bytes([header[4], header[5]]) as usize;
            if number == 3 {
                assert_eq!(&header, b"RF\x01\x04\0\0");
                connection
                    .write_all(b"RF\x01\x05\x05\0\x01\0\0\0\x04")
                    .await
                    .unwrap();
                break;
            }
            assert_eq!(header[3], 3);
            let mut body = vec![0; length];
            connection.read_exact(&mut body).await.unwrap();
            let mask = body[4];
            if number == 1 {
                assert_eq!(mask, 255);
            } else {
                assert!((1..255).contains(&mask));
                menu.apply_input(Input::EncoderRight);
            }
            let (pages, remainder) = body[17..].as_chunks::<128>();
            assert!(remainder.is_empty());
            let mut pages = pages.iter();
            for (page, chunk) in shadow.as_chunks_mut::<128>().0.iter_mut().enumerate() {
                if mask & (1 << page) != 0 {
                    chunk.copy_from_slice(pages.next().unwrap());
                }
            }
            assert!(pages.next().is_none());
            let screen = menu.render_small_for(Viewport::KEYLAB);
            assert_eq!(screen.artwork().encode(PixelFormat::MonoPages), shadow);
            let mut ack = vec![b'R', b'F', 1, 5, 4, 0, number, 0, 0, 0];
            if number == 1 {
                ack[4] = 5;
                ack.push(11);
            }
            connection.write_all(&ack).await.unwrap();
        }
    });
    let (control, receiver) = crate::web::control_channel();
    let state = crate::web::tests::driver_panel_state(control, true);
    let host = std::thread::spawn(move || {
        let mut menu = Menu::default();
        for expected in [None, Some(Input::EncoderRight), None] {
            let DesktopControlCall::SmallSurface {
                target: SmallTarget::Session,
                viewport,
                input,
                response,
            } = receiver.recv_timeout(Duration::from_secs(3)).unwrap()
            else {
                panic!("Unexpected call")
            };
            assert_eq!(input, expected);
            if let Some(input) = input {
                menu.apply_input(input);
            }
            response.send(menu.render_small_for(viewport)).unwrap();
        }
    });
    let terminal = Terminal::acquire(TcpStream::connect(address).await?).await?;
    let mut terminal = Connection::Emulator(terminal);
    let error = timeout(
        Duration::from_secs(4),
        drive(&mut terminal, &state, &Cache::default(), Source::Session),
    )
    .await?
    .unwrap_err();
    device.await?;
    host.join().unwrap();
    assert!(error.to_string().contains("acknowledgement"));
    Ok(())
}

#[test]
fn small_defaults_to_usb_and_requires_an_explicit_emulator() {
    let request =
        |query: &str| Query::<LinkRequest>::try_from_uri(&format!("/?{query}").parse().unwrap());
    assert_eq!(request("source=Session").unwrap().transport, Transport::Usb);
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
    for pass in 1..=2 {
        let mut terminal = timeout(
            Duration::from_secs(5),
            package::Driver::open(root.join("controllers"), None),
        )
        .await??;
        assert!(terminal.controls);
        let surface = crate::small_controls::resolve_surface(terminal.profile.clone())?;
        assert_eq!(surface.package.driver_id, candidates[0].record.id);
        if let Some(source) = previous_source.replace(surface.source.id.clone()) {
            assert_eq!(source, surface.source.id);
        }
        println!("Negotiated mapping source {}", surface.source.id);
        let viewport = terminal.viewport;
        let mut interval = time::interval(Duration::from_secs_f64(1.0 / f64::from(terminal.fps)));
        let mut gestures = 0;
        let mut changes = 0;
        for _ in 0..terminal.fps * 4 {
            interval.tick().await;
            let (events, controls) =
                timeout(DEADLINE, terminal.sync(gallery.screen(viewport), true)).await??;
            gestures += events.len();
            for event in events {
                gallery.apply_input(event);
            }
            changes += controls.len();
        }
        println!(
            "USB pass {pass}: {} acknowledgements, {gestures} gestures, {changes} control changes",
            terminal.fps * 4
        );
        drop(terminal);
        time::sleep(Duration::from_millis(700)).await;
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(desktop_host)]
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
