# M14 · Backup and restore

**Goal:** Copy a running database without stopping its writers, keep its log so that any moment can be brought back, and restore into a new folder that has been checked. Every kind of restore is proved by automated tests and once by hand.<br>
**Phase:** 3, SQL<br>
**Depends on:** M12<br>
**Spec:** sections 5 (Backups row), 6.4, 6.6 and 9 (3d); contracts B4, B8 and B13<br>
**Switches:** `experimental.backup`<br>
**Reserved ids:** log record types 96 to 99 (96 and 97 used), manifest edits 100 to 103 (all used), block kinds 56 to 63 (none used), error codes 1400 to 1499<br>
**Goes live when:** `experimental.backup` is on by default, after the owner approves Gate 3. Until then it works only with the switch on.

M14 runs beside M13, M15 and M16. Its scaffold touches hot files that their scaffolds touch too. Keep both sides' lines when you merge.

Five words used below. The **store** is a folder outside the data folder, best on another machine. A **backup** is the state at one sequence number. An **incremental** backup copies only what an earlier backup in the same store lacks. The **archive** is the chain of finished log files in the store. A **gap** is a log file that is missing from that chain: no restore ever crosses one.

One thing makes restore to a point in time harder than copying log files. Branches, table versions and keys change only in the manifest, never in the log. A log replayed over an older manifest would meet branches it does not know. So while the archive is on, the engine repeats these changes in the log as **notes**. M14-S1 fixes their bytes, M14-S7 writes them and M14-S3 reads them.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M14-S1 | Scaffold: backup bytes, settings and commands | Build | 1 | none |
| M14-S7 | Backup store, file checks and pins | Build | 2 | M14-S1 |
| M14-S2 | Online and incremental backup | Build | 3 | M14-S7 |
| M14-S3 | Log archive and point-in-time restore | Build | 3 | M14-S7 |
| M14-S4 | Commands and verification | Build | 3 | M14-S7 |
| M14-S5 | Prove every restore | Build | 4 | M14-S2, M14-S3, M14-S4 |
| M14-S6 | Restore by hand | Owner | 5 | M14-S5 |

## M14-S1 Scaffold: backup bytes, settings and commands

- **Kind:** Build
- **Category:** Scaffold and design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/backup.md`
- Change: `docs/storage.md`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/base/src/settings/backup.rs`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/fileheader.rs`
- Change: `crates/engine/src/manifest/edit.rs`
- Change: `crates/engine/src/log/record.rs`
- Change: `crates/engine/src/log/reader.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/fuzz.rs`
- Change: `crates/engine/tests/fuzz_quick.rs`
- Add: `crates/engine/src/backup/mod.rs`
- Add: `crates/engine/src/backup/types.rs`
- Add: `crates/engine/src/backup/file.rs`
- Add: `crates/engine/src/backup/fsstore.rs`
- Add: `crates/engine/src/backup/walk.rs`
- Add: `crates/engine/src/backup/pins.rs`
- Add: `crates/engine/src/backup/plan.rs`
- Add: `crates/engine/src/backup/copy.rs`
- Add: `crates/engine/src/backup/archive.rs`
- Add: `crates/engine/src/backup/restore.rs`
- Add: `crates/engine/src/backup/verify.rs`
- Add: `crates/engine/tests/prop_backup_file.rs`
- Add: `crates/engine/tests/golden_backup.rs`
- Add: `crates/engine/golden/v1/backup.bak`
- Add: `crates/engine/golden/v1/log-notes.bin`
- Add: `fuzz/fuzz_targets/backup_file.rs`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/bind/select.rs`
- Add: `crates/sql/src/backupfn.rs`
- Change: `crates/cli/src/main.rs`
- Add: `crates/cli/src/backup.rs`
- Add: `crates/cli/src/restore.rs`

### How

1. Write down the layout of the store and the bytes of the one new file, the backup file.
2. Reuse the manifest's own format for it, so there is one reader to test and not two.
3. Define the notes that repeat changes of branches, table versions and keys in the log.
4. Give each database an identity, so that two databases can never mix their backups.
5. Add settings, error codes, the SQL functions and the commands. All of them refuse to work until their slice lands.

### Why

A backup must still be readable years later, by a newer version. Its bytes deserve the same care as the database's own files.

### Impact

The store layout is fixed and the later slices can build on it. It unblocks M14-S7. Red tier: new bytes on disk. Read `docs/backup.md` and the new section of `docs/storage.md` before you merge; your merge is the signature.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S1 of docs/development-plan/M14-backup-restore.md.

Read first: docs/development-plan/00-contracts.md A2, A3, A6, B0, B4, B7, B8, B13, B21, B22, C1 and C2; DATABASE_SPEC.md 5 (Backups row), 6.4 and 6.6; docs/storage.md and docs/encryption.md (signed); crates/engine/src/fileheader.rs, state.rs, recover.rs, engine.rs, fuzz.rs, manifest/ and log/; crates/base/src/settings/experimental.rs; crates/sql/src/branchfn.rs, crates/sql/src/bind/select.rs and crates/cli/src/main.rs as patterns.

Goal: Fix the bytes of the backup store and of the notes in the log, finish their readers and writers, and stub everything else.

Files:
  - Add docs/backup.md
  - Change docs/storage.md, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock
  - Change crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs
  - Add crates/base/src/settings/backup.rs
  - Change crates/engine/src/lib.rs, crates/engine/src/fileheader.rs, crates/engine/src/manifest/edit.rs, crates/engine/src/log/record.rs, crates/engine/src/log/reader.rs, crates/engine/src/recover.rs, crates/engine/src/state.rs, crates/engine/src/engine.rs, crates/engine/src/fuzz.rs, crates/engine/tests/fuzz_quick.rs
  - Add crates/engine/src/backup/mod.rs, crates/engine/src/backup/types.rs, crates/engine/src/backup/file.rs, crates/engine/src/backup/fsstore.rs, crates/engine/src/backup/walk.rs, crates/engine/src/backup/pins.rs, crates/engine/src/backup/plan.rs
  - Add crates/engine/src/backup/copy.rs, crates/engine/src/backup/archive.rs, crates/engine/src/backup/restore.rs, crates/engine/src/backup/verify.rs
  - Add crates/engine/tests/prop_backup_file.rs, crates/engine/tests/golden_backup.rs, crates/engine/golden/v1/backup.bak, crates/engine/golden/v1/log-notes.bin, fuzz/fuzz_targets/backup_file.rs
  - Change crates/sql/src/lib.rs, crates/sql/src/bind/select.rs, crates/cli/src/main.rs
  - Add crates/sql/src/backupfn.rs, crates/cli/src/backup.rs, crates/cli/src/restore.rs

