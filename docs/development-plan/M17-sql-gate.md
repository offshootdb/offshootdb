# M17 · SQL gate, Gate 3

**Goal:** Prove every milestone 3 row of the feature matrix on one commit, run BranchBench beside Neon and Dolt, and show honestly where the database stands against its rivals. Then decide whether vectors and search may be built on it.<br>
**Phase:** 3, SQL<br>
**Depends on:** M13, M14, M15, M16<br>
**Spec:** sections 3, 5 (all rows with milestone 3), 9 (Milestone 3 gate), 10 and 11; target T1<br>
**Switches:** none of its own. After a go, M17-S7 turns on by default `experimental.server`, `experimental.serializable`, `experimental.backup`, `experimental.row_security` and `experimental.branch_merge`<br>
**Reserved ids:** none<br>
**Goes live when:** the owner records a go at Gate 3 in M17-S6 and M17-S7 is merged. A public release is a separate decision of the owner.

**Before M17-S1, five things only the owner can do.** The first can take weeks, so begin it while M13 to M16 are being built. The answers go into the blanks of the M17-S1 prompt.

1. **Ask the authors of BranchBench for permission.** On 23 December 2026 the repository at `https://github.com/ElaineAng/db-fork` had no licence file. Without one, nobody has a clear right to run or change it. Ask them to add a licence, or to allow you in writing to run it, add an adapter and publish results. Without a yes, M17-S4 cannot start and Gate 3 cannot be decided.
2. **Choose the version.** That address now holds the second version (paper arXiv 2612.09305, December 2026): six agent workflows with checks for correctness. The first version (paper arXiv 2604.17180, April 2026) ends at commit `b0b7b04`. The plan uses the second at commit `22dda59ca82da43dc56a2461568fd52a914523a2`. The first has no documented way to add a database, so running it as well would be a slice of its own.
3. **Open a Neon account** with a monthly spending limit. The benchmark drives the hosted Neon only. Its adapter wants an organisation API key and keeps up to 18 computes of 2 units awake, so a run costs money.
4. **Read the licences of the rivals** that run as separate programs on the lab machine: ClickHouse, Valkey or Redis, LMDB, Dolt and Doltgres. None becomes part of the product.
5. **Read the licence of SQLite's sqllogictest files.** They offer several licences to choose from. Choose one that is not the GPL.

This file has one slice more than its brief. The comparison with other databases is split in two: M17-S5 (transactions and analytics) and M17-S8 (cached reads and the table of spec section 3). All runs must come from one commit, so merge nothing into `main` between the first and the last.

**One window.** Only M17-S6 needs a server. The runs are estimated at 88 hours, between 55 and 160, in window 3 (contracts A12). BranchBench is the least certain part, with about 22 of them. For some hours the same window has a second, virtual machine near Neon. Without the permission of item 1 nothing is rented.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M17-S1 | Scaffold: gate 3 runs | Build | 1 | none |
| M17-S2 | sqllogictest and PostgreSQL comparison at scale | Build | 2 | M17-S1 |
| M17-S3 | Isolation under load | Build | 2 | M17-S1 |
| M17-S4 | BranchBench for us, Neon and Dolt | Build | 2 | M17-S1 |
| M17-S5 | Section 3 table: transactions and analytics | Build | 2 | M17-S1 |
| M17-S8 | Section 3 table: cached reads and the whole table | Build | 2 | M17-S1 |
| M17-S9 | Script of window 3 | Build | 3 | M17-S2, M17-S3, M17-S4, M17-S5, M17-S8 |
| M17-S6 | Run Gate 3 and decide | Gate | 4 | M17-S9 |
| M17-S7 | Write the results and correct the later prompts | Build | 5 | M17-S6 |

## M17-S1 Scaffold: gate 3 runs

- **Kind:** Build
- **Category:** Benchmark tools
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `Cargo.lock`
- Change: `crates/bench/Cargo.toml`
- Change: `crates/bench/src/lib.rs`
- Change: `crates/bench/src/main.rs`
- Change: `crates/bench/src/runs.rs`
- Change: `crates/bench/src/record.rs`
- Change: `crates/bench/src/rivals/postgres.rs`
- Add: `crates/bench/src/gate3/mod.rs`
- Add: `crates/bench/src/gate3/server.rs`
- Add: `crates/bench/src/gate3/client.rs`
- Add: `crates/bench/src/gate3/matrix.rs`
- Add: `crates/bench/src/gate3/slt.rs`
- Add: `crates/bench/src/gate3/isolation.rs`
- Add: `crates/bench/src/gate3/branchbench.rs`
- Add: `crates/bench/src/gate3/oltp.rs`
- Add: `crates/bench/src/gate3/olap.rs`
- Add: `crates/bench/src/gate3/memory.rs`
- Add: `crates/bench/src/gate3/section3.rs`
- Add: `crates/bench/src/gate3/report.rs`
- Add: `crates/bench/tests/it_gate3_server.rs`
- Add: `crates/bench/tests/it_gate3_judge.rs`

### How

1. Record the owner's answers from the top of this file.
2. Write the part that starts our real server inside a memory limit, kills it, and reads its peak memory.
3. List every milestone 3 row of the spec with the command or run that proves it.
4. Write the judge now, before any number exists, with the spec's own words beside each limit.
5. Leave the measurements as stubs for five parallel slices.

### Why

At this gate the thing under test is the program a customer starts, not a library inside a test. And the limits have to be fixed before anyone has seen a result.

### Impact

Five slices can measure side by side, and none of them can move a limit. It unblocks M17-S2 to M17-S5 and M17-S8. Red tier: read `report.rs`, `matrix.rs` and `server.rs` in full, because a mistake there approves the wrong thing.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S1 of docs/development-plan/M17-sql-gate.md.

Answers from the owner (fill in before pasting). If one is empty, stop and ask.
- BranchBench: its authors allow us to run it, add an adapter and publish results (yes or no, how and when): ____
- BranchBench commit: ____
- Neon: region, spending limit set (yes or no): ____
- Allowed as separate programs on the lab machine, each with the licence you read: ClickHouse ____ ; Valkey or Redis ____ ; LMDB ____ ; Dolt and Doltgres ____
- SQLite's sqllogictest files, used under which of their licences: ____
- Answered by (GitHub login) and date: ____

Read first: docs/development-plan/00-contracts.md A1, A5, A8, B9 to B15, B22, B23, C2 and C6; DATABASE_SPEC.md 3, 5, 9 and 11; crates/bench/src/runs.rs, record.rs, measure.rs, gate2/job.rs, gate2/ours.rs, gate2/report.rs and rivals/postgres.rs; lab/machine/run-in-64m.sh; crates/cli/src/serve.rs; compat/lib.sh; crates/sql/src/sysviews/compaction.rs.

Goal: Build the frame of the gate 3 runs: our real server under a memory limit, the proofs, the judge.

Files:
  - Change Cargo.lock, crates/bench/Cargo.toml, crates/bench/src/lib.rs, crates/bench/src/main.rs, crates/bench/src/runs.rs, crates/bench/src/record.rs, crates/bench/src/rivals/postgres.rs
  - Add crates/bench/src/gate3/mod.rs, crates/bench/src/gate3/server.rs, crates/bench/src/gate3/client.rs, crates/bench/src/gate3/matrix.rs, crates/bench/src/gate3/slt.rs, crates/bench/src/gate3/isolation.rs, crates/bench/src/gate3/branchbench.rs, crates/bench/src/gate3/oltp.rs, crates/bench/src/gate3/olap.rs, crates/bench/src/gate3/memory.rs, crates/bench/src/gate3/section3.rs, crates/bench/src/gate3/report.rs
  - Add crates/bench/tests/it_gate3_server.rs, crates/bench/tests/it_gate3_judge.rs

