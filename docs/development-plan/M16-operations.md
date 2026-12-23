# M16 · Operations

**Goal:** Give the person who runs the database what an ordinary day and a bad day need: views and metrics that show what it is doing, a log of slow queries, a checker that finds damage, a tool that saves what is left, safe upgrades, clear behaviour when something runs out, and packages to install.<br>
**Phase:** 3, SQL<br>
**Depends on:** M12<br>
**Spec:** sections 4, 6.1, 8, 8.2 and 10; contracts B4, B5, B12, B15, B25 (point 7) and C1<br>
**Switches:** none<br>
**Reserved ids:** manifest edits 108 to 111 (108 and 109 used), log record types 104 to 107 (none used), engine tables 70 to 79 (none used), error codes 1600 to 1699 (1600 to 1604 used)<br>
**Goes live when:** Gate 3 is approved, together with the server. Packages are built for the owner only; nothing is published before the owner decides it.

M16 runs beside M13, M14 and M15. It waits only for M13-S1, whose registry of virtual tables its views use. Its scaffold touches hot files that their scaffolds touch too. Keep both sides' lines when you merge.

This file has one slice more than its brief: saving rows from a damaged folder is M16-S9, because the checker fills M16-S4 alone. M16-S9 is listed before M16-S8 because it runs first.

Before M16-S7, install its tools once in the Linux machine from M01-S1: `limactl shell dev bash -lc 'sudo apt-get install -y musl-tools podman && rustup target add aarch64-unknown-linux-musl'`.

Four words used below. A **level** is one number for a whole data folder that says which version of each file format may be written there. The **reserve** is a small file that is given up when the disk is full, so that the database can still finish its own work. A **finding** is one place the checker calls damaged. A **runbook** is a page in `docs/runbooks/` that a tired person can follow at night.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M16-S1 | Scaffold: operations modules, levels and hooks | Build | 1 | M13-S1 |
| M16-S2 | sys views, metrics and the slow query log | Build | 2 | M16-S1, M13-S2 |
| M16-S3 | Health endpoint, log files, live settings | Build | 2 | M16-S1 |
| M16-S4 | Integrity checker | Build | 2 | M16-S1 |
| M16-S5 | Upgrades | Build | 2 | M16-S1 |
| M16-S6 | Running out of things | Build | 2 | M16-S1 |
| M16-S7 | Packages | Build | 2 | M16-S1 |
| M16-S9 | Salvage: save what is left | Build | 3 | M16-S4 |
| M16-S8 | Operate it for a day | Owner | 4 | M16-S2, M16-S3, M16-S5, M16-S6, M16-S7, M16-S9 |

## M16-S1 Scaffold: operations modules, levels and hooks

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** M13-S1

### Files

- Change: `docs/storage.md`
- Add: `docs/runbooks/README.md`
- Add: `packaging/README.md`
- Add: `.github/workflows/package.yml`
- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Add: `fuzz/fuzz_targets/http_head.rs`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Add: `crates/base/src/settings/logging.rs`
- Add: `crates/base/src/settings/health.rs`
- Add: `crates/base/src/settings/disk.rs`
- Add: `crates/base/src/settings/check.rs`
- Add: `crates/base/src/settings/live.rs`
- Change: `crates/env/Cargo.toml`
- Change: `crates/env/src/lib.rs`
- Change: `crates/env/src/real/mod.rs`
- Add: `crates/env/src/nowrite.rs`
- Add: `crates/env/src/real/process.rs`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/fileheader.rs`
- Change: `crates/engine/src/folder.rs`
- Change: `crates/engine/src/cache.rs`
- Change: `crates/engine/src/manifest/edit.rs`
- Change: `crates/engine/src/manifest/store.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/idempotency.rs`
- Change: `crates/engine/src/compaction/limiter.rs`
- Change: `crates/engine/src/compaction/task.rs`
- Change: `crates/engine/src/branch/gc.rs`
- Change: `crates/engine/src/branch/reach.rs`
- Change: `crates/engine/src/crypt/domain.rs`
- Add: `crates/engine/src/live.rs`
- Add: `crates/engine/src/health.rs`
- Add: `crates/engine/src/reserve.rs`
- Add: `crates/engine/src/pressure.rs`
- Add: `crates/engine/src/upgrade.rs`
- Add: `crates/engine/src/salvage.rs`
- Add: `crates/engine/src/checker/mod.rs`
- Add: `crates/engine/src/checker/report.rs`
- Add: `crates/engine/src/checker/files.rs`
- Add: `crates/engine/src/checker/segments.rs`
- Add: `crates/engine/src/checker/tables.rs`
- Add: `crates/engine/tests/it_open_read_only.rs`
- Add: `crates/engine/tests/golden_level_edits.rs`
- Add: `crates/engine/golden/v1/level-edits.bin`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/sqlstate.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/session/mod.rs`
- Change: `crates/sql/src/session/portal.rs`
- Change: `crates/sql/src/txn/statement.rs`
- Change: `crates/sql/src/txn/deadlock.rs`
- Change: `crates/sql/src/index/maintain.rs`
- Change: `crates/sql/src/syscat/defs.rs`
- Add: `crates/sql/src/session/activity.rs`
- Add: `crates/sql/src/sysviews/mod.rs`
- Add: `crates/sql/src/sysviews/metrics.rs`
- Add: `crates/sql/src/sysviews/sessions.rs`
- Add: `crates/sql/src/sysviews/branches.rs`
- Add: `crates/sql/src/sysviews/compaction.rs`
- Add: `crates/sql/src/sysviews/settings.rs`
- Add: `crates/sql/src/sysviews/slowlog.rs`
- Add: `crates/sql/src/reload.rs`
- Add: `crates/sql/src/checker.rs`
- Add: `crates/sql/src/checkfn.rs`
- Add: `crates/sql/src/salvage.rs`
- Add: `crates/sql/tests/it_activity.rs`
- Change: `crates/server/src/lib.rs`
- Change: `crates/server/src/listen.rs`
- Change: `crates/server/src/pgservice.rs`
- Change: `crates/server/src/fuzz.rs`
- Change: `crates/server/tests/fuzz_quick.rs`
- Add: `crates/server/src/health.rs`
- Add: `crates/server/src/metrics_http.rs`
- Change: `crates/cli/Cargo.toml`
- Change: `crates/cli/src/main.rs`
- Change: `crates/cli/src/serve.rs`
- Add: `crates/cli/src/check.rs`
- Add: `crates/cli/src/upgrade.rs`
- Add: `crates/cli/src/salvage.rs`
- Add: `crates/cli/src/report.rs`

### How

1. Write down two small additions to the data folder: its level, and the reserve file.
2. Finish a way to open a folder that cannot write a single byte, because the checker, the upgrade and the salvage all need it.
3. Let running parts read a few settings from one shared place, so that these can change without a restart.
4. Keep a list of sessions and what each one is doing.
5. Add every other module as a stub that names its slice.

### Why

Six slices build next at the same time in five crates. They share the engine's opening, the session code and the program's commands, so these must be settled once.

### Impact

M16-S2 to M16-S7 can start together, and existing data folders keep their bytes. Red tier: new bytes in the manifest, one new file, and changes in the commit path. Read the two new sections of `docs/storage.md` before you merge; your merge is the signature.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S1 of docs/development-plan/M16-operations.md.

Read first: docs/development-plan/00-contracts.md A2 to A7, A9, B0, B4 to B12, B15, B21 and C2; docs/storage.md (signed); crates/engine/src/engine.rs, state.rs, recover.rs, manifest/, compaction/, crypt/domain.rs; crates/sql/src/syscat/defs.rs, session/, txn/, branchfn.rs, index/maintain.rs; crates/server/src/listen.rs, pgservice.rs; crates/cli/src/.

Goal: Add every module of M16 with final signatures and finish what six parallel slices share. The database behaves as before.

Files:
  - Change docs/storage.md, Cargo.toml, Cargo.lock, fuzz/Cargo.toml
  - Add docs/runbooks/README.md, packaging/README.md, .github/workflows/package.yml, fuzz/fuzz_targets/http_head.rs
  - Change crates/base/src/error.rs, crates/base/src/settings/mod.rs
  - Add crates/base/src/settings/logging.rs, crates/base/src/settings/health.rs, crates/base/src/settings/disk.rs, crates/base/src/settings/check.rs, crates/base/src/settings/live.rs
  - Change crates/env/Cargo.toml, crates/env/src/lib.rs, crates/env/src/real/mod.rs
  - Add crates/env/src/nowrite.rs, crates/env/src/real/process.rs
  - Change crates/engine/src/lib.rs, crates/engine/src/engine.rs, crates/engine/src/state.rs, crates/engine/src/recover.rs, crates/engine/src/fileheader.rs, crates/engine/src/folder.rs, crates/engine/src/cache.rs, crates/engine/src/manifest/edit.rs, crates/engine/src/manifest/store.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/idempotency.rs, crates/engine/src/compaction/limiter.rs, crates/engine/src/compaction/task.rs, crates/engine/src/branch/gc.rs, crates/engine/src/branch/reach.rs, crates/engine/src/crypt/domain.rs
  - Add crates/engine/src/live.rs, crates/engine/src/health.rs, crates/engine/src/reserve.rs, crates/engine/src/pressure.rs, crates/engine/src/upgrade.rs, crates/engine/src/salvage.rs, crates/engine/src/checker/mod.rs, crates/engine/src/checker/report.rs, crates/engine/src/checker/files.rs, crates/engine/src/checker/segments.rs, crates/engine/src/checker/tables.rs
  - Add crates/engine/tests/it_open_read_only.rs, crates/engine/tests/golden_level_edits.rs, crates/engine/golden/v1/level-edits.bin
  - Change crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/sqlstate.rs, crates/sql/src/bind/select.rs, crates/sql/src/session/mod.rs, crates/sql/src/session/portal.rs, crates/sql/src/txn/statement.rs, crates/sql/src/txn/deadlock.rs, crates/sql/src/index/maintain.rs, crates/sql/src/syscat/defs.rs
  - Add crates/sql/src/session/activity.rs, crates/sql/src/sysviews/mod.rs, crates/sql/src/sysviews/metrics.rs, crates/sql/src/sysviews/sessions.rs, crates/sql/src/sysviews/branches.rs, crates/sql/src/sysviews/compaction.rs, crates/sql/src/sysviews/settings.rs, crates/sql/src/sysviews/slowlog.rs
  - Add crates/sql/src/reload.rs, crates/sql/src/checker.rs, crates/sql/src/checkfn.rs, crates/sql/src/salvage.rs, crates/sql/tests/it_activity.rs
  - Change crates/server/src/lib.rs, crates/server/src/listen.rs, crates/server/src/pgservice.rs, crates/server/src/fuzz.rs, crates/server/tests/fuzz_quick.rs
  - Add crates/server/src/health.rs, crates/server/src/metrics_http.rs
  - Change crates/cli/Cargo.toml, crates/cli/src/main.rs, crates/cli/src/serve.rs
  - Add crates/cli/src/check.rs, crates/cli/src/upgrade.rs, crates/cli/src/salvage.rs, crates/cli/src/report.rs

