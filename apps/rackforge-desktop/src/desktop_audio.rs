mod master_effects;
mod program_swap;
use rackforge_core::rack_voice::handoff as rack_handoff;

struct RackChange {
    rack: Option<Box<DesktopRack>>,
    part: rackforge_core::sequencer::PartActivation,
}
type RackHandoff = Arc<rack_handoff::Handoff<RackChange>>;

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, Sample, SampleFormat, SizedSample, SupportedBufferSize};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput};
use rackforge_audio_api::{InputMeter, OutputMeter, OutputMeterSnapshot};
use rackforge_control_api::PluginParameterValue;
use rackforge_controller_catalog::little_fallback;
use rackforge_core::parallel_render::{
    self, ParallelUnits, RenderPool, RenderTelemetry, ScheduledSlot, UnitJob,
    process_slots_sequential, spawn_telemetry_publisher,
};
use rackforge_core::play_output::PlayOutputTrim;
use rackforge_core::rack_voice::{
    RackCapture, RackEngine,
    continuity::{Layer, RackStage},
};
use rackforge_core::{
    CompiledParameterLink, LiveParameterStateStore, LiveParameterTarget, LiveParameterWriter,
    LiveParameterWriterHandle, LoadedPlugin, PluginInstance,
    isolated_state::parameter_value_is_valid,
    midi_hotplug::{PanicScope, panic_packets},
    velocity_curve::VelocityCurve,
};
use rackforge_dsp::output_ceiling;
use rackforge_midi_api::{
    IngressMidiEvent, MidiPacket as RoutedMidiPacket, MidiSourceDescriptor, MidiSourceId,
    MidiSourceKey,
};
use rackforge_plugin_api::{
    ParameterKind, ParameterSchema, PreparedProgram, PresetCatalog,
    abi::{MidiEventV1, ParameterEventV1},
};
use rackforge_session_api::{
    MasterLevel, MasterPan, RackForgeParameterInput, SemanticControlInput,
    rackforge_parameter_input, semantic_control_input,
};
use rackforge_surface_api::{SurfaceActivationRequest, SurfaceActivationResponse};
use rackforge_surface_runtime::little_adapter::{InputPhase, TextDisplay};
use rackforge_surface_runtime::{
    Input as SurfaceInput, Screen, ScreenMailbox, SurfaceUpdatePriority,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::UnsafeCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const AUDIO_SCHEMA_VERSION: u32 = 1;
const PLUGIN_OUTPUT_CHANNELS: usize = 2;
const MAX_STANDALONE_INPUT_CHANNELS: usize = 2;
const CAPTURE_RING_FRAMES: usize = 16_384;
const MAX_AUDIO_FRAMES: usize = 4_096;
/// The largest block the audio thread renders: what a Rack is built for.
pub const MAX_RACK_BLOCK_FRAMES: u32 = MAX_AUDIO_FRAMES as u32;
const MIDI_QUEUE_CAPACITY: usize = 4_096;
const COMMAND_QUEUE_CAPACITY: usize = 64;
const CONTROLLER_QUEUE_CAPACITY: usize = 256;
/// Never hand a plugin more MIDI in one block than the ABI guarantees it can
/// take. Every RackForge plugin declares 256 events, and a block that carries
/// more is rejected whole — which killed the audio stream, and killed it again
/// on every retry while the queue kept filling. The surplus stays in the
/// channel and arrives in the next block instead of being dropped: losing a
/// note-off would hang a note forever.
const MAX_MIDI_EVENTS_PER_BLOCK: usize = 256;
const COMMON_SAMPLE_RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];
const COMMON_BUFFER_FRAMES: [u32; 8] = [32, 64, 128, 256, 512, 1_024, 2_048, 4_096];
/// The buffer a new installation plays at, as on the Pi and Android.
const DEFAULT_BUFFER_FRAMES: u32 = 256;
/// Unity, because an instrument already reaches full scale on its own.
///
/// This was 6 dB, undocumented, and it was making the harshness players heard
/// on dense chords. Six decibels is a factor of two, and `clean_sample` then
/// squared the result off at full scale -- so a ten-note fortissimo came back
/// with one sample in six flat-topped, which is a high-order nonlinearity, and
/// a high-order nonlinearity on a chord makes intermodulation BELOW the lowest
/// note being played. Measured on the piano: six decibels of energy under
/// 40 Hz that no string was producing, on a chord whose lowest note is 41.
///
/// Measured at the plugins rather than assumed. Rendering a ten-note
/// fortissimo chord through each installed instrument, peak amplitude:
///
/// ```text
/// Concert Grand   0.925      RF-5   0.788      RF-106   0.368
/// ```
///
/// Every one of them sits under full scale on its own, which is what a
/// well-behaved instrument does -- nought dBFS is its ceiling, not a target to
/// be exceeded by the host. At unity none of the three clips at all; at six
/// the piano clipped 11.8% of its samples and RF-5 0.6%. RF-106 is the quiet
/// one and is probably why the gain was there, but eight decibels of headroom
/// is that plugin's own gain staging to spend, not something to buy for it by
/// distorting the other two.
///
/// The control stays, 0 to 12, for whoever wants it.
const DEFAULT_OUTPUT_GAIN_DB: i8 = 0;
const MAX_OUTPUT_GAIN_DB: i8 = 12;
const DEFAULT_INPUT_GAIN_DB: i8 = 0;
const MIN_INPUT_GAIN_DB: i8 = -60;
const MAX_INPUT_GAIN_DB: i8 = 24;
const MIDI_RECONNECT_INTERVAL: Duration = Duration::from_secs(1);
const MIDI_SUPERVISOR_TICK: Duration = Duration::from_millis(20);
const MASTER_SMOOTHING_FRAMES: u32 = 480;
const CONTROL_RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
pub(crate) const VIRTUAL_MIDI_SOURCE_KEY: MidiSourceKey = MidiSourceKey::new(u32::MAX);

/// A message the driver handed over this long after stamping it was held by
/// something between the keyboard and this process. The driver's stamp has
/// millisecond resolution, so anything much under this is the stamp's own
/// grain.
const MIDI_DRIVER_LATE_US: u64 = 10_000;
/// Added to two periods to decide that a message waited in our queue for
/// too long. One period is the normal wait: a message that arrives just
/// after a block started is taken by the next one.
const MIDI_QUEUE_LATE_EXTRA_US: u64 = 10_000;

/// A callback whose start came more than one and a half periods after the
/// previous one's. Scheduling jitter on a healthy stream stays well inside
/// half a period; a whole missed buffer is a full period late.
const LATE_CALLBACK_PERMILLE: u64 = 1_500;

#[derive(Default)]
struct AudioTelemetry {
    callback_count: AtomicU64,
    callback_frames: AtomicU64,
    callback_total_nanos: AtomicU64,
    callback_max_nanos: AtomicU64,
    /// A second maximum, which the health poll takes and clears. The one
    /// above is the worst block since the stream opened and never comes
    /// back down, so it cannot answer "is it happening now".
    callback_window_max_nanos: AtomicU64,
    callback_overruns: AtomicU64,
    callback_overrun_nanos: AtomicU64,
    callback_overrun_frames: AtomicU64,
    /// Callbacks that arrived more than half a period later than the block
    /// before them said they would. An overrun is a callback that took too
    /// long; this is one the driver called too late, which no amount of
    /// timing the callback itself can see. A driver that misses a buffer
    /// because another driver held the CPU at interrupt level produces a
    /// click and a perfectly punctual callback -- after the gap.
    late_callbacks: AtomicU64,
    /// The widest gap between two callback starts, as thousandths of the
    /// block period, since the health poll last took it.
    callback_window_max_gap_permille: AtomicU64,
    /// Blocks that went to the device as silence in place of what was
    /// rendered: a render that failed, or one that produced a sample that
    /// was not a number, which the output ceiling turns into zero. Either is
    /// heard as a click and neither was counted anywhere.
    silenced_blocks: AtomicU64,
    /// MIDI that reached this host late, in two places. `driver`: the
    /// driver stamped the message and handed it to our callback more than
    /// `MIDI_DRIVER_LATE_US` afterwards -- something in the operating
    /// system held it. `queue`: our callback had it, and no block took it
    /// for longer than two periods and `MIDI_QUEUE_LATE_EXTRA_US` -- our
    /// own engine held it. A note heard late, or a key that seems to stick
    /// because its release was heard late, is one or the other, and which
    /// one decides where to look. Counts, the worst delay since the health
    /// poll last took it, and the delay of the latest late message for the
    /// log.
    midi_driver_late: AtomicU64,
    midi_driver_window_worst_us: AtomicU64,
    midi_driver_last_late_us: AtomicU64,
    midi_queue_late: AtomicU64,
    midi_queue_window_worst_us: AtomicU64,
    midi_queue_last_late_us: AtomicU64,
    midi_dropped_events: AtomicU64,
    midi_panic_count: AtomicU64,
    stream_error_count: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AudioRuntimeStatus {
    pub callback_count: u64,
    /// Running totals, so two readings can be subtracted into a window.
    /// Everything derived below is a mean over the life of the stream.
    pub callback_frames: u64,
    pub callback_total_us: f64,
    pub callback_overrun_us: f64,
    pub callback_overrun_frames: u64,
    pub late_callbacks: u64,
    pub silenced_blocks: u64,
    pub midi_driver_late: u64,
    pub midi_queue_late: u64,
    /// The ASIO driver's own reports of audio it lost, process-wide: see
    /// `asio_sys::DriverDropouts`. Zero on WASAPI, which has no equivalent.
    pub driver_overloads: u64,
    pub driver_resyncs: u64,
    pub driver_skipped_buffers: u64,
    pub average_frames: f64,
    pub average_callback_us: f64,
    pub maximum_callback_us: f64,
    pub callback_budget_us: f64,
    pub callback_load_percent: f64,
    pub callback_overruns: u64,
    pub midi_dropped_events: u64,
    pub midi_panic_count: u64,
    pub stream_error_count: u64,
    pub capture_overruns: u64,
    pub capture_underruns: u64,
}

impl AudioTelemetry {
    fn record_callback(&self, frames: usize, sample_rate: u32, elapsed: Duration) {
        let nanos = elapsed.as_nanos().min(u128::from(u64::MAX)) as u64;
        self.callback_count.fetch_add(1, Ordering::Relaxed);
        self.callback_frames
            .fetch_add(frames as u64, Ordering::Relaxed);
        self.callback_total_nanos
            .fetch_add(nanos, Ordering::Relaxed);
        self.callback_max_nanos.fetch_max(nanos, Ordering::Relaxed);
        self.callback_window_max_nanos
            .fetch_max(nanos, Ordering::Relaxed);
        let budget = (frames as u64)
            .saturating_mul(1_000_000_000)
            .checked_div(u64::from(sample_rate))
            .unwrap_or(0);
        if budget > 0 && nanos > budget {
            self.callback_overruns.fetch_add(1, Ordering::Relaxed);
            // Kept apart from the totals above so a diagnosis can compare
            // the late callbacks against the rest: their size against the
            // usual block, and their length against their own budget.
            self.callback_overrun_nanos
                .fetch_add(nanos, Ordering::Relaxed);
            self.callback_overrun_frames
                .fetch_add(frames as u64, Ordering::Relaxed);
        }
    }

