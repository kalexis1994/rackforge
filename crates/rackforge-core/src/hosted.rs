use crate::{PluginPackage, PluginStorage, loader::NativeLoadedPlugin};
use anyhow::{Context, Result, bail};
use rackforge_plugin_api::abi::{MidiEventV1, MidiEventV2, ParameterEventV1};

use crate::midi2::Midi2Event;
use rackforge_plugin_api::{
    Capability, ParameterSchema, PluginManifest, PreparedProgram, PresetCatalog, ProgramDocument,
    ProgramEditRequest, ProgramEditorView, ProgramFieldEditRequest, ResourceKind,
    RuntimeDescriptor, SurfaceActivationRequest, SurfaceActivationResponse,
};
use rackforge_plugin_runtime::{
    MidiEvent, MidiEvent2, ParallelLayout, ParameterEvent, PortableEngine,
    PortableInstance as WasmInstance, PortableModule, RuntimeLimits,
};
#[cfg(not(target_arch = "wasm32"))]
use rackforge_plugin_runtime::{ParallelBlockPlan, ParallelPlanEntry};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

const MAX_REALTIME_EVENTS: usize = 4096;
const MAX_STATIC_METADATA_BYTES: u64 = 1024 * 1024;
const MAX_IMPORT_ARCHIVE_ENTRIES: usize = 512;
const MAX_IMPORT_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_IMPORT_ARCHIVE_EXPANDED_BYTES: u64 = 512 * 1024 * 1024;

/// One validated RackForge plugin, independent of its execution backend.
/// Retires Wasmtime's process-wide trap handlers; see the runtime crate.
/// Re-exported here because hosts reach the runtime only through this crate.
#[cfg(not(target_arch = "wasm32"))]
pub use rackforge_plugin_runtime::unload_process_handlers;

pub struct LoadedPlugin {
    backend: LoadedBackend,
}

enum LoadedBackend {
    Native(NativeLoadedPlugin),
    Portable(PortableLoadedPlugin),
}

impl LoadedPlugin {
    /// Loads either the legacy trusted native ABI or the portable ABI
    /// selected by the package manifest.
    ///
    /// A portable package runs its component in the sandbox, or -- when the
    /// store's record says the release's official set laid it down, and it
    /// carries a native build for this platform -- that build in its place
    /// (see `native_build`).
    ///
    /// # Safety
    ///
    /// Native packages, and the native builds of official portable packages,
    /// execute code in the host process. Other portable packages do not
    /// require caller trust, but share this entry point so callers cannot
    /// accidentally bypass the package's declared runtime.
    pub unsafe fn load(
        package: &PluginPackage,
        binary_override: Option<&Path>,
        resource_overrides: &BTreeMap<String, PathBuf>,
        data_root: Option<&Path>,
    ) -> Result<Self> {
        if package.manifest().portable_component().is_some() {
            if binary_override.is_some() {
                bail!("a binary override cannot replace a portable component");
            }
            Ok(Self {
                backend: LoadedBackend::Portable(PortableLoadedPlugin::load(
                    package,
                    resource_overrides,
                    data_root,
                    Choice::Policy,
                )?),
            })
        } else {
            // SAFETY: forwarded from this function's native-package contract.
            Ok(Self {
                backend: LoadedBackend::Native(unsafe {
                    NativeLoadedPlugin::load(
                        package,
                        binary_override,
                        resource_overrides,
                        data_root,
                    )?
                }),
            })
        }
    }

    /// Loads one named form of a portable package, whatever the store's
    /// record says: for tools that hold a native build to its component.
    ///
    /// # Safety
    ///
    /// [`PortableForm::NativeBuild`] runs the library at its path in this
    /// process, unsandboxed: the caller vouches for it.
    pub unsafe fn load_portable_form(
        package: &PluginPackage,
        data_root: Option<&Path>,
        form: PortableForm<'_>,
    ) -> Result<Self> {
        if package.manifest().portable_component().is_none() {
            bail!("only a portable package has a component and native builds to compare");
        }
        let choice = match form {
            PortableForm::Component => Choice::Component,
            PortableForm::NativeBuild(path) => Choice::NativeBuild(path),
        };
        Ok(Self {
            backend: LoadedBackend::Portable(PortableLoadedPlugin::load(
                package,
                &BTreeMap::new(),
                data_root,
                choice,
            )?),
        })
    }

    pub fn manifest(&self) -> &PluginManifest {
        match &self.backend {
            LoadedBackend::Native(plugin) => plugin.manifest(),
            LoadedBackend::Portable(plugin) => &plugin.manifest,
        }
    }

    pub fn descriptor(&self) -> &RuntimeDescriptor {
        match &self.backend {
            LoadedBackend::Native(plugin) => plugin.descriptor(),
            LoadedBackend::Portable(plugin) => &plugin.descriptor,
        }
    }

    pub fn parameters(&self) -> &ParameterSchema {
        match &self.backend {
            LoadedBackend::Native(plugin) => plugin.parameters(),
            LoadedBackend::Portable(plugin) => &plugin.parameters,
        }
    }

    pub fn presets(&self) -> &PresetCatalog {
        match &self.backend {
            LoadedBackend::Native(plugin) => plugin.presets(),
            LoadedBackend::Portable(plugin) => &plugin.presets,
        }
    }

    /// Whether this plugin runs a native build of its portable processor
    /// rather than its component.
    pub fn runs_native_build(&self) -> bool {
        match &self.backend {
            LoadedBackend::Native(_) => false,
            LoadedBackend::Portable(plugin) => plugin.module.is_native_build(),
        }
    }

