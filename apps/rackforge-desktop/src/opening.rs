//! Discover packages and prepare portable runtimes alongside device enumeration.
use super::*;
use rackforge_core::startup::StartupTimeline;
use std::collections::VecDeque;
use std::thread::JoinHandle;
use std::time::Instant;

use rackforge_core::hosted::PortableLoadedPlugin;
type Runtime = (PluginPackage, Option<PortableLoadedPlugin>);

struct Catalog {
    recovery: recovery::Recovery,
    runtimes: VecDeque<Runtime>,
    warnings: Vec<String>,
    #[cfg(desktop_host)]
    inventory: Result<desktop_audio::AudioInventory>,
}

pub(super) struct Prepared {
    pub recovery: recovery::Recovery,
    pub plugins: Vec<DesktopPlugin>,
    pub warnings: Vec<String>,
    #[cfg(desktop_host)]
    pub startup_inventory: Result<desktop_audio::AudioInventory>,
}

pub(super) struct Opening {
    options: Options,
    timeline: StartupTimeline,
    messages: Receiver<String>,
    label: String,
    worker: Option<JoinHandle<Result<Catalog>>>,
    catalog: Option<Catalog>,
    plugins: Vec<DesktopPlugin>,
    first_frame: bool,
    starting_audio: bool,
}

fn discover(options: Options, progress: mpsc::Sender<String>) -> Result<Catalog> {
    let recovery = recovery::Recovery::open(&options.data_root)?;
    std::thread::scope(|scope| {
        #[cfg(desktop_host)]
        let devices = scope.spawn(desktop_audio::AudioInventory::scan);
        let _ = progress.send("Checking installed packages".into());
        install_startup_packages(&options)?;
        let (packages, mut warnings) = discover_packages(&options)?;
        let mut runtimes = VecDeque::new();
        for package in packages {
            if progress
                .send(format!("Loading {}", package.manifest().name))
                .is_err()
            {
                bail!("Startup cancelled");
            }
            if package.manifest().portable_component().is_none() {
                runtimes.push_back((package, None));
                continue;
            }
            if !matches!(
                package.manifest().kind,
                PluginKind::Instrument | PluginKind::Effect
            ) {
                warnings.push(format!(
                    "Unsupported Desktop package {}",
                    package.manifest().id
                ));
                continue;
            }
            // SAFETY: the same local packages and native selection policy as load_desktop_plugin.
            match unsafe { PortableLoadedPlugin::prepare(&package, &options.data_root) } {
                Ok(runtime) => runtimes.push_back((package, Some(runtime))),
                Err(error) => warnings.push(format!("{}: {error:#}", package.root().display())),
            }
        }
        let _ = progress.send("Checking audio devices".into());
        Ok(Catalog {
            recovery,
            runtimes,
            warnings,
            #[cfg(desktop_host)]
            inventory: devices
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Audio scan stopped"))),
        })
    })
}

impl Opening {
    pub fn start(options: Options) -> Result<Self> {
        let timeline = StartupTimeline::new("desktop");
        let (progress, messages) = mpsc::channel();
        let input = options.clone();
        let worker = std::thread::Builder::new()
            .name("rackforge-startup".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || discover(input, progress))?;
        Ok(Self {
            options,
            timeline,
            messages,
            label: "Opening project".into(),
            worker: Some(worker),
            catalog: None,
            plugins: Vec::new(),
            first_frame: true,
            starting_audio: false,
        })
    }

    pub fn poll(&mut self, context: &egui::Context) -> Option<AppMode> {
        context.request_repaint_after(Duration::from_millis(16));
        if !self.starting_audio
            && let Some(label) = self.messages.try_iter().last()
        {
            self.label = label;
        }
        shutdown::render_opening(context, &self.label);
        if std::mem::take(&mut self.first_frame) {
            println!(
                "DESKTOP_OPENING_FRAME elapsed_ms={}",
                self.timeline.elapsed().as_millis()
            );
            return None;
        }
        match self.advance() {
            Ok(None) => None,
            Ok(Some(app)) => Some(AppMode::Desktop(Box::new(app))),
            Err(error) => Some(AppMode::Error(
                format!("{error:#}"),
                recovery::StartupRecovery::available(&self.options.data_root),
            )),
        }
    }