Build:
1. docs/storage.md, section "Format level". One number per folder fixes the version of each structure that may be written there. Level 1 is today's version of all. Manifest edits, version 1: 108 level { level u16, from u16, at i64 }; 109 upgrade started { to u16, at i64 }. No edit 108 means level 1, so existing folders keep their bytes. Snapshot groups and log notes (B4) carry both. State gains level and upgrading. A level never falls; 109 needs a higher `to`; 108 clears upgrading; anything else is InvalidArgument.
2. Section "Reserve file": `reserve` in the root: a header page with magic part "RSV", then random bytes without meaning. Recovery leaves it alone.
3. upgrade.rs: LevelDef { level, since, log, segment, manifest, current, keyring, block, catalog, what, steps }, StepDef { name, run }, LEVELS (one entry), NEWEST. Engine::open refuses a level above NEWEST (VersionTooNew "format level") and an unfinished upgrade (ReadOnly "an upgrade is not finished"). open_for_upgrade skips the second test.
4. Codes: those two 1600 and 1601, ReadOnly "the file system is read-only" 1602, Io "too many open files" 1603, Conflict "a check is running" 1604. Error::io maps EROFS to 1602, EMFILE and ENFILE to 1603; sqlstate.rs gives 1603 the state 53000.
5. Settings (default; range). logging: level (info), format (text or json), file (empty: standard error), file_bytes (64 MB; 1 MB to 10 GB), keep_files (5; 1 to 100), slow_query_millis (1,000; 0 is off), slow_query_keep (200; to 10,000), statement_text (masked or full). health: port (0 is off), listen (127.0.0.1), allow_remote (false). disk.reserve_bytes (16 MB; 0 to 1 GB). check.bytes_per_second (50 MB; 0 is no limit). live.rs: applies(key) -> Live, Session or Restart.
6. engine/live.rs, complete: LiveSettings, atomics read at each use: log.min_free_bytes, cache.max_bytes, compaction.paused, min_bytes_per_sec, max_bytes_per_sec, read_target_micros, branch.clean_up_millis, branch.rewrite_dead_percent, retries.keep_hours, check.bytes_per_second. set(&Settings); a smaller cache shrinks at once. Replace the fixed copies in the listed files.
7. Reading without writing, complete. nowrite.rs: read_only(&Env) -> Env: each Disk call that changes something is ReadOnly "opened for reading only"; lock works, and is skipped on a read-only disk. Manifest::read(env) -> (State, ManifestNotes { file, groups, torn_at, damaged_at }): the state before damage; it never writes. Engine::open_read_only(env, settings, keys) wraps env itself and makes the path of log.open_damaged_read_only general: replay into memory, no task, no commit; a started key destruction counts as done.
8. health.rs: Health { writes: Open | DiskLow | Stopped, reasons: Vec<Reason { kind, since_micros, text, needs_restart }> }, kinds DiskLow, SyncFailed, LogDamaged, FilesReadOnly, OpenFiles, MemoryOver, ClockBehind, CompactionBehind, OldSnapshot, DamagedSegment. Engine::health() knows the first three today. process.rs: facts() -> ProcessFacts { resident_bytes, open_files, open_files_limit, memory_limit }, all None yet; prepare(&Settings), called first in serve.rs, does nothing yet. reserve::wrap returns env unchanged and pressure::start no task; Engine::open uses both.
9. checker/report.rs, complete: Problem { kind, file, offset, table, branch, text }, CheckReport (keeps 1,000, counts all; notes; skipped parts). cli/report.rs, complete: `name: value` lines, or one JSON object with --json (own writer). Exit codes 0 good, 1 bad, 2 wrong use, 3 cannot be used now.
10. activity.rs, complete: a slot per Session in Database: pid, role, database, branch, application, client, started, transaction, snapshot seq, state, wait, statement as Arc<str>. A statement about a role is stored as <hidden>. Hooks in session/mod.rs, portal.rs and statement.rs; pgservice.rs gives pid, client and application. Each statement ends with slowlog::note(&StatementFacts { run, lock and client micros, rows returned and read, spill and peak bytes, reruns, sqlstate }, plan, counters), a no-op yet. deadlock.rs: blockers(owner).
11. sysviews/mod.rs registers one list per file in schema sys, oids 15,000 to 15,099; the lists are empty. Functions settings_reload, pg_reload_conf, check_start, check_status, check_problems, check_cancel, wired like the branch functions. maintain.rs: entry_of(index, relation, row, cx), the code entries() uses. Database::set_loader(Fn() -> Result<Settings>), given by serve.rs.
12. listen.rs starts health::serve when health.port is not 0. main.rs: check, upgrade, salvage; --version prints version, BUILD_COMMIT if set at build time, target and NEWEST. package.yml, started by hand only, runs packaging/build.sh and smoke.sh (M16-S7) on Linux x86_64, Linux aarch64 and macOS, actions pinned by SHA. runbooks/README.md lists slow-queries, monitoring, damage, upgrade, running-out, install and restore.

Tests to write:
- it_open_read_only.rs (Sim): unflushed rows, torn tail, bulk commit, started destruction: same rows as Engine::open, and trace() shows no write.
- golden_level_edits.rs (golden). unit: the State rules; a folder opened and closed holds no edit 108; a level above NEWEST; each live value takes effect; JSON escaping; oids are free.
- it_activity.rs: 1,000 sessions leave no slot; a waiting session names its blocker; entry_of equals the index's rows.

Check: `cargo xtask check base env engine sql server cli --sim recovery --fuzz http_head,manifest_file`

Hot path: `cargo xtask bench engine_commit` and `sql_point`, before and after.

Do not build: any stub's body.

Done when: the check passes, and M16-S2 to M16-S7 need no change to a mod.rs, lib.rs or Cargo.toml.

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

## M16-S2 sys views, metrics and the slow query log

- **Kind:** Build
- **Category:** Observability
- **Stage:** 2
- **Runs after:** M16-S1, M13-S2

### Files

- Change: `crates/sql/src/sysviews/metrics.rs`
- Change: `crates/sql/src/sysviews/sessions.rs`
- Change: `crates/sql/src/sysviews/branches.rs`
- Change: `crates/sql/src/sysviews/compaction.rs`
- Change: `crates/sql/src/sysviews/slowlog.rs`
- Change: `crates/sql/src/syscat/stats.rs`
- Add: `crates/sql/tests/it_sysviews.rs`
- Add: `crates/sql/tests/it_slowlog.rs`
- Add: `docs/runbooks/slow-queries.md`

### How

1. Show the engine's own numbers as tables in the schema `sys`, readable from any SQL client.
2. Show who is connected, what each session runs and whom it waits for.
3. Keep the last slow statements with their times, rows and the shape of their plan.
4. Replace every value in a statement's text before anyone can see it.
5. Decide who may read what, and refuse the rest by name.

### Why

"The database is slow" has to become "this statement read nine million rows to return ten". Without these views the only tool left is guessing.

### Impact

A person with psql can see memory, compaction, branches, sessions and slow statements of a running server. It unblocks M16-S8. Amber tier: it only reads, but skim the masking of values and the rules on who may see what.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S2 of docs/development-plan/M16-operations.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B2, B5 to B7, B9 to B12, B15 and C6; docs/decisions/M16-S1.md; crates/sql/src/sysviews/, session/activity.rs (complete), syscat/defs.rs and scan.rs (complete), parse/print.rs, parse/ast.rs, exec/counters.rs, opt/explain.rs, role/check.rs; crates/engine/src/stats.rs, health.rs; crates/base/src/metrics.rs.

Goal: Make a running server explain itself through read-only views in the schema sys and a log of slow statements, without showing a single stored value.

Files:
  - Change crates/sql/src/sysviews/metrics.rs, crates/sql/src/sysviews/sessions.rs, crates/sql/src/sysviews/branches.rs, crates/sql/src/sysviews/compaction.rs, crates/sql/src/sysviews/slowlog.rs, crates/sql/src/syscat/stats.rs
  - Add crates/sql/tests/it_sysviews.rs, crates/sql/tests/it_slowlog.rs, docs/runbooks/slow-queries.md

