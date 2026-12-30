//! The RackForge host as a web page runs it.
//!
//! Windows, Android and Raspberry Pi each drive the shared RackForge crates
//! from their own shell. This is the fourth: the same session store, the same
//! performance library, the same portable plugin runtime, hosted by a browser
//! instead of an operating system. Nothing about the domain is re-implemented
//! here — the shell only supplies what a page has instead of hardware:
//!
//! * storage is the WASI filesystem the embedder mounts, so `PluginStorage`,
//!   `PluginPackage` and saved programs work unchanged;
//! * audio is pulled by an `AudioWorklet` rather than pushed to ALSA, WASAPI
//!   or AAudio, so [`BrowserHost::render`] renders on demand;
//! * MIDI arrives from Web MIDI or the on-screen keyboard as ordinary
//!   channel-voice messages.
//!
//! Requests and responses are the very `ControlRequest`/`ControlResponse`
//! values the native gateway speaks, so the browser UI talks to this host with
//! the client code it already uses for a networked one.

use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rackforge_audio_api::{
    AUDIO_DEVICE_SCHEMA_VERSION, AudioBackend, AudioDeviceDescriptor, AudioDeviceId,
    AudioDeviceSelector, AudioFallbackPolicy, AudioOutputProfile, AudioOutputState,
    AudioSampleFormat, AudioStreamCapabilities, AudioTransport, AudioValueRange,
};
use rackforge_control_api::{
    ControlErrorCode, ControlRequest, ControlResponse, MidiSourceStatus, PluginParameterValue,
    VirtualMidiMessage,
};
use rackforge_controller_package::ControllerPackageManifest;
use rackforge_core::controller_layouts::{control_layouts, factory_maps, slotted_controllers};
use rackforge_core::parameter_link::{ControllerMapLinkContext, compile_controller_map_links};
use rackforge_core::performance::PerformanceRepository;
use rackforge_core::session::SessionStore;
use rackforge_core::session_checkpoint::SessionCheckpointStore;
use rackforge_core::{
    CompiledParameterLink, IsolatedPluginStateEditor, LiveParameterStateStore, LoadedPlugin,
    PluginInstance, PluginPackage, PluginStateStore, PluginStorage, SemanticParameterLinkContext,
    compile_semantic_parameter_links, validate_state_reference,
};
use rackforge_midi_api::controller_map::ControllerMap;
use rackforge_midi_api::{
    IngressMidiEvent, MapLayer, MidiPacket, MidiSourceDescriptor, MidiSourceId, MidiSourceKey,
    ParameterLinkMessage, ParameterLinkPassThrough, RelativeEncoding,
};
use rackforge_performance_api::{
    LibraryRevision, PERFORMANCE_SNAPSHOT_SCHEMA_VERSION, PerformanceEdit, PerformanceLibrary,
    PerformanceSnapshot, RackDefinition, RackGraphNodeKind, RackSlot,
};
use rackforge_plugin_api::abi::MidiEventV1;
use rackforge_plugin_api::{
    Capability, HostPresetSummary, PluginKind, PluginManifest, PluginStateReference, PresetCatalog,
    PresetDescriptor, ResourceKind,
};
use rackforge_program_api::{
    PreparedProgram, ProgramDocument, ProgramEditRequest, ProgramEditorView,
    ProgramFieldEditRequest,
};
use rackforge_repository::{
    LocalPackageInspection, PluginUserDataRemovalOptions, inspect_local_archive,
    install_local_archive, plugin_is_enabled, remove_plugin_user_data, set_plugin_enabled,
    uninstall_plugin,
};
use rackforge_session_api::{
    AuditionEndReason, BankSummary, ClientId, CommandEnvelope, CommandRef, EventEnvelope,
    InstanceId, MasterLevel, MasterPan, PluginInstanceState, ProgramDraftState, Revision,
    SESSION_SCHEMA_VERSION, SessionCommand, SessionEvent, SessionId, SessionState, SoundSummary,
    SurfaceMode,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::audio::{AudioEngine, RenderRequest};
use crate::controller::{
    BrowserControllerAction, BrowserControllerOutput, BrowserKeyLabController,
};

/// Where the embedder mounts RackForge's private storage.
pub const DATA_ROOT: &str = "/rackforge";
/// Packages RackForge ships with the page, relative to [`DATA_ROOT`].
const PLUGIN_DIRECTORY: &str = "plugins";
/// Packages installed from a `.rfplugin`, relative to [`DATA_ROOT`]. This is a
/// plugin store in the same layout every other host keeps one in.
const STORE_DIRECTORY: &str = "store";
/// The browser cannot enumerate audio hardware, so it reports the single
/// output the page gave it.
const BROWSER_DEVICE_ID: &str = "browser.audio-output";
const BROWSER_KEYLAB_SOURCE_KEY: MidiSourceKey = MidiSourceKey::new(1);

/// The audio format the page renders in.
#[derive(Clone, Copy)]
struct StreamFormat {
    sample_rate_hz: f64,
    maximum_frames: u32,
    channels: u32,
}

/// One loaded instrument and the presentation-level facts the session needs
/// about it.
struct HostedPlugin {
    instance_id: InstanceId,
    plugin_id: String,
    /// Leaked deliberately, exactly as the desktop host does: an instance may
    /// hold pointers into the loaded plugin for its whole lifetime.
    runtime: &'static LoadedPlugin,
    instance: PluginInstance<'static>,
    input_channels: u32,
    presets: PresetCatalog,
    selected_sound_id: Option<String>,
    /// True when the package was installed into the page's plugin store, as
    /// opposed to shipped with the site.
    managed: bool,
}

/// One effect of the PLAY chain, built and ready to render.
struct ChainVoice {
    /// `<instrument instance>.fx.<effect id>`: what a panel addresses.
    instance_id: InstanceId,
    instance: PluginInstance<'static>,
    enabled: bool,
}

/// The page can render one instrument, but a Song Part may keep its Slots in
/// reusable child Racks rather than in the Part's own flat Slot list.
fn browser_voice_slots(library: &PerformanceLibrary, rack: &RackDefinition) -> Vec<RackSlot> {
    fn visit(
        library: &PerformanceLibrary,
        rack: &RackDefinition,
        path: &mut BTreeSet<String>,
        slots: &mut Vec<RackSlot>,
    ) {
        if !path.insert(rack.id.as_str().to_owned()) {
            return;
        }
        slots.extend(rack.slots.iter().filter(|slot| slot.enabled).cloned());
        if let Some(graph) = &rack.graph {
            for node in &graph.nodes {
                if let RackGraphNodeKind::Rack { rack_id } = &node.kind
                    && let Some(child) = library.rack(rack_id)
                {
                    visit(library, child, path, slots);
                }
            }
        }
        path.remove(rack.id.as_str());
    }

    let mut slots = Vec::new();
    visit(library, rack, &mut BTreeSet::new(), &mut slots);
    slots
}

pub struct BrowserHost {
    /// How the page opened its output, kept so plugins loaded later can be
    /// activated the same way the first ones were.
    stream: StreamFormat,
    store: SessionStore,
    /// The effects after the instrument on stage, in the order they play.
    chain: Vec<ChainVoice>,
    /// Where the session is written after every change, so the next visit
    /// opens on the instrument, program and mix that were left playing.
    checkpoint: SessionCheckpointStore,
    performance: PerformanceRepository,
    state_store: PluginStateStore,
    plugins: Vec<HostedPlugin>,
    audio: AudioEngine,
    /// The host sequencer: the transport and its lanes, advanced inside
    /// [`BrowserHost::render`] so pattern MIDI is staged sample-accurately
    /// before the active instrument runs.
    sequencer: rackforge_core::SequencerEngine,
    /// Per-block scratch for sequencer output, allocated once.
    sequencer_events: Vec<rackforge_plugin_api::abi::MidiEventV1>,
    audio_state: AudioOutputState,
    /// Notes a browser client is holding down, so a disconnect can release
    /// exactly the notes that connection owns.
    virtual_notes: BTreeMap<ClientId, BTreeSet<(u8, u8)>>,
    /// Portable LITTLE state for the bundled Arturia `.rfcontroller`. Web
    /// MIDI itself stays in the page; this owns no browser handle.
    controller: BrowserKeyLabController,
    controller_command_id: u64,
    next_audition_lease_id: u64,
    next_program_draft_id: u64,
    parameter_links: Vec<CompiledParameterLink>,
    /// RackForge's factory map for every controller it ships: the installed
    /// plugins' layouts on each controller's slots, as the native hosts offer
    /// them. The browser keeps no map of the player's, so these are the maps
    /// it shows, and the KeyLab's is the one it plays.
    controller_maps: Vec<ControllerMap>,
    /// The KeyLab's factory map, compiled for every loaded instrument.
    controller_map_links: Vec<CompiledParameterLink>,
    live_parameter_store: LiveParameterStateStore,
    live_parameter_dirty_at: Option<Instant>,
    storage_revision: u32,
    /// What PLAY was sounding before a Rack borrowed the voice, kept so
    /// leaving LIVE hands the performer back their own instrument rather than
    /// whichever Slot happened to play last.
    play_voice: Option<(InstanceId, Vec<u8>)>,
    warnings: Vec<String>,
}

impl BrowserHost {
    /// Boots from whatever the embedder mounted: scan the installed packages,
    /// load the portable instruments, restore the performance library and
    /// publish an initial session.
    pub fn open(sample_rate_hz: f64, maximum_frames: u32, output_channels: u32) -> Result<Self> {
        let data_root = PathBuf::from(DATA_ROOT);
        let stream = StreamFormat {
            sample_rate_hz,
            maximum_frames,
            channels: output_channels,
        };
        let mut warnings = Vec::new();
        let mut plugins = Vec::new();

        for root in package_roots(&data_root)? {
            match load_plugin(&root, &data_root, stream) {
                Ok(plugin) => plugins.push(plugin),
                Err(error) => warnings.push(format!("{}: {error:#}", root.display())),
            }
        }
        prefer_installed(&mut plugins);
        if plugins.is_empty() {
            // The reasons matter more than the count: a package that failed to
            // load is the usual cause, and its message is the only clue.
            bail!(
                "no playable instrument was found in {}{}",
                data_root.join(PLUGIN_DIRECTORY).display(),
                if warnings.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", warnings.join("; "))
                }
            );
        }

        let state_store = PluginStateStore::new(Some(&data_root))?;
        let live_parameter_store = LiveParameterStateStore::open(Some(&data_root))?;
        let performance = PerformanceRepository::load_or_empty(Some(&data_root))?;

        let session_id = SessionId::new("browser").map_err(|message| anyhow!(message))?;
        let checkpoint = SessionCheckpointStore::live(&data_root);

        let snapshot = checkpoint.restore(&session_id);
        let first_start = snapshot
            .as_ref()
            .is_ok_and(|state| state.active_mode.is_none());
        let restored = snapshot.unwrap_or_else(|error| {
            warnings.push(format!("Could not restore the previous session: {error:#}"));
            Default::default()
        });
        if restored.recovered_from_backup {
            warnings.push("Recovered the previous session from its backup".into());
        }
        // What the previous visit left playing. Anything unreadable or no
        // longer installed is ignored rather than refused: a performer opening
        // RackForge should get an instrument, not an explanation.
        for plugin in &mut plugins {
            if let Some(sound) = restored
                .selected_sounds
                .get(plugin.instance_id.as_str())
                .cloned()
                && plugin
                    .presets
                    .presets
                    .iter()
                    .any(|preset| preset.id == sound)
                && plugin.instance.load_preset(&sound).is_ok()
            {
                plugin.selected_sound_id = Some(sound);
            }
            for (parameter_index, value) in
                live_parameter_store.restored_values(&plugin.plugin_id, plugin.runtime.parameters())
            {
                if let Err(error) = rackforge_core::set_plugin_parameter(
                    plugin.runtime,
                    &mut plugin.instance,
                    parameter_index,
                    value,
                ) {
                    warnings.push(format!(
                        "{} live parameter {}: {error:#}",
                        plugin.plugin_id, parameter_index
                    ));
                }
            }
        }
        let instances: Vec<PluginInstanceState> =
            plugins.iter().map(session_instance_state).collect();
        // PLAY opens on an instrument. The effects are loaded beside them,
        // for the chain, and are never what the page starts playing.
        let instruments: Vec<PluginInstanceState> = instances
            .iter()
            .filter(|instance| !instance.effect)
            .cloned()
            .collect();
        let restored_instance = restored
            .active_instance_id
            .and_then(|id| InstanceId::new(id).ok())
            .filter(|id| {
                instruments
                    .iter()
                    .any(|instance| instance.instance_id == *id)
            });
        let active_instance_id = restored_instance.or_else(|| {
            rackforge_core::choose_opening_instrument(&instruments, |instance| {
                instance.plugin_id.as_str()
            })
            .map(|instance| instance.instance_id.clone())
        });
        let session = SessionState {
            schema_version: SESSION_SCHEMA_VERSION,
            revision: Revision::ZERO,
            active_mode: restored.active_mode.unwrap_or(SurfaceMode::Play),
            master_level: restored.master_level.unwrap_or(MasterLevel::UNITY),
            master_pan: restored.master_pan.unwrap_or(MasterPan::CENTER),
            live: performance.initial_live_state(),
            active_instance_id,
            instances,
            audition: None,
            program_draft: None,
            parameter_links: Vec::new(),
            play_chains: restored.play_chains,
            session_id,
        };

        let audio = AudioEngine::new(
            sample_rate_hz,
            maximum_frames,
            output_channels,
            session.master_level,
            session.master_pan,
        );
        let sequencer = rackforge_core::SequencerEngine::new(sample_rate_hz).ok_or_else(|| {
            anyhow::anyhow!("sample rate {sample_rate_hz} is outside the transport bounds")
        })?;
        let audio_state = browser_audio_state(sample_rate_hz, maximum_frames, output_channels);

        let mut host = Self {
            stream,
            checkpoint,
            chain: Vec::new(),
            store: SessionStore::new(session)?,
            performance,
            sequencer,
            sequencer_events: Vec::with_capacity(rackforge_core::sequencer::MAX_EVENTS_PER_BLOCK),
            state_store,
            plugins,
            audio,
            audio_state,
            virtual_notes: BTreeMap::new(),
            controller: BrowserKeyLabController::default(),
            controller_command_id: 1,
            next_audition_lease_id: 1,
            next_program_draft_id: 1,
            parameter_links: Vec::new(),
            controller_maps: browser_factory_maps(&data_root),
            controller_map_links: Vec::new(),
            live_parameter_store,
            live_parameter_dirty_at: None,
            storage_revision: 0,
            play_voice: None,
            warnings,
        };
        host.rebuild_parameter_links()?;
        // The chain the last visit left after the instrument now on stage.
        if let Some(chain) = host
            .store
            .state()
            .active_instance_id
            .clone()
            .and_then(|id| host.store.state().play_chain(&id).cloned())
            && let Err(failure) = host.build_chain(&chain)
        {
            eprintln!("PLAY_CHAIN_RESTORE_FAILED reason={}", failure.message);
        }
        host.sync_controller();
        if first_start {
            host.save_checkpoint();
        }
        Ok(host)
    }

    /// Writes the session where the next visit will look for it.
    ///
    /// A failure here costs the performer the next start's convenience and
    /// nothing else, so it is recorded rather than raised.
    fn save_checkpoint(&self) {
        if let Err(error) = self.checkpoint.save(self.store.state()) {
            eprintln!("SESSION_CHECKPOINT_ERROR {error:#}");
        }
    }

    /// Problems found while booting that did not stop the host from running,
    /// such as one package out of several failing to load.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn handle(&mut self, request: ControlRequest) -> ControlResponse {
        let response = match self.dispatch(request) {
            Ok(response) => response,
            Err(failure) => failure.into_response(),
        };
        self.sync_controller();
        response
    }

    fn dispatch(&mut self, request: ControlRequest) -> Result<ControlResponse, Failure> {
        match request {
            ControlRequest::Snapshot => Ok(ControlResponse::Snapshot {
                snapshot: Box::new(self.store.snapshot()),
            }),
            ControlRequest::PerformanceSnapshot => {
                let snapshot = self.performance_snapshot();
                Ok(ControlResponse::PerformanceSnapshot {
                    snapshot: Box::new(snapshot),
                })
            }
            ControlRequest::EditPerformance {
                expected_revision,
                edit,
            } => self.edit_performance(expected_revision, [edit]),
            ControlRequest::PluginPresets { plugin_id } => {
                let presets = self.host_presets(&plugin_id)?;
                Ok(ControlResponse::PluginPresets { plugin_id, presets })
            }
            ControlRequest::PluginPreset {
                plugin_id,
                preset_id,
            } => self
                .state_store
                .preset(&plugin_id, &preset_id)
                .map(|preset| ControlResponse::PluginPreset {
                    preset: Box::new(preset),
                })
                .map_err(|error| Failure::new(ControlErrorCode::NotFound, format!("{error:#}"))),
            ControlRequest::ExportPluginPreset {
                plugin_id,
                preset_id,
            } => {
                let plugin_name = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.plugin_id == plugin_id)
                    .map(|plugin| plugin.runtime.manifest().name.as_str())
                    .unwrap_or(&plugin_id);
                self.state_store
                    .export_preset_file(&plugin_id, &preset_id, plugin_name)
                    .map(|(file_name, file)| ControlResponse::PluginPresetExported {
                        file_name,
                        file: Box::new(file),
                    })
                    .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))
            }
            ControlRequest::InspectPluginPreset {
                target_plugin_id,
                file,
            } => {
                let plugin = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.plugin_id == target_plugin_id)
                    .ok_or_else(|| {
                        Failure::new(
                            ControlErrorCode::Unavailable,
                            format!("plugin {target_plugin_id} is not active in the browser"),
                        )
                    })?;
                self.state_store
                    .inspect_preset_file(
                        &target_plugin_id,
                        &plugin.runtime.manifest().version,
                        plugin.runtime.manifest().state_version,
                        &file,
                    )
                    .map(|preview| ControlResponse::PluginPresetInspected {
                        preview: Box::new(preview),
                    })
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::InvalidRequest, format!("{error:#}"))
                    })
            }
            ControlRequest::ImportPluginPreset {
                target_plugin_id,
                file,
                conflict_policy,
            } => {
                let (version, state_version) = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.plugin_id == target_plugin_id)
                    .map(|plugin| {
                        (
                            plugin.runtime.manifest().version.clone(),
                            plugin.runtime.manifest().state_version,
                        )
                    })
                    .ok_or_else(|| {
                        Failure::new(
                            ControlErrorCode::Unavailable,
                            format!("plugin {target_plugin_id} is not active in the browser"),
                        )
                    })?;
                let preset = self
                    .state_store
                    .import_preset_file(
                        &target_plugin_id,
                        &version,
                        state_version,
                        &file,
                        conflict_policy,
                    )
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                Ok(ControlResponse::PluginPresetImported {
                    preset: Box::new(preset),
                    presets: self.host_presets(&target_plugin_id)?,
                })
            }
            ControlRequest::SavePluginPreset { instance_id, name } => {
                self.save_plugin_preset(&instance_id, &name)
            }
            ControlRequest::LoadPluginPreset {
                instance_id,
                preset_id,
            } => self.load_plugin_preset(&instance_id, &preset_id),
            ControlRequest::RenamePluginPreset {
                plugin_id,
                preset_id,
                name,
            } => {
                let preset = self
                    .state_store
                    .rename_preset(&plugin_id, &preset_id, &name)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                Ok(ControlResponse::PluginPresetRenamed {
                    preset: Box::new(preset),
                    presets: self.host_presets(&plugin_id)?,
                })
            }
            ControlRequest::DeletePluginPreset {
                plugin_id,
                preset_id,
            } => {
                self.state_store
                    .delete_preset(&plugin_id, &preset_id)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                Ok(ControlResponse::PluginPresetDeleted {
                    plugin_id: plugin_id.clone(),
                    preset_id,
                    presets: self.host_presets(&plugin_id)?,
                })
            }
            ControlRequest::PluginParameters { instance_id } => {
                self.plugin_parameters(&instance_id)
            }
            ControlRequest::SetPluginParameter {
                instance_id,
                parameter_index,
                value,
            } => self.set_plugin_parameter(&instance_id, parameter_index, value),
            ControlRequest::MidiSources => {
                let mut sources = Vec::new();
                for link in &self.store.state().parameter_links {
                    if sources
                        .iter()
                        .any(|status: &MidiSourceStatus| status.source.id == link.source.source_id)
                    {
                        continue;
                    }
                    sources.push(MidiSourceStatus {
                        source: MidiSourceDescriptor {
                            id: MidiSourceId::new(link.source.source_id.to_string())
                                .expect("persisted source ids are validated"),
                            name: link.source.display_name.clone(),
                            primary: false,
                        },
                        connected: false,
                    });
                }
                Ok(ControlResponse::MidiSources { sources })
            }
            ControlRequest::BeginMidiLearn { .. }
            | ControlRequest::MidiLearnStatus { .. }
            | ControlRequest::CancelMidiLearn { .. } => Err(Failure::new(
                ControlErrorCode::Unavailable,
                "MIDI Learn is unavailable until this browser grants Web MIDI access",
            )),
            ControlRequest::AudioSnapshot => Ok(ControlResponse::AudioSnapshot {
                snapshot: Box::new(self.audio_state.clone()),
            }),
            ControlRequest::OutputMeter => Ok(ControlResponse::OutputMeter {
                meter: self.audio.take_output_meter(),
            }),
            // A page cannot reach an audio interface's inputs; the Rack
            // editor says so instead of routing a silence.
            ControlRequest::AudioInput => Ok(ControlResponse::AudioInput {
                input: rackforge_control_api::AudioInputStatus {
                    availability: rackforge_control_api::AudioInputAvailability::Unsupported,
                    ..Default::default()
                },
            }),
            ControlRequest::ApplyAudioOutput { .. } => Err(Failure::new(
                ControlErrorCode::Unavailable,
                "the browser host plays through the page's audio output, which it cannot reconfigure",
            )),
            // RackForge's factory maps, untouched: the browser keeps none of
            // the player's, so what each controller does in each plugin is
            // what RackForge offers it.
            ControlRequest::ControllerMaps => Ok(ControlResponse::ControllerMaps {
                controllers: Vec::new(),
                maps: self.controller_maps.clone(),
                takeover: Default::default(),
                factory_untouched: self
                    .controller_maps
                    .iter()
                    .map(|map| map.controller_id.clone())
                    .collect(),
                fn_open: Vec::new(),
            }),
            ControlRequest::MidiActivity { .. } => Ok(ControlResponse::MidiActivity {
                cursor: 0,
                events: Vec::new(),
            }),
            ControlRequest::VirtualMidi {
                client_id, message, ..
            } => self.virtual_midi(client_id, message),
            ControlRequest::Sequencer { command } => {
                self.sequencer
                    .apply(&command)
                    .map_err(|message| Failure::new(ControlErrorCode::InvalidRequest, message))?;
                Ok(ControlResponse::SequencerAccepted)
            }
            ControlRequest::SequencerStatus => Ok(ControlResponse::SequencerStatus {
                sequencer: self.sequencer.status(),
            }),
            ControlRequest::SequencerCaptureTake { lane } => {
                Ok(ControlResponse::SequencerCapture {
                    notes: self.sequencer.capture_take(lane),
                })
            }
            ControlRequest::ExportLiveShow { name } => {
                let exported_unix_ms =
                    rackforge_core::live_show::now_unix_ms().map_err(|error| {
                        Failure::new(ControlErrorCode::Internal, format!("{error:#}"))
                    })?;
                rackforge_core::live_show::assemble_live_show(
                    &name,
                    self.performance.library(),
                    &self.state_store,
                    exported_unix_ms,
                )
                .map(|mut file| {
                    let status = self.sequencer.status();
                    file.tempo_bpm = Some(status.tempo_bpm);
                    file.beats_per_bar = Some(status.beats_per_bar);
                    file.beat_unit = Some(status.beat_unit);
                    file.live = Some(self.store.state().live.clone());
                    ControlResponse::LiveShowExported {
                        file_name: rackforge_core::live_show::live_show_file_name(&name),
                        file: Box::new(file),
                    }
                })
                .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))
            }
            ControlRequest::InspectLiveShow { file } => {
                let installed = self.installed_plugin_versions();
                rackforge_core::live_show::inspect_live_show(
                    &file,
                    &installed,
                    self.performance.library(),
                )
                .map(|preview| ControlResponse::LiveShowInspected {
                    preview: Box::new(preview),
                })
                .map_err(|error| {
                    Failure::new(ControlErrorCode::InvalidRequest, format!("{error:#}"))
                })
            }
            ControlRequest::ImportLiveShow { file } => {
                let installed = self.installed_plugin_versions();
                let preview = rackforge_core::live_show::inspect_live_show(
                    &file,
                    &installed,
                    self.performance.library(),
                )
                .map_err(|error| {
                    Failure::new(ControlErrorCode::InvalidRequest, format!("{error:#}"))
                })?;
                rackforge_core::live_show::store_live_show_states(&file, &mut self.state_store)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                let revision = self.performance.revision();
                self.edit_performance(revision, rackforge_core::live_show::live_show_edits(&file))?;
                Ok(ControlResponse::LiveShowImported {
                    preview: Box::new(preview),
                    snapshot: Box::new(self.performance_snapshot()),
                })
            }
            ControlRequest::ReleaseVirtualMidi { client_id } => {
                self.release_virtual_midi(&client_id);
                Ok(ControlResponse::VirtualMidiReleased { client_id })
            }
            ControlRequest::Events { after_revision } => {
                let events = self.store.events_after(after_revision).map_err(|error| {
                    Failure::new(ControlErrorCode::Internal, format!("{error:#}"))
                })?;
                Ok(ControlResponse::Events {
                    current_revision: self.store.state().revision,
                    events,
                })
            }
            ControlRequest::Dispatch { envelope } => self.dispatch_command(envelope),
            ControlRequest::MaterializePluginState {
                plugin_id,
                sound_id,
            } => self.materialize_plugin_state(&plugin_id, sound_id),
            ControlRequest::PluginStateParameters { state } => self.plugin_state_parameters(&state),
            ControlRequest::SetPluginStateParameter {
                state,
                parameter_index,
                value,
            } => self.set_plugin_state_parameter(&state, parameter_index, value),
            other => Err(Failure::new(
                ControlErrorCode::Unavailable,
                format!(
                    "the browser host does not implement {}",
                    request_name(&other)
                ),
            )),
        }
    }

    /// Applies one library edit and reconciles the LIVE state with it, the way
    /// the appliance host does: a deleted Rack must stop sounding and must
    /// leave the session pointing at nothing rather than at a Rack that is
    /// gone.
    fn edit_performance(
        &mut self,
        expected_revision: LibraryRevision,
        edits: impl IntoIterator<Item = PerformanceEdit>,
    ) -> Result<ControlResponse, Failure> {
        let current = self.performance.revision();
        if current != expected_revision {
            return Err(Failure::new(
                ControlErrorCode::Conflict,
                format!(
                    "performance library changed: expected {}, current {}",
                    expected_revision.as_str(),
                    current.as_str()
                ),
            ));
        }
        let previous_live = self.store.state().live.clone();
        let mut live = previous_live.clone();
        self.performance
            .apply_edits(&expected_revision, edits, &mut live)
            .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;

        if previous_live.active_rack_id.is_some() && live.active_rack_id.is_none() {
            self.audio.silence();
        }
        if live != previous_live {
            self.store
                .record(None, SessionEvent::LiveStateReconciled { live })
                .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        }
        let snapshot = self.performance_snapshot();
        Ok(ControlResponse::PerformanceEdited {
            snapshot: Box::new(snapshot),
        })
    }

    fn installed_plugin_versions(&self) -> std::collections::BTreeMap<String, String> {
        self.plugins
            .iter()
            .map(|plugin| {
                (
                    plugin.plugin_id.clone(),
                    plugin.runtime.manifest().version.clone(),
                )
            })
            .collect()
    }

    fn performance_snapshot(&self) -> PerformanceSnapshot {
        PerformanceSnapshot {
            schema_version: PERFORMANCE_SNAPSHOT_SCHEMA_VERSION,
            revision: self.performance.revision(),
            library: self.performance.library().clone(),
            live: self.store.state().live.clone(),
        }
    }

    fn host_presets(&self, plugin_id: &str) -> Result<Vec<HostPresetSummary>, Failure> {
        self.state_store
            .list_presets(plugin_id)
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))
    }

    /// Captures what the instance is playing right now and files it as a host
    /// preset of that plugin.
    fn save_plugin_preset(
        &mut self,
        instance_id: &InstanceId,
        name: &str,
    ) -> Result<ControlResponse, Failure> {
        let plugin = self.plugin_mut(instance_id)?;
        let manifest = plugin.runtime.manifest();
        if !manifest.capabilities.contains(&Capability::State) {
            return Err(Failure::new(
                ControlErrorCode::Unavailable,
                "the plugin does not support complete state snapshots",
            ));
        }
        let plugin_id = plugin.plugin_id.clone();
        let version = manifest.version.clone();
        let state_version = manifest.state_version;
        let sound_id = plugin.selected_sound_id.clone();
        let bytes = plugin
            .instance
            .save_state()
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;

        let reference = self
            .state_store
            .put(&plugin_id, &version, state_version, sound_id, &bytes)
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        let preset = self
            .state_store
            .save_preset(name, reference)
            .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
        Ok(ControlResponse::PluginPresetSaved {
            preset: Box::new(preset),
            presets: self.host_presets(&plugin_id)?,
        })
    }

    /// Restores a stored state into the live instance and tells the session
    /// which sound the instance is on now, so surfaces stop advertising the
    /// program that was playing before.
    fn load_plugin_preset(
        &mut self,
        instance_id: &InstanceId,
        preset_id: &str,
    ) -> Result<ControlResponse, Failure> {
        let plugin_id = self.plugin_mut(instance_id)?.plugin_id.clone();
        let preset = self
            .state_store
            .preset(&plugin_id, preset_id)
            .map_err(|error| Failure::new(ControlErrorCode::NotFound, format!("{error:#}")))?;
        let installed_state_version = self
            .plugin_mut(instance_id)?
            .runtime
            .manifest()
            .state_version;
        if preset.state.state_version != installed_state_version {
            return Err(Failure::new(
                ControlErrorCode::Rejected,
                format!(
                    "preset state v{} is incompatible with installed state v{}",
                    preset.state.state_version, installed_state_version
                ),
            ));
        }
        let bytes = self
            .state_store
            .read(&preset.state)
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;

        let selected_sound_id = preset.state.selected_sound_id.clone();
        let plugin = self.plugin_mut(instance_id)?;
        plugin
            .instance
            .load_state(&bytes)
            .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
        plugin.selected_sound_id = selected_sound_id.clone();
        let plugin_id = plugin.plugin_id.clone();
        self.live_parameter_store.clear_plugin(&plugin_id);
        self.live_parameter_dirty_at = Some(Instant::now());
        self.flush_live_parameters(true);

        self.store
            .record(
                None,
                SessionEvent::PluginStateRestored {
                    instance_id: instance_id.clone(),
                    selected_sound_id,
                },
            )
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        Ok(ControlResponse::PluginPresetLoaded {
            preset: Box::new(preset),
            revision: self.store.state().revision,
        })
    }

    /// The chain's effects, built and activated in the order they play.
    ///
    /// Each one is a fresh instance of its plugin: the same effect may sit in
    /// a chain twice, on its own program and its own settings.
    fn build_chain(
        &mut self,
        chain: &rackforge_session_api::PlayChainState,
    ) -> Result<(), Failure> {
        let mut voices = Vec::with_capacity(chain.effects.len());
        for effect in &chain.effects {
            let instance_id = chain
                .effect_instance_id(&effect.id)
                .map_err(|message| Failure::new(ControlErrorCode::Rejected, message))?;
            let Some(plugin) = self
                .plugins
                .iter()
                .find(|plugin| plugin.plugin_id == effect.plugin_id)
            else {
                // A chain restored from a visit where the effect was installed
                // and this one where it is not: the rest still plays.
                eprintln!(
                    "PLAY_CHAIN_EFFECT_SKIPPED effect={} plugin={} reason=not_loaded",
                    effect.id, effect.plugin_id
                );
                continue;
            };
            let mut instance = plugin
                .runtime
                .create_instance()
                .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
            if let Some(program_id) = effect.program_id.as_deref()
                && let Err(error) = instance.load_preset(program_id)
            {
                eprintln!(
                    "PLAY_CHAIN_PROGRAM_SKIPPED effect={} program={program_id} reason={error:#}",
                    effect.id
                );
            }
            let audio = plugin.runtime.manifest().resolved_audio_contract();
            instance
                .activate(
                    self.stream.sample_rate_hz,
                    self.stream.maximum_frames,
                    audio.input_channels(),
                    self.stream.channels,
                )
                .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
            voices.push(ChainVoice {
                instance_id,
                instance,
                enabled: effect.enabled,
            });
        }
        self.chain = voices;
        Ok(())
    }

    /// The plugin an effect of the chain is an instance of, and where its
    /// voice sits: a panel addresses the voice, whose schema is its plugin's.
    fn chain_voice_mut(
        &mut self,
        instance_id: &InstanceId,
    ) -> Option<(&'static LoadedPlugin, &mut PluginInstance<'static>)> {
        let position = self
            .chain
            .iter()
            .position(|effect| effect.instance_id == *instance_id)?;
        let plugin_id = self
            .store
            .state()
            .play_chain_effect_owner(instance_id)
            .and_then(|owner| self.store.state().play_chain(owner))
            .and_then(|chain| {
                chain
                    .effects
                    .iter()
                    .find(|effect| chain.effect_instance_id(&effect.id).as_ref() == Ok(instance_id))
                    .map(|effect| effect.plugin_id.clone())
            })?;
        let runtime = self
            .plugins
            .iter()
            .find(|plugin| plugin.plugin_id == plugin_id)?
            .runtime;
        Some((runtime, &mut self.chain[position].instance))
    }

    fn plugin_parameters(&mut self, instance_id: &InstanceId) -> Result<ControlResponse, Failure> {
        if let Some((runtime, instance)) = self.chain_voice_mut(instance_id) {
            let schema = runtime.parameters().clone();
            let mut values = Vec::with_capacity(schema.parameters.len());
            for parameter in &schema.parameters {
                let index = parameter.index;
                let value = instance.get_parameter(index).map_err(|error| {
                    Failure::new(ControlErrorCode::Internal, format!("{error:#}"))
                })?;
                values.push(PluginParameterValue { index, value });
            }
            return Ok(ControlResponse::PluginParameters {
                panel_base64: panel_snapshot(instance)?,
                instance_id: instance_id.clone(),
                schema: Box::new(schema),
                values,
            });
        }
        let plugin = self.plugin_mut(instance_id)?;
        let schema = plugin.runtime.parameters().clone();
        let mut values = Vec::with_capacity(schema.parameters.len());
        for parameter in &schema.parameters {
            let index = parameter.index;
            let value = plugin
                .instance
                .get_parameter(index)
                .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
            values.push(PluginParameterValue { index, value });
        }
        Ok(ControlResponse::PluginParameters {
            panel_base64: panel_snapshot(&mut plugin.instance)?,
            instance_id: instance_id.clone(),
            schema: Box::new(schema),
            values,
        })
    }

    fn set_plugin_parameter(
        &mut self,
        instance_id: &InstanceId,
        parameter_index: u32,
        value: f64,
    ) -> Result<ControlResponse, Failure> {
        // An effect of the chain takes the write in its own voice. Its value
        // is not kept in the live-parameter store: that store is per plugin,
        // and a chain may hold the same effect twice on different settings.
        if let Some((runtime, instance)) = self.chain_voice_mut(instance_id) {
            let value =
                rackforge_core::set_plugin_parameter(runtime, instance, parameter_index, value)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
            return Ok(ControlResponse::PluginParameterSet {
                instance_id: instance_id.clone(),
                parameter_index,
                value,
            });
        }
        let index = self
            .plugins
            .iter()
            .position(|plugin| plugin.instance_id == *instance_id)
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::NotFound,
                    format!("no plugin instance {instance_id}"),
                )
            })?;
        let plugin = &mut self.plugins[index];
        let value = rackforge_core::set_plugin_parameter(
            plugin.runtime,
            &mut plugin.instance,
            parameter_index,
            value,
        )
        .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
        self.live_parameter_store
            .record(
                &plugin.plugin_id,
                &plugin.runtime.manifest().version,
                plugin.runtime.parameters(),
                parameter_index,
                value,
            )
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        self.live_parameter_dirty_at = Some(Instant::now());
        Ok(ControlResponse::PluginParameterSet {
            instance_id: instance_id.clone(),
            parameter_index,
            value,
        })
    }

    fn virtual_midi(
        &mut self,
        client_id: ClientId,
        message: VirtualMidiMessage,
    ) -> Result<ControlResponse, Failure> {
        message
            .validate()
            .map_err(|message| Failure::new(ControlErrorCode::InvalidRequest, message))?;
        let notes = self.virtual_notes.entry(client_id.clone()).or_default();
        let channel = message.status & 0x0f;
        match message.status & 0xf0 {
            0x90 if message.data2 > 0 => {
                notes.insert((channel, message.data1));
            }
            0x80 | 0x90 => {
                notes.remove(&(channel, message.data1));
            }
            _ => {}
        }
        let active_notes = notes.len() as u16;
        if !self.feed_sequencer_input([message.status, message.data1, message.data2], 3) {
            self.audio
                .push_midi(0, [message.status, message.data1, message.data2], 3);
        }
        Ok(ControlResponse::VirtualMidiAccepted {
            client_id,
            active_notes,
        })
    }

    /// Releases every note a client is still holding. A page that navigates
    /// away must not leave the instrument sounding.
    fn release_virtual_midi(&mut self, client_id: &ClientId) {
        let Some(notes) = self.virtual_notes.remove(client_id) else {
            return;
        };
        for (channel, note) in notes {
            self.audio.push_midi(0, [0x80 | channel, note, 0], 3);
        }
    }

    fn dispatch_command(&mut self, envelope: CommandEnvelope) -> Result<ControlResponse, Failure> {
        if let Some(expected) = envelope.expected_revision
            && expected != self.store.state().revision
        {
            return Err(Failure::conflict(self.store.state().revision));
        }
        let command_ref = CommandRef {
            client_id: envelope.client_id.clone(),
            command_id: envelope.command_id,
        };
        let events = self.apply(envelope.command, &command_ref)?;
        Ok(ControlResponse::CommandApplied {
            client_id: envelope.client_id,
            command_id: envelope.command_id,
            revision: self.store.state().revision,
            events,
        })
    }

    fn apply(
        &mut self,
        command: SessionCommand,
        command_ref: &CommandRef,
    ) -> Result<Vec<EventEnvelope>, Failure> {
        let mut preceding: Vec<EventEnvelope> = Vec::new();
        let event = match command {
            SessionCommand::SetMasterLevel { level } => {
                self.audio.set_master_level(level);
                SessionEvent::MasterLevelChanged { level }
            }
            SessionCommand::SetMasterPan { pan } => {
                self.audio.set_master_pan(pan);
                SessionEvent::MasterPanChanged { pan }
            }
            SessionCommand::SetActiveMode { mode } => {
                if mode != SurfaceMode::Live {
                    if let Some((instance_id, state)) = self.play_voice.take() {
                        preceding.extend(self.restore_play_voice(
                            &instance_id,
                            state,
                            command_ref,
                        )?);
                    }
                    // The gate can be holding keys at the moment the mode
                    // changes, and those note-offs are about to be filtered
                    // out on their way in. Panic stops the transport and
                    // flushes every lane, so nothing is left sounding by a
                    // key that was down when the performer walked off.
                    if let Err(reason) = self
                        .sequencer
                        .apply(&rackforge_control_api::SequencerCommand::TransportPanic)
                    {
                        eprintln!("SEQUENCER_PANIC_REJECTED reason={reason}");
                    }
                    // Walking off stage takes the Rack off it too. Leaving the
                    // target set meant coming back to LIVE found the Rack
                    // still lit as Playing, hours after its sound had been
                    // handed back to PLAY.
                    let live = self.store.state().live.clone();
                    if live.active.is_some() {
                        let mut released = live;
                        released.deactivate();
                        preceding.push(
                            self.store
                                .record(
                                    Some(command_ref.clone()),
                                    SessionEvent::LiveStateReconciled { live: released },
                                )
                                .map_err(|error| {
                                    Failure::new(ControlErrorCode::Internal, format!("{error:#}"))
                                })?,
                        );
                    }
                }
                SessionEvent::ActiveModeChanged { mode }
            }
            SessionCommand::SetLiveBrowseMode { mode } => {
                SessionEvent::LiveBrowseModeChanged { mode }
            }
            SessionCommand::ActivateLiveTarget { location } => {
                if self.store.state().active_mode != SurfaceMode::Live {
                    return Err(Failure::new(
                        ControlErrorCode::Rejected,
                        "LIVE targets can only be activated while LIVE is active",
                    ));
                }
                // Every saved Rack loads, as on the other hosts: `enabled`
                // stays in the data, unused.
                let (rack, part_commands) = {
                    let library = self.performance.library();
                    let rack = library.resolve_playable(&location).map_err(|error| {
                        Failure::new(ControlErrorCode::NotFound, error.to_string())
                    })?;
                    let commands = library
                        .resolve_part(&location)
                        .map(|part| {
                            rackforge_core::sequencer::part_launch_commands(part, &library.patterns)
                        })
                        .unwrap_or_default();
                    (rack, commands)
                };
                // The page renders one voice: a Rack sounds through its first
                // instrument Slot. The render pool that mixes several Slots on
                // every other host has no threads to run on in a page.
                let (plugin_id, state, unsounded_slots) = self.first_instrument_slot(&rack)?;
                preceding.extend(self.sound_rack_slot(
                    &plugin_id,
                    state,
                    unsounded_slots,
                    command_ref,
                )?);
                // The Part's patterns go out once the Rack sounds. A binding
                // that fails must never fail the activation.
                for command in &part_commands {
                    if let Err(reason) = self.sequencer.apply(command) {
                        eprintln!("SEQUENCER_PART_QUEUE_REJECTED reason={reason}");
                    }
                }
                SessionEvent::LiveTargetActivated {
                    location,
                    rack_id: rack.id.clone(),
                }
            }
            SessionCommand::PreviewRack { rack } => {
                // An unsaved draft is auditioned exactly the way an activated
                // Rack sounds, so what a performer hears while building one is
                // what they will hear on stage. The persisted LIVE target is
                // deliberately untouched.
                let (plugin_id, state, unsounded_slots) = self.first_instrument_slot(&rack)?;
                preceding.extend(self.sound_rack_slot(
                    &plugin_id,
                    state,
                    unsounded_slots,
                    command_ref,
                )?);
                self.save_checkpoint();
                return Ok(preceding);
            }
            SessionCommand::SelectPlugin { instance_id } => {
                self.plugin_mut(&instance_id)?;
                self.audio.silence();
                // The instrument that leaves takes its effects with it, and
                // the one arriving brings its own.
                let chain = self.store.state().play_chain(&instance_id).cloned();
                match chain {
                    Some(chain) => self.build_chain(&chain)?,
                    None => self.chain.clear(),
                }
                SessionEvent::ActiveInstanceChanged { instance_id }
            }
            SessionCommand::SelectSound {
                instance_id,
                sound_id,
            } => {
                // An effect of the chain takes its program in its own voice,
                // and the chain remembers which: the same effect twice is two
                // settings, and a voice rebuilt later comes up on the one its
                // panel chose. The instrument's own path is below.
                if let Some(mut chain) = self
                    .store
                    .state()
                    .play_chain_effect_owner(&instance_id)
                    .filter(|owner| self.store.state().active_instance_id.as_ref() == Some(*owner))
                    .and_then(|owner| self.store.state().play_chain(owner))
                    .cloned()
                {
                    let Some(effect) = chain.effects.iter_mut().find(|effect| {
                        chain_effect_instance(&chain_owner_of(&instance_id), effect).as_deref()
                            == Some(instance_id.as_str())
                    }) else {
                        return Err(Failure::new(
                            ControlErrorCode::NotFound,
                            format!("unknown effect {instance_id} in the PLAY chain"),
                        ));
                    };
                    effect.program_id = Some(sound_id.clone());
                    let Some(voice) = self
                        .chain
                        .iter_mut()
                        .find(|voice| voice.instance_id == instance_id)
                    else {
                        return Err(Failure::new(
                            ControlErrorCode::NotFound,
                            format!("effect {instance_id} is not running"),
                        ));
                    };
                    voice.instance.load_preset(&sound_id).map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                    SessionEvent::PlayChainChanged { chain }
                } else {
                    let plugin = self.plugin_mut(&instance_id)?;
                    plugin.instance.load_preset(&sound_id).map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                    plugin.selected_sound_id = Some(sound_id.clone());
                    let plugin_id = plugin.plugin_id.clone();
                    self.live_parameter_store.clear_plugin(&plugin_id);
                    self.live_parameter_dirty_at = Some(Instant::now());
                    self.flush_live_parameters(true);
                    SessionEvent::SoundSelected {
                        instance_id,
                        sound_id,
                    }
                }
            }
            SessionCommand::BeginProgramEdit {
                instance_id,
                program_id,
            } => {
                if self.store.state().active_instance_id.as_ref() != Some(&instance_id) {
                    return Err(Failure::new(
                        ControlErrorCode::Conflict,
                        "program editing requires the active instrument",
                    ));
                }
                if self.store.state().audition.is_some()
                    || self.store.state().program_draft.is_some()
                {
                    return Err(Failure::new(
                        ControlErrorCode::Conflict,
                        "another audition or program edit is already active",
                    ));
                }
                let previous_sound_id = self
                    .store
                    .state()
                    .instance(&instance_id)
                    .and_then(|instance| instance.selected_sound_id.clone());
                let request = ProgramEditRequest::new(program_id.clone());
                let plugin = self.plugin_mut(&instance_id)?;
                let prepared = plugin
                    .instance
                    .begin_program_edit(&request)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                if prepared.document.plugin_id != plugin.plugin_id {
                    return Err(Failure::new(
                        ControlErrorCode::Internal,
                        "plugin prepared a program for a different plugin",
                    ));
                }
                let editor = plugin
                    .instance
                    .program_editor_view(&prepared.document)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                plugin.instance.reset().map_err(|error| {
                    Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                })?;
                preview_prepared_program(plugin, &prepared)?;
                let lease_id = self.next_audition_lease_id;
                self.next_audition_lease_id = self.next_audition_lease_id.wrapping_add(1).max(1);
                let draft_id = self.next_program_draft_id;
                self.next_program_draft_id = self.next_program_draft_id.wrapping_add(1).max(1);
                let draft = program_draft_state(
                    draft_id,
                    instance_id.clone(),
                    program_id,
                    &prepared,
                    editor,
                    false,
                )?;
                return self.record_events(
                    command_ref,
                    vec![
                        SessionEvent::AuditionStarted {
                            lease_id,
                            instance_id,
                            previous_sound_id,
                        },
                        SessionEvent::ProgramEditStarted { draft },
                    ],
                );
            }
            SessionCommand::KeepAuditionAlive { lease_id } => {
                validate_audition_lease(
                    self.store
                        .state()
                        .audition
                        .as_ref()
                        .map(|audition| audition.lease_id),
                    lease_id,
                )?;
                return Ok(Vec::new());
            }
            SessionCommand::ReplaceProgramDraft {
                draft_id,
                document_json,
            } => {
                let draft = self.program_draft(draft_id)?;
                self.require_program_audition(&draft)?;
                let document: ProgramDocument =
                    serde_json::from_str(&document_json).map_err(|error| {
                        Failure::new(
                            ControlErrorCode::InvalidRequest,
                            format!("invalid program document JSON: {error}"),
                        )
                    })?;
                let previous: ProgramDocument = serde_json::from_str(&draft.document_json)
                    .map_err(|error| {
                        Failure::new(
                            ControlErrorCode::Internal,
                            format!("stored program draft is invalid: {error}"),
                        )
                    })?;
                if document.id != previous.id || document.plugin_id != previous.plugin_id {
                    return Err(Failure::new(
                        ControlErrorCode::Rejected,
                        "program identity cannot change while editing",
                    ));
                }
                let plugin = self.plugin_mut(&draft.instance_id)?;
                let prepared =
                    plugin
                        .instance
                        .prepare_program_save(&document)
                        .map_err(|error| {
                            Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                        })?;
                let editor = plugin
                    .instance
                    .program_editor_view(&prepared.document)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                preview_prepared_program(plugin, &prepared)?;
                let updated = program_draft_state(
                    draft_id,
                    draft.instance_id.clone(),
                    draft.original_program_id,
                    &prepared,
                    editor,
                    true,
                )?;
                return self.record_events(
                    command_ref,
                    vec![
                        SessionEvent::ProgramDraftUpdated {
                            draft: updated.clone(),
                        },
                        SessionEvent::SoundSelected {
                            instance_id: updated.instance_id.clone(),
                            sound_id: updated.preview_sound_id,
                        },
                    ],
                );
            }
            SessionCommand::PreviewProgramDraft {
                draft_id,
                document_json,
            } => {
                let draft = self.program_draft(draft_id)?;
                self.require_program_audition(&draft)?;
                let document: ProgramDocument =
                    serde_json::from_str(&document_json).map_err(|error| {
                        Failure::new(
                            ControlErrorCode::InvalidRequest,
                            format!("invalid preview program document JSON: {error}"),
                        )
                    })?;
                let confirmed: ProgramDocument = serde_json::from_str(&draft.document_json)
                    .map_err(|error| {
                        Failure::new(
                            ControlErrorCode::Internal,
                            format!("stored program draft is invalid: {error}"),
                        )
                    })?;
                if document.id != confirmed.id || document.plugin_id != confirmed.plugin_id {
                    return Err(Failure::new(
                        ControlErrorCode::Rejected,
                        "program identity cannot change during preview",
                    ));
                }
                let plugin = self.plugin_mut(&draft.instance_id)?;
                let prepared =
                    plugin
                        .instance
                        .prepare_program_save(&document)
                        .map_err(|error| {
                            Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                        })?;
                preview_prepared_program(plugin, &prepared)?;
                return Ok(Vec::new());
            }
            SessionCommand::EditProgramDraftField {
                draft_id,
                field_id,
                value,
                preview,
            } => {
                let draft = self.program_draft(draft_id)?;
                self.require_program_audition(&draft)?;
                let document: ProgramDocument = serde_json::from_str(&draft.document_json)
                    .map_err(|error| {
                        Failure::new(
                            ControlErrorCode::Internal,
                            format!("stored program draft is invalid: {error}"),
                        )
                    })?;
                let request = ProgramFieldEditRequest {
                    schema_version: rackforge_plugin_api::PROGRAM_EDITOR_SCHEMA_VERSION,
                    document,
                    field_id,
                    value,
                };
                request.validate().map_err(|error| {
                    Failure::new(ControlErrorCode::InvalidRequest, error.to_string())
                })?;
                let plugin = self.plugin_mut(&draft.instance_id)?;
                let prepared = plugin
                    .instance
                    .apply_program_edit(&request)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                let editor = plugin
                    .instance
                    .program_editor_view(&prepared.document)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                preview_prepared_program(plugin, &prepared)?;
                if preview {
                    return Ok(Vec::new());
                }
                let updated = program_draft_state(
                    draft_id,
                    draft.instance_id,
                    draft.original_program_id,
                    &prepared,
                    editor,
                    true,
                )?;
                return self.record_events(
                    command_ref,
                    vec![
                        SessionEvent::ProgramDraftUpdated {
                            draft: updated.clone(),
                        },
                        SessionEvent::SoundSelected {
                            instance_id: updated.instance_id.clone(),
                            sound_id: updated.preview_sound_id,
                        },
                    ],
                );
            }
            SessionCommand::RestoreProgramDraftPreview { draft_id } => {
                let draft = self.program_draft(draft_id)?;
                self.require_program_audition(&draft)?;
                let document: ProgramDocument = serde_json::from_str(&draft.document_json)
                    .map_err(|error| {
                        Failure::new(
                            ControlErrorCode::Internal,
                            format!("stored program draft is invalid: {error}"),
                        )
                    })?;
                let plugin = self.plugin_mut(&draft.instance_id)?;
                let prepared =
                    plugin
                        .instance
                        .prepare_program_save(&document)
                        .map_err(|error| {
                            Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                        })?;
                preview_prepared_program(plugin, &prepared)?;
                return Ok(Vec::new());
            }
            SessionCommand::SaveProgramDraft { draft_id } => {
                let draft = self.program_draft(draft_id)?;
                let audition = self.require_program_audition(&draft)?;
                let document: ProgramDocument = serde_json::from_str(&draft.document_json)
                    .map_err(|error| {
                        Failure::new(
                            ControlErrorCode::Internal,
                            format!("stored program draft is invalid: {error}"),
                        )
                    })?;
                let prepared = PreparedProgram {
                    schema_version: rackforge_plugin_api::PROGRAM_EDIT_SCHEMA_VERSION,
                    storage_path: draft.storage_path.clone(),
                    preview_sound_id: draft.preview_sound_id,
                    document,
                    artifacts: draft.artifacts,
                };
                prepared.validate().map_err(|error| {
                    Failure::new(
                        ControlErrorCode::Internal,
                        format!("stored prepared program is invalid: {error}"),
                    )
                })?;
                PluginStorage::new(Path::new(DATA_ROOT))
                    .save_prepared_program(&prepared)
                    .map_err(|error| {
                        Failure::new(
                            ControlErrorCode::Rejected,
                            format!("saving program: {error:#}"),
                        )
                    })?;
                let plugin = self.plugin_mut(&draft.instance_id)?;
                plugin
                    .instance
                    .install_program(&prepared)
                    .map_err(|error| {
                        Failure::new(ControlErrorCode::Rejected, format!("{error:#}"))
                    })?;
                let catalog = plugin.instance.preset_catalog().map_err(|error| {
                    Failure::new(ControlErrorCode::Internal, format!("{error:#}"))
                })?;
                let preset_id = format!("custom.{}", prepared.document.id);
                let preset = catalog
                    .presets
                    .iter()
                    .find(|preset| preset.id == preset_id)
                    .ok_or_else(|| {
                        Failure::new(
                            ControlErrorCode::Internal,
                            "installed program is missing from the plugin catalog",
                        )
                    })?
                    .clone();
                plugin.presets = catalog;
                restore_program_selection(plugin, audition.previous_sound_id.as_deref())?;
                let sound = sound_summary(&preset);
                return self.record_events(
                    command_ref,
                    vec![
                        SessionEvent::ProgramSaved {
                            draft_id,
                            instance_id: draft.instance_id.clone(),
                            sound,
                        },
                        SessionEvent::AuditionEnded {
                            lease_id: audition.lease_id,
                            instance_id: draft.instance_id,
                            restored_sound_id: audition.previous_sound_id,
                            reason: AuditionEndReason::Released,
                        },
                    ],
                );
            }
            SessionCommand::CancelProgramEdit { draft_id } => {
                let draft = self.program_draft(draft_id)?;
                let audition = self.require_program_audition(&draft)?;
                let plugin = self.plugin_mut(&draft.instance_id)?;
                restore_program_selection(plugin, audition.previous_sound_id.as_deref())?;
                return self.record_events(
                    command_ref,
                    vec![
                        SessionEvent::ProgramEditCancelled {
                            draft_id,
                            instance_id: draft.instance_id.clone(),
                        },
                        SessionEvent::AuditionEnded {
                            lease_id: audition.lease_id,
                            instance_id: draft.instance_id,
                            restored_sound_id: audition.previous_sound_id,
                            reason: AuditionEndReason::Cancelled,
                        },
                    ],
                );
            }
            SessionCommand::SetPlayChain {
                instrument_id,
                effects,
            } => {
                let chain = rackforge_session_api::PlayChainState {
                    instrument_id,
                    effects,
                };
                chain
                    .validate()
                    .map_err(|message| Failure::new(ControlErrorCode::Rejected, message))?;
                for effect in &chain.effects {
                    let Some(plugin) = self
                        .plugins
                        .iter()
                        .find(|plugin| plugin.plugin_id == effect.plugin_id)
                    else {
                        return Err(Failure::new(
                            ControlErrorCode::NotFound,
                            format!("unknown plugin {}", effect.plugin_id),
                        ));
                    };
                    if plugin.runtime.manifest().kind != PluginKind::Effect {
                        return Err(Failure::new(
                            ControlErrorCode::Rejected,
                            format!("{} is not an effect plugin", effect.plugin_id),
                        ));
                    }
                }
                if self.store.state().active_instance_id.as_ref() == Some(&chain.instrument_id) {
                    self.build_chain(&chain)?;
                }
                SessionEvent::PlayChainChanged { chain }
            }
            SessionCommand::UpsertParameterLink { link } => {
                let plugin = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.instance_id.as_str() == link.instance_id)
                    .ok_or_else(|| {
                        Failure::new(
                            ControlErrorCode::NotFound,
                            format!("no plugin instance {}", link.instance_id),
                        )
                    })?;
                CompiledParameterLink::new(
                    link.clone(),
                    MidiSourceKey::new(1),
                    plugin.runtime.parameters(),
                )
                .map_err(|error| {
                    Failure::new(
                        ControlErrorCode::Rejected,
                        format!("invalid MIDI parameter link: {error:#}"),
                    )
                })?;
                SessionEvent::ParameterLinkUpserted { link }
            }
            SessionCommand::RemoveParameterLink { link_id } => {
                if !self
                    .store
                    .state()
                    .parameter_links
                    .iter()
                    .any(|link| link.id == link_id)
                {
                    return Err(Failure::new(
                        ControlErrorCode::NotFound,
                        format!("no MIDI parameter link {link_id}"),
                    ));
                }
                SessionEvent::ParameterLinkRemoved { link_id }
            }
            other => {
                return Err(Failure::new(
                    ControlErrorCode::Unavailable,
                    format!(
                        "the browser host does not implement {} yet",
                        command_name(&other)
                    ),
                ));
            }
        };
        let recorded = self
            .store
            .record(Some(command_ref.clone()), event)
            .map(|envelope| {
                let mut events = preceding;
                events.push(envelope);
                events
            })
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        if recorded.iter().any(|envelope| {
            matches!(
                envelope.event,
                SessionEvent::ParameterLinkUpserted { .. }
                    | SessionEvent::ParameterLinkRemoved { .. }
            )
        }) {
            self.rebuild_parameter_links().map_err(|error| {
                Failure::new(
                    ControlErrorCode::Internal,
                    format!("rebuilding MIDI parameter links: {error:#}"),
                )
            })?;
        }
        self.save_checkpoint();
        Ok(recorded)
    }

    /// Finds a loaded plugin by identity rather than by running instance.
    ///
    /// Rack Slot state is addressed by plugin id: a slot names the instrument
    /// it carries, not the instance PLAY happens to be holding.
    fn hosted_plugin(&self, plugin_id: &str) -> Result<&HostedPlugin, Failure> {
        self.plugins
            .iter()
            .find(|plugin| plugin.plugin_id == plugin_id)
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::Unavailable,
                    format!("plugin {plugin_id} is not loaded in this page"),
                )
            })
    }

    /// The plugin a state reference addresses, once the reference has been
    /// checked against the version actually installed here.
    fn state_editor_runtime(
        &self,
        state: &PluginStateReference,
    ) -> Result<&'static LoadedPlugin, Failure> {
        let runtime = self.hosted_plugin(&state.plugin_id)?.runtime;
        validate_state_reference(runtime, state).map_err(|error| {
            Failure::new(
                ControlErrorCode::Rejected,
                format!("incompatible Rack Slot state: {error:#}"),
            )
        })?;
        Ok(runtime)
    }

    /// Captures a plugin's initial state so a Rack Slot can carry it.
    ///
    /// Desktop and Android reach the plugin over the audio thread and wait on
    /// a reply channel; here the loaded plugins are fields of this struct, so
    /// the same work is a direct call. The instance opened here never joins
    /// the audio graph, so filling a slot cannot disturb what PLAY is
    /// sounding.
    fn materialize_plugin_state(
        &mut self,
        plugin_id: &str,
        requested_sound_id: Option<String>,
    ) -> Result<ControlResponse, Failure> {
        let plugin = self.hosted_plugin(plugin_id)?;
        let runtime = plugin.runtime;
        if let Some(sound_id) = requested_sound_id.as_deref()
            && !plugin
                .presets
                .presets
                .iter()
                .any(|preset| preset.id == sound_id)
        {
            return Err(Failure::new(
                ControlErrorCode::NotFound,
                format!("plugin {plugin_id} does not provide sound {sound_id:?}"),
            ));
        }
        let manifest = runtime.manifest();
        if !manifest.capabilities.contains(&Capability::State) {
            return Err(Failure::new(
                ControlErrorCode::Unavailable,
                format!("plugin {plugin_id} does not support complete state snapshots"),
            ));
        }
        // A slot without an explicit program still needs a complete, portable
        // identity: prefer what the instance is on, then its first program.
        let sound_id = requested_sound_id
            .or_else(|| plugin.selected_sound_id.clone())
            .or_else(|| {
                plugin
                    .presets
                    .presets
                    .first()
                    .map(|preset| preset.id.clone())
            });
        let version = manifest.version.clone();
        let state_version = manifest.state_version;
        let bytes = (|| -> Result<Vec<u8>> {
            let mut isolated = runtime.create_instance()?;
            if let Some(sound_id) = sound_id.as_deref() {
                isolated.load_preset(sound_id)?;
            }
            isolated.save_state()
        })()
        .map_err(|error| {
            Failure::new(
                ControlErrorCode::Rejected,
                format!("could not materialize Rack Slot state: {error:#}"),
            )
        })?;
        let state = self
            .state_store
            .put(plugin_id, &version, state_version, sound_id, &bytes)
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        Ok(ControlResponse::PluginStateMaterialized {
            state: Box::new(state),
        })
    }

    /// Reads the parameter surface of stored Rack Slot state.
    fn plugin_state_parameters(
        &mut self,
        state: &PluginStateReference,
    ) -> Result<ControlResponse, Failure> {
        let runtime = self.state_editor_runtime(state)?;
        let bytes = self.state_store.read(state).map_err(|error| {
            Failure::new(
                ControlErrorCode::NotFound,
                format!("Rack Slot state is unavailable: {error:#}"),
            )
        })?;
        let (schema, values) = (|| -> Result<_> {
            let mut editor = IsolatedPluginStateEditor::open(runtime, &BTreeMap::new(), &bytes)?;
            editor.parameters()
        })()
        .map_err(|error| {
            Failure::new(
                ControlErrorCode::Rejected,
                format!("could not read Rack Slot parameters: {error:#}"),
            )
        })?;
        Ok(ControlResponse::PluginStateParameters {
            state: Box::new(state.clone()),
            schema: Box::new(schema),
            values,
        })
    }

    /// Edits one parameter of stored Rack Slot state.
    ///
    /// State is immutable, so the edit produces a new reference rather than
    /// changing the old one: the caller swaps its slot over to what comes
    /// back.
    fn set_plugin_state_parameter(
        &mut self,
        state: &PluginStateReference,
        parameter_index: u32,
        value: f64,
    ) -> Result<ControlResponse, Failure> {
        if !value.is_finite() {
            return Err(Failure::new(
                ControlErrorCode::InvalidRequest,
                "plugin parameter value must be finite",
            ));
        }
        let runtime = self.state_editor_runtime(state)?;
        let bytes = self.state_store.read(state).map_err(|error| {
            Failure::new(
                ControlErrorCode::NotFound,
                format!("Rack Slot state is unavailable: {error:#}"),
            )
        })?;
        let (canonical, edited) = (|| -> Result<(f64, Vec<u8>)> {
            let mut editor = IsolatedPluginStateEditor::open(runtime, &BTreeMap::new(), &bytes)?;
            let canonical = editor.set_parameter(parameter_index, value)?;
            Ok((canonical, editor.save_state()?))
        })()
        .map_err(|error| {
            Failure::new(
                ControlErrorCode::Rejected,
                format!("could not edit Rack Slot parameter: {error:#}"),
            )
        })?;
        let manifest = runtime.manifest();
        let next = self
            .state_store
            .put(
                &manifest.id,
                &manifest.version,
                manifest.state_version,
                state.selected_sound_id.clone(),
                &edited,
            )
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        Ok(ControlResponse::PluginStateParameterSet {
            state: Box::new(next),
            parameter_index,
            value: canonical,
        })
    }

    /// Points the voice at a Rack Slot's instrument and gives it the Slot's
    /// sound, remembering what PLAY was holding on the way through.
    /// The Slot a Rack sounds through on this one-voice host: its first
    /// enabled Slot whose plugin is an installed instrument -- an effect
    /// cannot be the voice, nothing would play into it -- and how many other
    /// enabled Slots stay silent.
    fn first_instrument_slot(
        &self,
        rack: &RackDefinition,
    ) -> Result<(String, Option<PluginStateReference>, usize), Failure> {
        let enabled = browser_voice_slots(self.performance.library(), rack);
        let slot = enabled
            .iter()
            .find(|slot| {
                self.plugins.iter().any(|plugin| {
                    plugin.plugin_id == slot.plugin_id
                        && plugin.runtime.manifest().kind == PluginKind::Instrument
                })
            })
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::Rejected,
                    if enabled.is_empty() {
                        format!("{} has no enabled Slots", rack.name)
                    } else {
                        format!("{} has no instrument installed here", rack.name)
                    },
                )
            })?;
        Ok((
            slot.plugin_id.clone(),
            slot.state.clone(),
            enabled.len().saturating_sub(1),
        ))
    }

    fn sound_rack_slot(
        &mut self,
        plugin_id: &str,
        state: Option<PluginStateReference>,
        unsounded_slots: usize,
        command_ref: &CommandRef,
    ) -> Result<Vec<EventEnvelope>, Failure> {
        let instance_id = self
            .plugins
            .iter()
            .find(|plugin| plugin.plugin_id == plugin_id)
            .map(|plugin| plugin.instance_id.clone())
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::Unavailable,
                    format!("the Rack needs {plugin_id}, which is not installed here"),
                )
            })?;
        let previous = self.store.state().active_instance_id.clone();
        let already_sounding = previous.as_ref() == Some(&instance_id);
        // Take the snapshot before anything is overwritten, and only the first
        // time: a second Rack must not record the first Rack's sound as the
        // one PLAY was holding.
        if self.play_voice.is_none()
            && let Some(previous) = previous
        {
            let saved = self
                .plugins
                .iter_mut()
                .find(|plugin| plugin.instance_id == previous)
                .and_then(|plugin| plugin.instance.save_state().ok());
            // A voice whose state cannot be read is still worth remembering by
            // name; the performer gets their instrument back even if its knobs
            // do not survive.
            eprintln!(
                "PLAY_VOICE_BORROWED instrument={} state_bytes={}",
                previous.as_str(),
                saved.as_ref().map_or(0, Vec::len)
            );
            self.play_voice = Some((previous, saved.unwrap_or_default()));
        }
        let mut events = Vec::new();
        if !already_sounding {
            events.push(self.change_active_instance(&instance_id, command_ref)?);
        }
        // The Slot carries its sound with it. Loading the instrument without
        // its state would hand the performer the right box making the wrong
        // noise.
        if let Some(reference) = state {
            let bytes = self.state_store.read(&reference).map_err(|error| {
                Failure::new(
                    ControlErrorCode::NotFound,
                    format!("could not read the Slot's sound: {error:#}"),
                )
            })?;
            self.load_instance_state(&instance_id, &bytes)?;
        }
        if unsounded_slots > 0 {
            // Said out loud rather than mixed silently into nothing.
            eprintln!(
                "LIVE_RACK_PARTIAL sounding={} silent_slots={unsounded_slots} reason=browser-renders-one-voice",
                instance_id.as_str()
            );
        }
        Ok(events)
    }

    /// Hands PLAY back the instrument a Rack borrowed.
    fn restore_play_voice(
        &mut self,
        instance_id: &InstanceId,
        state: Vec<u8>,
        command_ref: &CommandRef,
    ) -> Result<Vec<EventEnvelope>, Failure> {
        // An instrument uninstalled while LIVE was on stage is not an error
        // worth refusing a mode change over.
        if !self
            .plugins
            .iter()
            .any(|plugin| plugin.instance_id == *instance_id)
        {
            eprintln!(
                "PLAY_VOICE_LOST instrument={} reason=no-longer-loaded",
                instance_id.as_str()
            );
            return Ok(Vec::new());
        }
        let sounding = self.store.state().active_instance_id.as_ref() == Some(instance_id);
        let mut events = Vec::new();
        if !sounding {
            events.push(self.change_active_instance(instance_id, command_ref)?);
        }
        if !state.is_empty() {
            self.load_instance_state(instance_id, &state)?;
        }
        Ok(events)
    }

    fn change_active_instance(
        &mut self,
        instance_id: &InstanceId,
        command_ref: &CommandRef,
    ) -> Result<EventEnvelope, Failure> {
        self.plugin_mut(instance_id)?;
        self.audio.silence();
        self.store
            .record(
                Some(command_ref.clone()),
                SessionEvent::ActiveInstanceChanged {
                    instance_id: instance_id.clone(),
                },
            )
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))
    }

    fn load_instance_state(
        &mut self,
        instance_id: &InstanceId,
        bytes: &[u8],
    ) -> Result<(), Failure> {
        self.plugin_mut(instance_id)?
            .instance
            .load_state(bytes)
            .map_err(|error| {
                Failure::new(
                    ControlErrorCode::Rejected,
                    format!("could not load the Slot's sound: {error:#}"),
                )
            })
    }

    fn program_draft(&self, draft_id: u64) -> Result<ProgramDraftState, Failure> {
        self.store
            .state()
            .program_draft
            .as_ref()
            .filter(|draft| draft.draft_id == draft_id)
            .cloned()
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::NotFound,
                    "program draft is missing or no longer valid",
                )
            })
    }

    fn require_program_audition(
        &self,
        draft: &ProgramDraftState,
    ) -> Result<rackforge_session_api::AuditionState, Failure> {
        self.store
            .state()
            .audition
            .as_ref()
            .filter(|audition| audition.instance_id == draft.instance_id)
            .cloned()
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::Internal,
                    "program draft lost its audition lease",
                )
            })
    }

    fn record_events(
        &mut self,
        command_ref: &CommandRef,
        events: Vec<SessionEvent>,
    ) -> Result<Vec<EventEnvelope>, Failure> {
        let recorded = self
            .store
            .record_many(Some(command_ref.clone()), events)
            .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))?;
        self.save_checkpoint();
        Ok(recorded)
    }

    fn plugin_mut(&mut self, instance_id: &InstanceId) -> Result<&mut HostedPlugin, Failure> {
        self.plugins
            .iter_mut()
            .find(|plugin| plugin.instance_id == *instance_id)
            .ok_or_else(|| {
                Failure::new(
                    ControlErrorCode::NotFound,
                    format!("no plugin instance {instance_id}"),
                )
            })
    }

    /// Describes every plugin the host has loaded, in the shape the interface
    /// uses to populate PLAY and the Plugin Manager.
    ///
    /// A networked RackForge builds this by indexing its plugin directory. The
    /// browser host answers from what it actually loaded, so a package that
    /// failed to load is absent rather than offered and then unplayable.
    pub fn plugin_catalog(&self) -> serde_json::Value {
        let data_root = PathBuf::from(DATA_ROOT);
        let mut catalog = BTreeMap::<String, (semver::Version, bool, serde_json::Value)>::new();
        for root in all_package_roots(&data_root).unwrap_or_default() {
            let Ok(package) = PluginPackage::open(&root) else {
                continue;
            };
            let manifest = package.manifest();
            let Ok(version) = semver::Version::parse(&manifest.version) else {
                continue;
            };
            let managed = root.starts_with(data_root.join(STORE_DIRECTORY));
            let is_active =
                !managed || plugin_is_enabled(store_root(), &manifest.id).unwrap_or(true);
            let candidate = plugin_catalog_entry(manifest, &root, is_active, managed);
            let replace = catalog
                .get(&manifest.id)
                .is_none_or(|(current, current_managed, _)| {
                    (managed && !*current_managed)
                        || (managed == *current_managed && version >= *current)
                });
            if replace {
                catalog.insert(manifest.id.clone(), (version, managed, candidate));
            }
        }
        serde_json::Value::Array(
            catalog
                .into_values()
                .map(|(_, _, descriptor)| descriptor)
                .collect(),
        )
    }

    /// Installs a file a plugin declares — a sound library, a ROM — into that
    /// plugin's private storage, then reloads it so the resource is in place.
    ///
    /// A page has no filesystem to point a plugin at, so the file always
    /// becomes part of the plugin's private data rather than a reference to
    /// somewhere on a device. That is the same thing the appliance host does
    /// when a resource is installed rather than merely loaded.
    pub fn import_resource(
        &mut self,
        plugin_id: &str,
        resource_id: &str,
        bytes: &[u8],
    ) -> Result<serde_json::Value> {
        let plugin = self
            .plugins
            .iter()
            .find(|plugin| plugin.plugin_id == plugin_id)
            .with_context(|| format!("no plugin {plugin_id} is loaded"))?;
        let requirement = plugin
            .runtime
            .manifest()
            .resources
            .iter()
            .find(|resource| resource.id == resource_id)
            .with_context(|| format!("plugin does not declare resource {resource_id:?}"))?;
        if requirement.kind != ResourceKind::File {
            bail!("resource {resource_id:?} is a directory, which a page cannot deliver");
        }
        let relative = requirement.data_path.clone().with_context(|| {
            format!("resource {resource_id:?} has no private data path to install into")
        })?;

        let storage = PluginStorage::new(PathBuf::from(DATA_ROOT));
        let path = PathBuf::from(&relative);
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            storage.ensure_directory(plugin_id, parent)?;
        }
        storage.write_atomic(plugin_id, &path, bytes)?;
        let warnings = self.reload_plugins()?;
        Ok(serde_json::json!({
            "plugin_id": plugin_id,
            "resource_id": resource_id,
            "byte_length": bytes.len(),
            "persisted": true,
            "warnings": warnings,
        }))
    }

    /// Reports which declared resources a plugin currently has installed, so
    /// its own interface can show what is missing.
    pub fn resource_status(&self, plugin_id: &str) -> Result<serde_json::Value> {
        let plugin = self
            .plugins
            .iter()
            .find(|plugin| plugin.plugin_id == plugin_id)
            .with_context(|| format!("no plugin {plugin_id} is loaded"))?;
        let storage = PluginStorage::new(PathBuf::from(DATA_ROOT));
        let root = storage.ensure_plugin(plugin_id)?.root;
        let resources: Vec<serde_json::Value> = plugin
            .runtime
            .manifest()
            .resources
            .iter()
            .map(|requirement| {
                let installed = requirement
                    .data_path
                    .as_ref()
                    .map(|relative| root.join(relative).is_file())
                    .unwrap_or(false);
                serde_json::json!({
                    "resource_id": requirement.id,
                    "name": requirement.name,
                    "required": requirement.required,
                    "installed": installed,
                })
            })
            .collect();
        Ok(serde_json::Value::Array(resources))
    }

    /// Removes an installed plugin and reloads the session without it.
    ///
    /// The packages RackForge ships with the page are not installed and cannot
    /// be removed: they come back with the site on the next visit, so deleting
    /// them would be a promise the host could not keep.
    pub fn uninstall_package(
        &mut self,
        plugin_id: &str,
        options: PluginUserDataRemovalOptions,
    ) -> Result<serde_json::Value> {
        let bundled = self
            .plugins
            .iter()
            .any(|plugin| plugin.plugin_id == plugin_id && !plugin.managed);
        if bundled {
            bail!("{plugin_id} is part of this RackForge and cannot be removed");
        }
        let removed = uninstall_plugin(store_root(), plugin_id)?;
        // Presets the host itself saved live in its state store rather than in
        // the package, so they are removed here rather than by the repository.
        let mut presets_removed = 0;
        if options.presets {
            for preset in self.state_store.list_presets(plugin_id).unwrap_or_default() {
                if self
                    .state_store
                    .delete_preset(plugin_id, &preset.id)
                    .is_ok()
                {
                    presets_removed += 1;
                }
            }
        }
        let user_data = remove_plugin_user_data(PathBuf::from(DATA_ROOT), plugin_id, options)?;
        let warnings = self.reload_plugins()?;
        Ok(serde_json::json!({
            "plugin_id": removed.plugin_id,
            "removed_versions": removed.removed_versions,
            "cleanup_pending": removed.cleanup_pending,
            "presets_deleted": options.presets
                && (presets_removed > 0 || user_data.preset_files_removed > 0),
            "plugin_data_deleted": options.plugin_data && user_data.data_namespaces_removed > 0,
            "warnings": warnings,
        }))
    }

    /// Validates a `.rfplugin` without installing it, so the interface can
    /// show what is inside before anyone commits to it.
    pub fn inspect_package(&self, archive: &[u8]) -> Result<serde_json::Value> {
        let inspection = inspect_local_archive(store_root(), archive)?;
        Ok(package_inspection_response(&inspection))
    }

    /// Installs a `.rfplugin` into the page's plugin store without enabling it.
    ///
    /// Only portable packages are accepted: a native one would install
    /// perfectly well and then refuse to run, which is a worse answer than
    /// refusing it here.
    pub fn install_package(&mut self, archive: &[u8]) -> Result<serde_json::Value> {
        let inspection = inspect_local_archive(store_root(), archive)?;
        if !inspection.portable {
            bail!(
                "{} is a native package; a browser can only run portable wasm-v1 packages",
                inspection.plugin_name
            );
        }
        let installed = install_local_archive(store_root(), archive)?;
        let warnings = self.reload_plugins()?;
        Ok(serde_json::json!({
            "plugin_id": installed.record.plugin_id,
            "version": installed.record.version,
            "already_installed": installed.already_installed,
            "activation_required": true,
            "warnings": warnings,
        }))
    }

    /// Changes package enablement and rebuilds the browser audio session over
    /// the enabled set. Installation remains immutable and untouched.
    pub fn set_package_active(
        &mut self,
        plugin_id: &str,
        active: bool,
    ) -> Result<serde_json::Value> {
        let installed = all_package_roots(&PathBuf::from(DATA_ROOT))?
            .into_iter()
            .filter(|root| root.starts_with(PathBuf::from(DATA_ROOT).join(STORE_DIRECTORY)))
            .filter_map(|root| PluginPackage::open(root).ok())
            .any(|package| package.manifest().id == plugin_id);
        if !installed {
            bail!("{plugin_id} is not an installed plugin");
        }
        let previous = plugin_is_enabled(store_root(), plugin_id)?;
        set_plugin_enabled(store_root(), plugin_id, active)?;
        match self.reload_plugins() {
            Ok(warnings) => Ok(serde_json::json!({
                "plugin_id": plugin_id,
                "active": active,
                "warnings": warnings,
            })),
            Err(error) => {
                let _ = set_plugin_enabled(store_root(), plugin_id, previous);
                Err(error)
            }
        }
    }

    /// Rebuilds the session over the packages now on disk, keeping what the
    /// performer had chosen: the active instrument and each instrument's
    /// selected program.
    fn reload_plugins(&mut self) -> Result<Vec<String>> {
        let data_root = PathBuf::from(DATA_ROOT);
        let previous = self.store.state().clone();
        let selected: BTreeMap<InstanceId, String> = previous
            .instances
            .iter()
            .filter_map(|instance| {
                instance
                    .selected_sound_id
                    .clone()
                    .map(|sound| (instance.instance_id.clone(), sound))
            })
            .collect();

        let mut warnings = Vec::new();
        let mut plugins = Vec::new();
        for root in package_roots(&data_root)? {
            match load_plugin(&root, &data_root, self.stream) {
                Ok(mut plugin) => {
                    if let Some(sound) = selected.get(&plugin.instance_id)
                        && plugin
                            .presets
                            .presets
                            .iter()
                            .any(|preset| preset.id == *sound)
                        && plugin.instance.load_preset(sound).is_ok()
                    {
                        plugin.selected_sound_id = Some(sound.clone());
                    }
                    for (parameter_index, value) in self
                        .live_parameter_store
                        .restored_values(&plugin.plugin_id, plugin.runtime.parameters())
                    {
                        if let Err(error) = rackforge_core::set_plugin_parameter(
                            plugin.runtime,
                            &mut plugin.instance,
                            parameter_index,
                            value,
                        ) {
                            warnings.push(format!(
                                "{} live parameter {}: {error:#}",
                                plugin.plugin_id, parameter_index
                            ));
                        }
                    }
                    plugins.push(plugin);
                }
                Err(error) => warnings.push(format!("{}: {error:#}", root.display())),
            }
        }
        prefer_installed(&mut plugins);
        let instances: Vec<PluginInstanceState> =
            plugins.iter().map(session_instance_state).collect();
        // As at boot: the stage is an instrument's, effects are for the chain.
        let instruments: Vec<PluginInstanceState> = instances
            .iter()
            .filter(|instance| !instance.effect)
            .cloned()
            .collect();
        let previous_active_instance_id = previous.active_instance_id.clone();
        let active_instance_id = previous_active_instance_id
            .clone()
            .filter(|id| {
                instruments
                    .iter()
                    .any(|instance| instance.instance_id == *id)
            })
            .or_else(|| {
                rackforge_core::choose_opening_instrument(&instruments, |instance| {
                    instance.plugin_id.as_str()
                })
                .map(|instance| instance.instance_id.clone())
            });
        let active_mode = if previous_active_instance_id != active_instance_id
            && previous_active_instance_id.is_some()
        {
            SurfaceMode::Idle
        } else {
            previous.active_mode
        };
        // Loading plugins is a discontinuity rather than an edit, so the
        // session starts again from the revision it had reached instead of
        // pretending a sequence of events produced this.
        let session = SessionState {
            revision: previous
                .revision
                .next()
                .map_err(|message| anyhow!(message))?,
            active_mode,
            active_instance_id,
            instances,
            audition: None,
            program_draft: None,
            ..previous
        };
        self.audio.silence();
        self.plugins = plugins;
        self.store = SessionStore::new(session)?;
        // A plugin installed or removed brings or takes its layout.
        self.controller_maps = browser_factory_maps(&data_root);
        self.rebuild_parameter_links()?;
        self.sync_controller();
        self.save_checkpoint();
        Ok(warnings)
    }

    /// Queues one live MIDI message for the next audio block. A note a
    /// FOLLOW lane claims is a conducting gesture and stops here.
    pub fn push_midi(&mut self, frame: u32, data: [u8; 3], length: u8) {
        if self.feed_sequencer_input(data, length) {
            return;
        }
        self.audio.push_midi(frame, data, length);
    }

    /// Key-follow lanes listen to the player's keyboard: every live note
    /// that reaches the instrument also reaches the engine's gate. True
    /// when a FOLLOW lane claimed the note.
    fn feed_sequencer_input(&mut self, data: [u8; 3], length: u8) -> bool {
        // Conducting is a LIVE gesture. Off the stage the same keyboard is
        // just an instrument being played, and a FOLLOW lane that kept
        // listening did worse than linger: claiming the note returns true
        // here, so PLAY lost the note entirely to a lane nobody could see.
        if self.store.state().active_mode != SurfaceMode::Live {
            return false;
        }
        if length < 3 {
            return false;
        }
        let channel = data[0] & 0x0f;
        match data[0] & 0xf0 {
            0x90 if data[2] > 0 => self.sequencer.note_input(channel, data[1], data[2], true),
            0x80 | 0x90 => self.sequencer.note_input(channel, data[1], 0, false),
            _ => false,
        }
    }

    pub fn small_input(&mut self, code: u8) {
        if code == 0 {
            self.sync_controller();
        }
        let connecting = !self.controller.is_small();
        let action = self.controller.small_input(code);
        if connecting {
            let _ = self.rebuild_parameter_links();
        }
        if let Some(action) = action {
            self.apply_controller_actions(vec![action]);
        }
    }

    pub fn small_frame(&self, frame: &mut [u8; 1036]) {
        self.controller.small_frame(frame);
    }

    pub fn controller_connect(&mut self) {
        self.sync_controller();
        self.controller.connect();
    }

    pub fn controller_disconnect(&mut self) {
        let small = self.controller.is_small();
        self.controller.disconnect();
        if small {
            let _ = self.rebuild_parameter_links();
        }
        self.flush_live_parameters(true);
    }

    pub fn push_controller_midi(&mut self, data: [u8; 3], length: u8) {
        let small = self.controller.is_small();
        if small && let [0xb0, 104, value] = data {
            // The custom firmware reports signed turns, including the first one.
            let turn = RelativeEncoding::TwosComplement.delta(value);
            let limit = i32::from(MasterLevel::MAX);
            let current = i32::from(self.store.state().master_level.get());
            let next = (current + turn * limit / 127).clamp(0, limit);
            if let Ok(level) = MasterLevel::new(next as u16) {
                self.apply_controller_session_command(SessionCommand::SetMasterLevel { level });
                self.sync_controller();
            }
            return;
        }
        let outcome = self.controller.handle_midi(&data[..usize::from(length)]);
        let mut consumed = outcome.consumed;
        if let Ok(packet) = MidiPacket::new(0, &data[..usize::from(length)]) {
            let ingress = IngressMidiEvent {
                source: BROWSER_KEYLAB_SOURCE_KEY,
                packet,
            };
            let active_instance_id = self.store.state().active_instance_id.clone();
            // A button the KeyLab's own screen and transport answer is
            // theirs: the map does not also move a parameter with it.
            let map_links: &mut [CompiledParameterLink] = if outcome.consumed {
                &mut []
            } else {
                &mut self.controller_map_links
            };
            for link in self
                .parameter_links
                .iter_mut()
                .chain(map_links)
                .filter(|link| {
                    active_instance_id
                        .as_ref()
                        .is_some_and(|instance_id| link.link.instance_id == instance_id.as_str())
                })
            {
                // The browser demo cannot yet read a parameter from here, so
                // a control takes over at once, as before.
                let Some(mapped) = link.apply(ingress, |_| None) else {
                    continue;
                };
                consumed |= mapped.pass_through == ParameterLinkPassThrough::Consume;
                self.audio.push_parameter(mapped.event);
                if let Some(instance_id) = active_instance_id.as_ref()
                    && let Some(plugin) = self
                        .plugins
                        .iter()
                        .find(|plugin| plugin.instance_id == *instance_id)
                    && self
                        .live_parameter_store
                        .record(
                            &plugin.plugin_id,
                            &plugin.runtime.manifest().version,
                            plugin.runtime.parameters(),
                            mapped.event.parameter_index,
                            mapped.event.value,
                        )
                        .is_ok()
                {
                    self.live_parameter_dirty_at = Some(Instant::now());
                }
            }
        }
        if !consumed {
            self.audio.push_midi(0, data, length);
        }
        self.apply_controller_actions(outcome.actions);
    }

    pub fn controller_output_pending(&self) -> bool {
        self.controller.has_output()
    }

    pub fn drain_controller_output(&mut self) -> Vec<BrowserControllerOutput> {
        self.controller.drain_output()
    }

    pub fn set_controller_color(&mut self, rgb: [u8; 3]) {
        self.controller.set_ambient_color(rgb);
    }

    pub fn controller_catalog(&self) -> serde_json::Value {
        browser_controller_catalog()
    }

    fn sync_controller(&mut self) {
        let active_parameter_snapshot =
            self.store
                .state()
                .active_instance_id
                .clone()
                .and_then(|instance_id| match self.plugin_parameters(&instance_id) {
                    Ok(ControlResponse::PluginParameters { schema, values, .. }) => {
                        Some((*schema, values))
                    }
                    _ => None,
                });
        self.controller.sync(self.store.state());
        let presets = self
            .store
            .state()
            .active_instance()
            .and_then(|instance| self.state_store.list_presets(&instance.plugin_id).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|preset| {
                rackforge_surface_runtime::PlayPreset::new(
                    preset.id,
                    preset.name,
                    format!("v{}", preset.plugin_version),
                )
            })
            .collect();
        self.controller.set_plugin_presets(presets);
        if let Some((schema, values)) = active_parameter_snapshot {
            self.controller.set_plugin_parameters(
                schema,
                values.into_iter().map(|value| (value.index, value.value)),
            );
        }
    }

    fn rebuild_parameter_links(&mut self) -> Result<()> {
        let controller = keylab_essential_mk3::controller::package_profile();
        let Some(profile) = controller.semantic_profile.as_ref() else {
            self.parameter_links.clear();
            self.controller_map_links.clear();
            return Ok(());
        };
        let source_id = MidiSourceId::new(profile.source_id.clone()).map_err(anyhow::Error::msg)?;
        let explicit = &self.store.state().parameter_links;
        let map = self
            .controller_maps
            .iter()
            .find(|map| map.controller_id == controller.driver_id);
        let mut compiled = Vec::new();
        let mut map_links = Vec::new();
        for plugin in &self.plugins {
            // The factory map sits between the session's own links and the
            // package's semantic defaults, as on the native hosts. The
            // browser has no Fn layer yet, so only the base layer plays.
            let mut beneath_semantics = explicit.clone();
            if let Some(map) = map {
                let mapped = compile_controller_map_links(ControllerMapLinkContext {
                    map,
                    plugin_id: &plugin.plugin_id,
                    runtime_source_id: &source_id,
                    source_name: controller.name.as_str(),
                    source_key: BROWSER_KEYLAB_SOURCE_KEY,
                    instance_id: plugin.instance_id.as_str(),
                    schema: plugin.runtime.parameters(),
                    explicit_links: explicit,
                });
                for link in mapped
                    .links
                    .into_iter()
                    .filter(|link| link.layer() == MapLayer::Base)
                {
                    beneath_semantics.push(link.link.clone());
                    map_links.push(link);
                }
            }
            compiled.extend(compile_semantic_parameter_links(
                SemanticParameterLinkContext {
                    controller_id: controller.driver_id.as_str(),
                    controller_name: controller.name.as_str(),
                    profile,
                    runtime_source_id: &source_id,
                    source_key: BROWSER_KEYLAB_SOURCE_KEY,
                    instance_id: plugin.instance_id.as_str(),
                    schema: plugin.runtime.parameters(),
                    explicit_links: &beneath_semantics,
                },
            )?);
            for link in explicit.iter().filter(|link| {
                link.instance_id == plugin.instance_id.as_str()
                    && link.source.source_id == source_id
            }) {
                compiled.push(CompiledParameterLink::new(
                    link.clone(),
                    BROWSER_KEYLAB_SOURCE_KEY,
                    plugin.runtime.parameters(),
                )?);
            }
        }
        if self.controller.is_small() {
            for link in compiled.iter_mut().chain(&mut map_links) {
                if matches!(
                    link.link.message,
                    ParameterLinkMessage::ControlChange {
                        controller: 96..=104
                    }
                ) && !link.link.mode.is_button()
                {
                    link.link.transform.relative = Some(RelativeEncoding::TwosComplement);
                }
            }
        }
        self.parameter_links = compiled;
        self.controller_map_links = map_links;
        Ok(())
    }

    fn next_controller_command_ref(&mut self) -> CommandRef {
        let command_ref = CommandRef {
            client_id: ClientId::new("controller.browser.arturia-keylab")
                .expect("built-in controller client id is valid"),
            command_id: self.controller_command_id,
        };
        self.controller_command_id = self.controller_command_id.saturating_add(1);
        command_ref
    }

    fn apply_controller_session_command(&mut self, command: SessionCommand) {
        let command_ref = self.next_controller_command_ref();
        let _ = self.apply(command, &command_ref);
    }

    fn apply_controller_actions(&mut self, actions: Vec<BrowserControllerAction>) {
        for action in actions {
            match action {
                BrowserControllerAction::RackForgeParameter(parameter) => match parameter {
                    rackforge_session_api::RackForgeParameterValue::MasterLevel(level) => self
                        .apply_controller_session_command(SessionCommand::SetMasterLevel { level }),
                    rackforge_session_api::RackForgeParameterValue::MasterPan(pan) => {
                        self.apply_controller_session_command(SessionCommand::SetMasterPan { pan })
                    }
                },
                BrowserControllerAction::Menu(command) => {
                    self.apply_controller_menu_command(command);
                }
            }
        }
        self.sync_controller();
    }

    fn apply_controller_menu_command(&mut self, command: rackforge_surface_runtime::MenuCommand) {
        use rackforge_surface_runtime::{ActiveMode, MenuCommand};
        let mode = |mode| match mode {
            ActiveMode::Idle => SurfaceMode::Idle,
            ActiveMode::Live => SurfaceMode::Live,
            ActiveMode::Play => SurfaceMode::Play,
        };
        match command {
            MenuCommand::SetActiveMode { mode: next } => {
                self.apply_controller_session_command(SessionCommand::SetActiveMode {
                    mode: mode(next),
                });
            }
            MenuCommand::SelectPlugin { instance_id } => {
                if let Ok(instance_id) = InstanceId::new(instance_id) {
                    self.apply_controller_session_command(SessionCommand::SelectPlugin {
                        instance_id,
                    });
                }
            }
            MenuCommand::SelectSound { id } => {
                if let Some(instance_id) = self.store.state().active_instance_id.clone() {
                    self.apply_controller_session_command(SessionCommand::SelectSound {
                        instance_id,
                        sound_id: id,
                    });
                }
            }
            MenuCommand::LoadPluginPreset { preset_id } => {
                if let Some(instance_id) = self.store.state().active_instance_id.clone()
                    && matches!(
                        self.load_plugin_preset(&instance_id, &preset_id),
                        Ok(ControlResponse::PluginPresetLoaded { .. })
                    )
                {
                    self.controller.complete_plugin_preset_load(&preset_id);
                }
            }
            MenuCommand::SavePluginPreset { name } => {
                let result = self
                    .store
                    .state()
                    .active_instance_id
                    .clone()
                    .ok_or_else(|| "No active plugin is available".to_owned())
                    .and_then(|instance_id| {
                        self.save_plugin_preset(&instance_id, &name)
                            .map_err(|error| error.message)
                    })
                    .and_then(|response| match response {
                        ControlResponse::PluginPresetSaved { preset, presets } => {
                            let saved = rackforge_surface_runtime::PlayPreset::new(
                                preset.id.clone(),
                                preset.name.clone(),
                                format!("v{}", preset.state.plugin_version),
                            );
                            let presets = presets
                                .into_iter()
                                .map(|preset| {
                                    rackforge_surface_runtime::PlayPreset::new(
                                        preset.id,
                                        preset.name,
                                        format!("v{}", preset.plugin_version),
                                    )
                                })
                                .collect();
                            Ok((saved, presets))
                        }
                        ControlResponse::Error { message, .. } => Err(message),
                        response => Err(format!(
                            "Unexpected response while saving RackForge preset: {response:?}"
                        )),
                    });
                self.controller.complete_plugin_preset_save(result);
            }
            MenuCommand::SetPluginParameter {
                instance_id,
                parameter_index,
                value,
            } => {
                if let Ok(instance_id) = InstanceId::new(instance_id)
                    && let Ok(ControlResponse::PluginParameterSet { value, .. }) =
                        self.set_plugin_parameter(&instance_id, parameter_index, value)
                {
                    self.controller
                        .complete_plugin_parameter_set(parameter_index, value);
                }
            }
            MenuCommand::TriggerPluginParameter {
                instance_id,
                parameter_index,
            } => {
                if let Ok(instance_id) = InstanceId::new(instance_id)
                    && matches!(
                        self.set_plugin_parameter(&instance_id, parameter_index, 1.0),
                        Ok(ControlResponse::PluginParameterSet { .. })
                    )
                    && let Ok(ControlResponse::PluginParameterSet { value, .. }) =
                        self.set_plugin_parameter(&instance_id, parameter_index, 0.0)
                {
                    self.controller
                        .complete_plugin_parameter_set(parameter_index, value);
                }
            }
            MenuCommand::ReturnToActiveMode {
                mode: next,
                cancel_draft_id,
                selected_sound_id,
            } => {
                if let Some(draft_id) = cancel_draft_id {
                    self.apply_controller_session_command(SessionCommand::CancelProgramEdit {
                        draft_id,
                    });
                }
                if let (Some(instance_id), Some(sound_id)) = (
                    self.store.state().active_instance_id.clone(),
                    selected_sound_id,
                ) {
                    self.apply_controller_session_command(SessionCommand::SelectSound {
                        instance_id,
                        sound_id,
                    });
                }
                self.apply_controller_session_command(SessionCommand::SetActiveMode {
                    mode: mode(next),
                });
                let focus_sound_id = self
                    .store
                    .state()
                    .active_instance()
                    .and_then(|instance| instance.selected_sound_id.as_deref());
                self.controller
                    .complete_return_to_active_mode(next, focus_sound_id);
            }
            MenuCommand::ForceHome => {
                self.audio.silence();
                self.apply_controller_session_command(SessionCommand::SetActiveMode {
                    mode: SurfaceMode::Idle,
                });
            }
            // The autonomous browser host does not render racks yet. Keep the
            // menus visible, but never pretend an unsupported LIVE/config
            // operation was applied.
            _ => {}
        }
    }

    pub fn revision(&self) -> u32 {
        self.store.state().revision.get().min(u64::from(u32::MAX)) as u32
    }

    pub fn storage_revision(&self) -> u32 {
        self.storage_revision
    }

    /// Renders one interleaved block for the page's audio callback.
    pub fn render(&mut self, frames: u32) -> &[f32] {
        self.flush_live_parameters(false);
        let actions = self.controller.poll();
        self.apply_controller_actions(actions);
        // The sequencer advances whether or not anything is listening: the
        // transport is the machine's clock, not the instrument's.
        let mut sequenced = std::mem::take(&mut self.sequencer_events);
        sequenced.clear();
        let mut sequenced_params = Vec::new();
        // Clock out has no wire to ride in the page host yet: Web MIDI
        // outputs live page-side. The stream is discarded here.
        let mut sequenced_clock = Vec::new();
        self.sequencer.render_block(
            frames,
            &mut sequenced,
            &mut sequenced_params,
            &mut sequenced_clock,
        );
        for event in &sequenced {
            self.audio.push_midi(event.frame, event.data, event.length);
        }
        for event in sequenced_params {
            self.audio.push_parameter(event);
        }
        self.sequencer_events = sequenced;
        let active = self.store.state().active_instance_id.as_ref();
        let Some(index) = active.and_then(|id| {
            self.plugins
                .iter()
                .position(|plugin| &plugin.instance_id == id)
        }) else {
            return self.audio.render_silence(RenderRequest {
                frames,
                input_channels: 0,
            });
        };
        let plugin = &mut self.plugins[index];
        let request = RenderRequest {
            frames,
            input_channels: plugin.input_channels,
        };
        // The instrument, then the effects that are on, in order.
        let trim = if self.store.state().active_mode == SurfaceMode::Play {
            rackforge_core::play_output::PlayOutputTrim::for_instrument(&plugin.plugin_id)
        } else {
            rackforge_core::play_output::PlayOutputTrim::UNITY
        };
        let chain = self
            .chain
            .iter_mut()
            .filter(|effect| effect.enabled)
            .map(|effect| &mut effect.instance);
        self.audio
            .render_through(request, &mut plugin.instance, chain, trim)
    }

    fn flush_live_parameters(&mut self, force: bool) {
        let due = self
            .live_parameter_dirty_at
            .is_some_and(|changed| force || changed.elapsed() >= Duration::from_millis(1500));
        if !due {
            return;
        }
        if let Err(error) = self.live_parameter_store.flush() {
            eprintln!("LIVE_PARAMETER_STATE_SAVE_FAILED reason={error:#}");
            return;
        }
        self.live_parameter_dirty_at = None;
        self.storage_revision = self.storage_revision.wrapping_add(1);
    }
}