    /// Records the time between the start of the previous callback and the
    /// start of this one, against the period of the block this one was
    /// asked for.
    ///
    /// Measured against the CURRENT block because that is the one that
    /// states how much time passed: with ASIO every block is the same size,
    /// and a WASAPI stream asks for as many frames as the device consumed
    /// since the last fill, so a late wake there also asks for more frames
    /// and the ratio stays near one. It only climbs when time passed that no
    /// block accounted for -- a buffer the device played without us.
    fn record_gap(&self, gap: Duration, frames: usize, sample_rate: u32) {
        let period = (frames as u64)
            .saturating_mul(1_000_000_000)
            .checked_div(u64::from(sample_rate))
            .unwrap_or(0);
        if period == 0 {
            return;
        }
        let gap = gap.as_nanos().min(u128::from(u64::MAX)) as u64;
        let permille = gap.saturating_mul(1_000) / period;
        self.callback_window_max_gap_permille
            .fetch_max(permille, Ordering::Relaxed);
        if permille > LATE_CALLBACK_PERMILLE {
            self.late_callbacks.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn record_silenced_block(&self) {
        self.silenced_blocks.fetch_add(1, Ordering::Relaxed);
    }

    /// How long after the driver's stamp our callback got the message.
    fn record_midi_driver_delay(&self, delay_us: u64) {
        self.midi_driver_window_worst_us
            .fetch_max(delay_us, Ordering::Relaxed);
        if delay_us > MIDI_DRIVER_LATE_US {
            self.midi_driver_late.fetch_add(1, Ordering::Relaxed);
            self.midi_driver_last_late_us
                .store(delay_us, Ordering::Relaxed);
        }
    }

    /// How long a message waited in our queue before a block took it.
    fn record_midi_queue_delay(&self, delay_us: u64, period_us: u64) {
        self.midi_queue_window_worst_us
            .fetch_max(delay_us, Ordering::Relaxed);
        if delay_us > period_us.saturating_mul(2) + MIDI_QUEUE_LATE_EXTRA_US {
            self.midi_queue_late.fetch_add(1, Ordering::Relaxed);
            self.midi_queue_last_late_us
                .store(delay_us, Ordering::Relaxed);
        }
    }

    fn snapshot(&self, sample_rate: u32) -> AudioRuntimeStatus {
        let callback_count = self.callback_count.load(Ordering::Relaxed);
        let callback_frames = self.callback_frames.load(Ordering::Relaxed);
        let callback_nanos = self.callback_total_nanos.load(Ordering::Relaxed);
        let average_frames = if callback_count == 0 {
            0.0
        } else {
            callback_frames as f64 / callback_count as f64
        };
        let average_callback_us = if callback_count == 0 {
            0.0
        } else {
            callback_nanos as f64 / callback_count as f64 / 1_000.0
        };
        let callback_budget_us = average_frames / f64::from(sample_rate) * 1_000_000.0;
        let callback_load_percent = if callback_budget_us == 0.0 {
            0.0
        } else {
            average_callback_us / callback_budget_us * 100.0
        };
        AudioRuntimeStatus {
            callback_count,
            callback_frames,
            callback_total_us: callback_nanos as f64 / 1_000.0,
            callback_overrun_us: self.callback_overrun_nanos.load(Ordering::Relaxed) as f64
                / 1_000.0,
            callback_overrun_frames: self.callback_overrun_frames.load(Ordering::Relaxed),
            late_callbacks: self.late_callbacks.load(Ordering::Relaxed),
            silenced_blocks: self.silenced_blocks.load(Ordering::Relaxed),
            midi_driver_late: self.midi_driver_late.load(Ordering::Relaxed),
            midi_queue_late: self.midi_queue_late.load(Ordering::Relaxed),
            average_frames,
            average_callback_us,
            maximum_callback_us: self.callback_max_nanos.load(Ordering::Relaxed) as f64 / 1_000.0,
            callback_budget_us,
            callback_load_percent,
            callback_overruns: self.callback_overruns.load(Ordering::Relaxed),
            midi_dropped_events: self.midi_dropped_events.load(Ordering::Relaxed),
            midi_panic_count: self.midi_panic_count.load(Ordering::Relaxed),
            stream_error_count: self.stream_error_count.load(Ordering::Relaxed),
            // Filled in by `DesktopAudio::runtime_status`: the driver and
            // the capture ring are not this telemetry's to read.
            driver_overloads: 0,
            driver_resyncs: 0,
            driver_skipped_buffers: 0,
            capture_overruns: 0,
            capture_underruns: 0,
        }
    }
}

/// Bounded single-producer/single-consumer handoff between CPAL's capture and
/// playback callbacks. Neither side allocates, waits or locks. When a driver
/// falls behind, new capture samples are dropped and telemetry makes the
/// failure visible instead of blocking the real-time output callback.
struct CaptureRing {
    samples: Box<[UnsafeCell<f32>]>,
    write: AtomicUsize,
    read: AtomicUsize,
    overruns: AtomicU64,
    underruns: AtomicU64,
    /// What arrives on each selected input, after the input trim: the Rack
    /// editor shows it so a player sees the guitar before hearing it.
    meter: InputMeter,
}

// SAFETY: there is exactly one capture producer and one playback consumer.
// A slot is written before `write` is released and read only after it is
// acquired. A full slot is never overwritten until the consumer advances.
unsafe impl Sync for CaptureRing {}

impl CaptureRing {
    fn new(capacity: usize) -> Self {
        Self {
            samples: (0..capacity).map(|_| UnsafeCell::new(0.0)).collect(),
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            overruns: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            meter: InputMeter::default(),
        }
    }

    fn push_frame(&self, frame: &[f32]) {
        if frame.is_empty() {
            return;
        }
        let write = self.write.load(Ordering::Relaxed);
        let read = self.read.load(Ordering::Acquire);
        if write.wrapping_sub(read).saturating_add(frame.len()) > self.samples.len() {
            self.overruns.fetch_add(1, Ordering::Relaxed);
            return;
        }
        for (offset, sample) in frame.iter().copied().enumerate() {
            // SAFETY: this producer exclusively owns every unpublished slot
            // in this complete frame. The write cursor is released once, so
            // the consumer can never observe half a stereo frame.
            unsafe {
                *self.samples[(write + offset) % self.samples.len()].get() = sample;
            }
        }
        self.write
            .store(write.wrapping_add(frame.len()), Ordering::Release);
    }

    fn pop(&self) -> f32 {
        let read = self.read.load(Ordering::Relaxed);
        let write = self.write.load(Ordering::Acquire);
        if read == write {
            self.underruns.fetch_add(1, Ordering::Relaxed);
            return 0.0;
        }
        // SAFETY: the producer published this slot and cannot reuse it until
        // this consumer advances `read` below.
        let sample = unsafe { *self.samples[read % self.samples.len()].get() };
        self.read.store(read.wrapping_add(1), Ordering::Release);
        sample
    }
}

pub struct VoiceSpec {
    pub instance_id: String,
    pub small_readback: crate::small_readback::ParameterReadback,
    pub plugin: &'static LoadedPlugin,
    pub preset_id: Option<String>,
    pub resources: BTreeMap<String, PathBuf>,
    /// The player's last live state, restored so the faders mean what they
    /// meant yesterday. Panel edits used to live only in the running
    /// instance and every restart silently reset them.
    pub initial_state: Option<Vec<u8>>,
    /// Whether the adjustments recorded since the program was chosen are
    /// laid over it again; false drops them, as they were made on another
    /// program (see `initial_state`).
    pub restore_live_parameters: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AudioPreferences {
    pub schema_version: u32,
    pub driver: String,
    pub output_device: String,
    pub sample_rate_hz: u32,
    pub buffer_frames: Option<u32>,
    #[serde(default = "default_output_gain_db")]
    pub output_gain_db: i8,
    /// None keeps capture closed. Audio input is opt-in so connecting a
    /// microphone never starts monitoring it unexpectedly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_device: Option<String>,
    /// One-based physical channel numbers, in the order exposed to plugins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_channels: Vec<u16>,
    #[serde(default = "default_input_gain_db")]
    pub input_gain_db: i8,
    pub midi_inputs: Vec<String>,
    /// How hard a key was struck, as this machine reads it, for a device with
    /// no reading of its own. Absent in a file written before there was a
    /// curve, and absent means the identity.
    #[serde(default)]
    pub velocity_curve: VelocityCurve,
    /// And the reading for each keybed that has one, by port name. A curve
    /// belongs to the keyboard it corrects: a hammer action spreads its
    /// velocities across the range and a pad grid piles them at the top, so
    /// one reading for both is wrong for one of them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub velocity_curves: BTreeMap<String, VelocityCurve>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AudioDriverInfo {
    pub name: String,
    pub available: bool,
    pub detail: String,
}

/// The rate a first start opens an output at. On Windows the device's own:
/// WASAPI's shared mode runs at the mix format's rate. On Linux 48 kHz,
/// RackForge's rate on every platform, wherever the output takes it: the
/// desktop's sound server offers whatever rate its default device was last
/// set to -- 44.1 kHz on a SteamOS handheld, measured -- and resamples
/// anything else itself.
#[cfg(windows)]
fn preferred_sample_rate(output: &AudioOutputInfo) -> u32 {
    output.default_sample_rate
}

#[cfg(not(windows))]
fn preferred_sample_rate(output: &AudioOutputInfo) -> u32 {
    const RACKFORGE_RATE: u32 = 48_000;
    if output.sample_rates.contains(&RACKFORGE_RATE) {
        RACKFORGE_RATE
    } else {
        output.default_sample_rate
    }
}

/// The backend a first start opens: Windows' shared-mode WASAPI, which
/// every device speaks; on Linux ALSA, whose default device is the desktop's
/// sound server (PipeWire, or PulseAudio), so RackForge shares the card with
/// everything else on the desktop rather than taking it.
#[cfg(windows)]
const PREFERRED_DRIVER: &str = "WASAPI";
#[cfg(not(windows))]
const PREFERRED_DRIVER: &str = "ALSA";

/// What the ASIO driver asks of its host and cpal cannot pass on: resets,
/// and its own settings window. ASIO is Windows' driver model; elsewhere the
/// driver never asks and has no window.
#[cfg(windows)]
pub(crate) fn asio_driver_reset_requests() -> u64 {
    asio_sys::driver_reset_requests()
}

#[cfg(not(windows))]
pub(crate) fn asio_driver_reset_requests() -> u64 {
    0
}

#[cfg(windows)]
pub(crate) fn open_asio_control_panel() -> Result<(), String> {
    asio_sys::open_control_panel().map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub(crate) fn open_asio_control_panel() -> Result<(), String> {
    Err("ASIO is a Windows driver model".into())
}

/// The row that says ASIO exists and this build cannot use it.
///
/// Decided by whether cpal was compiled with an ASIO host, and by nothing
/// else. It used to be decided by whether the scan had produced an ASIO row,
/// which is not the same question: a scan that skips the ASIO driver because
/// it is the one streaming produces no row either, and then the live driver
/// was listed twice -- once as this, unavailable, and once as itself when its
/// cached rows were spliced back in. The settings page keys its driver
/// options by name, so it showed the unavailable one as selected and would
/// not let the real one be chosen.
#[cfg(any(windows, test))]
fn asio_placeholder(asio_in_build: bool) -> Option<AudioDriverInfo> {
    (!asio_in_build).then(|| AudioDriverInfo {
        name: "ASIO".into(),
        available: false,
        detail: "Not included in this build; an ASIO-enabled build and driver are required".into(),
    })
}

/// Puts the live backend's rows back into a scan that skipped it.
///
/// Rows of the same driver already in the scan are replaced, not joined:
/// the driver list is keyed by name everywhere it is shown, so two rows with
/// one name is never a richer list, only a broken selector.
pub fn splice_live_backend(
    fresh: &mut AudioInventory,
    live: &str,
    drivers: impl IntoIterator<Item = AudioDriverInfo>,
    outputs: impl IntoIterator<Item = AudioOutputInfo>,
    inputs: impl IntoIterator<Item = AudioInputInfo>,
) {
    fresh.drivers.retain(|driver| driver.name != live);
    fresh.outputs.retain(|output| output.driver != live);
    fresh.inputs.retain(|input| input.driver != live);
    fresh.drivers.extend(drivers);
    fresh.outputs.extend(outputs);
    fresh.inputs.extend(inputs);
}

#[derive(Clone, Debug, Serialize)]
pub struct AudioOutputInfo {
    pub driver: String,
    pub name: String,
    pub is_default: bool,
    pub channels: u16,
    pub default_sample_rate: u32,
    pub sample_rates: Vec<u32>,
    pub buffer_frames: Vec<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AudioInputInfo {
    pub driver: String,
    pub name: String,
    pub is_default: bool,
    pub channels: u16,
    pub default_sample_rate: u32,
    pub sample_rates: Vec<u32>,
    pub buffer_frames: Vec<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AudioInventory {
    pub drivers: Vec<AudioDriverInfo>,
    pub outputs: Vec<AudioOutputInfo>,
    pub inputs: Vec<AudioInputInfo>,
    pub midi_inputs: Vec<String>,
}

impl AudioInventory {
    pub fn scan() -> Result<Self> {
        Self::scan_skipping(None)
    }

    /// Scans every backend except `skip_driver`. Enumerating instantiates
    /// each ASIO driver, and instantiating the driver that is currently
    /// streaming makes single-client hardware (the Focusrite, measured) stop
    /// the running stream dead. The caller splices the skipped driver's rows
    /// back in from its cache.
    pub fn scan_skipping(skip_driver: Option<&str>) -> Result<Self> {
        let scan_started = Instant::now();
        let mut drivers = Vec::new();
        let mut outputs = Vec::new();
        let mut inputs = Vec::new();
        for host_id in cpal::available_hosts() {
            if skip_driver == Some(host_id.name()) {
                continue;
            }
            let driver = host_id.name().to_owned();
            let host = match cpal::host_from_id(host_id) {
                Ok(host) => host,
                Err(error) => {
                    drivers.push(AudioDriverInfo {
                        name: driver,
                        available: false,
                        detail: format!("Backend unavailable: {error}"),
                    });
                    continue;
                }
            };
            let default_name = host
                .default_output_device()
                .and_then(|device| device.name().ok());
            let default_input_name = host
                .default_input_device()
                .and_then(|device| device.name().ok());
            let mut driver_outputs = 0usize;
            let mut driver_inputs = 0usize;
            if let Ok(devices) = host.output_devices() {
                for device in devices {
                    let Ok(name) = device.name() else { continue };
                    let Ok(default) = device.default_output_config() else {
                        continue;
                    };
                    let supported = device
                        .supported_output_configs()
                        .map(|configs| configs.collect::<Vec<_>>())
                        .unwrap_or_default();
                    let sample_rates = supported_sample_rates(&supported, default.sample_rate().0);
                    let buffer_frames = supported_buffer_frames(&supported);
                    outputs.push(AudioOutputInfo {
                        driver: driver.clone(),
                        is_default: default_name.as_deref() == Some(name.as_str()),
                        name,
                        channels: default.channels(),
                        default_sample_rate: default.sample_rate().0,
                        sample_rates,
                        buffer_frames,
                    });
                    driver_outputs += 1;
                }
            }
            if let Ok(devices) = host.input_devices() {
                for device in devices {
                    let Ok(name) = device.name() else { continue };
                    let Ok(default) = device.default_input_config() else {
                        continue;
                    };
                    let supported = device
                        .supported_input_configs()
                        .map(|configs| configs.collect::<Vec<_>>())
                        .unwrap_or_default();
                    let sample_rates = supported_sample_rates(&supported, default.sample_rate().0);
                    let buffer_frames = supported_buffer_frames(&supported);
                    inputs.push(AudioInputInfo {
                        driver: driver.clone(),
                        is_default: default_input_name.as_deref() == Some(name.as_str()),
                        name,
                        channels: default.channels(),
                        default_sample_rate: default.sample_rate().0,
                        sample_rates,
                        buffer_frames,
                    });
                    driver_inputs += 1;
                }
            }
            drivers.push(AudioDriverInfo {
                name: driver,
                available: driver_outputs > 0,
                detail: if driver_outputs == 0 {
                    "No output devices found".into()
                } else {
                    format!("{driver_outputs} output device(s) · {driver_inputs} input device(s)")
                },
            });
        }

        // ASIO is Windows' driver model: elsewhere nothing is missing.
        #[cfg(windows)]
        {
            let asio_in_build = cpal::available_hosts()
                .iter()
                .any(|host| host.name() == "ASIO");
            if let Some(placeholder) = asio_placeholder(asio_in_build) {
                drivers.push(placeholder);
            }
        }
        outputs.sort_by(|left, right| {
            left.driver
                .cmp(&right.driver)
                .then_with(|| right.is_default.cmp(&left.is_default))
                .then_with(|| left.name.cmp(&right.name))
        });
        inputs.sort_by(|left, right| {
            left.driver
                .cmp(&right.driver)
                .then_with(|| right.is_default.cmp(&left.is_default))
                .then_with(|| left.name.cmp(&right.name))
        });
        let audio_ms = scan_started.elapsed().as_millis();
        let midi_started = Instant::now();
        let midi_inputs = discover_all_midi_inputs()?;
        // Written every time: a scan opens every endpoint of every backend
        // it covers, and that is exactly the kind of thing that, run while
        // someone plays, has to be ruled in or out by a time in the log.
        println!(
            "DESKTOP_AUDIO_INVENTORY_SCAN t_ms={} audio_ms={audio_ms} midi_ms={} skipped={skip_driver:?}",
            log_clock_ms(),
            midi_started.elapsed().as_millis(),
        );
        Ok(Self {
            drivers,
            outputs,
            inputs,
            midi_inputs,
        })
    }

    pub fn default_preferences(&self) -> Result<AudioPreferences> {
        let output = self
            .outputs
            .iter()
            .find(|output| output.driver == PREFERRED_DRIVER && output.is_default)
            .or_else(|| self.outputs.iter().find(|output| output.is_default))
            .or_else(|| {
                self.outputs
                    .iter()
                    .find(|output| output.driver == PREFERRED_DRIVER)
            })
            .or_else(|| self.outputs.first())
            .context("This computer has no available audio output")?;
        Ok(AudioPreferences {
            schema_version: AUDIO_SCHEMA_VERSION,
            driver: output.driver.clone(),
            output_device: output.name.clone(),
            sample_rate_hz: preferred_sample_rate(output),
            // RackForge's buffer on every platform, where the output takes
            // it; the driver's own otherwise.
            buffer_frames: output
                .buffer_frames
                .contains(&DEFAULT_BUFFER_FRAMES)
                .then_some(DEFAULT_BUFFER_FRAMES),
            output_gain_db: DEFAULT_OUTPUT_GAIN_DB,
            input_device: None,
            input_channels: Vec::new(),
            input_gain_db: DEFAULT_INPUT_GAIN_DB,
            midi_inputs: self.midi_inputs.clone(),
            velocity_curve: VelocityCurve::default(),
            velocity_curves: BTreeMap::new(),
        })
    }

    pub fn output(&self, preferences: &AudioPreferences) -> Option<&AudioOutputInfo> {
        self.outputs.iter().find(|output| {
            output.driver == preferences.driver && output.name == preferences.output_device
        })
    }

    pub fn input(&self, preferences: &AudioPreferences) -> Option<&AudioInputInfo> {
        let name = preferences.input_device.as_deref()?;
        self.inputs
            .iter()
            .find(|input| input.driver == preferences.driver && input.name == name)
    }

    pub fn validate(&self, preferences: &AudioPreferences) -> Result<()> {
        if preferences.schema_version != AUDIO_SCHEMA_VERSION {
            bail!(
                "unsupported audio configuration schema {}",
                preferences.schema_version
            );
        }
        let driver = self
            .drivers
            .iter()
            .find(|driver| driver.name == preferences.driver)
            .with_context(|| format!("audio driver {:?} is not installed", preferences.driver))?;
        if !driver.available {
            bail!("audio driver {:?} is unavailable", preferences.driver);
        }
        let output = self.output(preferences).with_context(|| {
            format!(
                "audio output {:?} is unavailable on {}",
                preferences.output_device, preferences.driver
            )
        })?;
        if !output.sample_rates.contains(&preferences.sample_rate_hz) {
            bail!(
                "{} Hz is not supported by {:?}",
                preferences.sample_rate_hz,
                preferences.output_device
            );
        }
        if let Some(frames) = preferences.buffer_frames
            && !output.buffer_frames.contains(&frames)
        {
            bail!(
                "a {frames}-frame buffer is not supported by {:?}",
                preferences.output_device
            );
        }
        if !(0..=MAX_OUTPUT_GAIN_DB).contains(&preferences.output_gain_db) {
            bail!("output gain must be between 0 and {MAX_OUTPUT_GAIN_DB} dB");
        }
        if !(MIN_INPUT_GAIN_DB..=MAX_INPUT_GAIN_DB).contains(&preferences.input_gain_db) {
            bail!("input gain must be between {MIN_INPUT_GAIN_DB} and {MAX_INPUT_GAIN_DB} dB");
        }
        if let Some(input_name) = preferences.input_device.as_deref() {
            let input = self.input(preferences).with_context(|| {
                format!(
                    "audio input {input_name:?} is unavailable on {}",
                    preferences.driver
                )
            })?;
            if !input.sample_rates.contains(&preferences.sample_rate_hz) {
                bail!(
                    "{} Hz is not supported by input {:?}",
                    preferences.sample_rate_hz,
                    input.name
                );
            }
            if let Some(frames) = preferences.buffer_frames
                && !input.buffer_frames.contains(&frames)
            {
                bail!(
                    "a {frames}-frame buffer is not supported by input {:?}",
                    input.name
                );
            }
            if preferences.input_channels.is_empty() {
                bail!("select at least one channel for audio input {input_name:?}");
            }
            if preferences.input_channels.len() > MAX_STANDALONE_INPUT_CHANNELS {
                bail!(
                    "Desktop supports at most {MAX_STANDALONE_INPUT_CHANNELS} simultaneous input channels"
                );
            }
            let selected = preferences
                .input_channels
                .iter()
                .copied()
                .collect::<BTreeSet<_>>();
            if selected.len() != preferences.input_channels.len()
                || selected
                    .iter()
                    .any(|channel| !(1..=input.channels).contains(channel))
            {
                bail!(
                    "input channels must be unique and between 1 and {} for {:?}",
                    input.channels,
                    input.name
                );
            }
        } else if !preferences.input_channels.is_empty() {
            bail!("audio input channels require an input device");
        }
        Ok(())
    }
}

impl AudioPreferences {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        if !path.is_file() {
            return Ok(None);
        }
        let text = fs::read_to_string(path)
            .with_context(|| format!("reading audio configuration {}", path.display()))?;
        let preferences = toml::from_str(&text)
            .with_context(|| format!("parsing audio configuration {}", path.display()))?;
        Ok(Some(preferences))
    }

    pub fn persist(&self, path: &Path) -> Result<()> {
        let parent = path.parent().context("audio configuration has no parent")?;
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
        if temporary.exists() {
            fs::remove_file(&temporary)
                .with_context(|| format!("removing stale {}", temporary.display()))?;
        }
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)
            .with_context(|| format!("creating {}", temporary.display()))?;
        file.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if path.exists() {
            fs::remove_file(path).with_context(|| format!("replacing {}", path.display()))?;
        }
        fs::rename(&temporary, path)
            .with_context(|| format!("activating audio configuration {}", path.display()))
    }
}

pub(crate) fn fallback_preserving_midi(
    mut defaults: AudioPreferences,
    saved: &AudioPreferences,
) -> AudioPreferences {
    defaults.midi_inputs.clone_from(&saved.midi_inputs);
    defaults
}

struct PreparedCapture {
    stream: cpal::Stream,
    ring: Arc<CaptureRing>,
    channels: usize,
    summary: String,
}

fn prepare_capture_stream(
    host: &cpal::Host,
    preferences: &AudioPreferences,
    errors: Arc<Mutex<Option<String>>>,
    telemetry: Arc<AudioTelemetry>,
) -> Result<Option<PreparedCapture>> {
    let Some(input_name) = preferences.input_device.as_deref() else {
        return Ok(None);
    };
    if preferences.input_channels.is_empty() {
        bail!("audio input {input_name:?} has no selected channels");
    }
    if preferences.input_channels.len() > MAX_STANDALONE_INPUT_CHANNELS {
        bail!(
            "Desktop supports at most {MAX_STANDALONE_INPUT_CHANNELS} simultaneous input channels"
        );
    }
    if preferences.input_channels.contains(&0) {
        bail!("audio input channels are one-based and cannot contain zero");
    }
    let highest_channel = preferences
        .input_channels
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    let device = host
        .input_devices()
        .context("enumerating audio inputs")?
        .find(|device| device.name().as_deref() == Ok(input_name))
        .with_context(|| format!("audio input {input_name:?} is unavailable"))?;
    let supported = device
        .supported_input_configs()
        .context("reading supported input formats")?
        .filter(|config| {
            config.channels() >= highest_channel
                && config.min_sample_rate().0 <= preferences.sample_rate_hz
                && preferences.sample_rate_hz <= config.max_sample_rate().0
                && buffer_supported(config.buffer_size(), preferences.buffer_frames)
        })
        .min_by_key(|config| {
            (
                config.sample_format() != SampleFormat::F32,
                config.channels(),
            )
        })
        .with_context(|| {
            format!(
                "{} Hz with the selected buffer and channels is unsupported by input {input_name:?}",
                preferences.sample_rate_hz
            )
        })?;
    let sample_format = supported.sample_format();
    let mut config: cpal::StreamConfig = supported
        .with_sample_rate(cpal::SampleRate(preferences.sample_rate_hz))
        .into();
    config.buffer_size = preferences
        .buffer_frames
        .map_or(BufferSize::Default, BufferSize::Fixed);
    let device_channels = usize::from(config.channels);
    let selected_channels = preferences
        .input_channels
        .iter()
        .map(|channel| usize::from(*channel - 1))
        .collect::<Vec<_>>();
    let exposed_channels = selected_channels.len();
    let ring = Arc::new(CaptureRing::new(
        CAPTURE_RING_FRAMES.saturating_mul(exposed_channels),
    ));
    let callback_ring = Arc::clone(&ring);
    let input_gain = db_to_amplitude(preferences.input_gain_db);
    let callback_errors = Arc::clone(&errors);
    let stream_errors = errors;
    let stream_telemetry = telemetry;
    let stream = device
        .build_input_stream_raw(
            &config,
            sample_format,
            move |data, _| {
                if let Err(error) = capture_input(
                    data,
                    sample_format,
                    device_channels,
                    &selected_channels,
                    input_gain,
                    &callback_ring,
                ) {
                    publish_error(&callback_errors, format!("Audio capture failed: {error:#}"));
                }
            },
            move |error| {
                stream_telemetry
                    .stream_error_count
                    .fetch_add(1, Ordering::Relaxed);
                publish_error(
                    &stream_errors,
                    format!("Audio input stream failed: {error}"),
                );
            },
            None,
        )
        .with_context(|| format!("opening audio input {input_name:?}"))?;
    let selected = preferences
        .input_channels
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join("+");
    Ok(Some(PreparedCapture {
        stream,
        ring,
        channels: exposed_channels,
        summary: format!(
            "input {input_name} ch {selected} {:+} dB",
            preferences.input_gain_db
        ),
    }))
}

pub struct DesktopAudio {
    _stream: cpal::Stream,
    _input_stream: Option<cpal::Stream>,
    midi_supervisor: MidiSupervisor,
    command_sender: SyncSender<AudioCommand>,
    rack_handoff: RackHandoff,
    /// Notes played on a surface, sharing the hardware MIDI queue.
    injected_midi: SyncSender<MidiPacket>,
    last_strike: Arc<AtomicU64>,
    controller_receiver: Receiver<DesktopControllerEvent>,
    display_mailbox: ScreenMailbox,
    errors: Arc<Mutex<Option<String>>>,
    telemetry: Arc<AudioTelemetry>,
    output_meter: Arc<OutputMeter>,
    effects: master_effects::Monitor,
    /// The last seconds of output and the MIDI that played them.
    recorder: Arc<OutputRecorder>,
    capture_ring: Option<Arc<CaptureRing>>,
    sample_rate: u32,
    summary: String,
    _voice_reclaimer: thread::JoinHandle<()>,
    _live_parameter_writer: LiveParameterWriter,
    data_root: PathBuf,
}

impl DesktopAudio {
    pub(crate) fn parameter_writer(&self) -> LiveParameterWriterHandle {
        self._live_parameter_writer.handle()
    }
    pub fn start(
        specs: Vec<VoiceSpec>,
        preferences: &AudioPreferences,
        active_instance_id: Option<&str>,
        external_controller: bool,
        data_root: &Path,
    ) -> Result<Self> {
        if specs.is_empty() {
            bail!("no playable plugin is available for the audio engine");
        }
        // The adjustments saved for a plugin whose program was not restored
        // were made on another program: dropped now, before anything can
        // fail, so a later start does not lay them over this one.
        let mut live_parameter_store = LiveParameterStateStore::open(Some(data_root))?;
        let mut dropped = false;
        for spec in specs.iter().filter(|spec| !spec.restore_live_parameters) {
            dropped |= live_parameter_store.clear_plugin(&spec.plugin.manifest().id);
        }
        if dropped {
            live_parameter_store.flush()?;
        }

        let host_id = cpal::available_hosts()
            .into_iter()
            .find(|host| host.name() == preferences.driver)
            .with_context(|| format!("audio driver {:?} is unavailable", preferences.driver))?;
        let host = cpal::host_from_id(host_id)
            .with_context(|| format!("opening audio driver {}", preferences.driver))?;
        let device = host
            .output_devices()
            .context("enumerating audio outputs")?
            .find(|device| device.name().as_deref() == Ok(preferences.output_device.as_str()))
            .with_context(|| {
                format!(
                    "audio output {:?} is unavailable",
                    preferences.output_device
                )
            })?;
        let supported = device
            .supported_output_configs()
            .context("reading supported audio formats")?
            .filter(|config| {
                config.min_sample_rate().0 <= preferences.sample_rate_hz
                    && preferences.sample_rate_hz <= config.max_sample_rate().0
                    && buffer_supported(config.buffer_size(), preferences.buffer_frames)
            })
            .max_by_key(|config| {
                (
                    config.channels() >= PLUGIN_OUTPUT_CHANNELS as u16,
                    config.sample_format() == SampleFormat::F32,
                    std::cmp::Reverse(config.channels()),
                )
            })
            .with_context(|| {
                format!(
                    "{} Hz with the selected buffer is unsupported by {:?}",
                    preferences.sample_rate_hz, preferences.output_device
                )
            })?;
        let sample_format = supported.sample_format();
        let mut config: cpal::StreamConfig = supported
            .with_sample_rate(cpal::SampleRate(preferences.sample_rate_hz))
            .into();
        config.buffer_size = preferences
            .buffer_frames
            .map_or(BufferSize::Default, BufferSize::Fixed);
        let device_channels = usize::from(config.channels);
        if device_channels == 0 {
            bail!("the selected audio output reports zero channels");
        }

        let live_parameter_targets = specs
            .iter()
            .map(|spec| LiveParameterTarget {
                plugin_id: spec.plugin.manifest().id.clone(),
                plugin_version: spec.plugin.manifest().version.to_string(),
                schema: spec.plugin.parameters().clone(),
            })
            .collect::<Vec<_>>();
        let voice_capacity = specs.len().saturating_add(8);
        let mut voices = Vec::with_capacity(specs.len());
        for (live_parameter_target, spec) in specs.into_iter().enumerate() {
            voices.push(prepare_audio_voice(
                spec,
                config.sample_rate.0,
                live_parameter_target,
                &live_parameter_store,
            )?);
        }
        let live_parameter_writer =
            LiveParameterWriter::start(live_parameter_store, live_parameter_targets)?;
        let live_parameter_writer_handle = live_parameter_writer.handle();
        let active_voice = active_instance_id
            .and_then(|active| voices.iter().position(|voice| voice.instance_id == active))
            .unwrap_or(0);

        let telemetry = Arc::new(AudioTelemetry::default());
        let output_meter = Arc::new(OutputMeter::default());
        // Fifteen seconds at the stream's own rate, allocated here and never
        // in the callback.
        let recorder = Arc::new(OutputRecorder::new(config.sample_rate.0));
        let (effects, master_effects) = master_effects::pair(config.sample_rate.0);
        let (midi_sender, midi_receiver) = mpsc::sync_channel(MIDI_QUEUE_CAPACITY);
        // Notes played on a surface deserve the same queue as notes played on
        // a keyboard: 4096 deep, and anything that does not fit in this block
        // waits for the next one.
        let injected_midi = midi_sender.clone();
        let last_strike = Arc::new(AtomicU64::new(0));
        let (controller_sender, controller_receiver) =
            mpsc::sync_channel(CONTROLLER_QUEUE_CAPACITY);
        let display_mailbox = ScreenMailbox::default();
        let (midi_supervisor, midi_names) = MidiSupervisor::start(
            midi_sender,
            preferences.midi_inputs.clone(),
            Arc::clone(&telemetry),
            controller_sender,
            display_mailbox.clone(),
            external_controller,
        )?;
        let (command_sender, command_receiver) = mpsc::sync_channel(COMMAND_QUEUE_CAPACITY);
        let (retired_voice_sender, retired_voice_receiver) = mpsc::sync_channel(voice_capacity);
        let voice_reclaimer = thread::Builder::new()
            .name("rackforge-audio-voice-reclaimer".into())
            .spawn(move || while retired_voice_receiver.recv().is_ok() {})?;
        let errors = Arc::new(Mutex::new(None));
        let prepared_capture = prepare_capture_stream(
            &host,
            preferences,
            Arc::clone(&errors),
            Arc::clone(&telemetry),
        )?;
        let capture_ring = prepared_capture
            .as_ref()
            .map(|capture| Arc::clone(&capture.ring));
        let capture_channels = prepared_capture
            .as_ref()
            .map_or(0, |capture| capture.channels);
        let callback_errors = Arc::clone(&errors);
        let stream_errors = Arc::clone(&errors);
        let callback_telemetry = Arc::clone(&telemetry);
        let stream_telemetry = Arc::clone(&telemetry);
        let callback_sample_rate = config.sample_rate.0;
        let callback_channels = device_channels;
        let (clock_sender, clock_receiver) = mpsc::sync_channel::<u8>(1024);
        spawn_clock_writer(clock_receiver);
        let rack_handoff = RackHandoff::default();
        let mut processor = AudioProcessor {
            rack_handoff: rack_handoff.clone(),
            pending_program: None,
            voices,
            active_voice,
            chain: Vec::new(),
            chain_scratch: vec![0.0; MAX_AUDIO_FRAMES * PLUGIN_OUTPUT_CHANNELS],
            midi_receiver,
            command_receiver,
            events: Vec::with_capacity(
                MAX_MIDI_EVENTS_PER_BLOCK * (1 + rackforge_core::sequencer::MAX_SEQUENCER_LANES),
            ),
            sequencer_scratch: Vec::with_capacity(
                MAX_MIDI_EVENTS_PER_BLOCK * rackforge_core::sequencer::MAX_SEQUENCER_LANES,
            ),
            parameter_events: Vec::with_capacity(MAX_MIDI_EVENTS_PER_BLOCK),
            parameter_links: Vec::new(),
            control_layers: Default::default(),
            host_buttons: Vec::new(),
            held_controls: Vec::new(),
            velocity_curve: preferences.velocity_curve.sanitised(),
            velocity_curves: compile_velocity_curves(&preferences.velocity_curves),
            last_strike: Arc::clone(&last_strike),
            strike_count: 0,
            output: vec![0.0; MAX_AUDIO_FRAMES * PLUGIN_OUTPUT_CHANNELS],
            plugin_input: vec![0.0; MAX_AUDIO_FRAMES * MAX_STANDALONE_INPUT_CHANNELS],
            capture: capture_ring.clone(),
            capture_channels,
            device_channels,
            output_gain: db_to_amplitude(preferences.output_gain_db),
            output_meter: Arc::clone(&output_meter),
            master_effects,
            master_gain: MasterGain::new(MasterLevel::UNITY),
            master_balance: MasterBalance::new(MasterPan::CENTER),
            stopped: false,
            conducting: false,
            retired_voice_sender,
            deferred_retire: Vec::with_capacity(voice_capacity),
            live_parameter_writer: live_parameter_writer_handle,
            sample_rate: config.sample_rate.0,
            render_pool: {
                let render_telemetry = RenderTelemetry::new(parallel_render::MAX_RENDER_SLOTS);
                spawn_telemetry_publisher(&render_telemetry, Duration::from_secs(1));
                RenderPool::automatic(render_telemetry)
            },
            render_telemetry: RenderTelemetry::new(0),
            audio_telemetry: Arc::clone(&telemetry),
            recorder: Arc::clone(&recorder),
            clock_sender,
            clock_scratch: Vec::with_capacity(64),
            clock_frequency: performance_frequency(),
            previous_block_clock: 0,
            sequencer: rackforge_core::SequencerEngine::new(f64::from(config.sample_rate.0))
                .or_else(|| rackforge_core::SequencerEngine::new(48_000.0))
                .expect("48 kHz is inside the transport bounds"),
            rack: None,
            rack_capture: vec![0.0; MAX_AUDIO_FRAMES * capture_channels],
            // The physical inputs, one-based, in capture order.
            rack_capture_inputs: (1..=capture_channels as u32).collect(),
        };
        processor.render_telemetry = Arc::clone(processor.render_pool.telemetry());
        let engage_callback_thread = std::sync::Once::new();
        let mut previous_callback_start: Option<Instant> = None;
        let stream = device
            .build_output_stream_raw(
                &config,
                sample_format,
                move |data, _| {
                    // The WASAPI callback thread arrives without the
                    // Multimedia Class boost ASIO drivers provide; request
                    // the best the platform grants, once, on this thread.
                    engage_callback_thread.call_once(|| {
                        let status = rackforge_core::realtime::engage(
                            rackforge_core::realtime::DEFAULT_AUDIO_PRIORITY,
                        );
                        println!("DESKTOP_AUDIO_CALLBACK {status}");
                        // Per-thread promotion is not enough on Windows 11:
                        // EcoQoS throttles the whole process once none of its
                        // windows is in front, and a boosted thread inside a
                        // throttled process still runs on a slower clock. That
                        // is heard as xruns that start when another window is
                        // clicked and stop when RackForge is in front again.
                        let throttling = rackforge_core::realtime::exempt_process_from_throttling();
                        println!("DESKTOP_AUDIO_THROTTLING {throttling:?}");
                        println!(
                            "DESKTOP_AUDIO_SUBNORMALS {:?}",
                            rackforge_core::realtime::flush_subnormals()
                        );
                    });
                    // `engage` already set the flags, once. This thread is
                    // the driver's, not ours, and nothing stops an ASIO
                    // driver from restoring its own floating-point control
                    // word between callbacks; if one did, every plugin tail
                    // would fall back to microcode speed with no sign of
                    // why. Checking costs one register read per block.
                    rackforge_core::realtime::flush_subnormals();
                    let started = Instant::now();
                    let frames = data.len() / callback_channels;
                    if let Some(previous) = previous_callback_start.replace(started) {
                        callback_telemetry.record_gap(
                            started.duration_since(previous),
                            frames,
                            callback_sample_rate,
                        );
                    }
                    match render_output(&mut processor, data, sample_format) {
                        Ok(RenderedBlock::Clean) => {}
                        Ok(RenderedBlock::SilencedNonFinite) => {
                            callback_telemetry.record_silenced_block();
                        }
                        Err(error) => {
                            silence_output(data, sample_format);
                            callback_telemetry.record_silenced_block();
                            // `{:#}` keeps the cause chain: without it every
                            // audio failure reads as the outermost context
                            // and the real reason never reaches the log.
                            publish_error(&callback_errors, format!("{error:#}"));
                        }
                    }
                    callback_telemetry.record_callback(
                        frames,
                        callback_sample_rate,
                        started.elapsed(),
                    );
                },
                move |error| {
                    stream_telemetry
                        .stream_error_count
                        .fetch_add(1, Ordering::Relaxed);
                    publish_error(&stream_errors, format!("Audio stream failed: {error}"));
                },
                None,
            )
            .with_context(|| format!("opening audio output {:?}", preferences.output_device))?;
        stream.play().context("starting audio playback")?;
        let (input_stream, input_summary) = if let Some(capture) = prepared_capture {
            capture.stream.play().context("starting audio capture")?;
            (Some(capture.stream), capture.summary)
        } else {
            (None, "input disabled".into())
        };

        let midi_summary = if midi_names.is_empty() {
            "no MIDI inputs".into()
        } else {
            midi_names.join(", ")
        };
        let buffer = preferences.buffer_frames.map_or_else(
            || "default buffer".into(),
            |frames| format!("{frames} frames"),
        );
        let summary = format!(
            "{} · {} · {} Hz · {buffer} · {} ch · {:+} dB · {input_summary} · MIDI: {midi_summary}",
            preferences.driver,
            preferences.output_device,
            config.sample_rate.0,
            config.channels,
            preferences.output_gain_db
        );
        println!("DESKTOP_AUDIO_READY {summary}");
        Ok(Self {
            _stream: stream,
            _input_stream: input_stream,
            midi_supervisor,
            command_sender,
            rack_handoff,
            injected_midi,
            last_strike: Arc::clone(&last_strike),
            controller_receiver,
            display_mailbox,
            errors,
            telemetry,
            output_meter,
            effects,
            recorder,
            capture_ring,
            sample_rate: config.sample_rate.0,
            summary,
            _voice_reclaimer: voice_reclaimer,
            _live_parameter_writer: live_parameter_writer,
            data_root: data_root.to_path_buf(),
        })
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn runtime_status(&self) -> AudioRuntimeStatus {
        let mut status = self.telemetry.snapshot(self.sample_rate);
        #[cfg(windows)]
        {
            let dropouts = asio_sys::driver_dropouts();
            status.driver_overloads = dropouts.overloads;
            status.driver_resyncs = dropouts.resyncs;
            status.driver_skipped_buffers = dropouts.skipped_buffers;
        }
        if let Some(capture) = &self.capture_ring {
            status.capture_overruns = capture.overruns.load(Ordering::Relaxed);
            status.capture_underruns = capture.underruns.load(Ordering::Relaxed);
        }
        status
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The longest MIDI delays since this was last called, in microseconds
    /// -- driver to callback, and callback to block -- and zero for the next
    /// caller.
    pub fn take_midi_window_worst_us(&self) -> (u64, u64) {
        (
            self.telemetry
                .midi_driver_window_worst_us
                .swap(0, Ordering::Relaxed),
            self.telemetry
                .midi_queue_window_worst_us
                .swap(0, Ordering::Relaxed),
        )
    }

    /// The widest gap between two callbacks since this was last called, as
    /// a percentage of the block period, and zero for the next caller.
    pub fn take_callback_window_gap_percent(&self) -> f64 {
        self.telemetry
            .callback_window_max_gap_permille
            .swap(0, Ordering::Relaxed) as f64
            / 10.0
    }

    /// The worst callback since this was last called, in microseconds, and
    /// zero for the next caller. Taking it is what makes it a window.
    pub fn take_callback_window_peak_us(&self) -> f64 {
        self.telemetry
            .callback_window_max_nanos
            .swap(0, Ordering::Relaxed) as f64
            / 1_000.0
    }

    /// Saves the flight recorder into `directory`, as `<stem>.wav` and
    /// `<stem>.txt`, and returns the WAV's path with how many seconds and
    /// messages it holds.
    ///
    /// The ring is copied here, which takes a few milliseconds; the files
    /// are written on a thread of their own, so the caller is not held for
    /// the disk. The path is known before the file is finished.
    pub fn save_output_capture(&self, directory: &Path) -> (PathBuf, f64, usize) {
        let snapshot = self.recorder.snapshot();
        let seconds = snapshot.samples.len() as f64 / 2.0 / f64::from(snapshot.sample_rate.max(1));
        let messages = snapshot.events.len();
        let stem = format!(
            "click-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs())
        );
        let path = directory.join(format!("{stem}.wav"));
        let directory = directory.to_path_buf();
        let _ = thread::Builder::new()
            .name("rackforge-output-capture".into())
            .spawn(
                move || match write_recorder_snapshot(&snapshot, &directory, &stem) {
                    Ok(path) => println!(
                        "DESKTOP_OUTPUT_CAPTURED t_ms={} path={}",
                        log_clock_ms(),
                        path.display()
                    ),
                    Err(error) => eprintln!("DESKTOP_OUTPUT_CAPTURE_FAILED error={error:#}"),
                },
            );
        (path, seconds, messages)
    }

    pub fn take_output_meter(&self) -> OutputMeterSnapshot {
        self.output_meter.take()
    }

    /// Whether the chosen input opened and is being captured.
    pub fn capturing(&self) -> bool {
        self.capture_ring.is_some()
    }

    /// The peaks of the first `channels` captured inputs since the last take.
    pub fn take_input_peaks(&self, channels: usize) -> Vec<f32> {
        self.capture_ring
            .as_ref()
            .map_or_else(Vec::new, |capture| capture.meter.take(channels))
    }

    /// Raw callback count, for the stall watchdog: a healthy stream renders
    /// blocks continuously (silence included), so a counter that stops
    /// advancing means the driver stopped calling back -- which is exactly
    /// how an ASIO device dies when another client grabs the hardware. No
    /// error is ever reported on that path; the count is the only witness.
    pub fn callback_blocks(&self) -> u64 {
        self.telemetry.callback_count.load(Ordering::Relaxed)
    }

    pub fn diagnostics(&self) -> String {
        let status = self.runtime_status();
        format!(
            "{}\nCallback: {} blocks · {:.1}% CPU · avg {:.1} µs · max {:.1} µs · budget {:.1} µs · {:.0} frames\nDeadlines missed: {} · MIDI dropped: {} · disconnect panics: {} · stream errors: {} · input overruns: {} · input underruns: {}",
            self.summary,
            status.callback_count,
            status.callback_load_percent,
            status.average_callback_us,
            status.maximum_callback_us,
            status.callback_budget_us,
            status.average_frames,
            status.callback_overruns,
            status.midi_dropped_events,
            status.midi_panic_count,
            status.stream_error_count,
            status.capture_overruns,
            status.capture_underruns,
        )
    }

    pub fn select_plugin(&self, instance_id: &str) -> Result<()> {
        self.send_command(AudioCommand::SelectPlugin(instance_id.into()))
    }

    pub fn select_sound(&self, instance_id: &str, sound_id: &str) -> Result<()> {
        self.send_command(AudioCommand::SelectSound {
            instance_id: instance_id.into(),
            sound_id: sound_id.into(),
        })
    }

    pub fn activate_surface(
        &self,
        instance_id: &str,
        request: SurfaceActivationRequest,
    ) -> Result<SurfaceActivationResponse> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::ActivateSurface {
            instance_id: instance_id.into(),
            request,
            reply,
        })?;
        receive_control_response(receiver, "activate plugin surface")
    }

    pub fn preview_program(
        &self,
        instance_id: &str,
        prepared: PreparedProgram,
        reset: bool,
    ) -> Result<()> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::PreviewProgram {
            instance_id: instance_id.into(),
            prepared,
            reset,
            reply,
        })?;
        receive_control_response(receiver, "preview program")
    }

    pub fn restore_program(&self, instance_id: &str, sound_id: Option<&str>) -> Result<()> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::RestoreProgram {
            instance_id: instance_id.into(),
            sound_id: sound_id.map(str::to_owned),
            reply,
        })?;
        receive_control_response(receiver, "restore program")
    }

