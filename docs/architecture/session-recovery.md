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

During a crash, edits still waiting for the debounce, an audio response or publication can be lost. Session metadata and instrument images have separate commit points. Save operations that require immediate confirmation, such as explicit program and library edits, keep their existing synchronous contracts. A rejected audio enqueue does not commit the newly selected program. An audio command accepted and later rejected by the engine still requires the generation protocol from R2.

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

This protocol provides recovery for participating writers. External readers can observe intermediate filesystem changes. Keep external tools closed during edits. The audio callback never copies documents. Explicit saves can wait for disk on the control thread. Runtime changes inside a third-party instrument, audio already played and external MIDI output have no undo protocol. A failed device or instrument update may require reloading the last saved sound. Continuous control gestures still use the existing asynchronous writers. The last unsaved movement can be lost on abrupt exit.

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

## Remaining qualification

- Measure background publication latency and audio capture deadlines under Live activity. A separate audio generation protocol is needed for changes accepted after a control timeout.
- Exercise forced termination at each publication boundary, disk exhaustion, abrupt power loss, browser persistence across tab reloads and native filesystems on each release target.
- Verify migration and rollback with real user libraries. A session checkpoint alone cannot replace a verified project backup.