Build:
1. For all views: a VirtualDef each; the file's doc comment lists columns, types and units. They show the present moment, not the statement's snapshot, and are the same on every branch. Hand out rows in portions of 1,024, hold no lock meanwhile, never take the commit lock. An unknown number is null, never 0. A u64 above i64::MAX shows i64::MAX. Times are timestamptz: the engine counts from 1970, SQL from 2000-01-01.
2. metrics.rs. sys.metrics from metrics::snapshot(): name, kind, value, count, sum, p50, p99, p999, max. sys.memory: one row per budget line (line, floor_bytes, used_bytes, peak_bytes), then total, free, and process with facts().resident_bytes. sys.health: first a row writes with open, disk low or stopped, then one per Reason: kind, since, needs_restart, text.
3. sessions.rs, sys.sessions: pid, role, database, branch, application, client_address, connected_at, state (idle, active, waiting, idle in transaction, idle in transaction (aborted)), waits_for (lock, client, disk), blocked_by (pid of the first blocker), transaction_at, isolation, snapshot_seq, statement_at, statement. In syscat/stats.rs let pg_stat_activity read the same slots, for all sessions the role may see.
4. branches.rs, sys.branches from Engine::branches(): id, name, parent (null when dropped), fork_seq, created_at, own_bytes (an estimate), children. 10,000 branches in bounded memory.
5. compaction.rs. sys.levels: level, segments, bytes, runs (level 0). sys.compaction, one row: paused, jobs_running, bytes_per_second, read_bytes, written_bytes, files_waiting, bytes_waiting, avoided_segments, commit_delays, commit_stops, oldest_snapshot_seq, oldest_snapshot_age, kept_from.
6. Who may read, checked at every execution. sys.metrics, memory, health, levels, compaction: superusers, else 42501 "permission denied for view metrics". sys.branches: everyone who may connect. sys.sessions and sys.slow_queries: superusers all rows, others those of their own role.
7. Masking, in slowlog.rs: mask(sql: &str) -> String. Parse, replace every constant in the tree by $n, counting on from the highest parameter, shorten a list of only constants to ($1, ...), print with print.rs, cut at 4 KB. Comments vanish with the parse. A text that does not parse is shown as <not shown: 57 bytes that do not parse>. Mask when a row is read or a line written, never on a fast statement's path. If syscat/capture.rs (M13-S3) already holds such a function that meets this list, call it instead; do not keep two.
8. note(facts, plan, counters), after every statement, failed and cancelled ones too. First the metrics sql_statements_total, sql_errors_total, sql_reruns_total, sql_statement_micros. Then compare run plus lock time with the live setting logging.slow_query_millis; below it return. Waiting for the client does not count and is shown apart. COMMIT, COPY and DDL count.
9. A slow one goes into a ring of logging.slow_query_keep entries under one BudgetLine::Query reservation. When refused, drop old entries; never fail the statement. sys.slow_queries: finished_at, role, database, branch, application, run_micros, lock_micros, client_micros, rows_returned, rows_read, spill_bytes, peak_bytes, reruns, sqlstate, statement, plan.
10. plan is a shape without values, at most 40 lines, one per node, indented: `Hash Join (guessed 10, got 90000 rows, 3 loops)`, from node ids and OpCounters. No condition, no constant. A guess wrong by over 10 times ends with " <- far off".
11. The log line: one tracing event, target slow_query, level warn, same fields. At most 10 per second; the rest only in slow_queries_not_logged_total. With logging.statement_text = full constants stay (print.rs still hides passwords); parameters are never shown.
12. slow-queries.md, under 120 lines: find the statement; compare rows_read with rows_returned; "far off" and ANALYZE; a missing index; a lock (blocked_by); spilling (work_mem); little cache; compaction behind; an old snapshot_seq that holds back clean-up. For each: the query, a healthy answer, the next step. Run every query once.

Tests to write:
- it_sysviews.rs: each view's columns and rows on a small database with two branches, a waiting session and a running merge; join and LIMIT; INSERT is 42501; each refusal of 6; 5,000 branches in bounded memory; a scan of sys.sessions while 50 sessions come and go.
- it_slowlog.rs, markers: a random marker in every place a value can stand: VALUES, WHERE, LIKE, IN, LIMIT, a parameter, COPY data, jsonb text, E'' and $$ strings, a comment, a syntax error, CREATE ROLE ... PASSWORD, SET. Masked: no marker in any view or tracing event (collect them with a Subscriber). Full: password and parameters are still absent.
- it_slowlog.rs: threshold 0 is off; a new threshold counts at once; lock time counts, client time does not; the ring keeps the newest; a refused reservation; 1,000 slow statements in a second write at most 10 lines.
- unit: mask of 30 statements, one per kind of constant.

Check: `cargo xtask check sql`

Hot path: `cargo xtask bench sql_point`, before and after, with the threshold on and nothing slow.

Do not build: sys.settings (M16-S3), the HTTP port (M16-S3), statistics summed per statement text, killing a session from SQL, a log of every statement.

Done when: no marker is ever visible in masked mode, a fast statement pays only for counters and one comparison, and every query of the runbook runs as written.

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

## M16-S3 Health endpoint, log files, live settings

- **Kind:** Build
- **Category:** Server code
- **Stage:** 2
- **Runs after:** M16-S1

### Files

- Change: `crates/server/src/health.rs`
- Change: `crates/server/src/metrics_http.rs`
- Change: `crates/sql/src/reload.rs`
- Change: `crates/sql/src/sysviews/settings.rs`
- Change: `crates/cli/src/serve.rs`
- Change: `crates/cli/src/logging.rs`
- Add: `crates/server/tests/it_health.rs`
- Add: `crates/sql/tests/it_reload.rs`
- Add: `crates/cli/tests/it_logging.rs`
- Add: `crates/cli/tests/it_live_settings.rs`
- Add: `fuzz/corpus/http_head/`
- Add: `docs/runbooks/monitoring.md`

### How

1. Answer two questions on a separate port: is the program alive, and can it take writes.
2. Hand all metrics to a monitoring system in the usual text format on the same port.
3. Write log files that never fill the disk and never slow the database down.
4. Change a small list of settings while the server runs, all of them or none.
5. Say clearly which settings wait for a restart.

### Why

Machines watch servers, and people read logs after the fact. A probe that restarts a database because its disk is full would make things worse, so the two questions must stay apart.

### Impact

The database fits into ordinary monitoring, and a wrong setting can be corrected without stopping it. It unblocks M16-S8. Amber tier: no stored data is at risk, but a new port opens, so skim its limits.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S3 of docs/development-plan/M16-operations.md.

Read first: docs/development-plan/00-contracts.md A2, A3, A6, B2, B5, B11, B15 and B23; DATABASE_SPEC.md 8.2; docs/decisions/M16-S1.md; crates/server/src/health.rs, metrics_http.rs, listen.rs; crates/engine/src/live.rs (complete), health.rs, stats.rs; crates/sql/src/reload.rs; crates/base/src/metrics.rs, settings/live.rs, load.rs; crates/cli/src/. By title: "Prometheus text exposition format", version 0.0.4.

Goal: A small port for probes and metrics, log files with fixed limits, and settings that change while the server runs. No new crate.

Files:
  - Change crates/server/src/health.rs, crates/server/src/metrics_http.rs, crates/sql/src/reload.rs, crates/sql/src/sysviews/settings.rs, crates/cli/src/serve.rs, crates/cli/src/logging.rs
  - Add crates/server/tests/it_health.rs, crates/sql/tests/it_reload.rs, crates/cli/tests/it_logging.rs, crates/cli/tests/it_live_settings.rs, fuzz/corpus/http_head/, docs/runbooks/monitoring.md

Build:
1. metrics_http.rs, parse_head(buf) -> Result<Option<Head { method, path }>>: HTTP/1.0 or 1.1. GET and HEAD only (405), other paths 404, a head over 4,096 bytes 431, anything unreadable 400. A body is ignored. Answers have Content-Length, Connection: close, Cache-Control: no-store and no Server header. Never echo a byte of the request.
2. health.rs, serve(): a second listener on the same tokio thread. At most 8 connections, further ones are closed; 5 seconds to send the head, 5 to take the answer. One buffer of 256 KB from BudgetLine::Connections, taken at start. An address that is not loopback is refused unless health.allow_remote is true; name the setting. A taken port stops the start.
3. Paths:
   - /healthz: 200 "ok" while the process answers, whatever the state of the disk. It is for a liveness probe, and a restart does not repair a full disk.
   - /healthz/ready: 200 "ready", or 503 with one kind per line from Engine::health() when writes are DiskLow or Stopped, or "shutting down". Kinds only, no texts and no paths.
   - /metrics: every entry of metrics::snapshot() with the prefix db_, and gauges from EngineStats: memory per line, bytes and segments per level, live branches, oldest snapshot age, writes open (1 or 0), sessions by state. Labels only from fixed lists, never a branch, role, table or address. Histograms: cumulative _bucket lines at each power of two up to the highest filled one, +Inf, _sum, _count. db_build_info has version and level. The product name appears nowhere (spec 8.2). Over 256 KB: 500, and one log line.
   Take no lock that a commit needs. Reuse a result under one second old.
4. logging.rs, a tracing Subscriber as before, with logging.level (live). text: `2027-01-14T09:30:15.123456Z WARN target message key=value`. json: one object per line. In both, control characters and line ends inside a value are escaped, so nobody can forge a line. Lines are cut at 16 KB.
5. A finished line goes into a queue of at most 1,024 lines and 1 MB; one thread writes it. A full queue drops the line, and the next one written says how many are missing. An error line waits up to 100 ms for room, then goes to standard error. One call site may write 20 lines in 10 seconds, then only a count.
6. logging.file: absolute, outside the data folder, append, mode 0640. Over logging.file_bytes: rename to <file>.1 after moving older ones up, delete beyond keep_files, open a new one. SIGHUP opens it again, for outside rotation tools. When writing fails, drop and count, say it once on standard error, try again every 10 seconds. A log never stops or slows the database.
7. reload.rs, Database::reload() -> Result<Vec<Changed { key, applied: Now | AfterRestart }>>, one at a time. Load all sources again through the loader: same file, variables and --config. Check the whole set as at start, memory::plan included. Any error: nothing changes, and it names key and source, never the value. Then give live keys to LiveSettings::set, the log and the slow query log; remember which others wait. An experimental switch is never live.
8. SIGHUP reads the certificate again (M12-S8), then calls reload(). SQL, superusers only: settings_reload() gives the list, pg_reload_conf() true or false. ALTER SYSTEM is 0A000 with the hint to edit config.toml.
9. sys.settings: key, value, default_value, allowed, source, applies (now, session, restart), waits_for_restart, description. For others than superusers value is null where the key names a file, an address or a key source.
10. serve.rs, when the start fails: for Corrupt print file, offset and the command `check <folder>`; for "an upgrade is not finished" the command `upgrade <folder>`; for VersionTooNew both levels. On success one line gives the level, and says when `upgrade` is possible.
11. monitoring.md, under 120 lines: turning on the port, a scrape example, probes for Kubernetes (liveness on /healthz, readiness on /healthz/ready, never the other way round), ten metrics to alert on, each with reason, condition and runbook; where logs go and rotate; which settings are live. Give no number as measured that nobody measured.

