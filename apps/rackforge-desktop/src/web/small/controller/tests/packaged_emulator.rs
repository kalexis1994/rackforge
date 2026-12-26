//! End-to-end coverage of the packaged emulator against a loopback lab peer.
use super::*;
use std::net::Ipv4Addr;

struct EmulatorPackage(tempfile::TempDir);

impl EmulatorPackage {
    fn install() -> Result<Self> {
        let root = tempfile::tempdir()?;
        if let Some(path) = std::env::var_os("RACKFORGE_TEST_SMALL_PACKAGE") {
            use rackforge_controller_package::{PackageStore, PackageTrust};
            PackageStore::new(root.path().join("controllers"))
                .install_directory(std::path::Path::new(&path), PackageTrust::Local)?;
        } else {
            crate::ensure_bundled_controller(root.path());
        }
        Ok(Self(root))
    }

    async fn open(&self, port: u16) -> Result<package::Driver> {
        timeout(
            Duration::from_secs(5),
            package::Driver::launch(
                self.0.path().join("controllers"),
                None,
                Transport::Emulator,
                &[("RACKFORGE_EMULATOR_PORT".into(), port.to_string())],
            ),
        )
        .await?
    }
}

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
    let package = EmulatorPackage::install()?;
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
    let mut terminal = package.open(endpoint.1).await?;
    let result = timeout(
        Duration::from_millis(2200),
        drive(&mut terminal, &state, &cache, Source::Components),
    )
    .await;
    terminal.close().await?;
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
    let mut second = package.open(endpoint.1).await?;
    assert!(
        second
            .sync(expected.screen(Viewport::KEYLAB), false)
            .await?
            .0
            .is_empty()
    );
    second.close().await?;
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
    if crate::BUNDLED_CONTROLLER_DRIVER.is_none()
        && std::env::var_os("RACKFORGE_TEST_SMALL_PACKAGE").is_none()
    {
        return Ok(());
    }
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let package = EmulatorPackage::install()?;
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
        let mut first = [0; 1047];
        connection.read_exact(&mut first).await.unwrap();
        assert_eq!(first[10], 255);
        connection
            .write_all(b"RF\x01\x05\x04\0\x01\0\0\0")
            .await
            .unwrap();
        connection.read_exact(&mut request).await.unwrap();
        assert_eq!(&request, b"RF\x01\x40\0\0");
        connection
            .write_all(b"RF\x01\x41\x06\0\0\x3c\0\x0c\x7f\0")
            .await
            .unwrap();
    });
    let mut terminal = package.open(address.port()).await?;
    let screen = rackforge_surface_runtime::Menu::default().render_small_for(terminal.viewport);
    assert!(terminal.controls);
    assert_eq!(
        terminal.sync(screen, true).await?.1,
        [[0xb0, 105, 60], [0xb0, 96, 127]]
    );
    terminal.close().await?;
    timeout(Duration::from_secs(2), peer).await??;
    Ok(())
}

#[tokio::test]
async fn small_session_uses_only_dirty_pages_and_stops_on_stale_ack() -> Result<()> {
    if crate::BUNDLED_CONTROLLER_DRIVER.is_none()
        && std::env::var_os("RACKFORGE_TEST_SMALL_PACKAGE").is_none()
    {
        return Ok(());
    }
    use crate::web::{DesktopControlCall, SmallTarget};
    use rackforge_surface_runtime::{
        Input, Menu,
        small::{PixelFormat, Viewport},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let package = EmulatorPackage::install()?;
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
    let mut terminal = package.open(address.port()).await?;
    assert!(!terminal.controls, "The peer advertised a display only");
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
    let error = timeout(
        Duration::from_secs(4),
        drive(&mut terminal, &state, &Cache::default(), Source::Session),
    )
    .await?
    .unwrap_err();
    terminal.close().await?;
    timeout(Duration::from_secs(2), device).await??;
    host.join().unwrap();
    assert!(
        error
            .to_string()
            .contains("Missing or oversized SMALL response"),
        "{error}"
    );
    Ok(())
}
