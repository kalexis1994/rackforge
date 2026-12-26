//! The same enablement, trust and entrypoint checks as the controller supervisor.
use super::*;
use anyhow::{Context, ensure};
use rackforge_controller_api::small::{
    ActionLights, DRIVER_COMMAND, DisplayFormat, DisplayReady, EMULATOR_COMMAND, FrameHeader,
    FrameReply, Gesture, MAX_REPLY_BYTES, SMALL_V1, SmallDisplay,
};
use rackforge_controller_package::{InstalledController, PackageStore, supervise};
use rackforge_surface_runtime::{
    Input,
    small::{PixelFormat, RetainedSurface, SmallScreen, Viewport},
};
use std::{path::PathBuf, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

pub(super) fn display(controller: &InstalledController) -> Option<&SmallDisplay> {
    supervise::ensure_executable(controller, false).ok()?;
    controller
        .package
        .manifest()
        .surfaces
        .iter()
        .find(|s| s.layout_id == SMALL_V1)?
        .display
        .as_ref()
}

pub(super) async fn available(root: PathBuf) -> Result<Vec<InstalledController>> {
    tokio::task::spawn_blocking(move || {
        let mut packages = PackageStore::new(root).list()?;
        packages.retain(|installed| display(installed).is_some());
        Ok(packages)
    })
    .await?
}

pub(super) struct Driver {
    child: Option<Child>,
    input: Option<ChildStdin>,
    output: Option<BufReader<ChildStdout>>,
    #[cfg(desktop_host)]
    performance: Option<super::performance::PerformanceReader>,
    #[cfg(desktop_host)]
    supports_performance: bool,
    pub profile: rackforge_controller_api::ControllerProfile,
    pub viewport: Viewport,
    pub fps: u8,
    pub controls: bool,
    pub action_lights: Option<ActionLights>,
    pub actions: Vec<u8>,
    pub positions: Vec<u8>,
    pub held_actions: u32,
    program_feedback: bool,
    pub open_programs: bool,
    pub guide_held: bool,
    pub layer_held: bool,
    hold_mask: u32,
    transport: Transport,
    format: PixelFormat,
    previous: Option<RetainedSurface>,
    sequence: u32,
}

impl Driver {
    pub fn is_physical(&self) -> bool {
        self.transport == Transport::Usb
    }

    pub async fn open(root: PathBuf, selected: Option<&str>, transport: Transport) -> Result<Self> {
        Self::launch(root, selected, transport, &[]).await
    }

    pub(super) async fn launch(
        root: PathBuf,
        selected: Option<&str>,
        transport: Transport,
        env: &[(String, String)],
    ) -> Result<Self> {
        let mut packages = match selected {
            Some(id) => {
                let id = id.to_owned();
                let installed =
                    tokio::task::spawn_blocking(move || PackageStore::new(root).resolve(&id))
                        .await??;
                ensure!(
                    display(&installed).is_some(),
                    "Unavailable SMALL controller"
                );
                vec![installed]
            }
            None => available(root).await?,
        };
        packages.retain(|p| {
            selected.is_none_or(|id| id == p.record.id)
                && (transport == Transport::Usb || display(p).is_some_and(|d| d.emulator))
        });
        let [installed] = packages.as_slice() else {
            anyhow::bail!("Select one enabled SMALL controller")
        };
        let profile = display(installed).context("Missing SMALL surface")?;
        let id = installed.record.id.clone();
        let mode = match transport {
            Transport::Usb => DRIVER_COMMAND,
            Transport::Emulator => EMULATOR_COMMAND,
        };
        let mut command = supervise::controller_command(installed, &[mode.to_owned()], env)
            .map_err(anyhow::Error::msg)?;
        let exe = std::env::current_exe()?;
        command.env(
            "RACKFORGE_SURFACE_PROFILES",
            exe.parent().context("Missing profile directory")?,
        );
        let mut child = Command::from(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let input = child.stdin.take().context("Missing driver input")?;
        let mut output = BufReader::new(child.stdout.take().context("Missing driver output")?);
        let ready: DisplayReady = read_reply(&mut output).await?;
        let fps = profile.negotiate(&ready, &id).map_err(anyhow::Error::msg)?;
        let viewport = Viewport::new(profile.width.into(), profile.height.into())
            .context("Invalid SMALL display")?;
        let format = pixel_format(profile.format);
        ensure!(
            format.frame_bytes(viewport) == profile.frame_bytes(),
            "Unexpected pixel geometry"
        );
        Ok(Self {
            child: Some(child),
            input: Some(input),
            output: Some(output),
            #[cfg(desktop_host)]
            performance: None,
            #[cfg(desktop_host)]
            supports_performance: transport == Transport::Usb && profile.performance_midi,
            profile: installed.package.manifest().profile(),
            viewport,
            fps,
            action_lights: ready.plugin_actions.then(ActionLights::default),
            actions: Vec::new(),
            positions: Vec::new(),
            held_actions: 0,
            program_feedback: ready.program_feedback,
            open_programs: false,
            guide_held: false,
            layer_held: false,
            hold_mask: profile
                .mapping
                .as_ref()
                .and_then(|mapping| mapping.actions.as_ref())
                .map_or(0, |layout| layout.hold_mask()),
            controls: ready
                .parameter_controls
                .unwrap_or(profile.parameter_controls),
            format,
            transport,
            previous: None,
            sequence: 0,
        })
    }

    #[cfg(desktop_host)]
    pub(super) fn start_performance(
        &mut self,
        state: &WebState,
        surface: std::sync::Arc<crate::small_controls::SurfaceProfile>,
    ) -> Result<()> {
        if self.supports_performance && self.controls {
            let output = self.output.take().context("Performance already active")?;
            self.performance = Some(super::performance::PerformanceReader::start(
                output,
                state.clone(),
                surface,
            ));
        }
        Ok(())
    }

    pub async fn sync(
        &mut self,
        screen: SmallScreen,
        poll: bool,
    ) -> Result<(Vec<Input>, Vec<[u8; 3]>)> {
        ensure!(
            screen.viewport == self.viewport,
            "Unexpected SMALL geometry"
        );
        self.sequence = self
            .sequence
            .checked_add(1)
            .context("SMALL session exhausted")?;
        let header = FrameHeader {
            sequence: self.sequence,
            poll_controls: self.controls && poll,
            program_light: program_light(&screen, self.program_feedback && poll),
            lights: screen.keys.map(|key| key.light()),
        };
        let frame = if let Some(previous) = self.previous.as_mut() {
            previous.update(screen, self.format);
            previous
        } else {
            self.previous
                .insert(RetainedSurface::new(screen, self.format))
        };
        let input = self.input.as_mut().context("Driver closed")?;
        write_frame(input, &header, self.action_lights, frame.pixels()).await?;
        let reply: FrameReply = match self.output.as_mut() {
            Some(output) => read_reply(output).await?,
            #[cfg(desktop_host)]
            None => {
                self.performance
                    .as_mut()
                    .context("Missing performance reader")?
                    .next_frame()
                    .await?
            }
            #[cfg(not(desktop_host))]
            None => anyhow::bail!("Missing controller output"),
        };
        reply.validate(&header).map_err(anyhow::Error::msg)?;
        ensure!(
            reply.actions.iter().all(|&slot| self
                .action_lights
                .is_some_and(|lights| lights.accepts(slot))),
            "Unassigned controller action"
        );
        let enabled = self.action_lights.map_or(0, |lights| lights.enabled);
        ensure!(
            reply.held_actions & !(enabled & self.hold_mask) == 0,
            "Unassigned held action"
        );
        self.open_programs = reply.open_programs;
        self.guide_held = reply.guide_held;
        self.layer_held = reply.layer_held;
        self.held_actions = reply.held_actions;
        self.actions = reply.actions;
        self.positions = reply.positions;
        Ok((
            reply.gestures.into_iter().map(gesture).collect(),
            reply.controls,
        ))
    }
}

fn program_light(
    screen: &SmallScreen,
    supported: bool,
) -> rackforge_controller_api::small::ProgramLight {
    use rackforge_controller_api::small::ProgramLight;
    use rackforge_surface_runtime::small::{Section, StageHeader};
    if !supported
        || !matches!(
            screen.stage.as_ref().map(|s| &s.source),
            Some(StageHeader::Play { .. })
        )
    {
        return ProgramLight::Off;
    }
    if screen.section == Section::ProgramBrowser {
        ProgramLight::Browsing
    } else {
        ProgramLight::Available
    }
}

async fn write_frame(
    input: &mut (impl tokio::io::AsyncWrite + Unpin),
    header: &FrameHeader,
    lights: Option<ActionLights>,
    pixels: &[u8],
) -> Result<()> {
    input.write_all(&header.encode()).await?;
    if let Some(lights) = lights {
        input.write_all(&lights.encode()).await?;
    }
    input.write_all(pixels).await?;
    input.flush().await?;
    Ok(())
}

impl Driver {
    pub(super) async fn close(mut self) -> Result<()> {
        self.input.take();
        if let Some(mut child) = self.child.take() {
            timeout(Duration::from_secs(2), child.wait()).await??;
        }
        Ok(())
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        // EOF releases the device. Never block the web runtime during shutdown.
        self.input.take();
        if let Some(mut child) = self.child.take() {
            tokio::spawn(async move {
                if timeout(Duration::from_millis(600), child.wait())
                    .await
                    .is_err()
                {
                    let _ = child.kill().await;
                }
            });
        }
    }
}

pub(super) async fn read_reply<T: serde::de::DeserializeOwned>(
    stream: &mut (impl tokio::io::AsyncBufRead + Unpin),
) -> Result<T> {
    let mut line = Vec::new();
    stream
        .take(MAX_REPLY_BYTES as u64)
        .read_until(b'\n', &mut line)
        .await?;
    ensure!(
        line.last() == Some(&b'\n'),
        "Missing or oversized SMALL response"
    );
    Ok(serde_json::from_slice(&line)?)
}

fn gesture(code: Gesture) -> Input {
    match code {
        Gesture::Key1 => Input::Button1,
        Gesture::Key2 => Input::Button2,
        Gesture::Key3 => Input::Button3,
        Gesture::Key4 => Input::Button4,
        Gesture::Hold1 => Input::Button1Long,
        Gesture::Hold2 => Input::Button2Long,
        Gesture::Hold3 => Input::Button3Long,
        Gesture::Hold4 => Input::Button4Long,
        Gesture::Left => Input::EncoderLeft,
        Gesture::Right => Input::EncoderRight,
        Gesture::Press => Input::EncoderPress,
    }
}

#[test]
fn program_light_tracks_the_session_and_the_visible_section() {
    use rackforge_controller_api::small::ProgramLight;
    use rackforge_surface_runtime::small::{Section, StageHeader};
    let mut screen = rackforge_surface_runtime::Menu::default().render_small();
    assert_eq!(program_light(&screen, true), ProgramLight::Off);
    let play = StageHeader::Play {
        plugin: "Instrument".into(),
        short_name: "Test".into(),
        sound: None,
    };
    screen.stage = Some(play.sample(screen.viewport, Default::default()));
    assert_eq!(program_light(&screen, true), ProgramLight::Available);
    screen.section = Section::ProgramBrowser;
    assert_eq!(program_light(&screen, true), ProgramLight::Browsing);
    assert_eq!(program_light(&screen, false), ProgramLight::Off);
    screen.stage =
        Some(StageHeader::Live { name: None }.sample(screen.viewport, Default::default()));
    assert_eq!(program_light(&screen, true), ProgramLight::Off);
}

#[tokio::test]
async fn small_driver_bounds_every_reply_and_preserves_the_next_one() {
    let mut bytes = &b"1\n2\n"[..];
    assert_eq!(read_reply::<usize>(&mut bytes).await.unwrap(), 1);
    assert_eq!(read_reply::<usize>(&mut bytes).await.unwrap(), 2);
    let mut large = vec![b' '; MAX_REPLY_BYTES];
    large.extend(b"1\n");
    assert!(read_reply::<usize>(&mut large.as_slice()).await.is_err());
    assert!(read_reply::<usize>(&mut &b"1"[..]).await.is_err());
}

fn pixel_format(format: DisplayFormat) -> PixelFormat {
    match format {
        DisplayFormat::MonoPages => PixelFormat::MonoPages,
        DisplayFormat::Rgb565Be => PixelFormat::Rgb565Be,
        DisplayFormat::Rgb888 => PixelFormat::Rgb888,
    }
}

#[tokio::test]
async fn small_color_driver_roundtrips_responsive_pixels_gestures_and_controls() -> Result<()> {
    use rackforge_surface_runtime::small::ComponentGallery;
    for format in [DisplayFormat::Rgb565Be, DisplayFormat::Rgb888] {
        let display = SmallDisplay {
            width: 320,
            height: 180,
            format,
            max_fps: 60,
            soft_keys: 4,
            encoder: true,
            partial_updates: false,
            rgb_lights: 4,
            parameter_controls: true,
            emulator: false,
            performance_midi: false,
            mapping: None,
            dedicated_midi_port: None,
        };
        let ready = DisplayReady {
            program_feedback: false,
            plugin_actions: false,
            driver: "example.color".into(),
            layout: SMALL_V1.into(),
            width: 320,
            height: 180,
            format,
            fps: 45,
            parameter_controls: None,
        };
        assert_eq!(display.negotiate(&ready, "example.color"), Ok(45));
        let viewport = Viewport::new(display.width.into(), display.height.into()).unwrap();
        let screen = ComponentGallery::default().screen(viewport);
        let header = FrameHeader {
            sequence: 1,
            poll_controls: true,
            program_light: Default::default(),
            lights: screen.keys.map(|k| k.light()),
        };
        let expected = screen.artwork().encode(pixel_format(format));
        let frame = RetainedSurface::new(screen, pixel_format(format));
        let (host, mut device) = tokio::io::duplex(2048);
        let (read, mut write) = tokio::io::split(host);
        let mut read = BufReader::new(read);
        let driver = tokio::spawn(async move {
            let mut raw = [0; FrameHeader::SIZE];
            device.read_exact(&mut raw).await.unwrap();
            let received = FrameHeader::decode(raw, 1).unwrap();
            assert!(received.poll_controls);
            let mut pixels = vec![0; display.frame_bytes()];
            device.read_exact(&mut pixels).await.unwrap();
            assert_eq!(pixels, expected);
            device.write_all(b"{\"sequence\":1,\"gestures\":[\"press\",\"right\"],\"controls\":[[176,20,75]]}\n").await.unwrap();
        });
        let reply = timeout(DEADLINE, async {
            write_frame(&mut write, &header, None, frame.pixels()).await?;
            let reply: FrameReply = read_reply(&mut read).await?;
            reply.validate(&header).map_err(anyhow::Error::msg)?;
            Ok::<_, anyhow::Error>(reply)
        })
        .await??;
        assert_eq!(
            reply.gestures.into_iter().map(gesture).collect::<Vec<_>>(),
            [Input::EncoderPress, Input::EncoderRight]
        );
        assert_eq!(reply.controls, [[176, 20, 75]]);
        driver.await?;
    }
    Ok(())
}
