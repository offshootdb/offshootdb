# M09 · Storage gate, Gate 2

**Goal:** Measure the finished storage engine against targets T1, T2, T3, T5 and T6 on the lab machine, cut its power for real, and decide whether SQL may be built on it.<br>
**Phase:** 2, storage engine<br>
**Depends on:** M07, M08<br>
**Spec:** sections 2, 3, 9 (Milestone 2 gate) and 11; targets T1, T2, T3, T5 and T6<br>
**Switches:** none of its own. After a go, M09-S7 turns on by default `experimental.branches`, `experimental.encryption`, `experimental.safe_retries` and `experimental.audit`<br>
**Reserved ids:** none<br>
**Goes live when:** the owner records a go at Gate 2 in M09-S6 and M09-S7 is merged. Until then nothing in M10 starts, and the repository stays private.

**One window.** Only M09-S6 needs a server. Everything else is built and tried small on your own computer and in the Linux VM. The runs are estimated at 52 hours, between 35 and 95, in window 2 (contracts A12). Merge nothing into `main` between the first and the last run: all results must come from one commit and one machine. The server's power must be cut from outside, so it needs a real power off, not only a restart.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M09-S1 | Scaffold: gate 2 runs | Build | 1 | none |
| M09-S2 | T1 and T2: point reads from 100 GB inside 64 MB | Build | 2 | M09-S1 |
| M09-S3 | T3: 10,000 live branches | Build | 2 | M09-S1 |
| M09-S4 | T5: size against RocksDB with zstd | Build | 2 | M09-S1 |
| M09-S5 | T6: long crash campaign | Build | 2 | M09-S1 |
| M09-S8 | T6: lost writes on a real disk, and the power cut loop | Build | 3 | M09-S5 |
| M09-S9 | Script of window 2 | Build | 4 | M09-S2, M09-S3, M09-S4, M09-S5, M09-S8 |
| M09-S6 | Run Gate 2 and cut the power | Gate | 5 | M09-S9 |
| M09-S7 | Write the results and correct the later prompts | Build | 6 | M09-S6 |

## M09-S1 Scaffold: gate 2 runs

- **Kind:** Build
- **Category:** Benchmark tools
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `Cargo.lock`
- Change: `crates/bench/Cargo.toml`
- Change: `crates/bench/src/lib.rs`
- Change: `crates/bench/src/runs.rs`
- Change: `crates/bench/src/record.rs`
- Change: `crates/bench/src/measure.rs`
- Change: `crates/bench/src/gate1/mod.rs`
- Change: `crates/bench/src/rivals/mod.rs`
- Add: `crates/bench/src/bin/under_test.rs`
- Add: `crates/bench/src/gate2/mod.rs`
- Add: `crates/bench/src/gate2/job.rs`
- Add: `crates/bench/src/gate2/ours.rs`
- Add: `crates/bench/src/gate2/rows.rs`
- Add: `crates/bench/src/gate2/load.rs`
- Add: `crates/bench/src/gate2/pointread.rs`
- Add: `crates/bench/src/gate2/branches.rs`
- Add: `crates/bench/src/gate2/size.rs`
- Add: `crates/bench/src/gate2/spool.rs`
- Add: `crates/bench/src/gate2/workload.rs`
- Add: `crates/bench/src/gate2/durability.rs`
- Add: `crates/bench/src/gate2/replay.rs`
- Add: `crates/bench/src/gate2/report.rs`
- Add: `crates/bench/tests/it_gate2_job.rs`
- Add: `crates/bench/tests/it_gate2_judge.rs`
- Add: `crates/engine/tests/it_features_together.rs`

### How

1. Add a second small program, `under_test`, that holds only our engine and the load. The limit of 64 MB applies to this program alone.
2. Write the part that starts it inside the limit, on cold caches, and reads its result back.
3. Write the test rows, so that every value read later can be checked.
4. Write the judge now, before any number exists, with the limits taken from the spec.
5. Leave the measurements as stubs for four parallel slices.
6. Test in the engine what M07 and M08 could not test alone, because they were built side by side: retries, encryption and dropped tables together with branches.

### Why

The limits must be fixed before anyone sees a result. And if the benchmark program itself, with five rival databases linked in, ran inside the 64 MB, we would measure the rivals' code and not our engine.

### Impact

The four measuring slices can start together, and none of them can move a limit. It unblocks M09-S2 to M09-S5. Red tier: read `report.rs` and `job.rs` in full, because a mistake there approves or refuses the wrong engine.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S1 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A3, A5, A8, B2, B5 to B8, B22, C2 and C6; DATABASE_SPEC.md 2, 9 and 11; crates/bench/src/record.rs, runs.rs, main.rs, latency.rs, measure.rs, cgroup.rs, gate1/mod.rs, gate1/verdict.rs and rivals/mod.rs; lab/machine/README.md, run-in-64m.sh and drop-caches.sh; crates/engine/src/engine.rs, stats.rs and lib.rs; crates/datagen/src/rng.rs and words.rs.

Goal: Build the frame of the gate 2 runs: a program limited to 64 MB, rows that can be checked, and the judge. Measurements stay stubs.

Files:
  - Change Cargo.lock, crates/bench/Cargo.toml, crates/bench/src/lib.rs, crates/bench/src/runs.rs, crates/bench/src/record.rs, crates/bench/src/measure.rs, crates/bench/src/gate1/mod.rs, crates/bench/src/rivals/mod.rs
  - Add crates/bench/src/bin/under_test.rs, crates/bench/src/gate2/mod.rs, crates/bench/src/gate2/job.rs, crates/bench/src/gate2/ours.rs, crates/bench/src/gate2/rows.rs, crates/bench/src/gate2/load.rs, crates/bench/src/gate2/pointread.rs, crates/bench/src/gate2/branches.rs, crates/bench/src/gate2/size.rs, crates/bench/src/gate2/spool.rs, crates/bench/src/gate2/workload.rs, crates/bench/src/gate2/durability.rs, crates/bench/src/gate2/replay.rs, crates/bench/src/gate2/report.rs, crates/bench/tests/it_gate2_job.rs, crates/bench/tests/it_gate2_judge.rs, crates/engine/tests/it_features_together.rs