    /// Geometry of the plugin's parallel-render extension, when the package
    /// declares `parallel_render_v1` and this backend can schedule units.
    pub fn parallel_layout(&self) -> Option<ParallelLayout> {
        match &self.backend {
            LoadedBackend::Native(_) => None,
            LoadedBackend::Portable(plugin) => plugin.parallel_layout,
        }
    }

    /// Consumes the plugin and hands back its compiled portable module, so a
    /// host that is about to be unloaded can retire Wasmtime's process-wide
    /// trap handlers through `rackforge_plugin_runtime::unload_process_handlers`.
    /// A native plugin has no such module and returns `None`.
    pub fn into_portable_module(self) -> Option<PortableModule> {
        match self.backend {
            LoadedBackend::Portable(plugin) => Some(plugin.module),
            LoadedBackend::Native(_) => None,
        }
    }

    pub fn create_instance(&self) -> Result<PluginInstance<'_>> {
        let backend = match &self.backend {
            LoadedBackend::Native(plugin) => {
                PluginInstanceBackend::Native(plugin.create_instance()?)
            }
            LoadedBackend::Portable(plugin) => {
                PluginInstanceBackend::Portable(Box::new(plugin.create_instance()?))
            }
        };
        Ok(PluginInstance {
            backend,
            midi1_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
            midi2_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
            wide_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
        })
    }

    /// Each replacement owns its resource paths for its entire lifetime.
    pub fn create_instance_with_resource_overrides(
        &self,
        overrides: &BTreeMap<String, PathBuf>,
    ) -> Result<PluginInstance<'_>> {
        let backend = match &self.backend {
            LoadedBackend::Native(plugin) => {
                PluginInstanceBackend::Native(plugin.create_with_resources(overrides)?)
            }
            LoadedBackend::Portable(plugin) => PluginInstanceBackend::Portable(Box::new(
                plugin.create_instance_with_resource_overrides(overrides)?,
            )),
        };
        Ok(PluginInstance {
            backend,
            midi1_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
            midi2_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
            wide_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
        })
    }

    /// Check one candidate before replacing a file in private storage.
    pub fn validate_resource_file(&self, id: &str, path: impl AsRef<Path>) -> Result<()> {
        let plugin = match &self.backend {
            LoadedBackend::Native(plugin) => {
                return plugin.validate_resource_file(id, path.as_ref());
            }
            LoadedBackend::Portable(plugin) => plugin,
        };
        let mut instance = plugin.module.instantiate()?;
        instance
            .load_resource_file(id, path)
            .with_context(|| format!("validating portable resource {id:?}"))
    }

    /// Expands one manifest-declared ZIP importer into the actual resources it
    /// contains. Entry names are deliberately ignored: the portable plugin
    /// authenticates every candidate against each declared import target.
    pub fn import_resource_archive(
        &self,
        importer_id: &str,
        path: impl AsRef<Path>,
    ) -> Result<BTreeMap<String, Vec<u8>>> {
        let LoadedBackend::Portable(plugin) = &self.backend else {
            bail!("resource archive import requires a portable wasm-v1 plugin");
        };
        let importer = plugin
            .manifest
            .resources
            .iter()
            .find(|resource| resource.id == importer_id && !resource.import_targets.is_empty())
            .with_context(|| format!("resource {importer_id:?} is not a declared importer"))?;
        let metadata = fs::metadata(path.as_ref())
            .with_context(|| format!("inspecting resource archive {}", path.as_ref().display()))?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_IMPORT_ARCHIVE_BYTES {
            bail!("resource import ZIP size is outside supported limits");
        }
        let archive_bytes = fs::read(path.as_ref())
            .with_context(|| format!("reading resource archive {}", path.as_ref().display()))?;
        let mut archive =
            ZipArchive::new(Cursor::new(archive_bytes)).context("opening resource import ZIP")?;
        if archive.is_empty() || archive.len() > MAX_IMPORT_ARCHIVE_ENTRIES {
            bail!("resource import ZIP entry count is outside supported limits");
        }
        let mut expanded = 0_u64;
        let mut candidates = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .context("reading resource import ZIP")?;
            if entry.is_dir() {
                continue;
            }
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                bail!("symbolic links are forbidden in resource import ZIPs");
            }
            expanded = expanded
                .checked_add(entry.size())
                .context("resource import ZIP expanded size overflow")?;
            if expanded > MAX_IMPORT_ARCHIVE_EXPANDED_BYTES {
                bail!("resource import ZIP exceeds the expanded size limit");
            }
            let length = usize::try_from(entry.size()).context("resource entry is too large")?;
            let mut bytes = Vec::with_capacity(length);
            entry
                .read_to_end(&mut bytes)
                .context("extracting resource import ZIP entry")?;
            if bytes.len() != length {
                bail!("resource import ZIP entry changed while it was read");
            }
            candidates.push(bytes);
        }

        let mut imported = BTreeMap::new();
        for target_id in &importer.import_targets {
            let mut matched = None;
            for candidate in &candidates {
                let mut instance = plugin.module.instantiate()?;
                if instance.load_resource(target_id, candidate).is_ok() {
                    if let Some(previous) = matched.as_ref()
                        && previous != candidate
                    {
                        bail!(
                            "resource import ZIP contains conflicting candidates for {target_id:?}"
                        );
                    }
                    matched = Some(candidate.clone());
                }
            }
            if let Some(bytes) = matched {
                imported.insert(target_id.clone(), bytes);
            }
        }
        if imported.is_empty() {
            bail!("resource import ZIP contains no resources recognized by this plugin");
        }
        Ok(imported)
    }
}