Build:
1. docs/backup.md, store layout. Names are flat, because Disk::list shows files only:
   - backup/<backup id>.bak: the backup file, written last. Without it there is no backup.
   - part/<backup id>.start: written first, removed last; names the base of an unfinished attempt.
   - seg/<backup id>-<segment id>.seg, log/<backup id>-<log id>.log: exact copies. Sealed blocks stay sealed.
   - arc/<identity>-<log id>.log and arc/<identity>-<segment id>.seg: the archive, with the segments that type 4 records name.
   - store: one header page, made only by `backup init`. A folder without it is refused, so a drive that is not mounted is noticed.
   - tmp/ and lock.
   Identity: 32 hexadecimal digits. Ids: 10 digits. A backup id looks like 20270114T093015Z-1a2b3c4d (UTC start, 4 random bytes). Backups are ordered by sequence number, never by this time.
2. Manifest edits, version 1, as Edit::Backup(BackupEdit): 100 Identity { id [16], parent [16] (zero = none), parent_seq u64 }; 101 Archive { from: LogFileId }, the lowest log file not yet safe in the archive, 0 = off; 102 BackupFile { kind u8 (1 segment, 2 log), id u64, length u64, crc32c u32, holder }, holder being the backup under whose name the bytes lie; 103 BackupInfo { id, base, kind, end_seq, end_micros, started, finished, log_from, log_to }. A data folder may hold only 100 and 101, a backup file 100, 102 and 103; else Corrupt.
3. Log notes, new section in docs/storage.md. Branches, schemas and keys change only in the manifest, so a log replayed over an older manifest would meet unknown ones. With the archive on, these edits are repeated in the log. Record type 96: payload = manifest edits, all types except 16, 17, 19, 52, 100 and 101. Type 97: payload u8, 0 = begin, 1 = end; the notes between them are the full list and replace what was known, except dropped tables (51), which a list may only add, or their rows would come back. Both have rows 0, first seq 0 and are never sealed. LogReader accepts them without counting a sequence number; recover.rs skips them.
4. state.rs: State gains identity and archive_from. A second Identity is AlreadyExists; an Archive that goes back, except to 0, is InvalidArgument. Snapshot groups carry both. The engine writes a random Identity when it opens with experimental.backup on and has none.
5. Backup file: the header page of docs/storage.md with magic 89 'B' 'A' 'K' 0D 0A 1A 0A, then groups as in a manifest: the State's snapshot, 100, all 102, and 103 last. file.rs, complete: write(...) -> impl Read; read(bytes) -> BackupContents, which demands every group, no file twice, every segment of State among the files, and logs log_from to log_to without a hole. No key and no row is in it.
6. docs/backup.md also fixes: what is left out (keys/keyring, master key, config.toml) and why (spec 6.6); that a backup holds sign-in data; the new identity of a restored database; versions as C1; at least 12 crash points of backup, archive and restore with the state after each; and the restore targets. Seq(s): right behind commit s. Time(t), Unix microseconds like LogRecord.commit_micros: behind the last commit or note at or before t; many commits may share one time. End: behind the last archived record, or the backup's own end. First line: "Status: version 1, signed by the owner's merge of M14-S1".
7. types.rs, complete: BackupId (strict parser), BackupKind, BackupInfo, RestorePoint, RestoreReport { backup, reached_seq, reached_micros, next_micros, files, bytes, log_files, identity, keyring_needed, seconds }, VerifyReport, BackupStore as B13 plus exclusive() -> Result<Box<dyn Send + Sync>>. Doc comments: put is all or nothing and never replaces (AlreadyExists); names use [A-Za-z0-9._-] with at most one "/"; list is sorted.
8. Settings (default; range): backup.store_dir (empty; absolute), backup.archive (false; needs store_dir), backup.archive_interval_secs (60; 5 to 3,600), backup.archive_max_lag_bytes (10 GB; 256 MB to 1 TB), backup.bytes_per_second (100 MB; 0 = no limit). Set the built flag. With archive_from not 0 and the switch off, open refuses.
9. Codes: Corrupt "backup file" 1400, "backup copy" 1401; NotFound "backup" 1410, "archived log file" 1411, "backup store" 1412; AlreadyExists "data folder is not empty" 1420, "backup object" 1421; Conflict "a backup is running" 1430.
10. Stubs with final signatures: backup, restore, verify, prune, FsStore, Walker, LogPins, Engine::cut, BackupJob, Archiver (engine.rs starts it when backup.archive is on). SQL functions backup_start(kind), backup_status(), backup_cancel(), backup_list(), wired like the branch functions. Commands backup and restore. Without the switch NotSupported("experimental.backup"), with it the slice id.

Tests to write:
- prop_backup_file.rs (property): contents and notes round-trip; every flipped bit and cut is an error; each broken rule of step 5 is refused.
- golden_backup.rs (golden): backup.bak and log-notes.bin. Older golden files still read.
- unit: impossible backup ids; the State rules; one identity after two opens; recovery over a log with notes.

Check: `cargo xtask check base engine sql cli --sim recovery --fuzz backup_file,manifest_file,log_file`

Do not build: any stub's body.

Done when: the check passes, and M14-S7 needs no change to a mod.rs, lib.rs or Cargo.toml.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## M14-S7 Backup store, file checks and pins

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M14-S1

### Files

- Change: `crates/engine/src/backup/fsstore.rs`
- Change: `crates/engine/src/backup/walk.rs`
- Change: `crates/engine/src/backup/pins.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/manifest/store.rs`
- Change: `crates/engine/src/log/writer.rs`
- Change: `crates/engine/src/compaction/task.rs`
- Add: `crates/engine/tests/it_backup_store.rs`
- Add: `crates/engine/tests/prop_backup_walk.rs`
- Add: `crates/engine/tests/crash_pins.rs`

### How

1. Write the store that keeps backups in a folder. An object is there completely or not at all.
2. Write a checker that follows a segment or log file while it streams past, so a damaged source is noticed during the copy.
3. Take a cut: stop commits and file changes for an instant, note the list of files, and close the log file at exactly that point.
4. Let a backup and the archive say "do not delete this yet", also after a restart.
5. While the archive is on, repeat changes of branches, table versions and keys in the log.

### Why

Compaction deletes files all the time, and commits never stop. Without an exact cut and pins a backup would mix two moments, or end with a hole that nobody notices until the restore.

### Impact

Backup, archive and verification can be written at the same time on tested ground. It unblocks M14-S2, M14-S3 and M14-S4. Red tier: it decides which files may be deleted, and it takes three locks at once.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S7 of docs/development-plan/M14-backup-restore.md.

Read first: docs/backup.md and docs/storage.md (segment file, log, log notes, recovery; signed); docs/development-plan/00-contracts.md A2 to A4, B2 to B5, B7 and B13; crates/engine/src/backup/ (from M14-S1), state.rs, engine.rs, commit/path.rs, flush.rs, bulk.rs, recover.rs, compaction/task.rs, segment/reader.rs, manifest/store.rs and log/; crates/format/src/header.rs.