    pub fn plugin_parameters(
        &self,
        instance_id: &str,
    ) -> Result<rackforge_core::panel::ParameterSnapshot> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::PluginParameters {
            instance_id: instance_id.into(),
            reply,
        })?;
        receive_control_response(receiver, "read plugin parameters")
    }

    pub fn apply_position_bank(
        &self,
        instance_id: &str,
        edits: Vec<(u32, f64)>,
    ) -> Result<Vec<(u32, f64)>> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::ApplyPositionBank {
            instance_id: instance_id.into(),
            edits,
            reply,
        })?;
        receive_control_response(receiver, "apply physical control bank")
    }

    pub fn set_plugin_parameter(
        &self,
        instance_id: &str,
        parameter_index: u32,
        value: f64,
    ) -> Result<f64> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::SetPluginParameter {
            instance_id: instance_id.into(),
            parameter_index,
            value,
            reply,
        })?;
        receive_control_response(receiver, "set plugin parameter")
    }

    pub fn replace_parameter_links(
        &self,
        table: rackforge_core::parameter_link::ParameterLinkTable,
        rack_links: Vec<CompiledParameterLink>,
    ) -> Result<()> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::ReplaceParameterLinks {
            table,
            rack_links,
            reply,
        })?;
        receive_control_response(receiver, "replace parameter links")
    }

    pub fn save_active_state(&self) -> Result<Vec<u8>> {
        let receiver = self.begin_save_active_state()?;
        receive_control_response(receiver, "save plugin state")
    }

    /// Starts a state snapshot without blocking the window thread. Desktop's
    /// close coordinator polls the receiver while continuing to paint its
    /// shutdown progress instead of freezing for the full audio deadline.
    pub fn begin_save_active_state(
        &self,
    ) -> Result<Receiver<std::result::Result<Vec<u8>, String>>> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::SaveActiveState { reply })?;
        Ok(receiver)
    }

    pub fn restore_state(&self, instance_id: &str, state: Vec<u8>) -> Result<()> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::RestoreState {
            instance_id: instance_id.into(),
            state,
            reply,
        })?;
        receive_control_response(receiver, "restore plugin state")
    }

    /// The effects after the PLAY instrument, built here and handed over
    /// whole. Each effect records its live parameters under its plugin, as
    /// the instrument voices do, so a knob set on an effect is where the
    /// player left it next time.
    pub fn set_play_chain(&self, effects: Vec<(VoiceSpec, bool)>) -> Result<()> {
        self._live_parameter_writer.handle().flush_checked()?;
        let store = LiveParameterStateStore::open(Some(&self.data_root))?;
        let mut voices = Vec::with_capacity(effects.len());
        for (spec, enabled) in effects {
            let target = self
                ._live_parameter_writer
                .handle()
                .register(LiveParameterTarget {
                    plugin_id: spec.plugin.manifest().id.clone(),
                    plugin_version: spec.plugin.manifest().version.to_string(),
                    schema: spec.plugin.parameters().clone(),
                })
                .context("registering PLAY effect live state")?;
            let audio = spec.plugin.manifest().resolved_audio_contract();
            if audio.input_channels() == 0 {
                bail!(
                    "effect {} declares no audio input; nothing would reach it",
                    spec.instance_id
                );
            }
            let mut voice = prepare_audio_voice(spec, self.sample_rate, target, &store)?;
            voice.bypassed = !enabled;
            voices.push(voice);
        }
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::SetPlayChain { voices, reply })?;
        receive_control_response(receiver, "set PLAY effects")
    }

    pub fn replace_voice(&self, spec: VoiceSpec) -> Result<()> {
        self._live_parameter_writer.handle().flush_checked()?;
        let store = LiveParameterStateStore::open(Some(&self.data_root))?;
        let target = self
            ._live_parameter_writer
            .handle()
            .register(LiveParameterTarget {
                plugin_id: spec.plugin.manifest().id.clone(),
                plugin_version: spec.plugin.manifest().version.to_string(),
                schema: spec.plugin.parameters().clone(),
            })
            .context("registering replacement plugin live state")?;
        let voice = prepare_audio_voice(spec, self.sample_rate, target, &store)?;
        self.send_command(AudioCommand::ReplaceVoice(voice))
    }

    pub fn set_rack(
        &self,
        rack: Option<RackEngine<'static>>,
        part: rackforge_core::sequencer::PartActivation,
    ) -> Result<u64> {
        let change = RackChange {
            rack: rack.map(|rack| Box::new(DesktopRack(RackStage::new(rack, self.sample_rate)))),
            part,
        };
        let confirmation =
            self.rack_handoff
                .submit(change, CONTROL_RESPONSE_TIMEOUT, |request| {
                    self.send_command(AudioCommand::SetRack(request))
                })?;
        if confirmation.reconciled {
            eprintln!(
                "LIVE_RACK_RECONCILED generation={}",
                confirmation.generation
            );
        }
        Ok(confirmation.generation)
    }

    pub fn set_master_level(&self, level: MasterLevel) -> Result<()> {
        self.send_command(AudioCommand::SetMasterLevel(level))
    }

    pub fn set_master_pan(&self, pan: MasterPan) -> Result<()> {
        self.send_command(AudioCommand::SetMasterPan(pan))
    }

    pub fn set_running(&self, running: bool) -> Result<()> {
        self.send_command(AudioCommand::SetRunning(running))
    }

    /// Tells the audio thread whether the keyboard is conducting LIVE lanes
    /// or simply playing the instrument.
    /// The velocity readings, live: a player drags a point and the next key
    /// they press is already read through it. Compiled here, off the audio
    /// thread, because resolving a port name to its identity hashes a string.
    pub fn set_velocity_curves(
        &self,
        default: VelocityCurve,
        per_name: &BTreeMap<String, VelocityCurve>,
    ) -> Result<()> {
        self.send_command(AudioCommand::SetVelocityCurves {
            default,
            per_source: compile_velocity_curves(per_name),
        })
    }

    /// The MIDI ports the player has chosen, live.
    ///
    /// Opening or closing a port is the supervisor's ordinary work -- it does
    /// it every second as hardware comes and goes -- so a change of mind on
    /// the settings page is not a reason to rebuild anything.
    pub fn set_midi_inputs(&self, names: Vec<String>) {
        self.midi_supervisor.set_selected(names);
    }

    pub fn set_conducting(&self, conducting: bool) -> Result<()> {
        self.send_command(AudioCommand::SetConducting(conducting))
    }

    pub fn emergency_stop(&self) -> Result<()> {
        self.send_command(AudioCommand::EmergencyStop)
    }

    pub fn try_controller_event(&self) -> Option<DesktopControllerEvent> {
        self.controller_receiver.try_recv().ok()
    }

    pub fn render_little(&self, screen: Screen) {
        // A controller transport may be slower than the UI. The shared
        // mailbox replaces obsolete pending screens instead of dropping the
        // newest update or blocking the caller.
        self.display_mailbox
            .publish(screen, SurfaceUpdatePriority::Interactive);
    }

    pub fn sequencer_command(
        &self,
        command: rackforge_control_api::SequencerCommand,
    ) -> Result<std::result::Result<(), String>> {
        let (reply, response) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::Sequencer { command, reply })?;
        response
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| anyhow::anyhow!("the audio thread did not answer the sequencer command"))
    }

    pub fn sequencer_capture_take(
        &self,
        lane: u8,
    ) -> Result<Vec<rackforge_control_api::CapturedNoteV1>> {
        let (reply, response) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::SequencerCaptureTake { lane, reply })?;
        response
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| anyhow::anyhow!("the audio thread did not answer the capture take"))
    }

    pub(super) fn request_sequencer_status(
        &self,
    ) -> Result<mpsc::Receiver<rackforge_control_api::SequencerStatusV1>> {
        let (reply, response) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::SequencerStatus { reply })?;
        Ok(response)
    }

    pub fn sequencer_status(&self) -> Result<rackforge_control_api::SequencerStatusV1> {
        self.request_sequencer_status()?
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| anyhow::anyhow!("the audio thread did not answer the status request"))
    }

    pub fn test_note(&self) -> Result<()> {
        self.send_command(AudioCommand::InjectMidi(MidiPacket {
            link_only: false,
            received_at: 0,
            source: VIRTUAL_MIDI_SOURCE_KEY,
            length: 3,
            data: [0x90, 60, 100],
            wide: None,
            timestamp: None,
        }))?;
        let sender = self.command_sender.clone();
        thread::Builder::new()
            .name("rackforge-audio-test-note".into())
            .spawn(move || {
                thread::sleep(Duration::from_millis(350));
                let _ = sender.try_send(AudioCommand::InjectMidi(MidiPacket {
                    link_only: false,
                    received_at: 0,
                    source: VIRTUAL_MIDI_SOURCE_KEY,
                    length: 3,
                    data: [0x80, 60, 0],
                    wide: None,
                    timestamp: None,
                }));
            })?;
        Ok(())
    }

    /// The queue notes are injected into, so a surface can reach the audio
    /// thread directly instead of waiting for a GUI frame.
    /// The cell the audio thread writes each strike into, for the interface.
    pub fn last_strike_cell(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.last_strike)
    }

    pub fn injected_midi_sender(&self) -> SyncSender<MidiPacket> {
        self.injected_midi.clone()
    }

    pub fn inject_midi_messages_from(
        &self,
        source: MidiSourceKey,
        messages: Vec<[u8; 3]>,
    ) -> Result<()> {
        self.enqueue_midi(source, messages, false)
    }

    pub fn inject_parameter_controls(
        &self,
        source: MidiSourceKey,
        messages: Vec<[u8; 3]>,
    ) -> Result<()> {
        self.enqueue_midi(source, messages, true)
    }

    fn enqueue_midi(
        &self,
        source: MidiSourceKey,
        messages: Vec<[u8; 3]>,
        link_only: bool,
    ) -> Result<()> {
        if messages.is_empty() {
            return Ok(());
        }
        // The command queue holds 64 entries and rejects what does not fit,
        // so a fast glissando on a touch surface overflowed it and the
        // rejected messages were simply lost. Losing a note-on is a missing
        // note; losing a note-off is a note that hangs until something else
        // damps it — which is what "the last notes keep ringing" was.
        for data in messages {
            self.injected_midi
                .try_send(MidiPacket {
                    link_only,
                    received_at: 0,
                    source,
                    length: 3,
                    data,
                    wide: None,
                    timestamp: None,
                })
                .map_err(|error| {
                    anyhow::anyhow!("MIDI queue rejected an injected note: {error}")
                })?;
        }
        Ok(())
    }

    pub fn take_error(&self) -> Option<String> {
        self.errors.lock().ok()?.take()
    }

    fn send_command(&self, command: AudioCommand) -> Result<()> {
        match self.command_sender.try_send(command) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(_)) => Err(anyhow::anyhow!(
                "audio command queue rejected command: queue full"
            )),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                // A closed channel is proof the engine died without reporting
                // (the silent ASIO stall): raise the flag the recovery loop
                // already watches, so the restart begins on the next frame
                // instead of waiting out the watchdog, and tell the caller
                // something a person can act on.
                if let Ok(mut slot) = self.errors.lock()
                    && slot.is_none()
                {
                    *slot = Some("the audio engine stopped responding".into());
                }
                Err(anyhow::anyhow!(
                    "the audio engine stopped and is being restarted — try again in a moment"
                ))
            }
        }
    }
}

enum AudioCommand {
    SelectPlugin(String),
    SetRack(rack_handoff::Request),
    SaveActiveState {
        reply: SyncSender<std::result::Result<Vec<u8>, String>>,
    },
    RestoreState {
        instance_id: String,
        state: Vec<u8>,
        reply: SyncSender<std::result::Result<(), String>>,
    },
    SelectSound {
        instance_id: String,
        sound_id: String,
    },
    ActivateSurface {
        instance_id: String,
        request: SurfaceActivationRequest,
        reply: SyncSender<Result<SurfaceActivationResponse, String>>,
    },
    PreviewProgram {
        instance_id: String,
        prepared: PreparedProgram,
        reset: bool,
        reply: SyncSender<Result<(), String>>,
    },
    StageProgram {
        pending: program_swap::Pending<AudioVoice>,
        reply: SyncSender<Result<(), String>>,
    },
    RestoreProgram {
        instance_id: String,
        sound_id: Option<String>,
        reply: SyncSender<Result<(), String>>,
    },
    PluginParameters {
        instance_id: String,
        reply: SyncSender<Result<rackforge_core::panel::ParameterSnapshot, String>>,
    },
    ApplyPositionBank {
        instance_id: String,
        edits: Vec<(u32, f64)>,
        reply: SyncSender<Result<Vec<(u32, f64)>, String>>,
    },
    SetPluginParameter {
        instance_id: String,
        parameter_index: u32,
        value: f64,
        reply: SyncSender<Result<f64, String>>,
    },
    /// The links and the Fn buttons that choose between their layers.
    ReplaceParameterLinks {
        table: rackforge_core::parameter_link::ParameterLinkTable,
        rack_links: Vec<CompiledParameterLink>,
        reply: SyncSender<Result<(), String>>,
    },
    InjectMidi(MidiPacket),
    SetVelocityCurves {
        default: VelocityCurve,
        per_source: Vec<(MidiSourceKey, VelocityCurve)>,
    },
    Sequencer {
        command: rackforge_control_api::SequencerCommand,
        reply: SyncSender<std::result::Result<(), String>>,
    },
    SequencerStatus {
        reply: SyncSender<rackforge_control_api::SequencerStatusV1>,
    },
    SequencerCaptureTake {
        lane: u8,
        reply: SyncSender<Vec<rackforge_control_api::CapturedNoteV1>>,
    },
    SetMasterEffects(rackforge_dsp::effects::PreparedEffects),
    SetMasterLevel(MasterLevel),
    SetMasterPan(MasterPan),
    SetRunning(bool),
    SetConducting(bool),
    EmergencyStop,
    ReplaceVoice(AudioVoice),
    /// The effects after the PLAY instrument, replaced whole; built and
    /// warmed on the caller's thread, bypass flags set.
    SetPlayChain {
        voices: Vec<AudioVoice>,
        reply: SyncSender<std::result::Result<(), String>>,
    },
}

