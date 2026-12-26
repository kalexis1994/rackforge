#[cfg(target_os = "linux")]
pub mod audio;
#[cfg(target_os = "linux")]
pub mod audio_hotplug;
pub mod audio_reliability;
pub mod capture_route;
#[cfg(target_os = "linux")]
pub mod control;
pub mod controller_layouts;
pub mod controller_map_store;
pub mod controller_surface;
pub mod default_instrument;
/// The handshake between the interface and the native shell holding it.
/// Outside every platform gate: Android and the VST3 editor both stamp it,
/// and the record that holds the other languages to it is built anywhere.
pub mod host_bridge;
pub mod hosted;
pub mod isolated_state;
#[cfg(target_os = "linux")]
pub mod live;
#[cfg(any(target_os = "linux", test))]
mod live_midi_state;
pub mod live_parameter_state;
pub mod live_show;
#[cfg(not(target_arch = "wasm32"))]
pub mod loader;
/// Browsers cannot load native plugin binaries, so the wasm host compiles a
/// refusing stand-in with the same shape instead.
#[cfg(target_arch = "wasm32")]
#[path = "loader_unavailable.rs"]
pub mod loader;
pub mod midi2;
pub mod midi_activity;
pub mod midi_hotplug;
pub mod midi_trace;
pub mod package;
pub mod panel;
#[cfg(not(target_arch = "wasm32"))]
pub mod parallel_render;
pub mod parameter_link;
/// The parameter a control last moved, for LITTLE's header on every host.
pub mod parameter_touch;
pub mod performance;
#[cfg(not(target_arch = "wasm32"))]
pub mod persistence;
pub mod play_output;
pub mod rack_graph;
/// A LIVE Rack's Slots and their mix, for every host with a render pool:
/// the appliance's loop and Android's render worker play a Rack through it.
#[cfg(not(target_arch = "wasm32"))]
pub mod rack_voice;
pub mod realtime;
pub mod realtime_budget;
pub mod session;
pub mod session_checkpoint;
/// Deliberately outside every platform gate: these are the numbers the Web
/// interface carries a copy of, and it carries them on every host.
pub mod shared_limits;
pub mod ump;
/// How hard a key was struck, as this machine reads it: outside every
/// platform gate, because every host reads its own incoming MIDI through it.
/// How hard a key was struck, as this machine reads it. The reading lives
/// in the MIDI vocabulary crate so that the little screen's runtime can
/// show it too, and is re-exported here under the name it has always had.
pub use rackforge_midi_api::velocity_curve;
pub use rackforge_startup as startup;
/// The sequencer engine rides the same rule: patterns into sample-accurate
/// MIDI on every platform, gated by nothing.
pub mod sequencer;
pub mod state_store;
pub mod storage;
#[cfg(target_arch = "wasm32")]
mod volatile_edit;
#[cfg(not(target_arch = "wasm32"))]
use persistence::edit::Edit as DocumentEdit;
#[cfg(target_arch = "wasm32")]
use volatile_edit::Edit as DocumentEdit;
/// Deliberately outside every platform gate: the clock is host infrastructure
/// like the render pool, and the browser, Android and desktop hosts advance
/// the same arithmetic the Linux LIVE host does.
pub mod transport;

pub use default_instrument::{DEFAULT_INSTRUMENT_ID, choose_opening_instrument};
#[cfg(not(target_arch = "wasm32"))]
pub use hosted::unload_process_handlers;
pub use hosted::{LoadedPlugin, NATIVE_BUILDS_ENV, PluginInstance, PortableForm};
pub use isolated_state::{
    IsolatedPluginStateEditor, plugin_parameters, set_plugin_parameter, validate_parameter_write,
    validate_state_reference,
};
pub use live_parameter_state::LiveParameterStateStore;
#[cfg(not(target_arch = "wasm32"))]
pub use live_parameter_state::{
    LiveParameterTarget, LiveParameterWriter, LiveParameterWriterHandle,
};
pub use package::{PluginPackage, platform_key};
pub use parameter_link::{
    CompiledControllerMap, CompiledParameterLink, ControllerMapLinkContext, ParameterLinkOutput,
    SemanticParameterLinkContext, compile_controller_map_links, compile_semantic_parameter_links,
};
pub use sequencer::{CompiledPattern, SequencerEngine, SequencerLane};
pub use state_store::{MAX_PLUGIN_STATE_BYTES, PluginStateStore};
pub use storage::{PluginDirectory, PluginStorage, RECOMMENDED_PROGRAM_SUFFIX};
pub use transport::{Transport, TransportBlock, TransportSnapshot};