/// A form of a portable package, named by a tool rather than chosen by the
/// store's record (see [`LoadedPlugin::load_portable_form`]).
pub enum PortableForm<'a> {
    /// The `wasm-v1` component, in the sandbox.
    Component,
    /// The native build at this path.
    NativeBuild(&'a Path),
}

/// Which form `PortableLoadedPlugin::load` runs.
enum Choice<'a> {
    /// What the store's record allows: see `native_build`.
    Policy,
    Component,
    NativeBuild(&'a Path),
}

#[cfg(not(target_arch = "wasm32"))]
fn load_named_native_build(path: &Path) -> Result<PortableModule> {
    // SAFETY: forwarded from `LoadedPlugin::load_portable_form`.
    unsafe { PortableModule::load_native_build(path) }
}

#[cfg(target_arch = "wasm32")]
fn load_named_native_build(_path: &Path) -> Result<PortableModule> {
    bail!("the browser host runs no native builds")
}

/// Set to `off` to run every portable package's component, native builds or
/// not: for comparing the two, and as a way out if a native build misbehaves
/// on a machine.
pub const NATIVE_BUILDS_ENV: &str = "RACKFORGE_NATIVE_BUILDS";

/// The native build of a portable package this host may run in place of its
/// component, loaded; `None` runs the component.
///
/// Only an official package's (`rackforge_plugin_api::install`): a native
/// build runs unsandboxed, with the host's own rights, so it is trusted no
/// further than the release that carried it. A package that renders in
/// parallel is scheduled the same way in either form. And a build that
/// will not load -- a library this system cannot link, a table from another
/// SDK -- is reported and passed over for the component, which runs
/// everywhere: a package never fails to load for carrying one.
#[cfg(not(target_arch = "wasm32"))]
fn native_build(package: &PluginPackage) -> Option<PortableModule> {
    let manifest = package.manifest();
    let relative = manifest.host_binary()?;
    if std::env::var(NATIVE_BUILDS_ENV).is_ok_and(|value| value == "off") {
        return None;
    }
    let official = rackforge_plugin_api::installation_record_for(
        package.root(),
        &manifest.id,
        &manifest.version,
    )
    .is_some_and(|record| record.is_official());
    if !official {
        return None;
    }
    let loaded = (|| -> Result<PortableModule> {
        let root = package
            .root()
            .canonicalize()
            .context("resolving the package")?;
        let path = root
            .join(relative)
            .canonicalize()
            .with_context(|| format!("resolving native build {relative:?}"))?;
        if !path.starts_with(&root) || !path.is_file() {
            bail!("native build {relative:?} is missing or escaped the package");
        }
        // SAFETY: an official package, laid down from the release's pinned
        // set; see above.
        unsafe { PortableModule::load_native_build(&path) }
    })();
    match loaded {
        Ok(module) => {
            eprintln!(
                "PLUGIN_NATIVE_BUILD id={} version={} platform={}",
                manifest.id,
                manifest.version,
                rackforge_plugin_api::host_platform_key()
            );
            Some(module)
        }
        Err(error) => {
            eprintln!(
                "PLUGIN_NATIVE_BUILD_FAILED id={} version={} fallback=component error={error:#}",
                manifest.id, manifest.version
            );
            None
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn native_build(_package: &PluginPackage) -> Option<PortableModule> {
    None
}

pub struct PortableLoadedPlugin {
    manifest: PluginManifest,
    descriptor: RuntimeDescriptor,
    parameters: ParameterSchema,
    presets: PresetCatalog,
    resources: BTreeMap<String, PathBuf>,
    data_root: Option<PathBuf>,
    module: PortableModule,
    parallel_layout: Option<ParallelLayout>,
}

impl From<PortableLoadedPlugin> for LoadedPlugin {
    fn from(plugin: PortableLoadedPlugin) -> Self {
        Self {
            backend: LoadedBackend::Portable(plugin),
        }
    }
}

impl PortableLoadedPlugin {
    /// Prepare a declared component using the same trust policy as the host.
    /// Legacy native handles stay on the thread that owns their ABI pointers.
    ///
    /// # Safety
    /// The caller must trust official native builds as in [`LoadedPlugin::load`].
    pub unsafe fn prepare(package: &PluginPackage, data_root: &Path) -> Result<Self> {
        Self::load(package, &BTreeMap::new(), Some(data_root), Choice::Policy)
    }

    fn load(
        package: &PluginPackage,
        resource_overrides: &BTreeMap<String, PathBuf>,
        data_root: Option<&Path>,
        choice: Choice<'_>,
    ) -> Result<Self> {
        let component = package
            .manifest()
            .portable_component()
            .context("portable package has no component declaration")?;
        let descriptor: RuntimeDescriptor = read_json(
            &package.root().join(&component.runtime_descriptor),
            "runtime descriptor",
        )?;
        descriptor
            .validate_against(package.manifest())
            .context("validating portable runtime descriptor")?;
        let parameters: ParameterSchema = read_json(
            &package.root().join(&component.parameter_schema),
            "parameter schema",
        )?;
        parameters
            .validate()
            .context("validating portable parameter schema")?;
        let presets: PresetCatalog = read_json(
            &package.root().join(&component.preset_catalog),
            "preset catalog",
        )?;
        presets
            .validate()
            .context("validating portable preset catalog")?;
        let declares_presets = package
            .manifest()
            .capabilities
            .contains(&Capability::Presets);
        if declares_presets != !presets.presets.is_empty() {
            bail!(
                "preset capability and catalog disagree: capability={declares_presets} presets={}",
                presets.presets.len()
            );
        }

        let mut resources = BTreeMap::new();
        for (id, path) in package.resolve_resources(resource_overrides, data_root)? {
            let requirement = package
                .manifest()
                .resources
                .iter()
                .find(|resource| resource.id == id)
                .context("resolved undeclared resource")?;
            if requirement.kind == ResourceKind::Directory {
                bail!(
                    "portable resource {id:?} is a directory; wasm-v1 currently accepts files only"
                );
            }
            resources.insert(id, path);
        }

        let native = match choice {
            Choice::Policy => native_build(package),
            Choice::Component => None,
            Choice::NativeBuild(path) => Some(load_named_native_build(path)?),
        };
        let module = match native {
            Some(module) => module,
            None => {
                let component_path = package
                    .component_path()?
                    .context("portable component path is unavailable")?;
                let component_bytes = fs::read(&component_path)
                    .with_context(|| format!("reading {}", component_path.display()))?;
                let requested_memory = component
                    .memory_limit_mib
                    .unwrap_or(64)
                    .checked_mul(1024 * 1024)
                    .context("portable memory request overflow")?
                    as usize;
                let limits = RuntimeLimits {
                    maximum_memory_bytes: requested_memory,
                    ..RuntimeLimits::default()
                };
                let engine = match data_root {
                    Some(root) => {
                        PortableEngine::with_cache(limits, root.join(".cache/portable-code"))?
                    }
                    None => PortableEngine::new(limits)?,
                };
                engine.compile(&component_bytes)?
            }
        };
        // The manifest and the component must agree on the parallel-render
        // extension, exactly as they must agree on presets: a host decides
        // its scheduling strategy from the manifest before any instance
        // exists, so a silent mismatch would surface as a runtime surprise.
        // The browser backend cannot schedule units at all and reports no
        // layout, which keeps every parallel package on its sequential
        // `rackforge_process` fallback there.
        #[cfg(not(target_arch = "wasm32"))]
        let parallel_layout = {
            let layout = module.instantiate()?.parallel_layout();
            let declares_parallel = package
                .manifest()
                .capabilities
                .contains(&Capability::ParallelRenderV1);
            match (declares_parallel, layout) {
                (true, None) => bail!(
                    "manifest declares parallel_render_v1 but the component does not export the extension"
                ),
                (false, Some(_)) => bail!(
                    "component exports the parallel-render extension without declaring parallel_render_v1"
                ),
                _ => {}
            }
            layout
        };
        #[cfg(target_arch = "wasm32")]
        let parallel_layout = None;
        Ok(Self {
            manifest: package.manifest().clone(),
            descriptor,
            parameters,
            presets,
            resources,
            data_root: data_root.map(Path::to_path_buf),
            module,
            parallel_layout,
        })
    }

    fn create_instance(&self) -> Result<PortablePluginInstance> {
        self.create_instance_from_resources(&self.resources)
    }

    fn create_instance_with_resource_overrides(
        &self,
        overrides: &BTreeMap<String, PathBuf>,
    ) -> Result<PortablePluginInstance> {
        let mut resources = self.resources.clone();
        resources.extend(overrides.clone());
        self.create_instance_from_resources(&resources)
    }

    fn create_instance_from_resources(
        &self,
        resources: &BTreeMap<String, PathBuf>,
    ) -> Result<PortablePluginInstance> {
        let mut instance = self.module.instantiate()?;
        for (id, path) in resources {
            // An optional resource resolved earlier may have been cleared from
            // private storage since; skipping it is the correct delivery.
            if !path.exists()
                && self
                    .manifest
                    .resources
                    .iter()
                    .any(|resource| resource.id == *id && !resource.required)
            {
                continue;
            }
            instance
                .load_resource_file(id, path)
                .with_context(|| format!("delivering portable resource {id:?}"))?;
        }
        let saved_programs = match &self.data_root {
            Some(root) => PluginStorage::new(root)
                .list_programs(&self.manifest.id)
                .context("loading saved portable programs")?,
            None => Vec::new(),
        };
        for document in &saved_programs {
            let source =
                serde_json::to_vec(document).context("serializing saved portable program")?;
            let bytes = instance
                .prepare_program_save(&source)
                .with_context(|| format!("preparing saved program {:?}", document.id))?;
            let prepared: PreparedProgram = serde_json::from_slice(&bytes)
                .with_context(|| format!("parsing saved program {:?}", document.id))?;
            prepared
                .validate()
                .with_context(|| format!("validating saved program {:?}", document.id))?;
            let prepared_bytes = serde_json::to_vec(&prepared)
                .context("serializing prepared saved portable program")?;
            instance
                .install_program(&prepared_bytes)
                .with_context(|| format!("installing saved program {:?}", document.id))?;
        }
        let presets = match instance.preset_catalog()? {
            Some(bytes) => {
                let catalog: PresetCatalog = serde_json::from_slice(&bytes)
                    .context("parsing portable dynamic preset catalog")?;
                catalog
                    .validate()
                    .context("validating portable dynamic preset catalog")?;
                if !self.manifest.capabilities.contains(&Capability::Presets)
                    && !catalog.presets.is_empty()
                {
                    bail!("portable plugin published presets without declaring the capability");
                }
                catalog
            }
            None => self.presets.clone(),
        };
        Ok(PortablePluginInstance {
            instance,
            presets,
            allows_presets: self.manifest.capabilities.contains(&Capability::Presets),
            active: false,
            midi_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
            midi2_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
            parameter_scratch: Vec::with_capacity(MAX_REALTIME_EVENTS),
        })
    }
}

pub struct PluginInstance<'plugin> {
    backend: PluginInstanceBackend<'plugin>,
    /// Scratch for one block, sized once: the events a plug-in takes narrow.
    midi1_scratch: Vec<MidiEventV1>,
    /// ... the events it declared it takes wide ...
    midi2_scratch: Vec<MidiEventV2>,
    /// ... and the block's events in the host's vocabulary, before the cut.
    wide_scratch: Vec<Midi2Event>,
}

enum PluginInstanceBackend<'plugin> {
    Native(crate::loader::NativePluginInstance<'plugin>),
    Portable(Box<PortablePluginInstance>),
}

impl PluginInstance<'_> {
    pub fn load_resource_file(&mut self, id: &str, path: impl AsRef<Path>) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Portable(instance) => {
                instance
                    .instance
                    .load_resource_file(id, path)
                    .with_context(|| format!("loading portable resource {id:?}"))?;
                instance.refresh_presets()
            }
            PluginInstanceBackend::Native(_) => {
                bail!("native plugin resources are fixed when the plugin is loaded")
            }
        }
    }

    pub fn supports_program_editing(&self) -> bool {
        match &self.backend {
            PluginInstanceBackend::Native(instance) => instance.supports_program_editing(),
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.supports_program_editing()
            }
        }
    }

    pub fn activate_surface(
        &mut self,
        request: &SurfaceActivationRequest,
    ) -> Result<SurfaceActivationResponse> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.activate_surface(request),
            PluginInstanceBackend::Portable(_) => {
                request
                    .validate()
                    .context("validating surface activation request")?;
                Ok(SurfaceActivationResponse::focus(None))
            }
        }
    }

    pub fn begin_program_edit(&mut self, request: &ProgramEditRequest) -> Result<PreparedProgram> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.begin_program_edit(request),
            PluginInstanceBackend::Portable(instance) => {
                request
                    .validate()
                    .context("validating program edit request")?;
                let source = serde_json::to_vec(request)
                    .context("serializing portable program edit request")?;
                let bytes = instance.instance.begin_program_edit(&source)?;
                let prepared: PreparedProgram =
                    serde_json::from_slice(&bytes).context("parsing portable prepared program")?;
                prepared
                    .validate()
                    .context("validating portable prepared program")?;
                Ok(prepared)
            }
        }
    }

    pub fn prepare_program_save(&mut self, document: &ProgramDocument) -> Result<PreparedProgram> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.prepare_program_save(document),
            PluginInstanceBackend::Portable(instance) => {
                document.validate().context("validating program draft")?;
                let source =
                    serde_json::to_vec(document).context("serializing portable program draft")?;
                let bytes = instance.instance.prepare_program_save(&source)?;
                let prepared: PreparedProgram =
                    serde_json::from_slice(&bytes).context("parsing portable prepared program")?;
                prepared
                    .validate()
                    .context("validating portable prepared program")?;
                Ok(prepared)
            }
        }
    }

    pub fn install_program(&mut self, prepared: &PreparedProgram) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.install_program(prepared),
            PluginInstanceBackend::Portable(instance) => {
                prepared
                    .validate()
                    .context("validating portable program install")?;
                let source =
                    serde_json::to_vec(prepared).context("serializing portable program install")?;
                instance.instance.install_program(&source)?;
                instance.refresh_presets()
            }
        }
    }

    pub fn preview_program(&mut self, prepared: &PreparedProgram) -> Result<bool> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.preview_program(prepared),
            PluginInstanceBackend::Portable(instance) => {
                prepared
                    .validate()
                    .context("validating portable program preview")?;
                let source =
                    serde_json::to_vec(prepared).context("serializing portable program preview")?;
                instance.instance.preview_program(&source)
            }
        }
    }

    pub fn program_editor_view(&mut self, document: &ProgramDocument) -> Result<ProgramEditorView> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.program_editor_view(document),
            PluginInstanceBackend::Portable(instance) => {
                document
                    .validate()
                    .context("validating portable editor program")?;
                let source =
                    serde_json::to_vec(document).context("serializing portable editor program")?;
                let bytes = instance.instance.program_editor_view(&source)?;
                let view: ProgramEditorView = serde_json::from_slice(&bytes)
                    .context("parsing portable program editor view")?;
                view.validate()
                    .context("validating portable program editor view")?;
                Ok(view)
            }
        }
    }

    pub fn apply_program_edit(
        &mut self,
        request: &ProgramFieldEditRequest,
    ) -> Result<PreparedProgram> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.apply_program_edit(request),
            PluginInstanceBackend::Portable(instance) => {
                request
                    .validate()
                    .context("validating portable program field edit")?;
                let source = serde_json::to_vec(request)
                    .context("serializing portable program field edit")?;
                let bytes = instance.instance.apply_program_edit(&source)?;
                let prepared: PreparedProgram =
                    serde_json::from_slice(&bytes).context("parsing portable edited program")?;
                prepared
                    .validate()
                    .context("validating portable edited program")?;
                Ok(prepared)
            }
        }
    }

    pub fn preset_catalog(&self) -> Result<PresetCatalog> {
        match &self.backend {
            PluginInstanceBackend::Native(instance) => instance.preset_catalog(),
            PluginInstanceBackend::Portable(instance) => Ok(instance.presets.clone()),
        }
    }

    pub fn activate(
        &mut self,
        sample_rate: f64,
        maximum_frames: u32,
        input_channels: u32,
        output_channels: u32,
    ) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => {
                instance.activate(sample_rate, maximum_frames, input_channels, output_channels)
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.prepare(
                    sample_rate,
                    maximum_frames,
                    input_channels,
                    output_channels,
                )?;
                instance.active = true;
                Ok(())
            }
        }
    }

    pub fn deactivate(&mut self) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.deactivate(),
            PluginInstanceBackend::Portable(instance) => {
                if instance.active {
                    instance.instance.reset()?;
                    instance.active = false;
                }
                Ok(())
            }
        }
    }

    pub fn reset(&mut self) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.reset(),
            PluginInstanceBackend::Portable(instance) => instance.instance.reset(),
        }
    }

    pub fn set_parameter(&mut self, index: u32, value: f64) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.set_parameter(index, value),
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.set_parameter(index, value)
            }
        }
    }

    pub fn panel_reader(&self) -> Option<crate::panel::PanelReader> {
        #[cfg(not(target_arch = "wasm32"))]
        if let PluginInstanceBackend::Native(instance) = &self.backend {
            return instance.panel.clone();
        }
        None
    }

    #[cfg(target_arch = "wasm32")]
    pub fn panel_snapshot(&mut self) -> Result<Option<Vec<u8>>> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => Ok(None),
            PluginInstanceBackend::Portable(instance) => instance
                .instance
                .panel_snapshot(rackforge_plugin_api::abi::MAX_PANEL_BYTES),
        }
    }

    pub fn get_parameter(&mut self, index: u32) -> Result<f64> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.get_parameter(index),
            PluginInstanceBackend::Portable(instance) => instance.instance.get_parameter(index),
        }
    }

    /// Processing latency introduced by this instance at its current
    /// prepared sample rate. Native ABI v1 plugins predate this optional
    /// portable contract and therefore report zero until their extension is
    /// introduced.
    pub fn latency_frames(&mut self) -> Result<u32> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => Ok(0),
            PluginInstanceBackend::Portable(instance) => instance.instance.latency_frames(),
        }
    }

    pub fn save_state(&mut self) -> Result<Vec<u8>> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.save_state(),
            PluginInstanceBackend::Portable(instance) => instance.instance.save_state(),
        }
    }

    pub fn load_state(&mut self, bytes: &[u8]) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.load_state(bytes),
            PluginInstanceBackend::Portable(instance) => instance.instance.load_state(bytes),
        }
    }

    pub fn load_preset(&mut self, preset_id: &str) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.load_preset(preset_id),
            PluginInstanceBackend::Portable(instance) => {
                if !instance
                    .presets
                    .presets
                    .iter()
                    .any(|preset| preset.id == preset_id)
                {
                    bail!("plugin does not declare preset {preset_id:?}");
                }
                instance.instance.load_preset(preset_id)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process_interleaved(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        frames: u32,
        input_channels: u32,
        output_channels: u32,
        midi_events: &[MidiEventV1],
        parameter_events: &[ParameterEventV1],
    ) -> Result<()> {
        // Every event a plug-in receives passes the host's one vocabulary:
        // MIDI 1.0 bytes are lifted into it here and cut again below, so a
        // plug-in that declared no wide family sees exactly what it always
        // saw, and one that did sees the same events at their full width.
        crate::midi2::assert_expressible(midi_events);
        if midi_events.len() > MAX_REALTIME_EVENTS {
            bail!("process block exceeds RackForge's real-time event limit");
        }
        let mut wide = std::mem::take(&mut self.wide_scratch);
        wide.clear();
        wide.extend(midi_events.iter().map(Midi2Event::from_midi1));
        let result = self.process_wide(
            input,
            output,
            frames,
            input_channels,
            output_channels,
            &wide,
            parameter_events,
        );
        self.wide_scratch = wide;
        result
    }

    /// Delivers one block with MIDI in the host's 2.0-shaped vocabulary.
    ///
    /// Each event reaches the plug-in exactly once: an event whose family the
    /// plug-in declared wide arrives as a [`MidiEventV2`], every other event
    /// as its MIDI 1.0 bytes, both in block order. A plug-in that declared no
    /// family receives precisely the stream it received before the vocabulary
    /// existed, which is what keeps every render bit-identical.
    #[allow(clippy::too_many_arguments)]
    pub fn process_wide(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        frames: u32,
        input_channels: u32,
        output_channels: u32,
        midi: &[Midi2Event],
        parameter_events: &[ParameterEventV1],
    ) -> Result<()> {
        if midi.len() > MAX_REALTIME_EVENTS {
            bail!("process block exceeds RackForge's real-time event limit");
        }
        let families = self.midi2_families();
        self.midi1_scratch.clear();
        self.midi2_scratch.clear();
        for event in midi {
            match event
                .family()
                .filter(|family| families & family != 0)
                .and_then(|_| event.to_v2())
            {
                Some(wide) => self.midi2_scratch.push(wide),
                None => self.midi1_scratch.push(event.to_midi1()),
            }
        }
        match &mut self.backend {
            PluginInstanceBackend::Native(instance) => instance.process_interleaved(
                input,
                output,
                frames,
                input_channels,
                output_channels,
                &self.midi1_scratch,
                parameter_events,
                &self.midi2_scratch,
            ),
            PluginInstanceBackend::Portable(instance) => instance.process_interleaved(
                input,
                output,
                frames,
                input_channels,
                output_channels,
                &self.midi1_scratch,
                parameter_events,
                &self.midi2_scratch,
            ),
        }
    }

    /// The `MIDI_FAMILY_*` bits this plug-in asked to receive wide; zero for
    /// every plug-in that has not adopted the MIDI extension.
    pub fn midi2_families(&self) -> u32 {
        match &self.backend {
            PluginInstanceBackend::Native(instance) => instance.midi2_families(),
            PluginInstanceBackend::Portable(instance) => instance.instance.midi2_families(),
        }
    }

    /// Whether this instance runs in the sandboxed portable backend, which is
    /// the precondition for handing it to another host-owned thread.
    pub fn is_portable(&self) -> bool {
        matches!(self.backend, PluginInstanceBackend::Portable(_))
    }

    /// Geometry of the instance's parallel-render extension, `None` for
    /// classic plugins and for backends that cannot schedule units.
    pub fn parallel_layout(&self) -> Option<ParallelLayout> {
        match &self.backend {
            PluginInstanceBackend::Native(_) => None,
            PluginInstanceBackend::Portable(instance) => instance.instance.parallel_layout(),
        }
    }

    /// Serial pre-stage of one parallel block on the coordinator instance.
    /// Fills `plan` and returns the number of ready units.
    ///
    /// MIDI arrives in the host's vocabulary and is cut the way
    /// [`Self::process_wide`] cuts it: the families the plug-in declared
    /// wide reach its wide pre-stage at their full width, everything else
    /// as MIDI 1.0 bytes, so a coordinator sees exactly what the sequential
    /// path would have handed `process`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_begin_block(
        &mut self,
        input: &[f32],
        frames: u32,
        midi: &[Midi2Event],
        parameter_events: &[ParameterEventV1],
        plan: &mut [ParallelPlanEntry],
    ) -> Result<ParallelBlockPlan> {
        if midi.len() > MAX_REALTIME_EVENTS {
            bail!("process block exceeds RackForge's real-time event limit");
        }
        let families = self.midi2_families();
        self.midi1_scratch.clear();
        self.midi2_scratch.clear();
        for event in midi {
            match event
                .family()
                .filter(|family| families & family != 0)
                .and_then(|_| event.to_v2())
            {
                Some(wide) => self.midi2_scratch.push(wide),
                None => self.midi1_scratch.push(event.to_midi1()),
            }
        }
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                if !instance.active {
                    bail!("plugin instance is not active");
                }
                instance.stage_realtime_events(
                    &self.midi1_scratch,
                    parameter_events,
                    &self.midi2_scratch,
                )?;
                let midi = std::mem::take(&mut instance.midi_scratch);
                let midi2 = std::mem::take(&mut instance.midi2_scratch);
                let parameters = std::mem::take(&mut instance.parameter_scratch);
                let result = instance.instance.parallel_begin_block(
                    input,
                    frames,
                    &midi,
                    &parameters,
                    &midi2,
                    plan,
                );
                instance.midi_scratch = midi;
                instance.midi2_scratch = midi2;
                instance.parameter_scratch = parameters;
                result
            }
        }
    }

    /// Copies the coordinator's block-shared payload into `shared`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_read_shared(&self, shared: &mut [u8]) -> Result<()> {
        match &self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_read_shared(shared)
            }
        }
    }

    /// Writes the block-shared payload into a worker instance.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_write_shared(&mut self, shared: &[u8]) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_write_shared(shared)
            }
        }
    }

    /// Copies the coordinator's dispatch payload for `unit` into `payload`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_read_dispatch(&self, unit: u32, payload: &mut [u8]) -> Result<()> {
        match &self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_read_dispatch(unit, payload)
            }
        }
    }

    /// Writes the dispatch payload for `unit` into a worker instance.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_write_dispatch(&mut self, unit: u32, payload: &[u8]) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_write_dispatch(unit, payload)
            }
        }
    }

    /// Renders one independent unit inside a worker instance.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_render_unit(
        &mut self,
        unit: u32,
        payload_bytes: usize,
        shared_bytes: usize,
        input: &[f32],
        output: &mut [f32],
        frames: u32,
    ) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                if !instance.active {
                    bail!("plugin instance is not active");
                }
                instance.instance.parallel_render_unit(
                    unit,
                    payload_bytes,
                    shared_bytes,
                    input,
                    output,
                    frames,
                )
            }
        }
    }

    /// Deposits one finished unit's audio in the coordinator's mix region.
    #[cfg(not(target_arch = "wasm32"))]
    /// Reads what a worker had to say about one unit this block.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_read_report(&self, unit: u32, report: &mut [u8]) -> Result<()> {
        match &self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_read_report(unit, report)
            }
        }
    }

    /// Deposits one unit's report into the coordinator, beside its audio.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_write_report(&mut self, unit: u32, report: &[u8]) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_write_report(unit, report)
            }
        }
    }

    /// Deposits one unit's audio into its mix slot on the coordinator. Units
    /// are distributed only on hosts with worker threads; the browser engine
    /// renders every instrument whole.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_write_mix_slot(&mut self, unit: u32, samples: &[f32]) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.parallel_write_mix_slot(unit, samples)
            }
        }
    }

    /// Serial post-stage of one parallel block on the coordinator instance.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parallel_end_block(&mut self, output: &mut [f32], frames: u32) -> Result<()> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {
                bail!("native plugins do not expose parallel render")
            }
            PluginInstanceBackend::Portable(instance) => {
                if !instance.active {
                    bail!("plugin instance is not active");
                }
                instance.instance.parallel_end_block(output, frames)
            }
        }
    }

    /// Whether this plugin scales itself to the machine it was given.
    pub fn accepts_realtime_budget(&self) -> bool {
        match &self.backend {
            PluginInstanceBackend::Native(_) => false,
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.accepts_realtime_budget()
            }
        }
    }

    /// Hands the plugin the fuel it may spend on one real-time call.
    ///
    /// Native plugins are outside the sandbox that meters fuel, so there is no
    /// budget to state in units they share; they are told nothing and keep
    /// what their author calibrated.
    pub fn set_realtime_budget(&mut self, fuel: u64) -> Result<bool> {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => Ok(false),
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.set_realtime_budget(fuel)
            }
        }
    }

    /// Reports the fuel consumed by the most recent portable process call.
    /// Native plugins are not metered by the WebAssembly sandbox.
    /// Adds fuel burned outside this instance to this block's total.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn add_realtime_fuel(&mut self, fuel: u64) {
        match &mut self.backend {
            PluginInstanceBackend::Native(_) => {}
            PluginInstanceBackend::Portable(instance) => {
                instance.instance.add_realtime_fuel(fuel);
            }
        }
    }

    pub fn last_realtime_fuel_consumed(&self) -> Option<u64> {
        match &self.backend {
            PluginInstanceBackend::Native(_) => None,
            PluginInstanceBackend::Portable(instance) if instance.instance.is_metered() => {
                Some(instance.instance.last_realtime_fuel_consumed())
            }
            PluginInstanceBackend::Portable(_) => None,
        }
    }
}