Goal: Write the folder store, the streaming check of a file, a consistent cut of a running engine, pins on log files, and log notes.

Files:
  - Change crates/engine/src/backup/fsstore.rs, crates/engine/src/backup/walk.rs, crates/engine/src/backup/pins.rs
  - Change crates/engine/src/engine.rs, crates/engine/src/flush.rs, crates/engine/src/bulk.rs, crates/engine/src/recover.rs, crates/engine/src/manifest/store.rs, crates/engine/src/log/writer.rs, crates/engine/src/compaction/task.rs
  - Add crates/engine/tests/it_backup_store.rs, crates/engine/tests/prop_backup_walk.rs, crates/engine/tests/crash_pins.rs

Build:
1. fsstore.rs: FsStore::init(env, root: DbPath) makes the folders and the store page of docs/backup.md; open() refuses a folder without that page (NotFound "backup store") and creates nothing. The store has its own Env. put(name, data): refuse a bad name, and an existing one (AlreadyExists); write tmp/<16 random hex digits>.part in chunks of 1 MB, the last padded to 4,096 and then truncated; sync_data, rename, sync_dir. Any error, also from the reader, removes the part file. A failed sync ends this object only. get uses a 1 MB buffer under BudgetLine::Query. exclusive() is the lock for a backup or a prune, else Conflict "a backup is running".
2. walk.rs: Walker::segment(id, length) or Walker::log(id, end), then feed(&[u8], each: &mut dyn FnMut(LogItem) -> Result<()>) in pieces of any size, then finish() -> Walked { crc, length }. It buffers one header and one payload of type 4, 96 or 97.
   - Segment: the header page; then at each frame border either zeros up to the next multiple of 4,096, or a 64-byte open header with good magic, sane stored_len and right CRC32C. The footer is last. No key is needed.
   - Log: the header page, then records with the file's salt as seed: length, checksum, record numbers and sequence numbers without a hole, and an exact stop at `end`. LogItem: Commit { seq, micros, end, segments } or Note { micros, end, edits }, end being the offset behind the record.
   Damage is Corrupt with its offset.
3. engine.rs, cut() -> Result<Cut { state, segments: Vec<SegmentReader>, logs: LogPin, log_from, log_to, end_seq, end_micros }>. Take the install mutex, then the commit lock, then the manifest's mutex through a new Manifest::with_state(f). Inside, with no wait: the manifest's Arc<State>; a clone of every segment handle in the view's levels, pending bulk segments included; log.rotate(), which only queues a mark and gives the next file N; a LogPin from State.log_start. Release all, wait_until current_file() has reached N, and read end_seq and end_micros from N's header. log_to = N - 1.
   This equals a power cut at that instant with the whole log on disk. A state from another moment could miss a branch or schema that a commit needs, or hold rows newer than end_seq. Write this argument beside the code, and check that nobody takes the install mutex under the commit lock.
4. A handle keeps its file: clean-up waits for users() to be 1. Do not hold a View for this: it also keeps write buffers in memory.
5. pins.rs: LogPins { pin(from) -> LogPin, lowest() }. flush.rs and recover.rs remove log files. Both now stop at the lowest of log_start, every pin, and archive_from when it is not 0.
6. Notes: with backup.archive on, Manifest::apply gives every edit that docs/storage.md lists to a hook before it returns, still under its mutex. The hook appends one type 96 record with LogWriter::append_note, which may pass log.queue_bytes but never waits. So a note stands before any commit that needs it. If even that is refused, set notes_lost, and the archiver makes a gap. At every open with the archive on, before the first commit, write 97 begin, the full list in notes of up to 256 KB, and 97 end, because a crash may have lost the last notes. With the archive off write nothing.
7. bulk.rs hands the segments of its type 4 record, with their log file, to ArchiveKeep before the manifest edit. It holds their handles until archive_from has passed that file. Those that the manifest no longer names then go on the Compactor's obsolete list (new: Compactor::retire).
8. recover.rs: when archive_from is not 0, walk the log files from archive_from on before the clean-up step. Segments they name go to ArchiveKeep and are not removed, even when the manifest no longer names them. If such a file is missing or damaged, still open, since only the archive is broken: set archive_from to the new log file, log one error, count backup_archive_gaps_total.
9. Gauge: backup_archive_lag_bytes.

Tests to write:
- it_backup_store.rs (simulator): a crash at every disk call of put leaves the whole object or none; DiskFull and a failing reader leave no part file; bad names; a second put; a folder without the store page.
- prop_backup_walk.rs (property): real files in random pieces pass with one CRC; each flipped byte outside padding and each cut is an error.
- crash_pins.rs, suite "pins": commits, bulk commits, branches, schemas, flushes and compaction with random cuts. State and logs of each cut, put into an empty folder, open and equal the model at end_seq, branches and schemas included. Pinned files never vanish; after release nothing unneeded is left. With archive_from set, all files it needs survive every crash, and the notes after a cut lead to the manifest's own list.

Check: `cargo xtask check engine --sim pins`, then `cargo xtask sim gc --seeds 2000`

Hot path: `cargo xtask bench engine_commit`, before and after, archive off.

Do not build: copying (M14-S2), moving archive_from (M14-S3), commands (M14-S4).

Done when: every cut opens as the exact state at its end_seq, and no seed loses a file that is still needed.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## M14-S2 Online and incremental backup

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M14-S7

### Files

- Change: `crates/engine/src/backup/plan.rs`
- Change: `crates/engine/src/backup/copy.rs`
- Add: `crates/engine/tests/it_backup.rs`
- Add: `crates/engine/tests/model_backup.rs`

### How

1. Take a cut of the running database: the list of its files and the end of its log at one instant.
2. Copy the few log files that belong to it first, then the segments at a limited speed, while writers go on.
3. Check every block while it is copied, so a damaged database cannot produce a "good" backup.
4. Write the backup file last. Until it is there, no backup exists.
5. After an interruption, go on with what is already in the store.

### Why

Copying the files of a running database without a plan gives a mixture of two moments. The order of these steps makes the copy equal to one exact sequence number.

### Impact

A running database can be backed up in full or in part. It unblocks M14-S5. Red tier: a wrong backup is found out on the day it is needed.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S2 of docs/development-plan/M14-backup-restore.md.

Read first: docs/backup.md (signed); docs/storage.md, sections on the log and recovery; docs/development-plan/00-contracts.md A2 to A4, B2, B4, B5, B7, B8 and B13; crates/engine/src/backup/ (types.rs, file.rs, fsstore.rs, walk.rs and pins.rs are finished); Engine::cut in crates/engine/src/engine.rs, with its argument; crates/testkit/src/model.rs; crates/engine/tests/crash_pins.rs.