Build:
1. Small additions, nothing else in those files: bench depends on engine and env, default-run = "bench". Better::of: "errors" lower is better, "count" higher. Load gains its histogram. gate1's Gathered and its list of datasets become pub(crate). Rival gains attach(&mut self, schema: &TableSchema) -> Result<()>, which opens a folder that an earlier process settled; default NotSupported("rival attach").
2. job.rs, complete. Job { kind, system, dir, seed, run, rows, seconds, warm_up, rate, workers, settings: Vec<(String, String)>, input, out } as JSON. JobResult { values, latencies (as buckets), settings, notes, cgroup }. run_job(job, limit_mb: Option<u64>) -> Result<Outcome>, Outcome { Done(JobResult), OutOfMemory { peak } }. It runs `sudo -n /usr/local/lib/lab/drop-caches.sh`, then `lab/machine/run-in-64m.sh --mb N -- <under_test> job <file>`. Exit 137 is OutOfMemory: a result, not an error. Any other failure is an error with the last lines of stderr. Without a limit (tests, macOS) start it directly and note "no memory limit". Every job gives t1_limit, t1_swap and t1_out_of_memory.
3. The parent builds the program once per run: `cargo build --release -p bench --bin under_test --target-dir target/under-test`, without the feature `rivals`, since linked rivals cost memory. Rival jobs use a second build with it in target/under-test-rivals.
4. under_test.rs, complete: subcommands job, write, check and replay (arguments through clap), each calling one function of the module that owns it. It first compares memory.max and memory.swap.max with the job's limit and refuses to run on a difference. It notes memory.current before the engine opens as harness_bytes. The program itself keeps under 2 MB in memory.
5. ours.rs, complete. open(dir, settings) through Env::real. Settings other than experimental.* and encryption.* are refused: the gate judges the product as it ships. idle(engine, limit) waits for EngineStats.background_idle. settle(engine): Engine::compact_all(), clean_up(), then idle. folder_bytes(dir) -> { seg, log, manifest, other } from file lengths. direct_io(dir): on Linux every open file below dir except lock and config.toml must show O_DIRECT in /proc/self/fdinfo; otherwise the job fails.
6. rows.rs, complete. Points { seed, rows }, table id 1,000: k i64 (key), version i32, grp i32, amount decimal(12,2), created timestamptz, note text (100 to 300 bytes from words.rs), body bytes (512, random). key(i) = 8 x i + (hash(seed, i) mod 8), so keys rise with i without a table, and missing_key(i) exists. row(i, version); check(i, values) -> Result<i32> recomputes the row and returns its version. nth(x) = (a x + b) mod rows with a coprime to rows (u128 arithmetic) visits every row once in scattered order; place(i) is its inverse. load_range(engine, branch, from, to) writes rows of version 0 as one BulkWriter commit.
7. report.rs, complete: judge(records). Limits are constants beside the spec's words, and no argument or setting reaches this file.
   - T1 "Everything below runs in 64 MB": t1_limit = 67,108,864 and t1_swap = 0 in every record that ran our engine under T2, T3, T5 and T6, and t1_out_of_memory = 0.
   - T2 "p99 point read under 1 ms": t2_stored >= 100,000,000,000 bytes, t2_wrong = 0, and the p99 of every single run, not the median, below 1,000,000 nanos for t2_read and for t2_read_compacting.
   - T3 "10,000 live branches": t3_live and t3_written >= 10,000, t3_wrong = 0, t3_table_bytes_added = 0.
   - T5 "Smaller on disk than RocksDB with zstd": per dataset, largest run of ours < smallest run of RocksDB. Embeddings are shown and not judged.
   - T6 "No acknowledged commit is ever lost": t6_lost = 0 and t6_broken = 0 in the records of gate2-durability, gate2-replay and gate2-power, with at least 50,000 seeds per suite, 500 kills and 1,000 replay cases in each run, and 50 power cuts in total.
   A missing metric is a failed condition. blocked: gate_problems(), different commits, different machines (only gate2-power may come from another one, which is then named), a load made by another commit, a missing record, a dataset of gate 1 missing.
8. runs.rs: gate2-load, gate2-points, gate2-branches, gate2-size, gate2-durability, gate2-replay, gate2-power, and gate2, which holds the judge; its run only prints the order of the others and returns InvalidArgument. Every loop over runs goes through progress::each_part.

Tests to write:
- it_gate2_judge.rs, with hand-made records: each condition at its limit, just inside and just outside; one bad run among three fails T2; each blocked reason alone blocks; embeddings never fail T5.
- it_gate2_job.rs (integration): a job round-trips without a limit; a failing child gives its stderr; on Linux only, a child that touches 100 MB gives OutOfMemory, and one outside its limit refuses.
- unit: place(nth(x)) = x for 10,000 values of x at three sizes; keys rise; check refuses a changed byte; load_range then get gives the rows back.
- it_features_together.rs (integration, simulator), M07 and M08 together. Expired retry keys on main while a child branch lives: a sweep writes nothing, and fast_forward(main, child) is Ok; once it is dropped the next sweep deletes them. RowExists on a child holds for a row only its parent wrote. An encrypted table with three domains, one destroyed: after drop_table_rows, compact_all and clean_up no block of it is left, and other tables are whole. Report a failure; do not fix the engine here.

Check: `cargo xtask check bench engine`, then `cargo test -p bench --features rivals`

Do not build: the measurements (M09-S2 to M09-S5, M09-S8). Do not run a gate.

Done when: `bench judge gate2` is right on every hand-made record, and each run names the slice it waits for.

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

## M09-S2 T1 and T2: point reads from 100 GB inside 64 MB

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M09-S1

### Files

- Change: `crates/bench/src/gate2/load.rs`
- Change: `crates/bench/src/gate2/pointread.rs`
- Change: `crates/bench/src/rivals/rocksdb.rs`
- Change: `crates/bench/src/rivals/sqlite.rs`
- Add: `lab/rivals/low-memory.md`
- Add: `crates/bench/tests/it_gate2_points.rs`

### How

1. Load 200 million rows inside 64 MB, in a way that can stop and go on.
2. Update a part of them in scattered order, so the data sits on several levels as in real life.
3. Read random keys at a fixed rate from a cold start, first in quiet, then while compaction runs.
4. Check every value that comes back.
5. Give RocksDB and SQLite the same rows, the same limit and the best low-memory settings we can find.

### Why

A small dataset, a warm cache or a freshly sorted file would each make T2 look easy. The run has to remove all three, or the result says nothing about real use.

### Impact

T1 and T2 can be measured with one command each for loading and reading. It unblocks M09-S6. Amber tier: read how the rates and the warm-up are chosen.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S2 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A8, B2, B5, B6 and C6; DATABASE_SPEC.md 2, 3, 5 (Low-RAM reads, Compaction), 6.3 and 11; crates/bench/src/gate2/job.rs, ours.rs, rows.rs and report.rs (from M09-S1, final); crates/bench/src/measure.rs, latency.rs, rivals/mod.rs, rivals/rocksdb.rs and rivals/sqlite.rs; lab/rivals/rocksdb.md and lab/rivals/sqlite.md; crates/engine/src/stats.rs and read.rs; crates/base/src/metrics.rs.

Goal: Write the runs `gate2-load` and `gate2-points`: at least 100 GB on disk, uniform random keys, no warm cache, 64 MB. Where a choice could favour us, choose against us and record it.

Files:
  - Change crates/bench/src/gate2/load.rs, crates/bench/src/gate2/pointread.rs, crates/bench/src/rivals/rocksdb.rs, crates/bench/src/rivals/sqlite.rs
  - Add lab/rivals/low-memory.md, crates/bench/tests/it_gate2_points.rs

Build:
1. load.rs, run gate2-load. Default 200,000,000 rows (--scale sets the number of rows), about 850 raw bytes each. Work folder <work_dir>/gate2/points-<rows>-<seed>/ with one folder per system. Refuse when free space is below rows x 3,500 bytes (SQLite needs its size twice to vacuum).
2. Ours, in a job limited to 64 MB, since T1 covers loading too. Phase 1: rows::load_range in pieces of 1,000,000 rows. Phase 2: the first rows / 50 values of nth(x) get version 1, by ordinary commits of 100 rows through commit_async with at most 64 waiting. Every commit of both phases also writes the next index into a one-row table (id 1,001), so progress and data are one commit. A restart reads that row and goes on. A freshly sorted load has one level and would flatter us, so afterwards wait for idle and fail when fewer than three levels hold segments. Do not run a full compaction.
3. Rivals: the same final rows in key order, loaded and settled without the memory limit. That is their best case; say so in the report.
4. loaded.json per system: rows, seed, commit, folder bytes, seconds, levels. gate2-points refuses a folder without it or with another seed or row count, and puts the commit into its record. gate2-load skips a system whose loaded.json fits.
5. pointread.rs, run gate2-points. Each run is one part (contracts A8) and a new process on dropped caches with an empty engine cache. Check ours::direct_io. Wait for idle. Requests come from measure::open_loop. The spec names no rate; the judged one is 1,000 reads per second with 4 workers, 30 seconds of warm-up, then 300 seconds.
6. Window A, quiet: t2_read. Keys are key(i) with i uniform over all rows; every column is read. Inside the timed part check the row with rows::check and compare the version: 1 when place(i) is below the number of updates done, else 0. An answer that is wrong, stale or missing counts in t2_wrong and prints i. Checking costs a few microseconds and counts against us.
7. Window B, compaction: one more thread continues the updates of phase 2, 2,000 rows per second in commits of 10, each also moving the progress row of step 2, so a run that was cut off starts again from a known state. It publishes "started" and "done" counters. A read takes done before and started after itself: a row placed below the first must be new, above the second must be old, between them either is right. Metric t2_read_compacting. Once per second read EngineStats: a second counts when compaction wrote bytes in it. Report the share as t2_compacting_share. Below 0.5 the window proves nothing: fail the run and say so. The updates stay in the folder and the next run goes on from them. Refuse to start when they would pass 90% of the rows.
8. Reported, never judged: missing keys (t2_read_missing); 2,000, 4,000, 8,000 and 16,000 reads per second with 32 workers for 30 seconds each, until saturated; the share of reads that needed at most two rounds (EngineStats, read_rounds); cache hits; harness_bytes; memory.peak. t2_stored is the size of our folder.
9. Rivals under the same limit: window A and the missing keys, through attach() and reader(). In the first run try cache_bytes of 8, 16 and 32 MB for each and keep the one with the lowest p99 that was not killed; later runs use it. If all were killed, the result is "out of memory". Window B is not run for them, because Rival has no writes; the report says so.
10. rocksdb.rs and sqlite.rs: write attach(), and a separate `pub const LOW_MEMORY: &[&str]`. PROFILES and everything it does stay as they are, since the owner signed them. RocksDB: 4 and 16 KB blocks, index and filter partitioned and in the block cache with the top level pinned, whole-key filter of 10 bits, direct reads, a limit on open files. SQLite: 4 KB pages, cache_size from cache_bytes, no mmap.
11. lab/rivals/low-memory.md: every setting with value, default, reason and a link to the system's own documentation, what was rejected, and "Where this may be unfair to the rival". The first line reads "Status: not signed". No measured number.

