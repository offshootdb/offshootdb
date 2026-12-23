# M06 · Memory budget, index, filters and compaction

**Goal:** Make the engine of M05 fast and small enough for data far larger than memory. A point read finds its row with two rounds of disk reads, background merging keeps the number of files low, and everything together stays inside one memory limit, down to 64 MB.<br>
**Phase:** 2, storage engine<br>
**Depends on:** M05<br>
**Spec:** sections 6.1, 6.2, 6.3, 7 and 9 (2b); targets T1 and T2, judged at Gate 2<br>
**Switches:** none<br>
**Reserved ids:** block kinds 32 to 39 (32 used, in temporary files only), log record types 32 to 35 and manifest edits 36 to 39 (none used), error codes 600 to 699<br>
**Goes live when:** it is merged and the milestone check below has passed. Only later milestones use it until Gate 2 approves the storage engine.

M06-S11 and M06-S12 stand before M06-S10, because M06-S10 joins all parts and runs last.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M06-S1 | Scaffold: read path, compaction and memory modules | Build | 1 | none |
| M06-S2 | Process memory accounting | Build | 2 | M06-S1 |
| M06-S3 | Two-level index | Build | 2 | M06-S1 |
| M06-S4 | Filters on disk | Build | 2 | M06-S1 |
| M06-S5 | Cache | Build | 2 | M06-S1 |
| M06-S6 | Compaction picker and rate limiter | Build | 2 | M06-S1 |
| M06-S7 | Merge | Build | 2 | M06-S1 |
| M06-S8 | Point reads in two rounds | Build | 3 | M06-S3, M06-S4, M06-S5, M06-S6 |
| M06-S9 | Scans | Build | 3 | M06-S3, M06-S5, M06-S7 |
| M06-S11 | Large commits through segments | Build | 3 | M06-S4, M06-S7 |
| M06-S12 | Compaction task and clean-up | Build | 3 | M06-S5, M06-S6, M06-S7 |
| M06-S10 | Wire it together inside 64 MB | Build | 4 | M06-S2, M06-S8, M06-S9, M06-S11, M06-S12 |