Goal: Write backup(): a copy that is exactly the state at one sequence number, taken while writers run. Full or incremental, limited in speed, and able to go on after an interruption.

Files:
  - Change crates/engine/src/backup/plan.rs, crates/engine/src/backup/copy.rs
  - Add crates/engine/tests/it_backup.rs, crates/engine/tests/model_backup.rs

Build:
1. Start: require experimental.backup. Take the store's exclusive(). Refuse with ReadOnly while the engine has stopped writing after a failed sync, because its last commits have no certain state.
2. plan.rs: call engine.cut(). The backup is Cut.state plus the log files log_from to log_to; replaying them over the state gives exactly end_seq. Plan { files: Vec<PlanFile { kind, id, length, holder: Option<BackupId> }>, bytes }: the logs, each with the end its successor's header names, then every segment of Cut.segments, by id. That includes segments of a bulk commit that only a type 4 record names yet.
3. Order of copying: part/<id>.start with identity, base and start time; the logs, cut at their end, with zeros up to 4,096; then drop the LogPin, so that a long copy never piles up log files; then the segments. Drop each handle when its copy is done, so its space can come back.
4. CopyReader implements std::io::Read over a DiskFile: direct reads of 1 MB, every byte through walk::Walker, a token bucket of backup.bytes_per_second with one second of burst (env.clock and wait_until), and a cancel flag tested at each chunk. io::Error cannot carry our error, so it keeps the first one and copy() returns that. Damage in the source is Corrupt with file and offset and ends the backup: never store a copy known to be bad.
5. Incremental: base must be complete, in this store and of the same identity, otherwise InvalidArgument. A segment is not copied when base's State has the same SegmentMeta, level aside, and the stored object starts with the same 4,096-byte header page. That page holds a random salt, so a copy of the data folder that went its own way is noticed. The entry is taken over with base's holder: one backup file names every object, and a restore never walks a chain. Logs are always copied.
6. Going on: when an unfinished attempt with the same identity and the same base exists, use its id. For each planned object that is already there, read both sides and compare length and CRC32C. Equal means done; different means remove it and copy again. Objects of the attempt that are not in the new plan are removed at the end.
7. End: list all objects of the plan once more, those of holders too. Put backup/<id>.bak with Cut.state, then remove the start mark. Return BackupInfo: files, bytes copied, bytes taken over, seconds, and what is not included. If the last put fails there is no backup, and the start mark stays.
8. Store errors (Io, DiskFull) on one object: try again after 1, 5 and 25 seconds, then end with that error and keep the start mark. The database never stops or fails because a backup did.
9. BackupJob runs the same code as an env Task over Arc<Engine> and Arc<dyn BackupStore>, with progress() { state, bytes_done, bytes_total, files_done, files_total } and cancel(). One job per engine; a second is Conflict "a backup is running". Engine::close cancels it and waits for its end.
10. Memory: two buffers of 1 MB and the plan, under BudgetLine::Query. OverBudget waits up to 30 seconds, then ends the backup.
11. An encrypted database is copied as it is, sealed. The job never asks for a key.

Tests to write:
- model_backup.rs (model, simulator): random commits, bulk commits, new schema versions, branches made and dropped, flushes and compaction, with backups in between, full and incremental on random bases. To read a backup back, a small helper in the test puts its files into an empty data folder and opens the engine. The content of every branch equals the model at end_seq, and no row is newer.
- it_backup.rs (integration): writers commit during the whole copy; replaced segments wait and go afterwards; log files go as soon as the logs were copied.
- an incremental backup without changes copies only logs; one after compact_all copies nearly everything; a base of another identity, an unfinished base and a missing base are refused.
- cancel, a store that fails at a random put, and a killed process: the next call goes on, copies no finished object again and ends with a good backup.
- a flipped byte in a source segment ends the backup with file and offset, and no .bak appears. The database goes on.
- the bytes per second stay under the limit plus one second of burst (simulated clock).
- an empty database, one row that was never flushed, and an encrypted database opened with a provider that refuses to work during the copy.

Check: `cargo xtask check engine`

Do not build: the archive and restore() (M14-S3), verify and commands (M14-S4), the crash suite "backup" (M14-S5).

Done when: the model agrees on all seeds, a backup taken under load equals one sequence number exactly, and no failure of the store harms the database.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## M14-S3 Log archive and point-in-time restore

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M14-S7

### Files

- Change: `crates/engine/src/backup/archive.rs`
- Change: `crates/engine/src/backup/restore.rs`
- Add: `crates/engine/tests/it_archive.rs`
- Add: `crates/engine/tests/model_restore.rs`

### How

1. Close the current log file at least once a minute and copy it to the store. Only then may the engine delete it.
2. To restore, copy the backup's files and the log files after it, apply the notes, and cut the last log file right behind the wanted commit.
3. The result looks exactly like a database that lost power after that commit, so the normal recovery finishes the work.
4. Refuse any request that would have to cross a gap or go past the end of the archive.
5. Give the restored database a new identity, so its log can never mix with the old one.

### Why

A nightly backup alone loses up to a day. With the log beside it, a deleted table can be brought back from the second before the mistake.

### Impact

Any commit since the oldest kept backup can be restored, up to about the last minute before a total loss. It unblocks M14-S5. Red tier: it decides which commits come back.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S3 of docs/development-plan/M14-backup-restore.md.

Read first: docs/backup.md (signed); docs/storage.md, sections on the log, log notes, the tail rule, recovery and creating a folder; docs/encryption.md, on the keyring and on reading after a destruction; docs/development-plan/00-contracts.md A2 to A4, B4, B8 and B13; crates/engine/src/backup/ (types.rs, file.rs, fsstore.rs, walk.rs and pins.rs are finished); crates/engine/src/log/, recover.rs, state.rs, manifest/store.rs, crypt/domain.rs and engine.rs.

Goal: Keep finished log files in the store, and build a data folder that stands exactly at a chosen commit. Never pass a gap, and never silently bring back less than was asked.

Files:
  - Change crates/engine/src/backup/archive.rs, crates/engine/src/backup/restore.rs
  - Add crates/engine/tests/it_archive.rs, crates/engine/tests/model_restore.rs

