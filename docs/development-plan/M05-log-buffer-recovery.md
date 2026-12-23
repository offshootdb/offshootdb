# M05 · Log, write buffer, segments and recovery

**Goal:** Build the part of the engine that keeps data safe: a log with group commit, one write buffer for all branches, immutable segment files, a manifest, and recovery after any crash. At the end a program can commit rows, read them at any snapshot, lose power at any moment, and find every acknowledged commit again.<br>
**Phase:** 2, storage engine<br>
**Depends on:** M04 (Gate 1 approved)<br>
**Spec:** sections 6.2, 6.4, 6.6, 9 (2a) and 10; target T6<br>
**Switches:** none<br>
**Reserved ids:** block kinds 16 to 31 (16 to 19 used), log record types 1 to 15 (1 to 4 used), manifest edits 16 to 31 (16 to 19 used), engine tables 1 to 9 (none used), error codes 500 to 599<br>
**Goes live when:** it is merged and the milestone check below has passed. Only later milestones use it until Gate 2 approves the storage engine.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M05-S1 | Write docs/storage.md | Build | 1 | none |
| M05-S2 | Sign the storage design | Owner | 2 | M05-S1 |
| M05-S3 | Scaffold: engine crate | Build | 3 | M05-S2 |
| M05-S4 | Log writer and group commit | Build | 4 | M05-S3 |
| M05-S5 | Write buffer | Build | 4 | M05-S3 |
| M05-S6 | Segment files | Build | 4 | M05-S3 |
| M05-S7 | Manifest | Build | 4 | M05-S3 |
| M05-S8 | Commit path, snapshots and flush | Build | 5 | M05-S4, M05-S5, M05-S6, M05-S7 |
| M05-S9 | Recovery and the crash campaign | Build | 6 | M05-S8 |