Tests to write:
- all in crates/bench/tests/it_gate2_points.rs (integration), without a memory limit unless said: load 200,000 rows, kill the job in phase 1 and in phase 2, start again, and every row has the right version.
- 2 second windows A and B on that folder count no wrong answer; a row changed behind the reader's back is counted as wrong.
- a loaded.json with another seed is refused; a load with one level fails with its reason.
- feature `rivals`: attach reads the rows that an earlier process loaded; every key named in LOW_MEMORY appears in low-memory.md.
- Linux only: the load of 200,000 rows passes inside 64 MB.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate2_points`

Do not build: branches (M09-S3), sizes on other data (M09-S4), any change to the engine or to report.rs. Do not run the gate and do not say whether a target is met.

Done when: a load survives being killed, every read is checked, and the run refuses a warm, small or one-level set-up.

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

## M09-S3 T3: 10,000 live branches

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M09-S1

### Files

- Change: `crates/bench/src/gate2/branches.rs`
- Add: `crates/bench/tests/it_gate2_branches.rs`

### How

1. Create 10,000 branches from one table, some straight from main and some as long chains.
2. Measure the time and the bytes that creating them costs, on a small and on a ten times larger table.
3. Give every branch its own writes, then read and write on all of them at once.
4. Compute what each branch must see, and compare every answer with it.
5. Drop and create branches under load, and see the space come back.

### Why

Ten thousand branches that exist but were never written to prove little. The hard part is that each keeps its own view while its parent, its children and compaction move on.

### Impact

T3 can be measured and every wrong view is caught. It unblocks M09-S6. Amber tier: read the rule that says what a branch must see.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S3 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A8, B5, B7, B22 and C6; DATABASE_SPEC.md 2 (T3), 6.1, 6.4 and 11; docs/storage.md, sections on branches; crates/bench/src/gate2/job.rs, ours.rs, rows.rs and report.rs (from M09-S1, final); crates/bench/src/measure.rs; crates/engine/src/engine.rs, stats.rs and crates/engine/src/branch/ (public calls only).

Goal: Write the run `gate2-branches`. T3 reads: "10,000 live branches", "All open at once, each with its own writes; creating one copies no table data". All of it happens in a job limited to 64 MB with experimental.branches on.

Files:
  - Change crates/bench/src/gate2/branches.rs
  - Add crates/bench/tests/it_gate2_branches.rs

Build:
1. Each run is one part (contracts A8); a run that was cut off starts again from an empty folder. Base: a new folder per run, 12,000,000 rows of rows::Points in main through load_range, in pieces of 1,000,000 (--scale sets the rows). Settle, close. The small base for step 4 has a tenth of the rows.
2. Shape, for b from 1 to 10,000. Wide: 1 to 6,000, parent main. Deep: 40 chains of 100, where the first of a chain has parent main and every other one has parent b - 1. The names are "b00001" and so on. Keep parent, BranchId, round and main's round at the fork in plain arrays (under 200 KB).
3. Own writes: own(b, s) for s from 0 to 19 are 20 different row numbers from hash(seed, b, s). Slots 0 to 14 put the row with version = b + 20,000 x round; slots 15 to 19 delete it. main is b = 0 and writes the same way, with version = 1,000,000,000 + round. What b must see at row i: walk from b to its parents; the first one that has i among its own rows decides. For b itself its current round counts, for an ancestor round 0, because children fork before any later round, and for main the round it had when the branch was made, which is none for the first 10,000. If nobody has the row, version 0.
4. Make all wide branches first, before anybody writes. The base was settled, so nothing is unflushed; be idle before and after. t3_create, in nanos, times create_branch alone. t3_table_bytes_added is the growth of the folder's seg part; t3_bytes_per_branch is the growth of the whole folder per branch. Do the same on the small base and report both, so a reader sees whether the cost depends on the table.
5. Then write round 0 on every wide branch in scattered order, one commit per branch. For each chain go down the links: write round 0 on the parent, then create the child, so the child must see its parent's unflushed rows. Creation times of the chains go into t3_create_deep.
6. Live window, 30 seconds of warm-up, then 300 seconds, on all 10,000 branches at once: 1,000 reads per second with 4 workers through open_loop, each on a uniform random branch, half of them on one of its own rows and half on any row. One thread writes 200 commits per second: a random branch gets its next round (all 20 rows), and every tenth commit goes to main. "Open at once" means here: every branch can be read and written at any moment, with no step to open it, and 100 random branches hold a live snapshot for the whole window. Write this meaning into the decision file for the owner.
7. Check each answer at once, bytes with rows::check and version by the rule. A round that moved during the read allows either value. The check costs up to about 20 microseconds on a deep branch and counts against us. Metric t3_read by depth: main, wide, depth 1 to 10, 11 to 50 and 51 to 100. T3 names no latency limit, so none is judged.
8. After the window read every branch completely: its 20 own rows, 5 rows of each of up to 10 ancestors, and 20 other rows. Each difference counts in t3_wrong and prints branch and row. t3_live is the number of branches that answered, t3_written those whose own writes were all there.
9. Close, open again (t3_open in nanos), and repeat step 8 on 1,000 random branches.
10. Churn, 300 seconds: ten times per second drop a random wide branch and create a new one from main in its place, with its writes, while reads go on at 500 per second. main has moved on by then, so the new branch must see main's rows of that moment. Afterwards wait for idle, count the branches with branches(), and report the folder's growth and the seconds until clean-up was done. A dropped name must give NotFound.
11. An OutOfMemory outcome in any step ends the run with t1_out_of_memory = 1 and the step's name in a note. It is a result and is written to a record.

Tests to write:
- all in crates/bench/tests/it_gate2_branches.rs (integration), with 60 branches (40 wide, 2 chains of 10) over 20,000 rows and windows of 2 seconds: a full run has no wrong answer and every metric.
- the rule of step 3 against a plain map per branch that copies its parent, for 200 seeds without an engine.
- a planted mistake is found: reading a child through its parent's id gives t3_wrong above zero.
- a writer that moves the parent to round 1 after the fork leaves the child at round 0.
- Linux only, ignored as slow: 1,000 branches inside 64 MB.

Check: `cargo xtask check bench`

Do not build: comparison with other databases (BranchBench is M17-S4), any change to the engine or to report.rs. Do not run the gate and do not say whether T3 is met.

Done when: one command creates, writes, reads, churns and checks the branches, and the planted mistake is counted.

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

## M09-S4 T5: size against RocksDB with zstd

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M09-S1

### Files

- Change: `crates/bench/src/gate2/size.rs`
- Change: `crates/bench/src/gate2/spool.rs`
- Add: `crates/bench/tests/it_gate2_size.rs`

### How

1. Put the rows of each dataset in the order in which they would have been written, and commit them about ten at a time.
2. Compact both databases fully, read everything back, and only then compare sizes.
3. Count every file our database needs, not only its segments.
4. Report the cost of branches and of encryption next to it, without mixing them into the result.

### Why

Gate 1 measured the block format alone. A whole database also stores sequence numbers, indexes, filters, a log and a manifest, and T5 is about all of them together.

### Impact

T5 can be measured on every dataset, and the price of encrypting small tenants is known. It unblocks M09-S6. Amber tier: read what is counted as our size.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S4 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A8, B3, B5, B7, B8 and C6; DATABASE_SPEC.md 2 (T5), 3, 6.6, 9 and 11; docs/encryption.md, sections on domains and small tenants; crates/bench/src/gate2/job.rs, ours.rs and report.rs (from M09-S1, final); crates/bench/src/gate1/mod.rs, gate1/size.rs and gate1/ours.rs; crates/bench/src/rivals/mod.rs and rivals/rocksdb.rs; crates/datagen/src/lib.rs and fingerprint.rs; docs/milestone-1-results.md.

Goal: Write the run `gate2-size`. T5 reads: "Smaller on disk than RocksDB with zstd", "Same data, after both have fully compacted". Where a choice could favour us, choose against us and record it.

Files:
  - Change crates/bench/src/gate2/size.rs, crates/bench/src/gate2/spool.rs
  - Add crates/bench/tests/it_gate2_size.rs

Build:
1. Datasets: the same list as gate 1 (five generators at --scale, default 1000, and every approved real dataset whole). One RunRecord per dataset. One dataset of one run is one part (contracts A8), so a restart measures nothing twice.
2. spool.rs. The parent, outside the memory limit, holds the rows of one dataset and orders them by the dataset's WriteClock; equal times keep key order; without a clock the order is hash(seed, row number). It writes them to one file: for each row the commit number (u32) and the values, each with a type tag and little-endian bytes. A commit holds the rows of one clock tick, or 10 rows without a clock, and at most 100. Refuse a dataset over a quarter of the machine's RAM. Loading in key order under one sequence number would flatter us, because our sequence column would vanish; say so in the first comment.
3. The spool reader is an iterator that holds one commit at a time. It checks every length before it allocates, and a cut or changed file is Corrupt. Values round-trip bit for bit, NaN payloads included.
4. Ours, in a job limited to 64 MB, because T1 says that everything below it runs there. Open with default settings, register the dataset's schema as table 1,000, and commit the spool through commit_async with at most 256 commits waiting. A Conflict or any other error ends the run. An OutOfMemory outcome is recorded as t1_out_of_memory = 1.
5. Note the folder's bytes when the load ends and after idle (t5_before_settle, reported only). Then ours::settle and close. t5_bytes for the system "ours" is every file in the data folder except lock and config.toml: segments with their indexes and filters, the log files that are left, and the manifest. Report the four parts apart.
6. Prove that nothing is missing: a second job opens the folder, scans the table and compares the row count and datagen's fingerprint with those of the dataset in key order. A size without that proof is an error, not a result.
7. RocksDB, without a memory limit and loaded in key order, which is its best case. The first run tries every profile in PROFILES, settles, checks count and fingerprint, and keeps the smallest as t5_bytes for "rocksdb". Later runs load only that profile. Every other profile's size goes into settings.
8. In the first run also report the sizes of SQLite, DuckDB, Parquet and PostgreSQL with their first profile, not judged. One that is not installed becomes a note.
9. Embeddings are measured the same way and marked "shown, not judged", as at gate 1, because the spec stores them raw.
10. Branches, on orders only, reported and not judged. Reopen the settled folder with experimental.branches on. Create 100 branches from main. Each updates its own 1% of the rows in commits of 100. Settle. Report the growth of the folder, and that growth divided by the raw bytes of the changed rows, beside the same ratio for the base table.
11. Encryption, on chat and toolcalls only, reported and not judged. Load the same spool twice more into new databases with experimental.encryption and encryption.enabled on: once with every row in the database's own domain, once with one domain per tenant (domain_column = tenant, create_domain with each tenant's value as text). Report each size against the plain one, and the bytes per tenant for the smallest tenth, the middle and the largest tenth of tenants. A random master key file lies beside the data folder, never in it, and is removed at the end.
12. Three runs by default, each from an empty folder. Remove the work folders after each dataset unless KEEP_WORK=1. Before a dataset starts, check for free space of 12 times its raw size.

Tests to write:
- all in crates/bench/tests/it_gate2_size.rs (integration), without a memory limit. A dataset of 5,000 rows inside the test goes through the whole run for ours and gives every metric named here; with the feature `rivals` also for RocksDB. No test asserts that one is smaller.
- the spool keeps every value of all column types; a file cut at 100 random places gives an error and never a wrong row; rows come out in clock order with ties in key order.
- after the load, rows of one tick share a sequence number and rows of different ticks do not (read through snapshot_at).
- a row dropped between spool and engine makes step 6 fail.
- the four parts of our size add up to the files in the folder.
- the encrypted folder's size is measured only after its rows were read back.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate2_size`