Build:
1. Archiver, an env Task. When archive_from is 0, first apply Archive { from: current log file }. When the setting is off but archive_from is set, apply Archive { from: 0 } and warn that the archive ends here.
2. Each step: when a commit with rows or a note was written since the last rotation and backup.archive_interval_secs has passed, call log.rotate(). Then take the oldest finished file X from archive_from on. Its end stands in the header of X + 1. First put the segments its type 4 records name, from ArchiveKeep. Then stream X through the Walker into arc/<identity>-<X>.log, cut at that end, zeros up to 4,096. Only then apply Archive { from: X + 1 }.
3. A crash between put and edit repeats the put. On AlreadyExists compare length and CRC32C: equal means done; different means that a second copy of this database writes here, so stop archiving with one clear error and overwrite nothing.
4. Store errors: try again after 1 second, doubling up to 60; commits go on. When the waiting files pass backup.archive_max_lag_bytes, or notes_lost is set, give up on them: rotate, apply Archive { from: the new file }, count backup_archive_gaps_total and log an error. The gap is final: only a new backup starts a new chain. Keeping the files would fill the disk and stop the database.
5. restore(env, from, id, to), in this order: every folder of B4 is empty, else AlreadyExists "data folder is not empty"; read the backup file; find the target and check the chain; compare the size with free_bytes (DiskFull before anything is written); lock, folders; segments; log files; manifest; CURRENT last. Until then Engine::open refuses the folder. Every byte passes the Walker; length and CRC32C must match the backup file's entry.
6. Targets mean what docs/backup.md says. Commit times never fall, even when the clock was set back. A target before end_seq is InvalidArgument and names an older backup that fits, if there is one.
7. The chain: the archive files of this identity after log_to, ids without a hole, each header naming the file before it, its end, last seq and last time. A target is covered when that commit, or for a time a record behind it, was seen. Otherwise NotFound "archived log file" with the missing id and the last seq and time that can be reached. End refuses a broken chain too: files behind the hole prove that more existed.
8. The cut: copy the last needed file only up to the end of the target's record, then zeros up to 4,096, and no later file. No key is needed for that. The tail rule ends the log exactly there, so recovery needs no change. Never write CURRENT into a folder that still holds later commits: a crash would replay them.
9. Manifest: the State of the backup file, then the edits of every note between log_to and the cut, in order; 97 begin to end replaces branches, schemas and keys as a whole. Then a new random identity with the old one as parent, and archive_from 0. log_start stays. An edit that does not fit is Corrupt "backup copy", never skipped.
10. Keys: restore never touches keys/. When State holds keys the report says keyring_needed. open_restored(env, settings, provider: Option<Arc<dyn KeyProvider>>) opens the folder once, compares the last seq with the target, takes a snapshot of every branch, and closes. Without a keyring it returns NotFound "keyring" and leaves the folder as it is. Today's keyring is the right one: Domains::open finishes a destruction that either side knows.

Tests to write:
- model_restore.rs (model, simulator): random work with the archive on, bulk commits, new schema versions, branches made, dropped and fast-forwarded, crashes, clock jumps both ways. Restores to End, to 5 random seqs and 5 random times equal the model there in every branch, with exactly the branches of that moment. The restored database takes commits, archives anew and can itself be backed up and restored.
- it_archive.rs (integration): no log file goes before it is stored; a store away for a while; the lag limit leaves a gap, and a target behind it is refused with the last reachable seq; two copies of one folder on one store; archive off and on again is a gap.
- it_archive.rs, each refused with its own text: a missing middle file, a missing first one, a changed byte, a time after the end, a time before the backup.
- it_archive.rs: many commits at one time; a target that is the first or last commit of a file, or in several parts; the moment before a branch was dropped; an idle database rotates once, not for ever.

Check: `cargo xtask check engine --sim recovery`

Do not build: taking backups (M14-S2), commands and prune (M14-S4), crashes during restore (M14-S5), copies to a second server.

Done when: the model agrees for every target, no request crosses a gap silently, and a restored folder opens through the ordinary recovery.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## M14-S4 Commands and verification

- **Kind:** Build
- **Category:** Commands
- **Stage:** 3
- **Runs after:** M14-S7

### Files

- Change: `crates/engine/src/backup/verify.rs`
- Change: `crates/sql/src/backupfn.rs`
- Change: `crates/cli/src/backup.rs`
- Change: `crates/cli/src/restore.rs`
- Add: `crates/engine/tests/it_backup_verify.rs`
- Add: `crates/sql/tests/it_backupfn.rs`
- Add: `crates/cli/tests/it_backup_cli.rs`

### How

1. Check a stored backup without restoring it: every object, every checksum, and how far the archive reaches.
2. Start, watch and cancel a backup of a running server from any SQL client.
3. Back up a stopped database, list, verify, remove and restore from the command line.
4. Say each time that the keys are not in the backup, and where they must be kept.

### Why

People run these commands on their worst day. A clear answer and a fixed exit code decide whether a script notices that last night's backup is unusable.

### Impact

Backups can be used without writing code, and scripts can trust the exit codes. It unblocks M14-S5. Red tier: `prune` deletes backups.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S4 of docs/development-plan/M14-backup-restore.md.

Read first: docs/backup.md (signed); docs/development-plan/00-contracts.md A2, A3, A6, B8, B10, B11, B13 and B22; crates/engine/src/backup/ (types.rs, file.rs, fsstore.rs, walk.rs and pins.rs are finished; copy.rs, archive.rs and restore.rs are written at the same time, with final signatures); crates/sql/src/backupfn.rs, branchfn.rs and role/; crates/cli/src/; crates/base/src/settings/backup.rs.

Goal: Give backup and restore their commands, their SQL functions and a check that needs no restore.

Files:
  - Change crates/engine/src/backup/verify.rs, crates/sql/src/backupfn.rs, crates/cli/src/backup.rs, crates/cli/src/restore.rs
  - Add crates/engine/tests/it_backup_verify.rs, crates/sql/tests/it_backupfn.rs, crates/cli/tests/it_backup_cli.rs

Build:
1. verify.rs, verify(store, id): read the backup file; for each entry stream the object through walk::Walker and compare length and CRC32C; for logs also check that they follow each other from log_from to log_to and end at end_seq. Then follow the archive of this identity behind log_to. Go on after a finding and report all of them. VerifyReport { info, objects, bytes, problems: Vec<Problem { object, what, offset }>, covered_until: (seq, micros), gaps: Vec<(first missing, last missing)> }. No key is needed. The doc comment says that only a restore proves the rest.
2. prune(store, keep: Keep { days, count }, dry_run) -> PruneReport, under the store's exclusive(). Keep a backup when it is among the newest `count` or younger than `days`; then keep every backup that a kept one names as holder, and every one that an unfinished attempt names as base. Delete a backup's .bak first, then its objects, so that a crash leaves rubbish for the next prune and never a backup with holes. Archive logs go when their id is at or below log_to of the oldest kept backup of their identity, with the segments that only they name. Unfinished attempts older than 7 days go too. Never remove the last complete backup of an identity. Unknown names are left alone and listed.
3. SQL functions, superuser only (42501), NotSupported naming experimental.backup with the switch off:
   - backup_start(kind text): 'full' or 'incremental' (the base is the newest complete backup of this identity; none is an error, never a silent full one). It starts a BackupJob on backup.store_dir and returns the id at once, so no worker is held for hours. A running job is 55006. SQL must not choose where the server writes, so no argument names a path.
   - backup_status(): one row for the running or last job (id, state, bytes_done, bytes_total, started, error) and the archive's state (archived_until, lag_bytes, gaps, has_base).
   - backup_cancel(), and backup_list() with id, kind, end_seq, end_time, bytes, complete.
   start and cancel refuse to run inside a transaction block (25001), because a rollback could not undo them.