Tests to write:
- it_health.rs: each path and status; one byte per 100 ms; 9 connections; a head of 5,000 bytes; disk low and stopped give 503 while /healthz stays 200; every line of /metrics passes a strict parser written in the test, names are unique, buckets never fall; it answers while all workers are busy.
- it_logging.rs: rotation; a value with a line end, a quote and a NUL in both formats; a slow file does not delay the caller; SIGHUP after a rename; a file that cannot be written; the repeat limit.
- it_reload.rs: a live key, a restart key, an unknown key, a bad value beside a good one (nothing changes), a variable that wins over the file, two reloads at once, a plain role.
- it_live_settings.rs, with the real program: edit config.toml, SIGHUP, read sys.settings; each text of 10.

Check: `cargo xtask check server sql cli --fuzz http_head`

Do not build: TLS or passwords on this port, sending metrics anywhere, a change of memory.total_bytes while running (a restart setting), ALTER SYSTEM.

Done when: a full disk never turns /healthz red, a bad config.toml changes nothing, and no log line can hold a second line inside it.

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

## M16-S4 Integrity checker

- **Kind:** Build
- **Category:** Storage and SQL code
- **Stage:** 2
- **Runs after:** M16-S1

### Files

- Change: `crates/engine/src/checker/files.rs`
- Change: `crates/engine/src/checker/segments.rs`
- Change: `crates/engine/src/checker/tables.rs`
- Change: `crates/sql/src/checker.rs`
- Change: `crates/sql/src/checkfn.rs`
- Change: `crates/cli/src/check.rs`
- Add: `crates/engine/tests/it_checker.rs`
- Add: `crates/engine/tests/prop_checker_flips.rs`
- Add: `crates/engine/tests/mem_checker.rs`
- Add: `crates/sql/tests/it_checker_sql.rs`
- Add: `crates/cli/tests/it_check_cli.rs`
- Add: `docs/runbooks/damage.md`

### How

1. Read every byte of every file and compare it with its checksum.
2. Check what a checksum cannot see: order, counts, ranges, filters, branch lists, keys.
3. Compare every index with its table, entry by entry.
4. Report each damaged place with file and offset, and go on to the next.
5. Do the same on a running server, slowly, without disturbing it.

### Why

Disks lose bits without saying so, and our own bugs can write a wrong index with a right checksum. The owner must be able to ask "is my data whole" and get a complete answer.

### Impact

Damage is found before a user finds it, and the answer names the file. It unblocks M16-S9. Amber tier: it never writes, but people will trust its "no problems", so read the list of what it checks.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S4 of docs/development-plan/M16-operations.md.

Read first: docs/storage.md, docs/format.md, docs/encryption.md (signed) and docs/catalog.md; docs/development-plan/00-contracts.md A2 to A4, B2 to B9, B15 and C6; docs/decisions/M16-S1.md; crates/engine/src/checker/ (report.rs is complete), engine.rs (open_read_only), segment/reader.rs, filter.rs, branch/, log/reader.rs, systables.rs, crypt/domain.rs; crates/sql/src/checker.rs, checkfn.rs, index/maintain.rs, catalog/; crates/cli/src/check.rs, report.rs.

Goal: Find every damaged place in a data folder and name file and offset, in fixed memory, without changing one byte. Offline by command, online from SQL.

Files:
  - Change crates/engine/src/checker/files.rs, crates/engine/src/checker/segments.rs, crates/engine/src/checker/tables.rs
  - Change crates/sql/src/checker.rs, crates/sql/src/checkfn.rs, crates/cli/src/check.rs
  - Add crates/engine/tests/it_checker.rs, crates/engine/tests/prop_checker_flips.rs, crates/engine/tests/mem_checker.rs, crates/sql/tests/it_checker_sql.rs, crates/cli/tests/it_check_cli.rs, docs/runbooks/damage.md

Build:
1. A finding never ends the check: go on with the next block, file or table. Only a folder that cannot be read at all is an Err. A report holds files, offsets, ids and counts, never a key or value. What is ordinary after a crash (torn tail, files in tmp/, an unfinished key destruction) is a note. Memory: one block, its pages, one batch of rows.
2. files.rs, on env::read_only when offline. Each folder of contracts B4: missing files, unknown names (note), wrong header pages. Manifest::read: damaged_at is a problem. The log chain through LogReader; where it says Corrupt, look for later valid records and give both offsets. Without a readable manifest still do 3a for every file in seg/.
3. segments.rs, per segment, read from the file in pieces of 1 MB, never through the cache, which would hide a bad disk:
   a. Walk the frames from offset 4,096: magic, sane stored_len, CRC32C, zeros in the padding. After a bad header go on at the next offset an index page names, else at the next magic whose checksum fits. Report each bad frame once.
   b. When a finds nothing: SegmentReader::verify() and filter::check_segment().
   c. Decode every column of every batch. Null counts, min, max and sequence range in the header must fit the values: a wrong range makes a filter skip rows in silence. Schema versions are registered.
4. Levels and branches: deep levels do not overlap; parents exist, fork points lie between the parent's own and the last seq, live names are unique; no row has a branch id at or above the next one; swap::verify; a record of drop_table_rows (contracts B7) names a known branch and an existing seq.
5. Keys: every key id in a file or the manifest is in the keyring or recorded as destroyed. Pages of a destroyed domain count as unreadable by design; their checksums are still checked. With --no-keys do 2, 3a and what 4 needs no key for; list the rest as skipped.
6. tables.rs. Table 15: branch known or erased, digest of 16 bytes, started not after the last commit time. 17 and 18: per commit the number of changes in 17 equals its rows in 18, unless a domain was destroyed or the list was off.
7. sql/checker.rs, on a snapshot of MAIN, then of each live branch:
   - Rows of every registered table from 20 to 69 decode, ids point to rows that exist, 22 and 23 agree, storage ids are registered.
   - Each valid index: for 1,024 entries at a time get_many the table's rows, compute entry_of, compare bit for bit: index-extra (no row) or index-wrong. Then count the rows that should have an entry; a difference is index-missing. Right entries and equal counts prove both sides equal, since no two entries belong to one row.
   - A branch other than MAIN: only keys it wrote itself, through own_keys(branch, table) in checker/tables.rs, a walk over its own sources as in fast_forward.rs. The entry of its row now must exist; that of the row at the fork must be gone unless equal. --branches all checks each branch whole.
8. cli/check.rs: `check <dir> [--quick] [--no-keys] [--branches own|all] [--limit <bytes per second>] [--config key=value] [--json]`. --quick: 2, headers and footers, 4, 5. Exit code 3 also when a server holds the lock (name SELECT check_start('full')) or the key is missing. Progress on standard error. The last lines: bytes, rows, seconds, skipped parts, problems.
9. checkfn.rs, superusers only: check_start('quick' or 'full') returns at once and runs a CheckJob as an env Task in short steps; a second is 55006. It holds a View and a snapshot until it ends, reads only log files below the current one (one that goes meanwhile is no finding), and keeps check.bytes_per_second. check_status(): state, phase, bytes_done, bytes_total, problems, started, ended. check_problems(), check_cancel(). Engine::close ends it.
10. damage.md, under 150 lines: copy the folder first; run check; a table from each kind of problem to its next step (index: DROP and CREATE INDEX; segment: restore or salvage; keyring: put the kept copy back); a weekly check.

Tests to write:
- prop_checker_flips.rs (property): folders with branches, bulk commits, long values and unflushed rows, plain and sealed. Flip one byte in any data file: a problem names that file and an offset in the same frame. Allowed misses, counted and printed: the last log group, a torn tail, the reserve.
- it_checker.rs: planted faults with right checksums, one for each kind of 2 to 6 (overlapping segments, a wrong max, a filter without one key, a branch entry too few, a missing segment). Three faults give three problems. Clean folders after crashes give none. trace() shows no changing call.
- it_checker_sql.rs: remove, add and change one index row through the engine, on MAIN and a child; every kind of index; an online check beside 4 writers and a merge finds nothing and leaves nothing held.
- mem_checker.rs (memory): 1 GB of data inside 8 MB beside the engine's own.
- it_check_cli.rs: every exit code, --json, a read-only folder.

Check: `cargo xtask check engine sql cli`

Do not build: repair, salvage (M16-S9), tests of CHECK constraints and foreign keys, checks of backups (M14).

Done when: no flipped byte outside the listed places is missed, every planted fault gets its own kind, and an online check holds no lock a commit needs.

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

## M16-S5 Upgrades

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M16-S1

### Files

- Change: `crates/engine/src/upgrade.rs`
- Change: `crates/cli/src/upgrade.rs`
- Add: `crates/engine/examples/upgrade_drill.rs`
- Add: `crates/engine/tests/support/levels.rs`
- Add: `crates/engine/tests/it_levels.rs`
- Add: `crates/engine/tests/crash_upgrade.rs`
- Add: `crates/cli/tests/golden_folder.rs`
- Add: `crates/cli/tests/it_upgrade_cli.rs`
- Add: `crates/cli/golden/v1/folder/`
- Add: `crates/cli/golden/v1/folder.rows`
- Add: `crates/cli/golden/v1/sealed/`
- Add: `crates/cli/golden/v1/sealed.rows`
- Add: `docs/upgrading.md`
- Add: `docs/runbooks/upgrade.md`

### How

1. A new program opens an old folder and goes on writing the old formats, so going back to the old program stays possible.
2. Only the command `upgrade` raises the folder's level. It shows its plan first and asks for a clear yes.
3. Each step can be stopped by a crash and started again.
4. An older program refuses a newer folder and says so.
5. Keep a complete data folder of each released level in the repository and open it in every test run.

### Why

People run a database for years and change its version many times. An upgrade that cannot be undone, and does not say so, is how trust is lost.

### Impact