fn program_draft_state(
    draft_id: u64,
    instance_id: InstanceId,
    original_program_id: Option<String>,
    prepared: &PreparedProgram,
    editor: ProgramEditorView,
    dirty: bool,
) -> Result<ProgramDraftState, Failure> {
    prepared.validate().map_err(|error| {
        Failure::new(
            ControlErrorCode::Internal,
            format!("plugin returned an invalid prepared program: {error}"),
        )
    })?;
    editor.validate().map_err(|error| {
        Failure::new(
            ControlErrorCode::Internal,
            format!("plugin returned an invalid program editor: {error}"),
        )
    })?;
    let document_json = serde_json::to_string(&prepared.document).map_err(|error| {
        Failure::new(
            ControlErrorCode::Internal,
            format!("serializing prepared program document: {error}"),
        )
    })?;
    Ok(ProgramDraftState {
        draft_id,
        instance_id,
        original_program_id,
        name: prepared.document.name.clone(),
        preview_sound_id: prepared.preview_sound_id.clone(),
        storage_path: prepared.storage_path.clone(),
        artifacts: prepared.artifacts.clone(),
        document_json,
        editor,
        dirty,
    })
}

fn preview_prepared_program(
    plugin: &mut HostedPlugin,
    prepared: &PreparedProgram,
) -> Result<(), Failure> {
    let previewed = plugin
        .instance
        .preview_program(prepared)
        .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
    if !previewed {
        plugin
            .instance
            .load_preset(&prepared.preview_sound_id)
            .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
    }
    Ok(())
}