Build:
1. docs/decisions/M17-S1.md records the answers. With a "no" for BranchBench, M17-S4 must wait: say so.
2. Cargo.toml: testkit as a dev-dependency only (contracts A1). gate3 needs the feature `rivals`, because the `postgres` crate is the client; without it each run is NotSupported("bench feature rivals"). record.rs, Better::of: "ratio" lower is better, "share" and "times" higher.
3. server.rs, complete. ServerSpec { dir, limit_mb: Option<u64>, config: Vec<(String, String)> }. OurServer::start runs `cargo build --release -p cli --target-dir target/gate3` once per process, then `serve --data-dir <dir>` with server.port=0, and reads the port from the ready line. With a limit it starts through `lab/machine/run-in-64m.sh --mb N --`. A new folder gets a random password in a 0600 file beside it. Settings other than server.*, experimental.*, encryption.*, backup.* and memory.total_bytes are refused: the gate judges the product as it ships. connect(branch: Option<&str>) uses "postgres@<branch>". kill() sends SIGKILL to the server itself, not the wrapper. stop() sends SIGTERM and returns ServerExit { code, peak_bytes, oom_kills } from the wrapper's last lines. An OOM kill is a result, not an error. Off Linux note "no memory limit".
4. rivals/postgres.rs: move starting and stopping into pub struct PgServer { start(dir, postgres_bin, limit_mb, tcp: bool, conf: &[(&str, &str)]), connect(database), stop }, and let the adapter use it. PROFILES and the adapter's behaviour stay as signed.
5. client.rs, complete, for both servers: ask(client, sql) -> Answer { Rows(Vec<Vec<Option<String>>>), Done(u64), Failed { state, text }, Lost } through simple_query; with_retry(client, tries, f) repeats a transaction on 40001 and 40P01 and returns how often; wait_idle(client, limit) waits until sys.compaction shows no running job and nothing waiting for 10 seconds.
6. matrix.rs, complete. MATRIX has one entry per row of spec section 5 whose milestone contains 3: the exact "Done when" text and its proof, a gate 3 run or commands. Commands: Joins: `cargo xtask mem64 mem_sql`. Wire protocol: compat/drivers/run.sh. ORM support: compat/sqlalchemy/run.sh, compat/django/run.sh, compat/prisma/run.sh; drizzle and nodeorms are run and shown, not judged. Backups: compat/backup/run.sh and `cargo xtask sim backup --seeds 20000`. Row-level security: `cargo test --release` with -- --include-ignored for it_rls_attacks, prop_rls_copy and it_rls_branches in sql and it_rls_wire in server, so that a hole marked as ignored fails the row. Keep or discard a branch: model_merge the same way, `cargo xtask sim merge --seeds 20000` and `cargo xtask mem64 mem_merge`. Seeds are new in each run. The run gate3-matrix executes them in turn, 6 hours at most each, keeps their output, and records matrix_<row> as 1 or 0. A command that reports skipped tests fails its row and names them.
7. report.rs, complete: judge(records). Constants beside the spec's words, which no argument or setting can change.
   - each MATRIX row by commands: 1 in every run.
   - "sqllogictest suite passes": slt_wrong, slt_unlisted, slt_missing and pgdiff_wrong are 0, pgdiff_cases >= 1,000,000 in every run.
   - "Isolation tests pass at each level": iso_violations, iso_lost and iso_broken are 0; per run at least 1,000,000 committed transactions at each of the three levels, 100 kills and 10 clock steps.
   - "BranchBench ... completed and compared with Neon and Dolt": bb_completed = 6 and bb_invariants_failed = 0 for "ours-64m" in every run; records of the same benchmark commit, scale and seeds exist for neon and for dolt or dolt_mysql. A rival that fails is a result.
   - T1: every gate3-slt, gate3-isolation and "ours-64m" record has t1_limit = 67,108,864, t1_swap = 0, t1_out_of_memory = 0.
   blocked: a missing record, gate_problems(), different commits or machines. Only a record of neon alone may come from another, also virtual, machine; name it. Runs for spec section 3 are shown under "Not judged".
8. runs.rs: gate3-matrix, gate3-slt, gate3-isolation, gate3-branchbench, gate3-oltp, gate3-olap, gate3-cached, and gate3, which holds the judge and prints the order of the others. Every loop over runs goes through progress::each_part. main.rs: `bench report` also prints section3::table when a file is from oltp, olap or cached.
9. Stubs: slt M17-S2, isolation M17-S3, branchbench M17-S4, oltp and olap M17-S5, memory and section3 M17-S8.