Installing a new version is safe, and changing the format is a separate, announced step. It unblocks M16-S8. Red tier: it decides which bytes may be written. Read `docs/upgrading.md`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S5 of docs/development-plan/M16-operations.md.

Read first: docs/storage.md, sections "Format level", manifest, recovery and failures (signed); docs/development-plan/00-contracts.md A2 to A5, B0, B4, B15, B21 and C1; docs/decisions/M16-S1.md; crates/engine/src/upgrade.rs, state.rs, manifest/, engine.rs, fileheader.rs; crates/cli/src/upgrade.rs, report.rs; crates/testkit/src/golden.rs.

Goal: Make a change of the on-disk format a deliberate, resumable step with one command, and prove that every released format stays readable.

Files:
  - Change crates/engine/src/upgrade.rs, crates/cli/src/upgrade.rs
  - Add crates/engine/examples/upgrade_drill.rs, crates/engine/tests/support/levels.rs, crates/engine/tests/it_levels.rs, crates/engine/tests/crash_upgrade.rs
  - Add crates/cli/tests/golden_folder.rs, crates/cli/tests/it_upgrade_cli.rs, crates/cli/golden/v1/folder/, crates/cli/golden/v1/folder.rows, crates/cli/golden/v1/sealed/, crates/cli/golden/v1/sealed.rows
  - Add docs/upgrading.md, docs/runbooks/upgrade.md

Build:
1. The rules, in docs/upgrading.md and the doc comment of upgrade.rs:
   - A program reads every level up to NEWEST and writes the versions of the folder's own level. Installing it changes nothing on disk, so the program before it can be put back.
   - A new folder starts at NEWEST. Only `upgrade` raises a level. Afterwards older programs refuse the folder, and the only way back is a backup made before.
   - Old files are not rewritten unless a step says so; merging renews them with time.
   - A release that changes a structure adds one LevelDef with its steps, keeps the reader of the old version, adds a golden folder, and adds a row to docs/upgrading.md (level, release, what changed, going back).
2. LEVELS has one entry today, so the machinery is proved with made-up levels: every function takes levels: &'static [LevelDef], public calls pass LEVELS. versions(levels, level) tells a writer what to write; nothing else is threaded through the engine now.
3. plan(env, levels) -> Result<Plan { from, to, unfinished, what, free_bytes, needs_bytes }>, on env::read_only with Manifest::read. A level above the newest is VersionTooNew with both numbers. A damaged manifest points to check.
4. run(env, settings, keys, levels, progress) -> Result<UpgradeReport>:
   a. lock; plan; nothing to do: return, nothing written.
   b. free space at least log.min_free_bytes plus needs_bytes, else DiskFull before the first write.
   c. Engine::open_read_only once, and close it. A folder that does not open is not upgraded.
   d. Manifest edit 109 { to }. From here older programs and every normal open refuse.
   e. Engine::open_for_upgrade: recovery as always, no compaction, no clean-up.
   f. For each level from + 1 to `to` its steps in order, each called until Done.
   g. flush_now(), then edit 108, which ends 109.
   h. close, open_read_only again, compare last seq and the numbers of tables and branches with those of c.
5. A step is a function (&StepCx) -> Result<StepDone { More, Done }>. It makes its own durable commits or manifest edits, works at most a second per call, and may start again from its beginning at any time: what is already new is left alone.
6. After a crash or error between d and g the folder is unfinished. plan says so, and run goes on without a second 109. Engine::open is ReadOnly "an upgrade is not finished"; serve.rs (M16-S3) names the command.
7. Programs from before this milestone refuse edits 108 and 109 as VersionTooNew (M05-S7). Test it by decoding with a list of known types that lacks them.
8. cli/upgrade.rs: `upgrade <dir> [--yes] [--config key=value] [--json]`. Without --yes: print both levels, what changes, the space needed, that older programs will refuse the folder, and the exact backup command to run first; change nothing; exit code 0. With --yes do it, a line per step. Codes: 0 done or nothing to do, 1 failed (the same command goes on from here), 2 wrong use, 3 in use, damaged, newer, or key missing.
9. upgrade_drill.rs, for the owner's exercise: `upgrade_drill <dir>` calls run() with a made-up level 2 whose step writes 200 small commits, 100 ms apart, so that it can be interrupted. Its first line says that this folder is for practice only.
10. golden_folder.rs. With GOLDEN_WRITE=v1 it makes the folders through Database and SQL on the real disk: tables with every column type, secondary indexes, a sequence, two branches and a dropped one, a dropped table, old versions, a bulk commit, rows only in the log, two roles, run history. sealed/ is smaller, encrypted, three domains (one destroyed), with a test master key that stands in the test. disk.reserve_bytes 0, each folder under 1.5 MB. The .rows files are sorted text dumps per branch. Nothing is released yet, so v1 may be remade until Gate 3 with the owner's yes; say so in docs/upgrading.md.
11. docs/runbooks/upgrade.md, under 100 lines: a new program without a new level (stop, replace, start, going back); a new level (backup, check, upgrade, check, start; when it was interrupted; going back from the backup).

Tests to write:
- golden_folder.rs (golden), for every golden/v<N>/: copy it; open_read_only, and the dump equals .rows; open, write, close: no file header has a version above the level's; upgrade to NEWEST; dump again. A level in LEVELS without its folder fails.
- it_levels.rs: levels 2 and 3 from support/levels.rs (rewrite rows of engine table 70; add a table): 1 to 3, 2 to 3, nothing to do, a failing step, DiskFull before and during, a newer folder, a normal open of an unfinished one, commits afterwards.
- crash_upgrade.rs, suite "upgrade": crash at any disk call, up to 5 times, then run again. The folder is at the old level and complete, unfinished and refused, or at the new level and complete. User rows always equal the model.
- it_upgrade_cli.rs: every exit code; without --yes no byte of any file changes.

Check: `cargo xtask check engine cli --sim upgrade`, then `cargo xtask golden cli --check`

Do not build: a real level 2, a way down, an upgrade of a running server, automatic backups.

Done when: 200 crash seeds end in one of the three states, the golden folders open, and nothing but `upgrade --yes` can raise a level.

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

## M16-S6 Running out of things

- **Kind:** Build
- **Category:** Storage and server code
- **Stage:** 2
- **Runs after:** M16-S1

### Files

- Change: `crates/env/src/real/process.rs`
- Change: `crates/engine/src/reserve.rs`
- Change: `crates/engine/src/pressure.rs`
- Change: `crates/engine/src/health.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/compaction/task.rs`
- Add: `crates/env/tests/it_process.rs`
- Add: `crates/engine/tests/it_running_out.rs`
- Add: `crates/engine/tests/crash_fulldisk.rs`
- Add: `crates/server/tests/it_exhaustion.rs`
- Add: `docs/runbooks/running-out.md`

### How

1. Keep a small file that is deleted when the disk is full, so that the log and the manifest can still be written.
2. Let someone drop a table on a full disk, because that is how space comes back.
3. Ask for enough file handles at the start, and treat a lack of them as a pause, not as an end.
4. Compare the memory the process really uses with its limit, and make the cache smaller when needed.
5. Notice when the clock jumps, and say what that means.

### Why

Most outages are not bugs. They are a full disk at night. What matters then is that nothing is lost, that the message is clear, and that the database comes back by itself.

### Impact

Each shortage has a clear state, and most of them end without a restart. It unblocks M16-S8. Red tier: it stands between the log and the disk. Read `reserve.rs` and its argument.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S6 of docs/development-plan/M16-operations.md.

Read first: docs/storage.md, sections on failures, groups, manifest and "Reserve file" (signed); docs/encryption.md, on core dumps; docs/development-plan/00-contracts.md A2 to A4, B2, B4, B5, B11 and C6; docs/decisions/M06-S2.md and M16-S1.md; crates/env/src/real/, sim/disk.rs; in crates/engine/src/ the files below, log/writer.rs, manifest/store.rs and memory.rs.

Goal: When disk, file handles, memory or a sane clock run out, lose nothing, say clearly what is wrong, and go on without a restart wherever that is safe.

Files:
  - Change crates/env/src/real/process.rs
  - Change crates/engine/src/reserve.rs, crates/engine/src/pressure.rs, crates/engine/src/health.rs, crates/engine/src/flush.rs, crates/engine/src/commit/path.rs, crates/engine/src/compaction/task.rs
  - Add crates/env/tests/it_process.rs, crates/engine/tests/it_running_out.rs, crates/engine/tests/crash_fulldisk.rs, crates/server/tests/it_exhaustion.rs, docs/runbooks/running-out.md