4. `backup create --data-dir <dir> --to <store> [--incremental] [--limit <bytes per second>]` is for a stopped database. When a server holds the folder's lock, say so, name SELECT backup_start('full'), and end with exit code 3.
5. `backup list --from <store>`, `backup verify --from <store> [<id>|--latest|--all]`, `backup prune --from <store> --keep-days N --keep-count N [--yes]`. Without --yes prune prints what it would remove and changes nothing.
6. `restore --from <store> --to <new folder> [--backup <id>] (--latest | --at "<time with zone>" | --at-seq N) [--keyring <file>]`. One target must be given; there is no default. Without --backup take the newest complete backup at or before the target. A time without a zone is refused. Parse it with the timestamptz reader of crates/sql, which counts from 2000-01-01; RestorePoint::Time is Unix time, so add 946,684,800 seconds. --keyring copies that file to keys/keyring with mode 0600 and syncs it. Then open_restored, with the master key source from --config key=value as in serve.rs. Print the RestoreReport, times in UTC, and the next steps.
7. `backup init --to <store>` makes a store in an empty or new folder; nothing else ever does, so a typing mistake or a drive that is not mounted is an error. Also refused before anything is written: a store inside the data folder, a data folder inside the store, a target that is not empty. Compare paths with links resolved.
8. Every successful create, verify and restore ends with these facts: the backup holds no encryption keys and no config.toml; keys/keyring and the master key of an encrypted database must be kept somewhere else; keep only the newest keyring, because an old one brings destroyed tenants back.
9. Exit codes for all: 0 good, 1 the backup or the restore is bad, 2 wrong use, 3 the store or the data folder cannot be used now. Results go to stdout, one fact per line as `name: value`; progress and errors go to stderr. No message holds a row, a key or a password.

Tests to write:
- it_backup_verify.rs (integration), with stores built by file.rs and FsStore: a good one passes; a flipped byte in each kind of object, a missing object, a short object and an archive gap are each named; two problems give two entries.
- it_backup_verify.rs: prune keeps holders, bases and the last backup; a crash after any deletion leaves every listed backup complete; dry_run changes nothing.
- it_backupfn.rs: a role that is not superuser, an open transaction and the switched-off feature are refused; status before any backup.
- it_backup_cli.rs: every exit code; each refused path; a time without a zone; the notice about keys; the conversion of one known time.
Tests that need a real backup or restore belong to M14-S5. Until then those calls return NotSupported, which the commands show as a failure.

Check: `cargo xtask check engine sql cli`

Do not build: a network client in the program, a timetable for backups, stores in the cloud (M29, planned in M24), changes to copy.rs or restore.rs.

Done when: a script can tell from the exit code alone whether a backup is good, and no command can write into a folder that nobody meant.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## M14-S5 Prove every restore

- **Kind:** Build
- **Category:** Tests
- **Stage:** 4
- **Runs after:** M14-S2, M14-S3, M14-S4

### Files

- Add: `crates/engine/tests/crash_backup.rs`
- Add: `crates/engine/tests/it_restore_faults.rs`
- Add: `crates/engine/tests/it_restore_keys.rs`
- Add: `crates/engine/tests/mem_backup.rs`
- Change: `crates/engine/Cargo.toml`
- Add: `compat/backup/run.sh`
- Add: `compat/backup/README.md`
- Change: `.github/workflows/nightly.yml`

### How

1. Crash the database and the store at random moments during backup, archiving and restore, and compare every restore with a model.
2. Damage the store in every way we can think of, and see each damage noticed.
3. Restore old backups after a tenant was destroyed, and see that the tenant stays gone.
4. Run the whole path with the real program every night: load, back up, delete, restore, compare.

### Why

An untested backup is a hope. The spec asks for a restore that is verified by an automated test, and a nightly run keeps it true after later changes.

### Impact

The Backups row of the feature matrix has its proof, and it is repeated every night. It unblocks M14-S6 and M17. Amber tier: tests, one workflow and one script.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S5 of docs/development-plan/M14-backup-restore.md.

Read first: docs/backup.md, above all its table of crash points; DATABASE_SPEC.md 5 (Backups row), 6.6 and 10; docs/development-plan/00-contracts.md A4, A5, A9, B8, B12, B13 and C6; crates/engine/src/backup/ (finished); crates/engine/tests/model_backup.rs, model_restore.rs, crash_recovery.rs and it_destroy.rs; crates/testkit/src/seeds.rs, model.rs and alloc.rs; compat/drivers/ as a pattern; .github/workflows/nightly.yml.

Goal: Prove that whatever happens during a backup, in the store or during a restore, the result is either the exact state that was asked for or a clear refusal.

Files:
  - Add crates/engine/tests/crash_backup.rs, crates/engine/tests/it_restore_faults.rs, crates/engine/tests/it_restore_keys.rs, crates/engine/tests/mem_backup.rs
  - Change crates/engine/Cargo.toml
  - Add compat/backup/run.sh, compat/backup/README.md
  - Change .github/workflows/nightly.yml