Tests to write:
- it_gate3_judge.rs, hand-made records: each condition at, just inside and just outside its limit; each blocked reason alone; a virtual machine is allowed for neon only; a bad section 3 number never fails the gate.
- same file: MATRIX equals the milestone 3 rows of DATABASE_SPEC.md, texts included.
- it_gate3_server.rs (integration): start, connect to main and a branch, kill, start again; a refused setting; on Linux a limit of 64 is read back.
- unit: a command that prints a skipped test gives 0.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals`

Do not build: any measurement.

Done when: `bench judge gate3` is right on every hand-made record, and each run names the slice it waits for.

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

## M17-S2 sqllogictest and PostgreSQL comparison at scale

- **Kind:** Build
- **Category:** Benchmark and tests
- **Stage:** 2
- **Runs after:** M17-S1

### Files

- Change: `crates/bench/src/gate3/slt.rs`
- Change: `compat/pgdiff/src/main.rs`
- Add: `lab/gate3/fetch-slt.sh`
- Add: `lab/gate3/slt-corpus.toml`
- Add: `lab/gate3/slt-skips.toml`
- Add: `crates/bench/tests/it_gate3_slt.rs`

### How

1. Fetch SQLite's public test files at one fixed version and check them against a stored hash.
2. Send every statement to our server and to a real PostgreSQL 18.
3. Sort each answer into passed, same as PostgreSQL, refused or wrong. Nothing is left out silently.
4. Give each test file an empty branch of its own, so many files run at once.
5. Add a million random queries compared with PostgreSQL.

### Why

Our own tests hold the cases we thought of. This public collection holds millions that others wrote, and PostgreSQL itself is the judge when the collection and PostgreSQL disagree.

### Impact

The SQL dialect row can be judged by a number of wrong answers instead of a feeling. It unblocks M17-S6. Amber tier: read `slt-skips.toml`. Each line there is a statement we refuse, and it needs your name before the gate.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S2 of docs/development-plan/M17-sql-gate.md.

Read first: docs/decisions/M17-S1.md (licence of the files); docs/development-plan/00-contracts.md A8, B9, B12 and C6; DATABASE_SPEC.md 5, 10 and 11; crates/bench/src/gate3/server.rs, client.rs and report.rs (final); crates/bench/src/rivals/postgres.rs; compat/pgdiff/README.md, differences.md and src/main.rs; the page "About Sqllogictest" at sqlite.org/sqllogictest.

Goal: Write the run `gate3-slt`: SQLite's public sqllogictest files and a million random queries, each answered by us and by PostgreSQL 18, with zero wrong answers as the aim and every refusal listed.

Files:
  - Change crates/bench/src/gate3/slt.rs, compat/pgdiff/src/main.rs
  - Add lab/gate3/fetch-slt.sh, lab/gate3/slt-corpus.toml, lab/gate3/slt-skips.toml
  - Add crates/bench/tests/it_gate3_slt.rs

Build:
1. fetch-slt.sh <datasets_dir>: downloads the source archive of one fixed check-in from sqlite.org/sqllogictest into <datasets_dir>/sqllogictest/ and keeps only test/ and the licence text. The archive may be packed anew by the server, so check the tree: the SHA-256 over the sorted lines "path sha256" of all files. A difference stops with exit code 1. slt-corpus.toml holds the check-in, the tree hash, the number of files, and licence, approved_by and approved_on from docs/decisions/M17-S1.md. No test file is committed.
2. Parser in slt.rs, strict, for the original format: `statement ok|error`, `query <types> <sort> [label]`, skipif and onlyif before a record, halt, hash-threshold, `----`, comments, results as values or as "N values hashing to <md5>". An unknown word is an error with file and line, never a skipped record. MD5 is about 60 lines; write it here with the RFC 1321 vectors and say that it guards nothing. A record is ours to run when its conditions hold for the engine name postgresql.
3. Rendering, the same for both servers, from the text of simple_query: null is NULL, an empty text is (empty), other characters outside space to ~ become @. Type I: t and f become 1 and 0, a number is cut to its whole part. Type R: printf "%.3f" of the f64. Type T: the text. Then nosort, rowsort or valuesort, then compare values or hash.
4. Each file starts empty: on our side a new branch from an empty main, on PostgreSQL a new database, both dropped afterwards. 8 files at once, one connection each. Our server runs inside 64 MB with default settings, PostgreSQL without a limit. statement_timeout is 120 seconds on both.
5. Each record of a file falls into exactly one class:
   - excluded: its conditions leave postgresql out. Counted by condition.
   - passed: ours is the result the file expects.
   - same_as_pg: ours differs from the file and equals PostgreSQL's answer, rows or SQLSTATE.
   - refused: ours is 0A000 and PostgreSQL gives rows or succeeds. It must be in slt-skips.toml with file, line, start of the statement, reason and a filled approved_by; otherwise it counts in slt_unlisted. An entry that no longer refuses is an error too.
   - both_fail: both give an error, with different SQLSTATEs. Shown with examples, not judged.
   - wrong: everything else, a timeout, XX000, a lost connection and a crash included.
   A nosort query without ORDER BY promises no order: compare it sorted and count it in slt_unordered. With ORDER BY another order is wrong, unless only rows with equal sort keys changed places: run such a query on both servers once more with every output column added to the end of ORDER BY, and let that decide.
6. If a statement that changes data was refused, later records of the file prove little: mark them "after a refusal" and count them as slt_missing. So a refusal cannot hide the rest of a file.
7. slt_text_differs counts answers that agree after rendering but whose raw text differs from PostgreSQL's, with 20 examples in a file. Shown, not judged. The owner reads them.
8. Each wrong record goes to <work_dir>/gate3/slt/wrong/<n>.sql with the statements before it that it needs, both answers, file and line. The run goes on and never stops at the first.
9. Random part: compat/pgdiff gains `random --seed S --count N --jobs J --report <file>`, which writes JSON { seed, cases, wrong, known, scripts }. The gate starts it with 1,000,000 cases per run from a new seed and turns the file into pgdiff_cases, pgdiff_wrong and pgdiff_known. Existing arguments keep their meaning.
10. --scale limits the number of files, for tests only; a limited record says so and slt_missing counts the rest. Write progress after each file, so that a run can go on after a stop on the same commit.
11. When a full comparison shows a fault, touch no product code. A 0A000 goes into the skip list; anything else stays wrong. Report file, statement and the slice that owns the cause.

Tests to write:
- it_gate3_slt.rs, on small files written by the test: each directive; an unknown word; a hash of 9 values; each sort mode; each class of step 5; a refusal in the middle of a file; an entry in the skip list that is out of date.
- unit: rendering of null, empty text, 1.0005, -0.0, 7.9 as I, t as I, non-ASCII text.
- it_gate3_slt.rs, ignored with "needs PostgreSQL 18": one record planted wrong (the server gets `a + 1` where the file says `a`) gives slt_wrong = 1 and a script that repeats it.
- it_gate3_slt.rs: the pgdiff report file of a run with 200 cases is read back.

Check: `cargo xtask check bench`, then `PG18_BIN=<folder> cargo test -p bench --features rivals --test it_gate3_slt -- --include-ignored`

Do not build: fixes in crates/sql, changes to differences.md or to report.rs, a claim that the suite passes. approved_by stays empty for the owner.

Done when: every record of the files falls into exactly one class, the planted error is found, and the counts add up to the number of records in the files.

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

## M17-S3 Isolation under load

- **Kind:** Build
- **Category:** Tests
- **Stage:** 2
- **Runs after:** M17-S1

### Files

- Change: `crates/bench/src/gate3/isolation.rs`
- Add: `crates/bench/examples/check_history.rs`
- Add: `lab/gate3/clock-steps.sh`
- Add: `lab/gate3/tests/clock-steps.sh`
- Add: `crates/bench/tests/it_gate3_isolation.rs`

### How

1. Let many clients run random transactions against the real server and write down everything they saw.
2. Give each list to the separate checker of M12, which looks for an order that explains it.
3. Kill the server again and again, and change the machine's clock, while this goes on.
4. Check after each restart that no confirmed commit is missing.
5. Show in every run that the checker still finds a planted mistake.

### Why

Isolation faults appear once in a million transactions, under load, near a crash. The tests in CI are too short to meet them.

### Impact

The Transactions row is judged on millions of transactions through the real protocol. It unblocks M17-S6. Red tier: a checker that is fed wrongly would approve broken isolation. Also read the clock script, because it runs as root.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S3 of docs/development-plan/M17-sql-gate.md.

Read first: docs/development-plan/00-contracts.md A1, A3, A8, B8, B10 and C6; DATABASE_SPEC.md 5 (Transactions) and 10; docs/decisions/M12-S3.md; crates/testkit/src/history.rs; crates/sql/tests/it_sql_histories.rs and it_isolation.rs; crates/bench/src/gate3/server.rs, client.rs and report.rs (final); docs/development-plan/M13-system-tables-orms.md, slice M13-S10 (run_changes).

Goal: Write the run `gate3-isolation`: long random histories at READ COMMITTED, REPEATABLE READ and SERIALIZABLE against the real server in 64 MB, with kills and clock changes, judged by testkit::history.

Files:
  - Change crates/bench/src/gate3/isolation.rs
  - Add crates/bench/examples/check_history.rs
  - Add lab/gate3/clock-steps.sh, lab/gate3/tests/clock-steps.sh
  - Add crates/bench/tests/it_gate3_isolation.rs

Build:
1. testkit is only a dev-dependency (contracts A1), so the judge is a program of its own: the example check_history <file> reads a history, calls testkit::history::check and exits 0, or 1 with the shortest cycle. The run builds it once and starts it for each history. File format: a first line with level, seed and round, then one line per transaction: id, session, began, ended (nanoseconds of the client's Instant), outcome, operations. Every number is checked when read.
2. Tables per round: h (k int primary key, grp int, v bigint, note text) with an index on grp, 60 keys, half of them present at the start. A round is 2,000 transactions of one level from 16 connections, each with 1 to 6 operations out of: read a key; read a range of k; read all rows of one grp (that is a range over the keys of the group: k = grp x 10 + n); update v to a value never used before; insert a missing key. No deletes, because the checker cannot name the version a missing row had; say so in the file. In a third of the rounds note is 2 KB, so scans leave the cache.
3. Half of the rounds run on a new branch "iso-<round>", and two rounds on different branches overlap in time. The branch is dropped afterwards.
4. Commit order. Each transaction sets SET LOCAL commit.run = 'iso-<round>' and commit.actor = its id. After the round read run_changes('iso-<round>') on its branch: a transaction with rows there is Committed(sequence number). Then: acknowledged and writing, but absent, is iso_lost. Absent after an unknown outcome (08007 or a broken connection) is Aborted; present is Committed. A client error 40001 or 40P01 but present is iso_broken. A transaction that wrote nothing gets the highest sequence number among the values it read, which is used for nothing but the format. The keys in run_changes must equal the keys the client wrote.
5. Side checks in the same server, all the time; a break counts in iso_broken:
   - transfers between 100 accounts: sums read at REPEATABLE READ and SERIALIZABLE never change.
   - UPDATE n = n + 1 at READ COMMITTED by 8 sessions: the end equals the acknowledged updates, plus at most those with unknown outcome.
   - two doctors, one must stay on duty, at SERIALIZABLE: never none.
   - a job table with FOR UPDATE SKIP LOCKED: each job done once.
6. Faults: SIGKILL of the server every 20 to 90 seconds (seeded), start again on the same folder, clients reconnect; one statement in 500 is cancelled; one connection in 300 transactions is dropped without a goodbye; one session in 20 sets lock_timeout to 50 milliseconds. A server that does not start again ends the run with iso_broken and keeps the folder.
7. Memory: the 64 MB limit in all runs.
8. Clock: clock-steps.sh (bash, root, Linux; --dry-run) turns time synchronisation off, notes wall and monotonic time, then every 60 seconds steps the clock by a random amount between -3,600 and +3,600 seconds, away from the true time by at most one hour. A trap on every exit restores the time from the monotonic reference and turns synchronisation on. The script of window 3 starts it beside the run. The run never needs root: once per second it compares SystemTime with Instant and counts a jump of over 5 seconds in iso_clock_steps.
9. Planted mistakes: before the first round of each level, take one good history of a serial client and change copies of it: a read returns the older value, a range misses a row that was there, two transactions both read a value and both overwrite it. The checker must refuse each at the levels that forbid it. If it accepts one, the run ends with an error.
10. Metrics per level: iso_txns (committed), iso_violations, iso_retries (unit ratio), iso_rate. Per run: iso_lost, iso_broken, iso_kills, iso_clock_steps, and t1_*. Default: 1,100,000 committed transactions per level, --scale sets the number. After a finding note where the history, the server's log and the folder are, write the record and stop. Never start again on a clean folder to get a good result.

Tests to write:
- it_gate3_isolation.rs (integration, without a limit): 10 rounds per level with 200 transactions and 3 kills find nothing and give every metric.
- same file: rounds run at REPEATABLE READ and labelled SERIALIZABLE give a violation within 200 rounds; one removed row of run_changes gives iso_lost = 1.
- unit: the file format round-trips; a cut line is an error; a jump of the clock is counted once.
- lab/gate3/tests/clock-steps.sh with fake date and timedatectl: --dry-run changes nothing, the drift never passes one hour, the trap restores after a kill. it_gate3_isolation.rs runs it, and shellcheck when present.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate3_isolation`

Do not build: changes to the checker, the server or report.rs; a repair of a fault that is found. Do not run clock-steps.sh for real.

Done when: the wrong level is caught, a missing commit is caught, and a short run with kills is clean.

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

## M17-S4 BranchBench for us, Neon and Dolt

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M17-S1

### Files

- Change: `crates/bench/src/gate3/branchbench.rs`
- Add: `lab/branchbench/README.md`
- Add: `lab/branchbench/setup.sh`
- Add: `lab/branchbench/run.sh`
- Add: `lab/branchbench/ours/__init__.py`
- Add: `lab/branchbench/ours/adapter.py`
- Add: `lab/branchbench/ours/connector.py`
- Add: `lab/branchbench/ours/system.json`
- Add: `lab/branchbench/ours/README.md`
- Add: `lab/branchbench/tests/test_adapter.py`
- Add: `lab/rivals/branchbench.md`
- Add: `crates/bench/tests/it_gate3_branchbench.rs`

### How

1. Fetch the benchmark at one fixed commit, outside our repository, and change nothing in it.
2. Write an adapter that maps its branch operations to our SQL functions, and mark honestly which of them are our own primitives.
3. Run its six workflows on us, on Doltgres and Dolt in their containers, and on hosted Neon.
4. Run us twice: in 64 MB, and with the memory the rivals get.
5. Turn its result files into our records.

### Why

This is the workload the database is meant to be best at, measured with a tool that others wrote. The spec makes it part of the gate.

### Impact

The gate's BranchBench condition can be measured with one command per system. It unblocks M17-S6. Amber tier: read the adapter. A shortcut there would count as cheating even if nobody meant it.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S4 of docs/development-plan/M17-sql-gate.md.