Build:
1. Today a log write that finds no space ends all writes until a restart. reserve.rs, wrap(env, settings) -> (Env, Arc<Reserve>), changes that: a Disk that passes everything on and guards only log/, manifest/, keys/ and CURRENT.tmp. When open with create, or write_at, on one of these is DiskFull: release() the reserve, then do the same call once more. Repeating a failed write at the same offset is safe: no sync followed it, and nobody was told that it worked. A failed sync is never repeated. Write this argument in the file.
2. release(): remove `reserve`, sync the root folder. Never wait inside a guarded call: the manifest calls it under its mutex. Some file systems give space back late, so path.rs, which looks at the free space once a second while it is low, calls release() already under 4 MB.
3. The same Disk guards Engine::open, so a database on a full disk still starts. Before the first write, with under 4 MB free, release and wait up to a second for the space.
4. A Task makes it again when free space is at least disk.reserve_bytes plus twice log.min_free_bytes: a look every 10 seconds, 1 MB per step into tmp/reserve.part, random, so that no file system compresses it; sync, rename, sync the root. DiskFull: remove the part and wait. Size 0: no file. Replace one with a wrong length or header.
5. path.rs. Ordinary commits are refused below log.min_free_bytes as before (53100). A commit of at most 64 KB with rows only in tables below id 1,000 passes while free space plus the reserve is at least 8 MB, so DROP TABLE and TRUNCATE work on a full disk. Writes open again by themselves.
6. File handles. prepare(): raise the soft limit of open files to the hard one (rustix; on macOS at most 10,240). Set the core dump limit to 0; on Linux with encryption.enabled also mark the process as not dumpable, since a dump holds keys. reserve.rs keeps 4 spare handles on CURRENT and gives one up when a guarded open says "too many open files", so a log rotation never fails for a handle.
7. flush.rs and task.rs treat "too many open files" like DiskFull: keep the table or the inputs, try again later. A query that meets it fails alone with 53000. Count files_open_failed_total. At open warn when the limit is below segments + server.max_connections + 64.
8. facts() on Linux: VmRSS from /proc/self/status, open files from /proc/self/fd, the lowest memory.max from the process's cgroup up to the root; None where unreadable and on macOS. prepare() refuses to start when memory.total_bytes is above memory_limit, and names both.
9. pressure.rs, a Task every 5 seconds; facts are an argument, so tests can replace them. Resident bytes over memory.total_bytes by more than 10% three times in a row: lower the cache's limit by the excess and shrink. Under 90% for 10 minutes: give back an eighth per step. Still over with an empty cache: MemoryOver.
10. The clock, same Task: wall and monotonic time over 5 seconds apart between two steps: a warning, clock_jumps_total. Commit times never fall (M05), so after a jump forward and back they stay high until the clock catches up. Over 60 seconds ahead: ClockBehind with the distance. It touches restore by time and the age of retry keys.
11. health.rs: every kind. FilesReadOnly and SyncFailed need a restart; OpenFiles ends after a quiet minute; CompactionBehind at level0_slow; OldSnapshot after an hour; DamagedSegment while compaction avoids one. Each text says what to do. Log each coming and going.
12. running-out.md, under 150 lines: disk (another program can eat the reserve too), file handles, memory, connections (53300), locks (53200), clock, read-only file system: how it looks, what still works, what to do, what ends it.

Tests to write:
- crash_fulldisk.rs, suite "fulldisk": a neighbour fills and frees the simulated disk at random while tasks commit, rotate, flush and merge; crashes at any disk call, also during open on a full disk. Every acknowledged commit is there. Open works while the reserve exists or 1 MB is free, else it is DiskFull and changes nothing. Once space is back commits work without reopening.
- it_running_out.rs: free space 0: a commit to tables below 1,000 passes, reads work, a user row is DiskFull; the reserve comes back; reserve_bytes 0; "too many open files" at the n-th open, for each n: rotation, flush and merge recover; made-up facts; clock jumps both ways; each Reason comes and goes.
- it_process.rs: a child process that starts with a limit of 64; the core limit is 0; cgroup files with "max", a number, nested groups (folders made by the test).
- it_exhaustion.rs: the server with 53300, 53200 for a full lock table, and 53100 with DROP TABLE working: each answer reaches the client and no slot or lock is left.

Check: `cargo xtask check env engine server --sim fulldisk`, then `cargo xtask sim fulldisk --seeds 5000` and `cargo xtask sim recovery --seeds 1000`

Hot path: `cargo xtask bench engine_commit`, before and after.

Do not build: a retry of a sync, deleting user data to make room, killing queries, alerts.

Done when: 5,000 seeds lose no commit, a full disk does not keep the database from starting while the reserve is there, and only a failed sync, a read-only file system and a damaged log need a restart.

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

## M16-S7 Packages

- **Kind:** Build
- **Category:** Packaging
- **Stage:** 2
- **Runs after:** M16-S1

### Files

- Change: `packaging/README.md`
- Add: `packaging/build.sh`
- Add: `packaging/smoke.sh`
- Add: `packaging/notices.py`
- Add: `packaging/sbom.py`
- Add: `packaging/test_packaging.py`
- Add: `packaging/config.example.toml`
- Add: `packaging/systemd/offshootdb.service`
- Add: `packaging/container/Dockerfile`
- Add: `packaging/container/smoke.sh`
- Add: `docs/release-signing.md`
- Add: `docs/runbooks/install.md`

### How

1. Build one program file per system that needs no other library.
2. Put it into an archive with the licence texts, an example configuration and a service file.
3. List every part inside with its version, licence and checksum.
4. Run it as a service and in a container, without root rights and without core dumps.
5. Build twice and compare, so anyone can repeat the build later.

### Why

Software that is hard to install stays unused, and software of unknown content is not allowed into a company. Both are cheap to get right before the first release.

### Impact

The owner can install the database on a Linux server, in a container or on a Mac from files built here. It unblocks M16-S8. Amber tier: no stored data is at risk, but skim the service file and the container. Nothing is published.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S7 of docs/development-plan/M16-operations.md.

Read first: docs/development-plan/00-contracts.md A3, A5, A9, B11, B15, B22 and B23; DATABASE_SPEC.md 7, 8, 8.1 and 8.2; docs/decisions/M06-S2.md (arena setting), M10-S2.md (parser and what it needs to build) and M16-S1.md; docs/encryption.md, on core dumps and the master key; .github/workflows/package.yml; crates/cli/src/main.rs; crates/engine/tests/it_rss.rs; deny.toml.

Goal: Build installable files for Linux x86_64, Linux aarch64 and macOS arm64, a service file and a container image. Build and test only: never publish, push, tag, upload or sign.

Files:
  - Change packaging/README.md
  - Add packaging/build.sh, packaging/smoke.sh, packaging/notices.py, packaging/sbom.py, packaging/test_packaging.py, packaging/config.example.toml
  - Add packaging/systemd/offshootdb.service, packaging/container/Dockerfile, packaging/container/smoke.sh
  - Add docs/release-signing.md, docs/runbooks/install.md

Build:
1. build.sh [--target T] [--out dist] [--twice]: bash with set -euo pipefail. Check the tools first and print the command that installs a missing one. Refuse a dirty tree unless --allow-dirty, which puts "-dirty" into the name. `cargo build --release --locked -p cli` for this machine's target: x86_64-unknown-linux-musl, aarch64-unknown-linux-musl or aarch64-apple-darwin, with BUILD_COMMIT set.
2. Linux files are static. musl's allocator differs from the one M06-S2 measured, so measure first: it_rss.rs, and `cargo bench -p engine` for engine_get and engine_commit, with --target musl and with gnu plus target-feature=+crt-static, on one machine. Take musl unless its memory test fails or a benchmark is over 10% slower; then take static gnu, and note that server.listen then needs addresses, not host names. If neither passes the memory test, stop and report: another allocator is the owner's decision (contracts B23). Record all numbers with machine and command.
3. The archive offshootdb-<version>-<target>.tar.gz holds one folder: the program, LICENSE.md, THIRD-PARTY-NOTICES.txt, sbom.cdx.json, config.example.toml, the runbooks, and on Linux the service file. Beside it <name>.sha256 in the format of sha256sum -c.
4. The same input gives the same bytes: SOURCE_DATE_EPOCH from the commit, --remap-path-prefix for repository, cargo home and toolchain, codegen-units 1 and strip through CARGO_PROFILE_RELEASE_ variables, tar with sorted names, fixed owner, mode and time, gzip -n. --twice builds in two folders and compares the hashes. If they differ, find where, and write what is left in packaging/README.md. Claim no more than was seen.
5. notices.py, Python 3 without packages: from `cargo metadata --locked --filter-platform` take the crates linked into the program (normal dependencies only), find their licence files in the cargo registry, write name, version, licence expression and full text, equal texts once. Bundled C code counts too (AWS-LC, zstd, libpg_query if the parser is pg_query). A crate without a licence file stops the build and is named. Never write a licence text yourself.
6. sbom.py: CycloneDX 1.6 JSON: the program, then each component with name, version, purl (pkg:cargo/...), licence expression, SHA-256 from Cargo.lock, and dependencies. Sorted, no clock time, serial number derived from the content.
7. config.example.toml: only settings a person sets, all commented out, each with one line of explanation and its default. test_packaging.py uncomments them and starts --print-settings: an unknown key or wrong default fails, so the file cannot grow old.
8. The service file: Type=exec, own system user, StateDirectory, ExecReload=kill -HUP, KillSignal=SIGTERM, TimeoutStopSec=120, Restart=on-failure with RestartSec=5 and a start limit, LimitCORE=0 (docs/encryption.md), LimitNOFILE=65536, OOMScoreAdjust=-500, M06-S2's arena setting if gnu was chosen. Hardening: NoNewPrivileges, ProtectSystem=strict, ProtectHome, PrivateTmp, PrivateDevices, ProtectKernelTunables, ProtectKernelModules, ProtectControlGroups, RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX, MemoryDenyWriteExecute, SystemCallFilter=@system-service plus the three io_uring calls by name. Comments show the master key through LoadCredential with encryption.master_key_source = "file:...", and MemoryMax with memory.total_bytes.
9. Dockerfile: from scratch, the static program, its notices and an empty /data owned by 65532. USER 65532:65532, VOLUME /data, EXPOSE 5432, STOPSIGNAL SIGTERM, ENTRYPOINT the program, CMD serve --data-dir /data. It works with a read-only root and no capability. install.md shows server.listen=0.0.0.0 with TLS files, since 127.0.0.1 inside a container reaches nobody, and why the image does not turn on allow_insecure; --ulimit core=0; and that common container profiles block io_uring, so the slower fallback runs (contracts A3).
10. smoke.sh <dist>: unpack; `file` and `ldd` say static on Linux; --version; start on a new folder and free port with a password file; one query with psql if installed; SIGTERM ends with code 0. container/smoke.sh does it with podman or docker, --read-only --cap-drop=all, and checks the user id. Both say what they skipped.
11. docs/release-signing.md, a plan the owner decides on later: signing the checksum file (minisign or cosign: key keeping, offline use, what a user installs); where the key lives and what happens when it is lost or stolen; Apple's Developer ID and notarization, with a yearly price to look up; build provenance from CI. Make no key.
12. install.md, under 150 lines: verify the checksum; the service step by step; first password; TLS; container; macOS and its warning for files that are not notarized; where data, logs and configuration live; removing it without deleting data.

Tests to write:
- test_packaging.py (unittest): notices and SBOM from a small made-up metadata file: a dev dependency is left out, a missing licence stops, the order is fixed; the example configuration; the service file holds each line of 8.
- Break it and see it caught: hide a licence file in a copy of the registry; add an unknown key to the example. Write the result in the decision file.