fn restore_program_selection(
    plugin: &mut HostedPlugin,
    previous_sound_id: Option<&str>,
) -> Result<(), Failure> {
    plugin
        .instance
        .reset()
        .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
    if let Some(previous) = previous_sound_id {
        plugin
            .instance
            .load_preset(previous)
            .map_err(|error| Failure::new(ControlErrorCode::Rejected, format!("{error:#}")))?;
    }
    plugin.selected_sound_id = previous_sound_id.map(str::to_owned);
    Ok(())
}

fn sound_summary(preset: &PresetDescriptor) -> SoundSummary {
    SoundSummary {
        id: preset.id.clone(),
        name: preset.name.clone(),
        bank: preset.bank.clone(),
        detail: preset
            .description
            .clone()
            .or_else(|| preset.category.clone()),
        category: None,
        tags: Vec::new(),
        editable: preset.editable,
    }
}

impl Drop for BrowserHost {
    fn drop(&mut self) {
        self.flush_live_parameters(true);
    }
}

/// A refused request, in the shape the control protocol reports it.
struct Failure {
    code: ControlErrorCode,
    message: String,
    current_revision: Option<Revision>,
}

#[cfg(target_arch = "wasm32")]
fn panel_snapshot(instance: &mut PluginInstance<'_>) -> Result<Option<String>, Failure> {
    instance
        .panel_snapshot()
        .map(|packet| packet.map(|bytes| STANDARD.encode(bytes)))
        .map_err(|error| Failure::new(ControlErrorCode::Internal, format!("{error:#}")))
}