## M06-S1 Scaffold: read path, compaction and memory modules

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/batch.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/memory.rs`
- Add: `crates/base/src/settings/compaction.rs`
- Add: `crates/base/src/settings/cache.rs`
- Add: `crates/base/tests/prop_batch.rs`
- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/fuzz.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/stats.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/scan.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Change: `crates/engine/src/manifest/edit.rs`
- Change: `crates/engine/src/segment/mod.rs`
- Change: `crates/engine/src/segment/layout.rs`
- Change: `crates/engine/src/segment/writer.rs`
- Change: `crates/engine/src/segment/reader.rs`
- Add: `crates/engine/src/levels.rs`
- Add: `crates/engine/src/memory.rs`
- Add: `crates/engine/src/cache.rs`
- Add: `crates/engine/src/pageio.rs`
- Add: `crates/engine/src/filter.rs`
- Add: `crates/engine/src/read.rs`
- Add: `crates/engine/src/bulk.rs`
- Add: `crates/engine/src/index/mod.rs`
- Add: `crates/engine/src/index/page.rs`
- Add: `crates/engine/src/index/top.rs`
- Add: `crates/engine/src/iter/mod.rs`
- Add: `crates/engine/src/iter/block.rs`
- Add: `crates/engine/src/iter/merge.rs`
- Add: `crates/engine/src/iter/source.rs`
- Add: `crates/engine/src/iter/visible.rs`
- Add: `crates/engine/src/compaction/mod.rs`
- Add: `crates/engine/src/compaction/picker.rs`
- Add: `crates/engine/src/compaction/merge.rs`
- Add: `crates/engine/src/compaction/limiter.rs`
- Add: `crates/engine/src/compaction/retention.rs`
- Add: `crates/engine/src/compaction/partition.rs`
- Add: `crates/engine/src/compaction/task.rs`
- Change: `crates/engine/tests/fuzz_quick.rs`
- Add: `crates/engine/tests/prop_levels.rs`
- Add: `crates/engine/benches/top_lookup.rs`
- Add: `crates/engine/benches/filter_probe.rs`
- Add: `crates/engine/benches/cache_get.rs`
- Add: `crates/engine/benches/merge_rows.rs`
- Add: `crates/engine/benches/scan_rows.rs`
- Add: `crates/engine/benches/engine_get.rs`
- Change: `fuzz/Cargo.toml`
- Add: `fuzz/fuzz_targets/filter_page.rs`
- Add: `fuzz/fuzz_targets/sort_run.rs`

### How

1. Add every new module with its final signatures, its settings, benches and fuzz targets.
2. Sort the segments of the current view into levels, and give flush and compaction one way to swap files.
3. Let rows move in blocks of up to 1,024 instead of one by one.
4. Finish these shared parts now, and leave the rest as stubs that refuse.

### Why

Six slices build at the same time next, and four after them. They all stand on the same view of the files and the same block of rows, so these must exist first and work.

### Impact

The engine answers as before, now over levels, and M06-S2 to M06-S7 can start together. Red tier: it touches the code that swaps files and decides which snapshots may be read.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S1 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md (signed, final); docs/development-plan/00-contracts.md A2 to A6, B0, B2 to B6, B21 and C2; DATABASE_SPEC.md 6.1 to 6.3; all of crates/engine/src/; crates/base/src/batch.rs, budget.rs, error.rs and settings/.

Goal: Create the modules of M06 with final signatures and finish the parts that parallel slices share. The engine answers exactly as before.

Files:
  - Change crates/base/src/error.rs, crates/base/src/batch.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/memory.rs
  - Add crates/base/src/settings/compaction.rs, crates/base/src/settings/cache.rs, crates/base/tests/prop_batch.rs
  - Change crates/engine/Cargo.toml, crates/engine/src/lib.rs, crates/engine/src/fuzz.rs, crates/engine/src/engine.rs, crates/engine/src/stats.rs, crates/engine/src/state.rs, crates/engine/src/snapshot.rs, crates/engine/src/scan.rs, crates/engine/src/flush.rs, crates/engine/src/recover.rs, crates/engine/src/commit/conflict.rs, crates/engine/src/manifest/edit.rs, crates/engine/src/segment/mod.rs, crates/engine/src/segment/layout.rs, crates/engine/src/segment/writer.rs, crates/engine/src/segment/reader.rs, crates/engine/tests/fuzz_quick.rs
  - Add crates/engine/src/levels.rs, crates/engine/src/memory.rs, crates/engine/src/cache.rs, crates/engine/src/pageio.rs, crates/engine/src/filter.rs, crates/engine/src/read.rs, crates/engine/src/bulk.rs, crates/engine/src/index/mod.rs, crates/engine/src/index/page.rs, crates/engine/src/index/top.rs
  - Add crates/engine/src/iter/mod.rs, crates/engine/src/iter/block.rs, crates/engine/src/iter/merge.rs, crates/engine/src/iter/source.rs, crates/engine/src/iter/visible.rs
  - Add crates/engine/src/compaction/mod.rs, crates/engine/src/compaction/picker.rs, crates/engine/src/compaction/merge.rs, crates/engine/src/compaction/limiter.rs, crates/engine/src/compaction/retention.rs, crates/engine/src/compaction/partition.rs, crates/engine/src/compaction/task.rs
  - Add crates/engine/tests/prop_levels.rs, crates/engine/benches/top_lookup.rs, crates/engine/benches/filter_probe.rs, crates/engine/benches/cache_get.rs, crates/engine/benches/merge_rows.rs, crates/engine/benches/scan_rows.rs, crates/engine/benches/engine_get.rs
  - Change fuzz/Cargo.toml
  - Add fuzz/fuzz_targets/filter_page.rs, fuzz/fuzz_targets/sort_run.rs

Build:
1. Settings (default; range). memory.process_bytes (8 MB; 4 MB to 4 GB). compaction: size_ratio (10; 4 to 20), base_bytes (16 MB; 64 KB to 64 GB), segment_bytes (256 MB; 64 KB to 4 GB), cold_min_bytes (256 MB; 0 to 1 TB), level0_trigger 4, level0_slow 8, level0_stop 12 (1 to 64, rising), min_bytes_per_sec (8 MB), max_bytes_per_sec (0 = no limit), read_target_micros (500; 50 to 100,000), memory_bytes (6 MB; 4 MB to 1 GB), bulk_bytes (4 MB; 4 MB to 1 GB), paused (false). cache: max_bytes (0 = all that is free), shards (0 = automatic; to 256), readahead_bytes (512 KB; 64 KB to 16 MB). Codes: Corrupt "sort run" 610, NotFound "snapshot" 620, Conflict "snapshot too old" 621.
2. Complete, ColumnVector::append_range(from, rows: Range<usize>) and append_fill(&Value, n).
3. Complete, iter/block.rs: RowKeys { bytes, ends } with get(i) and prefix(i), the row key without its 8 seq bytes; RowBlock { table, version, ids, columns, metas, keys }, at most 1,024 rows of one block; trait BlockSource: Send { seek(&mut self, from: &[u8]) -> Result<()>, block(&self) -> Option<&RowBlock>, advance(&mut self) -> Result<()> }. SegmentIter implements it. Columns::All takes every column in the block's own header, dropped ones too.
4. Complete, segment/: SegmentMeta::seqs() (fixed_seq twice when set). SegmentReader becomes a handle: meta plus an Arc of file and top pages, with bounds() -> (low, high), with_level(n), users() (count of the inner Arc). SegmentWriter: push_rows(schema, keys, RowBatch), same checks as push; cut_block(); limit_memory(bytes), which ends a block early rather than hold more.
5. Complete, levels.rs: Levels { l0: Vec<Run>, deep: 7 lists for levels 1 to 7 }. A Run is segments sorted by key without overlap: one flushed segment, or all segments with the same fixed_seq. l0 sorts by highest seq, newest first. A crash inside recovery can leave the same rows in two runs; equal row keys count once. A deep level is sorted and has no overlap, compared by key prefix, or Corrupt { what: "manifest" }. find(list, row_key), overlapping(list, low, high), iter().
6. Complete, state.rs; Shared is the struct that holds the view mutex. View { active, frozen, levels, pending: Option<Arc<PendingBulk { log, next_log, metas }>>, state }. View::recent() lists the active table, then the frozen one and the l0 runs by highest seq, newest first. Shared::change(f: impl FnOnce(&View) -> View) works under the view mutex. Shared::install(manifest, edits, opened) holds one install mutex, applies the edits, then swaps the view; a segment that is already in the view stays, and pending is cleared when the edits name its segments. flush.rs uses it. Shared::begin_merge(&RetentionFactory) -> Arc<dyn Retention>: under the view mutex take MergeSeqs { floor: the visible seq, live: the sorted live list }, raise kept_from to floor, and call the factory. snapshot_at below kept_from is NotFound { what: "snapshot" }. All loops over the view's segments go over levels.iter().
7. manifest/edit.rs: RemoveSegment then AddSegment of the same id in one apply is allowed when only the level differs. This is how a segment moves. No byte changes.
8. Complete, WorkMemory::take(parent, line, bytes): one Reservation in the engine's budget and a Budget of that size for one job; budget() hands it out.
9. Block kind 32 (frame_block), "sort run", only ever under tmp/: count u32, then per row: operation number u64, key prefix length u16, entry length u32, both byte strings. encode and decode in bulk.rs complete, every length checked.
10. Signatures, stubs NotSupported("<slice id>"):
   - memory (S2): plan(Settings) -> Result<(Settings, Plan)>, Memory::start(&Plan), Shrinkers::add(order, name, free).
   - index (S3): BlockPtr { offset, len }, PageView, TopIndex { load, locate, memory_bytes }, Located { index_page, first_filter, filter_pages }.
   - filter (S4): key_hash(prefix, seed), FilterBuilder { add, len, build }, page_of, may_contain, check_segment.
   - cache, pageio (S5): PageId { segment, offset }, PageRef, Cache { new, get, insert, get_or_load, buffer, shrink, forget, usage }, PageKind, Want { segment, at, kind, keep }, PageIo { new, round, begin }.
   - compaction: Seg { meta, low, high }, PickInput, Job { inputs, from, to, kind, bottom, below, out_bytes, temperature }, Picker { pick, pick_full }, Limiter, LatencyProbe, Throttle (S6); MergeJob, JobResult (S7); Compactor (S12); the traits of B6 with doc comments: versions come newest first, and a key with many versions comes in several calls, each starting with the last version of the call before, whose flag is ignored. RetentionFactory: Arc<dyn Fn(&View, &MergeSeqs) -> Arc<dyn Retention> + Send + Sync>; M07 puts its own there.
   - iter: MergeCursor, RunOf { source, rows } (S7); LevelSource, TableSource, ScanSpec, VisibleScan (S9). read (S8): PointReader. bulk (S11): Engine::bulk and BulkWriter as B5.
11. fuzz.rs: filter_page and sort_run, complete.

Tests to write:
- prop_batch.rs (property): append_range equals push of each value, for every type, nulls included.
- prop_levels.rs (property): find and overlapping equal a linear search; two overlapping deep segments are Corrupt; recent() is in seq order; a move survives a reopen.
- unit: setting limits, WorkMemory gives everything back, kept_from.

Check: `cargo xtask check base engine --sim recovery --fuzz filter_page,sort_run,segment_file`

Do not build: any stub's body, or a change to docs/storage.md.

Done when: all M05 tests pass unchanged, and no later parallel slice needs a mod.rs, lib.rs or Cargo.toml.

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

## M06-S2 Process memory accounting

- **Kind:** Build
- **Category:** Core library
- **Stage:** 2
- **Runs after:** M06-S1

### Files

- Change: `crates/engine/src/memory.rs`
- Add: `crates/engine/tests/prop_memory.rs`
- Add: `crates/engine/tests/it_rss.rs`

### How

1. Split the memory setting into guaranteed shares, exactly as the spec does at 64 MB.
2. Work out buffer, queue and merge sizes from the same setting, unless the user set them.
3. Set aside what the budget cannot see: code, thread stacks and the allocator's own waste.
4. When a request does not fit, free memory in a fixed order before refusing.
5. Measure on Linux whether the real process stays inside the limit.

### Why

T1 counts the whole process, not only what we planned. If the allocator wastes 10 MB that nobody counted, the kernel kills the database.

### Impact

One setting, `memory.total_bytes`, sizes everything. It unblocks M06-S10. Amber tier: a wrong split breaks T1 or stalls writes, but nothing on disk changes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S2 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/development-plan/00-contracts.md A6, B2, B22 and B23; DATABASE_SPEC.md 2 (T1), 4 and 6.1; docs/decisions/M05-S2.md; crates/engine/src/memory.rs (from M06-S1) and check_settings in crates/engine/src/lib.rs; crates/base/src/budget.rs and crates/base/src/settings/; crates/env/src/real/tasks.rs.

Goal: Turn memory.total_bytes into floors and sizes that fit together at 64 MB and grow with more, and find out how much memory the process really uses.

Files:
  - Change crates/engine/src/memory.rs
  - Add crates/engine/tests/prop_memory.rs, crates/engine/tests/it_rss.rs

Build:
1. plan(settings) -> Result<(Settings, Plan)>. Let t = memory.total_bytes and s = t / 64 MB. Floors at 64 MB, each multiplied by s up to its cap:
   - WriteBuffer 16 MB (cap 512 MB, because one write table has room for about a million commits); TopIndex 3 MB (cap 1 GB)
   - BranchMeta 10 MB (cap 1 GB), 0 while experimental.branches is off; VectorCentres 6 MB (cap 4 GB), 0 while experimental.vectors is off
   - Process: memory.process_bytes; if that is still the default, 8 MB + (t - 64 MB) / 16 (cap 1 GB), because allocator waste grows with the heap
   - Cache 8 MB, Query 10 MB, Connections 3 MB (cap 256 MB): the 21 MB that the spec gives cache, query memory and connections together
   With every switch on, the sum at 64 MB is exactly 64 MB. What no floor claims is free: any line may grow into it.
2. Sizes that follow t. Only for a setting that Settings::describe() reports as default and whose value still equals the default; a value the user gave always stays:
   - buffer.table_bytes = WriteBuffer / 4; log.queue_bytes = WriteBuffer / 4 + 256 KB; buffer.max_commit_bytes = WriteBuffer / 4, at most 64 MB
   - compaction.base_bytes = 4 * buffer.table_bytes; compaction.memory_bytes = 6 MB * s (at most 128 MB); compaction.bulk_bytes = 4 MB * s (at most 256 MB); cache.readahead_bytes = 512 KB * s (at most 8 MB)
   At 64 MB this gives two tables of 4 MB and a queue of 4.25 MB, and leaves 3.75 MB for the writer of a flush. Refuse with InvalidArgument, naming the settings and the sum, when 2 * table_bytes + queue_bytes + 3.5 MB is over the WriteBuffer floor: a flush that finds no memory would stop all writes. Refuse floors that sum to more than t in the same way. Then run check_settings.
3. Memory::start(&plan) -> Result<Memory { budget, compaction, shrinkers, .. }>:
   - Budget::new with the floors.
   - Reserve the Process floor less 1 MB and hold it for good. The budget cannot see code, stacks and allocator waste, and the cache would fill that space. The free 1 MB is for reading the manifest.
   - Take compaction.memory_bytes from Query as a WorkMemory for good, so that merging can always go on, whatever queries hold.
4. Shrinkers: the one on_pressure hook. It calls the registered functions in order (0 read-ahead of scans, 10 spare buffers of the cache, 20 cached pages) and stops when enough is freed. Copy the list under the mutex, release it, then call. A shrinker must never reserve memory: guard with a thread-local flag that makes a nested call return 0. M07 and M18 add theirs later.
5. MemoryReport { total, lines: (line, floor, used, peak), free } for EngineStats.
6. Document on Memory: a top index that does not fit makes Engine::open fail with OverBudget { line: TopIndex }. The database never opens with part of its index.
7. The real process. it_rss.rs, Linux only, runs itself as a child process with MALLOC_ARENA_MAX unset, 2 and 1. The child starts Memory at 64 MB and as many threads as the engine has (log writer, flush, idle mark, two compaction tasks, 8 readers, 8 callers). For 30 seconds they reserve, allocate, touch and free what the engine will: 4 KB pages, buffers of 64 to 76 KB, slabs, column vectors of 1 KB to 1 MB, always keeping the budget full. Every 100 ms read VmRSS from /proc/self/status (tests may use std::fs). Print the peak of VmRSS, of the budget, and the difference per arena setting.
   Expect VmRSS under 64 MB with at least one setting. If none holds, do not loosen the test. Stop and report the numbers with a proposal for the owner: another allocator (mimalloc, MIT; or tikv-jemallocator, MIT or Apache-2.0), its purpose and size. Contracts B23 lists neither, so add none. Record the best arena setting in the decision file, for the packages of M16-S7.

Tests to write:
- prop_memory.rs (property): for t from 64 MB to 16 TB and all switch combinations the floors sum to at most t, every derived setting is inside its own range, check_settings accepts them, and more memory never makes a share smaller. Values given in a file or variable stay as given.
- prop_memory.rs: the exact figures at 64 MB with all switches off, with all on, and at 1 GB, as a table in the test.
- unit: shrinkers run in order and stop early; one that frees nothing leads to OverBudget; a nested call returns 0; table_bytes of 32 MB at 64 MB total is refused and the message names both settings.
- unit: with the Cache line holding everything, a Query request inside its floor succeeds once a shrinker gives pages back.

Check: `cargo xtask check engine`, then `cargo xtask linux cargo test -p engine --release --test it_rss -- --nocapture`

Do not build: the cache (M06-S5), starting Memory in Engine::open (M06-S10), settings changed while running (M16-S3).

Done when: the figures at 64 MB equal the table in spec 6.1, and the decision file holds the measured difference between the budget and the real process.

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

## M06-S3 Two-level index

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M06-S1

### Files

- Change: `crates/engine/src/index/page.rs`
- Change: `crates/engine/src/index/top.rs`
- Change: `crates/engine/src/segment/reader.rs`
- Change: `crates/engine/benches/top_lookup.rs`
- Add: `crates/engine/tests/prop_index.rs`

### How

1. Keep one short entry in memory for each 4 KB index page on disk.
2. Search these entries to learn which index page and which filter pages to read for a key.
3. Search the index page itself, straight from its bytes, to find the one block.
4. Check with synthetic entries that the index of 1 TB fits in about 3 MB.

### Why

Without the small index in memory, every read would need another disk round to find the right index page. With a large one, 64 MB would not be enough for 1 TB.

### Impact

A key leads to one index page and one filter page without touching the disk. It unblocks M06-S8 and M06-S9. Amber tier: no bytes on disk change, but a wrong search makes rows invisible.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S3 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, sections on order, separators, index pages and top pages (signed, final); docs/development-plan/00-contracts.md A2, A4, B2 and B6; DATABASE_SPEC.md 6.1 and 6.3; crates/engine/src/index/, crates/engine/src/segment/index_page.rs, crates/engine/src/segment/reader.rs, crates/engine/src/rowkey.rs; crates/kernels/src/keycmp/mod.rs.

Goal: Find, for one row key in one segment, the index page and the filter pages to read, from about 32 bytes of memory per index page. Then find the block inside that page without copying it.

Files:
  - Change crates/engine/src/index/page.rs, crates/engine/src/index/top.rs, crates/engine/src/segment/reader.rs, crates/engine/benches/top_lookup.rs
  - Add crates/engine/tests/prop_index.rs

Build:
1. index/page.rs. PageView::parse(page: &[u8]) borrows an index page and checks it once. segment/index_page.rs owns the byte layout: use its IndexPage and do not write a second parser. len(), find(target) -> Option<usize> (the last entry at or below target), block(i) -> BlockPtr { offset, len } with the offset in the file, separator(i, out). find allocates nothing: it compares the common prefix once, then only the rest with keycmp::compare. A block that would reach outside the segment's data region is Corrupt { what: "segment" }.
2. index/top.rs. TopIndex holds, for n index pages:
   - prefix: the bytes all separators share, stored once
   - keys: Vec<u8> and ends: Vec<u32>, the rest of each separator
   - filters: Vec<u32> with n + 1 numbers. Entry i's filter pages run from filters[i] up to filters[i + 1]. Equal numbers mean no filter, as in files from M05
   - low, the segment's first row key, and high, its upper bound from the last top page
   Index pages are stored in order, so the page number is i and needs no field.
3. TopIndex::load(pages, meta, regions) builds it in two passes, so no Vec grows by doubling: first the sizes, then the content. Check while loading, and return Corrupt with the offset: separators rise strictly across all pages; index page numbers count from 0 without a gap; filter ranges follow each other and stay inside the filter region; the counts equal the footer's; low is the first separator; high is not below the last one.
4. locate(target) -> Option<Located { index_page, first_filter, filter_pages }>, offsets in the file. None when the target is above high, or when its prefix (the row key without the 8 seq bytes) is below low's prefix. A target below low with the same prefix belongs to entry 0: the segment starts with an older version of that key than the asked seq. Compare prefixes for that decision, not whole row keys.
5. memory_bytes() is the real size, with the Vec capacities. SegmentReader reserves it under BudgetLine::TopIndex, plus 512 bytes for the handle, the open file and the metadata, before it is built. On OverBudget opening fails and nothing stays reserved.
6. segment/reader.rs: read the top pages in chunks of 256 KB, build the TopIndex, drop the pages. newest() uses locate and PageView. bounds() comes from TopIndex. Everything else stays.
7. Note on the doc comment of TopIndex what it costs: about 170 blocks per index page, so 1 TB of 64 KB blocks has about 90,000 entries and needs about 3 MB (spec 6.3).
8. benches/top_lookup.rs, group top_lookup: 90,000 entries of i64, uuid and 40-byte text keys, random targets; and PageView::find on a full page.

Tests to write:
- prop_index.rs (property): for random sorted row keys of 1 to 4 columns, with versions of one key over several blocks and over several index pages, locate and find together give the same block as a linear search over all separators, for keys that exist, keys between them, below the first and above the last, and at any seq.
- prop_index.rs: the one block found is the only one that can hold the newest version at or below that seq. Check it against the rows.
- prop_index.rs, sizing: feed 1,000,000 synthetic separators, in the shapes shortest_separator gives for rising i64, random uuid and text such as "tenant-000123/session-000456", through the page builder. Assert at least 150 blocks per index page and at most 40 bytes of memory per top entry, and print the exact numbers. A second test marked #[ignore = "slow"] does it with 16.8 million blocks (1 TB at 64 KB): at most 112,000 top entries and at most 4 MB for i64 and uuid keys.
- unit: a segment with one block; a separator of MAX_KEY_BYTES; a top page with entries out of order, a gap in page numbers, or a filter range outside its region is Corrupt; an M05 golden segment without filters loads with filter_pages 0; OverBudget leaves the line at 0.

Check: `cargo xtask check engine --sim segment --fuzz index_page,segment_file`

Hot path: `cargo xtask bench top_lookup`. The code is new, so there is no "before"; save the first numbers with --save before.

Do not build: writing filter pages (M06-S4), caching pages (M06-S5), reading several levels at once (M06-S8), new bytes on disk.

Done when: locate and find agree with the linear search on all seeds, and the sizing test prints numbers inside its limits.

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

## M06-S4 Filters on disk

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M06-S1

### Files

- Change: `crates/engine/src/filter.rs`
- Change: `crates/engine/src/segment/writer.rs`
- Change: `crates/engine/benches/filter_probe.rs`
- Add: `crates/engine/tests/prop_filter_pages.rs`
- Add: `crates/engine/tests/mem_writer.rs`
- Add: `crates/engine/tests/golden_filter.rs`
- Add: `crates/engine/golden/v1/segment-filter.seg`
- Add: `crates/engine/golden/v1/segment-filter.rows`
- Add: `fuzz/corpus/filter_page/`

### How

1. Hash each key once and set six bits for it in one line of one 4 KB page.
2. Give every index page its own small group of filter pages, so one lookup reads exactly one of each.
3. Tie each hash to the block its row really ends up in.
4. Let filter pages wait in a small temporary file until the data part of the segment is complete.

### Why

A key exists in one level, but a lookup must ask all of them. The filter says "not here" for about 99 of 100 wrong levels and saves a 64 KB read each time.

### Impact

Segments carry filters that never have to be loaded as a whole. It unblocks M06-S8 and M06-S11. Red tier: bytes on disk, and a filter that forgets a key hides a stored row.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S4 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, sections on filter pages, top pages and the segment file (signed, final); docs/development-plan/00-contracts.md A2, A4, B2, B3, B6 and C1; DATABASE_SPEC.md 6.3; crates/engine/src/filter.rs, crates/engine/src/segment/writer.rs, crates/engine/src/segment/index_page.rs, crates/engine/src/segment/layout.rs, crates/engine/src/rowkey.rs; crates/format/src/writer.rs. The public xxHash specification (XXH64). Paper, for ideas only: "Cache-, Hash- and Space-Efficient Bloom Filters".

Goal: Fill the filter pages that docs/storage.md reserves, about 10 bits per key, so that one lookup reads one filter page per segment. A key that is in the segment is never reported missing.

Files:
  - Change crates/engine/src/filter.rs, crates/engine/src/segment/writer.rs, crates/engine/benches/filter_probe.rs
  - Add crates/engine/tests/prop_filter_pages.rs, crates/engine/tests/mem_writer.rs, crates/engine/tests/golden_filter.rs, crates/engine/golden/v1/segment-filter.seg, crates/engine/golden/v1/segment-filter.rows
  - Add fuzz/corpus/filter_page/

Build:
1. key_hash(prefix, seed) -> u64: XXH64 written from the public specification, no new crate, over the row key without its last 8 bytes (table, branch, key). The seed is 0 here; M08 decides what an encrypted domain uses.
2. How the hash picks page, line and the 6 bits is fixed in docs/storage.md. Follow it exactly. If it leaves a step open, stop and report it instead of choosing. A page has 62 lines of 512 bits, so at 10 bits per key it holds 3,174 keys: pages = keys / 3,174 rounded up, at least 1.
3. FilterBuilder: add(hash) skips a hash equal to the one before (versions of one key). build(out) appends the finished 4 KB pages, made with frame_block kind 17, returns their number and empties the builder. It holds at most FILTER_KEYS = 131,072 hashes (1 MB).
4. page_of(hash, pages), and may_contain(page, hash) -> Result<bool> on an opened page. A wrong size or an impossible count is Corrupt { what: "segment" }.
5. segment/writer.rs, which hash belongs where. A row given to the BlockWriter is not in a block yet, and its block decides which index page covers it. So queue one hash per pending row, in order. When finish returns a block, take the first stats.rows of them. If the block's entry goes into a new index page, first build the filter of the closed page, then start the next builder with this block's hashes. A key whose versions span two index pages is then in both filters.
6. Close an index page when it is full, as today, and also when the next block's keys would take the builder past FILTER_KEYS. Tables with very small rows then get more top entries: 32 bytes of memory per 131,072 keys. Write this in the doc comment.
7. Filter pages stand behind all data in the file, so they wait. Keep up to 256 KB in memory, then append them to tmp/<id>.flt with direct I/O. finish() copies them in chunks of 256 KB and checks each page with open_kind on the way. Remove the .flt file on success, on every error, in abandon() and in Drop. Recovery already clears tmp/.
8. Fill first filter page and count in the top entries, and filter_pages in footer and SegmentMeta. The count is never 0 now. Files of M05 without filters stay readable.
9. The reservation follows everything: hashes, queued hashes, waiting pages, output buffer and the block writer's memory_bytes(). limit_memory(bytes) takes at least 3 MB, less is InvalidArgument.
10. check_segment(reader) walks all rows and tests that each key is found in its filter page; a miss is Corrupt { what: "segment" } with the page's offset. M16's checker will call it.
11. benches/filter_probe.rs, group filter_probe: hashing keys of 9, 25 and 100 bytes, building one page, may_contain on 10,000 pages in memory.

Tests to write:
- prop_filter_pages.rs (property): random tables with versions, deletes, several branches and block targets of 4 KB. check_segment passes, and every key's filter page comes from the same top entry as its index page.
- prop_filter_pages.rs: 1,000,000 keys in one segment and 1,000,000 that are absent, at a fixed seed. Fewer than 1.5% of the absent ones are reported as present (a full page should give about 1%). Print the exact share.
- prop_filter_pages.rs: one key with 3,000 versions over several index pages is found from each of them.
- mem_writer.rs (memory): a segment of 2 million rows of 20 bytes, one of 1 KB rows, and one of rows that compress 100 times, each with limit_memory(3.5 MB). The heap peak stays under 3.5 MB plus 256 KB, and reserved bytes never fall below real ones by more than 256 KB.
- golden_filter.rs (golden): segment-filter.seg, block target 4 KB, at least 2 index pages, under 2 MB, read only; every key is found; one flipped byte in a filter page is Corrupt.
- unit: XXH64 with seed 0 of "", "a" and "abc" gives EF46DB3751D8E999, D24EC4F1A98C6E5B and 44BC2CF5AD770999; an input over 32 bytes against a value worked out from the specification; a segment with one row; DiskFull while the .flt file grows leaves tmp/ empty.

Check: `cargo xtask check engine --sim segment --fuzz filter_page,segment_file`, then `cargo xtask golden engine --check`

Hot path: `cargo xtask bench filter_probe`. New code: save the first numbers with --save before.

Do not build: reading filters during a lookup (M06-S8), filters over key prefixes, loading filters at start.

Done when: no stored key is ever reported missing, the share of false positives is printed and under 1.5%, and the memory test holds.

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

## M06-S5 Cache

- **Kind:** Build
- **Category:** Core library
- **Stage:** 2
- **Runs after:** M06-S1

### Files

- Change: `crates/engine/src/cache.rs`
- Change: `crates/engine/src/pageio.rs`
- Change: `crates/engine/benches/cache_get.rs`
- Add: `crates/engine/tests/model_cache.rs`
- Add: `crates/engine/tests/loom_cache.rs`
- Add: `crates/engine/tests/it_pageio.rs`

### How

1. Keep pages and blocks exactly as they were read from disk, in several independent parts.
2. Put new pages in a small waiting queue; only pages asked for again reach the main one.
3. Give memory back at once when another part of the engine needs it.
4. Read all missing pages of one round together and check each before anyone sees it.

### Why

The cache is where all spare memory goes, so it must also be the first to give memory back. One big scan must not push out the pages that every lookup needs.

### Impact

All reads go through one place that checks pages, caches them and reads in parallel. It unblocks M06-S8, M06-S9 and M06-S12. Amber tier: it holds copies only, but a page under a wrong name would return wrong rows.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S5 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B2, B3 and B6; DATABASE_SPEC.md 4 and 6.1; crates/engine/src/cache.rs and crates/engine/src/pageio.rs (from M06-S1), crates/engine/src/segment/reader.rs, crates/engine/src/folder.rs; crates/base/src/budget.rs and crates/base/src/sync.rs; crates/base/tests/loom_budget.rs as a pattern; crates/env/src/lib.rs. Paper by title for the idea: "FIFO Queues are All You Need for Cache Eviction" (S3-FIFO).

Goal: Build the cache that takes all free memory and gives it back on request, and the one function through which pages are read from segments.

Files:
  - Change crates/engine/src/cache.rs, crates/engine/src/pageio.rs, crates/engine/benches/cache_get.rs
  - Add crates/engine/tests/model_cache.rs, crates/engine/tests/loom_cache.rs, crates/engine/tests/it_pageio.rs

Build:
1. A page is stored as read from disk: Page { buf: AlignedBuf, from, len, reservation } behind an Arc. PageRef is that Arc, reads as &[u8], and pins the page while it lives. The reservation lives inside the page, so memory counts as free only when the last PageRef is gone. Charge the buffer's full size plus 128 bytes.
2. Shards: a power of two; automatic means one per 8 MB of memory.total_bytes, 1 to 64. Each has a mutex around a map PageId -> entry, two queues and a list of ghosts. Use a fixed hasher, never a random one, so the simulator repeats. No I/O, no wait_until and no Budget call other than on the Cache line while a shard is locked.
3. Policy per shard: a small queue with up to 10% of its bytes, a main queue, and ghosts, the 4-byte fingerprints of pages lately pushed out of the small queue, as many as the main queue has entries. A hit adds 1 to a counter that stops at 3 and moves nothing. A new page goes to small, or to main when its ghost exists. To evict: while small is over its share, take its oldest; counter over 1 moves it to main, else drop it and note the ghost. Otherwise take main's oldest; counter over 0 puts it back with the counter less 1, else drop it. A pinned page is skipped and put back. Visit each entry at most 4 times per call.
4. buffer(len) gives an AlignedBuf, rounded up to 4,096, with its reservation. When the Cache line refuses, or cache.max_bytes is reached, evict from one shard after the other and try again. If all is pinned, reserve on the Query line. If that fails too, OverBudget. Buffers of evicted pages go to a spare list per size, 1 MB in all, still charged, and are used again, so the allocator does not break memory into pieces. spare_shrink(bytes) empties that list.
5. insert(id, page) keeps the page, unless it is charged to Query or is over a quarter of its shard's share. If the id is already there, it returns the older copy. get_or_load(id, load) runs load without any lock. Two callers that miss the same page both read it. Nobody waits for another caller's read, so one slow read cannot hold up others.
6. shrink(bytes) -> u64 evicts unpinned pages over all shards, starting at a rotating one, and returns the bytes really given back. A page counts only if the map held the last Arc; under the shard lock no new one can appear.
7. forget(segment) drops all pages of a deleted segment. usage() gives bytes, pages, hits, misses, evictions, pinned bytes. Counters: cache_hits_total, cache_misses_total, cache_evicted_bytes.
8. pageio.rs. PageIo::round(wants: &[Want]) -> Result<Round { pages, from_disk: usize }>: look each up in the cache; read all others, each id once, in one read_across; blocks are packed, so read the 4 KB pages around them; check every page with open_kind and the expected kind before it is returned or cached; put file name and position into errors with folder::located. Results come in the order asked. keep = false (scans) charges the page to Query and leaves it out of the cache. Any failed read fails the whole round.
9. PageIo::begin(segment, wants) -> Pending for read-ahead: submit_reads now; Pending::wait() checks and returns the pages. Dropping it is allowed. OverBudget comes back at once, so the scan can go on without read-ahead.
10. benches/cache_get.rs, group cache_get: hits on 4 KB pages with 1 and 8 threads, a miss with insert and eviction, shrink of 1 MB.

Tests to write:
- model_cache.rs (model): random get, insert, pin, unpin, shrink, forget and competing Query reservations. A page returned under an id always has that id's bytes. The Cache line equals the pages and spare buffers alive. Nothing pinned is freed. After dropping everything the line is 0.
- model_cache.rs: a hot set that fits half the cache, then a scan over 20 times the cache: at least 80% of the hot set is still there. Plain LRU, written in the test, keeps less.
- loom_cache.rs: one shard, 2 pages: get against insert with eviction, and shrink against a new pin. No page is freed while pinned, and the counted bytes are right in every interleaving.
- it_pageio.rs: a round over 12 segments makes one read_across call; an id asked twice is read once; a flipped bit is Corrupt with file and offset and is never cached; a cached copy is served after the file is gone; dropping a Pending leaks nothing.
- unit: a 16 MB block passes through without being kept; an empty cache with shrink(1 MB) returns 0.

Check: `cargo xtask check engine`

Hot path: `cargo xtask bench cache_get`. New code: save the first numbers with --save before.

Do not build: which pages a lookup needs (M06-S8), registering with Shrinkers (M06-S10), decrypted or decoded copies, filling the cache at start.

Done when: loom finds no bad interleaving, the scan test holds, and a request for memory by another line frees cached pages within one call.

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

## M06-S6 Compaction picker and rate limiter

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M06-S1

### Files

- Change: `crates/engine/src/compaction/picker.rs`
- Change: `crates/engine/src/compaction/limiter.rs`
- Add: `crates/engine/tests/prop_picker.rs`
- Add: `crates/engine/tests/it_limiter.rs`

### How

1. Give each level a size limit, each ten times the one above, counted up from the real size of the last level.
2. Score the levels, and pick the segment whose merge costs least for what it frees.
3. Move a segment by a note in the manifest when nothing overlaps it.
4. Let merging run slower when reads get slow, but never slower than new data arrives.
5. Slow commits down, and in the end stop them, when merging falls behind.

### Why

Reads stay fast only while there are few levels and few new files. Merging too eagerly ruins read times, and merging too little lets files pile up.

### Impact

The engine knows what to merge next and how fast. It unblocks M06-S8 and M06-S12. Amber tier: it only decides, and a bad decision costs speed or space, not data.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S6 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/development-plan/00-contracts.md A3, A4 and B6; DATABASE_SPEC.md 5 (Compaction row), 6.2 and 6.3; crates/engine/src/compaction/ and crates/engine/src/levels.rs (from M06-S1); crates/base/src/settings/compaction.rs. Paper by title for the idea: "Optimizing Space Amplification in RocksDB" (level sizes counted from the last level).

Goal: Decide which segments to merge next, how fast merging may use the disk, and when commits must wait, without any I/O.

Files:
  - Change crates/engine/src/compaction/picker.rs, crates/engine/src/compaction/limiter.rs
  - Add crates/engine/tests/prop_picker.rs, crates/engine/tests/it_limiter.rs

Build:
1. PickInput { l0 (runs, newest first), deep (levels 1 to 7), busy, avoid, settled, running (key range and output level of current jobs), oldest_live, max_sources, settings }. A Seg has meta, low and high. Compare keys by prefix, without the seq: two segments that share a key overlap.
2. Sizes. target(7) = the larger of bytes(7) and base_bytes. target(i) = target(i + 1) / size_ratio. The base is the lowest level whose target is at least base_bytes, or 7. L0 merges into the base; levels between are empty.
3. Scores. L0: the larger of runs / level0_trigger and bytes(L0) / target(base). Level i from base to 6: bytes / target. A level above the base with data: 100. Try scores of 1 or more, highest first, until one gives a job.
4. L0 job. Start at the oldest run, never skip one: a newer version must not sink below an older one. If the oldest run has several segments (a bulk commit), take one of them. Otherwise take runs from the oldest on, at most max_sources - 1. Add all overlapping segments of the base.
5. Level job: from level i take the segment with the smallest overlap(i + 1) / (bytes * (1 + 2 * deletes / rows)), ties by lower id, and all it overlaps in i + 1.
6. When the inputs together are under out_bytes / 4, also take the left neighbour in the output level if it is under out_bytes / 2. Appends in key order would otherwise leave thousands of tiny segments.
7. Move: one input segment, nothing overlaps in the output level, and it has at least out_bytes / 4. An L0 segment of a bulk run goes as deep as nothing on the way overlaps. A move writes no data.
8. When no score reaches 1: a segment of the last level with at least 10% deletes and highest seq at or below oldest_live is rewritten alone, because its deletes hide nothing any more. Its outputs come back in `settled` and this rule never takes them again: M07 must keep some deletes, and the work would never end.
9. Every job: no input is busy or avoided; its range does not overlap a running job into the same level. bottom = no segment in a deeper level overlaps. below = segments of level to + 1 with sizes. out_bytes = target(to) / 32, at least 8 MB, but never over segment_bytes. Cold when to = 7 and bytes(7) is at least cold_min_bytes, else Hot.
10. pick_full(input, mark) for a full compaction: empty L0, then each level downwards, then rewrite the segments of level 7 with an id below mark. No moves.
11. limiter.rs. LatencyProbe: record(micros) from many threads, atomics only, 64 log buckets, two halves of one second each; p99() and count().
12. Limiter: a bucket of tokens filled at `rate` bytes per second, at most 100 ms worth. take(bytes, urgent) -> Option<Mono>: None means go on (the bucket may go below zero once), Some(t) means come back at t. urgent never waits. Every 250 ms: need = flushed bytes per second over the last 10 seconds (note_flushed) * (1 + 6 * levels in use). If at least 20 reads came in and p99 is over read_target_micros, rate = rate * 3 / 4, but not below the larger of need and min_bytes_per_sec. Otherwise rate = rate * 5 / 4 up to max_bytes_per_sec.
13. Throttle::pace(l0_runs, commit_bytes) -> Pace { Go, Delay(Duration), Stop }. Go under level0_slow. From there to level0_stop: commit_bytes / drain * f, f rising from 1 to 4, at most 100 ms; drain is what left L0 per second over 10 seconds (note_drained), at least 1 MB. Stop at level0_stop.

Tests to write:
- prop_picker.rs (property): a store made only of metadata applies the picked jobs (outputs merge the ranges, updates replace 0 to 100% of bytes). After every step: deep levels have no overlap; no job takes a newer run while an older one it overlaps stays; no busy id is taken; picking ends after new data stops, within 10,000 jobs. For stores over 20 * base_bytes all levels together hold at most 1.25 times level 7, and once level 7 holds over 20 * out_bytes its segments have on average at least out_bytes / 4.
- prop_picker.rs: appends in key order, random updates, delete everything, deletes that a rewrite must keep, a bulk run of 400 segments into an empty store (moves only) and over existing data; pick_full ends with level 7 alone.
- it_limiter.rs: a simulated disk with a fixed bandwidth and read times that rise with load, on simulated time. A steady load that the disk can carry never reaches level0_stop. A burst slows down first, stops later and recovers. With slow reads the rate falls, but not under need.
- unit: empty store, one run, size_ratio 4, all segments avoided, sizes near u64::MAX without overflow, at most 100 ms of tokens after an idle hour.

Check: `cargo xtask check engine`

Do not build: reading or writing segments (M06-S7), the task that runs jobs (M06-S12), calling Throttle in the commit path (M06-S10).

Done when: every simulated store settles with the sizes above, and merging keeps up with every load the disk can carry.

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

## M06-S7 Merge

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M06-S1

### Files

- Change: `crates/engine/src/iter/merge.rs`
- Change: `crates/engine/src/compaction/merge.rs`
- Change: `crates/engine/src/compaction/retention.rs`
- Change: `crates/engine/src/compaction/partition.rs`
- Change: `crates/engine/benches/merge_rows.rs`
- Add: `crates/engine/tests/prop_merge.rs`
- Add: `crates/engine/tests/crash_mergejob.rs`
- Add: `crates/engine/tests/mem_merge.rs`

### How

1. Walk several sorted inputs together and hand out runs of rows in key order.
2. Drop a version only when no snapshot can see it any more.
3. Drop a delete mark only when nothing older is left below it.
4. Write new segments, count every row in and out, and change nothing until all are complete.
5. Swap old for new with one manifest edit. A crash at any point leaves one or the other.

### Why

Merging rewrites every row many times over its life. One wrong rule here brings deleted rows back or loses the version a reader still needs, long after the commit was safe.

### Impact

Many segments become few without changing what any reader sees. It unblocks M06-S9, M06-S11 and M06-S12. Red tier: it decides which stored versions are deleted.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S7 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, sections on order, segments and crash points (signed, final); docs/development-plan/00-contracts.md A2 to A4, B1, B2, B5, B6 and C6; DATABASE_SPEC.md 6.2 and 6.4; crates/engine/src/iter/, compaction/, levels.rs, memory.rs and state.rs (from M06-S1); crates/engine/src/segment/, rowkey.rs and manifest/store.rs.

Goal: Merge sorted segments into new ones in fixed memory. What the newest reader and every live snapshot see stays exactly the same.

Files:
  - Change crates/engine/src/iter/merge.rs, crates/engine/src/compaction/merge.rs, crates/engine/src/compaction/retention.rs, crates/engine/src/compaction/partition.rs, crates/engine/benches/merge_rows.rs
  - Add crates/engine/tests/prop_merge.rs, crates/engine/tests/crash_mergejob.rs, crates/engine/tests/mem_merge.rs

Build:
1. iter/merge.rs, MergeCursor over Vec<Box<dyn BlockSource>>, newest source first. next_run() -> Result<Option<RunOf { source, rows }>> gives a range of the source's current block in which every row sorts before the current row of all other sources. Find its end by doubling steps, then bisection. Keep sources in a heap. The same row key in two sources counts once, from the source named first. It holds only the current block of each source.
2. retention.rs, KeepVisible { live, floor } from MergeSeqs. A version v with the next newer version n of the same key is seen by snapshots s with v <= s < n. Keep v when it is the newest, when n > floor, or when a live seq lies in that range (bisection). Follow the rule for versions that come in several calls. partition.rs: AlwaysTogether returns true.
3. compaction/merge.rs, MergeJob::new(job, parts). parts holds env, schemas, readers, the budget of a WorkMemory, a Retention, a Partition and a function for new segment ids. Each L0 run is one source; the segments of one deep level are one source that opens one segment at a time. The writer gets limit_memory(3.5 MB or half the budget, whichever is larger), the sources share the rest.
4. step() handles at most 1,024 rows or 1 MB, so the caller can slow down or stop between steps. It returns Worked { written } or Done(JobResult).
5. For the versions of one key in a run call Retention::keep once, also when there is only one version. Copy kept rows with append_range, in ranges as long as possible, never value by value.
6. Deletes: when job.bottom is true, a kept delete with no older kept version of the same key behind it hides nothing and is dropped. Older rows come later, so hold back deletes (keys only) until the next kept row of the key, which writes them, or the next key, which drops them. With more than 1,024 held, write them all. When job.bottom is false, write every kept delete.
7. Schema versions: rows of one table under different versions would end in blocks of a few rows each. Write them all under the newest version among the inputs' blocks. Columns that only older blocks have are added from Schemas to a private copy of that schema, as nullable: another branch may still read them. A column a row lacks gets ColumnDef.missing, or null.
8. Write a bulk segment's rows with its fixed_seq as their real seq.
9. End an output segment only between two keys, never between versions of one key. End it when it has job.out_bytes, or when it overlaps more than 10 * out_bytes of job.below. Call cut_block() where Partition says that two rows may not share a block.
10. At the end the numbers must add up: rows read from each input equal its meta.rows, and rows read = rows written + versions dropped + deletes dropped + repeated rows. If not, fail with Corrupt { what: "segment" } naming the input, and keep the inputs.
11. JobResult { edits: RemoveSegment for all inputs and AddSegment for all outputs, readers, counts }, for one Shared::install by the caller. Until keep() is called on it, dropping it or the job removes every output, finished ones in seg/ too. A merge may end without any output.
12. An error names the input it came from. OverBudget and DiskFull pass through. Nothing here deletes an input file.

Tests to write:
- prop_merge.rs (property): random tables, versions, deletes, branches, three schema versions (add, drop, add), bulk segments and equal rows in two runs, split into 2 to 8 inputs over 3 levels. Against a BTreeMap of all versions, each key reads the same before and after at the newest seq, every live seq and every seq from floor up. With bottom true no row is left that nobody can see. Output segments never share a key.
- prop_merge.rs: 5,000 versions of one key over many blocks, all or a few of them live.
- crash_mergejob.rs, suite "mergejob": build segments and a manifest, run a job and install it, with cut_power_after at a random point and all crash faults. After reopening, the manifest names either all inputs or all outputs, each passes verify(), and the visible rows equal the model. With disk_full_at the inputs stay and the job's files are gone.
- mem_merge.rs (memory): 6 inputs of 16 MB with 30-byte rows, with 1 KB rows and with some 100 KB values, in a WorkMemory of 6 MB: heap peak at most 6 MB plus 256 KB.
- unit: one input, an empty result, a job dropped halfway leaves tmp/ and seg/ as before, 2,000 deletes in a row on one key.

Check: `cargo xtask check engine --sim mergejob`

Hot path: `cargo xtask bench merge_rows` (group merge_rows: 2 inputs of 1 to 10 in size, and 5 equal ones; bytes per second). New code: save the first numbers with --save before.

Do not build: choosing jobs (M06-S6), the background task and deleting old files (M06-S12), fork points (M07-S4), blocks per domain (M08-S5).

Done when: no visible row changes on any seed, the row counts always add up, and memory stays fixed.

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

## M06-S8 Point reads in two rounds

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M06-S3, M06-S4, M06-S5, M06-S6

### Files

- Change: `crates/engine/src/read.rs`
- Add: `crates/engine/tests/prop_read.rs`
- Add: `crates/engine/tests/it_read_rounds.rs`

### How

1. Look in memory first. If the newest table has the key, no disk is needed.
2. Otherwise read one index page and one filter page from every level, all at the same moment.
3. Let the filters rule out levels, then read the one block that may hold the row.
4. When a filter was wrong, go on to the next candidate.
5. Look up many keys together in the same two rounds, and count the rounds of every read.

### Why

T2 is "p99 point read under 1 ms" on a "dataset of at least 100 GB, no warm cache". Each round of reads costs about one disk latency, so the number of rounds decides it.

### Impact

A read costs two waits for the disk in the usual case, whatever the size of the data. It unblocks M06-S10. Red tier: it decides which version of a row a snapshot sees.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S8 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, sections on order, separators and filters (signed, final); docs/development-plan/00-contracts.md A3, A4, B3, B5 and B6; DATABASE_SPEC.md 2 (T2) and 6.3; crates/engine/src/read.rs, crates/engine/src/levels.rs, crates/engine/src/state.rs, crates/engine/src/index/, crates/engine/src/filter.rs, crates/engine/src/pageio.rs, crates/engine/src/compaction/limiter.rs (LatencyProbe), crates/engine/src/segment/reader.rs; crates/format/src/reader.rs.

Goal: Find the newest version of a key that a snapshot may see with two rounds of disk reads in the usual case, for one key or for many at once.

Files:
  - Change crates/engine/src/read.rs
  - Add crates/engine/tests/prop_read.rs, crates/engine/tests/it_read_rounds.rs

Build:
1. PointReader { view: &View, io: &PageIo, probe: &LatencyProbe, budget, branch, seq } with
   get(table, key, columns) -> Result<Option<Vec<Value>>>, get_many(table, keys, columns) -> Result<Vec<Option<Vec<Value>>>> in the order asked, and newest_seqs(table, keys, above: Seq) -> Result<Vec<Option<Seq>>>, the newest seq of each key, visible or not, that is over `above`, or None; it leaves out every segment whose highest seq is not over `above`. The commit path will use it to find conflicts.
2. Memory first. Go through View::recent(), newest first, over the tables only: active, then frozen. The first version with seq <= the snapshot is the best so far. Runs in recent() that are newer than that table can still beat it, because a bulk commit is newer than the frozen table. So keep the runs whose highest seq is above the best seq, and drop all others and all deep levels. Without a hit keep every run and every level. If nothing is left, answer from memory with 0 rounds.
3. Candidates, in order from new to old: the kept runs of l0, then levels 1 to 7. In each, Levels::find gives at most one segment. Leave out a segment whose lowest seq is above the snapshot; use SegmentMeta::seqs(), so a bulk segment counts with its fixed_seq.
4. Round 1: locate the row key (table, branch, key, seq) in each candidate's TopIndex, then ask PageIo::round for one index page and one filter page of each, all in one call. The filter page is first_filter + page_of(hash, filter_pages). A segment without a filter stays a candidate. Drop every candidate whose filter says no.
5. Round 2: from the newest candidate left take the block that PageView::find names, read it with one PageIo::round, and call BlockReader::find. No visible version there: a false positive or only newer versions. Go to the next candidate, one more round each. The first hit is the answer, because deeper levels hold only older versions of a key. A delete answers None.
6. Values: read_value for each asked column. A column the block does not have is ColumnDef.missing, or Null. Collect long_ref for all asked columns first and fetch their blocks in one more round, then serve them through a LongValues that holds these pages. If the asked columns are only key columns, take them from the key.
7. get_many: sort and remove repeated keys, answer from memory where possible, then do the rounds for all open keys together, at most 256 keys and 2 MB of pages at once. A page needed by many keys is read once. Keys whose candidate failed go into the next common round.
8. Pages in use are pinned by PageRef. Reserve on the Query line for keys and results over 64 KB. On OverBudget in get_many halve the group and try again; one key that does not fit is OverBudget.
9. A round counts when at least one page came from the disk. Histogram `read_rounds_count` holds rounds per get, and EngineStats shows it as read_rounds. Also counters filter_checks_total, filter_false_total (filter said yes, key not in the segment), and read_round_micros. Give each disk round's time to the LatencyProbe.
10. A Corrupt page is an error with file and offset, also for a filter page. Never treat it as "not found". A read error of one page fails the read, not the engine.
11. Bound everything on damaged input: at most one candidate per run and level, so the loop always ends.

Tests to write:
- prop_read.rs (property), on the simulator: build tables, l0 runs, bulk runs and 1 to 4 levels by hand with SegmentWriter and Levels from a random history of commits over few keys, moving older versions deeper. get, get_many and newest_seqs equal a BTreeMap of all versions, at the newest seq, at random older ones, for keys that exist, were deleted, never existed or lie between others.
- prop_read.rs: the case of step 2: version 90 in the frozen table, version 100 in a bulk run.
- prop_read.rs: values of 20 KB and 3 MB, columns added later, keys only.
- it_read_rounds.rs: with a disk that counts calls and 5 levels plus 4 runs: an existing key costs exactly 2 disk calls when no filter errs, an absent key 1, a key in the active table 0, a long value 1 more. A forced false positive costs exactly 1 more. 200 keys in get_many cost at most 4 calls. Pages in round 1 are at most 2 per candidate.
- it_read_rounds.rs: with a small cache everything works while all pages are pinned by other readers; a flipped bit in an index, filter or data page is Corrupt and names the file.
- it_read_rounds.rs: over 10,000 random keys print the share of reads with 0, 1, 2, 3 and more rounds.

Check: `cargo xtask check engine`

The micro-benchmark engine_get comes with M06-S10. T2 is judged at Gate 2 on the lab machine, not here.

Do not build: calling this from Snapshot::get and the commit path (M06-S10), scans (M06-S9), rows seen through a parent branch (M07), reading several candidate blocks at once.

Done when: every answer equals the model on all seeds, and the counted disk calls are exactly those listed.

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

## M06-S9 Scans

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M06-S3, M06-S5, M06-S7

### Files

- Change: `crates/engine/src/iter/source.rs`
- Change: `crates/engine/src/iter/visible.rs`
- Change: `crates/engine/benches/scan_rows.rs`
- Add: `crates/engine/tests/prop_scan.rs`
- Add: `crates/engine/tests/mem_scan.rs`

### How

1. Open one sorted source per table, run and level, and only for the wanted key range.
2. Merge them, and keep for each key the newest version the snapshot may see.
3. Copy whole stretches of rows at once when nothing overlaps.
4. Walk the same range from its end when the caller asks for the reverse order. Versions of a key are still settled newest first.
5. Use a filter to avoid decoding values, but never to skip keys that hide older rows.
6. Read ahead in growing steps, inside the memory budget.

### Why

Reports and index lookups read ranges, not single rows. A scan that skips one block too many shows a row that was changed long ago, and nobody notices. "The last 20 messages" is a short scan from the end; without it that query would read the whole table.

### Impact

Ranges come back as batches of columns in key order or in reverse, correct for their snapshot while files change underneath. It unblocks M06-S10, and later the index scans of M11. Red tier: snapshot correctness.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S9 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, on order and on filters for non-key columns (signed); docs/format.md, on min and max; docs/development-plan/00-contracts.md A4, B1, B2, B3, B5 and B6; crates/engine/src/{scan,levels,state,pageio,rowkey}.rs, iter/, index/ and buffer/table.rs; crates/format/src/reader.rs.

Goal: Return the rows of a key range as batches, in key order or in reverse, exactly as one snapshot sees them, inside the budget.

Files:
  - Change crates/engine/src/iter/source.rs, crates/engine/src/iter/visible.rs, crates/engine/benches/scan_rows.rs
  - Add crates/engine/tests/prop_scan.rs, crates/engine/tests/mem_scan.rs

Build:
1. ScanSpec { branch, seq, table, range, columns, filter, order }. Turn the range into two row keys with the table's key_desc. A partial bound covers every key that starts with it: Included takes them, Excluded leaves them out. A crossed range reads nothing.
2. source.rs. TableSource wraps a write table's RowSource and fills RowBlocks of up to 256 rows. LevelSource walks the segments of one run or one deep level that overlap the range, one open at a time: index page through PageIo, then blocks. It decodes key, internal and asked columns, in batches of 1,024, and cuts rows outside the range by bisection. Leave out a segment whose lowest seq is above the snapshot, and no other.
3. visible.rs, VisibleScan::open(view: Arc<View>, io, budget, spec) and next_batch() -> Result<Option<Batch>>. It holds the view, so replaced segments stay readable. MergeCursor gives runs over all sources, newest first. For each key take the first version with seq <= the snapshot, skip the rest, leave out deletes. A key may go on in the next run or batch, so remember the last prefix and whether it is settled.
4. Copy visible rows with append_range in the longest ranges possible. A batch ends at 1,024 rows or 1 MB, with the asked columns in the asked order. A column a block lacks shows ColumnDef.missing, or null. Fetch long values in one round per batch, for visible rows only.
5. Fast path, for one block from one source: its range, from its separator to the next, lies before every other source's current row; its header says highest seq <= the snapshot and no deletes; no two neighbouring rows have equal key columns. Then hand on whole batches without building row keys, after comparing the first row with the last settled key.
6. Backward. Blocks come from the end of the range and keys fall. Each source hands out one row per key: its newest with seq <= the snapshot, deletes included. A heap takes the greatest key; among equal keys the highest seq wins, and a delete hides the key. No MergeCursor, no fast path; all else holds.
   - LevelSource: versions of a key stand together, newest first: bisect them. When the first row of the decoded batch is visible, a newer one may stand before it: locate (key, snapshot seq), which names the one block to read. Go on in front of the key's first version, with locate when it is not in this batch.
   - TableSource: per key TableIter::seek_before, then seek to (key, snapshot seq).
7. Filter terms are a hint, joined by AND; a comparison with null is never true. When nothing between a block's min and max can match a term:
   - on a key column: pass over the block. All versions of its keys have the same key values.
   - on another column, as B5 warns: let its keys, seqs and operations hide older rows, but decode no values and output no rows.
   No min and max, or a NaN flag and a term NaN could satisfy (NaN is greatest): it can match. A column the block lacks counts as its missing value. This saves decoding, never the read: half a block cannot be checked.
8. Read-ahead, in the scan's direction: one block, then double per use up to cache.readahead_bytes, through PageIo::begin with keep = false, so scans use cached blocks but never fill the cache. Neighbouring blocks with gaps under 64 KB are one read. On OverBudget halve the window, down to one block. Offer free_readahead(bytes) for Shrinkers.
9. Reserve on the Query line for decoded blocks and the batch. When a batch of a wide column does not fit, read it row by row as SegmentIter does. If one row does not fit, OverBudget.
10. After an error next_batch repeats that error, never an early end.
11. benches/scan_rows.rs, group scan_rows: 1 million rows of 8 columns in one and in three levels, 10% updated in l0; 2 of 8 columns; ranges of 10 rows; both orders.

Tests to write:
- prop_scan.rs (property), on the simulator: hand-made tables, runs, bulk runs and levels from a random history with deletes, many versions per key and mixed key_desc. Random ranges (partial bounds too), columns and seqs equal a BTreeMap of all versions. Backward equals the reverse of Forward, also for a key with 5,000 versions and while rows are added to the table.
- prop_scan.rs, both orders: with random filters, applied again to the output, the rows equal the filtered model. The trap: the newest version fails the filter, an older one in a deeper level matches; it must not appear.
- prop_scan.rs: a scan in each order finishes unchanged when a new view without the old segments is installed meanwhile. The fast path off (a test-only flag) changes nothing. The first batch of a Backward scan over 100 MB reads at most 4 blocks.
- mem_scan.rs (memory), both orders: over 200 MB with 9 sources and 4 MB for Query the heap stays under 4 MB plus 256 KB. With 2 MB it still finishes.
- unit: empty range, empty table, a segment with deletes only; a corrupt block in the middle gives the same error twice.

Check: `cargo xtask check engine`

Hot path: `cargo xtask bench scan_rows`. New code: save the numbers with --save before.

Do not build: its use in Snapshot::scan (M06-S10), filtering by value (the SQL layer), several threads.

Done when: every scan equals the model on all seeds in both orders, inside the budget.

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

## M06-S11 Large commits through segments

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M06-S4, M06-S7

### Files

- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/log/reader.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/stages.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Add: `crates/engine/tests/it_bulk.rs`
- Add: `crates/engine/tests/crash_bulk.rs`
- Add: `crates/engine/tests/mem_bulk.rs`
- Add: `fuzz/corpus/sort_run/`

### How

1. Sort the incoming rows in pieces that fit in memory, then merge the pieces into finished segments.
2. Sync these files while nobody can see them yet.
3. Make them all visible at once with one small record in the log.
4. After that let the manifest name them, in the same edit that lets go of that log file.
5. Prove with crashes that a large commit is there completely or not at all.

### Why

Loading a table or building an index writes more than the log and the buffer can hold. Cutting it into many small commits would show half of it to everybody.

### Impact

One commit can be as large as the disk, inside a few megabytes of memory. It unblocks M06-S10, and later M09-S2, M11-S7, M12-S2 and M14. Red tier: durability, recovery and isolation.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S11 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, sections on log records (type 4), groups, the manifest (fixed_seq), recovery steps and crash points (signed, final); docs/development-plan/00-contracts.md A3, A4, B2, B4, B5 and C6; crates/engine/src/bulk.rs, state.rs, levels.rs and iter/ (from M06-S1 and M06-S7); crates/engine/src/commit/, flush.rs, recover.rs, log/ and row.rs.

Goal: Build Engine::bulk and BulkWriter: rows go to segments first, then one log record makes them all visible. A crash leaves all of the commit or nothing.

Files:
  - Change crates/engine/src/bulk.rs, crates/engine/src/flush.rs, crates/engine/src/recover.rs, crates/engine/src/log/reader.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/stages.rs, crates/engine/src/commit/conflict.rs
  - Add crates/engine/tests/it_bulk.rs, crates/engine/tests/crash_bulk.rs, crates/engine/tests/mem_bulk.rs
  - Add fuzz/corpus/sort_run/

Build:
1. bulk(branch) takes a WorkMemory of compaction.bulk_bytes on the Query line, or returns OverBudget. A branch other than MAIN is NotFound { what: "branch" }.
2. write(op): the row checks of path.rs step 2 (make them one shared function), then key prefix, operation number and row entry go into a sort buffer. When it is full, sort by prefix, then operation number downwards, keep only the last operation of each key, and write a run tmp/bulk-<n>-<i>.run with direct I/O, in chunks of up to 64 KB of kind 32. Compare free space with log.min_free_bytes after every 1 MB.
3. Before the commit merge the runs, several passes when there are more than fit with 64 KB each, into segments with stored seq 0, cut at compaction.segment_bytes between keys. Cold once the bulk has passed compaction.cold_min_bytes, else Hot. finish() has synced each file and its name in seg/ before the log hears of it. A sort buffer that never filled goes straight to a segment.
4. commit(req): req.writes must be empty, no rows at all returns the visible seq. Conflicts, when req.snapshot = Some(s): note the visible seq c, then outside the lock compare with every table and segment whose highest seq is above s. Walk both sides by key and seek the one that is behind. Repeat for versions above c until at most 256 rows are left, or 10 times. Do the last part under the lock. A key with a version above s is Conflict { why: "row changed" }.
5. The switch. Outside the lock wait until nothing is frozen and nothing is pending. Then under the commit lock:
   a. checks (writes stopped, disk space), the last conflict part, the other stages; ctx.bulk names the tables and segments. Rows in ctx.extra become one more small segment, written here.
   b. log.rotate() gives file F. If the active table has rows, freeze it. B = last seq + 1.
   c. append the type 4 record to F: first_seq B, the ids and metadata of the segments, rows at most u32::MAX.
   d. log.rotate() again gives file G. The new active table has first_log = G. So the record is the last commit in its file.
   e. Shared::change puts the segments into the view as one l0 run with fixed_seq B and sets pending = { log: F, next_log: G, metas }. Then applied_seq = B.
   Older rows are in the frozen table or below, newer ones in the new table, so seq ranges never mix. A snapshot below B does not see the run.
6. Outside the lock wait for the ticket, then return. If the log fails, writes stop for good as for any commit, and B never becomes visible.
7. flush.rs: a flush of the frozen table adds the pending AddSegment edits (with fixed_seq B) to its own and sets LogStart(G), all in one apply. With nothing frozen apply the pending edits and LogStart(G) alone. Both only when durable_seq has reached B and current_file() has reached G. While pending is set, no table may freeze and no log file from F on is removed.
8. reader.rs: accept type 4; only a type 3 record may follow it in its file, else Corrupt { what: "log record" }.
9. recover.rs, on a type 4 record: a segment that is missing or differs from its metadata is Corrupt { what: "segment" }. Write out the replay table if it has rows, keep the metas, go on. When the next log file is reached, or the new log file of step (g) exists, apply AddSegment for all plus LogStart(that file) in one call. Edits and log start move together, so a type 4 record is never replayed after its segments were added. Removing unnamed segments stays the last step.
10. abandon() and Drop remove runs and finished segments; after a crash recovery does. log.open_damaged_read_only shows bulk rows without writing.

Tests to write:
- it_bulk.rs: random operations with repeated keys and deletes equal the same operations in small commits, for reads, scans, old snapshots and after reopening; readers see all or nothing; two bulks and 4 writers at once; a conflict before, during and at the last check; a later commit to the same key wins; abandon leaves no file; a bad row is refused and the writer goes on.
- crash_bulk.rs, suite "bulk": small settings, 1 to 3 bulk writers and 2 ordinary ones, flushes running, cut_power_after a random number of disk calls, up to 4 generations and crashes inside recovery. A returned commit is there completely, an unfinished one completely or not at all, and nothing unnamed is left in seg/ or tmp/.
- crash_bulk.rs: the same with sync_error_rate and with disk_full_at.
- mem_bulk.rs (memory): 300 MB of rows with bulk_bytes of 4 MB: heap peak at most 4 MB plus 512 KB beyond the engine's own.
- unit: runs in several passes, one row, one key 100,000 times.

Check: `cargo xtask check engine --sim bulk --fuzz sort_run,log_file`

Do not build: SQL use (M12-S2), idempotency and audit stages (M08), sealing of runs (M08-S5), resumable loading (M09-S2).

Done when: over 200 crash seeds no bulk commit is ever half there, and small commits wait only for steps b to e.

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

## M06-S12 Compaction task and clean-up

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M06-S5, M06-S6, M06-S7

### Files

- Change: `crates/engine/src/compaction/task.rs`
- Add: `crates/engine/tests/it_compaction_task.rs`

### How

1. Run one background task that asks the picker for a job and works on it in small steps.
2. Add a second task that only merges new files, and only when memory is free.
3. Swap the files in the manifest and in the view, then wait until nobody reads the old ones.
4. Delete old files only after that.
5. After an error keep the inputs, wait and go on with other work.

### Why

A merge is only safe if its result is recorded before its inputs disappear, and if a reader who started earlier can finish. This is the only running code that deletes segments that once held data.

### Impact

Merging runs by itself, survives errors and can be paused, stopped or asked to finish everything. It unblocks M06-S10. Red tier: it deletes files.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S12 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md, sections on the manifest, failures and crash points (signed, final); docs/development-plan/00-contracts.md A2 to A4, B2, B4, B6 and C6; crates/engine/src/compaction/ (from M06-S1, M06-S6 and M06-S7), state.rs, levels.rs, memory.rs and cache.rs; crates/env/src/sim/.

Goal: Run compaction in the background: pick, merge, install, clean up. No input is deleted before its replacement is durable and its last reader is gone, and no error stops the engine from serving.

Files:
  - Change crates/engine/src/compaction/task.rs
  - Add crates/engine/tests/it_compaction_task.rs

Build:
1. Compactor::start(parts) -> Compactor with wake(), set_paused(bool), compact_all(), stop() and stats(). parts holds env, Shared, Manifest, settings, budget, the guaranteed WorkMemory, Limiter, Cache, a RetentionFactory and a Partition. It must work without Engine, so tests can drive it.
2. Two env tasks share one mutex-guarded state { busy, avoid, settled, running, obsolete, mode }:
   - "compact-1" takes any job and uses the guaranteed WorkMemory.
   - "compact-2" takes only L0 jobs, only while "compact-1" is busy with another level, and only if it can take another WorkMemory of the same size. Without it one long merge between deep levels would let L0 fill up.
   max_sources = (memory - 3.5 MB) / 384 KB, at least 2.
3. One step does one of these, in this order: remove obsolete files; go on with the current job; pick a new one; else Idle. With compaction.paused nothing new is picked, and a running job stands still.
4. Picking: build PickInput from the current view. Leave out the segments of view.pending: the manifest does not name them yet. oldest_live is the lowest live snapshot seq, or the visible seq. Mark inputs busy under the mutex.
5. Free space: a merge needs the bytes of all its inputs plus log.min_free_bytes free. Otherwise try again after 10 seconds and count compaction_no_space_total.
6. A Move: one Shared::install with RemoveSegment and AddSegment of the same id with the new level, and with_level() for the view. It reads and writes no data.
7. A merge: call Shared::begin_merge with the factory after the inputs are chosen, then create the MergeJob. After each step pass the written bytes to Limiter::take; Some(t) means IdleUntil(t). urgent when l0 has reached level0_slow. When done: install, call keep() on the result, put the inputs on the obsolete list, wake waiters, and after an L0 job call note_drained.
8. Clean-up: remove an obsolete segment when users() is 1, which means that no view, snapshot or scan has it. Forget its cached pages first, then Disk::remove. At most 8 files per step, then one sync_dir. If a removal fails, warn and try again after 10 seconds. After a crash recovery removes what the manifest no longer names.
9. Errors of a job. In each case drop the job, which removes its outputs, and release busy:
   - OverBudget: try again with twice the memory, the extra part taken for this job only, up to 8 times; if that is refused, wait 10 seconds.
   - DiskFull: wait 10 seconds. SyncFailed or Io on an output: the inputs are untouched, so wait 10 seconds and start again with new ids. After 5 in a row log an error once a minute.
   - Corrupt or a read error of an input: put that segment into avoid until restart, log file and offset once, and count compaction_errors_total. Merge the rest. Never remove it, never write a segment without its rows.
   - DiskFull from Shared::install changed nothing: as above. Any other error from it: nobody knows which files count. Call keep(), remove nothing and stop compaction.
10. compact_all(): note mark = the next segment id, use pick_full until it returns None, without speed limit, then return. It returns the first error, and ShuttingDown when stopped. M09-S4 uses it.
11. stop() ends both tasks after their current step, drops the jobs and does not wait for old readers.
12. stats(): bytes and segments per level, l0 runs, bytes read and written, jobs by kind, current rate, obsolete files and bytes not removed yet, avoided segments, paused, idle. Counters compaction_read_bytes, compaction_written_bytes, compaction_moves_total.

Tests to write:
All in it_compaction_task.rs, on the simulator, with base 256 KB and segments of 64 KB.
- Feed random commits as l0 segments through Shared::install, and compare all visible rows with a BTreeMap after every few steps, at the newest seq and through views taken earlier. When it goes quiet, l0 is under level0_trigger and every level is within its size.
- While a view is held no file it names is removed. After it is dropped they go, and seg/ holds exactly what the manifest names.
- cut_power_after a random number of disk calls, crash(), reopen the manifest: every named segment passes verify() and the visible rows equal the model.
- One flipped byte in an input: the segment stays, its error is counted, others still merge, reads of other rows work.
- DiskFull for a while, then space again: nothing is lost. A job that needs 20 MB for one row gets it or waits.
- A long merge between deep levels does not hold up l0 when memory is free.
- compact_all with no snapshot: only level 7 is left, without deletes and without old versions. With a live snapshot its versions stay.
- stop() in the middle of a merge leaves nothing in tmp/ and nothing unnamed in seg/.
- With paused set l0 grows and no file changes. Afterwards it catches up.

Check: `cargo xtask check engine --sim mergejob`

Do not build: starting it in Engine::open and slowing commits (M06-S10), removal by branch and backup reachability (M07-S6), new picking rules.

Done when: the visible rows never change, no file is removed while a view uses it, and no single error stops the task.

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

## M06-S10 Wire it together inside 64 MB

- **Kind:** Build
- **Category:** Wiring and tests
- **Stage:** 4
- **Runs after:** M06-S2, M06-S8, M06-S9, M06-S11, M06-S12

### Files

- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/scan.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/stats.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Change: `crates/engine/benches/engine_get.rs`
- Change: `crates/engine/tests/model_engine.rs`
- Change: `crates/engine/tests/crash_recovery.rs`
- Add: `crates/engine/examples/load.rs`
- Add: `crates/engine/tests/crash_compaction.rs`
- Add: `crates/engine/tests/mem_engine.rs`
- Add: `crates/engine/tests/it_pressure.rs`

### How

1. Start memory, cache, recovery and compaction in the right order when a database opens.
2. Send every read, scan and conflict check through the new code, and remove the slow one.
3. Slow commits down when merging falls behind.
4. Run the whole engine in a real 64 MB limit on Linux with far more data than memory.
5. Repeat all crash and model tests with compaction running.

### Why

Each part keeps its own promise. Only the whole engine under a hard limit, with crashes, shows whether the promises hold together.

### Impact

The storage engine reads in two rounds, merges by itself and stays inside its budget. It completes M06 and unblocks M07 and M08. Red tier: it changes the commit path and what every read returns.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M06-S10 of docs/development-plan/M06-memory-index-compaction.md.

Read first: docs/storage.md (signed, final); docs/development-plan/00-contracts.md A3 to A5, B2, B4 to B6 and C6; DATABASE_SPEC.md 2 (T1, T2), 4 and 6.1 to 6.3; all of crates/engine/src/; docs/decisions/M06-S2.md; crates/engine/tests/model_engine.rs and crates/engine/tests/crash_recovery.rs; docs/testing.md.

Goal: Join the parts of M06 into the engine, and show that it stays correct and inside 64 MB while it reads, writes, merges and crashes.

Files:
  - Change crates/engine/Cargo.toml, crates/engine/src/engine.rs, crates/engine/src/snapshot.rs, crates/engine/src/scan.rs, crates/engine/src/flush.rs, crates/engine/src/recover.rs, crates/engine/src/stats.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/conflict.rs
  - Change crates/engine/benches/engine_get.rs, crates/engine/tests/model_engine.rs, crates/engine/tests/crash_recovery.rs
  - Add crates/engine/examples/load.rs, crates/engine/tests/crash_compaction.rs, crates/engine/tests/mem_engine.rs, crates/engine/tests/it_pressure.rs

Build:
1. Engine::open: memory::plan, Memory::start, Cache and PageIo, their shrinkers (order 0 read-ahead, 10 spare buffers, 20 pages), recovery, log writer, flush, idle mark, Compactor. If a step fails, undo the earlier ones in reverse. close(): refuse new calls, stop Compactor, flush and mark, then the log, then give the lock back.
2. kept_from at open: old versions may be gone if a merge ever ran. When every id from 1 to next_segment - 1 is still in the manifest, none has, and kept_from is 0. Otherwise it is the recovered last seq.
3. snapshot.rs: get and get_many use PointReader, scan uses VisibleScan in both orders, so ScanOrder::Backward is no longer refused. Remove the search of M05-S8 from snapshot.rs and scan.rs; keep the types.
4. conflict.rs in two parts. Before the commit lock: newest_seqs for all written keys above the request's snapshot, at visible seq c. Under the lock: only versions above c, which are in the tables or in a run flushed since. So the lock is not held for disk reads in the usual case. A request, a bulk one too, whose snapshot is below kept_from and not in the live list is Conflict { why: "snapshot too old" }: a delete it should see may be gone.
5. path.rs: before the lock call Throttle::pace. Delay waits that long; Stop waits until l0 is under level0_stop, at most buffer.stall_millis, then Timeout. Neither holds a lock. Bulk commits and the idle mark do not wait.
6. flush.rs: limit_memory(3.5 MB) for its writer; wake Compactor after each install; call note_flushed. OverBudget is handled like DiskFull: keep the table, try again after a second. It must not stop writes.
7. Engine::flush_now() switches to a new table and waits until the frozen one is in a segment. Engine::compact_all() is flush_now(), then Compactor::compact_all(). Both are public; M07 and M09 use them.
8. stats.rs: EngineStats with MemoryReport, cache usage, Compactor stats, read_rounds, false positive share, commit delays and stops, kept_from, age and seq of the oldest snapshot, which holds back clean-up, and background_idle: nothing frozen or pending, no job to do, no old file left to remove.
9. engine_get.rs, group engine_get, on the real disk: 2 million rows of 200 bytes after compact_all, memory.total_bytes 64 MB, random existing keys, absent keys, and get_many of 100.
10. examples/load.rs, extra arguments are settings as key=value: `fill <dir> <MB>` commits 100 random rows of 200 bytes at a time and prints a line per second (rows, commits per second, slowest commit, l0 runs, bytes per level, used bytes per budget line); `bulk <dir> <MB>` does it in one bulk commit; `read <dir> <seconds>` reads random keys with 8 threads and prints p50, p99, the shares of read_rounds and the hit rate; `check <dir>` runs verify() and check_segment on every segment. An error is printed as it is, exit code 1.
11. Cargo.toml: put mem_engine into the mem64 list, so CI runs it on Linux.

Tests to write:
- model_engine.rs: the same model with compaction on, small levels (tables of 64 KB, base 256 KB, segments 64 KB, level0_trigger 2), bulk commits, long-lived snapshots, scans in both orders and a table with mixed key_desc. snapshot_at follows the rule below.
- crash_compaction.rs, suite "compaction": clients, bulk commits, held snapshots, flushes and merges at once; cut_power_after, crash, reopen, up to 5 generations, also inside recovery. Every acknowledged commit is there, nothing else; deep levels have no overlap; seg/ holds only named files. Again with sync_error_rate and disk_full_at.
- crash_recovery.rs: run it with compaction on. One expectation changes, as contracts B5 says: snapshot_at below stats().kept_from is NotFound. At or above it nothing changes. Loosen nothing else.
- mem_engine.rs (memory, for mem64): with 64 MB in total write 256 MB of rows that hardly compress, over existing keys too, while 4 threads read and one scans; then compact_all, reopen and compare a sample. The budget's peak stays at or under the total, and the process survives memory.max=64M. MEM_MB raises the size; a second test with 1,300 MB is #[ignore = "slow"].
- it_pressure.rs: with compaction.paused the l0 runs rise to level0_slow, commits get slower, at level0_stop they end with Timeout, reads go on, memory does not grow; reopened without it, commits work again. A scan held open for long keeps its files and nothing else. A query that takes all free memory makes the cache shrink, and flush and merges go on. A deleted segment file makes open fail and names it.

Check: `cargo xtask check engine --sim compaction`, then `cargo xtask sim recovery --seeds 2000`, `cargo xtask sim bulk --seeds 2000` and `cargo xtask mem64 mem_engine`

Hot path: `cargo xtask bench engine_get` and `cargo xtask bench engine_commit`, before and after. For "before" use the last commit before this slice.

Do not build: branches (M07), encryption (M08), the 100 GB run (M09-S2). T1 and T2 are judged at Gate 2.

Done when: all suites pass with compaction on, mem_engine finishes under the kernel's 64 MB limit, and no read goes through the old search.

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

After every slice has merged, the owner does these by hand, from the repository root. The example program `load` is in `crates/engine/examples/load.rs`. The Linux commands need the machine from M01-S1 to be running (`limactl start dev`).

- **All tests:** `cargo xtask check engine --sim compaction --fuzz filter_page,sort_run,index_page,segment_file,log_file`. The last line is `CHECK PASSED`. Then leave `cargo xtask sim compaction --seeds 20000` and `cargo xtask sim bulk --seeds 20000` running. No failure.
- **Inside 64 MB, 20 times more data:** `cargo xtask linux cargo build -p engine --release --example load`, then `cargo xtask linux bash -c 'systemd-run --user --scope -p MemoryMax=64M -p MemorySwapMax=0 "$CARGO_TARGET_DIR/release/examples/load" fill /var/tmp/m06 1300'`. It finishes and is not killed. The first level stays in single digits most of the time, and the budget lines never sum to more than 64 MB. While it runs, `cat` the scope's `memory.peak` in a second shell: at most 67108864.
- **Count the disk rounds:** the same command with `read /var/tmp/m06 60`. Nearly all reads take 2 rounds or fewer, and a few percent take 3. The p99 in a virtual machine on a laptop says nothing about T2.
- **Stop merging on purpose:** `fill /var/tmp/m06b 1300 compaction.paused=true` in the same 64 MB scope. From 8 runs on commits get slower, at 12 they end with a timeout error. Memory does not grow. Run it again without the setting on the same folder: the runs go down and commits work.
- **Lose a file:** delete one file from `/var/tmp/m06/seg/` and start `read` again. It must refuse to open and name the missing file. It must not start and return fewer rows.
- **Kill a bulk load:** start `bulk /var/tmp/m06c 2000`, and kill it with `kill -9` before it reports success. `read` on that folder finds no rows from it, and after opening `tmp/` is empty.
- **Break it on purpose:** on a scratch branch let `KeepVisible` in `crates/engine/src/compaction/retention.rs` ignore the live snapshots, and run `cargo xtask check engine --sim compaction`. It must end with `CHECK FAILED` and print a seed. Put it back, then make `may_contain` in `crates/engine/src/filter.rs` answer false for one hash in a thousand. `prop_filter_pages` and the model tests must fail. If either passes, stop and do not start M07 or M08. Throw the branch away.
