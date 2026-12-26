# RackForge 1.0 architecture and reliability review

Baseline [fc83dbda](https://github.com/kalexis1994/rackforge/tree/fc83dbda52610dda0bdf794e1e572bae7c6a0a15) · [PR 158](https://github.com/kalexis1994/rackforge/pull/158) · Stage 1

**Recommendation — keep the release candidate open.** Windows session recovery fails a reproducible interruption test. The audio engine and UI also need agreement on what a successful Live change means and what happens when an instrument stops responding. Preserve the existing API crates and the separation between musical intent, surface layout and device transport. Address failure semantics before moving large amounts of code.

This is a review of the host workspace. It covers the architecture of all 41 Cargo members, the web client and packaging, with deeper source tracing of the Windows performance path. External instruments, firmware and controller repositories are consumers at the boundary. This review does not certify their DSP, audit every line, or qualify physical devices. The proposed release scope and thresholds below require product approval.

**Stage 2 follow-up.** The [recovery implementation and rehearsal](session-recovery.md) supersede the original Windows R1 result below. The interruption regression now passes. Isolated Desktop program installation covers failed program saves. [Stage 3](live-performance.md#desktop-activation-and-cancellation) covers Desktop rack cancellation and lost replies. Desktop stages active edits under the undo journal and restores documents on audio rejection. Windows testing covered RF-Concert Grand through RF-Rig Ambient Wash, RF-Organ, sustained changes and one physical Arturia disconnect with a held organ note. The player heard the note release and played again after reconnect without restarting Desktop. The same rack and MIDI source returned. The WASAPI run used approximately 480 frames at 48 kHz. Lower latencies, device loss during the journal decision and failure of the compensating reload still need separate qualification.

## Decision register

P0 blocks the affected release promise. P1 requires evidence or a documented restriction before claiming stage readiness. P2 is engineering debt that can be paid incrementally. A code path is evidence of a mechanism. Its frequency or audible effect requires measurement.

| ID | Priority | Evidence | Responsible area | Release condition |
| --- | --- | --- | --- | --- |
| R1 | P0 | Reproduced on Windows | Core storage | Interrupted replacement recovers committed state |
| R2 | P0 | Desktop fault tests and Windows rehearsal passed, additional device coverage pending | Desktop and session | A timed-out change never silently diverges from the audible rack |
| R3 | P0 for hang survival | Source and published capability | Runtime and parallel render | Demonstrate containment per execution profile or narrow the promise |
| R4 | P0 for merge | CI and local reproduction | Build | Required contracts run to completion on the candidate |
| R5 | P1 | Callback work identified | Audio and sequencer | Bound command cost and measure the render deadline under load |
| R6 | P1 | Loss path identified | MIDI and controller host | Saturation and disconnect leave no held notes or latched sustain |
| R7 | P1 | Multiple projections of the same state | Control, web and SMALL | One trace yields the same sound, header, transport and lights |
| R8 | P1 | Optional inputs and separate distribution paths | Packaging and plugin API | Verify the published bundle, upgrades and rollback offline |
| R9 | P1 | Different host implementations | Platform owners | Publish results by host, backend and feature |
| R10 | P2 | Dependency and change inventory | Maintainers | Extract one tested responsibility at a time |

## Architecture and ownership

| Boundary | Existing design worth keeping | Contract to protect |
| --- | --- | --- |
| Musical state | Session events, performance library, programs and typed control requests | Stable IDs, schema migrations, ordered revisions and one committed active target |
| Audio | Core rack voices, sequencer, DSP, plugin instances and parallel scheduler | Device callback owns the current block. Only prepared changes enter it. Retirement has one owner |
| Instruments | Plugin API, SDK, portable runtime, official native builds, resources and per-instance state | Pin the executable, resource set, state version, parameter IDs and execution profile together |
| Inputs | MIDI API, UMP, profiles, controller packages, catalog, driver host and SMALL MIDI | Preserve source identity and release events. Reset transient state at disconnect |
| Interfaces | Web client, native UI, LITTLE and SMALL runtimes, plugin-declared views | Views project the same sound and expose capability-dependent actions |
| Hosts | Desktop, Linux live engine, Android, browser, web service and VST3 | Adapters implement a stated subset. Each real-time backend needs its own evidence |
| Distribution | Startup, repository, store, resource host, updater and platform services | A failed install must preserve the last usable offline configuration |

### R1 · Windows restart can look like first launch

[SessionCheckpointStore](../../crates/rackforge-core/src/session_checkpoint.rs#L144) serializes stable session context, writes a temporary file, syncs it and calls [replace_file](../../crates/rackforge-core/src/session_checkpoint.rs#L228). The Windows branch moves the old destination aside before publishing the new file. A returned error can trigger rollback. A terminated process cannot execute that rollback. The [reader](../../crates/rackforge-core/src/session_checkpoint.rs#L183) treats a missing primary as an empty first start.

The [disposable probe](../../tools/audit/checkpoint_restart.py) saves Live, prepares a distinct Play checkpoint and models the directory between the two renames. A new store returned `committed=Some(Live), restart=None, backup exists=true`. All three existing module tests passed. The added restart assertion failed. The backup survived. This proves a missed recovery path, without demonstrating irreversible data loss or physical power-loss behavior.

**Fix and test.** Put the regression in the core module. Define a commit point. Prefer a valid committed primary, validate backup schema and session ID when recovery is needed, retain ambiguous evidence and never promote a pending file by freshness alone. Make recovery idempotent. Test fresh install, each write/rename boundary, corrupted primary, wrong identity, stale temporary file, denied access, simultaneous writers and two restarts. Run Windows and Unix separately. Review the similar helpers in [performance](../../crates/rackforge-core/src/performance.rs#L600), [state store](../../crates/rackforge-core/src/state_store.rs#L641) and [storage](../../crates/rackforge-core/src/storage.rs#L538) before sharing a primitive. Their recovery contracts may differ.

### R2 · A late audio command can outlive its caller

[activate_live_target](../../apps/rackforge-desktop/src/main.rs#L6162) resolves the rack and part. It builds the engine, links and mixer before activation. [set_rack](../../apps/rackforge-desktop/src/desktop_audio.rs#L1722) queues a swap and [waits for a reply](../../apps/rackforge-desktop/src/desktop_audio.rs#L2035) for up to three seconds. Timeout drops the receiver. The [consumer](../../apps/rackforge-desktop/src/desktop_audio.rs#L2970) can still replace the rack. Failed reply delivery then drops the retired rack on the render thread. The caller updates staged slots, mixer and session only on success.

Even on success, session events, [synchronous persistence](../../apps/rackforge-desktop/src/main.rs#L6074) and individual pattern launches follow the swap. A rejected binding is logged and the rack can still succeed by design. A slow disk can delay pattern submission. No audible mismatch was induced during this review.

**Fix and test.** Give every prepared transition a generation. Make the block boundary authoritative for activation. Distinguish cancelled, applied and pending reconciliation. Read back the applied generation after a lost reply. Keep bounded retirement storage independent of the reply receiver. Publish the active rack, slot controls and header from that generation. Persist asynchronously in generation order. Make partial pattern launches visible and define their musical launch boundary. Inject a consumer paused beyond three seconds, acknowledgement loss after commit, A→B→C, missing plugin, slow disk and queue saturation. Check actual rendered signal against UI and restart state, including held notes, pedal and effect tails.

### R3 · Plugin failure guarantees depend on execution mode

[Platform parity](../PLATFORM_PARITY.md#L39) declares hang survival on four hosts and explicitly excludes the browser. [Hosted selection](../../crates/rackforge-core/src/hosted.rs#L362) and the [loader](../../crates/rackforge-core/src/loader.rs#L55) allow native in-process execution. Portable guest fuel cannot bound arbitrary native calls. The [parallel coordinator](../../crates/rackforge-core/src/parallel_render.rs#L1099) parks for bounded intervals but waits until remaining jobs and worker epoch acknowledgements both complete. The deadline measurement follows the loop. A worker that never returns can hold that barrier indefinitely. A native call on the coordinator itself can also block.

**Fix and test.** Split the capability by host and runtime in [host capabilities](../../crates/rackforge-host-capabilities/src/lib.rs). Qualify a metered profile first if necessary. Exercise traps, fuel exhaustion, long finite work and a stalled native fixture inside a disposable child process with an external watchdog. Verify the next block, surviving slots, recovery state and bounded shutdown. A test watchdog alone does not provide production isolation. Do not simply abandon a render epoch while workers hold borrowed buffers. A strong native recovery guarantee requires a lifetime-safe isolation boundary or equivalent containment.

### R4 · Build success and contract coverage differ

[Tests and contracts](https://github.com/kalexis1994/rackforge/actions/runs/51875497943/job/160382400786) failed at formatting. Locally `cargo fmt --all -- --check` reproduced one wrapping difference in [the program light test](../../apps/rackforge-desktop/src/web/small/controller/package.rs#L357). Windows x86-64, Linux x86-64, Flatpak, Raspberry Pi ARM64, Android ARM64 and browser demo builds passed. Demo deployment was skipped.

Fix formatting in a separate change and rerun the [workflow](../../.github/workflows/build-main.yml#L99), including downstream Clippy, Wasm/C and parallel execution checks skipped by the failure. Separate quick style checks from expensive behavioral checks so both report results on the same revision. Keep both required. Align [Windows build tooling](../../tools/build-windows-desktop.ps1#L132) with [rust-toolchain.toml](../../rust-toolchain.toml) or explicitly record the supported toolchain matrix.

### R5 · Callback cost grows with control activity

The [desktop render path](../../apps/rackforge-desktop/src/desktop_audio.rs#L2540) consumes [commands](../../apps/rackforge-desktop/src/desktop_audio.rs#L2970) until empty. Capacity 64 limits queued commands at one instant. Producers can refill during the loop. Work includes [saving plugin state into a vector](../../crates/rackforge-core/src/loader.rs#L593), cloning parameter metadata and building [sequencer status](../../crates/rackforge-core/src/sequencer.rs#L1330) with owned lane information. [SMALL transport](../../apps/rackforge-desktop/src/small_controls/actions/live.rs#L24) already limits itself to one pending request and polls at 150 ms intervals. Its lights only need running and recording. [Host actions](../../apps/rackforge-desktop/src/main.rs#L2684) also use synchronous requests.

Start with a compact, versioned transport snapshot for the lights. Cache immutable schemas outside rendering. Bound command work per block, reserve capacity for safety events and coalesce only controls with last-value semantics. Define a coherent capture protocol for mutable plugin state before serializing off-thread. Include heap frees and the last reference to a retired instance in instrumentation.

At 48 kHz and 128 frames the whole block has 2.667 ms. Record callback and worker p50, p99, p99.9, maximum, missed deadlines, device underruns, allocations, frees, queue depth and dropped commands. Compare identical seeded input with SMALL disconnected, static and redrawing at 30 FPS, then repeat during save, program browsing and Live switches. A display frame budget of 33.33 ms says little about an audio block.

### R6 · Release events need an overload policy

[Desktop input](../../apps/rackforge-desktop/src/desktop_audio.rs#L4554) uses bounded channels. Failed MIDI enqueue increments a counter without distinguishing a release from a continuous value. The [loss notification](../../apps/rackforge-desktop/src/desktop_audio.rs#L4488) also uses best-effort delivery. The ordinary MIDI queue holds 4,096 packets and the controller queue 256. This demonstrates an admission risk. It does not establish that every downstream path leaves a stuck voice.

Force each queue full independently while two sources play the same pitch. Inject note-off, zero-velocity note-on, CC64 release, hot unplug and reconnection under a different device index. Assert silence for the lost source within a declared bound, continuity for the other, and no stale pickup or LED state. Check MIDI 1, UMP translation and dedicated surface input separately. Provide per-source recovery outside the saturated queue. Count overflows and recoveries independently. Preserve emergency stop as a last resort.

### R7 · One performance needs consistent projections

[Web gateway](../../web/src/gateway.ts#L129) tracks pending commands and resolves applied revisions against snapshots. [SMALL actions](../../apps/rackforge-desktop/src/small_controls/actions/live.rs) track a negotiated device session, [mixer pickup](../../apps/rackforge-desktop/src/live_mixer/surface.rs) tracks physical crossings, and the driver translates intent into lights and input. These are useful separate responsibilities. Combining cached transport, a new rack and an old controller session is the integration risk.

Record an anonymized event trace containing source, connection generation, command ID, applied revision, target ID, parameter value, displayed title and semantic lights. Replay it against web, SMALL and a fake driver. Verify browsing without activation, failed rack changes, program return, Part and Bank tap versus hold, pad release, transport, pickup after rebinding, stale replies after reconnect and switching Live→Play while the pedal is down. Require correct state on the next acknowledged snapshot. Verify actual light output separately on a physical controller. Preserve the generic plugin menu when custom metadata is absent.

### R8 · Validate the installed product

The [Stage 4 distribution rehearsal](distribution-audit.md) records the first package checks and remaining installation gates.

The [updater](../../crates/rackforge-updater/src/lib.rs) verifies signed metadata and archive size and digest. [Store installation](../../crates/rackforge-store/src/main.rs#L99), resource provisioning and startup selection are separate steps. [Legacy SMALL assets](../../apps/rackforge-desktop/build/plugin_symbols.rs#L13) depend on `RACKFORGE_BUNDLED_PLUGIN_SYMBOLS`. With no entries, the generated lookup returns `None`. [Desktop lookup](../../apps/rackforge-desktop/src/small_symbols.rs#L11) supports installed assets and fallbacks. A build with local sibling packages can mask omissions in distributed editions.

Produce a manifest per edition with host version, toolchain, feature flags, controller package and driver digest, instrument versions, runtime choice, required resources, map revision, SMALL interface and three optical tiers where declared. Exercise release archives on a clean machine without sibling checkouts and with a migrated data directory. Compare all nine instrument Homes, action bindings and program lists with installed metadata, older supported packages and intentional generic fallback. Verify custom maps survive a factory update. Interrupt staging, activation and first startup, then retry offline and roll back. Include a missing resource, unknown parameter ID and incompatible ABI. Treat rollback as unverified until this passes.

### R9 · Qualify hosts independently

| Profile | Evidence and remaining release gate |
| --- | --- |
| Windows Desktop | First proposed reference profile. Run ASIO and the supported system backend separately, including sample-rate changes, reconnect, output replacement and failure to open a device |
| Linux and Pi | [Linux live path](../../crates/rackforge-core/src/live.rs) has separate scheduling and device behavior. Repeat the same performance trace on x86 and ARM under CPU and thermal load. Test Flatpak device permissions separately |
| Android | [Render-ahead worker](../../apps/rackforge-android/native/src/lib.rs#L1089) uses engine synchronization. Measure queue starvation during UI activity, suspend, resume and device removal |
| Browser and web service | [Parity table](../PLATFORM_PARITY.md#L43) lists full rack mixing and isolated editing as planned for the browser. Test reconnect and offline restore independently of the web service. Publish only the proven subset |
| VST3 | [process](../../apps/rackforge-vst3/src/lib.rs#L430) clears output before trying the project lock. Contention can return success with silence. Measure silent blocks during project saves and explicit host state changes. Include this profile separately from the five-column table |

[Existing reliability work](../RELIABILITY.md) includes simulated hotplug, MIDI traces, queue tests and platform procedures. Keep these as fast regression layers. Record hardware, OS, driver, backend, sample rate, buffer size, release hashes and workload for each real-device run. Track unaudited capabilities separately from known omissions.

### R10 · Concentration and change boundaries

The [inventory tool](../../tools/audit/architecture.py) found **41 members, 130 directed local dependency pairs, 626 tracked Rust and TypeScript files and 246,635 physical lines**. Counts include tests and comments. Scope is `apps`, `crates`, `hardware`, `plugins` and `web/src`. Normal declarations include optional and target-specific edges. These figures measure change exposure, not runtime coupling or complexity. Touches count the last 100 non-merge commits without rename tracking.

| Path within its module | Lines | Touches | First seam to protect |
| --- | ---: | ---: | --- |
| surface-runtime/src/lib.rs | 12,168 | 9 | Separate navigation transitions from drawing and input adapters |
| desktop/src/main.rs | 10,006 | 23 | Extract the Live transition protocol after R2 tests |
| core/src/control.rs | 7,244 | 1 | Keep command semantics stable through trace fixtures |
| android/native/src/lib.rs | 6,615 | 3 | Separate lifecycle from render-ahead scheduling |
| desktop/src/desktop_audio.rs | 5,974 | 12 | Separate control admission, rendering and retirement |
| ump/src/midi2_sdk.rs | 5,368 | 0 | Preserve translation fixtures before changing bindings |
| core/src/live.rs | 5,198 | 3 | Share behavior tests across audio backends |
| keylab-bridge/src/main.rs | 4,498 | 4 | Check driver snapshot and package compatibility |
| desktop/src/web.rs | 3,888 | 15 | Separate protocol mapping from host effects |
| browser/src/host.rs | 3,779 | 4 | Test documented capability differences |

Three desktop files account for 19,868 of 27,510 lines in that package. The SMALL plugin navigation tests, top-level SMALL module and pixel renderer changed in 27, 25 and 23 commits respectively. Keep the tests close to the behavior. Prioritize changes where high churn meets state ownership. A workspace-wide split would create unnecessary compatibility work.

## Verification record

Inventory uses committed blobs. Local tests used the existing working tree, including ongoing panel edits in the hosts, APIs, core and web. Those results cannot certify a clean checkout. The checkpoint source was unchanged. No firmware installation, device interaction, audio benchmark or destructive interruption was performed.

| Check | Observed result |
| --- | --- |
| Windows Rust selection | 1,073 passed, 0 failed, 15 ignored across 21 packages. Ignored cases include native and Wasm fixture comparisons, installed plugins and measurements |
| Web | 567 passed across 67 Vitest files. TypeScript build and ESLint with zero warning allowance succeeded |
| Python tooling | 52 tests passed |
| Rust formatting | Failed at the same single location as CI |
| Additional Windows restart contract | 3 existing tests passed, 1 new assertion failed |

### Repeat the checks

Use a Windows MSVC build shell with the desktop prerequisites from [the build script](../../tools/build-windows-desktop.ps1). Local testing used Rust 1.97.1 MSVC via stable, static CRT, ASIO and LLVM, minimal edition, the controller driver and nine local symbol packages. The restart probe uses 1.98.0 MSVC and cached dependencies in offline mode. Run the inventory at the baseline revision to compare counts. The scripts write no user sessions.

```powershell
python -B tools/audit/architecture.py
python -B tools/audit/checkpoint_restart.py
cargo fmt --all -- --check
$env:RUST_MIN_STACK = '16777216'
$packages = 'core controller-host controller-package updater repository store session-api performance-api dsp plugin-runtime plugin-api controller-api small-midi surface-runtime desktop audio-api midi-api resource-host startup ui control-api'
$selection = foreach ($name in $packages.Split(' ')) { '-p'; "rackforge-$name" }
cargo +stable-x86_64-pc-windows-msvc test --locked --no-fail-fast @selection
python -B -m unittest discover -s tools/tests -p "test_*.py"
Push-Location web
node node_modules/vitest/vitest.mjs run --maxWorkers=3
node node_modules/typescript/bin/tsc -b --pretty false
node node_modules/eslint/bin/eslint.js . --max-warnings=0
Pop-Location
```

The probe should return nonzero at this revision with the specific assertion above. Build errors are inconclusive. If the publication protocol changes, update the fault model before claiming recovery.

## Proposed stabilization sequence

1. **Restore the baseline.** Resolve R4, preserve the interrupted state fixture from R1 and add restart tests on Windows CI. Keep unrelated panel development separate. Require a clean candidate and a record of every ignored test.
2. **Make activation observable.** Implement the R2 failure harness before refactoring Desktop. Define the supported execution profiles from R3. Test stale replies and overload with R6 and R7 traces.
3. **Establish the performance envelope.** For each claimed host profile run a deterministic workload, then an eight-hour rehearsal with real audio, repeated rack and program changes, simultaneous control bursts and USB reconnects. Proposed gate for normal load is zero unexplained dropouts, missed releases, stale activations or lost committed state. Fault injection requires bounded recovery and explicit telemetry. Retain raw measurements. Separate device loss from normal-load results.
4. **Rehearse distribution.** Run R8 on exact published candidates, document R9 exclusions and retest a previous supported session offline. Require an explicit pass, restriction or deferred platform decision for every P0 and P1. Start R10 extractions behind established contracts.

## Appendix · Workspace relationships

Names omit the `rackforge-` prefix. Incoming counts distinct local consumers. Outgoing counts declared local dependencies. Paths link to the reviewed packages.

| Member | Incoming | Outgoing |
| --- | ---: | ---: |
| [android-native](../../apps/rackforge-android/native/Cargo.toml) | 0 | 13 |
| [audio-api](../../crates/rackforge-audio-api/Cargo.toml) | 6 | 0 |
| [browser](../../apps/rackforge-browser/Cargo.toml) | 0 | 14 |
| [control-api](../../crates/rackforge-control-api/Cargo.toml) | 8 | 6 |
| [control-profile](../../crates/rackforge-control-profile/Cargo.toml) | 4 | 0 |
| [controller-api](../../crates/rackforge-controller-api/Cargo.toml) | 7 | 2 |
| [controller-arturia-keylab-essential-mk3](../../hardware/keylab-bridge/Cargo.toml) | 3 | 9 |
| [controller-catalog](../../crates/rackforge-controller-catalog/Cargo.toml) | 5 | 3 |
| [controller-host](../../crates/rackforge-controller-host/Cargo.toml) | 0 | 5 |
| [controller-package](../../crates/rackforge-controller-package/Cargo.toml) | 9 | 3 |
| [core](../../crates/rackforge-core/Cargo.toml) | 4 | 11 |
| [demo-synth](../../plugins/demo-synth/Cargo.toml) | 0 | 1 |
| [desktop](../../apps/rackforge-desktop/Cargo.toml) | 0 | 17 |
| [dsp](../../crates/rackforge-dsp/Cargo.toml) | 3 | 0 |
| [gain](../../plugins/gain/Cargo.toml) | 0 | 1 |
| [gain-portable](../../plugins/gain-portable/Cargo.toml) | 0 | 1 |
| [host-capabilities](../../crates/rackforge-host-capabilities/Cargo.toml) | 1 | 0 |
| [midi-api](../../crates/rackforge-midi-api/Cargo.toml) | 10 | 0 |
| [parallel-demo-synth](../../plugins/parallel-demo-synth/Cargo.toml) | 0 | 1 |
| [performance-api](../../crates/rackforge-performance-api/Cargo.toml) | 7 | 1 |
| [platform-api](../../crates/rackforge-platform-api/Cargo.toml) | 5 | 0 |
| [platform-host](../../crates/rackforge-platform-host/Cargo.toml) | 0 | 1 |
| [plugin-api](../../crates/rackforge-plugin-api/Cargo.toml) | 13 | 4 |
| [plugin-runtime](../../crates/rackforge-plugin-runtime/Cargo.toml) | 2 | 1 |
| [plugin-sdk](../../crates/rackforge-plugin-sdk/Cargo.toml) | 4 | 0 |
| [program-api](../../crates/rackforge-program-api/Cargo.toml) | 4 | 0 |
| [repository](../../crates/rackforge-repository/Cargo.toml) | 6 | 1 |
| [resource-api](../../crates/rackforge-resource-api/Cargo.toml) | 4 | 0 |
| [resource-host](../../crates/rackforge-resource-host/Cargo.toml) | 3 | 1 |
| [roland-scva](../../plugins/roland-scva/Cargo.toml) | 0 | 1 |
| [session-api](../../crates/rackforge-session-api/Cargo.toml) | 8 | 5 |
| [small-midi](../../hardware/keylab-bridge/small-midi/Cargo.toml) | 1 | 1 |
| [startup](../../crates/rackforge-startup/Cargo.toml) | 2 | 0 |
| [store](../../crates/rackforge-store/Cargo.toml) | 0 | 3 |
| [surface-api](../../crates/rackforge-surface-api/Cargo.toml) | 3 | 0 |
| [surface-runtime](../../crates/rackforge-surface-runtime/Cargo.toml) | 5 | 10 |
| [ui](../../crates/rackforge-ui/Cargo.toml) | 2 | 0 |
| [ump](../../crates/rackforge-ump/Cargo.toml) | 1 | 0 |
| [updater](../../crates/rackforge-updater/Cargo.toml) | 0 | 2 |
| [vst3](../../apps/rackforge-vst3/Cargo.toml) | 0 | 5 |
| [web](../../apps/rackforge-web/Cargo.toml) | 0 | 7 |