Check: `python3 packaging/test_packaging.py && cargo xtask linux bash packaging/build.sh --twice && cargo xtask linux bash packaging/smoke.sh dist && cargo xtask linux bash packaging/container/smoke.sh dist`, then on the Mac `bash packaging/build.sh && bash packaging/smoke.sh dist`

Do not build: deb, rpm or Homebrew packages, a Windows version, any upload, release, tag, registry login or signature, changes to the workflow.

Done when: both Linux files are static and pass their smoke tests on this machine's processor, the other processor is listed as "only in package.yml, not yet run", and two builds give the same hash or the difference is named.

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

## M16-S9 Salvage: save what is left

- **Kind:** Build
- **Category:** Storage and SQL code
- **Stage:** 3
- **Runs after:** M16-S4

### Files

- Change: `crates/engine/src/salvage.rs`
- Change: `crates/engine/src/checker/segments.rs`
- Change: `crates/sql/src/salvage.rs`
- Change: `crates/cli/src/salvage.rs`
- Change: `crates/engine/Cargo.toml`
- Change: `docs/runbooks/damage.md`
- Add: `crates/engine/tests/prop_salvage.rs`
- Add: `crates/sql/tests/it_salvage.rs`
- Add: `crates/sql/tests/mem_salvage.rs`
- Add: `crates/cli/tests/it_salvage_cli.rs`

### How

1. Open the damaged folder without the ability to write to it.
2. Read every good block of every file, and note which stretch of keys each bad block took away.
3. Take the newest readable version of each row, and mark the rows whose newest version may be lost.
4. Write them into a new, empty data folder and build the indexes there again.
5. Report exactly what is missing and what is doubtful.

### Why

Sometimes there is no backup, or it is too old. Then the readable part is worth a lot, as long as nobody mistakes it for the whole.

### Impact

A person can rescue a damaged database into a clean one, and the damaged one stays as evidence. It unblocks M16-S8. Red tier: it decides which rows come back, and a deleted row can return when its delete was lost.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S9 of docs/development-plan/M16-operations.md.

Read first: docs/storage.md, docs/format.md, docs/encryption.md (signed) and docs/catalog.md; docs/development-plan/00-contracts.md A2 to A4, B1 to B9, B15 and C6; docs/decisions/M16-S1.md and M16-S4.md; crates/engine/src/checker/, engine.rs, manifest/store.rs, log/, iter/, bulk.rs, branch/record.rs, crypt/; crates/sql/src/checker.rs, index/maintain.rs, catalog/, database.rs; crates/cli/src/report.rs.

Goal: Copy every readable row of one branch of a damaged folder into a new one, and say what is missing or doubtful. The damaged folder never changes.

Files:
  - Change crates/engine/src/salvage.rs, crates/engine/src/checker/segments.rs, crates/sql/src/salvage.rs, crates/cli/src/salvage.rs, crates/engine/Cargo.toml, docs/runbooks/damage.md
  - Add crates/engine/tests/prop_salvage.rs, crates/sql/tests/it_salvage.rs, crates/sql/tests/mem_salvage.rs, crates/cli/tests/it_salvage_cli.rs

Build:
1. engine/salvage.rs, Source::open(env, settings, keys, branch), on env::read_only. State comes from Manifest::read: the newest manifest file that gives one, up to its damage. Without one there are no table definitions: refuse and point to a backup. Share the frame walk of checker/segments.rs; do not write a second.
2. Segments. Good manifest: those it names; a missing one is a loss. Damaged in the middle: also every other file in seg/, because later merges may have replaced named ones; a missing named file is then a note. A bulk segment stores seq 0; its real one is in the manifest or its type 4 log record. If neither names it, use its rows only for keys found nowhere else, marked doubtful.
3. Rows of a segment: every good data block in file order, whether index and footer are good or not; a block names its table and schema version. Around a bad block lies a lost stretch: from the last key before to the first key after, per table and branch. A long value whose block is bad becomes null and the row doubtful; in a NOT NULL column the row is left out and counted.
4. Rows of the log, from log_start; behind a damaged record go on with the next valid one. Parts count only with their type 1 record. Commits missing between two sequence numbers are a gap: any row may have changed there, so report its times and mark no single row.
5. The newest version of a key under the caps of record::sources(branch) wins, a delete too. A row is doubtful when a lost stretch covers its key in a source that can hold something newer: a lost delete lets an old row return.
6. Merging: 384 KB per source inside compaction.memory_bytes; the rest in groups first, into SpillWriter files in the new folder's tmp/. Output per table in key order: next_batch() -> Option<(Batch, doubtful: Bitmap)>.
7. sql/salvage.rs. The new folder is empty, with room for the readable bytes plus log.min_free_bytes. Work in <new>.part and rename it at the very end, so a half copy never passes for a whole one. Open an Engine there, at the old level. An encrypted source gives an encrypted copy (contracts C6): same master key source, live domains made again by name. Register all schema versions under their old table ids, so the catalog fits.
8. Copy the registered tables below id 1,000 first, then open it as a Database. Each is copied or named in the report as left out, because a lost grant or row security policy matters. Rows that do not decode are left out and named by id. A user table without catalog rows goes into schema salvage as table_<id>, columns c<id>, types from its stored schema. Leave out the reclaim queue and statistics. Write this branch's retry keys for MAIN. Copy run history only in an unencrypted database, because domain ids change.
9. Each user table is one Engine::bulk commit with index entries from entry_of. When a unique index gets one key twice, copy the table again without it, remove index and constraint from the catalog, name both. Then set each owned sequence above its column's highest value, and test foreign keys: one that fails becomes not validated.
10. salvage.doubtful(table_name text, key text, reason text) lists doubtful rows in the copy, at most 1 million. An encrypted database gets counts only: a tenant's row keys must not outlive its encryption key.
11. One branch becomes MAIN of the copy. The report lists the others.
12. Before the rename run M16-S4's checker over the copy. A problem there is exit code 3.
13. cli: `salvage <damaged> --to <new> [--branch main] [--config key=value] [--json]`. The report starts with "This is not a complete copy" when anything was lost. Then rows and tables saved, bad blocks per file, lost stretches and doubtful rows per table (counts, never keys), log gaps with seqs and times, what was left out or removed. Exit codes: 0 nothing lost, 1 saved with losses, 2 wrong use, 3 not possible.
14. Cargo.toml: mem_checker into the mem64 list. damage.md: salvage or restore, reading salvage.doubtful, why deleted rows can return, what to compare before using the copy.

Tests to write:
- prop_salvage.rs (property): random folders with branches, deletes, old versions, bulk commits and long values; damage 0 to 10 frames, cut or remove a file. Every row whose newest version is readable comes back unchanged, none that was never written. Every row that differs from the model is marked or lies behind a reported gap. Without damage: equal to the model, no mark. The source keeps its bytes.
- prop_salvage.rs: the manifest cut at each group; a footer, a top page or a header page destroyed.
- it_salvage.rs: a lost delete; a unique index with two rows; a foreign key without parent; a lost catalog row; sequences; roles; a child branch; an encrypted folder with a destroyed tenant, whose marker text is nowhere in the copy.
- mem_salvage.rs (memory): 1 GB in 3,000 segments inside 64 MB.
- it_salvage_cli.rs: every exit code; a target that is not empty, or inside the source; a full disk leaves only <new>.part.

Check: `cargo xtask check engine sql cli`, then `cargo xtask mem64 mem_checker`

Do not build: repair in place, guessing at a bad block, several branches in one copy.

Done when: no seed loses a readable row, invents one, or keeps quiet about a doubtful one.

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

## M16-S8 Operate it for a day

- **Kind:** Owner
- **Category:** Hands-on check
- **Stage:** 4
- **Runs after:** M16-S2, M16-S3, M16-S5, M16-S6, M16-S7, M16-S9

### Files

- Add: `docs/decisions/M16-S8.md`
- Change: `docs/runbooks/slow-queries.md`
- Change: `docs/runbooks/monitoring.md`
- Change: `docs/runbooks/damage.md`
- Change: `docs/runbooks/upgrade.md`
- Change: `docs/runbooks/running-out.md`
- Change: `docs/runbooks/install.md`

### How

1. Install the package you built and load data you can afford to lose.
2. Cause one trouble after the other: a slow query, a wrong setting, a full disk, a damaged block, a hard kill, an interrupted upgrade.
3. For each, use only the runbook. Do not ask Claude.
4. Note every place where you had to guess.
5. Paste the prompt. It records the day and puts your corrections into the runbooks.

### Why

On the real day there is no time to find out how the tools work, or that a runbook leaves out a step. This is the cheapest day to learn both.

### Impact

You have seen each trouble once and ended it with the written steps. The runbooks hold your corrections, and M17 can rely on the server. Green tier: documents only.

### Owner checklist