#[cfg(not(target_arch = "wasm32"))]
fn panel_snapshot(_: &mut PluginInstance<'_>) -> Result<Option<String>, Failure> {
    Ok(None)
}

impl Failure {
    fn new(code: ControlErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            current_revision: None,
        }
    }

    fn conflict(current_revision: Revision) -> Self {
        Self {
            code: ControlErrorCode::Conflict,
            message: "the session changed since the command was prepared".into(),
            current_revision: Some(current_revision),
        }
    }

    fn into_response(self) -> ControlResponse {
        ControlResponse::Error {
            code: self.code,
            message: self.message,
            current_revision: self.current_revision,
        }
    }
}

/// The command's wire name — `preview_rack`, never its whole payload: an
/// unsupported request is a sentence in a banner, not a debug dump.
fn command_name(command: &SessionCommand) -> String {
    serde_json::to_value(command)
        .ok()
        .and_then(|value| {
            value
                .get("type")
                .and_then(|name| name.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "this command".to_owned())
}

fn request_name(request: &ControlRequest) -> &'static str {
    match request {
        ControlRequest::LoadPluginResource { .. } => "loading plugin resources",
        _ => "this request",
    }
}

/// Keeps one plugin per identity when a package is both shipped with the site
/// and installed into the store: the installed copy wins, because installing
/// is the only way a person can upgrade a bundled instrument, and two
/// instances of one plugin id would collide in the session.
fn prefer_installed(plugins: &mut Vec<HostedPlugin>) {
    let keep = preferred_versions(plugins.iter().map(|plugin| {
        (
            plugin.plugin_id.as_str(),
            plugin.managed,
            plugin.runtime.manifest().version.as_str(),
        )
    }));
    let mut index = 0;
    plugins.retain(|_| {
        let selected = keep.contains(&index);
        index += 1;
        selected
    });
}

/// Match the catalog's package precedence. Multiple installed versions have
/// the same instance ID; retaining both makes parameter/audio lookup resolve
/// the older instance while the UI is served from the newer package.
fn preferred_versions<'a>(entries: impl Iterator<Item = (&'a str, bool, &'a str)>) -> Vec<usize> {
    let mut chosen = BTreeMap::<&str, (bool, semver::Version, usize)>::new();
    for (index, (id, managed, version)) in entries.enumerate() {
        let version = semver::Version::parse(version).expect("validated package version");
        if chosen
            .get(id)
            .is_none_or(|(previous_managed, previous_version, _)| {
                (managed && !previous_managed)
                    || (managed == *previous_managed && version >= *previous_version)
            })
        {
            chosen.insert(id, (managed, version, index));
        }
    }
    chosen.into_values().map(|(_, _, index)| index).collect()
}