## M05-S1 Write docs/storage.md

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/storage.md`

### How

1. Name every byte of the log, segment, manifest and `CURRENT` files.
2. Fix how sequence numbers are given out and when a commit becomes visible.
3. Write the rule that tells a torn tail from real damage, also after several crashes in a row.
4. List the recovery steps in order, and the state after a crash at every possible point.
5. Leave room now for filters, branches and encryption, so M06 to M08 need no new format.

### Why

These bytes and rules decide whether a commit survives a power cut. Changing them after code exists costs far more than arguing about them on paper.

### Impact

Four slices can build log, buffer, segments and manifest at the same time from one document. It unblocks M05-S2. Red tier: bytes on disk and recovery. You read it for the signature in M05-S2.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S1 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/development-plan/00-contracts.md A3, B0 to B8, B21, B25 and C1; DATABASE_SPEC.md 4, 6.2, 6.4, 6.6 and 10; docs/format.md (signed); docs/milestone-1-results.md; crates/env/src/lib.rs; crates/base/src/keyenc.rs. Paper, for ideas only: ARIES.

Goal: Fix the bytes and rules of recovery and of everything stored outside a block. Documents only.

Files:
  - Add docs/storage.md

Build (structures as tables: offset, size, name, meaning):
1. First line: "Status: draft, not signed". Data folder as B4. File header, 4,096 bytes, on each log, segment, manifest and CURRENT file: magic 0 (89, then "LOG", "SEG", "MAN" or "CUR", then 0D 0A 1A 0A), version u16 8, kind u8 10, flags u8 11, checksum u32 12, file id u64 16, created i64 24, random salt 32 to 47, fields of the kind 48 to 111, zeros. Log and manifest checksums start from seed = crc32c(0, salt), so a stale record or a user's value never looks valid.
2. Sequence numbers: one per commit, from 1, below 2^63, on all its rows. No key twice in a commit. A commit is visible once it and all earlier ones are durable and in the buffer.
3. Log record, 64-byte header: length u32 0, checksum u32 4, type u8 8, flags u8 9 (bit 0 sealed), domain u32 12, key id u32 16, rows u32 20, first seq u64 24, durable_seq u64 32, number in the file u64 40 (M08's nonce), commit time i64 48, branch u32 56, part u32 60. These stay readable when a key is destroyed. Records start on multiples of 8. Types: 1 commit (part = how many parts came before), 2 part of a commit (part = its number from 0), 3 next file (payload: id u64), 4 a commit whose rows are already in segments (payload: their ids and metadata; NotSupported until M06-S11). A type 4 record is the only commit in its file: the writer rotates directly before and after it. Parts, for large commits and commits over several encryption domains, stand directly before their type 1 record in one group. Commit time never goes back.
4. Row entry, 16 bytes: op u8, flags u8, key length u16, table u32, schema version u32, row length u32; encode_key bytes; the row: null bitmap, fixed part, variable part. It holds every column, because encode_key folds -0, NaN and numeric scale.
5. Groups: one write padded to 4,096, one sync, only then the next write. Tail rule of B4: at a bad record look for a valid record at every later page start. One whose durable_seq reaches the missing sequence number means Corrupt; none means a torn tail.
6. Each log file header holds the previous file, the offset where its valid records end, and the last seq and commit time before this file. Otherwise a torn tail looks like damage once the next file reuses its numbers. An older file is read exactly to that offset. Type 3 ends a full file, so a deleted newest file is noticed.
7. The last group before a crash has no later record, so damage to it looks like a torn tail. Say so. After 100 ms without commits, and at close, an empty commit covers it.
8. Order everywhere: table, branch, key, newest seq first. Row key = table u32 and branch u32 big-endian, encode_key bytes (with the table's key_desc), inverted seq u64 big-endian.
9. Segment: header page, packed blocks with long values behind them, zeros to 4,096, then index, filter, top and footer pages. Pages reuse the 64-byte open header of docs/format.md with kinds 16 index, 17 filter, 18 top, 19 footer, 4,016 usable bytes, one encryption domain each. Index entry: key end u16, offset difference u32, length u32, key without the page's common prefix. Separators: shortest_separator, but the last row key plus one when two blocks split one key's versions, so a lookup needs exactly one block. Top entry: separator, index page, first filter page, filter page count (0 = no filter). Filter pages: 62 lines of 64 bytes, XXH64 of table, branch and key chooses page, line and 6 bits. The footer holds counts and offsets, never a key, and spare zero bytes: M07 adds a page count there and its branch pages (kind 40) before it.
10. Manifest: groups of a 32-byte header (length, checksum, flags, edit count, group number, next segment id) and edits (type u8, version u8, length u32, payload): 16 add segment (with fixed_seq u64: 0, or for bulk commits the seq that replaces every row's stored 0), 17 remove segment, 18 register schema (with key_desc and each column's missing value), 19 log start. No key bytes in it. Snapshot groups, doubling rule, CURRENT switch as B4. A torn tail forces a new file before the next edit.
11. Recovery steps: lock, CURRENT, manifest, segments, log chain, replay, sync the last log file, new log file, only then delete what nothing names. Running it twice gives the same state. Creating a folder writes CURRENT last.
12. Table of failures (what the client sees, what still works, what ends it): failed sync, disk full before and during a write, read error, missing file, unknown version, no memory, clock going back. After the log write began an error means "outcome unknown until reopened".
13. Table of at least 20 crash points in commit, rotation, flush, manifest rewrite, clean-up and recovery, with the state after each.
14. Rule for M06: a filter on a non-key column may skip values, never a block's keys, which may hide an older match.
15. Room for M07 (manifest edits 48 to 55), M08 and M14. Limits. Three rejected designs. Open questions with defaults.

Check: none (documents only)

Do not build: code, bytes inside a block, branch nodes (M07), key handling (M08).

Done when: every byte has a name, sizes add up, a record and an index page are worked out in hex, and each crash point has one answer.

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

## M05-S2 Sign the storage design

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M05-S1

### Files

- Change: `docs/storage.md`
- Add: `docs/decisions/M05-S2.md`

### How

1. Walk through four crash stories with the document and a pencil.
2. Check one worked example by hand.
3. Decide what happens on a full disk, on a failed sync, and how long old log files stay.
4. Paste the prompt with your answers. It records the signature.

### Why

You are the one who promises users that no acknowledged commit is lost. The person who gives that promise has to follow the argument once without help from code.

### Impact

The bytes and the failure rules are fixed, and M05-S3 can start. Red tier: everything about durability rests on this signature.

### Owner checklist

- [ ] Story 1, torn write. Three commits are written as one group of four pages. Power fails, and only pages 1 and 3 reach the disk. Follow the recovery steps. Good result: none of the three was acknowledged, recovery ends at the first bad record, and the new log file notes where the old one ended.
- [ ] Story 2, crash after a crash. Go on from story 1: the database runs again, uses the same sequence numbers for new commits, and loses power before any flush. Good result: the old torn tail is not taken for damage, and the new commits are all there.
- [ ] Story 3, crash in a flush. Power fails after the segment file got its final name and before the manifest names it. Good result: the file is deleted, and its rows come from the log.
- [ ] Story 4, a drive that goes bad. One byte flips in the middle of the log, then one in the last group. Good result: the first is refused with file and offset. The second cannot be told from a torn write, and the document says so.
- [ ] Take the worked log record in hex. Find length, type, first sequence number and `durable_seq` with a pencil, using only the table. They must match the text next to it.
- [ ] Compare the record's fields with contracts B4, and the segment's parts with DATABASE_SPEC.md 6.3. Nothing may be missing.
- [ ] Decide the full disk rule. Default: below 128 MB free, new commits get `DiskFull`, reads go on, and commits work again when space is back.
- [ ] Decide the failed sync rule. Default: writes stop until the process restarts, reads go on. The sync is never repeated.
- [ ] Decide how many old log files stay after they are no longer needed. Default: none. M14 keeps them for backups.
- [ ] Decide the largest single commit at 64 MB of memory. Default: 4 MB. It grows with the setting `buffer.max_commit_bytes`.
- [ ] Decide what a damaged log does. Default: the database refuses to open. A setting opens it read-only up to the damage, so data can be copied out.
- [ ] If anything is unclear, send it back: run M05-S1 again with your questions, and sign later.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S2 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md; docs/development-plan/00-contracts.md A10, B4, C1 and C5; docs/decisions/README.md.

Goal: Record the owner's decision on the storage design. This slice is documents only. You record; you do not judge or improve the design.

Results from the owner (fill in before pasting):
- Date: ____
- GitHub login: ____
- Story 1, torn write, agrees with the document (yes or no): ____
- Story 2, crash after a crash, agrees (yes or no): ____
- Story 3, crash in a flush, agrees (yes or no): ____
- Story 4, damage in the middle and at the end, agrees (yes or no): ____
- Record worked out by hand matches (yes or no): ____
- Full disk: free space below which commits stop, and what still works: ____
- Failed sync: what stops, and until when: ____
- Old log files kept: ____
- Largest single commit at 64 MB: ____
- Damaged log: refuse, or refuse with a read-only setting: ____
- Exact text changes to docs/storage.md, or "none": ____
- Decision (signed or not signed): ____

Files:
  - Change docs/storage.md
  - Add docs/decisions/M05-S2.md

Build:
1. If any blank above is empty, stop and ask for it. Never fill one in yourself, and never guess what the owner meant.
2. If a story or the hand check says no, or the decision is "not signed", write only docs/decisions/M05-S2.md with the reasons given, leave the status line of docs/storage.md as it is, and say that M05-S1 has to run again. M05-S3 must not start.
3. If it is signed: apply the listed text changes to docs/storage.md word for word. If a change contradicts another part of the document or contracts B4, stop and show both places. Then set the first line to "Status: signed by <login> on <date>, version 1".
4. Put the five decided values into the sections "Failures" and "Limits" of docs/storage.md where they differ from the draft. Change nothing else there.
5. docs/decisions/M05-S2.md, in the format of docs/decisions/README.md: each decision with the owner's reason if one was given, the four stories with their result, who decided and when. State the known limit in one sentence: damage to the last group before a crash cannot be told from a torn write.
6. List the setting names that M05-S3 must give these values: log.min_free_bytes, log.keep_files, log.open_damaged_read_only, buffer.max_commit_bytes.

Check: none (documents only)

Do not build: code, new design, or an answer to an open question the owner left open. List those at the end instead.

Done when: the status line and the decision file agree, and every blank above appears in the decision file with the owner's words.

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

## M05-S3 Scaffold: engine crate

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 3
- **Runs after:** M05-S2

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/sync.rs`
- Change: `crates/base/src/settings/mod.rs`
- Add: `crates/base/src/settings/log.rs`
- Add: `crates/base/src/settings/buffer.rs`
- Add: `crates/base/src/settings/segment.rs`
- Change: `crates/format/src/lib.rs`
- Change: `crates/format/src/header.rs`
- Add: `crates/engine/Cargo.toml`
- Add: `crates/engine/src/lib.rs`
- Add: `crates/engine/src/engine.rs`
- Add: `crates/engine/src/snapshot.rs`
- Add: `crates/engine/src/state.rs`
- Add: `crates/engine/src/recover.rs`
- Add: `crates/engine/src/flush.rs`
- Add: `crates/engine/src/scan.rs`
- Add: `crates/engine/src/stats.rs`
- Add: `crates/engine/src/fuzz.rs`
- Add: `crates/engine/src/fileheader.rs`
- Add: `crates/engine/src/folder.rs`
- Add: `crates/engine/src/rowkey.rs`
- Add: `crates/engine/src/row.rs`
- Add: `crates/engine/src/log/mod.rs`
- Add: `crates/engine/src/log/record.rs`
- Add: `crates/engine/src/log/writer.rs`
- Add: `crates/engine/src/log/reader.rs`
- Add: `crates/engine/src/buffer/mod.rs`
- Add: `crates/engine/src/buffer/arena.rs`
- Add: `crates/engine/src/buffer/table.rs`
- Add: `crates/engine/src/segment/mod.rs`
- Add: `crates/engine/src/segment/layout.rs`
- Add: `crates/engine/src/segment/writer.rs`
- Add: `crates/engine/src/segment/reader.rs`
- Add: `crates/engine/src/segment/index_page.rs`
- Add: `crates/engine/src/manifest/mod.rs`
- Add: `crates/engine/src/manifest/edit.rs`
- Add: `crates/engine/src/manifest/store.rs`
- Add: `crates/engine/src/commit/mod.rs`
- Add: `crates/engine/src/commit/path.rs`
- Add: `crates/engine/src/commit/stages.rs`
- Add: `crates/engine/src/commit/conflict.rs`
- Add: `crates/engine/tests/fuzz_quick.rs`
- Add: `crates/engine/tests/prop_rowkey.rs`
- Add: `crates/engine/benches/log_append.rs`
- Add: `crates/engine/benches/buffer_insert.rs`
- Add: `crates/engine/benches/engine_commit.rs`
- Add: `fuzz/fuzz_targets/log_record.rs`
- Add: `fuzz/fuzz_targets/log_file.rs`
- Add: `fuzz/fuzz_targets/row_bytes.rs`
- Add: `fuzz/fuzz_targets/index_page.rs`
- Add: `fuzz/fuzz_targets/segment_file.rs`
- Add: `fuzz/fuzz_targets/manifest_file.rs`

### How

1. Create the crate with every module and its final signatures.
2. Finish the small shared parts: file header, file names, row keys, the schema list.
3. Add settings, error codes, fuzz targets and empty benchmarks.
4. Every other function returns `NotSupported` with the slice that builds it.

### Why

Four slices build next at the same time. They can only do so if the types between them already exist and no shared file is left to change.

### Impact

M05-S4 to M05-S7 can start together and merge without conflicts. Red tier: the file header and the row key are bytes on disk.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S3 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md (signed, final) and docs/decisions/M05-S2.md; docs/development-plan/00-contracts.md A1 to A6, B0 to B8, B21 and C2; crates/base/src/settings/memory.rs and mod.rs, error.rs, sync.rs, keyenc.rs; crates/env/src/lib.rs; crates/format/src/header.rs and block.rs; crates/format/Cargo.toml and crates/format/tests/fuzz_quick.rs as patterns.