pub struct PortablePluginInstance {
    instance: WasmInstance,
    presets: PresetCatalog,
    allows_presets: bool,
    active: bool,
    midi_scratch: Vec<MidiEvent>,
    midi2_scratch: Vec<MidiEvent2>,
    parameter_scratch: Vec<ParameterEvent>,
}

impl PortablePluginInstance {
    /// Converts ABI events into the runtime's representation inside the
    /// preallocated scratch vectors, enforcing RackForge's real-time limits.
    fn stage_realtime_events(
        &mut self,
        midi_events: &[MidiEventV1],
        parameter_events: &[ParameterEventV1],
        midi2_events: &[MidiEventV2],
    ) -> Result<()> {
        if midi_events.len() > MAX_REALTIME_EVENTS
            || parameter_events.len() > MAX_REALTIME_EVENTS
            || midi2_events.len() > MAX_REALTIME_EVENTS
        {
            bail!("process block exceeds RackForge's real-time event limit");
        }
        self.midi2_scratch.clear();
        self.midi2_scratch
            .extend(midi2_events.iter().map(|event| MidiEvent2 {
                frame: event.frame,
                kind: event.kind,
                channel: event.channel,
                index: event.index,
                flags: event.flags,
                value: event.value,
                extra: event.extra,
            }));
        crate::midi2::assert_expressible(midi_events);
        self.midi_scratch.clear();
        for event in midi_events {
            let length = event.length as usize;
            if length == 0 || length > event.data.len() {
                bail!("MIDI event has an invalid length");
            }
            self.midi_scratch
                .push(MidiEvent::new(event.frame, &event.data[..length])?);
        }
        self.parameter_scratch.clear();
        self.parameter_scratch
            .extend(parameter_events.iter().map(|event| ParameterEvent {
                frame: event.frame,
                index: event.parameter_index,
                value: event.value,
            }));
        Ok(())
    }