fn store_root() -> PathBuf {
    PathBuf::from(DATA_ROOT).join(STORE_DIRECTORY)
}

fn plugin_kind_name(kind: PluginKind) -> &'static str {
    match kind {
        PluginKind::Instrument => "instrument",
        PluginKind::Effect => "effect",
        _ => "other",
    }
}

fn package_inspection_response(inspection: &LocalPackageInspection) -> serde_json::Value {
    let branding = inspection.branding.as_ref().map(|branding| {
        serde_json::json!({
            "banner_data_url": format!(
                "data:image/png;base64,{}",
                STANDARD.encode(&branding.banner_png)
            ),
            "background_color": branding.background_color,
            "accent_color": branding.accent_color,
        })
    });
    serde_json::json!({
        "plugin_id": inspection.plugin_id,
        "plugin_name": inspection.plugin_name,
        "vendor": inspection.vendor,
        "version": inspection.version,
        "description": inspection.description,
        "kind": plugin_kind_name(inspection.kind),
        "platform": inspection.platform,
        "portable": inspection.portable,
        "archive_bytes": inspection.archive_bytes,
        "installable": inspection.portable,
        "branding": branding,
    })
}

/// Lists every package the host should load: those RackForge ships with the
/// page, and those installed into its plugin store.
fn package_roots(data_root: &Path) -> Result<Vec<PathBuf>> {
    let mut roots = manifest_roots(&data_root.join(PLUGIN_DIRECTORY))?;
    let packages = data_root.join(STORE_DIRECTORY).join("packages");
    if packages.is_dir() {
        for plugin in fs::read_dir(&packages)
            .with_context(|| format!("reading {}", packages.display()))?
            .flatten()
        {
            let plugin_id = plugin.file_name().to_string_lossy().into_owned();
            if plugin_is_enabled(store_root(), &plugin_id)? {
                roots.extend(manifest_roots(&plugin.path())?);
            }
        }
    }
    roots.sort();
    Ok(roots)
}