Goal: Create the engine crate with final signatures, and finish the small shared parts that four parallel slices need.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock
  - Change crates/base/src/error.rs, crates/base/src/sync.rs, crates/base/src/settings/mod.rs, crates/format/src/lib.rs, crates/format/src/header.rs
  - Add crates/base/src/settings/log.rs, crates/base/src/settings/buffer.rs, crates/base/src/settings/segment.rs
  - Add crates/engine/Cargo.toml, crates/engine/src/lib.rs, crates/engine/src/engine.rs, crates/engine/src/snapshot.rs, crates/engine/src/state.rs, crates/engine/src/recover.rs, crates/engine/src/flush.rs, crates/engine/src/scan.rs, crates/engine/src/stats.rs, crates/engine/src/fuzz.rs, crates/engine/src/fileheader.rs, crates/engine/src/folder.rs, crates/engine/src/rowkey.rs, crates/engine/src/row.rs
  - Add crates/engine/src/log/mod.rs, crates/engine/src/log/record.rs, crates/engine/src/log/writer.rs, crates/engine/src/log/reader.rs, crates/engine/src/buffer/mod.rs, crates/engine/src/buffer/arena.rs, crates/engine/src/buffer/table.rs
  - Add crates/engine/src/segment/mod.rs, crates/engine/src/segment/layout.rs, crates/engine/src/segment/writer.rs, crates/engine/src/segment/reader.rs, crates/engine/src/segment/index_page.rs, crates/engine/src/manifest/mod.rs, crates/engine/src/manifest/edit.rs, crates/engine/src/manifest/store.rs
  - Add crates/engine/src/commit/mod.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/stages.rs, crates/engine/src/commit/conflict.rs
  - Add crates/engine/tests/fuzz_quick.rs, crates/engine/tests/prop_rowkey.rs, crates/engine/benches/log_append.rs, crates/engine/benches/buffer_insert.rs, crates/engine/benches/engine_commit.rs
  - Add fuzz/fuzz_targets/log_record.rs, fuzz/fuzz_targets/log_file.rs, fuzz/fuzz_targets/row_bytes.rs, fuzz/fuzz_targets/index_page.rs, fuzz/fuzz_targets/segment_file.rs, fuzz/fuzz_targets/manifest_file.rs

Build:
1. Crate engine: depends on base, env, kernels, format, tracing. Tests: testkit, proptest, criterion, env with sim, loom under cfg(loom). Feature fuzzing turns on env/sim. forbid(unsafe_code), the four lints of A2, a [package.metadata.check] table, the three benches as empty criterion groups named like their files.
2. Settings (default; range). log: file_bytes (64 MB; 256 KB to 1 GB), max_record_bytes (64 MB; 64 KB to 1 GB), queue_bytes (5 MB; 128 KB to 1 GB), group_target_bytes (64 KB; 4 KB to 4 MB), group_wait_micros (0; to 10,000), mark_idle_millis (100; 0 is off), keep_files (0), min_free_bytes (128 MB), open_damaged_read_only (false). buffer: table_bytes (5 MB; 64 KB to 1 GB), max_commit_bytes (4 MB; 32 KB to 1 GB), stall_millis (30,000). segment: write_chunk_bytes (256 KB; 64 KB to 4 MB). Values signed in M05-S2 win. lib.rs: check_settings refuses max_commit_bytes over table_bytes or over queue_bytes less 64 KB.
3. error.rs: code() first looks in a table of (variant, text): ReadOnly "a sync failed" 500, "the log is damaged" 501; Corrupt "log record" 510, "log file" 511, "manifest" 520, "segment" 530; Conflict "row changed" 540. sync.rs: add AtomicU32, AtomicBool and Slot<T>, a write-once cell (OnceLock, or a loom Mutex under cfg(loom)).
4. format header.rs: move the body of open_block into open_kind(bytes, kinds: &[u8], opener, scratch). open_block calls it with kinds 1 and 2. No behaviour changes and all M03 tests stay as they are. Export it with frame_block.
5. Complete: fileheader.rs (FileHeader with encode and decode: magic, checksum, then version); folder.rs (paths, parsing of names, create_folders, take_lock through Disk::lock, located(err, path, offset), which puts file and position into a Corrupt error); rowkey.rs (encode, which takes the TableSchema and hands its key_desc to encode_key; no other code encodes a row key; split, separator with both rules of docs/storage.md, upper_bound cut to 1,000 bytes and raised); in state.rs Schemas: get(table, version), latest(table), with(schema). with accepts the same schema again. It refuses another schema under a used version (AlreadyExists), a version that is not the latest plus one, changed key columns or key_desc, and a reused column id with another type. A domain_column is NotSupported("experimental.encryption").
6. Signatures, stubs returning NotSupported("<slice id>"):
   - log (S4; reader S9): LogFileId(u64), LogRecord { kind, flags, domain, key_id, first_seq, rows, commit_micros, branch, part, payload }, Stamp { seed, number, durable_seq }, LogTicket, LogBegin { file, prev_file, prev_end, base_seq, base_micros }, LogWriter as B4 plus start(env, settings, budget, begin), append_all(Vec<LogRecord>), durable_seq(), current_file(), failure(), stop(); LogReader as B4 plus end() -> LogEnd { file, offset, torn }.
   - row, buffer (S5): RowLayout, RowsBuilder, RowEntry, parse_rows; WriteTable { new, admit, insert, newest, iter, freeze, usage }, Admission, TableIter.
   - segment (S6): SegmentMeta { id, level, bytes, rows, deletes, blocks, index_pages, filter_pages, top_pages, min_seq, max_seq, fixed_seq }, SegmentWriter { create, push, finish, abandon }, SegmentReader { open, newest, iter, verify }, SegmentIter.
   - manifest (S7): Edit as B4 with empty enums BranchEdit and KeyEdit; State { segments, schemas, log_start, next_segment }; Manifest as B4 plus create(env), state(), next_segment_id().
   - scan.rs: trait RowSource: Send { seek(&mut self, from: &[u8]), key(&self) -> Option<&[u8]>, op(), schema(), values(&mut self, columns, out), next() }, Found { seq, op, values }, KeyRange { low, high: Bound<Vec<Value>> }, where a bound may hold only the first key columns and low is the end that sorts first (on a descending column the greater value), ScanFilter (terms joined by AND, a hint: rows that fail may still come back), ScanOrder { Forward, Backward }, the order of the row keys or its reverse; Snapshot::scan takes it as its last argument.
   - commit: all types of B5 and B8; WriteBatch { ops, schema_versions: BTreeMap<TableId, u32> } (no entry means the latest version). CommitRequest has two lists of Condition: conditions, set by the product itself and never behind a switch, and client_conditions, asked for by a client and behind experimental.safe_retries. Engine and Snapshot as B5; recover, flush, EngineStats for S8.
7. fuzz.rs, complete: each target runs as given and again with checksums repaired. File targets put the bytes on a Sim disk. fuzz_quick.rs has one test per target.

Tests to write:
- prop_rowkey.rs (property), with mixed key_desc: byte order equals table, branch, key, newest first; for any last < first the separator is above last and at most first; with versions of one key split, a lookup at any seq picks the block that holds its answer.
- unit: file headers round-trip, every flipped bit is Corrupt, version 2 is VersionTooNew; each rule of Schemas; every setting refuses values outside its range; file names over 999999.

Check: `cargo xtask check base format engine --fuzz log_record,log_file,row_bytes,index_page,segment_file,manifest_file`

Do not build: any stub's body.

Done when: the check passes, and M05-S4 to M05-S7 need no change to a mod.rs, lib.rs or Cargo.toml.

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

## M05-S4 Log writer and group commit

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M05-S3

### Files

- Change: `crates/engine/src/log/writer.rs`
- Change: `crates/engine/src/log/record.rs`
- Change: `crates/engine/benches/log_append.rs`
- Add: `crates/engine/tests/crash_log.rs`
- Add: `crates/engine/tests/prop_log_record.rs`
- Add: `crates/engine/tests/golden_log.rs`
- Add: `crates/engine/golden/v1/log-records.bin`
- Add: `fuzz/corpus/log_record/`

### How

