# RF-ASIO for Windows

Research and proposed prototype, based on RackForge `eff94343` and
[KoordASIO at c87f3ef](https://github.com/kormix-io/KoordASIO/tree/c87f3efa53cc5b80fd08474f50f1373bdfd7c2e7).
The [Windows x64 prototype](../../platforms/windows/rf-asio/README.md)
implements playback. Its probe reports software timings only. Physical
loopback measurements and validation under musical load are pending.

## What the driver would add

RF-ASIO would let RackForge and other ASIO hosts address a Windows audio
endpoint through the same configurable driver. This could help musicians
whose interface ships without an ASIO driver. RackForge already offers
WASAPI directly. Keep that path as the baseline and keep vendor ASIO
drivers selectable. An extra adapter alone gives no latency guarantee.

Current playback path

~~~text
RackForge Desktop or another ASIO host
  -> RF-ASIO.dll (in-process COM server, IASIO)
  -> shared packet writer (platform-independent C++17)
  -> WASAPI (IAudioClient / IAudioClient3) or KS (WaveRT / WaveCyclic)
  -> selected Windows playback endpoint
~~~

The driver runs independently of the RackForge engine. A separate optional
RF-ASIO-PA.dll retains the original WASAPI-only PortAudio path for
[comparisons](../../platforms/windows/rf-asio/comparison.md).
This design targets physical playback. Routing audio between applications
would require a separate transport and clock design.

## Platform boundary

The [packet writer](../../platforms/audio/packet_writer.h) only knows about
planar float blocks, interleaved PCM formats and frame counts. The client
owns device handles, scheduling and the lifetime of each rendered block.
Windows supplies the IASIO callback and the playback thread. Linux keeps its
existing ALSA device layer and Rust audio contracts. The portable writer
can be tested independently of both drivers on Linux with
`cmake -S platforms/audio -B target/audio-tests`, then
`cmake --build target/audio-tests` and `ctest --test-dir target/audio-tests`.
There is no Linux ASIO emulation or connection to the Rust ALSA loop yet.

## What KoordASIO does

Paths below refer to the pinned checkout. The driver retains FlexASIO names
internally. Start in `src/flexasio/FlexASIO/`.

| Area | Code to read | Behavior relevant to RF-ASIO |
| --- | --- | --- |
| Discovery | `flexasio.rgs`, `comdll.cpp`, `cflexasio.cpp` | The ASIO registry entry points to a COM class. Windows loads the DLL into the host process. Use a unique CLSID, ProgID and ASIO key so both drivers can coexist. |
| Format negotiation | `flexasio.cpp` lines 582–628 | Separate input and output flags control exclusive access, channel masks, explicit formats and automatic conversion. Shared mode may convert rates. |
| Stream lifetime | `flexasio.cpp` lines 730–990 | Buffer preparation and running state have separate lifetimes. The driver may need to estimate latency before buffers exist. |
| Audio callback | `flexasio.cpp` lines 1052–1117 | Input is copied to ASIO buffers. The host renders through `bufferSwitch` or `bufferSwitchTimeInfo`. The driver copies output back to PortAudio and alternates two buffer indices. |
| Configuration | `config.cpp`, `flexasio.cpp` lines 1177–1179, `src/kdasioconfig/configmodel.cpp` | A separate Qt/QML panel saves `~/.KoordASIO.toml` with QSaveFile. The driver watches for changes and requests a reset when supported. |
| Packaging | `src/CMakeLists.txt`, `src/installer.in.iss` | CMake builds the dependencies. The installer supports x86 and x64 hosts with separate DLLs. |

Two timing details deserve explicit tests. Without host support for
`outputReady`, KoordASIO adds a block to reported output latency. With
support, it can wait for the host to signal readiness. Its stop path wakes
that wait even when the last signal never arrives. At 48 kHz, 128 frames
represent 2.67 ms per block. Hardware, conversion and queueing add time.

## Integration with RackForge

- [Desktop audio](../../apps/rackforge-desktop/src/desktop_audio.rs) already
  enumerates ASIO through CPAL, opens the control panel and reads dropout
  counts. Select driver family `ASIO` and device `RF-ASIO` through that
  inventory. Avoid a second ASIO host implementation.
- [The local asio-sys fork](../../vendor/asio-sys/src/bindings/mod.rs)
  probes `ASIOOutputReady` and handles `kAsioOverload`, `kAsioResyncRequest`
  and `kAsioResetRequest`. KoordASIO logs PortAudio underflow and overflow
  flags in the callback. RF-ASIO should count these events and report a
  supported overload once per affected callback. Reserve resync for actual
  loss of synchronization. Test with a host that declines each message.
- [Desktop recovery](../../apps/rackforge-desktop/src/main.rs) already
  reopens the stream on a driver reset. Validate and atomically save a
  separate RF-ASIO configuration. Request one reset per effective change.
  If refused, retain the active configuration until the next open.
- Follow [device selection policy](audio-devices.md). KoordASIO can fall
  back to Windows defaults when a pinned endpoint disappears. Keep a
  missing explicit selection pending in RF-ASIO. Follow the Windows default
  output only when selected. Start with capture disabled and never silently
  substitute another microphone.

## Original experiment and acceptance criteria

1. Build an independent x64 C++ DLL with a WASAPI-only PortAudio backend.
   Start with shared stereo float32 output, 48 kHz and 128 frames. Expose
   only implemented formats and sizes. Preallocate buffers before starting.
   Keep allocation, file operations and UI work outside the audio callback.
2. Test installation alongside KoordASIO in an isolated Windows environment.
   Verify enumeration, open, start, stop, dispose, reopen and uninstall.
   Confirm uninstall leaves other ASIO keys intact. Exercise the same
   lifecycle with the reference project's `src/ASIOTest` and RackForge.
3. With Desktop closed, run
   `cargo run -p rackforge-desktop --example audio_probe` to exercise all
   outputs. The existing [asio_open example](../../apps/rackforge-desktop/examples/asio_open.rs)
   filters for Focusrite. Parameterize its device selector before using
   it for RF-ASIO. Check silent output on unused channels, alternating
   buffer indices, monotonic sample positions and shutdown during a callback.
4. Add exclusive mode and test 44.1 and 48 kHz at 64, 128 and 256 frames.
   Record requested and actual periods, reported latency, callback jitter,
   CPU load and dropouts over ten minutes per supported combination. Check
   explicit failure on a busy endpoint or unsupported format. Repeat on
   direct WASAPI and KoordASIO with identical hardware, workload and mode
   where available. Measure physical latency with a loopback cable and
   fixed reference capture path. Record the capture contribution separately.
5. Test endpoint removal, reconnection, repeated configuration saves and
   an intentionally delayed host. Require clean recovery or a visible error,
   no unexpected device substitution and no hangs. Add opt-in duplex on one
   interface before considering devices with independent clocks.

The native prototype is now the default build. The x64 package includes a
standalone panel so users can recover if a selected endpoint becomes unavailable.

## Source and distribution review

The reference checkout is separate from RackForge. KoordASIO's
[LICENSE.txt](https://github.com/kormix-io/KoordASIO/blob/c87f3efa53cc5b80fd08474f50f1373bdfd7c2e7/LICENSE.txt)
limits its MIT notice to FlexASIO itself and identifies separate SDK and
trademark terms. Its pinned `src/dechamps_ASIOUtil/CMakeLists.txt` fetches
ASIO SDK 2.3.3 during configuration. Before reusing code or shipping a
binary, inventory the exact SDK, panel, dependencies and notices, review
the proposed RF-ASIO name, and document the chosen distribution terms.