- [ ] Build and install: `bash packaging/build.sh && bash packaging/smoke.sh dist`, unpack the archive from `dist/` and put its program on your path. `offshootdb --version` shows today's commit and level 1.
- [ ] Make a small disk that can be filled without harm. On a Mac: `mkdir -p ~/ops && hdiutil create -size 3g -fs APFS -volname ops ~/ops/disk.dmg && hdiutil attach ~/ops/disk.dmg`. It appears as `/Volumes/ops`.
- [ ] Prepare the folder: `mkdir /Volumes/ops/data && printf '[experimental]\nserver = true\n[health]\nport = 8008\n[logging]\nslow_query_millis = 200\n' > /Volumes/ops/data/config.toml && printf 'ops-pass-1' > ~/ops/pw && chmod 600 ~/ops/pw`. Start it in window S: `offshootdb serve --data-dir /Volumes/ops/data --init-password-file ~/ops/pw 2>> ~/ops/server.log`.
- [ ] Load data: `python3 -c "import os; [print(i, i % 1000, os.urandom(100).hex(), sep='\t') for i in range(2000000)]" > ~/ops/rows.tsv`. In window A: `psql "host=127.0.0.1 user=postgres dbname=postgres"`, then `CREATE TABLE big (id int PRIMARY KEY, grp int, note text);`, `\copy big from '~/ops/rows.tsv'`, then a second table `spare` with the same columns and the same `\copy`, and `CREATE INDEX ON big (grp);`. If psql does not find the file, write its full path.
- [ ] Slow query: `SELECT count(*) FROM big WHERE note LIKE '%find-me-77%';`. Then `SELECT run_micros, rows_read, statement, plan FROM sys.slow_queries ORDER BY finished_at DESC LIMIT 1;`. Good result: it is there with 2,000,000 rows read, the text shows `$1` and not `find-me-77`. `grep -c find-me-77 ~/ops/server.log` prints 0. Follow `slow-queries.md` to its end for this statement.
- [ ] Waiting: in A `BEGIN; UPDATE big SET grp = 0 WHERE id = 1;`. In B the same UPDATE, which hangs. In C `SELECT pid, state, blocked_by FROM sys.sessions;`. Good result: B is `waiting` and `blocked_by` is A's pid. `ROLLBACK;` in A.
- [ ] A setting while it runs: change `slow_query_millis` to 50 in `config.toml`, then `SELECT * FROM settings_reload();`. It says that this key was applied now. Add a line `nonsense = 1` under `[logging]` and call it again. It must be an error that names the key, and `SELECT value FROM sys.settings WHERE key = 'logging.slow_query_millis';` still says 50. Remove the line.
- [ ] Probes: `curl -i localhost:8008/healthz`, `curl -i localhost:8008/healthz/ready` and `curl -s localhost:8008/metrics | head -40`. Two times 200, then numbers. `curl -s localhost:8008/metrics | grep -ci offshoot` prints 0.
- [ ] Fill the disk: `dd if=/dev/urandom of=/Volumes/ops/ballast bs=1m`, which ends with "No space left". Then in A `INSERT INTO big VALUES (-1, 0, 'x');`. Good result: a disk full error, `SELECT count(*) FROM big;` still works, `/healthz` says 200, `/healthz/ready` says 503, and `SELECT * FROM sys.health;` says what to do.
- [ ] Restart on the full disk: `pkill -9 offshootdb`, then the start command again without the password file. Good result: it starts. `DROP TABLE spare;` works. Now `rm /Volumes/ops/ballast`. Within a minute, without a restart, the INSERT works.
- [ ] Kill it under load: `for i in $(seq 1 200000); do echo "INSERT INTO acks VALUES ($i);"; done > ~/ops/load.sql`, create `acks (i int PRIMARY KEY)`, then `PGPASSWORD=ops-pass-1 psql "host=127.0.0.1 user=postgres dbname=postgres" -f ~/ops/load.sql > ~/ops/acks.txt`. After ten seconds `pkill -9 offshootdb`. Start it again. `SELECT count(*) FROM acks;` equals `grep -c 'INSERT 0 1' ~/ops/acks.txt`, or is one higher. Never lower.
- [ ] A second copy for later: stop the server with Ctrl-C and `cp -R /Volumes/ops/data ~/ops/drill`.
- [ ] Damage one block: `cp -R /Volumes/ops/data ~/ops/copy`, then `offshootdb check ~/ops/copy; echo $?` prints 0 problems and 0. Then `F=~/ops/copy/seg/$(ls -S ~/ops/copy/seg | head -1); printf '\xff\xff\xff\xff' | dd of=$F bs=1 seek=1000000 conv=notrunc` and check again. Good result: exit code 1, that file, an offset at most about 70,000 below 1,000,000, where the damaged block begins. Run it once more: it says the same, and `ls -l` shows that no file changed.
- [ ] Save what is left, with `damage.md` only: `offshootdb salvage ~/ops/copy --to ~/ops/saved`. Good result: exit code 1 and "This is not a complete copy" with counts. Copy `config.toml` into the new folder, start it with `--config server.port=5434 --config health.port=0`, count the rows of `big` and compare: 2,000,000 less the missing ones it reported. Look at `salvage.doubtful`. If the report names no user table, the block belonged to the dropped table: take a new copy and the next file from `ls -S`.
- [ ] An older program's folder: `git worktree add ../older <commit of the M12 merge>`, build the program there, make a small folder with it, stop it, copy the folder, and open the copy with today's program. Good result: all rows are there. Then `offshootdb upgrade <copy>` says level 1 and nothing to do.
- [ ] An interrupted upgrade, on that second copy only: `cargo run --release -p engine --example upgrade_drill -- ~/ops/drill`, press Ctrl-C after five seconds. `offshootdb serve --data-dir ~/ops/drill` must refuse and say why. Run the drill again: it goes on and finishes. The ordinary program must now refuse the folder as made by a newer version.
- [ ] As a service, on a Linux machine you may throw away: follow `install.md` from its first line. `systemctl status` says running, `systemd-analyze security` gives you a list to read, and after `kill -9` of the process the service comes back. Then the container, with a read-only root.
- [ ] Read the whole of `~/ops/server.log` from this day. Could you tell the story of the day from it? Note lines that say nothing and moments without a line.
- [ ] Clean up: `hdiutil detach /Volumes/ops`, delete `~/ops`, `git worktree remove ../older`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M16-S8 of docs/development-plan/M16-operations.md.

Read first: docs/development-plan/00-contracts.md A10, B15, B25 and C4; docs/development-plan/M16-operations.md, the owner checklist of M16-S8; docs/decisions/README.md; the six runbooks in the list below.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Commit, machine and system, Linux machine used: ____
- Package built and smoke test passed (yes or no): ____
- Slow query found, value hidden in view and log (yes or no, yes or no): ____
- Waiting session named its blocker (yes or no): ____
- Live setting applied, wrong key refused and nothing changed (yes or no, yes or no): ____
- Full disk: what INSERT said; reads worked; the two probe codes: ____
- Started on the full disk, DROP TABLE worked, writes came back without a restart (three times yes or no): ____
- kill -9 under load: acknowledged rows and rows found: ____
- check on the damaged copy: exit code, file and offset: ____
- salvage: rows saved, rows missing, doubtful rows, exit code: ____
- Older folder opened with all rows (yes or no): ____
- Interrupted upgrade: refused, went on, then refused by the ordinary program (three times yes or no): ____
- Service and container (yes or no, yes or no), and what systemd-analyze said in one line: ____
- For each runbook, the places where you had to guess: ____
- Exact text corrections for the runbooks, by file, or "none": ____
- Log lines that were missing or useless: ____
- Decision on signing and on when packages may be given to others: ____
- Verdict (accept M16, or send back with slice ids): ____

Goal: Record the day and put the owner's corrections into the runbooks. This slice is documents only. You record; you do not repair or judge.

If a blank is empty, stop and ask for it. Never fill one in, never run a drill in the owner's place, and never write a number that is not in the blanks.

Files:
  - Add docs/decisions/M16-S8.md
  - Change docs/runbooks/slow-queries.md, docs/runbooks/monitoring.md, docs/runbooks/damage.md, docs/runbooks/upgrade.md, docs/runbooks/running-out.md, docs/runbooks/install.md

Steps:
1. docs/decisions/M16-S8.md in the format of docs/decisions/README.md: a table with each drill, the result the checklist expects and the result given, in the owner's words; then the verdict, who decided and when.
2. Mark each result that differs as "differs", with the slice that owns the behaviour (M16-S2 to M16-S7 or M16-S9) and the exact steps to repeat it. Do not explain it away.
3. If fewer rows were found than acknowledged, if check missed the damage or changed a file, if salvage kept quiet about missing rows, or if a value was visible in a view or the log: write "M16 is not accepted" at the top, whatever the verdict says, and list what has to be repeated after the repair.
4. Put the exact text corrections into the runbooks word for word, nothing else. If one contradicts what the program's help text says, stop and show both.
5. For each place where the owner had to guess and gave no correction, add a line to a list "Open in the runbooks" in the decision file. Do not invent the missing step.
6. List missing or useless log lines as suggestions with the slice that would change them.
7. Record the decision on signing and giving packages away as it stands. Publish nothing, sign nothing.

Check: none (documents only)

Do not build: code, new runbooks, changes to the design documents.

Done when: every blank appears in the decision file with the owner's words, each difference has a slice and steps to repeat it, and the runbooks changed only where the owner said so.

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

After every slice has merged, the owner does these by hand, from the repository root. M16-S8 already covers a day of operation, so these look at the edges.

- **All tests:** `cargo xtask check base env engine sql server cli --sim fulldisk --fuzz http_head,manifest_file`, then `cargo xtask check engine --sim upgrade`. Both end with `CHECK PASSED`. Read the lists of skipped tests.
- **More crashes:** `cargo xtask sim fulldisk --seeds 20000` and `cargo xtask sim upgrade --seeds 5000`, left running while you do something else. No failure.
- **A check of the running server:** with writers at work run `SELECT check_start('full');`, then `SELECT * FROM check_status();` until it has ended. It reports 0 problems, the writers were not held up, and `offshootdb check` on the same folder says that a server uses it and exits with 3.
- **Every value hidden:** set `statement_text = "masked"`, run a dozen statements of your own application with values you would recognise, then search `sys.slow_queries`, `sys.sessions` as another superuser, `/metrics` and the log file for them. None is there.
- **Break the checker on purpose:** on a scratch branch, take the comparison of min and max out of `crates/engine/src/checker/segments.rs` and run `cargo xtask check engine`. It must end with `CHECK FAILED`. Put it back, let `mask` in `crates/sql/src/sysviews/slowlog.rs` return its input, and run `cargo xtask check sql`. It must fail too. Throw the branch away.
- **Break the reserve on purpose:** on a scratch branch, let `reserve::wrap` in `crates/engine/src/reserve.rs` return the environment unchanged and run `cargo xtask sim fulldisk --seeds 200`. It must fail and print a seed. Throw the branch away.
- **The same build twice:** `cargo xtask linux bash packaging/build.sh --twice`. It prints one hash two times, or the difference that `packaging/README.md` already names.
- **The other processor:** start the workflow `package` by hand on GitHub. All three systems are green, and nothing was published.
