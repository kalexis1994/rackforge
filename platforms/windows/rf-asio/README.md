# RF-ASIO playback prototype

Windows x64, C++17, native WASAPI or WDM Kernel Streaming, two ASIO float32 outputs. The host must
complete rendering synchronously when called with ASIOTrue. No capture,
hotplug recovery or support for deferred rendering yet.
The [design notes](../../../docs/architecture/rf-asio.md) cover the reference
driver and the intended acceptance tests.

## RackForge Desktop

The Windows desktop build stages RF-ASIO beside the executable. To build
only that directory run `./tools/build-rf-asio.ps1` with CPAL_ASIO_DIR set.
In the packaged directory run `./register.ps1` once in elevated x64
PowerShell with all hosts closed. Open `rf-asio-settings.exe` to choose
the output and backend, then select **ASIO → RF-ASIO** in RackForge.
The driver's panel requests an ASIO reset after a change. If the host
declines, reopen the driver. If a pinned endpoint disappears or KS fails
to open, use the standalone settings app to recover. Preferences are saved
per user under `HKCU\Software\RackForge\RF-ASIO`. Building never registers
the driver. Run `./register.ps1 -Uninstall` to unregister it.

## Build and test without installation

Use x64 PowerShell at the repository root, VS 2022 C++ Build Tools, CMake
and an existing ASIO SDK. Set CPAL_ASIO_DIR to the SDK root containing
common/iasiodrv.h. The default build uses only Windows audio APIs.
The optional comparison build adds the PortAudio revision used by KoordASIO.

~~~powershell
cmake -S platforms/windows/rf-asio -B target/rf-asio -G "Visual Studio 17 2022" -A x64
cmake --build target/rf-asio --config Release --parallel 4
ctest --test-dir target/rf-asio -C Release --output-on-failure
$bin = "$PWD/target/rf-asio/Release"
& "$bin/rf-probe.exe" --list
& "$bin/rf-probe.exe" "$bin/RF-ASIO.dll" 64 48000 5000
~~~

CTest checks COM activation and rendering across mismatched packet sizes,
including channel ordering, silence and PCM conversion. The last command
opens the default output and writes silence. Arguments are ASIO frames,
sample rate and duration in milliseconds. The probe checks alternating
buffer indices, sample position and monotonic timestamps.

Native exclusive mode requests the ASIO duration, reads back the actual
endpoint buffer and retries alignment on a fresh client if necessary.
Shared mode tries IAudioClient3 at the minimum engine period, then classic
shared WASAPI with conversion. The MMCSS Pro Audio thread fills the endpoint
directly, retaining the unconsumed portion of the current ASIO buffer across
events. The native ASIO latency estimate uses endpoint capacity. The probe
prints the separate GetStreamLatency value and device minimum. Neither
measures physical output latency.

## Low latency

Close other playback clients before exclusive tests. Set the variables in
the shell launching the probe or RackForge. They are read at driver init.
Shared mode is the default. Exclusive mode never falls back to shared.
For a specific output, set RF_ASIO_ENDPOINT to the complete ID printed by
--list, including both pairs of braces. An unknown ID fails initialization.

~~~powershell
$env:RF_ASIO_EXCLUSIVE = '1'
foreach ($size in 128,64,32) {
    & "$bin/rf-probe.exe" "$bin/RF-ASIO.dll" $size 48000 10000
}
~~~

Start with 64 frames at 48 kHz. Supported requests are powers of two from
32 through 2048 and device-supported rates among 44100, 48000 and 96000 Hz.
Exclusive endpoints that reject stereo are retried at their native channel
count up to eight channels. Only the front pair receives audio.

## Experimental Kernel Streaming

Set RF_ASIO_BACKEND to `ks` or select Kernel Streaming in the panel.
The driver maps the selected endpoint to its physical KS filter and requires
one unambiguous render pin. WaveRT uses two notification regions in a mapped
buffer. WaveCyclic maintains two asynchronous writes and batches sub-millisecond
blocks to avoid forcing the same cadence on the USB stack. Both operate
exclusively. A busy pin or an unsupported format fails opening the stream.
Close other clients or switch to WASAPI if the driver reports 0x800705AA.

Process environment selections override saved preferences. To compare with
WASAPI set RF_ASIO_BACKEND to `wasapi` and RF_ASIO_EXCLUSIVE to `1` or `0`.
When using an override, specify RF_ASIO_ENDPOINT explicitly to pin an output.
Otherwise the probe uses the default device. Start a fresh shell without
overrides to use panel settings.

## Compare the three backends

~~~powershell
cmake -S platforms/windows/rf-asio -B target/rf-asio -DRF_COMPARE_PORTAUDIO=ON
cmake --build target/rf-asio --config Release --parallel 4
./platforms/windows/rf-asio/compare.ps1 -Frames 32,64,128 -Rates 48000 -Duration 3500 -IncludeKS
./platforms/windows/rf-asio/compare.ps1 -Frames 64 -Shared -Duration 3000
~~~

For offline builds add `-DPORTAUDIO_SOURCE="$PWD/../KoordASIO/src/portaudio"`
to the configure command. Use `-Endpoint` with the ID from --list to pin
both runs to the same output. The two DLLs implement the same COM class.
The probe loads them directly in separate processes. Only install the native
DLL. Set RF_COMPARE_PORTAUDIO back to OFF to disable the comparison target.

See [local comparison results](comparison.md) for timing data and limitations.

## Optional system registration

Close all hosts. From elevated x64 PowerShell, run
`./platforms/windows/rf-asio/register.ps1` to copy the Release DLL into
Program Files and register its x64 COM and ASIO keys. Use `-WhatIf` to
preview or `-Uninstall` to remove it. Re-run after rebuilding. This is an
unsigned development build. Review SDK and naming terms before distribution.

From the configured development shell with Desktop closed, run
`cargo run -p rackforge-desktop --example asio_open -- RF-ASIO 64`.
In Desktop select ASIO and RF-ASIO. Restart the host after changing the
environment. To return to shared mode set RF_ASIO_EXCLUSIVE to 0.

### KS diagnostics

Set `RF_ASIO_TRACE=1` in the host environment before opening RF-ASIO.
Redirect standard error to a file. On stop, `RF_ASIO_KS` reports the
first three seconds separately from the rest of the stream. Check
`mapped=1` for direct WaveRT position reads. Unsupported register formats
fall back to the KS position query. Times are in microseconds. Host time
includes the ASIO callback, delivery covers remaining packet work, and
the gap measures the interval between packet starts. The live window
includes any shutdown work before the stream stops. Compare with
[Desktop phase counters](desktop-dsp.md) when diagnosing musical glitches.