1. Encode and decode one log record, with its length, checksum and `durable_seq`.
2. Collect waiting records into one group, write the group with one direct write, sync once, then wake every waiter.
3. Rotate to a new file by size or on request, and note in the new file where the old one ended.
4. Treat a failed write or sync as final: every waiter and every later call gets an error.
5. Prove it on the simulator with crashes at every step.

### Why

A commit is only as durable as this file. Grouping is what makes one sync per commit affordable.

### Impact

Commits from many sessions share one sync, and a failed sync can no longer be mistaken for success. It unblocks M05-S8 and M05-S9. Red tier: durability.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S4 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/development-plan/00-contracts.md A2, A3, A4, B2, B4 and B21; docs/storage.md, sections on the file header, the log, groups and failures (signed, the byte layout is final); crates/engine/src/log/, crates/engine/src/fileheader.rs and crates/engine/src/folder.rs (from M05-S3); crates/env/src/lib.rs and crates/env/src/sim/faults.rs; crates/testkit/src/seeds.rs.

Goal: Write the append side of the log. Many callers append at once, one background task writes and syncs them as a group, and each caller learns the truth about its own record.

Files:
  - Change crates/engine/src/log/writer.rs, crates/engine/src/log/record.rs, crates/engine/benches/log_append.rs
  - Add crates/engine/tests/crash_log.rs, crates/engine/tests/prop_log_record.rs, crates/engine/tests/golden_log.rs, crates/engine/golden/v1/log-records.bin
  - Add fuzz/corpus/log_record/

