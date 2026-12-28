# RackForge Web at 64 frames

## Results

| Configuration | Runs | Blocks | Excluded | Mean us | Worst phase p99 us | Peak us | Over budget | Worker timeouts | Deferred |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Web baseline (baseweb) | 2 | 60049 | 1140 | 497 | 910 | 2099 | 32 | 36 | 128 |
| Web transfer changes only (afterweb) | 2 | 60043 | 1677 | 544 | 975 | 2035 | 48 | 51 | 99 |
| Web sequential control (serialweb) | 1 | 30033 | 266 | 714 | 1325 | 4285 | 109 | n/a | n/a |
| Web final (finalweb 1–2) | 2 | 60045 | 259 | 443 | 810 | 2635 | 10 | 25 | 82 |
| Desktop RF-ASIO KS (verified64) | 3 | 90146 | n/a | — | — | 960 | 0 | — | — |

The first two final runs finished before a concurrent build started.
In these runs, 10 of 59,786 timed callbacks exceeded budget, compared
with 32 of 58,909 at baseline. Means are weighted from rounded per-phase
averages. The worst valid peak increased, during sustain in the second run.
Desktop had one driver overload and one late callback across the three
reference runs. Neither metric has an exact counterpart in this Web test.

The Web changes reuse memory views for worklet and worker transfers, skip
a wakeup on a polled counter and let the Rust host borrow the active ID
and iterate the effect chain directly. The intermediate changes alone
showed no consistent improvement. The short runs, differences in clock
coverage and uncontrolled background activity limit causal conclusions.
Keep four workers on this system. Sequential dense chords averaged 918 us,
compared with 487 and 519 us in the two final parallel runs.

### Concurrent system load

All runs are retained in the CSV. A concurrent release build started at
01:54:20 during finalweb 3, which finished at 01:54:47. That run had 490
observed overruns, 670 worker timeouts and 1,936 deferrals. The clock lost
7,518 of 30,017 samples. The largest observed peak (3,729 us) occurred
during chords, before the worst contention in sustain and dense chords.

Repeatweb ran after the compiler exited, while other CPU-intensive tests
were active. The system CPU sampler added for this repeat reported 100%
busy in every phase (rounded host-wide average between reports, including
setup and pauses). There were 2,558 worker timeouts and 14,821 deferrals.
The clock excluded 12,946 of 30,014 samples, with 1,243 over budget among
the remaining samples. A further check (checkweb) still saw 74–100%
system load across phases, 319 timeouts, 2,081 deferrals and 174 observed
overruns with 8,688 of 30,027 timings excluded. All three runs with
concurrent system load are reported separately.
Expect unreliable audio at 64 frames under such contention.

## Workload

The test loads the release WASI host and the built AudioWorklet and render
workers in Chrome 159.0.8154.113 on Windows. Chrome runs headless and muted
with a temporary profile. The local page supplies cross-origin isolation.
It runs the actual audio engine without the full React interface, physical
MIDI, browser extensions or a physical loopback. No musical files are shipped.

The input is the disposable root used in the
[Desktop study](../../platforms/windows/rf-asio/desktop-dsp.md). The browser
receives the same Concert Grand 0.171.45 and RF-Reverb 0.2.0 packages using
their WASM components. Desktop used native components. The harness maps the
active PLAY instance to the browser namespace and copies the piano resume
state, master level (60/1000), pan and effect chain. It checks the live snapshot
for concert-227 and sala_calida before playing. Other instruments and the
performance library are omitted.

The sequence follows [Desktop's test](../../tools/test-rf-asio-dsp.mjs):
4 seconds idle, then 12 seconds each of four-note chords, eight-note chords
with sustain and twelve-note chords with sustain. Each run sends 576 note-ons.
Web sends MIDI over the worklet port and polls the meter twice per second.
The page checks for finite, unclipped output and nonzero signal in each
musical phase. It does not validate individual notes by ear.

## Measurement

64 frames at 48 kHz allow 1,333.33 microseconds per block. The test wraps
the built processor's process call, including render, worker waits, output
copy and worklet bookkeeping. The peak scan runs outside that interval.
A separate busy worker publishes a microsecond clock via shared memory
during the test only. This consumes CPU and adds contention. A zero reading
or a clock update gap above 100 microseconds during a measurement excludes
the block from the timing distribution. Exclusions can disproportionately
affect slow blocks. Peaks and over-budget counts are estimates among valid
samples. They cannot establish glitch-free playback.

The [phase data](web-dsp-64.csv) reports times in microseconds. Blocks
includes all callbacks. Stale counts excluded timings. Pool counts dispatched
blocks. Misses counts timeouts waiting for units, and deferred counts calls
where previous workers had yet to acknowledge completion. These two counters
include callbacks with invalid timestamps. Sampling counters independently
can shift a block across phase boundaries. Neither counter measures device
underruns. Browser callbacks may be batched within one hardware period.

Desktop numbers come from the three verified64 runs in the
[RF-ASIO measurements](../../platforms/windows/rf-asio/optimization64.csv).
Desktop measured engine render time in one-second windows. The Web percentiles
cover a complete phase. Use the comparison to evaluate headroom, with those
differences in mind. No physical input-to-output latency was measured.

## Reproduction

From the repository root with Node 24, web dependencies, Rust wasm32-wasip1
and clang available, use PowerShell. The root must contain the Desktop test
checkpoint, the piano resume file and one installed version of each package.

```powershell
cargo build --locked --release --target wasm32-wasip1 -p rackforge-browser
Push-Location web
try {
    $env:VITE_RACKFORGE_BROWSER_HOST = '1'
    pnpm build
} finally {
    Remove-Item Env:VITE_RACKFORGE_BROWSER_HOST
    Pop-Location
}
$chrome = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
node tools/test-web-dsp.mjs target/rf-asio/session-test $chrome 3 parallel
node tools/test-web-dsp.mjs target/rf-asio/session-test $chrome 1 serial
```

Serial mode declines the pool request while retaining the isolated measurement
clock. This tests sequential DSP without reproducing a non-isolated browser's
clock precision or page environment. No test instrumentation is bundled with
the application.
