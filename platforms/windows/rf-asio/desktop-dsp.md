# RF-ASIO in RackForge Desktop

RF-ASIO was registered in the x64 ASIO and COM registry views and loaded by
Desktop from Program Files. The installed DLL matched the packaged SHA-256
`FE8ADBB8155CC8CDD7CACFDF3AFC3CFC9B1EC949D33E62E40DC26F009D74AC8F`.
Desktop reported ASIO, RF-ASIO, 48 kHz and stereo after each settings change.
The test used KS WaveRT and Realtek Digital Output.

## Musical load

A separate Desktop root restored the PLAY session with Concert Grand
`concert-227` and RF-Reverb `sala_calida` enabled. Master level was 60/1000
and capture and physical MIDI were disabled. The [test script](../../../tools/test-rf-asio-dsp.mjs)
sent virtual MIDI to the local WebSocket. Each run contained four seconds
without new notes, then three 12-second exercises with 4, 8 and 12 notes
per attack, the latter two with sustain. Six runs produced 3,456 note-ons.

| ASIO frames | Runs | KS estimate (ms) | Mean musical load (%) by run | Callback overruns | Late callbacks | Driver overloads |
| ---: | ---: | ---: | --- | ---: | ---: | ---: |
| 32 | 1 | 1.33 | 21.3 | 6 | 0 | 12 |
| 64 | 2 | 2.00 | 20.1, 19.7 | 1 | 0 | 1 |
| 128 | 2 | 3.33 | 18.9, 15.7 | 0 | 1 | 1 |
| 256 | 1 | 6.00 | 16.3 | 0 | 0 | 0 |

[Phase data](dsp-results.csv) uses Desktop's audio_health counter deltas
within each phase. The percentages sample the callback budget about twice
per second and exclude idle. Concurrent UI polling can reset a sampling
window. The buffer size comes from active stream settings. Cumulative
counters are independent of polling windows. The three warning columns
can overlap and must not be added together. Stream opens and settling were
excluded. The smaller settings already showed 4–6 missed deadlines before
each test began. There were no reported stream errors, silenced blocks,
MIDI drops, driver resyncs or skipped ASIO buffer positions during the tests.
Desktop logged one unspecified shutdown warning and released the endpoint.

## Timing evidence

The driver estimate is one WaveRT half-buffer plus the 32-frame FIFO.
The 15-second rolling recorder produced finite, non-clipping stereo output
in each run. In a separate 128-frame test, three isolated C4 strikes at
velocity 90 crossed 1% of their first 100 ms peak six samples (0.125 ms)
after the engine's event stamp. That is a piano attack measurement inside
the rendered block. It excludes MIDI transport, time waiting for a callback,
the output queue, converters and speakers. No physical loopback was attached
for this test.

## Repeating the test

Use a disposable Desktop root with PLAY active and master at or below
100/1000. Select RF-ASIO and verify the output, mode and buffer. With
Node supporting WebSocket, run `node tools/test-rf-asio-dsp.mjs PORT`
using Desktop's local web port. The script prints JSON lines and asks
Desktop to save its rolling WAV and MIDI listing under that root's captures
directory. Allow tails to fade before repeating. The user's normal root
and audio preferences are independent of the test root.

## 64-frame investigation

The updated x64 DLL installed in Program Files has SHA-256
`E6FE400584984287C71A9D29A9077DF3B4A13646D57FC10B3D3EC834E14195DF`.
The same output, 48 kHz, 64 frames (1,333 microseconds per block),
32-frame hardware FIFO and PLAY program were used throughout. The driver
estimate remains 2 ms for output. See [individual runs](optimization64.csv).

| Driver and worker count | Runs | Render misses | Driver alerts | Late callbacks | Worst render (us) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original, automatic (8) | 2 | 1 | 1 | 0 | 1567 |
| Original, 4 | 2 | 2 | 3 | 3 | 1912 |
| Original, serial | 1 | 47 | 48 | 1 | 1912 |
| Mapped position, automatic (8) | 3 | 0 | 1 | 1 | 960 |

On the baseline spike, the measured plugin stages individually stayed
under 273 us. The parallel path waits for workers to acknowledge the
render epoch. Scheduling or synchronization delays could explain the
remaining time. Identifying the specific thread would require a scheduler
trace. Changing worker count alone did not eliminate the spikes.

The updated KS path reads the mapped WaveRT play cursor when available.
The third run had a late callback and an overload despite the render
staying within budget. The stream trace also shows a repeated buffer
half and a 2354 us maximum wake gap. The counters cannot establish event
ordering or prove an audible dropout. Runs are short and the baseline
also had a clean pass, so these numbers cannot establish a failure rate.

The CSV uses phase deltas and the one-second render summaries emitted
during each test. Window boundaries can differ by a block of telemetry.
The maximum p99 is the largest per-window p99. Each complete run had
576 note-ons and a finite, non-silent, unclipped floating-point capture.
Startup and teardown are outside the musical workload.

### Startup and rejected PLAY warmup

In the first three seconds of the mapped run, five packets exceeded
budget. The host callback peaked at 4383 us, cursor access at 12 us
and delivery at 3 us. Desktop attributed all five misses to slot 0
begin, where Concert Grand prepares the block. That path can retune
or rebuild the piano. This trace does not identify the exact function.

A separate release build ran one silent parallel block after restoring
PLAY, before opening the device. It still missed five startup deadlines
(host peak 4837 us). During the two subsequent musical runs it recorded
one render miss (2213 us), two driver alerts and two late callbacks
combined. The warmup was removed. The experimental process required
forced termination after the stream stopped. The distributed Desktop
executable was left unchanged.

Run prefixes in the CSV are baseline64 (original), workers4 and serial64
(worker controls), verified64 (installed update), and warm64 (discarded
Desktop experiment). No physical loopback was measured.