Build:
1. crash_backup.rs, suite "backup". Two simulated machines: one Sim holds the data folder, another the store, so each can crash alone. 1 to 4 tasks commit, with bulk commits, flushes, compaction, new schema versions, branches made, dropped and fast-forwarded, and clock jumps, while backups (full and incremental) and the archive run. The model keeps every version with its sequence number and time, and which commits were acknowledged.
2. Each seed picks some of these: cut the power of the database, of the store, or of both, after a random number of disk calls; the store full, or failing for a while; a cancelled backup; a prune while a backup runs. Then recover, go on with the unfinished backup, and go on working, up to 4 generations.
3. After each generation: verify() finds no problem in any listed backup. Restore one random backup to End, to a random sequence number and to a random time, each into a third fresh Sim. The result equals the model exactly at that moment, with the same branches and schemas. A refusal is right only when the model knows of a gap there. A commit that was acknowledged and archived is never missing.
4. Crash inside restore after a random number of disk calls. The half-made folder never opens as a database. After it is cleared, the same restore gives the same result.
5. it_restore_faults.rs: take one good store with a full backup, two incremental ones and an archive of 6 files. Apply one damage at a time to every object: one flipped bit at 5 places, cut by one byte, cut to zero, removed, replaced by the same kind of object from another backup. verify() names the object. restore either refuses, naming it, or does not need that object and gives the right state. A result that is wrong and not refused is a failure of this slice's goal: stop and report it.
6. it_restore_faults.rs: a store and a log archive of another database under the same names; a store written by format version 2 (VersionTooNew); a restore onto a disk that is too small, refused before the first write.
7. it_restore_keys.rs, encrypted database with 3 tenants: back up; destroy one tenant; restore the older backup with today's keyring: the tenant is KeyDestroyed, the two others are complete, wide scans leave the tenant out. Restore without a keyring: the folder is complete, and opening says what is missing. With the wrong master key: refused. Search every byte of the store for the marker texts of all tenants, for domain keys and for the keyring's magic: none is there. With an old copy of the keyring the tenant comes back: assert it, with a comment that this is the documented limit.
8. mem_backup.rs, listed under mem64 in crates/engine/Cargo.toml: a full backup, an incremental one and a restore of 2 GB of data, each inside 64 MB, while 2 writers go on.
9. compat/backup/run.sh, with the release build, psql and a free port: `backup init`; start a server with experimental.backup and the archive on; load tables through psql; backup_start('full') and wait on backup_status(); more changes; an incremental backup; note time A; drop a table and delete rows; wait until archived_until is past that moment; stop the server with SIGKILL; `backup verify --all`; restore to time A; start the restored folder on another port; compare a sorted dump of every table and the row counts with those saved at time A; then the same with --latest and the last dump. Any difference, a missing table or a wrong exit code ends with exit code 1 and keeps the folders. It prints sizes and seconds, and judges none of them.
10. nightly.yml: one job that builds the program and runs compat/backup/run.sh on Linux x86_64 and aarch64, reported by the existing issue job. The crash suite is picked up by its file name; check that it is. Change nothing else in the workflow, and keep every action pinned.

Tests to write:
- the files above are the tests. In addition a planted mistake must be found, each on a scratch change that is not committed: (a) in cut(), take the state before the locks, (b) apply the Archive edit before the put, (c) copy the last log file without the cut, (d) leave out the note of a new branch. Write in the decision file which test caught each one, and on which seed.
- list in the decision file every crash point of docs/backup.md with the test that reaches it.

Check: `cargo xtask check engine --sim backup`, then `cargo xtask sim backup --seeds 5000`, `cargo xtask mem64 mem_backup` and `compat/backup/run.sh`

Do not build: fixes in the backup code. If a seed finds a fault, keep the failing test, stop, and report the seed and the slice that owns the file.

Done when: 5,000 seeds and every damage end in the right state or a refusal, the planted mistakes were caught, and the nightly job runs the whole path.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## M14-S6 Restore by hand

- **Kind:** Owner
- **Category:** Owner check
- **Stage:** 5
- **Runs after:** M14-S5

### Files

- Add: `docs/runbooks/restore.md`
- Add: `docs/decisions/M14-S6.md`

### How

1. Set up a server with a store and the archive, and fill it with data you know.
2. Delete a table at a time you write down.
3. Restore to the moment before, start the restored copy beside the old one, and compare.
4. Measure how long it took, and note each step where you had to guess.
5. Paste the prompt. It turns your notes into a runbook for the day it is needed.

### Why

On the real day someone will be tired and in a hurry. A runbook written from an actual restore works then. One written from the design does not.

### Impact

You have restored a deleted table once with your own hands, and the steps are written down with real times. Amber tier: documents only, but read the runbook as if you had to follow it at night.

### Owner checklist

- [ ] Build the program: `cargo build --release -p cli`. The binary is `target/release/offshootdb`. Use a folder on another drive or machine for the store, not the drive that holds the data. In the commands below it is `/mnt/store`.
- [ ] Make the store with `offshootdb backup init --to /mnt/store`. Make a new data folder and put this into its `config.toml`: under `[experimental]` `server = true` and `backup = true`; under `[backup]` `store_dir = "/mnt/store"` and `archive = true`. Start the server with `offshootdb serve --data-dir <folder> --init-password-file -` and type a password.
- [ ] With `psql` create two or three tables, or load one of your own applications. Put in enough data that a restore takes minutes, a few gigabytes if you can. Write down the row count of each table.
- [ ] Run `SELECT backup_start('full');` and look at `SELECT * FROM backup_status();` until it says that it is done. Then `offshootdb backup list --from /mnt/store` must show one complete backup, and `offshootdb backup verify --from /mnt/store --latest` must end with exit code 0 (`echo $?`).
- [ ] Change some rows, wait two minutes, change some more. Run `SELECT backup_start('incremental');`. It should copy far less than the full one.
- [ ] Write down the time with its zone: `SELECT now();`. Wait ten seconds. Then make the mistake: `DROP TABLE` on the largest table. Wait ten seconds and insert a few rows into another table, as a business that goes on would.
- [ ] Wait until `archived_until` in `backup_status()` is later than the mistake.
- [ ] Start a stopwatch. Without looking at this list again, restore with the help text alone: `offshootdb restore --help`. The aim is a new folder, at the time you wrote down. Note each point where you hesitated. The backup holds no `config.toml`, so the new folder needs one.
- [ ] Start the restored folder on another port. Compare the row counts with your notes. The table must be there, and the rows you inserted after the mistake must not. Stop the stopwatch.
- [ ] Bring the lost table back into the running database in the way you would do it for a customer, for example with `COPY` out of one and into the other. Note how you handled the rows written after the mistake.
- [ ] Try three things that must fail: a restore into a folder that is not empty; a time in the future; the same restore after you moved one archived log file out of `/mnt/store/arc`. Each must refuse and say why. Put the file back.
- [ ] If you use encryption: restore once without `--keyring` and read the message, then with the current keyring. Decide where the keyring and the master key are kept, on something other than the store, and who can reach them. Keep only the newest keyring.
- [ ] Decide the rules for daily use: how often a full and an incremental backup, how long they are kept, where a second copy lies, who gets told when a backup fails, and how often someone repeats this exercise.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M14-S6 of docs/development-plan/M14-backup-restore.md.

Read first: docs/backup.md; docs/decisions/M14-S5.md; the output of `offshootdb backup --help` and `offshootdb restore --help`; docs/encryption.md, section on the limits of deletion; docs/development-plan/00-contracts.md A10, B13 and B22; the files in docs/runbooks/ if there are any, for their form.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Commit, machine, drive of the data and place of the store: ____
- Size of the database, number of tables and rows: ____
- Full backup: seconds and bytes: ____
- Incremental backup: seconds and bytes: ____
- Time of the mistake, and time asked for in the restore: ____
- Restore: seconds until the command ended, and until the first query worked: ____
- Row counts equal to the notes (yes or no, differences): ____
- Rows written after the mistake absent in the restored copy (yes or no): ____
- Exact commands used for the restore, in order: ____
- Points where the help text was not enough: ____
- How the lost table was brought back into the running database: ____
- Restore into a full folder, into the future and across a missing log file: what each one said: ____
- Encryption used (yes or no); where keyring and master key are kept, in general words: ____
- Full backup every: ____ ; incremental every: ____ ; kept for: ____ ; second copy: ____
- Who is told when a backup fails, and how: ____
- This exercise is repeated every: ____
- Verdict (ready, or not ready and why): ____