fn all_package_roots(data_root: &Path) -> Result<Vec<PathBuf>> {
    let mut roots = manifest_roots(&data_root.join(PLUGIN_DIRECTORY))?;
    let packages = data_root.join(STORE_DIRECTORY).join("packages");
    if packages.is_dir() {
        for plugin in fs::read_dir(&packages)
            .with_context(|| format!("reading {}", packages.display()))?
            .flatten()
        {
            // One directory per plugin, one directory per version inside it.
            roots.extend(manifest_roots(&plugin.path())?);
        }
    }
    roots.sort();
    Ok(roots)
}

/// RackForge's factory map for every controller it ships, made as the native
/// hosts make theirs: each installed plugin's layout -- its package's own, or
/// the one RackForge carries for it -- on the slots each controller names.
fn browser_factory_maps(data_root: &Path) -> Vec<ControllerMap> {
    let packages = package_roots(data_root)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|root| {
            let package = PluginPackage::open(&root).ok()?;
            Some((package.manifest().id.clone(), root))
        })
        .collect::<Vec<_>>();
    let layouts = control_layouts(
        packages
            .iter()
            .map(|(plugin_id, root)| (plugin_id.as_str(), root.as_path())),
    );
    factory_maps(&slotted_controllers(None), &layouts)
}