fn receive_control_response<T>(receiver: Receiver<Result<T, String>>, action: &str) -> Result<T> {
    match receiver.recv_timeout(CONTROL_RESPONSE_TIMEOUT) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => bail!("audio engine could not {action}: {error}"),
        Err(RecvTimeoutError::Timeout) => {
            bail!("audio engine did not {action} within the control deadline")
        }
        Err(RecvTimeoutError::Disconnected) => {
            bail!("audio engine disconnected while trying to {action}")
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DesktopControllerEvent {
    Connected,
    Disconnected,
    Surface {
        input: SurfaceInput,
        phase: InputPhase,
    },
    RackForgeParameter(RackForgeParameterInput),
    SemanticControl(SemanticControlInput),
    MidiObserved {
        source: MidiSourceKey,
        length: u8,
        data: [u8; 3],
        observed_at: Instant,
    },
    /// A byte port opened: its device is asked which model it is.
    MidiInputConnected {
        name: String,
    },
    MidiInputLost {
        name: String,
    },
    /// A device's answer to the Identity Request.
    IdentityReply {
        source: MidiSourceKey,
        reply: Vec<u8>,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct MidiPacket {
    pub(crate) link_only: bool,
    pub(crate) source: MidiSourceKey,
    pub(crate) length: u8,
    pub(crate) data: [u8; 3],
    /// The value at MIDI 2.0 width, from a transport that has one.
    pub(crate) wide: Option<u32>,
    /// When the message happened, on the performance counter, from a
    /// transport that stamps its messages. `None` lands at the block's
    /// first sample, as every message did before.
    pub(crate) timestamp: Option<u64>,
    /// When this host received it, on the performance counter; 0 for a
    /// message that did not come from an input port. Measured only, never
    /// used to place the message: the render reads it to tell how long the
    /// message waited in the queue before a block took it.
    pub(crate) received_at: u64,
}

impl MidiPacket {
    fn ingress_at(self, frame: u32) -> IngressMidiEvent {
        IngressMidiEvent {
            source: self.source,
            packet: RoutedMidiPacket {
                frame,
                length: self.length,
                data: self.data,
                wide: self.wide,
            },
        }
    }
}

/// The performance counter, in the ticks the MIDI service stamps with.
#[cfg(windows)]
pub(crate) fn performance_counter() -> u64 {
    let mut ticks = 0i64;
    // SAFETY: a valid out-pointer; the call cannot fail on Windows XP and later.
    let _ = unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&mut ticks) };
    ticks.max(0) as u64
}

#[cfg(windows)]
fn performance_frequency() -> u64 {
    let mut frequency = 0i64;
    // SAFETY: as above.
    let _ =
        unsafe { windows::Win32::System::Performance::QueryPerformanceFrequency(&mut frequency) };
    frequency.max(1) as u64
}

/// The monotonic clock in nanoseconds since the first reading: Linux has no
/// performance counter to share with a MIDI service, and nothing here needs
/// one -- only a steady clock both the MIDI threads and the render read.
#[cfg(not(windows))]
pub(crate) fn performance_counter() -> u64 {
    static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[cfg(not(windows))]
fn performance_frequency() -> u64 {
    1_000_000_000
}

/// Where in the block a message stamped `timestamp` belongs.
///
/// The messages this render dequeues arrived between the previous callback
/// and this one, so a timestamp inside that interval maps to the sample at
/// the same fraction of the block: every message plays exactly one block
/// after it happened, and the spacing between messages is kept to the
/// sample. A message stamped before the interval is late and plays at the
/// first sample; one stamped after it (or one without a timestamp) plays at
/// the last, or the first, respectively.
fn block_frame(
    timestamp: Option<u64>,
    block_start: u64,
    block_now: u64,
    frequency: u64,
    sample_rate: u32,
    frames: usize,
) -> u32 {
    let last = frames.saturating_sub(1) as u32;
    let Some(timestamp) = timestamp else {
        return 0;
    };
    if block_start == 0 || timestamp <= block_start {
        return 0;
    }
    if timestamp >= block_now {
        return last;
    }
    let elapsed = u128::from(timestamp - block_start);
    let frame = elapsed * u128::from(sample_rate) / u128::from(frequency.max(1));
    (frame.min(u128::from(last))) as u32
}

struct AudioVoice {
    instance_id: String,
    small_readback: crate::small_readback::ParameterReadback,
    play_output_trim: PlayOutputTrim,
    parameters: ParameterSchema,
    input_channels: usize,
    output_channels: usize,
    instance: SendablePluginInstance,
    /// Host-owned unit instances for `parallel_render_v1` plugins, so the
    /// desktop's PLAY path schedules units across the shared worker pool.
    parallel: Option<SendableParallelUnits>,
    live_parameter_target: usize,
    input: Vec<f32>,
    output: Vec<f32>,
    events: Vec<rackforge_core::midi2::Midi2Event>,
    /// The same events as bytes, for `parallel_render_v1`, whose block
    /// entry takes MIDI 1.0 events.
    parameter_events: Vec<ParameterEventV1>,
    process_faulted: bool,
    /// A chain effect the player switched off: the signal passes it by.
    bypassed: bool,
}

impl AudioVoice {
    // Validate the complete operation before changing the selector. The UI
    // supplies the storage and receives the same buffer with canonical values.
    fn apply_position_bank(&mut self, edits: &mut [(u32, f64)]) -> Result<(), String> {
        if !(2..=17).contains(&edits.len())
            || edits.iter().enumerate().any(|(i, &(index, value))| {
                edits[..i].iter().any(|&(previous, _)| previous == index)
                    || !self.parameters.parameters.iter().any(|parameter| {
                        parameter.index == index
                            && !parameter.flags.read_only
                            && matches!(
                                parameter.kind,
                                ParameterKind::Enum { .. } | ParameterKind::Integer { .. }
                            )
                            && parameter_value_is_valid(&parameter.kind, value)
                    })
            })
        {
            return Err("Invalid controller position bank".into());
        }
        self.mirror_control(|instance| {
            for &(index, value) in edits.iter() {
                instance.set_parameter(index, value)?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .map_err(|e| e.to_string())?;
        for (index, value) in edits {
            *value = self
                .instance
                .0
                .get_parameter(*index)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Applies one control-plane operation to the coordinator and mirrors
    /// the identical canonical input to every unit instance.
    fn mirror_control<E>(
        &mut self,
        mut operation: impl FnMut(&mut PluginInstance<'static>) -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        operation(&mut self.instance.0)?;
        if let Some(parallel) = self.parallel.as_mut() {
            parallel.0.mirror(operation)?;
        }
        Ok(())
    }
}

/// One PLAY voice as the shared scheduler sees it.
//
// SAFETY: the same argument as the embedded host — instances reach pool
// workers only under the pool's epoch protocol, and unit jobs point at
// per-unit boxed cells holding isolated portable instances.
unsafe impl ScheduledSlot for AudioVoice {
    fn max_units(&self) -> u32 {
        self.parallel
            .as_ref()
            .map_or(0, |parallel| parallel.0.max_units())
    }

    fn run_single(&mut self, frames: u32, channels: u32) -> bool {
        let samples = frames as usize * channels as usize;
        self.output[..samples].fill(0.0);
        if self.process_faulted {
            return true;
        }
        let input_samples = frames as usize * self.input_channels;
        self.instance
            .0
            .process_wide(
                &self.input[..input_samples],
                &mut self.output[..samples],
                frames,
                self.input_channels as u32,
                channels,
                &self.events,
                &self.parameter_events,
            )
            .is_ok()
    }

    fn run_begin(&mut self, frames: u32, channels: u32) -> Option<u32> {
        let samples = frames as usize * channels as usize;
        self.output[..samples].fill(0.0);
        if self.process_faulted {
            return Some(0);
        }
        let input_samples = frames as usize * self.input_channels;
        let parallel = self.parallel.as_mut()?;
        parallel
            .0
            .begin(
                &mut self.instance.0,
                &self.input[..input_samples],
                frames,
                &self.events,
                &self.parameter_events,
            )
            .ok()
    }

    fn unit_job(&mut self, unit: u32, frames: u32, channels: u32) -> UnitJob {
        let input_samples = frames as usize * self.input_channels;
        let parallel = self
            .parallel
            .as_mut()
            .expect("unit job requested for a classic desktop voice");
        // The borrow checker cannot see the field split through the Option;
        // the input slice is reborrowed from a raw pointer instead.
        let input_ptr = self.input.as_ptr();
        // SAFETY: `input` and `parallel` are disjoint fields, and the slice
        // outlives the block by the pool's contract.
        let input = unsafe { std::slice::from_raw_parts(input_ptr, input_samples) };
        parallel.0.unit_job(unit, input, frames, channels)
    }

    fn run_end(&mut self, frames: u32, channels: u32, completed: u32) -> bool {
        if self.process_faulted {
            return true;
        }
        let samples = frames as usize * channels as usize;
        let Some(parallel) = self.parallel.as_mut() else {
            return false;
        };
        parallel
            .0
            .finish(
                &mut self.instance.0,
                &mut self.output[..samples],
                frames,
                channels,
                completed,
            )
            .is_ok()
    }

    fn quarantine(&mut self) {
        self.output.fill(0.0);
        self.process_faulted = true;
    }
}

struct SendablePluginInstance(PluginInstance<'static>);

// SAFETY: the instance is moved once into CPAL's output callback, and every
// subsequent plugin ABI call happens serially on that callback. RackForge does
// not share the handle with the UI instance or access it after the move.
unsafe impl Send for SendablePluginInstance {}

struct SendableParallelUnits(ParallelUnits<'static>);

// SAFETY: unit instances are portable wasm-v1 sandboxes created next to the
// coordinator; ownership moves once into the audio callback and each unit is
// entered by at most one pool worker per block under the epoch protocol.
unsafe impl Send for SendableParallelUnits {}

struct MasterGain {
    current: f32,
    target: f32,
    step: f32,
    remaining: u32,
}

impl MasterGain {
    fn new(level: MasterLevel) -> Self {
        let gain = level.amplitude();
        Self {
            current: gain,
            target: gain,
            step: 0.0,
            remaining: 0,
        }
    }

    fn set_level(&mut self, level: MasterLevel) {
        self.target = level.amplitude();
        self.remaining = MASTER_SMOOTHING_FRAMES;
        self.step = (self.target - self.current) / self.remaining as f32;
    }

    fn next(&mut self) -> f32 {
        if self.remaining > 0 {
            self.current += self.step;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            }
        }
        self.current
    }
}

struct MasterBalance {
    current_left: f32,
    current_right: f32,
    target_left: f32,
    target_right: f32,
    step_left: f32,
    step_right: f32,
    remaining: u32,
}

impl MasterBalance {
    fn new(pan: MasterPan) -> Self {
        let (left, right) = pan.balance();
        Self {
            current_left: left,
            current_right: right,
            target_left: left,
            target_right: right,
            step_left: 0.0,
            step_right: 0.0,
            remaining: 0,
        }
    }

    fn set_pan(&mut self, pan: MasterPan) {
        (self.target_left, self.target_right) = pan.balance();
        self.remaining = MASTER_SMOOTHING_FRAMES;
        self.step_left = (self.target_left - self.current_left) / self.remaining as f32;
        self.step_right = (self.target_right - self.current_right) / self.remaining as f32;
    }

    fn next(&mut self) -> (f32, f32) {
        if self.remaining > 0 {
            self.current_left += self.step_left;
            self.current_right += self.step_right;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current_left = self.target_left;
                self.current_right = self.target_right;
            }
        }
        (self.current_left, self.current_right)
    }
}

struct AudioProcessor {
    rack_handoff: RackHandoff,
    pending_program: Option<program_swap::Pending<AudioVoice>>,
    voices: Vec<AudioVoice>,
    active_voice: usize,
    /// The effects after the active instrument, in order.
    chain: Vec<AudioVoice>,
    /// The block on its way down the chain: each stage reads it and leaves
    /// its own in its place.
    chain_scratch: Vec<f32>,
    midi_receiver: Receiver<MidiPacket>,
    command_receiver: Receiver<AudioCommand>,
    /// The block's events in the host's vocabulary, width and all.
    events: Vec<rackforge_core::midi2::Midi2Event>,
    /// The sequencer's output for the block, before it is lifted.
    sequencer_scratch: Vec<MidiEventV1>,
    parameter_events: Vec<ParameterEventV1>,
    parameter_links: Vec<CompiledParameterLink>,
    /// Which controllers' Fn layers are open, beside the links they choose
    /// between: a layer change recompiles nothing.
    control_layers: rackforge_core::parameter_link::ControlLayers,
    /// Controllers' transport and lane buttons, on their ports: the host
    /// acts on them, and no instrument hears them.
    host_buttons: Vec<(MidiSourceKey, rackforge_session_api::HostActionBinding)>,
    /// Controllers' controls that never play, on their ports: the links read
    /// them, and no instrument or sequencer hears them.
    held_controls: Vec<(MidiSourceKey, rackforge_session_api::HeldControl)>,
    /// The reading for a device with none of its own.
    velocity_curve: VelocityCurve,
    /// And the readings that belong to a particular keybed. A handful of
    /// ports at most, so a scan beats a hash and allocates nothing.
    velocity_curves: Vec<(MidiSourceKey, VelocityCurve)>,
    /// The last strike, for the interface: strike number, what arrived, and
    /// what the reading made of it, packed into one word.
    last_strike: Arc<AtomicU64>,
    strike_count: u64,
    output: Vec<f32>,
    plugin_input: Vec<f32>,
    capture: Option<Arc<CaptureRing>>,
    capture_channels: usize,
    device_channels: usize,
    output_gain: f32,
    output_meter: Arc<OutputMeter>,
    master_effects: master_effects::Insert,
    master_gain: MasterGain,
    master_balance: MasterBalance,
    stopped: bool,
    /// True while LIVE is the surface on stage. Key-follow lanes listen only
    /// then: off the stage the same keyboard is an instrument being played.
    conducting: bool,
    retired_voice_sender: SyncSender<RetiredAudio>,
    deferred_retire: Vec<AudioVoice>,
    live_parameter_writer: LiveParameterWriterHandle,
    sample_rate: u32,
    render_pool: RenderPool,
    render_telemetry: Arc<RenderTelemetry>,
    /// The callback's own counters, shared with the stream: the render
    /// records here how long MIDI waited in the queue.
    audio_telemetry: Arc<AudioTelemetry>,
    /// The flight recorder: the render stamps MIDI into it, the output
    /// write fills it.
    recorder: Arc<OutputRecorder>,
    /// The host sequencer: transport and lanes, advanced once per block so
    /// pattern MIDI joins `events` sample-accurately before instances run.
    sequencer: rackforge_core::SequencerEngine,
    /// Realtime clock bytes leave the audio thread through here; a
    /// dedicated thread owns the MIDI output ports and writes them.
    clock_sender: SyncSender<u8>,
    clock_scratch: Vec<MidiEventV1>,
    /// Ticks per second of the performance counter.
    clock_frequency: u64,
    /// The counter at the start of the previous render: the messages this
    /// render dequeues happened after it.
    previous_block_clock: u64,
    /// The LIVE Rack, while one is on stage. It plays in place of the active
    /// voice and its chain, which stay built for PLAY.
    rack: Option<Box<DesktopRack>>,
    /// The block's hardware input, for Slots cabled to it.
    rack_capture: Vec<f32>,
    rack_capture_inputs: Vec<u32>,
}

/// A LIVE Rack on the Desktop's audio thread.
pub struct DesktopRack(pub RackStage<'static>);

struct RetiredRack(Box<Layer<'static>>);
// SAFETY: as for DesktopRack below. The render pool has completed its
// epoch and exclusively transfers the whole layer to the reclaimer.
unsafe impl Send for RetiredRack {}

#[allow(
    clippy::large_enum_variant,
    reason = "The bounded channel reserves space up front. Boxing a retiring voice would allocate in the audio callback."
)]
enum RetiredAudio {
    Voice(AudioVoice),
    Rack(RetiredRack),
}

// SAFETY: the Rack's instances are made on the application thread and then
// owned by the audio thread alone, as every PLAY voice already is; the render
// pool enters a Slot only under its epoch protocol, and a Rack leaves the
// audio thread only whole, to be dropped where it was made.
unsafe impl Send for DesktopRack {}

/// Where the sequencer's own events come from, for a Rack's Slots: no port,
/// so no parameter link or source filter takes them for its own.
const SEQUENCER_SOURCE: MidiSourceKey = MidiSourceKey::new(u32::MAX);

impl AudioProcessor {
    /// This keybed's reading, or the one every other device gets.
    fn reading_for(&self, source: MidiSourceKey) -> &VelocityCurve {
        self.velocity_curves
            .iter()
            .find(|(key, _)| *key == source)
            .map_or(&self.velocity_curve, |(_, curve)| curve)
    }

    fn render(&mut self, frames: usize) -> Result<&[f32]> {
        if frames == 0 || frames > MAX_AUDIO_FRAMES {
            bail!("Windows requested an unsupported audio block of {frames} frames");
        }
        self.events.clear();
        self.parameter_events.clear();
        self.apply_commands()?;
        let block_now = performance_counter();
        let block_start = std::mem::replace(&mut self.previous_block_clock, block_now);
        // With a Rack on stage the events go to its Slots, not `events`, so
        // the block's share of the queue is counted apart; the rest waits
        // for the next block either way.
        let mut rack_taken = 0;
        while (if self.rack.is_some() {
            rack_taken
        } else {
            self.events.len()
        }) < MAX_MIDI_EVENTS_PER_BLOCK
        {
            let Ok(packet) = self.midi_receiver.try_recv() else {
                break;
            };
            if packet.received_at != 0 && block_now > packet.received_at {
                let waited = u128::from(block_now - packet.received_at) * 1_000_000
                    / u128::from(self.clock_frequency.max(1));
                let period = frames as u64 * 1_000_000 / u64::from(self.sample_rate.max(1));
                self.audio_telemetry
                    .record_midi_queue_delay(waited.min(u128::from(u64::MAX)) as u64, period);
            }
            let frame = block_frame(
                packet.timestamp,
                block_start,
                block_now,
                self.clock_frequency,
                self.sample_rate,
                frames,
            );
            // The reading, here and nowhere else: this is the one point
            // every incoming message passes through -- a hardware port and a
            // controller bridged through its package share this queue -- so
            // parameter links, the sequencer's conducting input and the
            // instruments all see the velocity the player meant.
            let raw_velocity = packet.data[2];
            let source = packet.source;
            let packet = read_velocity(packet, self.reading_for(source));
            // And what arrived, for the interface to draw: the velocity BEFORE
            // the reading, because the square shows where the keyboard landed
            // and where the curve took it. One relaxed store per strike on the
            // audio thread, one relaxed load per poll off it.
            if packet.length >= 3 && packet.data[0] & 0xf0 == 0x90 && packet.data[2] > 0 {
                self.strike_count = (self.strike_count.wrapping_add(1)) & 0xffff;
                let arrived = u64::from(raw_velocity);
                self.last_strike.store(
                    (self.strike_count << 48)
                        | (arrived << 40)
                        | (u64::from(packet.data[2]) << 32)
                        | u64::from(source.get()),
                    Ordering::Relaxed,
                );
            }
            let ingress = packet.ingress_at(frame);
            let link_only = packet.link_only;
            if !link_only {
                self.recorder.record_event(
                    self.recorder.frames_written() + u64::from(frame),
                    packet.length,
                    packet.data,
                );
            }
            let active_voice = self.active_voice;
            let mut consume = false;
            // A controller's Fn button opens its Fn layer, and does nothing
            // else.
            if self
                .control_layers
                .observe(ingress, std::time::Instant::now())
            {
                if self.rack.is_some() {
                    rack_taken += 1;
                }
                continue;
            }
            // A controller's transport or lane button: the host acts on it
            // (read where the port is captured), and no instrument plays it.
            if rackforge_core::parameter_link::ParameterLinkTable::is_host_button(
                &self.host_buttons,
                ingress,
            ) {
                if self.rack.is_some() {
                    rack_taken += 1;
                }
                continue;
            }
            // A control its controller keeps from the instruments: the links
            // read it, and nothing plays or records it.
            let held = link_only
                || rackforge_core::parameter_link::ParameterLinkTable::holds_back(
                    &self.held_controls,
                    ingress,
                );
            if let Some(rack) = self.rack.as_mut() {
                // The Rack's Slots take it through their own stages, and the
                // links to their parameters; conducting still comes first.
                rack_taken += 1;
                if held {
                    rack.0.release_previous(ingress);
                    rack.0
                        .engine_mut()
                        .route_held(ingress, &mut self.control_layers);
                    continue;
                }
                let conducted = self.conducting
                    && feed_sequencer_input(&mut self.sequencer, packet.data, packet.length);
                if conducted {
                    rack.0.release_previous(ingress);
                } else {
                    rack.0.route(ingress, &mut self.control_layers);
                }
                continue;
            }
            {
                let Self {
                    parameter_links,
                    voices,
                    parameter_events,
                    live_parameter_writer,
                    control_layers,
                    ..
                } = &mut *self;
                let voice = &mut voices[active_voice];
                let layer = control_layers.layer_for(ingress, parameter_links, |link| {
                    link.link.instance_id == voice.instance_id
                });
                for link in parameter_links
                    .iter_mut()
                    .filter(|link| link.link.instance_id == voice.instance_id)
                {
                    if link.layer() != layer {
                        link.release_inactive_pickup(ingress);
                        continue;
                    }
                    // Where the parameter stands, asked only when a control
                    // is first touched and the link does not know yet.
                    let Some(mapped) =
                        link.apply(ingress, |index| voice.instance.0.get_parameter(index).ok())
                    else {
                        continue;
                    };
                    consume |= mapped.pass_through
                        == rackforge_midi_api::ParameterLinkPassThrough::Consume;
                    if parameter_events.len() < MAX_MIDI_EVENTS_PER_BLOCK {
                        parameter_events.push(mapped.event);
                        live_parameter_writer.try_record(
                            voice.live_parameter_target,
                            mapped.event.parameter_index,
                            mapped.event.value,
                        );
                    }
                }
            }
            if !consume && !held {
                let conducted = self.conducting
                    && feed_sequencer_input(&mut self.sequencer, packet.data, packet.length);
                if !conducted {
                    push_midi_event(&mut self.events, &ingress.packet);
                }
            }
        }
        // The sequencer advances whether or not anything is listening: the
        // transport is the machine's clock, not the instrument's. Its output
        // is appended after live input and the whole block is re-sorted by
        // frame inside render_block, offs before ons preserved.
        {
            let mut sequenced_params = std::mem::take(&mut self.parameter_events);
            let mut clock = std::mem::take(&mut self.clock_scratch);
            clock.clear();
            self.sequencer_scratch.clear();
            self.sequencer.render_block(
                frames as u32,
                &mut self.sequencer_scratch,
                &mut sequenced_params,
                &mut clock,
            );
            for event in &self.sequencer_scratch {
                if let Some(rack) = self.rack.as_mut() {
                    // The Part's patterns play the Rack as the keyboard does.
                    rack.0.route(
                        IngressMidiEvent {
                            source: SEQUENCER_SOURCE,
                            packet: RoutedMidiPacket {
                                frame: event.frame,
                                length: event.length,
                                data: event.data,
                                wide: None,
                            },
                        },
                        &mut self.control_layers,
                    );
                    continue;
                }
                if self.events.len() < self.events.capacity() {
                    self.events
                        .push(rackforge_core::midi2::Midi2Event::from_packet(
                            &RoutedMidiPacket {
                                frame: event.frame,
                                length: event.length,
                                data: event.data,
                                wide: None,
                            },
                        ));
                }
            }
            // Live input placed by timestamp and the sequencer's output are
            // one stream once sorted; stable, so offs stay before ons on a
            // tie as the sequencer emitted them.
            self.events.sort_by_key(|event| event.frame);
            // Sub-block clock timing is bounded by the buffer size; the
            // writer thread sends the bytes the moment they arrive. A full
            // queue drops pulses rather than stalling the callback — a
            // slave that missed one pulse free-wheels past it.
            for event in &clock {
                let _ = self.clock_sender.try_send(event.data[0]);
            }
            self.clock_scratch = clock;
            self.parameter_events = sequenced_params;
        }
        let samples = frames * PLUGIN_OUTPUT_CHANNELS;
        self.output[..samples].fill(0.0);
        if self.stopped {
            self.discard_capture(frames);
            return Ok(&self.output[..samples]);
        }
        if self.rack.is_some() {
            self.render_rack(frames)?;
            return Ok(&self.output[..samples]);
        }
        let input_channels = self.voices[self.active_voice].input_channels;
        let output_channels = self.voices[self.active_voice].output_channels;
        self.prepare_plugin_input(frames, input_channels);
        let deadline_ns = frames as u64 * 1_000_000_000 / u64::from(self.sample_rate.max(1));
        let voice = &mut self.voices[self.active_voice];
        voice.input[..frames * input_channels]
            .copy_from_slice(&self.plugin_input[..frames * input_channels]);
        voice.events.clear();
        voice.events.extend_from_slice(&self.events);
        voice.parameter_events.clear();
        voice
            .parameter_events
            .extend_from_slice(&self.parameter_events);
        let was_faulted = voice.process_faulted;
        let render_started = Instant::now();
        let scheduled = self.render_pool.process(
            std::slice::from_mut(voice),
            frames as u32,
            output_channels as u32,
            deadline_ns,
        );
        if !scheduled {
            process_slots_sequential(
                std::slice::from_mut(voice),
                frames as u32,
                output_channels as u32,
                &self.render_telemetry,
            );
            self.render_telemetry.record_block(
                render_started.elapsed().as_nanos() as u64,
                deadline_ns,
                None,
            );
        }
        if !voice.process_faulted {
            voice
                .small_readback
                .publish_requested(|index| voice.instance.0.get_parameter(index).ok());
        }
        if voice.process_faulted && !was_faulted {
            eprintln!(
                "PLUGIN_PROCESS_QUARANTINED context=desktop:{} action=silence",
                voice.instance_id
            );
        }
        // Down the chain: every enabled effect in turn, each fed the last
        // one's block. A stage that faults is passed by, not silenced: the
        // instrument keeps sounding through the rest.
        let mut stage_channels = output_channels;
        self.chain_scratch[..frames * output_channels]
            .copy_from_slice(&voice.output[..frames * output_channels]);
        for stage in self.chain.iter_mut() {
            if stage.bypassed || stage.process_faulted {
                continue;
            }
            lay_chain_input(
                &self.chain_scratch,
                stage_channels,
                &mut stage.input,
                stage.input_channels,
                frames,
            );
            stage.events.clear();
            stage.parameter_events.clear();
            let stage_output_channels = stage.output_channels as u32;
            process_slots_sequential(
                std::slice::from_mut(stage),
                frames as u32,
                stage_output_channels,
                &self.render_telemetry,
            );
            if stage.process_faulted {
                eprintln!(
                    "PLUGIN_PROCESS_QUARANTINED context=desktop-chain:{} action=bypass",
                    stage.instance_id
                );
                continue;
            }
            stage_channels = stage.output_channels;
            self.chain_scratch[..frames * stage_channels]
                .copy_from_slice(&stage.output[..frames * stage_channels]);
        }
        let plugin_output = &self.chain_scratch[..frames * stage_channels];
        let output_channels = stage_channels;
        let output = &mut self.output[..samples];
        for frame in 0..frames {
            output[frame * 2] = plugin_output[frame * output_channels];
            output[frame * 2 + 1] = if output_channels > 1 {
                plugin_output[frame * output_channels + 1]
            } else {
                plugin_output[frame * output_channels]
            };
        }
        voice.play_output_trim.apply(output);
        self.master_effects.process(output);
        for frame in output.as_chunks_mut::<PLUGIN_OUTPUT_CHANNELS>().0 {
            let gain = self.master_gain.next();
            let (left, right) = self.master_balance.next();
            frame[0] *= gain * left;
            frame[1] *= gain * right;
        }
        Ok(output)
    }

    /// One block of the LIVE Rack, into `output` with the master applied.
    /// A Rack that cannot render is silenced and the stream carries on: an
    /// error here would stop the audio for every other surface too.
    fn render_rack(&mut self, frames: usize) -> Result<()> {
        let samples = frames * PLUGIN_OUTPUT_CHANNELS;
        // The block's capture, whether or not a Slot reads it: the ring is
        // drained every block, as the PLAY voice drains it.
        let captured = match &self.capture {
            Some(capture) if self.capture_channels > 0 => {
                for sample in &mut self.rack_capture[..frames * self.capture_channels] {
                    *sample = capture.pop();
                }
                true
            }
            _ => false,
        };
        let deadline_ns = frames as u64 * 1_000_000_000 / u64::from(self.sample_rate.max(1));
        let Self {
            rack,
            render_pool,
            render_telemetry,
            rack_capture,
            rack_capture_inputs,
            capture_channels,
            output,
            ..
        } = self;
        let rack = rack
            .as_mut()
            .expect("render_rack is called with a Rack on stage");
        let capture = captured.then_some(RackCapture {
            samples: &rack_capture[..frames * *capture_channels],
            channels: *capture_channels,
            inputs: rack_capture_inputs,
        });
        if let Err(error) = rack.0.render(
            render_pool,
            render_telemetry,
            frames as u32,
            deadline_ns,
            capture,
            &mut output[..samples],
        ) {
            output[..samples].fill(0.0);
            eprintln!("LIVE_RACK_RENDER_FAILED action=silence error={error:#}");
        }
        self.master_effects.process(&mut self.output[..samples]);
        for frame in self.output[..samples]
            .as_chunks_mut::<PLUGIN_OUTPUT_CHANNELS>()
            .0
        {
            let gain = self.master_gain.next();
            let (left, right) = self.master_balance.next();
            frame[0] *= gain * left;
            frame[1] *= gain * right;
        }
        Ok(())
    }

    fn discard_capture(&self, frames: usize) {
        let Some(capture) = &self.capture else { return };
        for _ in 0..frames.saturating_mul(self.capture_channels) {
            let _ = capture.pop();
        }
    }

    fn prepare_plugin_input(&mut self, frames: usize, plugin_channels: usize) {
        if plugin_channels == 0 {
            self.discard_capture(frames);
            return;
        }
        let destination = &mut self.plugin_input[..frames * plugin_channels];
        destination.fill(0.0);
        let Some(capture) = &self.capture else { return };
        for frame in 0..frames {
            let mut captured = [0.0_f32; MAX_STANDALONE_INPUT_CHANNELS];
            for channel in 0..self.capture_channels {
                let sample = capture.pop();
                if channel < captured.len() {
                    captured[channel] = sample;
                }
            }
            for channel in 0..plugin_channels {
                destination[frame * plugin_channels + channel] = if self.capture_channels == 1 {
                    captured[0]
                } else if plugin_channels == 1 {
                    (captured[0] + captured[1]) * 0.5
                } else {
                    captured.get(channel).copied().unwrap_or(0.0)
                };
            }
        }
    }

    fn apply_commands(&mut self) -> Result<()> {
        self.flush_retired_voices();
        self.resolve_program();
        // Keep the command order while the control thread commits. Rendering
        // and MIDI processing continue on the current voice.
        if self.pending_program.is_some() {
            return Ok(());
        }
        while let Ok(command) = self.command_receiver.try_recv() {
            match command {
                AudioCommand::SetRack(request) => {
                    self.rack_handoff.process(request, |change| {
                        if let (Some(previous), Some(incoming)) = (&mut self.rack, &mut change.rack)
                        {
                            incoming.0.inherit(&mut previous.0);
                        }
                        std::mem::swap(&mut self.rack, &mut change.rack);
                        change.part.arm(&mut self.sequencer);
                    });
                }
                AudioCommand::SelectPlugin(instance_id) => {
                    let index = self
                        .voices
                        .iter()
                        .position(|voice| voice.instance_id == instance_id)
                        .with_context(|| format!("unknown audio plugin instance {instance_id}"))?;
                    if index != self.active_voice {
                        self.voices[self.active_voice]
                            .mirror_control(|instance| instance.reset())?;
                        self.active_voice = index;
                    }
                }
                AudioCommand::SaveActiveState { reply } => {
                    let result = self.voices[self.active_voice]
                        .instance
                        .0
                        .save_state()
                        .map_err(|error| error.to_string());
                    let _ = reply.try_send(result);
                }
                AudioCommand::RestoreState {
                    instance_id,
                    state,
                    reply,
                } => {
                    let result = (|| -> std::result::Result<(), String> {
                        let index = self
                            .voices
                            .iter()
                            .position(|voice| voice.instance_id == instance_id)
                            .ok_or_else(|| {
                                format!("unknown audio plugin instance {instance_id}")
                            })?;
                        self.voices[index]
                            .mirror_control(|instance| instance.load_state(&state))
                            .map_err(|error| error.to_string())?;
                        self.voices[index].process_faulted = false;
                        self.live_parameter_writer
                            .clear(self.voices[index].live_parameter_target);
                        if index != self.active_voice {
                            self.voices[self.active_voice]
                                .mirror_control(|instance| instance.reset())
                                .map_err(|error| error.to_string())?;
                            self.active_voice = index;
                        }
                        Ok(())
                    })();
                    let _ = reply.try_send(result);
                }
                AudioCommand::SelectSound {
                    instance_id,
                    sound_id,
                } => {
                    // An effect of the PLAY chain takes its program where it
                    // stands: it is not an instrument, so the stage does not
                    // move to it and nothing is reset around it.
                    if let Some(effect) = self
                        .chain
                        .iter_mut()
                        .find(|voice| voice.instance_id == instance_id)
                    {
                        effect.mirror_control(|instance| instance.load_preset(&sound_id))?;
                        effect.process_faulted = false;
                        let target = effect.live_parameter_target;
                        self.live_parameter_writer.clear(target);
                    } else {
                        let index = self
                            .voices
                            .iter()
                            .position(|voice| voice.instance_id == instance_id)
                            .with_context(|| {
                                format!("unknown audio plugin instance {instance_id}")
                            })?;
                        self.voices[index]
                            .mirror_control(|instance| instance.load_preset(&sound_id))?;
                        self.voices[index].process_faulted = false;
                        self.live_parameter_writer
                            .clear(self.voices[index].live_parameter_target);
                        if index != self.active_voice {
                            self.voices[self.active_voice]
                                .mirror_control(|instance| instance.reset())?;
                            self.active_voice = index;
                        }
                    }
                }
                AudioCommand::ActivateSurface {
                    instance_id,
                    request,
                    reply,
                } => {
                    let result = self
                        .voices
                        .iter_mut()
                        .find(|voice| voice.instance_id == instance_id)
                        .ok_or_else(|| format!("unknown audio plugin instance {instance_id}"))
                        .and_then(|voice| {
                            voice
                                .instance
                                .0
                                .activate_surface(&request)
                                .map_err(|error| error.to_string())
                        });
                    let _ = reply.try_send(result);
                }
                AudioCommand::PreviewProgram {
                    instance_id,
                    prepared,
                    reset,
                    reply,
                } => {
                    let result = (|| -> Result<(), String> {
                        let index = self
                            .voices
                            .iter()
                            .position(|voice| voice.instance_id == instance_id)
                            .ok_or_else(|| {
                                format!("unknown audio plugin instance {instance_id}")
                            })?;
                        if reset {
                            self.voices[index]
                                .mirror_control(|instance| instance.reset())
                                .map_err(|error| error.to_string())?;
                        }
                        let previewed = self.voices[index]
                            .instance
                            .0
                            .preview_program(&prepared)
                            .map_err(|error| error.to_string())?;
                        if previewed {
                            if let Some(parallel) = self.voices[index].parallel.as_mut() {
                                parallel
                                    .0
                                    .mirror(|instance| {
                                        instance.preview_program(&prepared).map(|_| ())
                                    })
                                    .map_err(|error| error.to_string())?;
                            }
                        } else {
                            self.voices[index]
                                .mirror_control(|instance| {
                                    instance.load_preset(&prepared.preview_sound_id)
                                })
                                .map_err(|error| error.to_string())?;
                        }
                        self.voices[index].process_faulted = false;
                        if index != self.active_voice {
                            self.voices[self.active_voice]
                                .mirror_control(|instance| instance.reset())
                                .map_err(|error| error.to_string())?;
                            self.active_voice = index;
                        }
                        self.stopped = false;
                        Ok(())
                    })();
                    let _ = reply.try_send(result);
                }
                AudioCommand::StageProgram { pending, reply } => {
                    self.stage_program(pending, reply);
                    break;
                }
                AudioCommand::RestoreProgram {
                    instance_id,
                    sound_id,
                    reply,
                } => {
                    let result = (|| -> Result<(), String> {
                        let index = self
                            .voices
                            .iter()
                            .position(|voice| voice.instance_id == instance_id)
                            .ok_or_else(|| {
                                format!("unknown audio plugin instance {instance_id}")
                            })?;
                        self.voices[index]
                            .mirror_control(|instance| instance.reset())
                            .map_err(|error| error.to_string())?;
                        if let Some(sound_id) = sound_id {
                            self.voices[index]
                                .mirror_control(|instance| instance.load_preset(&sound_id))
                                .map_err(|error| error.to_string())?;
                        }
                        self.voices[index].process_faulted = false;
                        if index != self.active_voice {
                            self.voices[self.active_voice]
                                .mirror_control(|instance| instance.reset())
                                .map_err(|error| error.to_string())?;
                            self.active_voice = index;
                        }
                        Ok(())
                    })();
                    let _ = reply.try_send(result);
                }
                AudioCommand::PluginParameters { instance_id, reply } => {
                    let result = self
                        .voices
                        .iter_mut()
                        .chain(self.chain.iter_mut())
                        .find(|voice| voice.instance_id == instance_id)
                        .ok_or_else(|| format!("unknown audio plugin instance {instance_id}"))
                        .and_then(|voice| {
                            let schema = voice.parameters.clone();
                            let values = schema
                                .parameters
                                .iter()
                                .map(|parameter| {
                                    voice
                                        .instance
                                        .0
                                        .get_parameter(parameter.index)
                                        .map(|value| PluginParameterValue {
                                            index: parameter.index,
                                            value,
                                        })
                                        .map_err(|error| error.to_string())
                                })
                                .collect::<Result<Vec<_>, _>>()?;
                            Ok((schema, values, voice.instance.0.panel_reader()))
                        });
                    let _ = reply.try_send(result);
                }
                AudioCommand::ApplyPositionBank {
                    instance_id,
                    mut edits,
                    reply,
                } => {
                    let result = self
                        .voices
                        .iter_mut()
                        .find(|voice| voice.instance_id == instance_id)
                        .ok_or_else(|| format!("unknown audio plugin instance {instance_id}"))
                        .and_then(|voice| {
                            voice.apply_position_bank(&mut edits)?;
                            for &(index, value) in &edits {
                                self.live_parameter_writer.try_record(
                                    voice.live_parameter_target,
                                    index,
                                    value,
                                );
                                for link in &mut self.parameter_links {
                                    link.observe_parameter(&instance_id, index, value);
                                }
                            }
                            Ok(edits)
                        });
                    let _ = reply.try_send(result);
                }
                AudioCommand::SetPluginParameter {
                    instance_id,
                    parameter_index,
                    value,
                    reply,
                } => {
                    let result = self
                        .voices
                        .iter_mut()
                        .chain(self.chain.iter_mut())
                        .find(|voice| voice.instance_id == instance_id)
                        .ok_or_else(|| format!("unknown audio plugin instance {instance_id}"))
                        .and_then(|voice| {
                            let parameter = voice
                                .parameters
                                .parameters
                                .iter()
                                .find(|parameter| parameter.index == parameter_index)
                                .ok_or_else(|| {
                                    format!("unknown plugin parameter {parameter_index}")
                                })?;
                            if parameter.flags.read_only
                                || matches!(parameter.kind, ParameterKind::Meter { .. })
                            {
                                return Err(format!(
                                    "plugin parameter {} is read-only",
                                    parameter.id
                                ));
                            }
                            if !parameter_value_is_valid(&parameter.kind, value) {
                                return Err(format!(
                                    "invalid value {value} for plugin parameter {}",
                                    parameter.id
                                ));
                            }
                            voice
                                .mirror_control(|instance| {
                                    instance.set_parameter(parameter_index, value)
                                })
                                .map_err(|error| error.to_string())?;
                            let canonical = voice
                                .instance
                                .0
                                .get_parameter(parameter_index)
                                .map_err(|error| error.to_string())?;
                            self.live_parameter_writer.try_record(
                                voice.live_parameter_target,
                                parameter_index,
                                canonical,
                            );
                            Ok(canonical)
                        });
                    // A parameter set from the screen detaches the controls
                    // linked to it, so a knob elsewhere does not drag it back
                    // the moment it is touched.
                    if let Ok(canonical) = result {
                        for link in &mut self.parameter_links {
                            link.observe_parameter(&instance_id, parameter_index, canonical);
                        }
                    }
                    let _ = reply.try_send(result);
                }
                AudioCommand::ReplaceParameterLinks {
                    table,
                    rack_links,
                    reply,
                } => {
                    let mut links = table.links;
                    rackforge_core::parameter_link::carry_link_state(
                        &mut links,
                        &self.parameter_links,
                    );
                    self.parameter_links = links;
                    if let Some(rack) = self.rack.as_mut() {
                        rack.0.engine_mut().set_parameter_links(rack_links);
                    }
                    self.control_layers.replace(table.modifiers);
                    self.host_buttons = table.host_buttons;
                    self.held_controls = table.held;
                    let _ = reply.try_send(Ok(()));
                }
                AudioCommand::InjectMidi(packet) => {
                    let conducted = self.conducting
                        && feed_sequencer_input(&mut self.sequencer, packet.data, packet.length);
                    if !conducted {
                        push_midi_event(&mut self.events, &packet.ingress_at(0).packet);
                    }
                }
                AudioCommand::Sequencer { command, reply } => {
                    let _ = reply.try_send(self.sequencer.apply(&command));
                }
                AudioCommand::SequencerStatus { reply } => {
                    let _ = reply.try_send(self.sequencer.status());
                }
                AudioCommand::SequencerCaptureTake { lane, reply } => {
                    let _ = reply.try_send(self.sequencer.capture_take(lane));
                }
                AudioCommand::SetMasterEffects(target) => self.master_effects.set_target(target),
                AudioCommand::SetMasterLevel(level) => self.master_gain.set_level(level),
                AudioCommand::SetMasterPan(pan) => self.master_balance.set_pan(pan),
                AudioCommand::SetRunning(running) => {
                    self.stopped = !running;
                    if !running {
                        if let Some(rack) = &mut self.rack {
                            rack.0.reset();
                        }
                        self.master_effects.reset();
                    }
                }
                AudioCommand::SetConducting(conducting) => self.conducting = conducting,
                AudioCommand::SetVelocityCurves {
                    default,
                    per_source,
                } => {
                    self.velocity_curve = default.sanitised();
                    self.velocity_curves = per_source;
                }
                AudioCommand::EmergencyStop => {
                    if let Some(rack) = &mut self.rack {
                        rack.0.reset();
                    }
                    self.master_effects.reset();
                    for voice in self.voices.iter_mut().chain(self.chain.iter_mut()) {
                        voice.mirror_control(|instance| instance.reset())?;
                        voice.process_faulted = false;
                    }
                    self.stopped = true;
                }
                AudioCommand::SetPlayChain { voices, reply } => {
                    let retired = std::mem::replace(&mut self.chain, voices);
                    self.deferred_retire.extend(retired);
                    let _ = reply.try_send(Ok(()));
                }
                AudioCommand::ReplaceVoice(voice) => {
                    let index = self
                        .voices
                        .iter()
                        .position(|current| current.instance_id == voice.instance_id)
                        .with_context(|| {
                            format!("unknown audio plugin instance {}", voice.instance_id)
                        })?;
                    let retired = std::mem::replace(&mut self.voices[index], voice);
                    self.deferred_retire.push(retired);
                }
            }
        }
        Ok(())
    }

    fn flush_retired_voices(&mut self) {
        while let Some(voice) = self.deferred_retire.pop() {
            if let Err(error) = self
                .retired_voice_sender
                .try_send(RetiredAudio::Voice(voice))
            {
                let (TrySendError::Full(RetiredAudio::Voice(voice))
                | TrySendError::Disconnected(RetiredAudio::Voice(voice))) = error
                else {
                    unreachable!()
                };
                self.deferred_retire.push(voice);
                break;
            }
        }
        if let Some(rack) = &mut self.rack {
            rack.0.reclaim(|layer| {
                match self
                    .retired_voice_sender
                    .try_send(RetiredAudio::Rack(RetiredRack(layer)))
                {
                    Ok(()) => Ok(()),
                    Err(
                        TrySendError::Full(RetiredAudio::Rack(layer))
                        | TrySendError::Disconnected(RetiredAudio::Rack(layer)),
                    ) => Err(layer.0),
                    _ => unreachable!(),
                }
            });
        }
    }
}

fn prepare_audio_voice(
    spec: VoiceSpec,
    sample_rate: u32,
    live_parameter_target: usize,
    live_parameter_store: &LiveParameterStateStore,
) -> Result<AudioVoice> {
    let audio = spec.plugin.manifest().resolved_audio_contract();
    let input_channels = audio.input_channels() as usize;
    let output_channels = audio.output_channels() as usize;
    if input_channels > MAX_STANDALONE_INPUT_CHANNELS {
        bail!(
            "Desktop PLAY supports at most {MAX_STANDALONE_INPUT_CHANNELS} plugin input channels, {} declares {input_channels}",
            spec.instance_id
        );
    }
    if !(1..=PLUGIN_OUTPUT_CHANNELS).contains(&output_channels) {
        bail!(
            "Desktop PLAY requires one or two plugin output channels, {} declares {output_channels}",
            spec.instance_id
        );
    }
    let parameters = spec.plugin.parameters().clone();
    let mut instance = spec
        .plugin
        .create_instance_with_resource_overrides(&spec.resources)
        .with_context(|| format!("creating audio instance {}", spec.instance_id))?;
    if let Some(preset_id) = spec.preset_id.as_deref() {
        instance
            .load_preset(preset_id)
            .with_context(|| format!("loading preset {preset_id:?} for the audio engine"))?;
    }
    if let Some(state) = spec.initial_state.as_deref() {
        // Best effort: a state from an incompatible build is simply skipped
        // and the plugin keeps its defaults.
        if let Err(error) = instance.load_state(state) {
            eprintln!(
                "DESKTOP_LIVE_STATE_SKIPPED instance={} error={error:#}",
                spec.instance_id
            );
        }
    }
    let restored_parameters: Vec<(u32, f64)> = if spec.restore_live_parameters {
        live_parameter_store.restored_values(&spec.plugin.manifest().id, spec.plugin.parameters())
    } else {
        Vec::new()
    };
    for (parameter_index, value) in restored_parameters.iter().copied() {
        // A value the plugin refuses costs that one parameter, never the
        // instrument.
        if let Err(error) =
            rackforge_core::set_plugin_parameter(spec.plugin, &mut instance, parameter_index, value)
        {
            eprintln!(
                "LIVE_PARAMETER_NOT_RESTORED instance={} parameter={parameter_index} value={value} error={error:#}",
                spec.instance_id
            );
        }
    }
    instance
        .activate(
            f64::from(sample_rate),
            MAX_AUDIO_FRAMES as u32,
            input_channels as u32,
            output_channels as u32,
        )
        .with_context(|| format!("activating audio instance {}", spec.instance_id))?;
    // PLAY unit instances mirror the same canonical inputs the coordinator
    // just received: program, state and restored parameters. This runs on a
    // control/setup thread, never inside the audio callback.
    let mut parallel = if rackforge_core::parallel_render::parallel_units_enabled() {
        ParallelUnits::create_with_resources(
            spec.plugin,
            &spec.resources,
            f64::from(sample_rate),
            MAX_AUDIO_FRAMES as u32,
            input_channels as u32,
            output_channels as u32,
        )
        .with_context(|| format!("preparing PLAY units for {}", spec.instance_id))?
    } else {
        None
    };
    if let Some(units) = parallel.as_mut() {
        if let Some(preset_id) = spec.preset_id.as_deref() {
            units
                .mirror(|instance| instance.load_preset(preset_id))
                .with_context(|| format!("mirroring preset for {}", spec.instance_id))?;
        }
        if let Some(state) = spec.initial_state.as_deref() {
            // Mirrors the coordinator's best-effort restore: a state the
            // coordinator skipped is skipped here too.
            let _ = units.mirror(|instance| instance.load_state(state));
        }
        for (parameter_index, value) in restored_parameters.iter().copied() {
            units
                .mirror(|instance| instance.set_parameter(parameter_index, value))
                .with_context(|| {
                    format!(
                        "mirroring live parameter {parameter_index} for {}",
                        spec.instance_id
                    )
                })?;
        }
    }
    Ok(AudioVoice {
        instance_id: spec.instance_id,
        small_readback: spec.small_readback,
        play_output_trim: PlayOutputTrim::for_instrument(&spec.plugin.descriptor().id),
        parameters,
        input_channels,
        output_channels,
        instance: SendablePluginInstance(instance),
        parallel: parallel.map(SendableParallelUnits),
        live_parameter_target,
        input: vec![0.0; MAX_AUDIO_FRAMES * input_channels.max(1)],
        output: vec![0.0; MAX_AUDIO_FRAMES * PLUGIN_OUTPUT_CHANNELS],
        events: Vec::with_capacity(MAX_MIDI_EVENTS_PER_BLOCK),
        parameter_events: Vec::with_capacity(MAX_MIDI_EVENTS_PER_BLOCK),
        process_faulted: false,
        bypassed: false,
    })
}

/// The previous stage's block, laid into the next stage's input: copied
/// when the widths agree, summed to one channel or spread to two when not.
fn lay_chain_input(
    source: &[f32],
    source_channels: usize,
    destination: &mut [f32],
    destination_channels: usize,
    frames: usize,
) {
    if source_channels == destination_channels {
        destination[..frames * destination_channels]
            .copy_from_slice(&source[..frames * source_channels]);
        return;
    }
    for frame in 0..frames {
        let source_frame = &source[frame * source_channels..(frame + 1) * source_channels];
        let destination_frame =
            &mut destination[frame * destination_channels..(frame + 1) * destination_channels];
        if destination_channels == 1 {
            destination_frame[0] = source_frame.iter().sum::<f32>() / source_channels.max(1) as f32;
        } else {
            for (channel, sample) in destination_frame.iter_mut().enumerate() {
                *sample = source_frame[channel.min(source_channels - 1)];
            }
        }
    }
}

/// The clock writer: owns every MIDI output port and forwards realtime
/// bytes the moment the audio thread emits them. Ports are enumerated on
/// first use and re-enumerated whenever a write fails, so replugging a
/// box mid-set recovers on the next pulse.
fn spawn_clock_writer(receiver: Receiver<u8>) {
    let _ = thread::Builder::new()
        .name("rackforge-midi-clock".into())
        .spawn(move || {
            let mut connections: Vec<midir::MidiOutputConnection> = Vec::new();
            let mut connected = false;
            while let Ok(byte) = receiver.recv() {
                if !connected {
                    connections = open_clock_outputs();
                    connected = true;
                }
                let mut failed = false;
                for connection in &mut connections {
                    if connection.send(&[byte]).is_err() {
                        failed = true;
                    }
                }
                if failed || connections.is_empty() {
                    connected = false;
                }
            }
        });
}

fn open_clock_outputs() -> Vec<midir::MidiOutputConnection> {
    let mut connections = Vec::new();
    let Ok(probe) = midir::MidiOutput::new("rackforge clock probe") else {
        return connections;
    };
    let count = probe.ports().len();
    let _ = probe;
    for index in 0..count {
        let Ok(output) = midir::MidiOutput::new("rackforge MIDI clock") else {
            continue;
        };
        let ports = output.ports();
        let Some(port) = ports.get(index) else {
            continue;
        };
        // The SMALL pair carries request/reply traffic exclusively.
        if output
            .port_name(port)
            .is_ok_and(|name| super::small_controls::ports::reserved(&name))
        {
            continue;
        }
        if let Ok(connection) = output.connect(port, "rackforge clock") {
            connections.push(connection);
        }
    }
    connections
}

/// Key-follow lanes listen to the player's keyboard: every live note that
/// reaches the instrument also reaches the engine's gate. Answers true
/// when a FOLLOW lane claimed the note as a conducting gesture — the
/// caller must not let it reach the instrument.
fn feed_sequencer_input(
    sequencer: &mut rackforge_core::SequencerEngine,
    data: [u8; 3],
    length: u8,
) -> bool {
    if length < 3 {
        return false;
    }
    let channel = data[0] & 0x0f;
    match data[0] & 0xf0 {
        0x90 if data[2] > 0 => sequencer.note_input(channel, data[1], data[2], true),
        0x80 | 0x90 => sequencer.note_input(channel, data[1], 0, false),
        _ => false,
    }
}

/// The readings, resolved from port names to the identities packets carry.
/// Names that Windows would not accept as a source are dropped rather than
/// guessed at: a curve for a port that cannot exist would never be reached.
fn compile_velocity_curves(
    per_name: &BTreeMap<String, VelocityCurve>,
) -> Vec<(MidiSourceKey, VelocityCurve)> {
    per_name
        .iter()
        .filter_map(|(name, curve)| {
            stable_midi_source_id(name)
                .ok()
                .map(|id| (stable_midi_source_key_from_id(&id), curve.sanitised()))
        })
        .collect()
}

/// A note-on's velocity, read through the curve. Every other message passes
/// untouched -- a note-off's byte is a release velocity, not a strike, and a
/// controller's value is not a velocity at all.
fn read_velocity(mut packet: MidiPacket, curve: &VelocityCurve) -> MidiPacket {
    if curve.is_identity() || packet.length < 3 || packet.data[0] & 0xf0 != 0x90 {
        return packet;
    }
    packet.data[2] = curve.map(packet.data[2]);
    if let Some(value) = packet.wide {
        // The wide value carries the velocity in its low sixteen bits, and
        // the byte above is its projection: both ride the same shape.
        let mapped = curve.map_wide((value & 0xffff) as u16);
        packet.wide = Some((value & !0xffff) | u32::from(mapped));
        if packet.data[2] > 0 {
            packet.data[2] = ((mapped >> 9) as u8).max(1);
        }
    }
    packet
}

fn push_midi_event(events: &mut Vec<rackforge_core::midi2::Midi2Event>, packet: &RoutedMidiPacket) {
    if events.len() < MAX_MIDI_EVENTS_PER_BLOCK {
        events.push(rackforge_core::midi2::Midi2Event::from_packet(packet));
    }
}

fn capture_input(
    data: &cpal::Data,
    format: SampleFormat,
    device_channels: usize,
    selected_channels: &[usize],
    input_gain: f32,
    ring: &CaptureRing,
) -> Result<()> {
    match format {
        SampleFormat::I8 => {
            capture_samples::<i8>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::I16 => {
            capture_samples::<i16>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::I24 => {
            capture_samples::<cpal::I24>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::I32 => {
            capture_samples::<i32>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::I64 => {
            capture_samples::<i64>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::U8 => {
            capture_samples::<u8>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::U16 => {
            capture_samples::<u16>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::U32 => {
            capture_samples::<u32>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::U64 => {
            capture_samples::<u64>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::F32 => {
            capture_samples::<f32>(data, device_channels, selected_channels, input_gain, ring)
        }
        SampleFormat::F64 => {
            capture_samples::<f64>(data, device_channels, selected_channels, input_gain, ring)
        }
        _ => bail!("unsupported Windows input sample format {format:?}"),
    }
}

fn capture_samples<T>(
    data: &cpal::Data,
    device_channels: usize,
    selected_channels: &[usize],
    input_gain: f32,
    ring: &CaptureRing,
) -> Result<()>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let input = data
        .as_slice::<T>()
        .context("Windows returned an audio input buffer with the wrong sample type")?;
    if device_channels == 0 || input.len() % device_channels != 0 {
        bail!("Windows audio input buffer changed channel layout during capture");
    }
    let mut peaks = [0.0_f32; MAX_STANDALONE_INPUT_CHANNELS];
    for frame in input.chunks_exact(device_channels) {
        let mut selected = [0.0_f32; MAX_STANDALONE_INPUT_CHANNELS];
        for (target, &channel) in selected_channels.iter().enumerate() {
            let sample = frame.get(channel).copied().unwrap_or(T::EQUILIBRIUM);
            selected[target] = clean_sample(f32::from_sample(sample) * input_gain);
            peaks[target] = peaks[target].max(selected[target].abs());
        }
        ring.push_frame(&selected[..selected_channels.len()]);
    }
    ring.meter.observe_peaks(&peaks[..selected_channels.len()]);
    Ok(())
}

/// What reached the device from one rendered block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderedBlock {
    Clean,
    /// Some sample was not a number. The output ceiling sends each such
    /// sample as silence, which keeps the speakers safe and is heard as a
    /// click -- so it is counted, because nothing else would say it happened.
    SilencedNonFinite,
}

fn render_output(
    processor: &mut AudioProcessor,
    data: &mut cpal::Data,
    format: SampleFormat,
) -> Result<RenderedBlock> {
    let frames = data.len() / processor.device_channels;
    let device_channels = processor.device_channels;
    let output_gain = processor.output_gain;
    let output_meter = Arc::clone(&processor.output_meter);
    let recorder = Arc::clone(&processor.recorder);
    let rendered = processor.render(frames)?;
    let mut block = RenderedBlock::Clean;
    for (offset, frame) in rendered
        .as_chunks::<PLUGIN_OUTPUT_CHANNELS>()
        .0
        .iter()
        .enumerate()
    {
        if !(frame[0].is_finite() && frame[1].is_finite()) {
            block = RenderedBlock::SilencedNonFinite;
        }
        output_meter.observe_stereo(frame[0] * output_gain, frame[1] * output_gain);
        // The same arithmetic `write_samples` does, so the recording is the
        // device's input and not an approximation of it.
        recorder.record_frame(
            offset,
            clean_sample(frame[0] * output_gain),
            clean_sample(frame[1] * output_gain),
        );
    }
    recorder.commit(rendered.len() / PLUGIN_OUTPUT_CHANNELS);
    let written = match format {
        SampleFormat::I8 => copy_samples::<i8>(data, rendered, device_channels, output_gain),
        SampleFormat::I16 => copy_samples::<i16>(data, rendered, device_channels, output_gain),
        SampleFormat::I24 => {
            copy_samples::<cpal::I24>(data, rendered, device_channels, output_gain)
        }
        SampleFormat::I32 => copy_samples::<i32>(data, rendered, device_channels, output_gain),
        SampleFormat::I64 => copy_samples::<i64>(data, rendered, device_channels, output_gain),
        SampleFormat::U8 => copy_samples::<u8>(data, rendered, device_channels, output_gain),
        SampleFormat::U16 => copy_samples::<u16>(data, rendered, device_channels, output_gain),
        SampleFormat::U32 => copy_samples::<u32>(data, rendered, device_channels, output_gain),
        SampleFormat::U64 => copy_samples::<u64>(data, rendered, device_channels, output_gain),
        SampleFormat::F32 => copy_samples::<f32>(data, rendered, device_channels, output_gain),
        SampleFormat::F64 => copy_samples::<f64>(data, rendered, device_channels, output_gain),
        _ => bail!("unsupported Windows sample format {format:?}"),
    };
    written?;
    Ok(block)
}

fn copy_samples<T>(
    data: &mut cpal::Data,
    rendered: &[f32],
    device_channels: usize,
    output_gain: f32,
) -> Result<()>
where
    T: SizedSample + FromSample<f32>,
{
    let output = data
        .as_slice_mut::<T>()
        .context("Windows returned an audio buffer with the wrong sample type")?;
    write_samples(output, rendered, device_channels, output_gain)
}

fn write_samples<T>(
    output: &mut [T],
    rendered: &[f32],
    device_channels: usize,
    output_gain: f32,
) -> Result<()>
where
    T: SizedSample + FromSample<f32>,
{
    let frames = rendered.len() / PLUGIN_OUTPUT_CHANNELS;
    if output.len() != frames * device_channels {
        bail!("Windows audio buffer changed length during rendering");
    }
    for frame in 0..frames {
        let left = clean_sample(rendered[frame * 2] * output_gain);
        let right = clean_sample(rendered[frame * 2 + 1] * output_gain);
        if device_channels == 1 {
            output[frame] = T::from_sample((left + right) * 0.5);
        } else {
            let base = frame * device_channels;
            output[base] = T::from_sample(left);
            output[base + 1] = T::from_sample(right);
            for sample in &mut output[base + 2..base + device_channels] {
                *sample = T::from_sample(0.0);
            }
        }
    }
    Ok(())
}

fn default_output_gain_db() -> i8 {
    DEFAULT_OUTPUT_GAIN_DB
}

fn default_input_gain_db() -> i8 {
    DEFAULT_INPUT_GAIN_DB
}

fn db_to_amplitude(db: i8) -> f32 {
    10.0_f32.powf(f32::from(db) / 20.0)
}

/// The last thing between the mix and the converter, from `rackforge-dsp`
/// because the Android host needs exactly the same curve and used to carry
/// its own `clamp(-1.0, 1.0)`.
fn clean_sample(sample: f32) -> f32 {
    output_ceiling(sample)
}

fn silence_output(data: &mut cpal::Data, format: SampleFormat) {
    macro_rules! fill {
        ($type:ty) => {
            if let Some(output) = data.as_slice_mut::<$type>() {
                output.fill(<$type>::from_sample(0.0));
            }
        };
    }
    match format {
        SampleFormat::I8 => fill!(i8),
        SampleFormat::I16 => fill!(i16),
        SampleFormat::I24 => fill!(cpal::I24),
        SampleFormat::I32 => fill!(i32),
        SampleFormat::I64 => fill!(i64),
        SampleFormat::U8 => fill!(u8),
        SampleFormat::U16 => fill!(u16),
        SampleFormat::U32 => fill!(u32),
        SampleFormat::U64 => fill!(u64),
        SampleFormat::F32 => fill!(f32),
        SampleFormat::F64 => fill!(f64),
        _ => data.bytes_mut().fill(0),
    }
}

/// Every input a user can select: the byte ports `midir` sees, then the
/// packet endpoints Windows MIDI Services exposes, under their own names.
/// What a new set of audio preferences actually asks for.
///
/// Most of this document is about the audio device, and moving any of it
/// means the stream comes down, every driver is scanned and the instrument is
/// loaded again. Two fields are not about the device at all: the MIDI ports
/// and the velocity readings are the keyboard's business, and a player who
/// ticks a keyboard should not lose the sound of the one they are playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioChange {
    /// The chosen MIDI ports moved.
    pub ports: bool,
    /// A velocity reading moved.
    pub readings: bool,
    /// Something the audio stream is built from moved.
    pub stream: bool,
}

impl AudioChange {
    /// Whether this can be done without touching the audio stream.
    ///
    /// A document that moved nowhere is deliberately not one of these: an
    /// unchanged Apply is how a player retries after a device error, and it
    /// must still reopen the stream.
    pub fn is_keyboard_only(self) -> bool {
        !self.stream && (self.ports || self.readings)
    }
}

/// Compare two documents field by field, by elimination.
///
/// The keyboard's fields are lifted out of the candidate and the rest is
/// compared whole, so a field added to `AudioPreferences` later counts as a
/// device change until someone decides otherwise -- the safe way round.
pub fn classify_audio_change(current: &AudioPreferences, next: &AudioPreferences) -> AudioChange {
    let mut probe = next.clone();
    probe.midi_inputs.clone_from(&current.midi_inputs);
    probe.velocity_curve = current.velocity_curve;
    probe.velocity_curves.clone_from(&current.velocity_curves);
    AudioChange {
        ports: next.midi_inputs != current.midi_inputs,
        readings: next.velocity_curve != current.velocity_curve
            || next.velocity_curves != current.velocity_curves,
        stream: probe != *current,
    }
}

/// Every MIDI input this machine can see, without touching audio.
///
/// The full inventory scan instantiates every ASIO driver on the machine --
/// most of a second, measured -- and a screen that only wants to list
/// keyboards has no business paying for that.
pub fn midi_input_names() -> Result<Vec<String>> {
    discover_all_midi_inputs()
}

pub(crate) fn discover_all_midi_inputs() -> Result<Vec<String>> {
    let mut names = discover_midi_inputs()?;
    names.extend(crate::ump_input::discover());
    Ok(names)
}

fn discover_midi_inputs() -> Result<Vec<String>> {
    let discovery =
        MidiInput::new("rackforge-desktop-discovery").context("starting Windows MIDI discovery")?;
    let mut names = discovery
        .ports()
        .iter()
        .filter_map(|port| discovery.port_name(port).ok())
        .filter(|name| !super::small_controls::ports::reserved(name))
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    Ok(names)
}

pub fn midi_source_descriptor(name: &str) -> Result<MidiSourceDescriptor> {
    Ok(MidiSourceDescriptor {
        id: stable_midi_source_id(name)?,
        name: name.to_owned(),
        primary: false,
    })
}

/// Where a port's source id says it came from: its platform's MIDI API as
/// midir reads it (WinMM on Windows, the ALSA sequencer on Linux).
#[cfg(windows)]
const MIDI_SOURCE_PREFIX: &str = "windows.midir";
#[cfg(not(windows))]
const MIDI_SOURCE_PREFIX: &str = "linux.midir";

pub fn stable_midi_source_id(name: &str) -> Result<MidiSourceId> {
    let digest = Sha256::digest(name.trim().to_lowercase().as_bytes());
    MidiSourceId::new(format!("{MIDI_SOURCE_PREFIX}.{:x}", digest))
        .map_err(|error| anyhow::anyhow!(error))
}

pub fn stable_midi_source_key(name: &str) -> MidiSourceKey {
    let id = stable_midi_source_id(name).expect("Windows MIDI names produce valid source ids");
    stable_midi_source_key_from_id(&id)
}

pub fn stable_midi_source_key_from_id(id: &MidiSourceId) -> MidiSourceKey {
    let digest = Sha256::digest(id.as_str().as_bytes());
    MidiSourceKey::new(u32::from_le_bytes([
        digest[0], digest[1], digest[2], digest[3],
    ]))
}

struct MidiSupervisor {
    stop: mpsc::Sender<()>,
    /// The ports the player has chosen, shared with the worker. Changing the
    /// selection is a write here and a reconcile on the next tick -- not a
    /// rebuilt audio stream.
    selected: Arc<Mutex<BTreeSet<String>>>,
    /// Bumped on every write, so the worker acts at once instead of waiting
    /// out its reconnect interval.
    generation: Arc<AtomicU64>,
    /// Whether an installed controller package owns the surface, which
    /// decides which of those ports this host may open at all.
    yield_text_surface: bool,
    worker: Option<thread::JoinHandle<()>>,
}

impl MidiSupervisor {
    fn start(
        sender: SyncSender<MidiPacket>,
        selected: Vec<String>,
        telemetry: Arc<AudioTelemetry>,
        controller_sender: SyncSender<DesktopControllerEvent>,
        display_mailbox: ScreenMailbox,
        yield_text_surface: bool,
    ) -> Result<(Self, Vec<String>)> {
        let selected = Arc::new(Mutex::new(openable_midi_ports(
            selected,
            yield_text_surface,
        )));
        let generation = Arc::new(AtomicU64::new(0));
        let worker_selected = Arc::clone(&selected);
        let worker_generation = Arc::clone(&generation);
        let (stop_sender, stop_receiver) = mpsc::channel();
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("rackforge-desktop-midi-supervisor".into())
            .spawn(move || {
                let mut connections = BTreeMap::new();
                let mut ump = UmpInputs::new();
                let mut display: Option<Box<dyn TextDisplay>> = None;
                // Read afresh at every reconcile: the settings page may have
                // ticked a keyboard since the last one.
                let wanted = || {
                    worker_selected
                        .lock()
                        .expect("MIDI selection lock poisoned")
                        .clone()
                };
                let mut seen_generation = worker_generation.load(Ordering::Relaxed);
                match reconcile_midi_inputs(
                    &wanted(),
                    &mut connections,
                    &mut ump,
                    &sender,
                    &telemetry,
                    &controller_sender,
                    yield_text_surface,
                ) {
                    Ok(names) => {
                        if !yield_text_surface
                            && reconcile_text_display(&mut display, &display_mailbox)
                        {
                            reconnect_surface_inputs(
                                &wanted(),
                                &mut connections,
                                &mut ump,
                                &sender,
                                &telemetry,
                                &controller_sender,
                            );
                        }
                        let _ = ready_sender.send(Ok(names));
                    }
                    Err(error) => {
                        let _ = ready_sender.send(Err(format!("{error:#}")));
                        return;
                    }
                }
                let mut next_reconcile = Instant::now() + MIDI_RECONNECT_INTERVAL;
                let mut late_log = MidiLateLog::default();
                loop {
                    late_log.report(&telemetry);
                    match stop_receiver.recv_timeout(MIDI_SUPERVISOR_TICK) {
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    // The mailbox owns coalescing: while SysEx is settling,
                    // producers replace the pending semantic screen and the
                    // next tick takes only the newest revision.
                    if let Some(opened) = display.as_mut()
                        && let Some(update) = display_mailbox.take()
                        && let Err(error) = opened.render(&update)
                    {
                        eprintln!("DESKTOP_LITTLE_DISPLAY_FAILED error={error:#}");
                        display_mailbox.invalidate_delivery();
                        opened.restore_best_effort();
                        display = None;
                    }
                    // A selection the player just changed does not wait out
                    // the hotplug interval.
                    let generation = worker_generation.load(Ordering::Relaxed);
                    if generation != seen_generation {
                        seen_generation = generation;
                        next_reconcile = Instant::now();
                    }
                    if Instant::now() >= next_reconcile {
                        let scan_started = Instant::now();
                        let scan = reconcile_midi_inputs(
                            &wanted(),
                            &mut connections,
                            &mut ump,
                            &sender,
                            &telemetry,
                            &controller_sender,
                            yield_text_surface,
                        );
                        // Every second, all through a performance: if one of
                        // these ever takes long, the log says when, and a
                        // late note beside it says why.
                        let scan_ms = scan_started.elapsed().as_millis();
                        if scan_ms >= MIDI_SCAN_SLOW_MS {
                            println!(
                                "DESKTOP_MIDI_SCAN_SLOW t_ms={} ms={scan_ms}",
                                log_clock_ms()
                            );
                        }
                        if let Err(error) = scan {
                            eprintln!("DESKTOP_MIDI_SCAN_FAILED error={error:#}");
                        }
                        if !yield_text_surface
                            && reconcile_text_display(&mut display, &display_mailbox)
                        {
                            reconnect_surface_inputs(
                                &wanted(),
                                &mut connections,
                                &mut ump,
                                &sender,
                                &telemetry,
                                &controller_sender,
                            );
                        }
                        next_reconcile = Instant::now() + MIDI_RECONNECT_INTERVAL;
                    }
                }
                if let Some(mut display) = display {
                    display.restore_best_effort();
                }
            })
            .context("starting Windows MIDI hotplug supervisor")?;
        let connected = ready_receiver
            .recv()
            .context("Windows MIDI hotplug supervisor stopped during startup")?;
        match connected {
            Ok(names) => Ok((
                Self {
                    stop: stop_sender,
                    selected,
                    generation,
                    yield_text_surface,
                    worker: Some(worker),
                },
                names,
            )),
            Err(error) => {
                let _ = stop_sender.send(());
                let _ = worker.join();
                bail!("starting Windows MIDI hotplug supervisor: {error}")
            }
        }
    }
}

impl MidiSupervisor {
    /// Change the ports without touching the sound.
    ///
    /// Ticking a keyboard on the settings page used to take the audio stream
    /// down, scan every driver and load the instrument again: seconds of
    /// silence for a decision that has nothing to do with the audio device.
    /// This supervisor already opens and closes ports on its own as hardware
    /// comes and goes, so a new selection is the same ordinary job.
    fn set_selected(&self, names: Vec<String>) {
        let wanted = openable_midi_ports(names, self.yield_text_surface);
        *self.selected.lock().expect("MIDI selection lock poisoned") = wanted;
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

fn is_display_port(name: &str) -> bool {
    little_fallback().is_some_and(|adapter| adapter.is_display_port(name))
}

fn is_surface_endpoint(name: &str) -> bool {
    little_fallback().is_some_and(|adapter| adapter.owns_endpoint(name))
}

/// Leave dedicated protocol ports and externally managed display ports to their drivers.
fn openable_midi_ports(selected: Vec<String>, yield_text_surface: bool) -> BTreeSet<String> {
    selected
        .into_iter()
        .filter(|name| {
            let port = crate::ump_input::endpoint_name(name).unwrap_or(name);
            if super::small_controls::ports::reserved(port) {
                return false;
            }
            let yielded = yield_text_surface && is_display_port(port);
            if yielded {
                println!(
                    "DESKTOP_MIDI_SOURCE_YIELDED name={name:?} reason=\"an installed controller package owns this port\""
                );
            }
            !yielded
        })
        .collect()
}

impl Drop for MidiSupervisor {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// The packet transport's side of the supervisor: the session, what the
/// service currently exposes, and the endpoints opened. Absent when the
/// runtime is not installed, in which case the byte ports are all there is.
struct UmpInputs {
    transport: Option<crate::ump_input::Transport>,
    endpoints: Vec<crate::ump_input::Endpoint>,
    /// Open endpoints by endpoint name, with the source names they serve.
    connections: BTreeMap<String, (crate::ump_input::Connection, BTreeSet<String>)>,
    listing: Vec<String>,
}

impl UmpInputs {
    fn new() -> Self {
        let transport = match crate::ump_input::Transport::open() {
            Ok(transport) => {
                println!(
                    "DESKTOP_UMP_READY sdk={}",
                    crate::ump_input::version().unwrap_or_default()
                );
                Some(transport)
            }
            Err(error) => {
                eprintln!("DESKTOP_UMP_UNAVAILABLE reason={error:#}");
                None
            }
        };
        Self {
            transport,
            endpoints: Vec::new(),
            connections: BTreeMap::new(),
            listing: Vec::new(),
        }
    }

    /// The source names present right now; the endpoint list is logged
    /// whenever it changes.
    fn refresh(&mut self) -> BTreeSet<String> {
        if self.transport.is_none() {
            return BTreeSet::new();
        }
        match crate::ump_input::endpoints() {
            Ok(endpoints) => self.endpoints = endpoints,
            Err(error) => eprintln!("DESKTOP_UMP_SCAN_FAILED error={error:#}"),
        }
        let listing: Vec<String> = self
            .endpoints
            .iter()
            .map(|endpoint| {
                let sources: Vec<String> = endpoint
                    .sources
                    .iter()
                    .map(|source| match source.group {
                        Some(group) => format!("G{}={:?}", group + 1, source.port_name),
                        None => format!("all={:?}", source.port_name),
                    })
                    .collect();
                format!("{:?} [{}]", endpoint.name, sources.join(", "))
            })
            .collect();
        if listing != self.listing {
            for line in &listing {
                println!("DESKTOP_UMP_ENDPOINT {line}");
            }
            self.listing = listing;
        }
        self.endpoints
            .iter()
            .flat_map(crate::ump_input::Endpoint::source_names)
            .collect()
    }
}

/// Where a group's messages go: a source and whether the text surface's parsers
/// read it first. One entry per group, plus the whole-endpoint entry for
/// an endpoint without associated ports.
#[derive(Clone, Copy, Debug, Default)]
struct GroupRoutes {
    by_group: [Option<(MidiSourceKey, bool)>; 16],
    every_group: Option<(MidiSourceKey, bool)>,
}

impl GroupRoutes {
    /// The routes the selected sources ask for on `endpoint`; `None` when
    /// none of its sources is selected.
    fn for_endpoint(
        endpoint: &crate::ump_input::Endpoint,
        selected: &BTreeSet<String>,
    ) -> Option<(Self, BTreeSet<String>)> {
        let mut routes = Self::default();
        let mut names = BTreeSet::new();
        for source in &endpoint.sources {
            let name = crate::ump_input::source_name(&source.port_name);
            if !selected.contains(&name) {
                continue;
            }
            let route = Some((
                stable_midi_source_key(&name),
                is_surface_endpoint(&source.port_name),
            ));
            match source.group {
                Some(group) => routes.by_group[usize::from(group & 0xf)] = route,
                None => routes.every_group = route,
            }
            names.insert(name);
        }
        (!names.is_empty()).then_some((routes, names))
    }

    fn route(&self, group: u8) -> Option<(MidiSourceKey, bool)> {
        self.every_group.or(self.by_group[usize::from(group & 0xf)])
    }

    fn serves_text_surface(&self) -> bool {
        self.every_group
            .into_iter()
            .chain(self.by_group.iter().flatten().copied())
            .any(|(_, surface_input)| surface_input)
    }
}

fn reconcile_ump_inputs(
    selected: &BTreeSet<String>,
    ump: &mut UmpInputs,
    sender: &SyncSender<MidiPacket>,
    telemetry: &Arc<AudioTelemetry>,
    controller_sender: &SyncSender<DesktopControllerEvent>,
) {
    let present = ump.refresh();
    let lost = ump
        .connections
        .iter()
        .filter(|(_, (_, names))| names.iter().any(|name| !present.contains(name)))
        .map(|(endpoint, _)| endpoint.clone())
        .collect::<Vec<_>>();
    for endpoint in lost {
        if let Some((_, names)) = ump.connections.remove(&endpoint) {
            for name in names {
                eprintln!("DESKTOP_MIDI_SOURCE_LOST name={name:?}");
                release_held_notes(sender, telemetry, stable_midi_source_key(&name));
                if is_display_port(crate::ump_input::endpoint_name(&name).unwrap_or(&name)) {
                    let _ = controller_sender.try_send(DesktopControllerEvent::Disconnected);
                }
            }
        }
    }
    let wanted: Vec<(crate::ump_input::Endpoint, GroupRoutes, BTreeSet<String>)> = ump
        .endpoints
        .iter()
        .filter(|endpoint| !ump.connections.contains_key(&endpoint.name))
        .filter_map(|endpoint| {
            GroupRoutes::for_endpoint(endpoint, selected)
                .map(|(routes, names)| (endpoint.clone(), routes, names))
        })
        .collect();
    for (endpoint, routes, names) in wanted {
        match connect_ump_input(&endpoint, routes, ump, sender, telemetry, controller_sender) {
            Ok(connection) => {
                for name in &names {
                    println!("DESKTOP_MIDI_SOURCE_CONNECTED name={name:?}");
                }
                if routes.serves_text_surface() {
                    let _ = controller_sender.try_send(DesktopControllerEvent::Connected);
                }
                ump.connections
                    .insert(endpoint.name.clone(), (connection, names));
            }
            Err(error) => {
                eprintln!(
                    "DESKTOP_MIDI_CONNECT_FAILED name={:?} error={error:#}",
                    endpoint.name
                );
            }
        }
    }
}

/// Opens one UMP endpoint. Each packet is read by a reader that keeps the
/// state a system-exclusive message needs, and every message -- channel
/// voice with its width, system bytes, a reassembled SysEx -- is delivered
/// exactly as a byte port's would be, to the source its group routes to.
fn connect_ump_input(
    endpoint: &crate::ump_input::Endpoint,
    routes: GroupRoutes,
    ump: &UmpInputs,
    sender: &SyncSender<MidiPacket>,
    telemetry: &Arc<AudioTelemetry>,
    controller_sender: &SyncSender<DesktopControllerEvent>,
) -> Result<crate::ump_input::Connection> {
    let transport = ump
        .transport
        .as_ref()
        .context("Windows MIDI Services is not available")?;
    let sender = sender.clone();
    let telemetry = Arc::clone(telemetry);
    let controller_sender = controller_sender.clone();
    let reader = Mutex::new(rackforge_core::ump::UmpReader::default());
    transport.connect(endpoint, move |words, timestamp| {
        let deliver = |group: u8, message: &[u8], wide: Option<u32>| {
            if let Some((source, surface_input)) = routes.route(group) {
                deliver_midi_message(
                    message,
                    wide,
                    Some(timestamp),
                    surface_input,
                    source,
                    &sender,
                    &telemetry,
                    &controller_sender,
                );
            }
        };
        let mut reader = reader
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = reader.read(
            words,
            0,
            &mut |group, packet| {
                deliver(
                    group,
                    &packet.data[..usize::from(packet.length)],
                    packet.wide,
                )
            },
            &mut |group, event| deliver(group, &event.data[..usize::from(event.length)], None),
            &mut |group, message| deliver(group, message, None),
            &mut |_unread| {},
        );
    })
}

fn reconcile_midi_inputs(
    selected: &BTreeSet<String>,
    connections: &mut BTreeMap<String, MidiInputConnection<()>>,
    ump: &mut UmpInputs,
    sender: &SyncSender<MidiPacket>,
    telemetry: &Arc<AudioTelemetry>,
    controller_sender: &SyncSender<DesktopControllerEvent>,
    yield_text_surface: bool,
) -> Result<Vec<String>> {
    let present = discover_midi_inputs()?.into_iter().collect::<BTreeSet<_>>();
    let desired = desired_midi_inputs(selected, &present, yield_text_surface);
    let lost = connections
        .keys()
        .filter(|name| !present.contains(*name))
        .cloned()
        .collect::<Vec<_>>();
    for name in lost {
        connections.remove(&name);
        eprintln!("DESKTOP_MIDI_SOURCE_LOST name={name:?}");
        if is_display_port(&name) {
            let _ = controller_sender.try_send(DesktopControllerEvent::Disconnected);
        }
        release_held_notes(sender, telemetry, stable_midi_source_key(&name));
        let _ = controller_sender.try_send(DesktopControllerEvent::MidiInputLost { name });
    }
    for name in &desired {
        if !present.contains(name) || connections.contains_key(name) {
            continue;
        }
        match connect_midi_input(
            name,
            sender.clone(),
            Arc::clone(telemetry),
            controller_sender.clone(),
        ) {
            Ok(connection) => {
                connections.insert(name.clone(), connection);
                println!("DESKTOP_MIDI_SOURCE_CONNECTED name={name:?}");
                if is_display_port(name) {
                    let _ = controller_sender.try_send(DesktopControllerEvent::Connected);
                } else {
                    let _ =
                        controller_sender.try_send(DesktopControllerEvent::MidiInputConnected {
                            name: name.clone(),
                        });
                }
            }
            Err(error) => {
                eprintln!("DESKTOP_MIDI_CONNECT_FAILED name={name:?} error={error:#}");
            }
        }
    }
    reconcile_ump_inputs(selected, ump, sender, telemetry, controller_sender);
    Ok(connections
        .keys()
        .chain(ump.connections.keys())
        .cloned()
        .collect())
}

fn desired_midi_inputs(
    selected: &BTreeSet<String>,
    present: &BTreeSet<String>,
    yield_text_surface: bool,
) -> BTreeSet<String> {
    let mut desired = selected.clone();
    // Only the optional LITTLE fallback requests an unselected port.
    if !yield_text_surface {
        desired.extend(present.iter().filter(|name| is_display_port(name)).cloned());
    }
    // A port whose packet twin is selected is heard through the packets:
    // the same device on both transports would play every note twice.
    let packet_twins: BTreeSet<&str> = selected
        .iter()
        .filter_map(|name| crate::ump_input::endpoint_name(name))
        .collect();
    desired.retain(|name| !packet_twins.contains(name.as_str()));
    desired
}

/// What happens to one message from any input transport: the UI sees it,
/// the text surface's surface and semantic parsers get first refusal on their
/// port, and a channel message goes to the audio thread as a packet --
/// with `wide` when the transport had more than a byte to give. `midir`
/// calls this with bytes and no width; the packet transport with each
/// packet's projection and width, its system bytes, and each system-
/// exclusive message it reassembled.
#[allow(clippy::too_many_arguments)]
fn deliver_midi_message(
    message: &[u8],
    wide: Option<u32>,
    timestamp: Option<u64>,
    surface_input: bool,
    source: MidiSourceKey,
    sender: &SyncSender<MidiPacket>,
    telemetry: &AudioTelemetry,
    controller_sender: &SyncSender<DesktopControllerEvent>,
) {
    // An Identity Reply is for the controller packages, not the instrument.
    if (15..=17).contains(&message.len())
        && message[..2] == [0xf0, 0x7e]
        && message[3..5] == [0x06, 0x02]
    {
        let _ = controller_sender.try_send(DesktopControllerEvent::IdentityReply {
            source,
            reply: message.to_vec(),
        });
        return;
    }
    if !message.is_empty() && message.len() <= 3 {
        let mut data = [0; 3];
        data[..message.len()].copy_from_slice(message);
        let _ = controller_sender.try_send(DesktopControllerEvent::MidiObserved {
            source,
            length: message.len() as u8,
            data,
            observed_at: Instant::now(),
        });
    }
    if surface_input && let Some(adapter) = little_fallback() {
        if let Some((input, phase)) = adapter.decode(message) {
            let _ = controller_sender.try_send(DesktopControllerEvent::Surface { input, phase });
            return;
        }
        if let Some(profile) = adapter.profile().semantic_profile.as_ref() {
            if let Some(input) = rackforge_parameter_input(profile, message) {
                let _ =
                    controller_sender.try_send(DesktopControllerEvent::RackForgeParameter(input));
                return;
            }
            if let Some(input) = semantic_control_input(profile, message) {
                let _ = controller_sender.try_send(DesktopControllerEvent::SemanticControl(input));
            }
        }
    }
    if message.is_empty() || message.len() > 3 {
        return;
    }
    let mut data = [0; 3];
    data[..message.len()].copy_from_slice(message);
    if sender
        .try_send(MidiPacket {
            link_only: false,
            received_at: performance_counter(),
            source,
            length: message.len() as u8,
            data,
            wide,
            timestamp,
        })
        .is_err()
    {
        telemetry
            .midi_dropped_events
            .fetch_add(1, Ordering::Relaxed);
    }
}

/// How late each message reached our callback, from the driver's own stamp.
///
/// WinMM stamps every message with the milliseconds since the port started,
/// on its clock; this host knows when the callback ran, on its own. The
/// difference is a constant offset plus whatever held the message. The
/// offset is the smallest difference seen, and what exceeds it is delay.
///
/// The two clocks drift apart by some parts per million, which over an hour
/// would read as a steady climb. So the floor may rise by up to a
/// millisecond per second since the previous message: that follows any
/// drift a real oscillator has, and a stall of a tenth of a second still
/// shows as one.
#[derive(Default)]
struct MidiArrivalClock {
    /// The smallest arrival-minus-stamp seen, allowed to creep up, in µs.
    floor_us: Option<i64>,
    /// When the previous message arrived, µs since the port was opened.
    previous_arrival_us: i64,
}

impl MidiArrivalClock {
    /// Microseconds this message was held beyond the fastest delivery.
    fn delay_us(&mut self, stamp_us: u64, arrival_us: u64) -> u64 {
        let arrival_us = i64::try_from(arrival_us).unwrap_or(i64::MAX);
        let stamp_us = i64::try_from(stamp_us).unwrap_or(i64::MAX);
        let difference = arrival_us.saturating_sub(stamp_us);
        let creep = (arrival_us - self.previous_arrival_us).max(0) / 1_000;
        self.previous_arrival_us = arrival_us;
        let floor = match self.floor_us {
            Some(floor) => difference.min(floor.saturating_add(creep)),
            None => difference,
        };
        self.floor_us = Some(floor);
        (difference - floor).max(0) as u64
    }
}

fn connect_midi_input(
    name: &str,
    sender: SyncSender<MidiPacket>,
    telemetry: Arc<AudioTelemetry>,
    controller_sender: SyncSender<DesktopControllerEvent>,
) -> Result<MidiInputConnection<()>> {
    let mut midi =
        MidiInput::new("rackforge-desktop-midi").context("opening a Windows MIDI client")?;
    midi.ignore(Ignore::None);
    let port = midi
        .ports()
        .into_iter()
        .find(|port| midi.port_name(port).as_deref() == Ok(name))
        .with_context(|| format!("Windows MIDI input {name:?} disappeared before connection"))?;
    let surface_input = is_surface_endpoint(name);
    let source = stable_midi_source_key(name);
    let mut arrival = MidiArrivalClock::default();
    // Taken just before the port starts, so arrivals and the driver's
    // stamps count from nearly the same moment; the rest of the offset is
    // what the clock above removes.
    let opened = Instant::now();
    midi.connect(
        &port,
        "rackforge-desktop-input",
        move |stamp_us, message, _| {
            let arrival_us = opened.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
            telemetry.record_midi_driver_delay(arrival.delay_us(stamp_us, arrival_us));
            deliver_midi_message(
                message,
                None,
                None,
                surface_input,
                source,
                &sender,
                &telemetry,
                &controller_sender,
            );
        },
        (),
    )
    .map_err(|error| anyhow::anyhow!("connecting Windows MIDI input {name:?}: {error}"))
}

/// Seconds of output the flight recorder keeps.
const RECORDER_SECONDS: usize = 15;
/// MIDI messages it keeps: far more than fifteen seconds of playing.
const RECORDER_EVENTS: usize = 8_192;

/// The last seconds of exactly what went to the device, and the MIDI that
/// played them.
///
/// A click heard once while playing, with every counter at zero, is either
/// in the audio this host produced or added after it -- by the driver, the
/// USB link, the interface. Only the audio itself can say which, so the
/// callback keeps the latest fifteen seconds of its output, sample for
/// sample as the device received it, and every MIDI message stamped with
/// the sample it was played at. When the player hears a click they save
/// it: a click in the file is ours, and the message beside it is what
/// caused it; a file that is clean where the click was heard clears the
/// whole host.
///
/// The callback writes with relaxed atomic stores into memory allocated
/// when the stream opens: no lock, no allocation, a store per sample.
pub(crate) struct OutputRecorder {
    sample_rate: u32,
    /// Interleaved stereo, as `f32` bits.
    samples: Box<[AtomicU32]>,
    /// Frames ever written: the ring position is this modulo the capacity.
    frames_written: AtomicU64,
    events_frame: Box<[AtomicU64]>,
    /// Length and up to three bytes, packed.
    events_data: Box<[AtomicU32]>,
    events_written: AtomicU64,
}

/// One saved stretch: its samples and the MIDI inside it, frames counted
/// from the stretch's first sample.
pub(crate) struct RecorderSnapshot {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
    pub events: Vec<(u64, u8, [u8; 3])>,
}

impl OutputRecorder {
    fn new(sample_rate: u32) -> Self {
        let frames = sample_rate as usize * RECORDER_SECONDS;
        Self {
            sample_rate,
            samples: (0..frames * 2).map(|_| AtomicU32::new(0)).collect(),
            frames_written: AtomicU64::new(0),
            events_frame: (0..RECORDER_EVENTS).map(|_| AtomicU64::new(0)).collect(),
            events_data: (0..RECORDER_EVENTS).map(|_| AtomicU32::new(0)).collect(),
            events_written: AtomicU64::new(0),
        }
    }

    fn capacity_frames(&self) -> u64 {
        (self.samples.len() / 2) as u64
    }

    /// The frame the next block starts at.
    fn frames_written(&self) -> u64 {
        self.frames_written.load(Ordering::Relaxed)
    }

    /// Audio thread: one MIDI message, at the frame it was played at.
    fn record_event(&self, frame: u64, length: u8, data: [u8; 3]) {
        let index = self.events_written.load(Ordering::Relaxed);
        let slot = (index % RECORDER_EVENTS as u64) as usize;
        self.events_frame[slot].store(frame, Ordering::Relaxed);
        self.events_data[slot].store(
            u32::from(length) << 24
                | u32::from(data[2]) << 16
                | u32::from(data[1]) << 8
                | u32::from(data[0]),
            Ordering::Relaxed,
        );
        self.events_written.store(index + 1, Ordering::Release);
    }

    /// Audio thread: one frame of the block being written, `offset` frames
    /// into it. The block is published by `commit`.
    fn record_frame(&self, offset: usize, left: f32, right: f32) {
        let frame = (self.frames_written() + offset as u64) % self.capacity_frames();
        let index = frame as usize * 2;
        self.samples[index].store(left.to_bits(), Ordering::Relaxed);
        self.samples[index + 1].store(right.to_bits(), Ordering::Relaxed);
    }

    fn commit(&self, frames: usize) {
        self.frames_written
            .fetch_add(frames as u64, Ordering::Release);
    }

    /// The whole ring as it stands, oldest first.
    ///
    /// The callback keeps writing while this copies. Whatever it overwrote
    /// meanwhile -- at the oldest end, where the ring wraps -- is dropped,
    /// with a margin, rather than saved half old and half new.
    pub(crate) fn snapshot(&self) -> RecorderSnapshot {
        const MARGIN_FRAMES: u64 = 8_192;
        let capacity = self.capacity_frames();
        let written = self.frames_written.load(Ordering::Acquire);
        let available = written.min(capacity);
        let mut samples = Vec::with_capacity(available as usize * 2);
        for frame in written - available..written {
            let index = (frame % capacity) as usize * 2;
            samples.push(f32::from_bits(self.samples[index].load(Ordering::Relaxed)));
            samples.push(f32::from_bits(
                self.samples[index + 1].load(Ordering::Relaxed),
            ));
        }
        let after = self.frames_written.load(Ordering::Acquire);
        let overwritten = if written - available + capacity < after + MARGIN_FRAMES {
            (after + MARGIN_FRAMES - (written - available + capacity)).min(available)
        } else {
            0
        };
        let start = written - available + overwritten;
        samples.drain(..overwritten as usize * 2);

        let events_written = self.events_written.load(Ordering::Acquire);
        let kept = events_written.min(RECORDER_EVENTS as u64);
        let events = (events_written - kept..events_written)
            .filter_map(|index| {
                let slot = (index % RECORDER_EVENTS as u64) as usize;
                let frame = self.events_frame[slot].load(Ordering::Relaxed);
                let packed = self.events_data[slot].load(Ordering::Relaxed);
                (frame >= start && frame < written).then(|| {
                    (
                        frame - start,
                        (packed >> 24) as u8,
                        [packed as u8, (packed >> 8) as u8, (packed >> 16) as u8],
                    )
                })
            })
            .collect();
        RecorderSnapshot {
            sample_rate: self.sample_rate,
            samples,
            events,
        }
    }
}

/// Writes a snapshot as `<stem>.wav` -- 32-bit float stereo, exactly the
/// samples sent -- and `<stem>.txt`, the MIDI inside it with its time.
pub(crate) fn write_recorder_snapshot(
    snapshot: &RecorderSnapshot,
    directory: &Path,
    stem: &str,
) -> Result<PathBuf> {
    std::fs::create_dir_all(directory)
        .with_context(|| format!("creating {}", directory.display()))?;
    let wav_path = directory.join(format!("{stem}.wav"));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: snapshot.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&wav_path, spec)
        .with_context(|| format!("creating {}", wav_path.display()))?;
    for sample in &snapshot.samples {
        writer.write_sample(*sample)?;
    }
    writer.finalize()?;

    let mut listing = format!(
        "# RackForge output capture: {} s at {} Hz, {} MIDI messages\n\
         # seconds       frame   bytes      meaning\n",
        snapshot.samples.len() / 2 / snapshot.sample_rate.max(1) as usize,
        snapshot.sample_rate,
        snapshot.events.len(),
    );
    for (frame, length, data) in &snapshot.events {
        let bytes = data[..usize::from(*length).min(3)]
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        listing.push_str(&format!(
            "{:>9.4}  {frame:>10}   {bytes:<9}  {}\n",
            *frame as f64 / f64::from(snapshot.sample_rate.max(1)),
            describe_midi(*length, *data),
        ));
    }
    let txt_path = directory.join(format!("{stem}.txt"));
    std::fs::write(&txt_path, listing)
        .with_context(|| format!("writing {}", txt_path.display()))?;
    Ok(wav_path)
}

/// A MIDI message in words, for a person reading a capture.
fn describe_midi(length: u8, data: [u8; 3]) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let note = |number: u8| {
        format!(
            "{}{}",
            NAMES[usize::from(number % 12)],
            i32::from(number / 12) - 1
        )
    };
    let channel = (data[0] & 0x0f) + 1;
    match (data[0] & 0xf0, length) {
        (0x90, 3) if data[2] > 0 => {
            format!("note on  {} vel {} ch {channel}", note(data[1]), data[2])
        }
        (0x90, 3) | (0x80, 3) => format!("note off {} ch {channel}", note(data[1])),
        (0xa0, 3) => format!("poly pressure {} {} ch {channel}", note(data[1]), data[2]),
        (0xb0, 3) => format!("control {} = {} ch {channel}", data[1], data[2]),
        (0xc0, _) => format!("program {} ch {channel}", data[1]),
        (0xd0, _) => format!("channel pressure {} ch {channel}", data[1]),
        (0xe0, 3) => format!(
            "pitch bend {} ch {channel}",
            (i32::from(data[2]) << 7 | i32::from(data[1])) - 8192
        ),
        _ => "system".into(),
    }
}

/// A MIDI hotplug scan at least this slow is written to the log.
const MIDI_SCAN_SLOW_MS: u128 = 5;

/// Milliseconds since this process first asked, for log lines written by
/// different threads to be put side by side.
pub(crate) fn log_clock_ms() -> u128 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis()
}

/// Writes late MIDI to the log from the supervisor's thread. The input
/// callbacks only count: printing there would put a write to stdout -- a
/// file or a pipe -- in the path of the next note.
#[derive(Default)]
struct MidiLateLog {
    driver_seen: u64,
    queue_seen: u64,
}

impl MidiLateLog {
    fn report(&mut self, telemetry: &AudioTelemetry) {
        let driver = telemetry.midi_driver_late.load(Ordering::Relaxed);
        if driver > self.driver_seen {
            println!(
                "DESKTOP_MIDI_LATE t_ms={} stage=driver count={} last_ms={:.1}",
                log_clock_ms(),
                driver - self.driver_seen,
                telemetry.midi_driver_last_late_us.load(Ordering::Relaxed) as f64 / 1_000.0,
            );
            self.driver_seen = driver;
        }
        let queue = telemetry.midi_queue_late.load(Ordering::Relaxed);
        if queue > self.queue_seen {
            println!(
                "DESKTOP_MIDI_LATE t_ms={} stage=queue count={} last_ms={:.1}",
                log_clock_ms(),
                queue - self.queue_seen,
                telemetry.midi_queue_last_late_us.load(Ordering::Relaxed) as f64 / 1_000.0,
            );
            self.queue_seen = queue;
        }
    }
}

fn reconcile_text_display(
    display: &mut Option<Box<dyn TextDisplay>>,
    display_mailbox: &ScreenMailbox,
) -> bool {
    if display.is_some() {
        return false;
    }
    let Some(adapter) = little_fallback() else {
        return false;
    };
    let outputs = match discover_midi_outputs() {
        Ok(outputs) => outputs.into_iter().collect::<BTreeSet<_>>(),
        Err(error) => {
            eprintln!("DESKTOP_MIDI_OUTPUT_SCAN_FAILED error={error:#}");
            return false;
        }
    };
    let Some(name) = outputs.iter().find(|name| is_display_port(name)) else {
        return false;
    };
    match adapter.open(name) {
        Ok(mut opened) => {
            // The hardware may have been unplugged or switched back to its
            // factory preset. Never trust an earlier delivery marker after
            // acquisition: the first update must be a complete snapshot.
            display_mailbox.invalidate_delivery();
            if let Some(update) = display_mailbox.take()
                && let Err(error) = opened.render(&update)
            {
                eprintln!("DESKTOP_LITTLE_INITIAL_RENDER_FAILED error={error:#}");
                display_mailbox.invalidate_delivery();
                opened.restore_best_effort();
                return false;
            }
            *display = Some(opened);
            true
        }
        Err(error) => {
            eprintln!("DESKTOP_LITTLE_ACQUIRE_FAILED name={name:?} error={error:#}");
            false
        }
    }
}

fn reconnect_surface_inputs(
    selected: &BTreeSet<String>,
    connections: &mut BTreeMap<String, MidiInputConnection<()>>,
    ump: &mut UmpInputs,
    sender: &SyncSender<MidiPacket>,
    telemetry: &Arc<AudioTelemetry>,
    controller_sender: &SyncSender<DesktopControllerEvent>,
) {
    let names = connections
        .keys()
        .filter(|name| is_surface_endpoint(name))
        .cloned()
        .collect::<Vec<_>>();
    for name in names {
        connections.remove(&name);
    }
    thread::sleep(Duration::from_millis(100));
    if let Err(error) = reconcile_midi_inputs(
        selected,
        connections,
        ump,
        sender,
        telemetry,
        controller_sender,
        false,
    ) {
        eprintln!("DESKTOP_LITTLE_INPUT_REOPEN_FAILED error={error:#}");
    } else {
        println!("DESKTOP_LITTLE_INPUTS_REOPENED");
    }
}

fn discover_midi_outputs() -> Result<Vec<String>> {
    let discovery = MidiOutput::new("rackforge-desktop-output-discovery")
        .context("starting Windows MIDI output discovery")?;
    let mut names = discovery
        .ports()
        .iter()
        .filter_map(|port| discovery.port_name(port).ok())
        .filter(|name| !super::small_controls::ports::reserved(name))
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    Ok(names)
}

/// The output port that talks back to the device behind an input port:
/// Windows names both alike -- `Oxygen 49` and `Oxygen 49`, or
/// `MIDIIN2 (KeyLab)` and `MIDIOUT2 (KeyLab)`.
fn paired_output_name(input_name: &str, outputs: &[String]) -> Option<String> {
    let exact = outputs.iter().find(|name| name.as_str() == input_name);
    let renamed = input_name.replacen("MIDIIN", "MIDIOUT", 1);
    exact
        .or_else(|| outputs.iter().find(|name| **name == renamed))
        .cloned()
}

/// Sends a controller package's messages -- the Identity Request, its
/// connect messages -- to the device behind an input port, off the calling
/// thread: the port is opened, written with a short pause between messages
/// for a device changing modes, and closed.
pub fn send_to_midi_device(input_name: &str, messages: Vec<Vec<u8>>) {
    let input_name = input_name.to_owned();
    let _ = thread::Builder::new()
        .name("rackforge-controller-output".into())
        .spawn(move || {
            let result = (|| -> Result<()> {
                let output = MidiOutput::new("rackforge-desktop-controller")
                    .context("opening a Windows MIDI output client")?;
                let ports = output.ports();
                let names = ports
                    .iter()
                    .map(|port| output.port_name(port).unwrap_or_default())
                    .collect::<Vec<_>>();
                let name = paired_output_name(&input_name, &names)
                    .with_context(|| format!("no MIDI output answers to {input_name:?}"))?;
                let index = names
                    .iter()
                    .position(|candidate| *candidate == name)
                    .expect("the paired name came from these ports");
                let mut connection = output
                    .connect(&ports[index], "rackforge-controller")
                    .map_err(|error| anyhow::anyhow!("opening MIDI output {name:?}: {error}"))?;
                for message in &messages {
                    connection
                        .send(message)
                        .map_err(|error| anyhow::anyhow!("writing to {name:?}: {error}"))?;
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("DESKTOP_CONTROLLER_OUTPUT_FAILED input={input_name:?} error={error:#}");
            }
        });
}

/// Sends a package's setup messages to its device's setup output -- the DAW
/// port a Launch Control XL 3 changes mode through -- found by the package's
/// matcher beside the input the controller was found on.
pub fn send_to_setup_output(
    input_name: &str,
    matcher: rackforge_controller_package::EndpointMatcher,
    messages: Vec<Vec<u8>>,
) {
    let input_name = input_name.to_owned();
    let _ = thread::Builder::new()
        .name("rackforge-controller-setup".into())
        .spawn(move || {
            let result = (|| -> Result<()> {
                let output = MidiOutput::new("rackforge-desktop-controller-setup")
                    .context("opening a Windows MIDI output client")?;
                let ports = output.ports();
                let names = ports
                    .iter()
                    .map(|port| output.port_name(port).unwrap_or_default())
                    .collect::<Vec<_>>();
                let name =
                    rackforge_controller_package::setup_output_port(&matcher, &input_name, &names)
                        .with_context(|| {
                            format!("no single setup output beside {input_name:?} in {names:?}")
                        })?;
                let index = names
                    .iter()
                    .position(|candidate| *candidate == name)
                    .expect("the setup output came from these ports");
                let mut connection = output
                    .connect(&ports[index], "rackforge-controller-setup")
                    .map_err(|error| anyhow::anyhow!("opening MIDI output {name:?}: {error}"))?;
                for message in &messages {
                    connection
                        .send(message)
                        .map_err(|error| anyhow::anyhow!("writing to {name:?}: {error}"))?;
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("DESKTOP_CONTROLLER_SETUP_FAILED input={input_name:?} error={error:#}");
            }
        });
}

fn release_held_notes(
    sender: &SyncSender<MidiPacket>,
    telemetry: &AudioTelemetry,
    source: MidiSourceKey,
) {
    let packets = panic_packets(PanicScope::AllChannels);
    let count = packets.len();
    for packet in packets {
        if sender
            .send(MidiPacket {
                link_only: false,
                received_at: 0,
                source,
                length: packet.length,
                data: packet.data,
                wide: None,
                timestamp: None,
            })
            .is_err()
        {
            return;
        }
    }
    telemetry.midi_panic_count.fetch_add(1, Ordering::Relaxed);
    println!("DESKTOP_MIDI_PANIC_SENT packets={count} scope=AllChannels");
}

fn supported_sample_rates(
    configs: &[cpal::SupportedStreamConfigRange],
    default_rate: u32,
) -> Vec<u32> {
    let mut rates = BTreeSet::from([default_rate]);
    for rate in COMMON_SAMPLE_RATES {
        if configs
            .iter()
            .any(|config| config.min_sample_rate().0 <= rate && rate <= config.max_sample_rate().0)
        {
            rates.insert(rate);
        }
    }
    rates.into_iter().collect()
}

fn supported_buffer_frames(configs: &[cpal::SupportedStreamConfigRange]) -> Vec<u32> {
    COMMON_BUFFER_FRAMES
        .into_iter()
        .filter(|frames| {
            configs
                .iter()
                .any(|config| buffer_supported(config.buffer_size(), Some(*frames)))
        })
        .collect()
}

fn buffer_supported(supported: &SupportedBufferSize, requested: Option<u32>) -> bool {
    let Some(requested) = requested else {
        return true;
    };
    requested <= MAX_AUDIO_FRAMES as u32
        && match supported {
            SupportedBufferSize::Range { min, max } => *min <= requested && requested <= *max,
            SupportedBufferSize::Unknown => true,
        }
}

fn publish_error(slot: &Mutex<Option<String>>, error: impl ToString) {
    if let Ok(mut slot) = slot.lock()
        && slot.is_none()
    {
        *slot = Some(error.to_string());
    }
}

#[cfg(test)]
mod tests {
    /// The output gain leaves the instruments room to reach full scale.
    #[test]
    fn the_default_output_gain_does_not_ask_for_headroom_nobody_has() {
        // The loudest thing the store can produce, measured through the
        // portable runtime: a ten-note fortissimo chord on the Concert Grand.
        const LOUDEST_INSTRUMENT_PEAK: f32 = 0.925;
        let gain = db_to_amplitude(DEFAULT_OUTPUT_GAIN_DB);
        assert!(
            LOUDEST_INSTRUMENT_PEAK * gain <= rackforge_dsp::OUTPUT_KNEE,
            "the default gain drives the loudest instrument into the ceiling"
        );
    }

    /// A package's messages go back to the device the input belongs to.
    #[test]
    fn an_input_is_answered_through_its_own_device_output() {
        let outputs = [
            "Microsoft GS Wavetable Synth".to_owned(),
            "MIDIOUT2 (KeyLab Essential 61 mk3)".to_owned(),
            "Oxygen 49".to_owned(),
        ];
        assert_eq!(
            super::paired_output_name("Oxygen 49", &outputs).as_deref(),
            Some("Oxygen 49")
        );
        assert_eq!(
            super::paired_output_name("MIDIIN2 (KeyLab Essential 61 mk3)", &outputs).as_deref(),
            Some("MIDIOUT2 (KeyLab Essential 61 mk3)")
        );
        assert_eq!(super::paired_output_name("nanoKONTROL2", &outputs), None);
    }

    /// Only a whole Identity Reply is taken from the stream for the packages.
    #[test]
    fn an_identity_reply_goes_to_the_packages_not_the_instrument() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(4);
        let (controller_sender, controller_receiver) = std::sync::mpsc::sync_channel(4);
        let telemetry = super::AudioTelemetry::default();
        let source = rackforge_midi_api::MidiSourceKey::new(9);
        let reply = [
            0xf0, 0x7e, 0x7f, 0x06, 0x02, 0x41, 0x1a, 0x02, 0x03, 0x00, 0x01, 0x02, 0x03, 0x04,
            0xf7,
        ];
        super::deliver_midi_message(
            &reply,
            None,
            None,
            false,
            source,
            &sender,
            &telemetry,
            &controller_sender,
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            controller_receiver.try_recv().unwrap(),
            super::DesktopControllerEvent::IdentityReply {
                source,
                reply: reply.to_vec(),
            }
        );
    }

    use rackforge_core::velocity_curve::VelocityCurve;

    fn packet(status: u8, data: [u8; 3], wide: Option<u32>) -> super::MidiPacket {
        super::MidiPacket {
            link_only: false,
            received_at: 0,
            source: rackforge_midi_api::MidiSourceKey::new(7),
            length: 3,
            data: [status, data[1], data[2]],
            wide,
            timestamp: None,
        }
    }

    /// The reading touches a strike and nothing else on the wire.
    #[test]
    fn only_a_note_on_is_read_through_the_curve() {
        let curve = VelocityCurve {
            low: 0,
            mid_input: 64,
            mid_output: 100,
            high: 127,
        };
        let read = |status: u8, velocity: u8| {
            super::read_velocity(packet(status, [status, 60, velocity], None), &curve).data[2]
        };
        // A strike is read.
        assert_eq!(read(0x90, 64), 100);
        // A release is not: that byte is a release velocity, not a strike.
        assert_eq!(read(0x80, 64), 64);
        // Nor is a controller's value, or a bend's, or pressure.
        assert_eq!(read(0xb0, 64), 64);
        assert_eq!(read(0xe0, 64), 64);
        assert_eq!(read(0xa0, 64), 64);
        // A note-on of zero velocity IS a release, and stays one.
        assert_eq!(read(0x90, 0), 0);
        // Every channel, not just the first.
        assert_eq!(read(0x95, 64), 100);
    }

    #[test]
    fn the_identity_curve_leaves_the_packet_untouched() {
        let curve = VelocityCurve::default();
        for velocity in 0..=127u8 {
            let before = packet(0x90, [0x90, 60, velocity], Some(0xabcd));
            let after = super::read_velocity(before, &curve);
            assert_eq!(after.data[2], velocity);
            assert_eq!(after.wide, Some(0xabcd));
        }
    }

    /// A sixteen-bit strike rides the same shape, and the byte beside it
    /// follows the wide value rather than drifting from it.
    #[test]
    fn a_wide_strike_and_its_byte_stay_together() {
        let curve = VelocityCurve {
            low: 0,
            mid_input: 32,
            mid_output: 96,
            high: 127,
        };
        let before = packet(0x90, [0x90, 60, 32], Some((32u32 * 0xffff) / 127));
        let after = super::read_velocity(before, &curve);
        let wide = after.wide.expect("the wide value survives") & 0xffff;
        let byte = f32::from(after.data[2]) / 127.0;
        let wide_share = wide as f32 / f32::from(u16::MAX);
        assert!(
            (byte - wide_share).abs() < 0.02,
            "byte {byte} against wide {wide_share}"
        );
        assert!(
            after.data[2] >= 90,
            "the bend was not applied: {}",
            after.data[2]
        );
    }

    /// A message stamped inside the previous block's interval lands at the
    /// same fraction of this block; late ones at the first sample, early
    /// ones at the last, unstamped ones at the first.
    #[test]
    fn a_timestamp_becomes_the_sample_it_happened_at() {
        let frequency = 10_000_000;
        let (start, now) = (frequency, frequency + frequency / 100); // a 10 ms block
        let frame = |timestamp| super::block_frame(timestamp, start, now, frequency, 48_000, 480);
        assert_eq!(frame(None), 0);
        assert_eq!(frame(Some(start - 1)), 0);
        assert_eq!(frame(Some(start)), 0);
        assert_eq!(frame(Some(start + frequency / 200)), 240);
        assert_eq!(frame(Some(start + frequency / 1000)), 48);
        assert_eq!(frame(Some(now - 1)), 479);
        assert_eq!(frame(Some(now)), 479);
        assert_eq!(frame(Some(now + frequency)), 479);
        // Before the first render there is no interval: everything at 0.
        assert_eq!(
            super::block_frame(Some(5), 0, now, frequency, 48_000, 480),
            0
        );
    }

    /// A byte port steps aside when its packet twin is selected, even the
    /// KeyLab's force-captured one; without a twin it is captured as before.
    #[test]
    fn a_byte_port_yields_to_its_packet_twin() {
        let present: BTreeSet<String> = ["KL Essential 61 mk3 MIDI".to_owned()].into();
        let selected: BTreeSet<String> = ["UMP: KL Essential 61 mk3 MIDI".to_owned()].into();
        let desired = super::desired_midi_inputs(&selected, &present, false);
        assert!(!desired.contains("KL Essential 61 mk3 MIDI"));
        assert!(desired.contains("UMP: KL Essential 61 mk3 MIDI"));
        let desired = super::desired_midi_inputs(&BTreeSet::new(), &present, false);
        assert_eq!(
            desired.contains("KL Essential 61 mk3 MIDI"),
            super::is_display_port("KL Essential 61 mk3 MIDI")
        );
    }

    /// One delivery for every transport: a surface press on the KeyLab's
    /// port becomes a surface event and no packet; a note becomes a packet
    /// carrying whatever width the transport gave it.
    #[test]
    fn delivery_reads_the_message_the_same_way_for_every_transport() {
        let (sender, packets) = mpsc::sync_channel(8);
        let (controller_sender, events) = mpsc::sync_channel(8);
        let telemetry = AudioTelemetry::default();
        let source = super::stable_midi_source_key("UMP: KL Essential 61 mk3 MIDI");
        super::deliver_midi_message(
            &[0xb0, 44, 127],
            None,
            None,
            true,
            source,
            &sender,
            &telemetry,
            &controller_sender,
        );
        assert!(matches!(
            events.try_recv(),
            Ok(DesktopControllerEvent::MidiObserved { .. })
        ));
        if super::little_fallback().is_some() {
            assert!(matches!(
                events.try_recv(),
                Ok(DesktopControllerEvent::Surface { .. })
            ));
            assert!(packets.try_recv().is_err());
        } else {
            assert!(events.try_recv().is_err());
            assert_eq!(packets.try_recv().unwrap().data, [0xb0, 44, 127]);
        }
        super::deliver_midi_message(
            &[0x90, 60, 127],
            Some(0xffff),
            None,
            true,
            source,
            &sender,
            &telemetry,
            &controller_sender,
        );
        let packet = packets.try_recv().unwrap();
        assert_eq!(
            (packet.length, packet.data, packet.wide),
            (3, [0x90, 60, 127], Some(0xffff))
        );
        // A system-exclusive message reaches the parsers and is not a packet.
        super::deliver_midi_message(
            &[0xf0, 0x7e, 0x7f, 0x06, 0x01, 0xf7],
            None,
            None,
            true,
            source,
            &sender,
            &telemetry,
            &controller_sender,
        );
        assert!(packets.try_recv().is_err());
    }

    use super::*;

    /// A settled document, so each test can move exactly one thing.
    fn a_settled_document() -> AudioPreferences {
        AudioPreferences {
            schema_version: AUDIO_SCHEMA_VERSION,
            driver: "WASAPI".into(),
            output_device: "Speakers".into(),
            sample_rate_hz: 48_000,
            buffer_frames: Some(256),
            output_gain_db: DEFAULT_OUTPUT_GAIN_DB,
            input_device: None,
            input_channels: Vec::new(),
            input_gain_db: DEFAULT_INPUT_GAIN_DB,
            midi_inputs: vec!["Keyboard".into()],
            velocity_curve: Default::default(),
            velocity_curves: Default::default(),
        }
    }

    #[test]
    fn ticking_a_keyboard_is_not_a_device_change() {
        let current = a_settled_document();
        let mut next = current.clone();
        next.midi_inputs.push("Pads".into());
        let change = classify_audio_change(&current, &next);
        assert!(change.ports);
        assert!(!change.stream);
        assert!(change.is_keyboard_only());
    }

    #[test]
    fn a_velocity_reading_is_not_a_device_change() {
        let current = a_settled_document();
        let mut next = current.clone();
        next.velocity_curve = VelocityCurve {
            low: 0,
            mid_input: 64,
            mid_output: 90,
            high: 127,
        };
        next.velocity_curves
            .insert("Pads".into(), next.velocity_curve);
        let change = classify_audio_change(&current, &next);
        assert!(change.readings);
        assert!(!change.ports);
        assert!(change.is_keyboard_only());
    }

    #[test]
    fn a_new_sample_rate_rebuilds_the_stream() {
        let current = a_settled_document();
        let mut next = current.clone();
        next.sample_rate_hz = 44_100;
        next.midi_inputs.push("Pads".into());
        let change = classify_audio_change(&current, &next);
        assert!(change.stream);
        assert!(!change.is_keyboard_only());
    }

    /// Pressing Apply on a document that moved nowhere is how a player
    /// retries after a device error, so it must still reopen the stream.
    #[test]
    fn an_unchanged_document_still_reopens_the_stream() {
        let current = a_settled_document();
        let change = classify_audio_change(&current, &current.clone());
        assert!(!change.is_keyboard_only());
    }

    #[test]
    fn the_ports_this_host_may_open_are_the_ones_nobody_else_owns() {
        let chosen = vec!["Keyboard".to_owned(), "Pads".to_owned()];
        let openable = openable_midi_ports(chosen.clone(), false);
        assert_eq!(openable.len(), 2);
        assert!(openable.contains("Keyboard"));
        assert_eq!(openable_midi_ports(chosen, false).len(), 2);
    }

    #[test]
    fn preferences_round_trip_as_toml() {
        let preferences = AudioPreferences {
            schema_version: AUDIO_SCHEMA_VERSION,
            driver: "WASAPI".into(),
            output_device: "Speakers".into(),
            sample_rate_hz: 48_000,
            buffer_frames: Some(256),
            output_gain_db: DEFAULT_OUTPUT_GAIN_DB,
            input_device: Some("Guitar interface".into()),
            input_channels: vec![1],
            input_gain_db: 3,
            midi_inputs: vec!["Keyboard".into()],
            velocity_curve: Default::default(),
            velocity_curves: Default::default(),
        };
        let text = toml::to_string(&preferences).unwrap();
        assert_eq!(
            toml::from_str::<AudioPreferences>(&text).unwrap(),
            preferences
        );
    }

    #[test]
    fn preferences_are_persisted_and_loaded() {
        let root = std::env::temp_dir().join(format!(
            "rackforge-audio-preferences-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = root.join("config/audio.toml");
        let preferences = AudioPreferences {
            schema_version: AUDIO_SCHEMA_VERSION,
            driver: "WASAPI".into(),
            output_device: "Test output".into(),
            sample_rate_hz: 48_000,
            buffer_frames: None,
            output_gain_db: DEFAULT_OUTPUT_GAIN_DB,
            input_device: None,
            input_channels: Vec::new(),
            input_gain_db: DEFAULT_INPUT_GAIN_DB,
            midi_inputs: vec!["Test MIDI".into()],
            velocity_curve: Default::default(),
            velocity_curves: Default::default(),
        };
        preferences.persist(&path).unwrap();
        assert_eq!(AudioPreferences::load(&path).unwrap(), Some(preferences));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stereo_is_mapped_to_multichannel_without_duplication() {
        // Kept under the output knee: this is about where samples land, not
        // about the ceiling, and full scale would now be shaped on the way.
        let rendered = [0.25, -0.5, 0.75, -0.9];
        let mut target = vec![0.0_f32; 8];
        write_samples(&mut target, &rendered, 4, 1.0).unwrap();
        assert_eq!(target, [0.25, -0.5, 0.0, 0.0, 0.75, -0.9, 0.0, 0.0]);
    }

    #[test]
    fn output_gain_is_applied_and_the_ceiling_bends() {
        let rendered = [0.25, -0.75];
        let mut target = [0.0_f32; 2];
        write_samples(&mut target, &rendered, 2, 2.0).unwrap();
        // The gain is exact where the signal is under the knee.
        assert_eq!(target[0], 0.5);
        // And -1.5 arrives bent rather than squared off at -1.0. It used to
        // be clamped, which is what made a dense chord harsh; what matters
        // here is that it is under full scale and NOT at it, because a run of
        // samples all sitting exactly on the rail is the flat top itself.
        assert!(target[1] > -1.0 && target[1] < -0.95, "{}", target[1]);
    }

    #[test]
    fn legacy_preferences_receive_the_desktop_gain_default() {
        let text = r#"
schema_version = 1
driver = "WASAPI"
output_device = "Speakers"
sample_rate_hz = 48000
midi_inputs = []
"#;
        let preferences: AudioPreferences = toml::from_str(text).unwrap();
        assert_eq!(preferences.output_gain_db, DEFAULT_OUTPUT_GAIN_DB);
    }

    #[test]
    fn audio_fallback_keeps_saved_midi_devices_for_hotplug() {
        let defaults = AudioPreferences {
            schema_version: AUDIO_SCHEMA_VERSION,
            driver: "WASAPI".into(),
            output_device: "System speakers".into(),
            sample_rate_hz: 48_000,
            buffer_frames: None,
            output_gain_db: DEFAULT_OUTPUT_GAIN_DB,
            input_device: None,
            input_channels: Vec::new(),
            input_gain_db: DEFAULT_INPUT_GAIN_DB,
            midi_inputs: Vec::new(),
            velocity_curve: Default::default(),
            velocity_curves: Default::default(),
        };
        let saved = AudioPreferences {
            schema_version: AUDIO_SCHEMA_VERSION,
            driver: "ASIO".into(),
            output_device: "Disconnected interface".into(),
            sample_rate_hz: 44_100,
            buffer_frames: Some(128),
            output_gain_db: DEFAULT_OUTPUT_GAIN_DB,
            input_device: Some("Disconnected interface".into()),
            input_channels: vec![1],
            input_gain_db: 0,
            midi_inputs: vec!["KL Essential 61 mk3 MIDI".into()],
            velocity_curve: Default::default(),
            velocity_curves: Default::default(),
        };

        let fallback = fallback_preserving_midi(defaults, &saved);

        assert_eq!(fallback.driver, "WASAPI");
        assert_eq!(fallback.output_device, "System speakers");
        assert_eq!(fallback.midi_inputs, saved.midi_inputs);
        assert_eq!(fallback.input_device, None);
    }

    #[test]
    fn capture_ring_publishes_complete_frames_and_reports_pressure() {
        let ring = CaptureRing::new(4);
        ring.push_frame(&[0.1, 0.2]);
        ring.push_frame(&[0.3, 0.4]);
        ring.push_frame(&[0.5, 0.6]);
        assert_eq!(ring.overruns.load(Ordering::Relaxed), 1);
        assert_eq!(ring.pop(), 0.1);
        assert_eq!(ring.pop(), 0.2);
        assert_eq!(ring.pop(), 0.3);
        assert_eq!(ring.pop(), 0.4);
        assert_eq!(ring.pop(), 0.0);
        assert_eq!(ring.underruns.load(Ordering::Relaxed), 1);
    }

    #[test]
    #[cfg(feature = "legacy-little")]
    fn certified_keylab_surface_is_auto_connected_without_a_saved_selection() {
        let selected = BTreeSet::from(["Other keyboard".to_owned()]);
        let present = BTreeSet::from([
            "Other keyboard".to_owned(),
            "KL Essential 61 mk3 MIDI".to_owned(),
            "KL Essential 61 mk3 MCU/HUI".to_owned(),
        ]);

        assert_eq!(
            desired_midi_inputs(&selected, &present, false),
            BTreeSet::from([
                "Other keyboard".to_owned(),
                "KL Essential 61 mk3 MIDI".to_owned(),
            ])
        );
    }

    #[test]
    fn callback_telemetry_reports_load_and_deadlines() {
        let telemetry = AudioTelemetry::default();
        telemetry.record_callback(48, 48_000, Duration::from_micros(500));
        telemetry.record_callback(48, 48_000, Duration::from_micros(1_500));
        let status = telemetry.snapshot(48_000);
        assert_eq!(status.callback_count, 2);
        assert_eq!(status.average_frames, 48.0);
        assert_eq!(status.average_callback_us, 1_000.0);
        assert_eq!(status.maximum_callback_us, 1_500.0);
        assert_eq!(status.callback_budget_us, 1_000.0);
        assert_eq!(status.callback_overruns, 1);
    }

    fn driver_row(name: &str, available: bool) -> AudioDriverInfo {
        AudioDriverInfo {
            name: name.into(),
            available,
            detail: String::new(),
        }
    }

    fn output_row(driver: &str, name: &str) -> AudioOutputInfo {
        AudioOutputInfo {
            driver: driver.into(),
            name: name.into(),
            is_default: false,
            channels: 2,
            default_sample_rate: 48_000,
            sample_rates: vec![48_000],
            buffer_frames: Vec::new(),
        }
    }

    #[test]
    fn the_asio_placeholder_depends_on_the_build_not_on_what_the_scan_skipped() {
        assert!(asio_placeholder(true).is_none());
        let placeholder = asio_placeholder(false).expect("a build without ASIO says so");
        assert_eq!(placeholder.name, "ASIO");
        assert!(!placeholder.available);
    }

    #[test]
    fn splicing_the_live_backend_leaves_exactly_one_row_per_driver() {
        // What the settings page showed: a scan that skipped the streaming
        // ASIO driver still carried an unavailable "ASIO" row, and the
        // cached real one was appended beside it.
        let mut fresh = AudioInventory {
            drivers: vec![driver_row("WASAPI", true), driver_row("ASIO", false)],
            outputs: vec![
                output_row("WASAPI", "Speakers"),
                output_row("ASIO", "stale"),
            ],
            inputs: Vec::new(),
            midi_inputs: Vec::new(),
        };
        splice_live_backend(
            &mut fresh,
            "ASIO",
            [driver_row("ASIO", true)],
            [output_row("ASIO", "Focusrite USB ASIO")],
            [],
        );
        let asio: Vec<_> = fresh.drivers.iter().filter(|d| d.name == "ASIO").collect();
        assert_eq!(asio.len(), 1, "one row per driver name");
        assert!(asio[0].available, "the live driver is the one that remains");
        let asio_outputs: Vec<_> = fresh
            .outputs
            .iter()
            .filter(|o| o.driver == "ASIO")
            .map(|o| o.name.as_str())
            .collect();
        assert_eq!(asio_outputs, ["Focusrite USB ASIO"]);
        assert!(fresh.drivers.iter().any(|d| d.name == "WASAPI"));
        assert!(fresh.outputs.iter().any(|o| o.name == "Speakers"));
    }

    fn record_ramp(recorder: &OutputRecorder, frames: u64) {
        // One block at a time, the way the callback writes: each frame's
        // value is its own index, so any sample says where it came from.
        let mut written = 0;
        while written < frames {
            let block = (frames - written).min(256);
            for offset in 0..block {
                let value = (written + offset) as f32;
                recorder.record_frame(offset as usize, value, -value);
            }
            recorder.commit(block as usize);
            written += block;
        }
    }

    #[test]
    fn the_recorder_returns_the_output_oldest_first_with_its_midi_in_place() {
        let recorder = OutputRecorder::new(1_000);
        recorder.record_event(10, 3, [0x90, 60, 100]);
        recorder.record_event(500, 3, [0x80, 60, 0]);
        record_ramp(&recorder, 1_000);
        let snapshot = recorder.snapshot();
        assert_eq!(snapshot.samples.len(), 2_000);
        assert_eq!(snapshot.samples[0], 0.0);
        assert_eq!(snapshot.samples[2 * 999], 999.0);
        assert_eq!(snapshot.samples[2 * 999 + 1], -999.0);
        assert_eq!(
            snapshot.events,
            vec![(10, 3, [0x90, 60, 100]), (500, 3, [0x80, 60, 0])]
        );
    }

    #[test]
    fn a_wrapped_recorder_keeps_the_newest_and_drops_what_the_callback_may_overwrite() {
        // 15 000 frames of room at 1 kHz. Once full, the oldest end is where
        // the callback's next block lands, so a margin of it is not trusted.
        let recorder = OutputRecorder::new(1_000);
        record_ramp(&recorder, 20_000);
        recorder.record_event(19_000, 3, [0xb0, 64, 127]);
        recorder.record_event(1_000, 3, [0x90, 40, 90]);
        let snapshot = recorder.snapshot();
        let kept = snapshot.samples.len() as u64 / 2;
        let first = 20_000 - kept;
        assert_eq!(snapshot.samples[0], first as f32, "oldest kept frame first");
        assert_eq!(
            *snapshot.samples.last().unwrap(),
            -19_999.0,
            "newest frame last"
        );
        assert!(kept > 5_000 && kept < 15_000, "kept {kept}");
        assert_eq!(
            snapshot.events,
            vec![(19_000 - first, 3, [0xb0, 64, 127])],
            "an event from before the kept stretch is left out"
        );
    }

    #[test]
    fn a_capture_is_written_as_float_wav_and_a_readable_midi_listing() {
        let recorder = OutputRecorder::new(1_000);
        recorder.record_event(250, 3, [0x90, 60, 100]);
        record_ramp(&recorder, 1_000);
        let directory =
            std::env::temp_dir().join(format!("rackforge-capture-test-{}", std::process::id()));
        let path = write_recorder_snapshot(&recorder.snapshot(), &directory, "click-test").unwrap();
        let reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.spec().sample_rate, 1_000);
        assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
        assert_eq!(reader.len(), 2_000);
        let listing = std::fs::read_to_string(directory.join("click-test.txt")).unwrap();
        assert!(listing.contains("0.2500"), "{listing}");
        assert!(listing.contains("note on  C4 vel 100 ch 1"), "{listing}");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn the_first_message_sets_the_offset_and_a_held_one_reads_as_its_delay() {
        let mut clock = MidiArrivalClock::default();
        // Arrivals trail the driver's stamps by a constant 3 ms of offset.
        assert_eq!(clock.delay_us(10_000, 13_000), 0);
        assert_eq!(clock.delay_us(20_000, 23_000), 0);
        // Stamped at 30 ms, handed over 180 ms later than the rest. The floor
        // may have crept up by a millisecond per second since the previous
        // message -- 190 µs here -- which is the drift allowance, not error.
        let held = clock.delay_us(30_000, 213_000);
        assert!((179_000..=180_000).contains(&held), "read {held} µs");
        // And the next punctual one is punctual again.
        assert_eq!(clock.delay_us(400_000, 403_000), 0);
    }

    #[test]
    fn clock_drift_between_driver_and_host_is_not_read_as_delay() {
        // 200 parts per million: the host's clock gains 0.2 ms a second on
        // the driver's. Over an hour of playing, a fixed floor would read
        // that as 720 ms of delay on every note.
        let mut clock = MidiArrivalClock::default();
        let mut worst = 0;
        for second in 0..3_600_u64 {
            let stamp = second * 1_000_000;
            let arrival = stamp + 3_000 + second * 200;
            worst = worst.max(clock.delay_us(stamp, arrival));
        }
        assert!(worst < 1_000, "drift read as {worst} µs of delay");
    }

    #[test]
    fn late_midi_is_counted_per_stage_against_its_own_threshold() {
        let telemetry = AudioTelemetry::default();
        telemetry.record_midi_driver_delay(2_000);
        telemetry.record_midi_driver_delay(MIDI_DRIVER_LATE_US + 1);
        assert_eq!(telemetry.midi_driver_late.load(Ordering::Relaxed), 1);

        // A 2.7 ms period: waiting one period, or two, is normal; waiting
        // two periods and ten milliseconds more is not.
        let period_us = 2_667;
        telemetry.record_midi_queue_delay(period_us, period_us);
        telemetry.record_midi_queue_delay(2 * period_us, period_us);
        assert_eq!(telemetry.midi_queue_late.load(Ordering::Relaxed), 0);
        telemetry.record_midi_queue_delay(2 * period_us + MIDI_QUEUE_LATE_EXTRA_US + 1, period_us);
        assert_eq!(telemetry.midi_queue_late.load(Ordering::Relaxed), 1);
        assert_eq!(
            telemetry.midi_queue_window_worst_us.load(Ordering::Relaxed),
            2 * period_us + MIDI_QUEUE_LATE_EXTRA_US + 1
        );
    }

    #[test]
    fn a_punctual_stream_has_no_late_callbacks_and_a_full_period_gap_is_one() {
        // 128 frames at 48 kHz is 2667 µs. Jitter of a quarter period either
        // way is a healthy stream; a whole period more is a buffer the
        // device played without us.
        let telemetry = AudioTelemetry::default();
        telemetry.record_gap(Duration::from_micros(2_667), 128, 48_000);
        telemetry.record_gap(Duration::from_micros(3_300), 128, 48_000);
        telemetry.record_gap(Duration::from_micros(2_000), 128, 48_000);
        assert_eq!(telemetry.snapshot(48_000).late_callbacks, 0);

        telemetry.record_gap(Duration::from_micros(5_334), 128, 48_000);
        assert_eq!(telemetry.snapshot(48_000).late_callbacks, 1);
        let widest = telemetry
            .callback_window_max_gap_permille
            .load(Ordering::Relaxed);
        assert!((1_990..=2_010).contains(&widest), "widest gap {widest}");
    }

    #[test]
    fn a_wasapi_stream_that_wakes_late_but_asks_for_more_frames_is_not_late() {
        // WASAPI asks for whatever the device consumed since the last fill,
        // so a 10 ms wake arrives asking for 480 frames: the time is
        // accounted for, nothing was missed.
        let telemetry = AudioTelemetry::default();
        telemetry.record_gap(Duration::from_millis(10), 480, 48_000);
        telemetry.record_gap(Duration::from_millis(3), 144, 48_000);
        assert_eq!(telemetry.snapshot(48_000).late_callbacks, 0);
    }

    #[test]
    fn a_zero_frame_callback_cannot_be_judged_late() {
        let telemetry = AudioTelemetry::default();
        telemetry.record_gap(Duration::from_secs(1), 0, 48_000);
        telemetry.record_gap(Duration::from_secs(1), 128, 0);
        assert_eq!(telemetry.snapshot(48_000).late_callbacks, 0);
    }

    #[test]
    fn midi_disconnect_releases_sustain_before_all_notes() {
        let (sender, receiver) = mpsc::sync_channel(64);
        let telemetry = AudioTelemetry::default();
        let source = stable_midi_source_key("Lost keyboard");
        release_held_notes(&sender, &telemetry, source);
        let packets = receiver.try_iter().collect::<Vec<_>>();
        assert_eq!(packets.len(), 32);
        assert!(packets.iter().all(|packet| packet.source == source));
        for (channel, pair) in packets.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(pair[0].data, [0xb0 | channel as u8, 64, 0]);
            assert_eq!(pair[1].data, [0xb0 | channel as u8, 123, 0]);
        }
        assert_eq!(telemetry.midi_panic_count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn midi_runtime_key_is_derived_from_persistent_identity() {
        let name = "KL Essential 61 mk3 MIDI";
        let id = stable_midi_source_id(name).unwrap();
        assert_eq!(
            stable_midi_source_key(name),
            stable_midi_source_key_from_id(&id)
        );
        assert_ne!(
            stable_midi_source_key(name),
            stable_midi_source_key("Other keyboard")
        );
    }
}