Read first: docs/decisions/M17-S1.md: without the authors' permission and a commit, stop. Then docs/development-plan/00-contracts.md A8, B7, B10, B14 and C6; DATABASE_SPEC.md 3, 9 (Milestone 3 gate) and 11; crates/bench/src/gate3/server.rs and report.rs (final); docs/branch-merge.md and crates/sql/src/mergefn.rs (branch_diff, branch_schema_diff, branch_merge); in the clone that setup.sh makes: README.md, CONTRIBUTING.md, guides/, dblib/db_api.py, dblib/connector.py, dblib/systems/dolt/ and dblib/systems/neon/ (copy nothing).

Goal: Write the run `gate3-branchbench`: BranchBench, unchanged, on us, Dolt and Neon, through our own adapter.

Files:
  - Change crates/bench/src/gate3/branchbench.rs
  - Add lab/branchbench/README.md, lab/branchbench/setup.sh, lab/branchbench/run.sh, lab/branchbench/ours/__init__.py, lab/branchbench/ours/adapter.py, lab/branchbench/ours/connector.py, lab/branchbench/ours/system.json, lab/branchbench/ours/README.md, lab/branchbench/tests/test_adapter.py
  - Add lab/rivals/branchbench.md, crates/bench/tests/it_gate3_branchbench.rs

Build:
1. setup.sh: clone the commit into <work_dir>/branchbench, check it with git rev-parse, `uv sync --frozen`, and link lab/branchbench/ours to dblib/systems/ours. Its registry finds the folder. run.sh refuses to start when git status in the clone shows anything but the link. Nothing of the clone enters our repository. If an interface below differs from the clone, the clone is right: note it.
2. connector.py, a Connector named `ours`: host, port, password and data folder come from OURS_HOST, OURS_PORT, OURS_PASSWORD, OURS_DATA_DIR. The server has one database, so provision() starts from an empty main: it drops every branch and every object the benchmark made, and refuses a server that holds other tables. load() uses psql. version() is `SHOW server_version` plus our commit. Check identifiers before use.
3. adapter.py, a DBToolSuite on psycopg 3 with autocommit. One connection switches with SET branch. A table bb_refs on main maps the benchmark's names to physical branches, because a branch cannot be renamed; bb_commits holds the log. IMPLEMENTATION says what is true:
   - branch, delete: native (branch_create, branch_drop). A branch from a commit starts at the commit's own branch.
   - commit: native: branch_create('c-<id>', <branch>) keeps that moment as a branch nobody writes to.
   - diff: branch_diff between the two.
   - merge: branch_fast_forward when the target has not moved (native). Else composed: branch_merge(target, source) once to see the conflicts, then again with one choice per token for "ours", "theirs" or the resolver's rows. It moves rows only, so new tables and columns that branch_schema_diff shows are first made on the target, as docs/branch-merge.md tells users; any other schema difference fails as a schema conflict. A merge into the source's own descendant is refused (55000): do as its hint says, a new branch from the source, merge the target into it, point the name there. The answer reports fast_forward, conflicts, conflict_tables.
   - rebase: composed: the same steps with a new branch from onto.
   - reset: composed: a new branch from the commit, then the name points to it, then the old one is dropped.
   - revert: simulated: branch_diff between the commit and the one before it, applied backwards by SQL in one transaction.
   Leave out what we cannot do; the benchmark then says UNSUPPORTED. Never change a workload, hide an error or cache an answer.
   _storage_bytes sums the files of OURS_DATA_DIR; STORAGE_SCOPE is "server".
4. delete also drops commit branches that no name needs any more, as a user would have to. ours/README.md explains each mapping and its cost to a reader who suspects us.
5. run.sh <scenario> <backend> <seed> <outdir>: copies the scenario's full configuration (never _mini) with its seed line replaced, as scripts/run_macrobench.sh does, and starts `python -m macrobench.runner` the same way for every backend. dolt and dolt_mysql start and stop through dblib.systems.lifecycle with the images the clone pins, data folders on the lab drive and no memory limit. For neon it needs NEON_API_KEY_ORG and NEON_REGION from the environment, never prints the key, and deletes the Neon project on every exit.
6. branchbench.rs: BB_BACKENDS (default ours,dolt,dolt_mysql; neon alone on the machine near Neon) times six scenarios times --runs seeds. Ours runs as "ours-64m" (limit 64 MB, default settings) and "ours-8g" (limit 8,192 MB, memory.total_bytes 8 GB). The order of systems changes from run to run. Records name the clone's commit, configuration hash and images.
7. Metrics from <run_id>_e2e_stats.json and the Parquet file: bb_completed (scenarios with status "completed", nothing unsupported and every invariant passed), bb_invariants_failed, bb_failed_ops, bb_seconds_<scenario>, bb_storage_<scenario>, and latency per kind of operation: branch, connect, commit, merge, read, write. A scenario that hit the time limit is "interrupted", not a slow success. Unknown fields are errors.
8. Shown, not judged: once with DBFORK_NATIVE_ONLY=1 for all systems; scripts/run_micro_verbs.sh with its defaults for ours-64m, dolt and dolt_mysql; the single-thread latency script for reads at 1, 16, 128 and 1,024 branches.
9. lab/rivals/branchbench.md, first line "Status: not signed": versions, every setting that differs from the clone's default and why (aim: none), where driver and server of each system run, the round trip time to Neon as the run measures it, and "Where this may be unfair to the rival": Neon answers over a network, Dolt gets no memory limit, we wrote our own adapter.

Tests to write:
- test_adapter.py, against a server started by the test: each operation once with rows compared; a merge with a conflict for each policy; reset and rebase leave the old name's rows as expected; an unsupported call says so. Also run the clone's tests/test_systems.py.
- it_gate3_branchbench.rs: result files written by the test give the right metrics; an interrupted, unsupported or failed-invariant run is not completed; an unknown field is an error; a neon record needs the round trip time.

Check: `cargo xtask check bench`, then `lab/branchbench/setup.sh && uv run --project <work_dir>/branchbench python -m pytest lab/branchbench/tests`, then one scenario by hand with the clone's _mini configuration for ours and dolt

Do not build: the benchmark's first version, a change to its rules, SQL that we lack. If a workflow needs missing SQL, report statement, SQLSTATE and scenario.

Done when: the mini run of one scenario completes for ours and dolt with every invariant checked, and the clone is unchanged but for one link.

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

## M17-S5 Section 3 table: transactions and analytics

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M17-S1

### Files

- Change: `crates/bench/src/gate3/oltp.rs`
- Change: `crates/bench/src/gate3/olap.rs`
- Add: `lab/gate3/olap/clickhouse/`
- Add: `lab/gate3/olap/duckdb/`
- Add: `lab/rivals/transactions-analytics.md`
- Add: `crates/bench/tests/it_gate3_oltp.rs`
- Add: `crates/bench/tests/it_gate3_olap.rs`

### How

1. Run a shop's daily transactions against us and PostgreSQL 18, with equal memory, on the same drive.
2. Raise the load step by step until each of them can no longer keep up.
3. Run 22 analytical queries against us, DuckDB and ClickHouse.
4. Check that the books balance and that all systems give the same answers.
5. Write each rival's settings down before the first comparison.

### Why

Spec section 3 says where the database should win and where it should not. Those claims need numbers before anyone repeats them, and the lost rows matter as much as the won ones.

### Impact

Two of the six rows of spec section 3 have a measured answer. It unblocks M17-S6. Amber tier: read `lab/rivals/transactions-analytics.md`, above all its last section.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S5 of docs/development-plan/M17-sql-gate.md.

Read first: docs/decisions/M17-S1.md (is ClickHouse allowed); docs/development-plan/00-contracts.md A8, B9, B10 and C6; DATABASE_SPEC.md 3 and 11; crates/bench/src/gate3/server.rs, client.rs and report.rs (final); crates/bench/src/measure.rs, rivals/postgres.rs and rivals/duckdb.rs; lab/rivals/postgres.md and lab/rivals/duckdb.md; crates/datagen/src/trade.rs; crates/sql/tests/trade/ (schema.sql, q01.sql to q22.sql).

Goal: Write the runs `gate3-oltp` and `gate3-olap` for two rows of spec section 3: "Everyday transactions", PostgreSQL, "Match or beat", and "Large analytical scans, CPU only", DuckDB and ClickHouse, "Within 2-3x". They are shown at the gate and never judged. Where a choice could favour us, choose against us and record it.

Files:
  - Change crates/bench/src/gate3/oltp.rs, crates/bench/src/gate3/olap.rs
  - Add lab/gate3/olap/clickhouse/, lab/gate3/olap/duckdb/
  - Add lab/rivals/transactions-analytics.md, crates/bench/tests/it_gate3_oltp.rs, crates/bench/tests/it_gate3_olap.rs

