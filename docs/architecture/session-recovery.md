# Session checkpoint recovery

This document follows [readiness finding R1](v1-readiness.md#r1--windows-restart-can-look-like-first-launch). It covers the session checkpoint used by Desktop, Linux Live and the browser host. Program files, the performance library, controller maps and arbitrary plugin data have their own persistence contracts.

## Reading a session

Call [SessionCheckpointStore::restore](../../crates/rackforge-core/src/session_checkpoint.rs) once per startup. Distribute the returned snapshot to the consumers of mode, instance, selected programs, master settings, Live position, parameter links and Play chains. Each host uses the subset it implements. Repeated calls to individual getters can observe different generations.

The on-disk schema remains version 4. Versions 1 through 4 are accepted. Version 1 has no saved Live position. An absent session has no active mode. A failed read should be reported and kept distinct from a first visit. Desktop waits for Live activation before saving a restored active target. A failed activation leaves the previous checkpoint available for another start until the user makes another edit.

| Files in `sessions/` | Reader outcome | Next explicit save |
| --- | --- | --- |
| Valid `live.main.json` | Primary wins even with a backup or temporary file | Preserve the primary as previous if the payload changed |
| Missing primary with valid `live.main.previous-rackforge-session` | Recover the committed backup, including the legacy Windows gap | Publish the new session while retaining the backup |
| Truncated primary with valid backup | Recover on a JSON syntax or EOF error and flag the recovery | Preserve damaged bytes in `live.main.json.damaged` before replacing the primary |
| Neither committed file exists | First start, even with a pending temporary file | Publish the initial session |
| Foreign session ID, unsupported version, incompatible structure, I/O failure or no usable fallback for damaged data | Report an error | Refuse to overwrite the unreadable state |

Reads never rename files. Repeated restarts see the same backup until a successful save. If a different damaged file is already preserved, saving fails rather than overwriting evidence. A valid primary takes precedence over a stale backup. Keep the entire sessions directory when diagnosing recovery. Never treat a temporary file as proof of a successful save.

## Publishing a session

[Publication](../../crates/rackforge-core/src/session_checkpoint/publication.rs) serializes once before taking the host writer mutex. Cloned handles share a revision watermark. An older snapshot cannot overwrite a newer successful save through those handles. Equal revisions are allowed because some host operations update state without incrementing the revision. A new host lifetime can begin at zero.

Native writers also acquire an exclusive, nonblocking file lock on `live.main.lock`. The file may remain after a normal exit. The OS lock lasts for the open handle. Independent hosts that collide receive a write error. Separately opened applications do not share revision numbers or merge edits. The browser uses its own virtual filesystem without a native file lock.

For a changed valid session, publish the previous bytes to the backup first. Stage each destination in its own sibling temporary file, flush the data, close the handle and rename over the destination. The primary rename is the visibility point. Unix syncs the parent directory after each rename. A subsequent directory sync failure can leave visible data with uncertain durability. The previous Windows protocol removed the primary from its location before installing the replacement. The new publication path never needs that gap.

The performance, state and plugin data stores also use a direct replacement rename. Only session checkpoints implement the recovery table above. No migration or deletion of old backups from those other stores is performed.

## Background saves

[SessionWriter](../../crates/rackforge-core/src/persistence/mod.rs) serves Desktop and the Linux control server. It keeps the newest pending session and one pending audio response per instrument. The host captures stable fields under its existing session lock. Serialization, file locks, checksums, backup rotation and publication happen on the writer. A successful enqueue acknowledges acceptance. Only a completed flush reports the outcome of publication. Windows Desktop polls the flush on coordinated shutdown and waits before rebuilding the audio engine. The browser retains its page-local synchronous checkpoint path.

Desktop requests an audio snapshot after the edit delay and before leaving a dirty instrument. The request captures the plugin, version and program. The writer waits for the audio reply for up to one second. An interrupted reply leaves the previous file intact. New images in `states/live/*.rfresume` carry these identifiers and a digest. An incompatible image cannot override a newly selected program. The previous raw `.rfstate` format is only a fallback when no tagged image exists. Legacy files lack provenance. The actual plugin callback still runs inside the audio engine. Moving disk work off the UI thread does not bound that callback.

On process exit the native control journal covers accepted persistent parameter values. Opaque state still waiting for the debounce, an audio response or publication can be lost. Session metadata and instrument images have separate commit points. Save operations that require immediate confirmation, such as explicit program and library edits, keep their existing synchronous contracts. A rejected audio enqueue does not commit the newly selected program. An audio command accepted and later rejected by the engine still requires the generation protocol from R2.

## Desktop project history

Open **Settings → Recovery** on the local Desktop host. Choose **Back up now**, **Verify**, or **Restore…**. Confirm the selected time and restart Desktop. **Cancel restore** is available until the next start. When normal startup fails, the native error screen also offers the local history, provided the directory can be locked and no installation is already in progress. The web server on the LAN, browser demo and Android host do not advertise or serve this operation.

Automatic snapshots run every 15 minutes while Desktop is open. The other choices are 5, 30 or 60 minutes and Off. An unchanged inventory is skipped. The service rotates only its own marked and verified automatic copies after a new one succeeds. It keeps three of those copies and retains manual and pre-restore copies indefinitely. Budget disk space for full copies including plugin resources. A restore needs space for another staged copy. History lives on the same volume, normally in `.data.recovery` next to `data`. Keep a separate off-device copy for disk failure.

[The Desktop coordinator](../../apps/rackforge-desktop/src/recovery.rs) waits for stable program selection, drains queued instrument and session writes and asks the parameter worker to flush with error reporting. The frame loop polls completion. Verification and copying run in a worker. A failed operation is reported in Settings. When the schedule is enabled a failed capture is retried after a minute.

[Write tracking](../../crates/rackforge-core/src/persistence/changes.rs) covers overlapping edits including show import and program artifacts. A change during capture invalidates the candidate even if the same bytes are subsequently written back. Session and parameter generations cover changes waiting in their queues. The snapshot also requires matching inventories and a valid reference graph, including controller maps and settings. The completed directory is published with one rename.

[The restore journal](../../crates/rackforge-core/src/persistence/project/recovery/activation.rs) binds the selection to its file digests. On startup Desktop acquires the project lease and verifies the staged copy before recording the install decision. Each managed root is moved to the safety directory and its replacement is moved into place. Unmanaged siblings stay in place. An interruption resumes the same decision before loading instruments or starting the server. Desktop refuses a mixed inventory. A valid previous project is listed as a pre-restore copy. Damaged originals are retained without a backup manifest for manual inspection.

External tools must not write while Desktop is restoring. The Desktop lease only coordinates participating processes. If an installation cannot finish, preserve both the data and history directories before troubleshooting. Do not discard the journal.

## Individual edits

The [performance planner](../../crates/rackforge-core/src/performance/transaction.rs) applies a command or a complete show import to a private library, validates the resulting graph and computes the changed files. This includes indirect changes such as clearing a sequencer slot or removing the last tab using a deleted pattern. A song can refer to a pattern supplied later in the same import. Document order does not affect the library revision. Order inside a rack, song or setlist remains significant.

On Desktop and the Linux core, a change to Live navigation participates in the same commit as the library. The host drains older checkpoint requests before publishing that change and rejects late requests with older revisions. Only then can the new library and session become visible to clients. Desktop also groups program files, derived artifacts and the final session checkpoint. Native plugin storage groups program and artifact files even for callers without a Desktop session. Preset metadata and controller maps retain their individual atomic replacement paths. Immutable state blobs are saved before references to them. Failed operations can leave unreferenced blobs.

The [native edit journal](../../crates/rackforge-core/src/persistence/edit.rs) serializes compound edits for one data directory. It saves only the previous contents of affected files and records absent files explicitly. After syncing those originals it renames the staging directory to `.rackforge-edit.pending`. A successful edit retires the journal with one directory rename. On error, or when a process exits with that journal still pending, the host restores the originals and removes files created by the failed edit. Recovery verifies the manifest and original digests before moving anything. Repeating a partially completed rollback is safe. A damaged journal blocks startup. Preserve it with the project for investigation.

This protocol provides recovery for participating writers. External readers can observe intermediate filesystem changes. Keep external tools closed during edits. The audio callback never copies documents. Explicit saves can wait for disk on the control thread. External MIDI output, sound already rendered and third-party side effects outside the instance cannot be rolled back.

### Program installation on Desktop

The editor and the [audio candidate](../../apps/rackforge-desktop/src/desktop_audio/program_swap.rs) use separate instances with the original resource overrides. Construct both before writing the program because portable instances import saved documents on creation. Stage the installation on the primary audio voice and its parallel units away from the callback. Check both catalogs and restore the previous preset on the candidates. This requires spare memory for the candidates and plugins that support simultaneous instances.

The callback reserves the candidate only for the current audition. Rendering continues on the original voice while later control commands wait behind the decision. Dropping the ticket cancels the reservation even when delivery is late. Only a successful document transaction authorizes the next block to swap voices. A missing acknowledgement after publication requests audio recovery from the durable selection. The host must not resubmit an already committed edit. This protocol covers Desktop program saves. Live rack activation (R2), the embedded Linux server and other hosts have independent audio paths.

### Last control movement on native hosts

The [journal](../../crates/rackforge-core/src/live_parameter_state/journal.rs) stores the latest accepted value per persistent public parameter. Each plugin ID shares one mapped file under `states/.gestures`. Its header identifies the plugin, version and stable parameter IDs. An atomic generation change invalidates every slot on a program reset. The single audio producer writes an aligned value and generation into pre-touched memory. Meters, triggers, invalid writes and read-only parameters are excluded. The registry reserves room for 4,096 additional distinct plugins per engine lifetime and reuses identical registrations.

The [worker](../../crates/rackforge-core/src/live_parameter_state/writer.rs) polls every 100 ms. It publishes JSON after 1.5 seconds of quiet, after five seconds of continuous movement, on reset, at an explicit barrier or on shutdown. Failed writes remain pending. Desktop backups wait for this barrier, exclude leased journals and reject a changed generation. Offline snapshots retain abandoned journals. Opening the store replays only unlocked journals, validates the layout and removes each file after successful JSON publication. Restore filters values through the current parameter schema. A damaged layout stops replay and preserves the file.

This protects completed control writes across process termination on a local filesystem supporting shared mappings, locks and hard links. A rootless host keeps volatile slots. A page fault is still possible under memory pressure. The OS may lose dirty pages during power failure. A gesture is independent of an opaque plugin image or a separate session change. Existing program compatibility checks still take precedence when deciding whether to restore overrides.

The browser uses [in-memory file rollback](../../crates/rackforge-core/src/volatile_edit.rs) for failed document writes in the virtual filesystem. The separate IndexedDB transaction remains the browser durability boundary. An in-memory success alone cannot guarantee browser storage availability.

## Offline project recovery

Close all writers before taking a snapshot. Use the native core tool and point it at the **data directory** containing `sessions`, not the installation directory. Choose two new sibling directories with existing parents. For example, from a checkout with the host prerequisites installed, run the following commands.

```powershell
cargo run --locked -p rackforge-core -- project backup ./data ./concert-backup
cargo run --locked -p rackforge-core -- project verify ./concert-backup
cargo run --locked -p rackforge-core -- project restore ./concert-backup ./recovered-data
```

[Project snapshots](../../crates/rackforge-core/src/persistence/project.rs) can also be managed offline. The backup contains `rackforge-project.json` and a `data` directory. The inventory covers committed session files and backups, performance documents, state blobs and presets, live images, private plugin files including custom programs and artifacts, controller maps and controller settings. Private storage may include large or sensitive resources. Installed binaries, external libraries, drivers and device configuration outside these directories must be supplied separately. The manifest detects accidental changes and does not authenticate the source. Only restore trusted backups.

The tool inventories source files again after copying, checks the staged contents and publishes by renaming a sibling directory. It refuses existing destinations, nested destinations, symbolic links and Windows reparse points. Normal temporary files are excluded. A backup is never merged into a running installation. Restore into a new data root, then qualify that copy with the required plugins before switching to it.

[Validation](../../crates/rackforge-core/src/persistence/validation.rs) checks the session against the performance library, slot and preset blob lengths and digests, resume images, parameter document version, Play chain structure and custom program references for identifiable Desktop and secondary Play instances. Factory program availability and the internal meaning of opaque bytes require the actual instruments. An interrupted legacy checkpoint may remain in backup form until the next successful save.

## Regression checks

Run `cargo test --locked -p rackforge-core session_checkpoint` and the [isolated Windows rehearsal](../../tools/audit/checkpoint_restart.py) with `python -B tools/audit/checkpoint_restart.py`. The latter recreates the old interrupted directory with different pending and committed modes and now expects Live on restart. A second case ends a child process holding the writer lock with a partial file staged. The next writer must acquire the released lock, read the old mode and save successfully. Both use disposable directories.

[Recovery tests](../../crates/rackforge-core/src/session_checkpoint/recovery_tests.rs) cover two restarts, a pending first save, damaged data, foreign and future sessions, schema compatibility, staging failure, writer exclusion, Windows sharing denial, no-op rotation and delayed revisions.

Run `cargo test --locked -p rackforge-core persistence::` to exercise failed checkpoint publication after a multi-file edit, failed instrument installation, partial undo, damaged journals, process exit on both sides of the commit decision, and a fresh load after a pattern deletion. Tests use disposable roots.

Run `cargo test --locked -p rackforge-desktop program_swap` for cancellation before delivery, a failed final session write after reservation and a single successful swap. Run `cargo test --locked -p rackforge-core live_parameter_state` for 50,000 movements followed by child process exit without destructors, a failed first recovery, reordered indexes, exclusive ownership, retry and backup barriers.

## Live publication rehearsal

Run `cargo test --locked --release -p rackforge-core --test rack_engine measure_live_publication -- --ignored --nocapture` on an idle machine. The [rehearsal](../../crates/rackforge-core/tests/rack_engine/publication_load.rs) warms two small packaged Wasm instruments and checks the mixed signal for 3,000 blocks without writes and 3,000 with writes. A separate thread edits a pattern, alternates the saved master level, waits for the checkpoint and sleeps 20 ms. Each block has 64 frames at 48 kHz (1.333 ms). The test reports time spent rendering and late completion including scheduling separately. It verifies output and publication success. Timing is diagnostic and does not gate CI.

### Windows x86-64 measurements

Three consecutive optimized runs with no concurrent builds produced the following results. Each run verified the last saved master level and library revision after reopening. Times include the host render call. Late completions include scheduling delay.

| Run | Render p99 idle / writing (µs) | Peak render while writing (µs) | Writes | Write p50 / max (ms) | Late idle / writing |
| --- | --- | --- | --- | --- | --- |
| 1 | 5.7 / 12.5 | 167.0 | 107 | 16.22 / 51.47 | 0 / 0 |
| 2 | 9.6 / 10.8 | 68.0 | 113 | 13.76 / 26.04 | 0 / 0 |
| 3 | 9.9 / 11.8 | 126.9 | 113 | 12.81 / 29.33 | 0 / 1 |

Rendering alone exceeded the block budget zero times across 18,000 blocks. One loaded block finished late including scheduling. A separate initial optimized run recorded four late completions with writes and zero render overruns. Preliminary unoptimized runs also showed render overruns. Those earlier debug measurements allowed unchanged checkpoints to be deduplicated. These synthetic fixtures do not exercise driver callbacks, real instruments, physical MIDI, full project backups or opaque plugin state capture. They cannot establish a glitch-free hardware guarantee.

## Remaining qualification

- Qualify audio interface deadlines with production instruments, real devices and long shows. Exercise the [Desktop generation protocol](live-performance.md#desktop-activation-and-cancellation) during hardware failure and recovery.
- Exercise forced termination at each publication boundary, disk exhaustion, abrupt power loss, browser persistence across tab reloads and native filesystems on each release target.
- Verify migration and rollback with real user libraries. A session checkpoint alone cannot replace a verified project backup.