Build:
1. record.rs: encode(rec: &LogRecord, stamp: &Stamp, out: &mut Vec<u8>) and decode(bytes: &[u8], seed: u32) -> Result<Option<(LogRecord, Stamp, usize)>>, exactly as docs/storage.md lays them out. None means "only zeros from here to the end of the page". Reject a length under 64, over log.max_record_bytes or past the input before allocating. The checksum starts from the file's seed and covers every byte of the record except itself. An unknown type is VersionTooNew, a non-zero reserved byte or unknown flag is NotSupported, everything else Corrupt.
2. LogWriter holds a mutex-guarded queue: pending encoded bytes, the ticket of the last record, and for the file at the queue's end its id, seed and next record number. append_all() encodes all its records into the queue or none, under a BudgetLine::WriteBuffer reservation capped at log.queue_bytes, stamps them with the current durable_seq, returns the ticket of the last, and wakes the writer task. It never touches the disk and never waits. A full queue is OverBudget. append() is append_all of one.
3. LogWriterTask (env Task): each step swaps out the whole queue, pads it with zeros to 4,096, does one write_at, one sync_data, then publishes the durable ticket and durable_seq (the highest type 1 record in the group; at start it is the header's base seq) and wakes waiters. Never start a write before the sync of the one before has returned: the tail rule rests on this. When the queue is empty it returns Idle. When a group is smaller than log.group_target_bytes and log.group_wait_micros is set, it waits that long once.
4. wait(ticket) uses env.tasks.wait_until and returns Ok only when the durable ticket has reached it. No lock is held while waiting.
5. Failure: if write_at or sync_data fails, store the error, mark the writer failed for good, wake everyone. wait() and append() then return SyncFailed (DiskFull when the write failed for space and nothing of the group was acknowledged). Never retry a sync and never reuse the file. Tickets that were durable before still return Ok.
6. rotate() puts a mark into the queue, picks the next file's id and salt at once, so later appends are encoded for the new file, and returns the id without waiting. When the task reaches the mark: finish the current group; write the next file under tmp/ with a header that holds the old file's id, the end of its valid records, last seq and last commit time; sync it, rename it into log/, sync the folder; append a type 3 record to the old file and sync; then switch, and only now current_file() returns the new id. A left-over file of that name in tmp/ is removed first. append_all puts such a mark in front of its records when the file's end plus the queued bytes passes log.file_bytes. The task never rotates on its own, because waiting records already carry the old file's seed. start() makes its first file the same way.
7. stop() refuses new appends, writes and syncs what is queued, and ends the task.
8. Counters: log_groups_total, log_group_records (histogram), log_sync_micros (histogram).

Tests to write:
- prop_log_record.rs (property): any record round-trips; any single flipped bit is an error, never a different record; a record decoded with another file's seed is Corrupt.
- crash_log.rs, suite "log": 1 to 16 client tasks append single records and sets of 2 to 5, rotate at random, and note which waits returned Ok. Crash after a random number of disk calls with torn, dropped and reordered unsynced writes and lost renames. Read the files back with a loop over decode in the test file (LogReader comes in M05-S9), each file up to the end its successor names. Every acknowledged record is present, in order and unchanged; no record appears that was never appended; no set is half acknowledged.
- crash_log.rs: with sync_error_rate set, no wait returns Ok for a record in or after the failed group, and every later append fails. With disk_full_at set, the waiters get DiskFull.
- golden_log.rs (golden): log-records.bin holds one record of each type and one padded group, with a fixed salt.
- unit: a full queue returns OverBudget and leaves the queue usable; padding is right when a group ends exactly on 4,096; records after rotate() carry the new file's seed and start at number 0; stop() with a full queue loses nothing.

Check: `cargo xtask check engine --sim log --fuzz log_record`

Hot path: `cargo xtask bench log_append` (records of 200 bytes, 1 and 16 writers, real disk). The code is new, so there is no "before"; save the first numbers with --save before.

Do not build: LogReader's recovery rules (M05-S9), the commit path and payload meaning (M05-S8), encryption of records (M08-S5).

Done when: no simulated crash loses an acknowledged record over 200 seeds, a failed sync is final, and 16 writers share syncs (log_group_records shows groups larger than one).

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

## M05-S5 Write buffer

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M05-S3

### Files

- Change: `crates/engine/src/row.rs`
- Change: `crates/engine/src/buffer/arena.rs`
- Change: `crates/engine/src/buffer/table.rs`
- Change: `crates/engine/benches/buffer_insert.rs`
- Add: `crates/engine/tests/prop_row.rs`
- Add: `crates/engine/tests/model_buffer.rs`
- Add: `crates/engine/tests/loom_buffer.rs`
- Add: `crates/engine/tests/golden_row.rs`
- Add: `crates/engine/golden/v1/rows.bin`
- Add: `fuzz/corpus/row_bytes/`

### How

1. Turn rows into compact bytes once. The log and the buffer share those bytes.
2. Keep all branches in one sorted skip list: table, branch, key, newest version first.
3. One writer at a time adds rows, while any number of readers walk the list without a lock.
4. Ask for the memory before the commit starts, so adding rows can never fail halfway.
5. Prove the reader and writer steps with loom, which tries every interleaving.

### Why

Every commit lands here first and every read looks here first. A reader that waits for a writer, or sees half a row, would break both speed and isolation.

### Impact

Recent rows of all branches are in memory, sorted and countable to the byte. It unblocks M05-S8. Red tier: the row bytes go into the log, and wrong visibility here breaks isolation.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S5 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md, sections on row entries, order and limits (signed, final); docs/development-plan/00-contracts.md A2, A4, B1, B2, B5 and B25; DATABASE_SPEC.md 6.1 and 6.2; crates/engine/src/row.rs, buffer/, rowkey.rs, scan.rs and state.rs (from M05-S3); crates/base/src/sync.rs, budget.rs and types.rs; crates/base/tests/loom_budget.rs as a pattern.

Goal: Build the row bytes shared by log and buffer, and one sorted table in memory for all branches, with one writer at a time and readers that never wait.

Files:
  - Change crates/engine/src/row.rs, crates/engine/src/buffer/arena.rs, crates/engine/src/buffer/table.rs, crates/engine/benches/buffer_insert.rs
  - Add crates/engine/tests/prop_row.rs, crates/engine/tests/model_buffer.rs, crates/engine/tests/loom_buffer.rs, crates/engine/tests/golden_row.rs, crates/engine/golden/v1/rows.bin
  - Add fuzz/corpus/row_bytes/

Build:
1. row.rs. RowLayout::new(&TableSchema) works out the offset of each column once. encode_row: null bitmap, a fixed part (values of fixed width; for variable ones the u32 end of their bytes), then the variable bytes. Null takes its fixed width as zeros. read(row, column) -> Result<Option<Value>> finds one column without decoding the others. None means that this schema version lacks the column; the caller then uses ColumnDef.missing or Null (B5). Every length and offset is checked, text must be UTF-8, ends must not go back, and a wrong value is Corrupt { what: "log record" }.
2. RowsBuilder: put(schema, layout, row) and delete(schema, key). Both encode the key with schema.key_desc. finish() -> (Arc<[u8]>, Vec<u32>): the row entries of docs/storage.md and the offset of each entry. parse_rows(payload) returns the same offsets from bytes and checks every entry. The commit's bytes are held once for the buffer and copied once into the log queue.
3. arena.rs, safe code only. A table owns fixed directories of base::sync::Slot. Behind them are slabs of nodes (1,024 each), slabs of links (4,096 AtomicU32 each) and the commits' byte runs (two levels of 1,024 slots). A slab never moves and is freed only with the table. Under cfg(loom) slabs hold 4 entries.
4. A node is made of atomics: table and branch in one u64, the first 8 key bytes as a big-endian u64, seq, the run number with the entry's offset, first link and height. Compare the two u64 first, then the key bytes in the run, then seq in descending order. Node 0 means "end".
5. table.rs, a skip list with up to 12 levels and a chance of 1 in 4 per level, taken from a hash of the node number, so equal input gives an equal shape. The writer fills a node with relaxed stores, sets its own links, then links it in from the bottom up with release stores. Readers load links with acquire. Nothing is ever unlinked.
6. admit(seq, rows, bytes) -> Result<Option<Admission>>: cost is bytes + 64 + 48 per row. None when the table is frozen, used plus cost passes its limit, or any directory has no free slot. Otherwise grow the BudgetLine::WriteBuffer reservation, make all slabs and slots the commit needs now, and return the Admission. OverBudget leaves the table unchanged. Only one Admission may be alive, and seq must be above every one in the table; anything else is InvalidArgument. Dropping it unused gives the room back.
7. insert(admission, branch, run, offsets) cannot fail. It takes the seq from the Admission.
8. newest(schema, branch, key, max_seq, columns) -> Result<Option<Found>>, the key encoded through rowkey.rs with the schema's key_desc; no columns means that only seq and op are wanted. iter() gives a TableIter that implements RowSource and holds an Arc of the table. Its seek_before(row_key) goes to the last node below a key, searched from the top level down; M06-S9 scans backwards with it. Rows added while it runs may appear, and the caller skips them by seq.
9. freeze() makes every later admit return None. usage() gives rows, bytes, lowest and highest seq, and first_log, the log file that was current when the table was made.

Tests to write:
- prop_row.rs (property): every type round-trips bit for bit, NaN payloads, -0 and numeric scale included; empty text, a 1 MB value, 1,600 columns, all nulls; every cut and every flipped byte gives an error or a value that fits its type.
- model_buffer.rs (model): random commits over 5 branches, 3 tables (one with a key of three columns in mixed directions) and few keys against a BTreeMap ordered by row key, the order worked out from the values and not from encode_key. newest, seek and seek_before agree at every max_seq, for keys that exist, keys between them, below the first and above the last.
- loom_buffer.rs: one writer adds two commits while a reader looks up and another walks the list. A reader never sees an unfinished node, never misses a commit that was linked before it started, and never sees rows out of order.
- unit: a table that is full, one commit exactly at the limit, OverBudget in the middle of admit, a dropped Admission, 0 rows; after the table is dropped the budget line is back at 0.
- golden_row.rs (golden): rows.bin holds a put of every type and a delete.

Check: `cargo xtask check engine --fuzz row_bytes`

Hot path: `cargo xtask bench buffer_insert` (inserts of 1 and 100 rows; lookups with and without a writer running). Save the first numbers with --save before.

Do not build: the switch from a full table to a new one, the commit lock and visible sequence numbers (M05-S8), writing a table to disk (M05-S6, M05-S8), looking up ancestors of a branch (M07-S5).

Done when: loom finds no bad interleaving, the model agrees on all seeds, the crate still forbids unsafe code, and the budget line never passes the table's limit.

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

## M05-S6 Segment files

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M05-S3

### Files

- Change: `crates/engine/src/segment/layout.rs`
- Change: `crates/engine/src/segment/index_page.rs`
- Change: `crates/engine/src/segment/writer.rs`
- Change: `crates/engine/src/segment/reader.rs`
- Add: `crates/engine/tests/prop_segment.rs`
- Add: `crates/engine/tests/crash_segment.rs`
- Add: `crates/engine/tests/mem_segment.rs`
- Add: `crates/engine/tests/golden_segment.rs`
- Add: `crates/engine/golden/v1/segment.seg`
- Add: `crates/engine/golden/v1/segment.rows`
- Add: `fuzz/corpus/index_page/`
- Add: `fuzz/corpus/segment_file/`

### How

1. Take rows in order, fill blocks with the writer from M03, and pack them one after another.
2. Remember a short separator key for each block and put these into 4 KB index pages.
3. Finish with top pages and a footer, sync, and only then give the file its real name.
4. Read back one key with one index page and one block, or walk all rows in order.
5. Check every length and offset, so a damaged file is an error and never a crash.

### Why

Segments are where data lives for good. A file that is half written but looks complete would lose rows without anyone noticing.

### Impact

A sorted stream of rows becomes one immutable, checked file, and M06 can add filters and a cache without new bytes. It unblocks M05-S8. Red tier: bytes on disk.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S6 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md, sections on the file header, order and the segment file (signed, final); docs/format.md, sections on the open header and long values; docs/development-plan/00-contracts.md A2 to A4, B2, B3, B4 and B6; DATABASE_SPEC.md 6.3; crates/engine/src/segment/, rowkey.rs, fileheader.rs, folder.rs, scan.rs (from M05-S3); crates/format/src/writer.rs, reader.rs, longvalue.rs and header.rs.

Goal: Write a sorted stream of row versions into one immutable file, and read it back by key or in order. A file with its final name is always complete.

Files:
  - Change crates/engine/src/segment/layout.rs, crates/engine/src/segment/index_page.rs, crates/engine/src/segment/writer.rs, crates/engine/src/segment/reader.rs
  - Add crates/engine/tests/prop_segment.rs, crates/engine/tests/crash_segment.rs, crates/engine/tests/mem_segment.rs, crates/engine/tests/golden_segment.rs, crates/engine/golden/v1/segment.seg, crates/engine/golden/v1/segment.rows
  - Add fuzz/corpus/index_page/, fuzz/corpus/segment_file/

Build:
1. layout.rs: the footer's fields, and a check that the regions stand in order, lie on 4,096, do not overlap and add up to the file's length. Pages are made with format's frame_block and opened with open_kind, kinds 16 to 19, then padded with zeros to 4,096.
2. index_page.rs: IndexPageBuilder::try_add(separator, offset, length) -> bool. False means that the page is full, or that the offset difference passes u32. One entry with a key of MAX_KEY_BYTES always fits. The common prefix is recomputed as entries arrive, and the size check uses it. IndexPage::parse checks counts, rising key ends and strictly rising keys. find(row_key) returns the last entry at or below the key by bisection. Top pages use the same code with their own entry fields; the last one also holds the segment's upper bound from rowkey::upper_bound.
3. writer.rs: create(env, id, temperature, budget) removes a left-over tmp/<id>.seg, opens a new one with direct I/O and keeps a BudgetLine::WriteBuffer reservation in step with its own buffers plus the block writer's memory_bytes(). push(schema, meta, row) refuses a row key that is not above the last one (InvalidArgument). It gathers rows up to 1,024 or 256 KB and hands them to a BlockWriter with target schema.block_bytes and long value limit 8,192. When table or schema version changes, call finish on the block writer until pending_rows() is 0, then start a new one. When is_full(), call finish once; what is left stays pending.
4. For each EncodedBlock append its bytes to the output buffer without padding, and add an index entry with rowkey::separator(last key of the block before, first key). BlockStats keys lack the table id, so put it in front. The first entry of a segment uses the whole first row key. Write full chunks of segment.write_chunk_bytes, and keep the rest that is under 4,096.
5. finish(): last blocks, zeros to 4,096, index pages, no filter pages yet (count 0), top pages, footer; sync_data; rename to seg/<id>.seg; sync_dir(seg). Return SegmentMeta. On any error remove the tmp file and return the first error. finish without rows is InvalidArgument. abandon() and Drop remove the tmp file.
6. reader.rs: open(env, meta, schemas, budget) compares the file's length and id with meta, reads header and footer in one read_many, then the top pages, which stay in memory under BudgetLine::TopIndex. Every error names file and offset through folder::located. A missing file is NotFound { what: "segment" }.
7. newest(table, branch, key, max_seq, columns) -> Result<Option<Found>>: row key with the table's key_desc from schemas, top entry, one index page, one data block (the 4 KB pages around it), BlockReader::find. Never a second block: the separators guarantee it. A column that the block's schema version lacks comes back as its ColumnDef.missing value, or Null (B5). SegmentMeta.fixed_seq other than 0 means: every row reports that seq, and newest returns None when it is above max_seq.
8. SegmentIter implements RowSource. It holds one block at a time. BlockReader borrows its bytes, so open it once per batch of 1,024, decode meta, keys and the asked columns into owned vectors, and drop it. When decoded_bytes for a column passes 1 MB, read that column row by row instead. Long values go through format's LongValues trait, at block offset plus block length plus the reference's offset. Hold a BudgetLine::Query reservation for what is in memory.
9. verify() reads every byte: checksums, row order across blocks, separators against real keys, counts and seq range against the footer. M16's checker will call it.

Tests to write:
- prop_segment.rs (property): random tables with mixed key_desc, two schema versions, branches, many versions per key, deletes and values of 0 B to 3 MB. iter returns exactly the input. newest equals a search over the input for existing keys, keys between them and every seq, and reads one index page and one block (count the reads).
- prop_segment.rs: versions of one key over three blocks; one row; keys of MAX_KEY_BYTES; block targets of 4 KB, so that there are several top pages.
- crash_segment.rs, suite "segment": crash after a random number of disk calls. A file in seg/ always passes verify; anything else is only in tmp/. With disk_full_at, finish returns DiskFull and tmp/ is empty.
- mem_segment.rs (memory): writing and walking a 64 MB segment stays under 12 MB of heap (the block writer alone may hold 4 MiB of raw rows), and never above what is reserved plus 256 KB.
- golden_segment.rs (golden): segment.seg against segment.rows, read only. One changed byte anywhere outside the zero padding makes verify fail.
- unit: a wrong file length, a wrong id, a truncated file and a footer with crossed offsets are errors.

Check: `cargo xtask check engine --sim segment --fuzz index_page,segment_file`

Do not build: filters, the memory index or a cache (M06), sealing (M08), choosing which segments to read (M05-S8).

Done when: no crash leaves a broken file under seg/, a lookup costs one index page and one block, and no damaged file panics.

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

## M05-S7 Manifest

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M05-S3

### Files

- Change: `crates/engine/src/manifest/edit.rs`
- Change: `crates/engine/src/manifest/store.rs`
- Add: `crates/engine/tests/prop_manifest.rs`
- Add: `crates/engine/tests/crash_manifest.rs`
- Add: `crates/engine/tests/golden_manifest.rs`
- Add: `crates/engine/golden/v1/manifest.man`
- Add: `crates/engine/golden/v1/current.bin`
- Add: `fuzz/corpus/manifest_file/`

### How

1. Write each change to the list of files as one checked group: all of it counts, or none.
2. Rewrite the whole list into a new file when the old one has doubled.
3. Switch to the new file with one small rename that is synced before anything depends on it.
4. On opening, read the groups back and tell a torn last write from real damage.

### Why

The manifest says which files are the database. If an edit applied by half, rows would appear twice or vanish.

### Impact

Flush, compaction, branches and key deletion get one safe way to change the set of files. It unblocks M05-S8. Red tier: durability and bytes on disk.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S7 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md, sections on the file header, the manifest, failures and crash points (signed, final); docs/development-plan/00-contracts.md A2 to A4, B1, B4, B7, B8 and B21; crates/engine/src/manifest/, state.rs, fileheader.rs, folder.rs (from M05-S3); crates/env/src/lib.rs and crates/env/src/sim/faults.rs; crates/testkit/src/seeds.rs.

Goal: Keep the list of segments, schemas and the log start in a file of edits. Each apply is all or nothing, and durable when it returns.

Files:
  - Change crates/engine/src/manifest/edit.rs, crates/engine/src/manifest/store.rs
  - Add crates/engine/tests/prop_manifest.rs, crates/engine/tests/crash_manifest.rs, crates/engine/tests/golden_manifest.rs, crates/engine/golden/v1/manifest.man, crates/engine/golden/v1/current.bin
  - Add fuzz/corpus/manifest_file/

Build:
1. edit.rs: encode and decode for edits 16 to 19 and for one group. Check every count and length before allocating. An unknown edit type or edit version is VersionTooNew; a database written by a newer program must not lose edits without a word. A decoded schema has to pass TableSchema::validate.
2. State::apply(edits) works on a copy and checks: AddSegment with a used id is AlreadyExists, except that RemoveSegment then AddSegment of the same id in one call is allowed when only the level differs (M06 moves segments that way); RemoveSegment of an unknown id is NotFound; LogStart that goes back is InvalidArgument; RegisterSchema follows Schemas::with. next_segment is one above every id ever added and never goes down, also after removals. An empty edit list is Ok and writes nothing.
3. Manifest holds a mutex with the file, the end offset, the group number, the size of the last snapshot, and an Arc<State>. apply(edits): check on the copy; encode one group (over 16 MB is InvalidArgument); one direct write at the end offset, padded to 4,096; one sync_data; then publish the new state. No wait_until under the mutex.
4. Errors in apply. A failed check changes nothing. DiskFull from the write leaves state and end offset as they were, and the next apply writes at the same offset; this is safe because nothing there was acknowledged. Any other write error and every sync error is final: this and all later calls return SyncFailed.
5. Rewrite: when the file is over 1 MB and over twice the last snapshot, after the edit itself is durable. Write tmp/<n+1>.man (remove a left-over one first) with a header and snapshot groups of at most 1 MB, the last one marked as the end. sync_data, rename into manifest/, sync_dir(manifest). Write CURRENT.tmp (one file header page whose file id is n+1), sync_data, rename to CURRENT, sync the root folder. Only then remove the old file; a failure to remove it is a warning.
6. If the rewrite fails before the rename of CURRENT (DiskFull, for example), remove the new files, go on with the old one, return Ok for the edit, and try again after another 1 MB. If the rename or the folder sync after it fails, nobody knows which file is current: fail for good.
7. create(env): folders and log file 1 exist already. Write file 1 with an empty snapshot and log start 1, then CURRENT, in the order of step 5. CURRENT comes last, so it proves that creation finished.
8. open(env): read CURRENT, then the file it names, in chunks of 1 MB under a BudgetLine::Process reservation held by the caller. Group numbers rise by exactly one. The snapshot must be complete, or Corrupt. At a bad group look at every later page start: a valid group with a higher number means Corrupt { what: "manifest" } with file and offset; none means a torn tail, and state ends before it. After a torn tail write a new file as in step 5 before open returns, so nothing is ever appended behind torn bytes.
9. CURRENT missing is NotFound { what: "CURRENT" }; recover.rs decides what that means. A file named by CURRENT that is missing is Corrupt. open never deletes a file it does not know.
10. next_segment_id() hands out ids from memory. An id that was handed out and not used before a crash may come again, so recovery removes unknown files in seg/ first (M05-S9).

Tests to write:
- prop_manifest.rs (property): random valid and invalid edits against a simple model. After each apply and after each reopen the state is equal. Group encoding round-trips, and any flipped bit is an error.
- crash_manifest.rs, suite "manifest": random applies with a small rewrite limit (a test-only constructor argument). Crash after a random number of disk calls with every crash fault on, up to 3 times in a row, also inside open. The state after reopening equals the model after k applies, with k at least the acknowledged ones and at most one more.
- crash_manifest.rs: with sync_error_rate, no apply returns Ok after the first failure. With disk_full_at, later applies work once space is back, and nothing acknowledged is lost.
- golden_manifest.rs (golden): both files are read and give the expected state; a flipped byte in the middle group is Corrupt, in the last group the state ends one group earlier.
- unit: 0 segments, 20,000 segments (over several snapshot groups), a move of one segment to another level in one call; any other reuse of an id is refused.

Check: `cargo xtask check engine --sim manifest --fuzz manifest_file`

Do not build: branch and key edits (M07, M08), deleting segments or log files (M05-S8, M05-S9), reading segment files.

Done when: over 200 crash seeds each apply is there completely or not at all, and no acknowledged edit is missing.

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

## M05-S8 Commit path, snapshots and flush

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 5
- **Runs after:** M05-S4, M05-S5, M05-S6, M05-S7

### Files

- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/scan.rs`
- Change: `crates/engine/src/stats.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/stages.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Change: `crates/engine/benches/engine_commit.rs`
- Add: `crates/engine/tests/model_engine.rs`
- Add: `crates/engine/tests/it_commit.rs`
- Add: `crates/engine/tests/it_flush.rs`

### How

1. Check and encode a commit before taking the commit lock, so the lock is held only for a moment.
2. Under the lock: look for conflicts, take the next sequence number, queue the log record, add the rows to the buffer.
3. Outside the lock: wait until the log is on disk. Only then can anyone see the rows.
4. Read by asking the buffer and every segment, and keep the newest version the snapshot may see.
5. Write full buffers to segments in the background, and let go of log files only after the manifest knows the segment.

### Why

This is where the parts become a database. The order of these steps decides whether a reader can ever see a commit that a crash would take back.

### Impact

Rows can be committed, read at any snapshot and moved to disk, with first commit wins. It unblocks M05-S9. Red tier: durability and isolation.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S8 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md (signed, final); docs/development-plan/00-contracts.md A2 to A4, B2, B4, B5, B8 and B22; DATABASE_SPEC.md 4 and 6.2; all of crates/engine/src/; crates/testkit/src/model.rs and seeds.rs.

Goal: Join log, buffer, segments and manifest into an engine that commits, reads and flushes. A commit is visible only when it is durable, and always as a whole.

Files:
  - Change crates/engine/src/engine.rs, crates/engine/src/snapshot.rs, crates/engine/src/state.rs, crates/engine/src/flush.rs, crates/engine/src/scan.rs, crates/engine/src/stats.rs, crates/engine/src/recover.rs
  - Change crates/engine/src/commit/path.rs, crates/engine/src/commit/stages.rs, crates/engine/src/commit/conflict.rs, crates/engine/benches/engine_commit.rs
  - Add crates/engine/tests/model_engine.rs, crates/engine/tests/it_commit.rs, crates/engine/tests/it_flush.rs

Build:
1. state.rs: View { active, frozen (newest first), segments, state } behind Mutex<Arc<View>>. visible_seq() = min(log.durable_seq(), applied_seq). A snapshot reads visible_seq, clones the view and registers its seq in the live list, all under the view mutex. Dropping it takes the seq off the list. snapshot_at: a seq above visible is InvalidArgument, below the oldest kept seq (0 until M06) NotFound. A branch other than MAIN is NotFound { what: "branch" }.
2. path.rs, before the lock: reads, client_conditions, idempotency or actor set is NotSupported, naming experimental.serializable, experimental.safe_retries or experimental.audit. conditions are NotSupported("M08-S6"): no switch gates them. Check each row: schema version known, number and types of values, no null where forbidden, key length. Of several operations on one key keep the last. Encode with RowsBuilder. A cost above buffer.max_commit_bytes is InvalidArgument naming the setting. No writes at all: return the visible seq and write nothing.
3. Under the commit mutex, with no wait_until inside: (a) refuse when writes are stopped (ReadOnly) or disk space is low (DiskFull); (b) run the stages in order; they may add rows to ctx.extra; AlreadyDone(info) leaves the lock and waits until info.seq is visible; (c) seq = last + 1, commit time = max(clock, last time); (d) admit in the active table; when it is full and nothing is frozen, switch: log.rotate(), new table with that file as first_log, freeze the old one; (e) append_all, cut into parts at row borders when over log.max_record_bytes; (f) insert, then store applied_seq with release. Only after (e) succeeded does last advance, so a refused commit uses no number.
4. If (d) finds a frozen table still there, or (e) is OverBudget, drop the admission, leave the lock, wait_until there is room, and begin again at (a). After buffer.stall_millis return Timeout.
5. commit waits for its ticket. An error there stops all writes for good (ReadOnly "a sync failed"); reads go on at the last visible seq. Its doc comment says: after such an error the outcome is unknown until the database is reopened. commit_async returns CommitTicket { seq(), wait() }.
6. conflict.rs: with req.snapshot = Some(s), a written key whose newest version, visible or not, has seq > s is Conflict { why: "row changed" }. Skip segments whose max_seq <= s. s above last is InvalidArgument.
7. Disk space: compare free_bytes with log.min_free_bytes at open, after each 1 MB of log, and at most once a second while low. Flush and clean-up go on while commits are refused.
8. A small task writes the empty commit of docs/storage.md after log.mark_idle_millis, only if the newest commit has rows. close() stops new calls (ShuttingDown), writes that mark, stops the tasks and gives the lock back. It does not flush.
9. scan.rs, ScanOrder::Forward; Backward is NotSupported("M06-S9"). A heap merges RowSource of active, frozen and all segments by row key. The same row key in two sources counts once. Per key take the first version with seq <= the snapshot, skip the rest, leave out deletes. A bound with fewer columns than the key covers every key that starts with it: Included takes them, Excluded leaves them out. Batches end at 1,024 rows or 1 MB, under a BudgetLine::Query reservation. The filter is ignored for now. get asks every source and keeps the highest seq; get_many loops. M06 replaces the search, not the results.
10. flush.rs: FlushJob, used by the task and by recovery, in short steps: wait until log.durable_seq() covers the table and log.current_file() has reached the next table's first_log, or the manifest could name a log file that does not exist yet; write a hot segment, 1,024 rows per step; apply [AddSegment, LogStart(first_log of the next table)] in one call; install the new view; remove log files below LogStart, oldest first, keeping log.keep_files. DiskFull or OverBudget: abandon the file, keep the table, try again after a second. Any other error stops writes.
11. register_schema goes through the manifest, then the view. recover.rs: only the path for an empty folder: create the folders, log file 1, then Manifest::create. A folder that has CURRENT is NotSupported("M05-S9").

Tests to write:
- model_engine.rs (model, Sim without faults, tables of 64 KB): commits, deletes, old snapshots, snapshot_at, stale commits, ranges with full and partial bounds, a second schema version that adds a column with a missing value, against a BTreeMap of all versions.
- it_commit.rs: 8 tasks raise one counter with retry on Conflict, and the sum is right; two rows written together are never seen apart; a caller reads its own commit; every refusal above; commits in parts; after a sync error nothing new is visible or accepted; low disk space refuses, then recovers.
- it_flush.rs: equal answers before, during and after a flush, also from snapshots taken before; no log file goes before the manifest edit; DiskFull in a flush loses nothing.

Check: `cargo xtask check engine --sim log`

Hot path: `cargo xtask bench engine_commit` (1 and 16 writers). Save the first numbers with --save before.

Do not build: replay (M05-S9), two-round reads, cache, compaction (M06), branches (M07), stages of M08 and M12.

Done when: the model agrees on all seeds, and no test sees a row before its commit is durable.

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

## M05-S9 Recovery and the crash campaign

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 6
- **Runs after:** M05-S8

### Files

- Change: `crates/engine/src/log/reader.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/engine.rs`
- Add: `crates/engine/examples/folder.rs`
- Add: `crates/engine/tests/crash_recovery.rs`
- Add: `crates/engine/tests/it_recovery.rs`
- Add: `crates/engine/tests/it_kill.rs`
- Add: `fuzz/corpus/log_file/`

### How

1. Read the log files in order and stop exactly where the acknowledged part ends.
2. Tell a torn last write from damage in the middle. Refuse to open on damage.
3. Put the rows back into the buffer, sync what was read, and start a new log file.
4. Only then delete files that nothing names.
5. Crash it thousands of times in the simulator, and kill real processes on the real disk.

### Why

A database that writes safely and recovers wrongly still loses data. Recovery also runs at the worst moment, so it must survive its own crash.

### Impact

After any crash the database opens with every acknowledged commit, or refuses and says which file is damaged. It completes M05 and unblocks M06. Red tier: recovery, and it deletes files.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M05-S9 of docs/development-plan/M05-log-buffer-recovery.md.

Read first: docs/storage.md, above all the tail rule, recovery steps, failures and crash points (signed, final); docs/development-plan/00-contracts.md A2 to A4, B4 and C6; DATABASE_SPEC.md 2 (T6) and 10; all of crates/engine/src/; crates/env/src/sim/ (Faults, crash, cut_power_after); crates/testkit/src/seeds.rs; docs/testing.md.

Goal: Open after any crash with every acknowledged commit and nothing half applied. On damage, refuse and say where.

Files:
  - Change crates/engine/src/log/reader.rs, crates/engine/src/recover.rs, crates/engine/src/engine.rs
  - Add crates/engine/examples/folder.rs, crates/engine/tests/crash_recovery.rs, crates/engine/tests/it_recovery.rs, crates/engine/tests/it_kill.rs
  - Add fuzz/corpus/log_file/

Build:
1. reader.rs, LogReader::open(env, from): files from `from` to the newest must exist without a gap (a missing one is Corrupt { what: "log file" } naming it), each with a good header that names the file before it. Read in chunks of 256 KB, more only for one large record, under a BudgetLine::WriteBuffer reservation.
2. next(): a file that is not the newest is read exactly to the end its successor's header names. A bad record before that point is Corrupt. The newest file follows the tail rule: at a bad record or a page of zeros, try decode at every later page start up to the end of the file. A valid record with durable_seq at or above the missing seq is Corrupt { what: "log record" } with file and offset of the bad one. Otherwise the log ends there (torn). A newest file that ends with type 3 has lost its successor: Corrupt.
3. Checks on good records: record numbers rise by one, a commit's seq is the last plus one, parts are numbered from 0 and directly followed by their type 1 record with the right count. Parts without it belong to a torn tail at the end, and are Corrupt anywhere else. A type 4 record is NotSupported("M06-S11") until that slice.
4. recover.rs, in this order: (a) take the lock; (b) no CURRENT: if seg/ is empty and log/ holds at most file 1 without a record, the folder is new or its creation was cut off, so clear it and create; otherwise Corrupt { what: "CURRENT" }, never a fresh database over old files; (c) Manifest::open; (d) open every segment it names; (e) read the whole log once without applying it, so damage is found before anything is written; then replay from log_start: join the parts of a commit, parse_rows, admit, insert; when the table is full run a FlushJob, with LogStart set to the file being read (rows replayed twice change nothing); (f) sync_data on the newest log file, which may not be on disk yet; (g) start a new log file whose header names the end found in (2), last seq and last commit time; (h) only now remove files in tmp/, segments the manifest does not name, log files below log_start, old manifests. Leave unknown names alone and log a warning.
5. last seq is the highest of the newest header's base seq, the segments' max_seq and the replayed commits.
6. An error before (h) deletes nothing.
7. log.open_damaged_read_only = true: on a damaged log, replay up to the bad record into as many tables as needed, write nothing, start no task, and refuse commits with ReadOnly "the log is damaged". A bad manifest or a missing segment is still an error.
8. engine.rs: call it from Engine::open, and log one line with files, records and time.
9. examples/folder.rs: `make <dir> <commits>` (one row per commit, prints "ack <n>", closes), `verify <dir>` (rows 1 to n without a gap; prints n or the error), `fill <dir>` (with a reserve of 32 MB, commits 100 KB rows until refused, reads all, deletes a ballast file of 64 MB, commits again). Further arguments such as log.file_bytes=1MB are settings.

Tests to write:
- crash_recovery.rs, suite "recovery": tables of 64 KB, log files of 256 KB. 1 to 6 tasks commit over few keys through commit_async, noting ticket.seq() and whether wait returned Ok, while flushes, rotations and manifest rewrites run. cut_power_after a random number of disk calls, crash(), reopen, up to 5 generations, and in a third of the cases crash again inside recovery up to 3 times. With S the recovered last seq: S is at least the highest acknowledged seq, and get, scan and snapshot_at at random seqs equal the model of exactly the commits with seq <= S. No tmp file or unnamed segment is left.
- crash_recovery.rs: the same with sync_error_rate, and with disk_full_at.
- crash_recovery.rs: with bit_flip_rate during recovery, opening gives an error or a correct state. The one exception, a last group without a later record, is counted and printed.
- it_recovery.rs: a flipped byte in a middle record refuses to open and names file and offset, and the read-only setting shows everything before it; in the last group it opens. Two crashes with reused seqs open. Deleting a middle log file, the newest one after a rotation, a segment or CURRENT is refused. Recovering twice gives equal scans. Commit times never fall when the clock goes back. In trace() the sync of the newest old log file comes before the new file's rename.
- it_kill.rs, #[ignore = "slow"]: the test starts itself as a child that commits on the real disk and prints each acknowledged number, kills it with SIGKILL after 5 to 500 ms, verifies, and goes on in that folder. KILL_ROUNDS, default 50. Power cuts come in M09-S6.

Check: `cargo xtask check engine --sim recovery --fuzz log_file,manifest_file`, then `cargo xtask sim recovery --seeds 5000`

Do not build: compaction, repair of damaged files, restore from backups (M14).

Done when: 5,000 seeds pass, every row of the crash table in docs/storage.md is reached by a test (list them in M05-S9.md), and no file is deleted before the new state is durable.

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

After every slice has merged, the owner does these by hand, from the repository root. The example program `folder` is in `crates/engine/examples/folder.rs`.

- **All tests:** `cargo xtask check engine --sim recovery --fuzz log_record,log_file,row_bytes,index_page,segment_file,manifest_file`. The last line is `CHECK PASSED`. Read the list of skipped tests above it.
- **More seeds:** `cargo xtask sim recovery --seeds 20000`, left running while you do something else. No failure.
- **Same seed, same run:** `cargo xtask sim recovery --seed 4711 > a.txt`, the same again into `b.txt`, then `diff a.txt b.txt`. Apart from build and timing lines nothing differs.
- **Kill real processes:** `KILL_ROUNDS=300 cargo test -p engine --release --test it_kill -- --ignored --nocapture`. Every round reports as many rows as were acknowledged, or a few more, never fewer.
- **Damage the middle of the log:** `cargo run -p engine --example folder -- make /tmp/dbtest 2000`, look at one record with `xxd -s 409600 -l 96 /tmp/dbtest/log/000001.log`, then `printf '\xff\xff\xff\xff' | dd of=/tmp/dbtest/log/000001.log bs=1 seek=409620 conv=notrunc`. Now `cargo run -p engine --example folder -- verify /tmp/dbtest` must refuse and name `log/000001.log` and an offset at or just below 409620.
- **Lose the newest log file:** `cargo run -p engine --example folder -- make /tmp/dbtest2 2000 log.file_bytes=1MB` leaves several files in `/tmp/dbtest2/log/`. Delete the newest and run `verify`. It must say that a log file is missing. It must not open with fewer rows.
- **Fill a disk:** `hdiutil create -size 400m -fs APFS -volname dbtest dbtest.dmg && hdiutil attach dbtest.dmg`, then `cargo run -p engine --example folder -- fill /Volumes/dbtest/db`. Commits end with a disk full error, all rows are still readable, and commits work again after the ballast file is gone.
- **Break it on purpose:** on a scratch branch, remove the `sync_data` call for the group in `crates/engine/src/log/writer.rs` and run `cargo xtask check engine --sim recovery`. It must end with `CHECK FAILED` and print a seed. Put it back, remove the root folder sync after the rename of `CURRENT` in `crates/engine/src/manifest/store.rs`, and run it with `--sim manifest`. If either is not caught, the crash suites are too weak: stop, and do not start M06. Throw the branch away.