Build:
Transactions (oltp.rs)
1. Nine tables and five transactions in the shape of TPC-C, all SQL written here from its public description: new order 45%, payment 43%, order status 4%, delivery 4%, stock level 4%, uneven customers and items, 1% of new orders rolled back. Every file and report says: derived from TPC-C, not comparable with published TPC-C results. --scale is the number of warehouses, default 100.
2. Load both through COPY from one seeded generator, then keys, indexes and foreign keys. PostgreSQL: VACUUM (FREEZE, ANALYZE), CHECKPOINT. Ours: ANALYZE, then client::wait_idle. Run one system at a time.
3. Equal terms: TCP on 127.0.0.1 without TLS, prepared statements, READ COMMITTED, a durable commit for each transaction (fsync, full_page_writes and synchronous_commit on), one memory limit for the whole server through the cgroup: 4,096 MB, where memory.total_bytes is 4 GB less 5% and shared_buffers 1 GB. The kernel's page cache counts inside PostgreSQL's limit, as it does in life.
4. measure::open_loop with 32 connections, 60 seconds of warm-up and 180 seconds per step. The rate starts at 500 transactions per second and grows by 1.4 until saturated. A transaction that gets 40001 or 40P01 is repeated at once, up to 20 times, and its time counts from when it was first due. oltp_max: the highest rate each system kept up with. oltp_txn: latency of both at one common rate, 70% of the lower of the two maxima. Also latency per kind of transaction, repeats, bytes written to the drive per transaction, size at the end.
5. After every step check on both: district totals equal the warehouse total, order numbers have no gap, the number of order lines equals the sum stored in the orders, and every acknowledged new order is there. A break is an error, not a result.
6. Small memory, shown apart: ours at 64 MB; PostgreSQL at the lowest of 64, 96, 128, 192 and 256 MB in which it survives with shared_buffers at 25% (first run finds it), both at 10 warehouses. SERIALIZABLE for both once, at 4,096 MB.
Analytics (olap.rs)
7. datagen's trade data, --scale 10 by default, the 22 queries. Ours through the server, limit 16,384 MB. DuckDB in a child process with memory_limit and the same cgroup limit. ClickHouse from its official packages, server on 127.0.0.1, MergeTree tables ordered by our primary keys, timed with `clickhouse client --time`. If the owner did not allow ClickHouse, leave it out and say so in the record.
8. Each rival gets the query text unchanged where it accepts it. A needed rewrite goes into lab/gate3/olap/<system>/qNN.sql with a first line saying why; it must ask the same question. A query a system cannot run is "not run" with its error, for us too.
9. Per query and system: one cold run after drop-caches, then 5 warm ones; the median counts. Threads: every core, and one. Our plans use one thread per query; the record says so beside each ratio, because it is the main reason to expect losses.
10. Answers: all systems must agree, decimals exactly, averages within 1e-9 relative. A disagreement ends the run with the query's name. olap_ratio_qNN is ours divided by the faster rival. olap_ratio_all is the geometric mean over queries that all ran; name the others beside it.
11. lab/rivals/transactions-analytics.md, first line "Status: not signed": every setting of PostgreSQL, DuckDB and ClickHouse that differs from the default, with reason and a link to its own documentation, what was rejected, and "Where this may be unfair to the rival". No measured number.
12. Free space, seeds, dropped caches and removal of work folders as in crates/bench/src/gate2/load.rs.

Tests to write:
- it_gate3_oltp.rs (integration; the PostgreSQL half needs PG18_BIN): 1 warehouse, 2 steps of 3 seconds on both sides, every metric present, books balance; a deleted order line behind the run's back is found.
- unit: the mix over 100,000 draws; the common rate from two maxima; a transaction that is repeated counts from its first due time (manual clock).
- it_gate3_olap.rs: scale 0.01, ours and DuckDB agree on all 22; a changed answer ends the run; "not run" leaves a query out of the mean.
- unit: every setting in the code appears in transactions-analytics.md.

Check: `cargo xtask check bench`, then `PG18_BIN=<folder> cargo test -p bench --features rivals --test it_gate3_oltp --test it_gate3_olap -- --include-ignored`

Do not build: tuning of our planner or server, cached reads and the common table (M17-S8), a verdict. Report what is slow with the slice that owns it.

Done when: both runs give every metric on small data, wrong books and wrong answers stop them, and each rival setting has a reason.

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

## M17-S8 Section 3 table: cached reads and the whole table

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M17-S1

### Files

- Change: `crates/bench/src/gate3/memory.rs`
- Change: `crates/bench/src/gate3/section3.rs`
- Add: `lab/gate3/lmdb_reads.c`
- Add: `lab/rivals/cached.md`
- Add: `crates/bench/tests/it_gate3_cached.rs`
- Add: `crates/bench/tests/it_gate3_section3.rs`

### How

1. Put a gigabyte of small rows into memory in each system.
2. Compare library with library (LMDB) and server with server (Valkey or Redis), never across.
3. Print the six rows of spec section 3 from the results of all runs, with won, lost or not measured.
4. Put the lost rows first.

### Why

This is the row the spec expects us to lose. Measuring it shows how much, and stops anyone from claiming more later.

### Impact

All six rows of spec section 3 appear in one table that is made from result files, never typed. It unblocks M17-S6. Green tier: a measuring tool and a report.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S8 of docs/development-plan/M17-sql-gate.md.

Read first: docs/decisions/M17-S1.md (are LMDB and Valkey or Redis allowed, and which); docs/development-plan/00-contracts.md A2, A8, B5, B6 and C6; DATABASE_SPEC.md 3 and 11; crates/bench/src/gate3/server.rs, report.rs and client.rs (final); crates/bench/src/latency.rs, measure.rs, report.rs, gate2/rows.rs and gate2/report.rs; lab/rivals/README.md.

Goal: Write the run `gate3-cached` for the row "Everything cached in RAM", Redis and LMDB, "Lose, but stay close", and the table that shows all six rows of spec section 3. Nothing here is judged.

Files:
  - Change crates/bench/src/gate3/memory.rs, crates/bench/src/gate3/section3.rs
  - Add lab/gate3/lmdb_reads.c, lab/rivals/cached.md
  - Add crates/bench/tests/it_gate3_cached.rs, crates/bench/tests/it_gate3_section3.rs

Build:
1. Data: 10,000,000 rows by default (--scale), key i64 made like rows::Points in gate2/rows.rs (scattered, with room for missing keys), value 100 random bytes from the seed. Every system may use 4 GB, enough to hold all of it. Read everything once before timing. Then the drive must stay quiet: a run in which our counters show more than 0.1% of reads going to disk is an error, not a slow result.
2. Pair A, library against library. Ours: Engine::open with memory.total_bytes = 4 GB in the bench process, table of (k, v), one BulkWriter load, compact_all, Snapshot::get with a new snapshot for every 1,000 reads. LMDB: lmdb_reads.c, built with `cc -O2 -llmdb` against the distribution's liblmdb, never linked into Rust. It loads a file of rows, then reads with one read transaction renewed every 1,000 reads. Both copy the value out and add up its bytes, so nothing can be skipped, and the sums must be equal.
3. The C program prints JSON: reads, seconds, and latency counts in the buckets of latency.rs (below 128 ns one bucket per value, above that 128 per power of two), so that both sides are counted alike. It takes seed, rows, threads and seconds as arguments, checks each return code, and exits 1 with mdb_strerror on an error.
4. Reading: a closed loop with 1 thread and with 8, uniform keys, and a skewed set where 80% of reads go to 20% of the keys. 60 seconds each. Latency of single calls near the clock's own cost is not trustworthy: measure that cost first, note it, and report throughput as the main number.
5. Pair B, server against server. Ours: OurServer with a limit of 4,096 MB, `SELECT v FROM t WHERE k = $1`, prepared, binary. Valkey or Redis, whichever the owner allowed: string keys of 8 bytes, persistence off, io-threads as its own documentation suggests for this machine. A small RESP client in memory.rs (GET, SET and MSET only, every length checked before use) over std TcpStream, so that both clients have the same cost model. PostgreSQL 18 with shared_buffers 2 GB as a third, for orientation.
6. For each server: the highest throughput with 1 and with 32 connections in a closed loop, one request at a time per connection; then open_loop latency at one common rate, 50% of the lowest of the three maxima.
7. Metrics cached_embedded and cached_server, unit per_second, and cached_embedded_read and cached_server_read, unit nanos, each with the system and the variant in the name. Each run starts from an empty folder.
8. section3.rs: table(records) -> Result<String> in Markdown, which `bench report` already calls. One block per row of spec section 3, quoted exactly with its target:
   - "Data much larger than RAM": gate2-points, p99 and saturation against RocksDB and SQLite.
   - "Size on disk": gate2-size, bytes against PostgreSQL and SQLite per dataset.
   - "Many branches or idle databases": gate3-branchbench, seconds per workflow, and whether each system finished it.
   - "Everyday transactions": gate3-oltp. "Large analytical scans, CPU only": gate3-olap. "Everything cached in RAM": gate3-cached.
   Each line: measure, ours, rival, factor, and one word: ahead, behind, no clear difference (the spreads of the runs overlap), or not measured. Rows where we are behind come first. The table never says that a target of section 3 is met; it prints the target beside the factor. Records from different commits or machines are named above the table.
9. lab/rivals/cached.md, first line "Status: not signed": settings, versions, reasons, sources, licences as read by the owner, and "Where this may be unfair to the rival", above all that LMDB returns a pointer and we make it copy.