Goal: Turn this one real restore into a runbook that a person who did not build the database can follow under stress, and record the owner's verdict.

If a blank is empty, stop and ask for it. Never fill one in, never run a restore in the owner's place, and never write a time or a size that is not in the blanks.

Files:
  - Add docs/runbooks/restore.md
  - Add docs/decisions/M14-S6.md

Write:
1. docs/runbooks/restore.md, under 200 lines, in this order: (a) "First": stop and think, change nothing in the old data folder, do not delete the store, write down the time of the mistake with its zone; (b) which case is this: one table or some rows lost, the whole machine lost, a damaged data folder, a wrong deployment; each with the target to choose (a time, --latest, a sequence number); (c) the steps with the exact commands, each followed by what a good answer looks like and what to do when it differs; (d) how to check the restored copy before anyone uses it; (e) how to bring one table back into the running database, from the owner's own notes; (f) how to switch over completely, and that the restored database needs a new full backup at once, because its archive starts anew; (g) every refusal of the restore command with its meaning; (h) what cannot be brought back: commits after the archive's last minute, anything behind a gap, tenants whose key was destroyed; (i) keys: where they are kept in general words, never a path or a secret, and why only the newest keyring may exist.
2. A section "How long it takes" with the owner's measured times, sizes and machine, and the sentence that other sizes and drives will differ.
3. A section "Daily use" with the owner's rules, an example for cron that runs `psql -c "SELECT backup_start('incremental')"`, and one that runs `offshootdb backup verify --latest` and tells someone when the exit code is not 0. Use placeholders for hosts, names and paths.
4. Check every command and option in the runbook against the help text. If the owner used one that the help text does not show, stop and ask.
5. docs/decisions/M14-S6.md in the format of contracts A10: what was done, the results with every blank in the owner's words, the points where the help text was not enough as a list of suggested changes for a later slice, and the verdict. With "not ready", say first what is missing, and that the Backups row of the feature matrix is not proven by hand.
6. Do not turn on experimental.backup by default. That follows Gate 3 (contracts B22).

Check: none (documents only)

Do not build: code, changes to the help text, other runbooks (M16).

Done when: someone who has never seen the database could follow the runbook from the first line, and every number in it comes from a filled blank.

Rules for this session. Follow every one.
1. Read before you write. Open the files and sections named above first. If the spec, the contracts, a signed design document and the code disagree, stop and report the conflict. Do not pick a side.
2. Tests are part of the slice. Write every test named above in this session, beside the code. Behaviour without a test is not done.
3. Run the check command above yourself and finish only when it passes. Paste its last lines unchanged. List anything it skipped on this machine, such as Linux-only tests on a Mac; CI runs those at merge. If the check is "none", say so.
4. Never make a check pass by weakening it. Do not delete, ignore or loosen a test, raise a limit, lower a threshold, shrink a dataset, replace a golden file, or change a rival's settings or a gate. If one looks wrong, stop and explain why.
5. Every random test prints the seed that replays it. When you find a bug, first add a test that fails on that seed or input, then fix the bug.
6. Disk, time, randomness and background work go only through crates/env. Memory that grows with data holds a budget reservation. Bytes from disk, the network or a user are untrusted: return an error, never panic. Keep unsafe inside crates/kernels, the I/O modules of crates/env, the C boundary of crates/gpu (host.rs, device.rs) and the test allocator, with a SAFETY comment on each use.
7. Change what is written to disk only as this slice says. Any other change needs a version bump, a new golden file, an updated format document and the owner's sign-off. Never write the product name to disk or the network.
8. If this slice names a hot path, run its micro-benchmark before and after, and report both numbers with the machine and the command. They compare two versions on one machine and nothing more. Never say that a target (T1 to T6) or a gate is met; only a gate run on the lab machine shows that.
9. Change only the files listed above, plus docs/decisions/<this slice>.md and a tests/regress_<this slice>.rs in a crate you change. If another file must change, stop and report which one and why. Add no dependency that is not named above. Copy no code from another database; record the paper or source of an idea in the decisions file.
10. Nothing pretends to work. An unfinished or switched-off path returns NotSupported. Never invent a measurement, a test result or the outcome of a step that belongs to the owner.
11. Do not create reviewer or verifier agents and do not use multi-agent workflows. Use another subagent only when this slice cannot be finished without one, on the cheapest model that can do its task, and say why you needed it.
12. Commit in small steps on this slice's own branch, with the tests of the crates you changed passing at each commit. Do not push, merge, tag, publish or deploy unless the person running you asks. If two attempts do not fix the same failure, stop and report what you saw.
13. End with: files changed; commands run and their results; tests added; numbers measured; decisions recorded; anything skipped, undone or unsure.
```

## Milestone check

After every slice has merged, the owner does these by hand. M14-S6 already covers the main path, so these look at the edges.

- **Suites:** `cargo xtask check engine sql cli --sim backup` ends with `CHECK PASSED`, then `cargo xtask sim backup --seeds 20000` runs without a failure.
- **Whole path:** `compat/backup/run.sh` ends with exit code 0. Look at the last nightly run and find its backup job there, on both kinds of processor.
- **Damage a backup on purpose:** copy the store, then in the copy change one byte in the middle of a file in `seg/` with `printf '\xff' | dd of=<file> bs=1 seek=200000 conv=notrunc` (use `\x00` if that byte was already `ff`). `offshootdb backup verify --from <copy> --all` must end with exit code 1 and name that file. A restore that needs it must refuse and leave no database behind.
- **Pull the store away:** while a server with the archive on takes commits, rename the store folder for two minutes, then rename it back. Commits must not stop. `backup_status()` shows the lag growing and then going back to near zero, without a gap.
- **Kill it in the middle:** start a full backup of a few gigabytes, kill the server with `kill -9`, start it again and run `SELECT backup_start('full');`. `backup_status()` must show that most of the bytes were already there. No half backup appears in `offshootdb backup list` as complete.
- **Two databases, one store:** copy a stopped data folder, start both copies with the same store and the archive on. The second to write must stop archiving with a clear error. No file of the first may change.
- **Prune:** run `offshootdb backup prune --from <store> --keep-days 0 --keep-count 1` without `--yes`. Read the list. It must keep the newest backup and every backup that one still needs.
- **Switch off:** set `experimental.backup = false` in a database whose archive is on, and start it. It must refuse and name the switch.