fn plugin_catalog_entry(
    manifest: &PluginManifest,
    package_root: &Path,
    active: bool,
    managed: bool,
) -> serde_json::Value {
    serde_json::json!({
        "plugin_id": manifest.id,
        "plugin_name": manifest.name,
        "version": manifest.version,
        "kind": plugin_kind_name(manifest.kind),
        "active": active,
        "managed": managed,
        "api_version": manifest.api.major,
        "branding": manifest.branding.as_ref().map(|branding| {
            serde_json::json!({
                "icon": branding.icon,
                "banner": branding.banner,
                "splash": branding.splash,
                "background_color": branding.background_color,
                "accent_color": branding.accent_color,
            })
        }),
        "package_root": package_root.strip_prefix(DATA_ROOT).unwrap_or(package_root),
        "surfaces": manifest.web_ui.as_ref().map(|web_ui| {
            web_ui.surfaces.iter().map(|surface| {
                serde_json::json!({
                    "kind": match surface.kind {
                        rackforge_plugin_api::WebSurfaceKind::Config => "config",
                        _ => "play",
                    },
                    "entry": surface.entry,
                })
            }).collect::<Vec<_>>()
        }).unwrap_or_default(),
        // What this instrument would like after it in PLAY, so the drawer can
        // offer it here as it does on the other hosts.
        "suggested_chain": manifest.suggested_chain.iter().map(|entry| {
            serde_json::json!({
                "plugin": entry.plugin,
                "preset": entry.preset,
            })
        }).collect::<Vec<_>>(),
        "play_source": manifest.play_source,
        "resources": manifest.resources.iter().map(|resource| {
            serde_json::json!({
                "id": resource.id,
                "name": resource.name,
                "kind": match resource.kind {
                    rackforge_plugin_api::ResourceKind::Directory => "directory",
                    _ => "file",
                },
                "required": resource.required,
                "data_path": resource.data_path,
                "package_path": resource.package_path,
            })
        }).collect::<Vec<_>>(),
    })
}