Do not build: new datasets or rival settings, latency (M09-S2), any change to the engine, the format or report.rs. Do not run the gate and do not say whether T5 is met.

Done when: one command gives both sizes for every dataset, no size exists without a full read back, and branches and encryption are shown apart.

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

## M09-S5 T6: long crash campaign

- **Kind:** Build
- **Category:** Tests
- **Stage:** 2
- **Runs after:** M09-S1

### Files

- Change: `crates/bench/src/gate2/workload.rs`
- Change: `crates/bench/src/gate2/durability.rs`
- Add: `crates/bench/tests/it_gate2_durability.rs`

### How

1. Write one busy program that commits in every way the engine offers and prints each commit after it was acknowledged.
2. Write the checker that opens the folder afterwards and compares it with that list.
3. Kill the program hundreds of times at random moments, and check after each kill.
4. Run all crash suites in the simulator with seeds that nobody has used before.

### Why

The crash suites of each milestone test one part at a time. T6 is about all of them at once: branches, encryption, large commits, retries, compaction and recovery in one process that dies again and again.

### Impact

T6 has a workload and a checker that the simulator, real kills and real power cuts can share. It unblocks M09-S8 and M09-S6. Red tier: a checker that overlooks a lost commit would approve an unsafe engine.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S5 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A3 to A5, A8, B4, B5, B7, B8 and C6; DATABASE_SPEC.md 2 (T6), 4 and 10; docs/storage.md, sections on failures and crash points; docs/testing.md; crates/bench/src/gate2/job.rs, ours.rs and report.rs, and crates/bench/src/bin/under_test.rs (from M09-S1, final); crates/engine/tests/it_kill.rs and crash_recovery.rs; crates/engine/src/engine.rs and lib.rs.

Goal: Write the run `gate2-durability` and the two commands `under_test write` and `under_test check` behind it. T6 reads: "No acknowledged commit is ever lost".

Files:
  - Change crates/bench/src/gate2/workload.rs, crates/bench/src/gate2/durability.rs
  - Add crates/bench/tests/it_gate2_durability.rs

Build:
1. Tables: 1,000 parts (writer i32, n i64, part i32, count i32, body bytes), key writer, n, part; 1,001 latest (writer i32, n i64), key writer; 1,002 side with the columns of parts. Switches branches, safe_retries and audit are on. The first and third run also encrypt, with domain_column = writer on parts and one domain per writer.
2. A writer w commits n = 1, 2, 3 and so on, one at a time. Everything in it follows from hash(seed, w, n), so the checker needs no list. An ordinary commit puts 1 to 8 parts with bodies of 0 to 2,000 bytes (1 commit in 200 has a body of 100 KB), sets latest[w] = n, and deletes all parts of commit n - 10,000. It carries the idempotency key (seed, w, n) and an actor.
3. Every 1,000th n is a BulkWriter commit of 6,000 parts that also sets latest[w]; BulkWriter::tag gives it key and actor. Every 500th n first creates branch "w<w>-<n>" from main, writes 5 rows to side on it in one commit, and drops the writer's sixth oldest branch; then the ordinary commit n follows.
4. write <dir> --seed --writers (default 8) --seconds [--pace <commits per second>] [--key <master key source>]. Each writer is a thread. Only after commit() has returned Ok, print the line "ack <w> <n>" and flush it. On start read latest[w] and go on from there. First send commit latest[w] once more with the same key: the answer must have replayed = true, otherwise print "broken replay" and exit 1. A Conflict is broken too. SyncFailed, ReadOnly and DiskFull end the program with exit 3.
5. check <dir> --seed --acks <file or -> [--key <source>] [--log <file>] [--round N]. Take the highest acknowledged n per writer from complete lines; ignore a last line without its line end. Open the engine, which runs recovery. For each writer, L = latest[w]:
   - lost: L is below the highest acknowledged n, or a commit from L - 9,999 to L is missing.
   - broken: a commit in that range has fewer or more parts than its count says, a body or a count that differs from what the hash gives; a part above L or at L - 10,000 and below; a listed branch whose 5 rows are not all there or all absent; a branch with a name that no writer made; an error from any read; a refusal to open.
   Then scan both tables and compare the row counts with what the rules give, and compare changes_by_run for one commit.
   Append one line of JSON to --log: kind, round, acked, found, lost, broken, first detail, commit, time. Exit 0 when both are zero, 1 otherwise, 2 for wrong use. On a finding keep the folder and print its path.