Tests to write:
- it_gate3_cached.rs (integration): 20,000 rows, 2 seconds each, ours in both pairs; a wrong byte in a value changes the sum and ends the run. LMDB, Valkey and PostgreSQL parts run when the programs are present and print that they were skipped otherwise.
- unit: the RESP reader refuses a negative, a huge and a cut length; the C program's buckets and latency.rs give the same bucket for 10,000 values (skipped without a C compiler, and said so).
- it_gate3_section3.rs: hand-made records give each of the four words; a lost row comes first; a missing run prints "not measured" and never 0; two commits are named.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate3_cached --test it_gate3_section3`

Do not build: transactions or analytics (M17-S5), a Rust binding for LMDB, any change to the engine's cache.

Done when: the table prints all six rows from hand-made records, losses first, and both pairs run on small data with equal sums.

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

## M17-S9 Script of window 3

- **Kind:** Build
- **Category:** Lab scripts
- **Stage:** 3
- **Runs after:** M17-S2, M17-S3, M17-S4, M17-S5, M17-S8

### Files

- Add: `lab/window/window-3.sh`
- Add: `lab/window/regress.sh`
- Add: `lab/window/tests/window-3.sh`
- Change: `lab/window/README.md`

### How

1. List the steps of Gate 3 for the window kit: right answers first, speed afterwards.
2. Compare the speed of this commit with that of Gate 2 on the same server, since nothing measures speed between the gates any more.
3. Run the Neon part on a second, virtual machine at the same time, and leave no key and no project behind.
4. Run the whole list small in the Linux VM.

### Why

This is the longest window, with the most programs that others wrote. If the SQL suite finds a wrong answer, that has to happen on the first day and not after three days of speed tests.

### Impact

Gate 3 is one command and can be tried for nothing. A change that made the engine slower since Gate 2 has a number. It unblocks M17-S6. Amber tier: read the order of the steps, and how the Neon key is handled.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S9 of docs/development-plan/M17-sql-gate.md.

Read first: docs/development-plan/00-contracts.md A5, A8, A12 and C6; DATABASE_SPEC.md 3, 9 and 11; docs/decisions/M17-S1.md; lab/window/ (all of it: kit.sh, server.sh and window-2.sh are the pattern); lab/gate3/, lab/branchbench/ (all of it); crates/bench/src/gate3/mod.rs, matrix.rs, server.rs, branchbench.rs and report.rs; docs/decisions/M09-S6.md (its commit); slice M17-S6 in the plan file above, whose checklist this script serves.

Goal: Write the script of window 3, so that Gate 3 runs unattended from an empty server to the judge, and prove it small in the Linux VM.

Files:
  - Add lab/window/window-3.sh, lab/window/regress.sh, lab/window/tests/window-3.sh
  - Change lab/window/README.md

Build:
1. window-3.sh holds a list of steps for kit.sh and nothing else. Each real command is the run's own default: no scale, run count, rate or setting is changed.
2. Setup also installs what the runs need and docs/decisions/M17-S1.md allows, each at a pinned version with a checked hash or a signed package source: Docker, uv, psql, PostgreSQL 18, ClickHouse, Valkey or Redis, liblmdb. PG18_BIN is set for every step.
3. Steps, in this order: prepare, setup, check-machine, datasets, fetch-slt.sh, build and facts; gate3-slt; gate3-matrix; gate3-isolation with clock-steps.sh beside it, which ends with the run, after which the time must be right and synchronised; the setup of BranchBench and gate3-branchbench for ours, dolt and dolt_mysql; regress; gate2-load, gate2-points and gate2-size; gate3-oltp; gate3-olap; gate3-cached; pgbench; judge and report. Free space is checked as `quiet.sh --need-gb 800` does. The load is always new, because the judge refuses one from another commit.
4. regress.sh <older commit> <name>...: builds both commits in two worktrees on this machine and runs `cargo xtask bench` for each name five times on each, taking turns, older one first with --save before. Here: the commit of Gate 2 from --with, engine_get and engine_commit. The table goes to lab/results/regress/<commit>.md: both numbers, the change, the spread. It is shown and never judged. A change for the worse beyond the spread stands in its first line.
5. pgbench: a table of a million rows in our server and in PostgreSQL 18, a script with one UPDATE and one SELECT by key, `pgbench -n -f script.sql -c 16 -j 4 -T 60 -R 1000` against each. Both outputs are evidence.
6. `window-3.sh neon start --host <virtual machine>` is a second ledger, 3n, on the machine near Neon, with 16 virtual processors: setup, build, then `BB_BACKENDS=neon cargo xtask lab gate3-branchbench`. The key comes from the owner's environment through ssh into a file below /run that only the unit can read, and is removed when the step ends, whatever the outcome. No log, ledger or evidence holds it. The last step lists the projects of the account through Neon's API and fails when one of ours is left.
7. Neon's part is copied off and checked like any other. SAFE TO DELETE is said for each machine by itself.
8. A step that ends with a finding does what window-2.sh does. After a failed row of the matrix or a wrong answer in gate3-slt the script ends the window: nothing later can make the gate pass.
9. rehearse: small commands with --rehearsal: 20 files of the suite and 200 random queries, isolation with --scale 20000, one BranchBench scenario with the clone's _mini configuration, 1 warehouse, scale 0.01, 20,000 cached rows, regress with one name. gate3-matrix runs whole: its commands need Linux and no fast machine. neon is rehearsed with a fake API. The judge must answer that the result does not count.
10. README.md: the steps, the estimated hours of each and which the rehearsal measures, and what the second machine is for.

Tests to write:
- tests/window-3.sh with the fake commands of M02-S9: the order above; a stop in each step goes on there; every real command is free of --scale, --runs and --rehearsal; a wrong answer in the suite starts no speed run; the time is restored when isolation is killed.
- tests/window-3.sh: the key is in no file but the one below /run, and that one is gone after success, failure and a kill; a project left at Neon fails the step.
- tests/window-3.sh: regress.sh takes turns, never compares results of two machines, and puts a slower result first.

Check: `cargo xtask check bench`, then `shellcheck lab/window/*.sh lab/window/tests/*.sh`, then `lab/window/window-3.sh rehearse`

Do not build: a change to a run, to the judge, to kit.sh or server.sh, a limit for regress.sh. If the kit lacks something, stop and report it. Do not run the gate and do not use a real Neon key.

Done when: the rehearsal goes from start to the judge with one stop in the middle, no finished step ran twice, and no key is left anywhere.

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

## M17-S6 Run Gate 3 and decide

- **Kind:** Gate
- **Category:** Gate 3
- **Stage:** 4
- **Runs after:** M17-S9

### Files

- Change: `lab/rivals/branchbench.md`
- Change: `lab/rivals/transactions-analytics.md`
- Change: `lab/rivals/cached.md`
- Add: `docs/decisions/M17-S6.md`
- Add: `lab/results/gate3-matrix/`
- Add: `lab/results/gate3-slt/`
- Add: `lab/results/gate3-isolation/`
- Add: `lab/results/gate3-branchbench/`
- Add: `lab/results/gate3-oltp/`
- Add: `lab/results/gate3-olap/`
- Add: `lab/results/gate3-cached/`
- Add: `lab/results/regress/`
- Add: `lab/results/gate2-points/`
- Add: `lab/results/gate2-size/`

### How

1. Tick every box under "Ready to rent". Read the limits, the refused statements and the rivals' settings before any number exists.
2. Rent the server and start `lab/window/window-3.sh`. It runs the proofs of all matrix rows, BranchBench and the comparisons of spec section 3, three full runs each, on one commit.
3. Rent a virtual machine near Neon for the hours of its part.
4. Try every row of the matrix once with your own hands, on your own computer.
5. Delete both machines when the script says so. Decide.

### Why

From here on the database is something people could use. This is the point where a missing or half-true feature has to be found by you and not by a customer.

### Impact

M18 may start, or the work stops here with a written reason. Red tier: this decision says that SQL, isolation, backups and row security can be relied on.

### Ready to rent

- [ ] All slices of M13 to M17 up to M17-S9 are merged, CI is green, and you did the milestone checks of M10 to M16.
- [ ] **Long runs green** (contracts A9): `lab/long-run/run.sh --proof <commit>` accepts the last seven long runs, the last of them on the commit you will run, and the nightly workflow, started by hand, is green on it.
- [ ] `lab/window/window-3.sh rehearse` passed on that commit, `gate3-matrix` in full. Stop it once and start it again: no finished step runs twice.
- [ ] The workflow `lab-setup` is green on that commit.
- [ ] The planted faults were caught: the first five items of the milestone check below. If one was missed, rent nothing.
- [ ] The authors of BranchBench said yes in writing. Without it Gate 3 cannot be decided.
- [ ] You compared `crates/bench/src/gate3/report.rs` and `matrix.rs` with spec sections 5 and 9, word by word, and read `docs/decisions/M17-S1.md` to `M17-S5.md` and `M17-S8.md`. If you disagree with a choice, change it now. After the first number it is too late.
- [ ] You opened `lab/gate3/slt-skips.toml`. Each entry is a statement of the public suite that we refuse. Put your login into `approved_by` for those you accept, in a pull request, or have the feature built. An empty list is the best result.
- [ ] You read `lab/rivals/branchbench.md`, `transactions-analytics.md` and `cached.md`, above all "Where this may be unfair to the rival". Sign each or send it back. Ask one person who knows Dolt or Neon to read the first. Read `lab/gate3/clock-steps.sh`, which runs as root.
- [ ] The commit is written down and frozen. `git status` is clean. You merge nothing into `main` until the window is closed.
- [ ] Neon: the account exists, its spending limit is set, and today's price for 18 computes of 2 units is looked up. That usage comes on top of both machines.
- [ ] Price, stock, spending limit and the way to stop paying are looked up today for both machines. Expect 88 hours, at most 160. A new account at some providers stops at 100 dollars.

### Owner checklist

- [ ] Rent the server as in M02-S1, and read the name of the empty drive twice. Then `lab/window/window-3.sh start --host <host> --commit <commit> --with <commit of Gate 2> --lab-drive <drive> --hours 160`, and `lab/window/window-3.sh watch`.
- [ ] After the first hour read `lab/window/state/3/evidence/machine.md`. A drive p99 above 400 microseconds: delete the server and rent another kind.
- [ ] The proofs come first. Good result: 1 for every row of `gate3-matrix`, and `slt_wrong`, `slt_unlisted`, `slt_missing` and `pgdiff_wrong` at 0. If one fails, the script ends the window. Copy the evidence, delete the server and fix the fault first.
- [ ] Read the 20 examples behind `slt_text_differs`.
- [ ] When `gate3-branchbench` starts, rent a virtual machine for some hours in the same cloud region as your Neon project, with 16 virtual processors, as the paper did. Set the key in your own environment only and run `lab/window/window-3.sh neon start --host <host> --commit <commit>`. Watch the spending page. When the script says that this machine is safe to delete, check in the Neon console that no project is left, revoke the key, and delete the machine.
- [ ] Compare the times of Dolt and Neon with the tables of the paper (arXiv 2612.09305). The same order of magnitude is fine. If ours for a rival is more than three times slower, its setup is wrong until explained.
- [ ] Read `lab/results/regress/<commit>.md`: is the engine slower than at Gate 2, on this same server? It is not judged. A slowdown you cannot explain is a reason to look before you decide.
- [ ] Look at `pgbench.md` in the evidence, a measurement with PostgreSQL's own tool. Its order of latencies should agree with ours.
- [ ] Walk through the matrix yourself, on your own computer and in the Linux VM, one line each in your notes. This needs no server, so do it before you rent or after you gave it back, on the same commit. Dialect: open one file of the public suite, paste ten of its queries into `psql`, compare. Transactions: the two windows of M12-S9. Joins: in a server with 64 MB run a query of `crates/sql/tests/trade/` with `EXPLAIN ANALYZE` and see "spilled". Clients: `psql \d` and one driver of your choice. ORM: one migration of an application of yours. Backups: follow `docs/runbooks/restore.md` once. Row security: sign in as two tenants and try to see the other's rows through a view and through an error message. Merge: change the same row on two branches and see the conflict reported.
- [ ] `cargo run -p bench -- report <all files>`, on your own computer. Read "Where we lose" and the table of spec section 3 first. Then `cargo run -p bench -- judge gate3 <all files>`. Exit code 0 means every condition passed. Exit code 3 means that one failed or that something blocks the result.
- [ ] Distrust what is too good: a workflow far faster than every rival, or a cached read below the memory latency of the machine. Find the reason before you believe it, while you still have the server.
- [ ] When the script prints `SAFE TO DELETE` and nothing above needs the machine any more, delete the server, check on the provider's page that billing has ended, and run `lab/window/window-3.sh close`.
- [ ] Decide. **Go:** every condition passed. **Fix and run again:** you know why one failed. Write new slices for M10 to M16, then repeat every run on the new commit, in a new window. **Change:** a row cannot be reached with this design. Write what you would give up, and change the spec with its own date first. A wrong answer, a broken isolation level or a way around row security is never a "go", however rare.
- [ ] Add the result files, which the script copied to `lab/results/`, to this slice's branch, unchanged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S6 of docs/development-plan/M17-sql-gate.md.

Read first: DATABASE_SPEC.md 3, 5, 9 (Milestone 3 gate) and 11; docs/development-plan/00-contracts.md A8, A10, B22 and C6; crates/bench/src/gate3/report.rs and matrix.rs; docs/decisions/M17-S1.md, M17-S2.md, M17-S3.md, M17-S4.md, M17-S5.md and M17-S8.md; lab/gate3/slt-skips.toml; lab/rivals/branchbench.md, transactions-analytics.md and cached.md; every result file named below; docs/decisions/M09-S6.md as a pattern.

Results from the owner (fill in before pasting):
- Commit of all runs: ____
- Limits and choices read before the first run (yes or no), and any that you changed: ____
- Refused statements in slt-skips.toml: number, all approved by you (yes or no): ____
- lab/rivals/branchbench.md signed (yes or no), reason if no: ____
- lab/rivals/transactions-analytics.md signed (yes or no), reason if no: ____
- lab/rivals/cached.md signed (yes or no), reason if no: ____
- Result files of gate3-matrix: ____
- Result files of gate3-slt: ____
- Result files of gate3-isolation: ____
- Result files of gate3-branchbench on the lab machine: ____
- Result files of gate3-branchbench for Neon, and the machine and region used: ____
- Result files of gate2-points and gate2-size on this commit: ____
- Result files of gate3-oltp, gate3-olap and gate3-cached: ____
- Runs that were stopped, repeated or thrown away, and why: ____
- Long runs green on this commit, as contracts A9 defines it (yes or no): ____
- Slower than at Gate 2 in lab/results/regress/, and the reason (or no): ____
- Neon project and key removed, both machines deleted, hours paid: ____
- Dolt and Neon compared with the published numbers, outcome: ____
- pgbench check, outcome: ____
- Matrix rows tried by hand, one outcome each: dialect ____ ; transactions ____ ; joins ____ ; clients ____ ; ORM ____ ; backups ____ ; row security ____ ; merge ____
- Exit code of `bench judge gate3`: ____
- Decision (go, fix and run again, or change the design): ____
- Reason for the decision in your own words: ____
- Decided by (GitHub login) and date: ____

Goal: Record what was run, what the judge said and what the owner decided. The results document and every correction of later files belong to M17-S7.

If a blank is empty, stop and ask for it. Never fill one in, never start a run, and never round, correct or leave out a number.

Files:
  - Change lab/rivals/branchbench.md, lab/rivals/transactions-analytics.md, lab/rivals/cached.md
  - Add docs/decisions/M17-S6.md
  - Add lab/results/gate3-matrix/, lab/results/gate3-slt/, lab/results/gate3-isolation/, lab/results/gate3-branchbench/
  - Add lab/results/gate3-oltp/, lab/results/gate3-olap/, lab/results/gate3-cached/
  - Add lab/results/gate2-points/, lab/results/gate2-size/, lab/results/regress/

Write:
1. Check that each named file is in its folder and that git shows it as added and not changed afterwards. Older files in the two gate2 folders stay as they are. Run `cargo run -p bench -- judge gate3 <files>`. If its exit code differs from the blank, or a file is missing, or files come from different commits, stop and report it.
2. The three rival files: change only the status line, to "Status: signed by <login> on <date>" or "Status: not signed", with the owner's reason.
3. docs/decisions/M17-S6.md, in the format of contracts A10. First paragraph: whether Gate 3 passed, how many conditions passed and failed, and the decision. If the judge lists blocked reasons, say there that the result does not count, and why.
4. A table with one row per condition of the judge: feature, the spec's "Done when" in its exact words, measured, limit, passed or failed, result file, and beside it what the owner saw by hand. If the hand check and the judge disagree, the condition is open: say so in the first paragraph and ask the owner before you go on.
5. BranchBench: quote the gate's words "BranchBench (https://github.com/ElaineAng/db-fork) completed and compared with Neon and Dolt". Name the version and commit that was run, then for each system how many of the six workflows were completed, on which machine, and in how much memory.
6. A section "Refused": the number of statements in slt-skips.toml with the features they stand for.
7. A section "Section 3, not judged": the table that `bench report` prints, unchanged, losses first. Below it the table of lab/results/regress/, unchanged.
8. A section "Runs": every run with its file, start time, number of runs, and every one that was stopped, repeated or thrown away with the owner's reason. A thrown-away run without a reason is a question to the owner.
9. A section "Decision": the owner's words, unchanged. With anything but a go add "Next": no slice of M18 may start, which slices have to be written, and that every run is repeated on the new commit, not only the failed one.
10. A failed condition is called failed. Do not write "close", "nearly" or "in practice". No key, address or account name enters any file.

Check: `cargo run -p bench -- judge gate3 <files>` gives the exit code named in the blank (documents only otherwise)

Do not build: docs/milestone-3-results.md, changes to the plan, the spec or a switch (all M17-S7), a fix, a new measurement.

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

## M17-S7 Write the results and correct the later prompts

- **Kind:** Build
- **Category:** Results and corrections
- **Stage:** 5
- **Runs after:** M17-S6

### Files

- Add: `docs/milestone-3-results.md`
- Add: `docs/public-release-checklist.md`
- Change: `DATABASE_SPEC.md`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/cli/tests/it_defaults.rs`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/M18-vectors.md`
- Change: `docs/development-plan/M19-full-text-hybrid.md`
- Change: `docs/development-plan/M20-search-gate.md`
- Change: `docs/development-plan/M21-gpu.md`
- Change: `docs/development-plan/M22-gpu-gate.md`
- Change: `docs/development-plan/M23-change-feed-views.md`
- Change: `docs/development-plan/M24-object-storage.md`
- Change: `docs/development-plan/M25-graph.md`
- Change: `docs/development-plan/M26-natural-language.md`

### How

1. Write the results in plain words, the failures and losses as clearly as the wins.
2. Compare what phase 3 built with the names and numbers in the later prompts, and correct the ones that are wrong.
3. After a go, turn the five finished features on by default, and show that a database that does not use them pays nothing.
4. Write the list of things to do before a first public release. The owner decides on that separately.

### Why

The prompts for vectors, search and the GPU were written before the SQL layer existed. A wrong name in them costs each later session an hour and a wrong guess.

### Impact

Phase 4 starts from true statements, and `offshootdb serve` works without a switch. It unblocks M18. Red tier: it changes the contracts, and defaults that every user gets.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M17-S7 of docs/development-plan/M17-sql-gate.md.

Read first: docs/decisions/M17-S6.md (the decision; if it is not a go, only steps 1 and 2 apply); DATABASE_SPEC.md 1, 3, 4, 5, 8.1, 9 and 13; docs/development-plan/00-contracts.md, all of it; docs/decisions/ for M10 to M17; docs/milestone-2-results.md as a pattern; docs/public-repository-checklist.md; compat/known-gaps.md; the result files that M17-S6 names; crates/base/src/settings/experimental.rs; the public items of crates/sql/src/lib.rs and crates/server/src/lib.rs.

Goal: Publish the result of Gate 3 inside the repository, correct what later sessions will read, and carry out the owner's decision on the switches.

Files:
  - Add docs/milestone-3-results.md, docs/public-release-checklist.md
  - Change DATABASE_SPEC.md, crates/base/src/settings/experimental.rs
  - Add crates/cli/tests/it_defaults.rs
  - Change docs/development-plan/00-contracts.md, docs/development-plan/M18-vectors.md, docs/development-plan/M19-full-text-hybrid.md, docs/development-plan/M20-search-gate.md, docs/development-plan/M21-gpu.md, docs/development-plan/M22-gpu-gate.md
  - Change docs/development-plan/M23-change-feed-views.md, docs/development-plan/M24-object-storage.md, docs/development-plan/M25-graph.md, docs/development-plan/M26-natural-language.md

Build:
1. docs/milestone-3-results.md, every number copied from `cargo run -p bench -- report <files>` or a result file, with the file's name beside it. In this order: (a) one paragraph: passed or failed, how many conditions, the decision; (b) every milestone 3 row of spec section 5 with its exact "Done when", the proof, passed or failed; (c) "Where we lose": every measure in which a rival is better, then the table of spec section 3 as printed; (d) SQL: records run, excluded, refused, equal to PostgreSQL but not to the file, random cases; (e) isolation: transactions per level, kills, clock steps, share of 40001; (f) BranchBench: version, commit, per system and workflow completed or not, seconds, storage, with the sentence that the adapter is ours and that Neon was reached over a network; (g) transactions, analytics and cached reads, with the sentences "derived from TPC-C" and "derived from TPC-H" and that these are not official results; (h) known gaps from compat/known-gaps.md and slt-skips.toml; (i) machines, commit, versions, settings, seeds; (j) the commands to repeat it. A failed condition is called failed.
2. With a decision other than go: write the same document, add "What happens next" from docs/decisions/M17-S6.md, and stop here. Change no switch, no contract and no prompt.
3. Contracts and prompts. Compare the code of M10 to M16 with contracts B9 to B15 and with every prompt of M18 to M26: types, functions, settings, files, metrics, tables and error codes; numbers that Gate 3 settled; promises that turned out different. Look above all at: how an index is registered and maintained, how the planner takes a rule and a cost, virtual tables, ExecCtx and spill, catalog rows for new kinds of object, row security, crates/bench/src/gate3/server.rs, and the list for later phases in docs/decisions/M09-S7.md. Correct a line only when the code or a signed document proves it wrong. List each change in docs/decisions/M17-S7.md as file, slice, old line, new line, proof. Never change a target, a gate, a reserved id, or a slice's scope, stage or kind; list such a wish for the owner.
4. Run `python3 docs/development-plan/tools/check_plan.py` after the edits. It must report no error that was not there before.
5. DATABASE_SPEC.md: change the "Current milestone" line to "4 (vector and full-text search)", and in section 13 only rows that the owner's decision settles. Nothing else.
6. experimental.rs: the defaults of server, serializable, backup, row_security and branch_merge become true, and its unit test names exactly the nine switches that are now on. Spec rule 4.1 says "Unused features cost nothing", so prove it: `cargo xtask bench sql_point` and `cargo xtask bench engine_commit` with --save before, make the change, run them again and report all numbers. Backup on by default must not start an archive or keep log files: that still needs backup.archive and a store. If a number is worse beyond its noise, stop.
7. The server still listens on 127.0.0.1 only, still refuses another address without TLS, and still needs a password file for a new folder. A default that is on must not open a door.
8. docs/public-release-checklist.md, open boxes for the owner, none ticked by you: every open box of docs/public-repository-checklist.md; a security review of sign-in, protocol, encryption and row security by someone outside the project, and what must be fixed before release; licence texts and third-party notices confirmed by a lawyer; which features are paid (spec 13) decided; documentation for a first user: install, first database, backup and restore, upgrade, limits and known gaps; a support policy: which versions get fixes, how long, where to report a fault or a vulnerability; the promise that a released format stays readable (contracts C1) and the first golden data folder kept for it; signed packages and checksums (M16-S7) and who holds the key; results that others can repeat, and the benchmark authors' permission to publish them; the words "source-available", never "open source"; package names; a way to withdraw a bad release. Do not write licence, policy or agreement text. Say at the top that the owner approves a release separately and that Gate 3 alone is not that approval.

Tests to write:
- it_defaults.rs (integration): a new folder with no config.toml starts with `serve` and a password file, takes a client on 127.0.0.1, runs a SERIALIZABLE transaction, a policy and a branch merge, and answers backup_start with an error that names the missing store.
- it_defaults.rs: the same folder with experimental.row_security = false refuses to open and names the switch; a folder that never used it opens.
- it_defaults.rs: with defaults no file outside contracts B4 appears, and old log files are removed as before.

Check: `cargo xtask check base cli`, then `python3 docs/development-plan/tools/check_plan.py`

Do not build: a new measurement or gate run, fixes, a release, a publication of results outside the repository.

Done when: the results say plainly what passed and failed, every corrected line has its proof in the decision file, and with a go the server works from an empty folder without a switch.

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

The owner does these by hand. The first five belong to "Ready to rent" of M17-S6: do them before a server is rented, on your own computer and in the Linux VM, with result files of the rehearsal. Do the rest after every slice has merged.

- **Judge an altered result:** copy one file of `lab/results/gate3-slt/`, set one value of `slt_wrong` in `runs` to 1, and run `cargo run -p bench -- judge gate3` with the copy in place of the original. Expect exit code 3 and the dialect row named as failed. Delete the copy.
- **Leave a rival out:** run the judge without the Neon file. Expect the answer that BranchBench was not compared with Neon.
- **Hide a wrong answer from the suite:** on a scratch branch change one comparison in `crates/sql/src/expr/compare.rs` so that `NULL = NULL` is true, build, and run `cargo run --release -p bench --features rivals -- run gate3-slt --scale 20 --runs 1`. `slt_wrong` must be above zero, with a script that repeats the fault. Throw the branch away.
- **Break isolation on purpose:** on a scratch branch let `ReadRecorder::range` in `crates/sql/src/txn/readset.rs` record nothing and run `gate3-isolation` with `--scale 100000 --runs 1`. It must find a violation at SERIALIZABLE. If it does not, the gate's result on isolation is worth little: stop. Throw the branch away.
- **Tamper with BranchBench:** change any line in the clone under `/lab/work/branchbench` and start `lab/branchbench/run.sh`. It must refuse and name the changed file. Undo the change.
- **Defaults:** start `offshootdb serve` on an empty folder with only a password file. It must run, listen on 127.0.0.1 alone (`ss -ltn`), and refuse `--config server.listen=0.0.0.0` without TLS.
- **Nothing left behind:** the Neon console shows no project, the key is revoked, both rented machines are gone, and `git grep -i neon_api_key` finds only the name of the variable.
- **Read the results aloud:** the first paragraph of `docs/milestone-3-results.md` must say what passed and what failed without a softening word. Follow three numbers from it back to the files.
- **Plan still sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`.