/// Lists the directories directly below `directory` that hold a plugin
/// manifest.
fn manifest_roots(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut roots = Vec::new();
    for entry in
        fs::read_dir(directory).with_context(|| format!("reading {}", directory.display()))?
    {
        let path = entry
            .with_context(|| format!("listing {}", directory.display()))?
            .path();
        let manifest = path.join(rackforge_core::package::MANIFEST_FILE);
        match fs::metadata(&manifest) {
            Ok(metadata) if metadata.is_file() => roots.push(path),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => bail!("reading {}: {error}", manifest.display()),
        }
    }
    roots.sort();
    Ok(roots)
}

fn load_plugin(root: &Path, data_root: &Path, stream: StreamFormat) -> Result<HostedPlugin> {
    let managed = root.starts_with(data_root.join(STORE_DIRECTORY));
    let package = PluginPackage::open(root)?;
    // Instruments to play and effects to play through: the chain is part of
    // PLAY here as it is on the other hosts. Anything else is refused.
    if !matches!(
        package.manifest().kind,
        PluginKind::Instrument | PluginKind::Effect
    ) {
        bail!(
            "the browser host plays instruments through effects, found {:?}",
            package.manifest().kind
        );
    }
    if package.manifest().portable_component().is_none() {
        bail!("only portable wasm-v1 packages run in a browser");
    }
    let instance_id = InstanceId::new(format!("browser.{}", package.manifest().id))
        .map_err(|message| anyhow!(message))?;

    // SAFETY: the browser loader refuses native packages outright, and the
    // check above already rejected anything without a portable component, so
    // no foreign code enters the page.
    let loaded = unsafe { LoadedPlugin::load(&package, None, &BTreeMap::new(), Some(data_root)) }?;
    // Plugin lifetimes outlive their instances by construction; the desktop
    // host leaks the same box for the same reason.
    let loaded: &'static LoadedPlugin = Box::leak(Box::new(loaded));
    let mut instance = loaded.create_instance()?;
    let presets = instance.preset_catalog()?;
    let selected_sound_id = presets.presets.first().map(|preset| preset.id.clone());
    if let Some(id) = selected_sound_id.as_deref() {
        instance
            .load_preset(id)
            .with_context(|| format!("loading initial program {id:?}"))?;
    }
    let input_channels = loaded.manifest().resolved_audio_contract().input_channels();
    instance.activate(
        stream.sample_rate_hz,
        stream.maximum_frames,
        input_channels,
        stream.channels,
    )?;

    Ok(HostedPlugin {
        instance_id,
        plugin_id: package.manifest().id.clone(),
        runtime: loaded,
        instance,
        input_channels,
        presets,
        selected_sound_id,
        managed,
    })
}

/// The instrument an effect instance belongs to: `<instrument>.fx.<id>`
/// without its suffix.
fn chain_owner_of(instance_id: &InstanceId) -> String {
    instance_id
        .as_str()
        .rsplit_once(".fx.")
        .map(|(owner, _)| owner.to_owned())
        .unwrap_or_else(|| instance_id.as_str().to_owned())
}

/// What that effect's instance is called, or nothing if the id is malformed.
fn chain_effect_instance(
    owner: &str,
    effect: &rackforge_session_api::PlayChainEffect,
) -> Option<String> {
    InstanceId::new(format!("{owner}.fx.{}", effect.id))
        .ok()
        .map(|id| id.as_str().to_owned())
}

fn session_instance_state(plugin: &HostedPlugin) -> PluginInstanceState {
    let manifest = plugin.runtime.manifest();
    PluginInstanceState {
        instance_id: plugin.instance_id.clone(),
        plugin_id: plugin.plugin_id.clone(),
        plugin_name: manifest.name.clone(),
        plugin_short_name: manifest.little_short_name(),
        ui_layouts: manifest.ui_layouts.clone(),
        config_available: manifest.config_mode,
        effect: manifest.kind == rackforge_plugin_api::PluginKind::Effect,
        banks: plugin
            .presets
            .banks
            .iter()
            .map(|bank| BankSummary {
                id: bank.id.clone(),
                name: bank.name.clone(),
                order: bank.order,
            })
            .collect(),
        sounds: plugin
            .presets
            .presets
            .iter()
            .map(|preset| SoundSummary {
                id: preset.id.clone(),
                name: preset.name.clone(),
                bank: preset.bank.clone(),
                detail: preset
                    .description
                    .clone()
                    .or_else(|| preset.category.clone()),
                category: None,
                tags: Vec::new(),
                editable: preset.editable,
            })
            .collect(),
        selected_sound_id: plugin.selected_sound_id.clone(),
    }
}

/// Describes the page's output the way the UI expects a device to be
/// described. There is exactly one, and the browser owns its settings.
fn browser_audio_state(
    sample_rate_hz: f64,
    maximum_frames: u32,
    channels: u32,
) -> AudioOutputState {
    let sample_rate_hz = sample_rate_hz.round().max(1.0) as u32;
    let device = AudioDeviceDescriptor {
        schema_version: AUDIO_DEVICE_SCHEMA_VERSION,
        id: AudioDeviceId::new(BROWSER_DEVICE_ID).expect("static device id"),
        name: "Browser audio output".into(),
        backend: AudioBackend::WebAudio,
        backend_address: "webaudio".into(),
        transport: AudioTransport::BuiltIn,
        usb: None,
        playback: Some(AudioStreamCapabilities {
            sample_formats: vec![AudioSampleFormat::F32Le],
            sample_rates_hz: vec![sample_rate_hz],
            channels: fixed_range(channels),
            period_frames: fixed_range(maximum_frames),
            buffer_frames: fixed_range(maximum_frames),
        }),
        capture: None,
    };
    let profile = AudioOutputProfile {
        device: AudioDeviceSelector::Id {
            id: device.id.clone(),
        },
        fallback: AudioFallbackPolicy::None,
        sample_format: AudioSampleFormat::F32Le,
        sample_rate_hz,
        channels,
        period_frames: maximum_frames,
        buffer_frames: maximum_frames,
    };
    AudioOutputState {
        schema_version: rackforge_audio_api::AUDIO_OUTPUT_STATE_SCHEMA_VERSION,
        active_device: Some(device.clone()),
        active_profile: profile,
        devices: vec![device],
    }
}

/// The page offers exactly one setting per stream property, so every
/// capability range is that one value.
fn fixed_range(value: u32) -> AudioValueRange {
    AudioValueRange::new(value.max(1), value.max(1)).expect("a non-zero fixed range is valid")
}

fn validate_audition_lease(
    active_lease_id: Option<u64>,
    requested_lease_id: u64,
) -> Result<(), Failure> {
    if active_lease_id == Some(requested_lease_id) {
        Ok(())
    } else {
        Err(Failure::new(
            ControlErrorCode::NotFound,
            "audition lease is missing or no longer valid",
        ))
    }
}

/// Convenience for the ABI layer: turn a queued MIDI byte triple into the
/// event shape plugins consume.
pub fn midi_event(frame: u32, data: [u8; 3], length: u8) -> MidiEventV1 {
    MidiEventV1 {
        frame,
        length,
        data,
    }
}

/// Every shipped controller can be inspected in the browser, although only
/// the KeyLab Essential mk3 has a browser-side MIDI driver at present.
fn browser_controller_catalog() -> serde_json::Value {
    let manifests = std::iter::once((keylab_essential_mk3::controller::PACKAGE_MANIFEST, true))
        .chain(
            rackforge_controller_catalog::BUNDLED
                .iter()
                .map(|bundled| (bundled.manifest, false)),
        );
    let controllers: Vec<_> = manifests
        .map(|(source, browser_driver)| {
            let manifest: ControllerPackageManifest =
                toml::from_str(source).expect("a bundled controller manifest is valid");
            let editor = manifest.editor_inputs();
            serde_json::json!({
                "id": manifest.id,
                "name": manifest.name,
                "vendor": manifest.vendor,
                "schema_version": manifest.schema_version,
                "version": manifest.version,
                "enabled": true,
                "trust": "official",
                "runtime": if browser_driver { "Browser" } else { "DeclarativeV1" },
                "devices": manifest.devices.len(),
                "inputs": editor.inputs,
                "roles": editor.roles,
                "actions": editor.actions,
                "settings": manifest.settings.into_iter().map(|setting| serde_json::json!({
                    "id": setting.id,
                    "name": setting.name,
                    "kind": match setting.kind {
                        rackforge_controller_package::ControllerSettingKind::Color => "color",
                    },
                    "default": setting.default,
                    "page": setting.page,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::json!({ "controllers": controllers })
}

#[cfg(test)]
mod package_preview_tests {
    use super::*;
    use rackforge_repository::LocalPackageBrandingPreview;

    #[test]
    fn song_part_can_sound_an_instrument_in_a_child_rack() {
        let child: RackDefinition = serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "id": "rack.piano",
            "name": "Piano",
            "slots": [
                { "id": "slot.piano", "plugin_id": "org.rackforge.piano", "enabled": true },
                { "id": "slot.muted", "plugin_id": "org.rackforge.muted", "enabled": false }
            ]
        }))
        .unwrap();
        let part: RackDefinition = serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "id": "part.intro",
            "name": "Intro",
            "slots": [],
            "graph": {
                "schema_version": 2,
                "nodes": [{ "id": "rack.01", "kind": { "kind": "rack", "rack_id": "rack.piano" } }],
                "edges": []
            }
        }))
        .unwrap();
        let mut library = PerformanceLibrary::empty();
        library.racks.push(child);

        let slots = browser_voice_slots(&library, &part);
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].plugin_id, "org.rackforge.piano");
    }

    #[test]
    fn browser_catalog_lists_keylab_and_all_declarative_models() {
        let catalog = browser_controller_catalog();
        let controllers = catalog["controllers"].as_array().unwrap();
        assert_eq!(
            controllers.len(),
            rackforge_controller_catalog::BUNDLED.len() + 1
        );
        assert_eq!(controllers[0]["runtime"], "Browser");
        assert!(
            controllers[0]["id"]
                .as_str()
                .unwrap()
                .contains("keylab-essential-mk3")
        );
        assert!(controllers[1..].iter().all(|controller| {
            controller["runtime"] == "DeclarativeV1"
                && controller["enabled"] == true
                && controller["inputs"].is_array()
        }));
    }

    /// Every controller the browser lists has the factory map a native host
    /// offers it, under the id the list names it by, and the KeyLab's plays
    /// RackForge's instruments as its layouts say.
    #[test]
    fn every_listed_controller_has_its_factory_map() {
        let maps = browser_factory_maps(Path::new("/no-packages-here"));
        let catalog = browser_controller_catalog();
        for controller in catalog["controllers"].as_array().unwrap() {
            let id = controller["id"].as_str().unwrap();
            assert!(
                maps.iter().any(|map| map.controller_id == id),
                "{id} has no factory map"
            );
        }
        let keylab = keylab_essential_mk3::controller::package_profile();
        let map = maps
            .iter()
            .find(|map| map.controller_id == keylab.driver_id)
            .unwrap();
        let rf5 = map.plugin("org.rackforge.rf-5").unwrap();
        for parameter in ["filter-cutoff", "filter-attack", "oscillator-b-detune"] {
            assert!(
                rf5.mappings
                    .iter()
                    .any(|mapping| mapping.parameter_id == parameter),
                "the KeyLab does not reach RF-5's {parameter}"
            );
        }
    }

    #[test]
    fn runtime_keeps_one_semantically_newest_managed_version_per_plugin() {
        let entries = [
            ("piano", false, "9.0.0"),
            ("piano", true, "0.1.6"),
            ("piano", true, "0.1.10"),
            ("piano", true, "0.1.9"),
            ("effect", false, "1.0.0"),
        ];
        assert_eq!(preferred_versions(entries.into_iter()), vec![4, 2]);
    }

    #[test]
    fn runtime_version_selection_handles_reverse_order_prereleases_and_ties() {
        let entries = [
            ("piano", true, "0.1.7"),
            ("piano", true, "0.1.6"),
            ("piano", true, "0.1.8-beta.1"),
            ("piano", true, "0.1.8"),
            ("piano", true, "0.1.8"),
            ("piano", false, "2.0.0"),
        ];
        assert_eq!(preferred_versions(entries.into_iter()), vec![4]);
        assert!(preferred_versions(std::iter::empty()).is_empty());
    }

    #[test]
    fn browser_preview_preserves_validated_branding() {
        let inspection = LocalPackageInspection {
            plugin_id: "org.rackforge.preview".into(),
            plugin_name: "Preview".into(),
            vendor: "RackForge Test".into(),
            version: "1.2.3".into(),
            description: Some("Preview branding".into()),
            kind: PluginKind::Instrument,
            platform: "wasm-v1".into(),
            portable: true,
            artifact_sha256: "00".repeat(32),
            archive_bytes: 42,
            branding: Some(LocalPackageBrandingPreview {
                banner_png: vec![0x89, b'P', b'N', b'G'],
                background_color: Some("#010203".into()),
                accent_color: Some("#aabbcc".into()),
            }),
        };

        let response = package_inspection_response(&inspection);
        let branding = &response["branding"];
        assert_eq!(branding["background_color"], "#010203");
        assert_eq!(branding["accent_color"], "#aabbcc");
        assert!(
            branding["banner_data_url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }

    #[test]
    fn browser_renews_only_the_active_audition_lease() {
        assert!(validate_audition_lease(Some(41), 41).is_ok());
        assert!(validate_audition_lease(Some(41), 42).is_err());
        assert!(validate_audition_lease(None, 41).is_err());
    }
}
