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

## Regression checks

Run `cargo test --locked -p rackforge-core session_checkpoint` and the [isolated Windows rehearsal](../../tools/audit/checkpoint_restart.py) with `python -B tools/audit/checkpoint_restart.py`. The latter recreates the old interrupted directory with different pending and committed modes and now expects Live on restart. A second case ends a child process holding the writer lock with a partial file staged. The next writer must acquire the released lock, read the old mode and save successfully. Both use disposable directories.

[Recovery tests](../../crates/rackforge-core/src/session_checkpoint/recovery_tests.rs) cover two restarts, a pending first save, damaged data, foreign and future sessions, schema compatibility, staging failure, writer exclusion, Windows sharing denial, no-op rotation and delayed revisions.

## Remaining qualification

- Measure synchronous backup and publication latency under Live activity. A separate audio generation protocol is needed for changes accepted after a control timeout.
- Exercise forced termination at each publication boundary, disk exhaustion, abrupt power loss, browser persistence across tab reloads and native filesystems on each release target.
- Verify migration and rollback with real user libraries. A checkpoint does not commit external plugin resources and performance documents in a single transaction.