    fn advance(&mut self) -> Result<Option<DesktopApp>> {
        if let Some(worker) = &self.worker {
            if !worker.is_finished() {
                return Ok(None);
            }
            self.catalog = Some(
                self.worker
                    .take()
                    .unwrap()
                    .join()
                    .map_err(|_| anyhow::anyhow!("Startup worker stopped"))??,
            );
        }
        // Native instance handles stay on the application thread. Yield between
        // plugins if their initial presets consume the frame budget.
        let catalog = self.catalog.as_mut().expect("catalog after discovery");
        let frame = Instant::now();
        while let Some((package, runtime)) = catalog.runtimes.pop_front() {
            let result = match runtime {
                Some(runtime) => instantiate_plugin(&package, Box::leak(Box::new(runtime.into()))),
                None => load_desktop_plugin(&package, &self.options.data_root),
            };
            match result {
                Ok(plugin) => self.plugins.push(plugin),
                Err(error) => catalog
                    .warnings
                    .push(format!("{}: {error:#}", package.root().display())),
            }
            if frame.elapsed() >= Duration::from_millis(8) {
                self.label = format!("Preparing {}", package.manifest().name);
                return Ok(None);
            }
        }
        if !self.starting_audio {
            self.starting_audio = true;
            self.label = "Starting audio".into();
            return Ok(None);
        }
        let catalog = self.catalog.take().unwrap();
        let prepared = Prepared {
            plugins: std::mem::take(&mut self.plugins),
            warnings: catalog.warnings,
            recovery: catalog.recovery,
            #[cfg(desktop_host)]
            startup_inventory: catalog.inventory,
        };
        create_desktop(self.options.clone(), prepared, self.timeline.clone()).map(Some)
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            // Finish any in-flight recovery before releasing the process lease.
            let (_, empty) = mpsc::channel();
            self.messages = empty;
            let _ = worker.join();
        }
    }
}

#[cfg(desktop_host)]
pub(super) struct ControllerStart {
    ready: Receiver<()>,
    timeline: StartupTimeline,
    started: Instant,
}

#[cfg(desktop_host)]
impl ControllerStart {
    pub fn new(ready: Receiver<()>, timeline: StartupTimeline) -> Self {
        Self {
            ready,
            timeline,
            started: Instant::now(),
        }
    }
}

#[cfg(desktop_host)]
impl DesktopApp {
    pub(super) fn poll_starting_controller(&mut self) {
        let Some(start) = &self.controller_start else {
            return;
        };
        match start.ready.try_recv() {
            Err(mpsc::TryRecvError::Empty) if start.started.elapsed() < Duration::from_secs(2) => {
                return;
            }
            Err(error) => eprintln!("DESKTOP_CONTROLLER_STARTUP_DEGRADED error={error}"),
            Ok(()) => {}
        }
        let start = self.controller_start.take().unwrap();
        use rackforge_core::startup::StartupPhase;
        let _ = start.timeline.advance(StartupPhase::ControlReady);
        if let Err(error) = self.web_servers.apply(self.web_preferences.clone()) {
            eprintln!("DESKTOP_BACKGROUND_WEB_FAILED error={error:#}");
            self.web_preferences.enabled = false;
        }
        let _ = start.timeline.advance(StartupPhase::BackgroundReady);
        self.web_servers.start_controller_displays();
    }
}

#[test]
#[ignore = "read-only timing against an explicitly selected installed catalog"]
fn benchmark_catalog_selection() -> Result<()> {
    let store = PathBuf::from(std::env::var("RACKFORGE_TIMING_STORE")?);
    let mut roots = all_versioned_package_roots(&store)?;
    roots.sort();
    let start = Instant::now();
    let mut baseline = BTreeMap::new();
    for path in &roots {
        if let Ok(package) = PluginPackage::open(path) {
            let version = Version::parse(&package.manifest().version)?;
            let id = package.manifest().id.clone();
            if baseline.get(&id).is_none_or(|(v, _)| version >= *v) {
                baseline.insert(id, (version, path.clone()));
            }
        }
    }
    let original = start.elapsed();
    let start = Instant::now();
    let (selected, _) = PluginPackage::open_latest(roots.clone());
    let optimized = start.elapsed();
    assert!(!selected.is_empty());
    assert_eq!(selected.len(), baseline.len());
    for package in &selected {
        assert_eq!(package.root(), baseline[&package.manifest().id].1);
    }
    eprintln!(
        "roots={} selected={} original={original:?} optimized={optimized:?}",
        roots.len(),
        selected.len()
    );
    Ok(())
}