    fn refresh_presets(&mut self) -> Result<()> {
        let Some(bytes) = self.instance.preset_catalog()? else {
            return Ok(());
        };
        let catalog: PresetCatalog =
            serde_json::from_slice(&bytes).context("parsing refreshed portable preset catalog")?;
        catalog
            .validate()
            .context("validating refreshed portable preset catalog")?;
        if !self.allows_presets && !catalog.presets.is_empty() {
            bail!("portable plugin published presets without declaring the capability");
        }
        self.presets = catalog;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn process_interleaved(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        frames: u32,
        input_channels: u32,
        output_channels: u32,
        midi_events: &[MidiEventV1],
        parameter_events: &[ParameterEventV1],
        midi2_events: &[MidiEventV2],
    ) -> Result<()> {
        if !self.active {
            bail!("plugin instance is not active");
        }
        self.stage_realtime_events(midi_events, parameter_events, midi2_events)?;
        if input.len() != frames as usize * input_channels as usize
            || output.len() != frames as usize * output_channels as usize
        {
            bail!("audio buffers do not match the declared process block");
        }
        self.instance.process_interleaved_with_midi2(
            input,
            output,
            frames,
            &self.midi_scratch,
            &self.parameter_scratch,
            &self.midi2_scratch,
        )
    }
}

impl Drop for PortablePluginInstance {
    fn drop(&mut self) {
        if self.active {
            let _ = self.instance.reset();
        }
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, label: &str) -> Result<T> {
    let metadata = fs::metadata(path).with_context(|| format!("reading {label} metadata"))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_STATIC_METADATA_BYTES {
        bail!("portable plugin {label} has an invalid size");
    }
    let bytes = fs::read(path).with_context(|| format!("reading {label} {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parsing portable {label}"))
}