6. durability.rs, part A, kills. 500 rounds per run in one folder: start write inside the 64 MB limit, with its output read by the parent; kill it with SIGKILL after 5 to 3,000 milliseconds (seeded); run check. In one round of ten kill the checker too, while it recovers, and check again. Metrics t6_kills, t6_lost, t6_broken. An OutOfMemory outcome is t1_out_of_memory = 1.
7. Part B, simulator. Suites are the names of all files crates/*/tests/crash_*.rs, except crash_planted. For each run `cargo xtask sim <suite> --seeds <scale> --start <S>`, with --scale default 50,000 and S = seconds since 1970 x 1,000 + 100,000,000 x run, so that no seed was used by CI or an earlier run. Run half as many suites at once as there are cores. A failing seed counts in t6_broken, its replay line goes into a note, and the other suites go on. t6_seeds is the smallest number of seeds any suite finished. A suite that ran nothing is an error.
8. After a stop part A goes on with the next round in the same folder, and part B with the next suite: one suite of one run is one part (contracts A8). After a finding, stop part A, keep folder and acknowledgements, finish part B, and write the record with the finding. Never start again on a clean folder to get a good result.

Tests to write:
- all in crates/bench/tests/it_gate2_durability.rs (integration): 20 kill rounds with 3 writers, bulk commits every 50th n and branches every 20th (constants that a test may lower) find nothing.
- the checker finds each planted fault, one at a time: an acknowledged n above the stored one, a deleted part, a changed body, a part of a later commit, a missing row of a branch, a bulk commit with one part gone, a flipped byte in a segment.
- an acknowledgement line without its line end is ignored; an empty list passes.
- a second start replays the last commit with replayed = true and the row count does not change.
- the list of suites holds log, manifest, segment, recovery, compaction, bulk and gc.

Check: `cargo xtask check bench`

Do not build: lost writes on a real disk and power cuts (M09-S8), new crash suites, any change to the engine. A real fault found here goes to the owner with its folder or seed; do not fix it in this slice.

Done when: every planted fault is found, 20 rounds of kills find none, and the run writes its record even after a finding.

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

## M09-S8 T6: lost writes on a real disk, and the power cut loop

- **Kind:** Build
- **Category:** Tests
- **Stage:** 3
- **Runs after:** M09-S5

### Files

- Change: `crates/bench/src/gate2/replay.rs`
- Change: `crates/bench/src/gate2/durability.rs`
- Add: `lab/durability/dm-log.sh`
- Add: `lab/durability/power-loop.sh`
- Add: `lab/durability/README.md`
- Add: `lab/durability/tests/run.sh`
- Add: `crates/bench/tests/it_gate2_replay.rs`

### How

1. Put a recording layer of the Linux kernel under a small file system, and run the writer on it.
2. Rebuild the disk as it could have looked at a thousand random moments, with unsynced writes missing, and check each one.
3. Make syncs fail for real, and see the engine stop instead of lying.
4. Write a loop that runs on a second computer, notes each acknowledged commit, cuts the power of the lab machine, waits, and checks. A machine that was shut down in order does not count as cut.

### Why

A killed process loses nothing that the kernel already holds, so kills alone cannot show a missing sync. The simulator models a disk, but it does not include ext4, the kernel or a real drive.

### Impact

The owner can test T6 on a real file system and with real power cuts. It unblocks M09-S6. Red tier: one script runs as root, so read it before you run it.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S8 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A3, A8 and C6; DATABASE_SPEC.md 2 (T6) and 10; docs/storage.md, sections on groups, failures and crash points; crates/bench/src/gate2/workload.rs, durability.rs, report.rs and crates/bench/src/bin/under_test.rs; lab/machine/README.md and lab/machine/tests/run.sh as patterns. Linux kernel documentation, admin-guide/device-mapper: log-writes, snapshot, dm-flakey (copy no code).

Goal: Test durability on a real file system that loses unsynced writes, with failing syncs, and with real power cuts recorded from another computer.

Files:
  - Change crates/bench/src/gate2/replay.rs, crates/bench/src/gate2/durability.rs
  - Add lab/durability/dm-log.sh, lab/durability/power-loop.sh, lab/durability/README.md, lab/durability/tests/run.sh
  - Add crates/bench/tests/it_gate2_replay.rs

Build:
1. dm-log.sh (bash, root, Linux; --dry-run prints each command) works only on sparse files it creates in <work_dir>/gate2-replay/, attached with losetup --direct-io=on. It refuses any path under /dev and never touches a real drive. A trap undoes mounts, targets and loop devices on every exit.
2. `record --minutes 5`: an 8 GB data file and a 48 GB log file, both sparse; a log-writes target over both; ext4 on the target, mounted, owned by the user in SUDO_USER; the mark "start". Run `under_test write` as that user, paced to 300 commits per second. The script reads its lines and every 200 milliseconds sends the target a mark "ack:<n of writer 0>:<n of writer 1>:..." with the highest numbers read so far. Then stop the writer, unmount and remove the target.
3. replay.rs, reader of the log device. Everything is little-endian. Sector 0: magic 0x6a736677736872 u64, version u64 (1), number of entries u64, sector size u32. Then entries, each in one sector: sector u64, count of sectors u64, flags u64 (1 flush, 2 FUA, 4 discard, 8 mark, 16 metadata), data length u64; a mark has its text behind these fields; the data sectors follow, none for a discard. Check every number against the file's length before use. The README tells the owner to compare a first real recording with this.
4. The kernel logs an ordinary write only when the next flush is done, ahead of that flush's entry. So a power cut before a flush may lose exactly the writes between its entry and the flush entry before it.
5. `under_test replay <log> <image> --seed --case N` builds one case: pick a flush entry k after "start" (rising, so the base image only moves forward) and apply everything up to k to the base. The tail is what follows k before the next flush entry. Its FUA writes are all kept. Each ordinary write is kept with a chance chosen per case (0, 0.5 or 0.9), and one kept write in ten is cut at a random 512-byte sector. Put the tail in a separate list, not into the base. Print the last mark before the next flush entry as acknowledgements: flush k was enough for all it names.
6. `replay --cases 1000`: for each case put a device-mapper snapshot over the base image, write the tail into the snapshot, mount it so that ext4 replays its journal, run `under_test check` with the acknowledgements of the case and --log <work_dir>/gate2-replay/cases.jsonl, unmount and drop the snapshot. Report a file system that cannot be mounted separately. Stop at the first lost or broken case and keep its files.
7. `fail-sync --cases 50`: a flakey target under ext4. While the writer runs, load the table with error_writes at a random moment. The writer must end with exit 3, and no "ack" may follow its first error. Load the good table, mount again, check. Lines go to the same file with kind "fail-sync".
8. power-loop.sh runs on another computer, also under macOS's bash 3.2: --host <ssh name>, --rounds 3, --cuts 20, --off-cmd and --on-cmd (or "manual", which asks for the plug to be pulled), --repo and --dir on the lab machine. Each round has a fresh data folder. Each cut: start `under_test write` over ssh and append its lines to a local file; after a random 10 to 90 seconds run --off-cmd while it writes; wait until ssh no longer answers, then 15 seconds more; --on-cmd; wait up to 20 minutes for ssh. No cut, and repeated: an uptime longer than the time since the cut, or an orderly shutdown, shown by a file that a user unit writes and syncs in its ExecStop. Three in a row stop the loop: --off-cmd is no hard power off. A new start goes on from cuts.jsonl. Send the acknowledgements to `under_test check` on the lab machine, with --log <work_dir>/gate2-power/cuts.jsonl. Stop at the first lost or broken result.
9. durability.rs: the runs gate2-replay and gate2-power turn these lines into one RunRecord: t6_replay_cases or t6_power_cuts, t6_lost and t6_broken per round. Refuse lines from another commit. Each of the three recordings is one full run.
10. README.md: what each part proves and what not (a drive without power loss protection may lie; a warm reset does not cut its power), the commands in order, clean-up, kernel modules.

Tests to write:
- it_gate2_replay.rs (integration, no root): a log file built by the test gives the right image for a chosen k; a tail write is lost, kept or cut as the seed says; a discard and a cut-off log are handled; a wrong magic or a count past the end is an error.
- lines of three rounds become one record with three runs; a line of another commit is refused.
- lab/durability/tests/run.sh with fake ssh, dmsetup and losetup: --dry-run changes nothing; a device path is refused; a cut without a restart or after an orderly shutdown does not count, three in a row stop the loop; a new start goes on with the next cut; a finding ends it.
- it_gate2_replay.rs runs that script and shellcheck, or prints that shellcheck is missing.

Check: `cargo xtask check bench`, then `shellcheck lab/durability/*.sh lab/durability/tests/run.sh`

Do not build: changes to the checker's rules, or a way to go on after a finding. Do not run the root script; M09-S9 tries it.

Done when: a hand-made log replays to the expected bytes, and both scripts pass their tests with fake commands.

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

## M09-S9 Script of window 2

- **Kind:** Build
- **Category:** Lab scripts
- **Stage:** 4
- **Runs after:** M09-S2, M09-S3, M09-S4, M09-S5, M09-S8

### Files

- Add: `lab/window/window-2.sh`
- Add: `lab/window/tests/window-2.sh`
- Change: `lab/window/README.md`

### How

1. List the steps of Gate 2 for the window kit of M02-S9: what may fail early comes first, the longest runs last.
2. Try the power switch in the first hour, before anything depends on it.
3. Write down what the owner has to see with other tools than ours while the runs go on.
4. Run the whole list small in the Linux VM, power cuts included.

### Why

This is the first window that takes days. A wrong path in step nine would be found on the second night, and every hour until then would be paid for.

### Impact

Gate 2 is one command and can be tried for nothing. It unblocks M09-S6. Amber tier: read the order of the steps and what counts as evidence.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S9 of docs/development-plan/M09-storage-gate.md.

Read first: docs/development-plan/00-contracts.md A5, A8, A12 and C6; DATABASE_SPEC.md 2 and 11; lab/window/ (all of it: kit.sh, server.sh and window-1.sh are the pattern); lab/durability/ (all of it); lab/machine/README.md; crates/bench/src/gate2/mod.rs, load.rs, pointread.rs, branches.rs, size.rs, durability.rs, replay.rs and report.rs; docs/decisions/M02-S9.md and M09-S8.md; slice M09-S6 in the plan file above, whose checklist this script serves.

Goal: Write the script of window 2, so that Gate 2 runs unattended from an empty server to the judge, and prove it small in the Linux VM.

Files:
  - Add lab/window/window-2.sh, lab/window/tests/window-2.sh
  - Change lab/window/README.md

Build:
1. window-2.sh holds a list of steps for kit.sh and nothing else. It changes no scale, run count, rate or setting of a run: each real command is the run's own default.
2. Steps, in this order: prepare, setup, check-machine, datasets, build and facts as in window 1; power-try; gate2-branches; replay, which is `dm-log.sh record --minutes 5` and `dm-log.sh replay --cases 1000`, three times one after the other, then `fail-sync --cases 50`, then the run gate2-replay; gate2-load; gate2-points; gate2-size; gate2-durability; power; gate2-power; judge and report. Free space is checked before gate2-load as `quiet.sh --need-gb 800` does.
3. The kernel modules for dm-log.sh are installed in setup, and their absence fails that step.
4. power-try, a `laptop` step: one cut with OFF_CMD and ON_CMD from --set while nothing runs. It checks what power-loop.sh checks, and notes how long the server takes to come back. An orderly shutdown fails the step with the sentence that this provider's switch is not a hard power off.
5. power, a `laptop` step under caffeinate: first copy every finished result off and compare it, then `lab/durability/power-loop.sh --rounds 3 --cuts 20`. During it the server's unit starts no other step after a boot. Stopping it on the owner's computer and giving `start` again goes on with the next cut.
6. Evidence, each with its command, written while the run goes on: during both windows of gate2-points 60 seconds of `iostat -x 1`, `cat /proc/swaps`, and memory.max and memory.peak of the scope; after gate2-size `du -sb` of our folder and of RocksDB's; the number of files in seg before and after 100 branches are made in a small copy; the drive's model and its own queue depth 1 p99 from check-machine beside the p99 of t2_read.
7. A step that ends with a finding: copy its log, its seed or replay line, and its folder when that is under 20 GB. A larger folder stays, and `watch` says that the server may not be deleted until the owner has looked.
8. rehearse: small commands with --rehearsal: --scale 200000 for load and points, 20000 for branches, 10 for size, 200 for durability, record --minutes 1, replay --cases 50, fail-sync --cases 5, and 2 cuts with `limactl stop --force` as the switch. The judge must answer that the result does not count.
9. README.md: the steps, the estimated hours of each and which are measured in the rehearsal, OFF_CMD and ON_CMD for a provider with an API and for `ipmitool ... chassis power off`, and that a restart or reset is never enough.

Tests to write:
- tests/window-2.sh with the fake commands of M02-S9: the order above; a stop in each step goes on there; every real command is free of --scale, --runs and --rehearsal; power starts only after all other results are copied; an orderly shutdown in power-try stops the window; a finding of 30 GB never gives SAFE TO DELETE.

Check: `cargo xtask check bench`, then `shellcheck lab/window/*.sh lab/window/tests/*.sh`, then `lab/window/window-2.sh rehearse`

Do not build: a change to a run, to the judge, to kit.sh or server.sh. If the kit lacks something, stop and report it. Do not run the gate.

Done when: the rehearsal goes from start to the judge with one stop in the middle, and no finished step ran twice.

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

## M09-S6 Run Gate 2 and cut the power

- **Kind:** Gate
- **Category:** Gate 2
- **Stage:** 5
- **Runs after:** M09-S9

### Files

- Change: `lab/rivals/low-memory.md`
- Add: `docs/decisions/M09-S6.md`
- Add: `lab/results/gate2-points/`
- Add: `lab/results/gate2-branches/`
- Add: `lab/results/gate2-size/`
- Add: `lab/results/gate2-durability/`
- Add: `lab/results/gate2-replay/`
- Add: `lab/results/gate2-power/`

### How

1. Tick every box under "Ready to rent". Read the limits and the choices behind them before any number exists.
2. Rent the server and start `lab/window/window-2.sh`. It runs the branches, the load, the reads, the sizes and the crash campaign, three full runs each.
3. It then cuts the power of the machine at least 50 times while it writes, with your own computer keeping the list of acknowledged commits.
4. Check a few results without our own tools.
5. Delete the server when the script says so. Decide: go on, fix and run again, or change the design.

### Why

SQL, servers and backups all stand on this engine. This is the last cheap moment to find out that it is slow, large or loses data. A power cut is the one test that no program can fake.

### Impact

M10 may start, or the work stops here with a written reason. Red tier: this decision says that the engine is safe to build on.

### Ready to rent

- [ ] All slices of M07, M08 and M09 up to M09-S9 are merged, CI is green, and you did the milestone checks of M05 to M08.
- [ ] `lab/window/window-2.sh rehearse` passed on the commit you will run, power cuts of the VM included. Stop it once and start it again: no finished step runs twice.
- [ ] The workflow `lab-setup` is green on that commit.
- [ ] The planted faults were caught: the first five items of the milestone check below. If one was missed, rent nothing. A gate that cannot see a lost commit is worth nothing, however long it runs.
- [ ] You compared the limits in `crates/bench/src/gate2/report.rs` with spec section 2, word by word, and read the choices in `docs/decisions/M09-S1.md` to `M09-S5.md` and `M09-S8.md`, above all these: T2 is judged at 1,000 reads per second and in every single run; "open at once" for branches; embeddings are shown and not judged under T5. If you disagree with one, change it now. After the first number it is too late.
- [ ] You read `lab/rivals/low-memory.md`, above all "Where this may be unfair to the rival", and `lab/durability/README.md` and `dm-log.sh`, which runs as root. Sign the rivals or send them back.
- [ ] The commit is written down and frozen. `git status` is clean. You merge nothing into `main` until the window is closed.
- [ ] The provider can cut the power through its API or a management port, and turn it on again. Off and on, never `reset`: a reset leaves the drive powered, so it can still save its cache. On 24 December 2026 Vultr called its stop a "hard power off", and Latitude said that it tries an orderly shutdown first. The script finds out in the first hour.
- [ ] Price, stock, spending limit and the way to stop paying are looked up today. Expect 52 hours, at most 95. Your own computer must stay awake and online for the last part, about 8 hours of power cuts.

### Owner checklist

- [ ] Rent the server as in M02-S1, and read the name of the empty drive twice. Then `lab/window/window-2.sh start --host <host> --commit <commit> --lab-drive <drive> --hours 95 --set OFF_CMD='<command>' --set ON_CMD='<command>'`, and `lab/window/window-2.sh watch`.
- [ ] After the first hour read `lab/window/state/2/evidence/machine.md` and the result of `power-try`. An orderly shutdown, or a drive p99 above 400 microseconds: delete the server and rent another kind.
- [ ] `gate2-load` takes the longest before the crash campaign. A good result names at least 100 GB on disk and at least three levels.
- [ ] While `gate2-points` reads, look once yourself: `ssh <host> iostat -x 1` must show thousands of small reads per second on the lab drive, and `cat /proc/swaps` must be empty. No reads on the drive would mean that a cache answers. The script keeps a sample of both.
- [ ] If a step stops with a finding, stop here. The script keeps the folder. Do not start the run again, and do not delete the server before the evidence is with you.
- [ ] Keep your computer awake during the power cuts. Good result: 60 cuts that count, each with 0 lost and 0 broken. Write down the drive's model and whether it has power loss protection. A drive without it is the harder and better test.
- [ ] If a drive loses an acknowledged commit, find out whether the drive lied before you blame or excuse the engine: repeat the round on a drive with power loss protection, and run a known tool such as `diskchecker.pl` on the first drive. Write down both results. The judge accepts another machine for these cuts only, and names it.
- [ ] `cargo run -p bench -- report <files>` for all of them, on your own computer. Read "Where we lose" first. Then `cargo run -p bench -- judge gate2 <files>`. Exit code 0 means every condition passed. Exit code 3 means that one failed or that something blocks the result.
- [ ] Check by hand in `lab/window/state/2/evidence/`: `du -sb` of our data folder and of RocksDB's against the numbers in the result; the number of segment files before and after branches were made; the p99 of point reads against the drive's own p99, measured on this server in the first hour. A point read far below the drive's own number is a mistake in the measurement, not a success.
- [ ] When the script prints `SAFE TO DELETE` and nothing above needs the machine any more, delete the server, check on the provider's page that billing has ended, and run `lab/window/window-2.sh close`.
- [ ] Decide. **Go:** every condition passed. **Fix and run again:** you know why one failed. Write new slices for M05 to M08, then repeat every run on the new commit, in a new window. **Change:** a target cannot be reached with this design. Write what you would give up, and change the spec with its own date before anything is built. A lost acknowledged commit is never a "go", however rare.
- [ ] Add the result files, which the script copied to `lab/results/`, to this slice's branch, unchanged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S6 of docs/development-plan/M09-storage-gate.md.

Read first: DATABASE_SPEC.md 2, 9 (Milestone 2 gate) and 11; docs/development-plan/00-contracts.md A8, A10, B25 and C6; crates/bench/src/gate2/report.rs; docs/decisions/M09-S1.md, M09-S2.md, M09-S3.md, M09-S4.md, M09-S5.md and M09-S8.md; lab/rivals/low-memory.md; every result file named below.

Results from the owner (fill in before pasting):
- Commit of all runs: ____
- Limits and choices read before the first run (yes or no), and any that you changed: ____
- lab/rivals/low-memory.md: RocksDB signed (yes or no), SQLite signed (yes or no), reasons if no: ____
- Result files of gate2-points: ____
- Result files of gate2-branches: ____
- Result files of gate2-size: ____
- Result files of gate2-durability: ____
- Result files of gate2-replay: ____
- Result files of gate2-power: ____
- Runs that were stopped, repeated or thrown away, and why: ____
- Power cuts: how the power was cut, on which machine and drive model, power loss protection (yes, no or unknown): ____
- Power cuts that counted, cuts repeated because of an orderly shutdown, and the number of lost and broken commits: ____
- Every step of window 2 finished, `SAFE TO DELETE` printed, server deleted, hours paid: ____
- Exit code of `bench judge gate2`: ____
- Checks done by hand and their outcome: ____
- Decision (go, fix and run again, or change the design): ____
- Reason for the decision in your own words: ____
- Decided by (GitHub login) and date: ____

Goal: Record what was run, what the judge said and what the owner decided. The results document and every correction of later files belong to M09-S7.

If a blank is empty, stop and ask for it. Never fill one in, never start a run, and never round, correct or leave out a number.

Files:
  - Change lab/rivals/low-memory.md
  - Add docs/decisions/M09-S6.md
  - Add lab/results/gate2-points/, lab/results/gate2-branches/, lab/results/gate2-size/
  - Add lab/results/gate2-durability/, lab/results/gate2-replay/, lab/results/gate2-power/

Write:
1. Check that each named file is in its folder and that git shows it as added and not changed afterwards. Run `cargo run -p bench -- judge gate2 <files>`. If its exit code differs from the blank, or a file is missing, or files come from different commits, stop and report it.
2. lab/rivals/low-memory.md: change only the status line, to "Status: signed by <login> on <date>" or "Status: not signed", with the owner's reason.
3. docs/decisions/M09-S6.md, in the format of contracts A10. First paragraph: whether Gate 2 passed, how many conditions passed and failed, and the decision. If the judge lists blocked reasons, say there that the result does not count, and why. If the power was cut on another machine than the lab machine, name it here.
4. A table with one row per condition of the judge: target, the spec's own words, measured, limit, passed or failed. Quote the targets exactly: T1 "Everything below runs in 64 MB"; T2 "p99 point read under 1 ms"; T3 "10,000 live branches"; T5 "Smaller on disk than RocksDB with zstd"; T6 "No acknowledged commit is ever lost".
5. A section "Runs": every run with its file, start time, number of runs, and every run that was stopped, repeated or thrown away with the owner's reason. A thrown-away run without a reason is a question to the owner.
6. A section "Power": how the cuts were made, the drive, its protection, how many counted, and what they do not prove.
7. A section "Decision": the owner's words, unchanged. With anything but a go add "Next": no slice of M10 may start; which slices have to be written or repeated; and that every run is repeated on the new commit, not only the failed one. If a commit was lost, put that sentence first in the document.
8. A failed condition is called failed. Do not write "close", "nearly" or "in practice".

Check: `cargo run -p bench -- judge gate2 <files>` gives the exit code named in the blank (documents only otherwise)

Do not build: docs/milestone-2-results.md, changes to the plan, the spec or a switch (all M09-S7), a fix, a new measurement.

Done when: a reader can tell from the first paragraph what passed and what failed, and every number leads back to a file in lab/results/.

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

## M09-S7 Write the results and correct the later prompts

- **Kind:** Build
- **Category:** Results and corrections
- **Stage:** 6
- **Runs after:** M09-S6

### Files

- Add: `docs/milestone-2-results.md`
- Add: `docs/public-repository-checklist.md`
- Change: `DATABASE_SPEC.md`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/engine/tests/it_defaults.rs`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/M10-sql-core.md`
- Change: `docs/development-plan/M11-planner-joins-indexes.md`
- Change: `docs/development-plan/M12-transactions-server.md`
- Change: `docs/development-plan/M13-system-tables-orms.md`
- Change: `docs/development-plan/M14-backup-restore.md`
- Change: `docs/development-plan/M15-row-security-merge.md`
- Change: `docs/development-plan/M16-operations.md`
- Change: `docs/development-plan/M17-sql-gate.md`

### How

1. Write the results in plain words, the failures and losses as clearly as the wins.
2. Compare what was built and measured with the names and numbers in the later prompts, and correct the ones that are wrong.
3. After a go, turn the four finished features on by default, and show that a database that does not use them pays nothing for it.
4. Write the list of things to do before the repository becomes public.

### Why

The later prompts were written before the engine existed. If they keep a wrong name or an old number, each following session starts by guessing.

### Impact

Phase 3 starts from true statements, and the four storage features are part of the product. It unblocks M10. Red tier: it changes the contracts, and defaults that every user gets.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M09-S7 of docs/development-plan/M09-storage-gate.md.

Read first: docs/decisions/M09-S6.md (the decision; if it is not a go, only steps 1 and 2 apply); DATABASE_SPEC.md 2, 3, 4, 5, 9, 11 and 13; docs/development-plan/00-contracts.md, all of it; docs/decisions/ for M05 to M09; docs/milestone-1-results.md as a pattern; the result files in lab/results/ that M09-S6 names; crates/base/src/settings/experimental.rs; the public items of crates/engine/src/lib.rs.

Goal: Publish the result of Gate 2 inside the repository, correct what later sessions will read, and carry out the owner's decision on the switches.

Files:
  - Add docs/milestone-2-results.md, docs/public-repository-checklist.md
  - Change DATABASE_SPEC.md, crates/base/src/settings/experimental.rs
  - Add crates/engine/tests/it_defaults.rs
  - Change docs/development-plan/00-contracts.md, docs/development-plan/M10-sql-core.md, docs/development-plan/M11-planner-joins-indexes.md, docs/development-plan/M12-transactions-server.md, docs/development-plan/M13-system-tables-orms.md
  - Change docs/development-plan/M14-backup-restore.md, docs/development-plan/M15-row-security-merge.md, docs/development-plan/M16-operations.md, docs/development-plan/M17-sql-gate.md

Build:
1. docs/milestone-2-results.md, every number copied from `cargo run -p bench -- report <files>` or from a result file, with the file's name beside it. In this order: (a) one paragraph: passed or failed, how many conditions, the decision; (b) T1, T2, T3, T5 and T6 quoted exactly with their test conditions from the spec, then measured, limit, passed or failed; (c) "Where we lose": every metric in which RocksDB, SQLite or another rival is better, whether or not a target covers it; (d) point reads: quiet, during compaction, missing keys, the higher rates and where the engine could not keep up, the share of reads in two rounds; (e) branches: creation on the small and the large table, reads by depth, churn; (f) sizes per dataset, with branches and encryption apart, and the cost for small tenants, which spec 6.6 asks to document; (g) durability: seeds, kills, replay cases, failed syncs, power cuts, and what they do not prove; (h) machine, commit, versions, settings, seeds; (i) the commands to repeat it. A failed condition is called failed.
2. With a decision other than go: write the same document, add "What happens next" from docs/decisions/M09-S6.md, and stop here. Change no switch, no contract and no prompt.
3. Contracts and prompts. Compare the code of M05 to M08 with contracts B2 to B8 and with every prompt of M10 to M17: names of types, functions, settings, files, metrics and error codes; numbers that Gate 2 settled; promises that turned out different. Correct a line only when the code or a signed document proves it wrong. In docs/decisions/M09-S7.md list each change as file, slice, old line, new line, proof. Never change a target, a gate, a slice's scope, stage or kind, or a reserved id; list such a wish for the owner. Later phases (M18 and up) are corrected by M17-S7; list what you noticed for them.
4. Run `python3 docs/development-plan/tools/check_plan.py` after the edits. It must report no error that was not there before.
5. DATABASE_SPEC.md: change the "Current milestone" line to "3 (SQL)", and in section 13 only the row "Concurrent writers", if the owner's decision settles it. Nothing else.
6. experimental.rs: the defaults of branches, encryption, safe_retries and audit become true. Only the defaults change. Spec rule 4.1 says "Unused features cost nothing", so prove it: run `cargo xtask bench engine_get` and `cargo xtask bench engine_commit` with --save before, make the change, run them again and report all numbers. If one is slower by more than its own noise, stop and report it.
7. docs/public-repository-checklist.md, a list of open boxes for the owner, none ticked by you: search the whole history for secrets with a scanner the owner installs, and what to do when one is found (revoke first, then clean); no dataset file, private address or account name in any commit; no self-hosted runner is registered and no rented server is left; workflow permissions for pull requests from forks; LICENSE.md in place and confirmed by the lawyer; third-party licence notices; a security policy with a contact that the owner chooses; no outside contribution without a signed agreement (spec 8.1); the words "source-available", never "open source"; results documents that match the public code. Do not write licence, policy or agreement text. The owner decides when the repository becomes public.

Tests to write:
- it_defaults.rs (integration): a new database with default settings creates a branch, a commit with an idempotency key and one with an actor. A second one, created with encryption.enabled = true and a master key, also creates a domain. create_domain in the first is InvalidArgument.
- a database that used none of them opens with all four switched off, and holds no row in the engine tables 10 to 19.
- a database that used one of them refuses to open with that switch off, and names it.
- unit in experimental.rs: exactly these four defaults are true.

Check: `cargo xtask check base engine`, then `python3 docs/development-plan/tools/check_plan.py`

Do not build: a new measurement or gate run, fixes in the engine, changes to M18 and later, anything that makes the repository public.

Done when: the results say plainly what passed and failed, every corrected line has its proof in the decision file, and with a go the four features work without a setting.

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

The owner does these by hand. The first five belong to "Ready to rent" of M09-S6: do them before a server is rented, on your own computer and in the Linux VM, with result files of the rehearsal. Do the rest after every slice has merged.

- **Judge an altered result:** copy one file of `gate2-points`, set the three values of `t2_read` in `runs` to 900,000, 900,000 and 1,000,001 nanoseconds, and run `cargo run -p bench -- judge gate2` with the copy in place of the original. Expect exit code 3 and T2 named as failed, although the median is still good. Delete the copy.
- **Leave something out:** run the judge without the files of `gate2-power`. Expect the answer that the result does not count, with the missing run named.
- **Hide a lost commit from the checker:** in the VM run `under_test write /lab/work/x --seed 7 --seconds 10 > acks.txt` (the program is in `target/under-test/release/`), then add a line such as `ack 0 99999999` to `acks.txt` and run `under_test check /lab/work/x --seed 7 --acks acks.txt`. Expect exit code 1 and one lost commit. Without the added line expect exit code 0.
- **Break durability on purpose:** on a scratch branch remove the `sync_data` call for the group in `crates/engine/src/log/writer.rs`, record once in the VM with `dm-log.sh record --minutes 1` and replay 200 cases. The replay must find a lost commit. If it does not, the test on the real disk is too weak and T6 is not shown. Throw the branch away.
- **Step outside the limit:** start `under_test job` by hand with one of the kept job files, without `run-in-64m.sh`. Expect a refusal that names the missing limit.
- **Read the results aloud:** the first paragraph of `docs/milestone-2-results.md` must say what passed and what failed without a softening word. Follow three numbers from it back to the files.
- **Look at the defaults:** make a new database with default settings, create a branch in it, then set `experimental.branches = false` in its `config.toml` and open it again. Expect a refusal that names the switch.
- **Plan still sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`.
