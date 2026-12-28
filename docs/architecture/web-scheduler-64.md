# Web worker scheduling at 64 frames

The reference is commit `abf2e1d8`. Use the same [Web DSP setup](web-dsp-64.md)
with 48 kHz, Concert Grand concert-227 and RF-Reverb sala_calida. Each full
pass sends 576 note-ons and uses four workers. The [phase CSV](web-scheduler-64.csv)
includes exploratory runs and the discarded experiment.

## Changes

Workers check the sequence before entering Atomics.wait. The compare inside
wait still guards the handoff, and the worker rechecks its epoch after waking.
An empty plan leaves workers asleep and needs no
acknowledgements. For unfinished blocks it retains batches of 1024 polls.
A final DONE read catches a completion
that raced the clock check. This may reduce reported misses independently of
actual speed. The worklet never parks and the DSP budget is unchanged.

## How to repeat

After building the browser host and UI as in the setup above, run these
commands from the repository root. Use Node 24 with a disposable session
root and an installed Chrome binary.

```powershell
$chrome = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
node tools/test-web-dsp.mjs target/rf-asio/session-test $chrome 2 paired
node tools/test-web-dsp.mjs target/rf-asio/session-test $chrome 1 parallel
```

Paired mode alternates the reference collector and the new collector every
500 ms. It reverses the order in the second run so each policy sees each
chord position. Both share the same current workers, piano state, MIDI stream
and worklet. The worker-side sequence check is common to both halves. A block
in progress may straddle a switch. The phase CPU estimate applies to both
halves. To compare complete bundles, RF_DSP_ASSETS can point to a saved
assets directory with the same worker layout and host ABI.

The probe wraps the built worklet's WASM imports only in the test server.
Pool timing spans commit through collection, including worker DSP, wakeup
and scheduling. It excludes calls without a measurable dispatch. PoolTimed
counts valid intervals. PoolP99 and poolMax are in microseconds. The full
block also includes the serial instrument stages, reverb and output transfer.
Over counts valid block times above 1,333 microseconds. Stale counts invalid
timer readings, including gaps over 100 microseconds in the clock worker.
The independent timeout and deferral counters cover all blocks. One timeout
can defer multiple subsequent callbacks. These counters do not measure
physical glitches or round-trip latency.

## Experiments

- schedBase and schedOld1 used the original bundle. schedPoll1 and schedPoll2
  tried bounded polling on the four workers after each block with a cooldown
  after misses. Machine load varied widely between runs.
- schedPairs alternated worker parking (park) and that polling experiment
  (adaptive). Polling raised timeouts from 873 to 922 and deferrals from
  3,530 to 4,044. The worker polling experiment was removed.
- schedCollect, schedCheck and schedRepeat compare the original collector
  (original) with the experimental Atomics.pause hint and deadline recheck
  (adaptive). schedFinal ran that experiment continuously. This experiment
  used a batch of 64 polls with the hint, which Chrome supported.
- schedRelease compares the original collector to a variant that read DONE
  before starting the deadline and used nested polling loops (adaptive).
  Both used the worker sequence check and empty-plan bypass. This variant
  had more budget overruns and was discarded.
- schedVerified uses the retained worker changes and original polling cadence,
  including a completion recheck on timeout. It is a continuous run.

## Collector comparison

Each pair below includes two 40-second passes with the order reversed.
Each policy receives 576 note-ons across the pair. Pool peak is the
maximum observed dispatch-to-collection interval, including worker DSP.
All peak values are in microseconds.

| Pair | Collector | Timeouts | Deferred | Over budget | Pool peak | Block peak | Invalid / total |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| schedCollect | Original | 521 | 3180 | 421 | 2009 | 2559 | 12027 / 29986 |
| schedCollect | New | 479 | 3227 | 380 | 2005 | 2770 | 12209 / 30069 |
| schedCheck | Original | 1257 | 3422 | 616 | 2065 | 2524 | 4690 / 30004 |
| schedCheck | New | 1263 | 3478 | 638 | 2000 | 2485 | 4579 / 30065 |
| schedRepeat | Original | 78 | 242 | 62 | 1950 | 2185 | 678 / 29992 |
| schedRepeat | New | 72 | 264 | 64 | 1990 | 2404 | 569 / 30060 |
| schedRelease | Original | 21 | 77 | 11 | 1775 | 2315 | 388 / 30051 |
| schedRelease | Nested | 32 | 89 | 32 | 1885 | 2329 | 419 / 30006 |

The first two experiments included periods of 100% machine load. During
schedRepeat the phase readings were 37–51%. The CPU spin hint had mixed
results even at lower load and was discarded. The test clock consumes CPU
and may miss precisely the periods of greatest contention. The figures
cannot establish a physical latency or guarantee dropout-free playback.

## Retained version

In schedVerified, 236 of 27,037 valid block timings exceeded budget. The
clock excluded 2,995 of 30,032 callbacks. The pool timed out 338 times
and deferred 1,247 blocks. The largest measured pool interval was 2,000 us
and the largest complete block was 2,604 us. The dense phase coincided
with 77% machine utilization, up from 36% during sustain. That phase alone
accounted for 224 overruns and 2,746 excluded timings. This run does not
establish a reduction in peak time against the reference. The retained
changes avoid unnecessary waits and handle races without adding spin time
or changing the audio buffer. Stable 64-frame operation remains unverified.
