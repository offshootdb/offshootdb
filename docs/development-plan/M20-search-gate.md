# M20 · Search gate, Gate 4

**Goal:** Measure vector search over one million real embeddings against target T4, then point reads, 10,000 branches and vector search together in one server that has 64 MB, and decide whether the GPU may be built on it.<br>
**Phase:** 4, vector and full-text search<br>
**Depends on:** M19<br>
**Spec:** sections 2, 6.7, 9 (Milestone 4 gate) and 11; targets T1, T2, T3 and T4<br>
**Switches:** none of its own. After a go, M20-S5 turns on by default `experimental.vectors` and `experimental.full_text`<br>
**Reserved ids:** none<br>
**Goes live when:** the owner records a go at Gate 4 in M20-S4 and M20-S5 is merged. Until then nothing in M21 starts.

The spec asks for two things in this order: T4 alone, then T2, T3 and T4 together inside T1. Everything is measured from outside, through the server and the PostgreSQL protocol, because that is the program a customer runs. At Gate 2 the reads were measured inside the engine, so the numbers here carry more work and will be higher.

The combined run needs 300 GB of free space, and its load is the longest step. All results must come from one commit, so merge nothing into `main` between the first and the last run.

**One window.** Only M20-S4 needs a server. The runs are estimated at 41 hours, between 25 and 65, in window 4 (contracts A12). It opens with the settings sweep of M18-S9 on the server. If the sweep picks other defaults than the ones in the commit, the script stops before the gate and you decide.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M20-S1 | Scaffold: gate 4 runs | Build | 1 | none |
| M20-S2 | T4 run | Build | 2 | M20-S1 |
| M20-S3 | Combined run | Build | 2 | M20-S1 |
| M20-S6 | Script of window 4 | Build | 3 | M20-S2, M20-S3 |
| M20-S4 | Run Gate 4 and decide | Gate | 4 | M20-S6 |
| M20-S5 | Write the results and correct the later prompts | Build | 5 | M20-S4 |

## M20-S1 Scaffold: gate 4 runs

- **Kind:** Build
- **Category:** Benchmark tools
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `crates/bench/src/lib.rs`
- Change: `crates/bench/src/runs.rs`
- Change: `crates/bench/src/gate2/branches.rs`
- Change: `crates/bench/src/vector/truth.rs`
- Add: `crates/bench/src/gate4/mod.rs`
- Add: `crates/bench/src/gate4/data.rs`
- Add: `crates/bench/src/gate4/vector.rs`
- Add: `crates/bench/src/gate4/combined.rs`
- Add: `crates/bench/src/gate4/report.rs`
- Add: `crates/bench/tests/it_gate4_data.rs`
- Add: `crates/bench/tests/it_gate4_judge.rs`

### How

1. Load the approved real embeddings into a table through ordinary SQL.
2. Compute the exact nearest neighbours of 10,000 of them once, and keep the answers in a file.
3. Count recall by the rule M18 already uses, down to the case of two equal distances.
4. Write the judge now, before any number exists, with the spec's words beside each limit.
5. Leave the two measurements as stubs for two parallel slices.

### Why

Recall means nothing without exact answers to compare with, and nothing on random vectors. Both runs need the same data and the same way of counting, or their numbers could not be set side by side.

### Impact

The two measuring slices can start together, and none of them can move a limit. It unblocks M20-S2 and M20-S3. Red tier: read `report.rs` in full, and the recall rule in `vector/truth.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M20-S1 of docs/development-plan/M20-search-gate.md.

Answers from the owner (fill in before pasting). If one is empty, stop and ask.
- pgvector allowed as a rival on the lab machine, with the licence you read (yes or no): ____
- dbpedia-openai-1m is approved in lab/datasets/ and its files lie on your own computer (yes or no): ____
- Answered by (GitHub login) and date: ____

Read first: docs/development-plan/00-contracts.md A8, B7, B10, B16, B22 and C6; DATABASE_SPEC.md 2, 6.7, 9 and 11; crates/bench/src/gate3/server.rs, client.rs and report.rs; crates/bench/src/gate2/rows.rs, branches.rs, ours.rs and report.rs; crates/bench/src/vector/ (truth.rs, recall.rs and sweep.rs of M18-S9); crates/bench/src/source.rs and manifest.rs; lab/datasets/dbpedia-openai-1m.toml; docs/decisions/ for M18.

Goal: Build the frame of the gate 4 runs: real embeddings with exact answers, the way recall is counted, the judge. Measurements stay stubs.

Files:
  - Change crates/bench/src/lib.rs, crates/bench/src/runs.rs, crates/bench/src/gate2/branches.rs, crates/bench/src/vector/truth.rs
  - Add crates/bench/src/gate4/mod.rs, crates/bench/src/gate4/data.rs, crates/bench/src/gate4/vector.rs, crates/bench/src/gate4/combined.rs, crates/bench/src/gate4/report.rs
  - Add crates/bench/tests/it_gate4_data.rs, crates/bench/tests/it_gate4_judge.rs

Build:
1. docs/decisions/M20-S1.md records the answers. gate4 needs the feature `rivals`, as gate3 does. gate2/branches.rs: make the shape of the branches and the rule for what a branch must see pub(crate), nothing else.
2. data.rs, complete. Embeddings::open(args) goes through source::open_real, so the files' hashes are checked. It refuses a dataset that is not real, not of kind Vectors, not of 1,536 dimensions or under 1,000,000 rows. A constructor for tests takes made-up vectors; its records carry "synthetic: no recall", which the judge blocks.
3. Table, after CREATE EXTENSION IF NOT EXISTS vector: docs (id bigint primary key, grp int, embedding vector(1536)). id is the row number, grp is id mod 100. load(client, from) writes COPY BINARY in commits of 5,000 rows, reads max(id) first and goes on from there. A small ToSql type writes pgvector's binary form: dimensions u16, zero u16, then f32, big-endian. Index: CREATE INDEX docs_vec ON docs USING hnsw (embedding vector_cosine_ops), with no options, because the gate judges the product as it ships.
4. Queries. The spec says "1 million vectors" and the dataset has exactly 1,000,000 rows, so none is held back: a query is the vector of a row in the table, as in truth.rs. Give truth.rs the number of queries as an argument; its default of 1,000 stays, and the gate uses 10,000. The statement is SELECT id FROM docs ORDER BY embedding <=> $1 LIMIT 11; drop the query's own id and keep the first ten. Write in the decision file that such a query may be easier than one from outside; M20-S2 measures that case too.
5. Truth: the ten nearest other rows by exact cosine distance over all rows, from truth.rs. Add there what is missing: a CRC32C at the end of the file; a file with another dataset hash, seed, metric, k or number of queries, or a wrong checksum, is made again; 100 queries are checked with a plain loop in f64, where an id that differs must have a distance equal within 1e-6, else stop.
6. Recall, the rule of truth.rs: a returned row counts when its exact distance is at most the tenth true distance. An id returned twice counts once, and fewer than ten ids lower the recall. Recall of a run is the mean over its queries. If truth.rs counts differently, stop and report it. It refuses made-up data; tests call its inner function on plain vectors.
7. plan_uses_index(client, sql) reads EXPLAIN (FORMAT JSON) and says whether docs_vec is used. A fall back to the exact path must be noticed, not timed.
8. report.rs, complete: judge(records). Limits are constants beside the spec's words; no argument or setting reaches this file.
   - T4, from gate4-vector: "Vector search over 1 million vectors, 95% recall@10, p99 under 20 ms", with "1,536 dimensions, real embeddings, recall measured against exact search": v_rows >= 1,000,000, v_dims = 1,536, v_queries >= 10,000, and in every single run, not the median, v_recall >= 0.95 and the p99 of v_search below 20,000,000 nanos, both from the same requests.
   - "then T2, T3 and T4 together inside T1", from gate4-combined, in every run, all from one window of one server process (c_server_starts = 1): c_stored >= 100,000,000,000 bytes; p99 of c_read below 1,000,000 nanos; c_live and c_written >= 10,000; c_wrong = 0; c_recall >= 0.95 and the p99 of c_search below 20,000,000 nanos over at least 1,000,000 vectors. Also c_table_bytes_added = 0, measured while the branches are created, before that window.
   - T1: t1_limit = 67,108,864, t1_swap = 0 and t1_out_of_memory = 0 in every record that ran our server, loading and index build included.
   A missing metric is a failed condition. blocked: gate_problems(), different commits, machines or datasets, a synthetic dataset, a load made by another commit, index not used, a missing record. pgvector's numbers are shown, never judged.
9. runs.rs: gate4-vector (M20-S2), gate4-load and gate4-combined (M20-S3), and gate4, which holds the judge and prints the order of the others. Loops over runs go through progress::each_part.

Tests to write:
- it_gate4_judge.rs, hand-made records: each condition at, just inside and just outside its limit (0.95 passes, 0.9499 fails; 20,000,000 nanos fails); one bad run among three fails; two server starts fail the combined condition; each blocked reason alone blocks.
- it_gate4_data.rs: 2,000 made-up vectors of 1,536 dimensions with 20 exact duplicates: load, stop in the middle, go on, every row is there once; recall counts duplicates, repeated ids and short answers as step 6 says.
- it_gate4_data.rs: a truth file with one changed byte is made again; a synthetic set is blocked by the judge; a query plan without docs_vec is noticed.
- ignored with "needs the lab datasets": the real files open and have 1,000,000 rows of 1,536 dimensions.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate4_data --test it_gate4_judge`

Do not build: the measurements, tuning of the index, any change to crates/search.

Done when: `bench judge gate4` is right on every hand-made record, and recall on small data equals a count by hand.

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

## M20-S2 T4 run

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M20-S1

### Files

- Change: `crates/bench/src/gate4/vector.rs`
- Add: `lab/rivals/pgvector.md`
- Add: `crates/bench/tests/it_gate4_vector.rs`

### How

1. Load a million real embeddings and build the index, with the server inside 64 MB from the start.
2. Restart it, drop every cache, and send searches at a fixed rate.
3. Take recall and speed from the same answers, so that neither can be bought with the other.
4. Show what the judged number does not cover: higher rates, filters, changed data, queries from outside the data.
5. Run pgvector on the same data, in little memory and in plenty.

### Why

It is easy to report high recall from a slow run and high speed from a sloppy one. T4 asks for both at once, from disk, in 64 MB.

### Impact

T4 can be measured with one command. It unblocks M20-S4. Amber tier: read how the rate is chosen and the last section of `lab/rivals/pgvector.md`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M20-S2 of docs/development-plan/M20-search-gate.md.

Read first: docs/decisions/M20-S1.md; docs/development-plan/00-contracts.md A8, B2, B16 and C6; DATABASE_SPEC.md 2 (T1, T4), 6.7 and 11; crates/bench/src/gate4/data.rs and report.rs (final); crates/bench/src/gate3/server.rs, client.rs; crates/bench/src/measure.rs and rivals/postgres.rs; crates/bench/src/vector/sweep.rs; docs/decisions/M18-S9.md (chosen defaults); docs/vectors.md (settings, counters, differences from pgvector).

Goal: Write the run `gate4-vector`. T4 reads: "Vector search over 1 million vectors, 95% recall@10, p99 under 20 ms", with "1,536 dimensions, real embeddings, recall measured against exact search". It runs inside T1: "Everything below runs in 64 MB". Where a choice could favour us, choose against us and record it.

Files:
  - Change crates/bench/src/gate4/vector.rs
  - Add lab/rivals/pgvector.md, crates/bench/tests/it_gate4_vector.rs

Build:
1. Prepare, once per commit, in <work_dir>/gate4/vector-<seed>/: OurServer with a limit of 64 MB and default settings, data::load, then CREATE INDEX, client::wait_idle until sys.vector_indexes says valid with rows_to_move = 0, stop. prepared.json holds commit, dataset hash, seed, folder bytes, bytes of table and index, seconds for load and build, and the server's peak memory. A folder of another commit or dataset is refused. A stopped load goes on from its last commit; an index build that was cut off goes on by itself after the restart: when sys.vector_indexes already lists docs_vec, do not send CREATE INDEX again, only wait.
2. Each run: drop-caches.sh, start the server in 64 MB on the prepared folder, check direct I/O of its open files as gate2/ours.rs does, check data::plan_uses_index.
3. Judged window: measure::open_loop, 50 searches per second over 4 connections, prepared statement, binary vector, 30 seconds of warm-up, then until every one of the 10,000 queries was sent once and at least 200 seconds have passed. The spec names no rate. At 64 clusters each, 50 per second reads about 150 MB per second, so searches overlap. Probes and rerank stay at their defaults.
4. v_search is the latency from the due time to the last row at the client. v_recall is computed from exactly these answers after the window, so that checking does not slow it. Warm-up requests use other rows and count in neither. An error, a timeout or a short answer lowers recall and counts in v_errors.
5. An id that does not exist, or ids out of order of exact distance, count in v_wrong and are printed. For 200 queries also ask for the distances, which contracts B16 promises to be exact, and compare them to 1e-5 relative.
6. Reported, never judged, after the judged window of each run: one connection one search at a time; 100, 200 and 400 per second with 16 connections until saturated; the first 100 searches after a cold start; bytes and rounds read per search from the product's counters; size of the index against the size of the vectors; WHERE grp = 7 (1% of the rows) and grp < 50, each with its own exact truth; k = 100.
7. In the last run only, on a copy of the folder: delete the 10,000 query rows and search with them: now they are queries from outside the data, over 990,000 vectors, which is also how others publish results on this dataset. Then replace 30% of all rows with the vectors of other rows in commits of 100, compute new truth, wait for idle, measure again. Metrics v_recall_outside, v_recall_changed and their latencies. If one is more than 0.02 below v_recall, put a note at the top of the record: the owner has to see it.
8. pgvector, when the owner allowed it: PostgreSQL 18 from PgServer with the packaged extension postgresql-18-pgvector, same rows, same queries, same client, TCP. Index hnsw (m 16, ef_construction 200) and ivfflat (lists 1,000), built without a limit and with maintenance_work_mem 8 GB, because that is their best case. For each index and memory limit find, with 1,000 other queries, the smallest ef_search or probes that reaches 0.95 recall, then run the judged window with it. Memory: 16 GB, and the lowest of 64, 128 and 256 MB in which it survives. If a limit kills it or the rate cannot be kept up, that is the result.
9. lab/rivals/pgvector.md, first line "Status: not signed": version, licence, every setting with default, reason and a link to pgvector's own documentation, what was rejected, and "Where this may be unfair to the rival": pgvector is made for an index that fits in memory, and its parameters were searched while ours are defaults. No measured number.
10. An OutOfMemory outcome in any step is t1_out_of_memory = 1 with the step's name, written to a record. It is a result.

Tests to write:
- all in it_gate4_vector.rs (integration), without a memory limit, on 5,000 made-up clustered vectors marked synthetic: the whole run gives every metric; killing it during load and during the index build and starting again gives the same rows.
- a server whose answers are tampered with by the test (one id replaced) lowers recall by the exact amount; ids in a wrong order count in v_wrong.
- warm-up requests are in neither metric; a missing index stops the run before the window.
- feature `rivals` with PG18_BIN and the extension: pgvector goes through on 5,000 vectors; without the extension it is a note, not an error.
- unit: every setting named in the code for pgvector appears in pgvector.md.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate4_vector`

Do not build: tuning of the index (M18-S9), branches or point reads (M20-S3), any change to crates/search or report.rs. Do not run the gate.

Done when: recall and latency come from the same requests, a build and a load survive being killed, and the run refuses a warm start or a missing index.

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

## M20-S3 Combined run

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M20-S1

### Files

- Change: `crates/bench/src/gate4/combined.rs`
- Add: `crates/bench/tests/it_gate4_combined.rs`

### How

1. Load 200 million rows and a million embeddings into one database, through SQL, with the server inside 64 MB.
2. Create 10,000 branches and give each its own changes, a few of them in the embeddings too.
3. For ten minutes send point reads, searches and commits at the same time to one server process.
4. Check every answer against what that branch must see.
5. Take all judged numbers from this one window.

### Why

Each target can be met alone by using the memory the others need. The spec asks for all of them together, because that is what a real database has to do.

### Impact

T1 to T4 can be measured in one run of one process. It unblocks M20-S4. Amber tier: read how the load is split between main and the branches, because it decides what is judged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M20-S3 of docs/development-plan/M20-search-gate.md.

Read first: docs/development-plan/00-contracts.md A8, B2, B7, B10, B16 and C6; DATABASE_SPEC.md 2, 6.1, 6.4, 6.7 and 11; crates/bench/src/gate4/data.rs and report.rs (final); crates/bench/src/gate3/server.rs, client.rs; crates/bench/src/gate2/rows.rs, load.rs, pointread.rs and branches.rs (data, rates, the rule of what a branch must see); crates/bench/src/measure.rs; docs/decisions/M09-S2.md and M09-S3.md; docs/milestone-2-results.md.

Goal: Write the runs `gate4-load` and `gate4-combined`. Spec 9 asks for "T4, then T2, T3 and T4 together inside T1". One server process, 64 MB, default settings, all through SQL: at least 100 GB of rows, 10,000 live branches with their own writes, one million vectors, used at once.

Files:
  - Change crates/bench/src/gate4/combined.rs
  - Add crates/bench/tests/it_gate4_combined.rs

Build:
1. gate4-load, in <work_dir>/gate4/combined-<rows>-<seed>/, server limited to 64 MB, each phase resumable: progress is a table of the same database, changed in the same transaction as the data.
   a. points (k bigint primary key, version int, grp int, amount numeric(12,2), created timestamptz, note text, body bytea), the rows of gate2/rows.rs, 200,000,000 by default, COPY BINARY with 250,000 rows per commit.
   b. rows / 50 scattered rows get version 1 by UPDATE in transactions of 100, so the data lies on several levels. No full compaction; at least three levels must hold segments, else fail.
   c. docs and docs_vec through data.rs.
   d. ANALYZE, client::wait_idle, loaded.json (commit, hashes, rows, bytes, seconds, peak memory).
   Refuse when free space is under rows x 1,500 bytes, and any folder of another commit, seed or size.
2. gate4-combined works in the loaded folder. Its last step drops all branches and waits for idle, so the next run starts from the same main. Versions on main go on rising; keep them in the progress table.
3. Branches: 10,000 through SELECT branch_create(...), in the shape of gate2/branches.rs. First all wide ones with nothing written in between: c_table_bytes_added is the growth of the segment files, idle before and after; c_create is the time of each call. Then each branch writes its own 20 rows of points (15 updates, 5 deletes) in one transaction, chains link by link.
4. 200 of the branches also change docs: delete 5 rows and insert 5 with ids from 2,000,000 on, their vectors being those of other rows with the first component raised by 0.001 and the length set back to 1.
5. The window: drop caches, start the server once (c_server_starts), 60 seconds of warm-up, then 600 seconds, all through open_loop on their own connections, together:
   - c_read, judged: 1,000 per second on 8 connections on main, SELECT of all columns by primary key, uniform keys, as at Gate 2.
   - c_search, judged: 50 per second on 4 connections on main, the queries of data.rs, all 10,000 of them.
   - c_branch_read, reported: 200 per second on 4 connections: SET branch to a random branch, then one row, half of the time one of its own. The switch counts in the latency. T3 names no latency.
   - c_branch_search, reported: 5 per second on the 200 branches of step 4.
   - c_commit, reported: 200 per second on 4 connections: a random branch writes its next round of 20 rows; every tenth goes to 20 random rows of main.
   - 8 connections hold REPEATABLE READ transactions on random branches for the whole window and read the same 100 rows at its start and its end.
6. Correctness. Reads are checked at once with rows::check and the rule of gate2/branches.rs; a row whose round moved during the read may show either. Held transactions see the same twice. A branch search finds an inserted row first when asked with its vector, and never returns a row deleted there or added on another branch. Each fault, and each error but 40001 on commits, counts in c_wrong with branch and row. c_recall comes from exactly the searches that c_search times.
7. After the window, same process: read every branch: its 20 rows, 5 rows of up to 10 ancestors, 20 other rows. c_live is the number of branches that answered, c_written those whose own writes were all right. Then restart the server and repeat it for 1,000 branches.
8. Memory: t1_* from the cgroup for every phase; note the highest memory.peak and its phase. If the server is killed, restart nothing: write the record with t1_out_of_memory = 1 and the phase.
9. Also report: c_stored, the share of seconds in which sys.compaction showed writing, cache hits, rounds per read, bytes read per second, processor time of server and client. If the client used more than half of the cores, say so: it may have slowed the server.
10. If a rate cannot be kept up, the metric is saturated and its condition fails. Never lower a rate or move work out of the window to help.

Tests to write:
- all in it_gate4_combined.rs (integration), without a memory limit, 20,000 rows, 60 branches, 2,000 made-up vectors marked synthetic, windows of 3 seconds: a full run has no wrong answer and gives every metric; a second run on the same folder works.
- killing the load in each phase and starting again gives the right rows and versions.
- planted faults are counted: a missing SET branch, a held transaction restarted in the middle, a branch search answered from main.
- unit: free space and folder refusals; the mix over 100,000 draws.
- Linux only, ignored as slow: 2,000,000 rows, 1,000 branches, 50,000 vectors in 64 MB: the server survives.

Check: `cargo xtask check bench`, then `cargo test -p bench --features rivals --test it_gate4_combined`

Do not build: T4 alone (M20-S2), rivals, full-text load, any change to the product or report.rs. Do not run the gate.

Done when: one command gives every judged number from one window of one process, and each planted fault is counted.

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

## M20-S6 Script of window 4

- **Kind:** Build
- **Category:** Lab scripts
- **Stage:** 3
- **Runs after:** M20-S2, M20-S3

### Files

- Add: `lab/window/window-4.sh`
- Add: `lab/window/sweep-check.sh`
- Add: `lab/window/tests/window-4.sh`
- Change: `lab/window/README.md`

### How

1. List the steps of Gate 4 for the window kit.
2. Begin with the settings sweep, and stop before the gate when it disagrees with the defaults you agreed to in M18-S9.
3. Run T4 alone first. If it fails, end the window: the combined run cannot pass.
4. Collect what the owner has to see: disk traffic, memory limits, and recall counted through `psql`.
5. Run the whole list small in the Linux VM.

### Why

The defaults were chosen on another kind of computer. If they turn out wrong, that has to come out in the first hours. After the one-day load it would cost the window.

### Impact

Gate 4 is one command and can be tried for nothing. It unblocks M20-S4. Amber tier: read the rule in `sweep-check.sh`, because it decides whether the gate starts.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M20-S6 of docs/development-plan/M20-search-gate.md.

Read first: docs/development-plan/00-contracts.md A5, A8, A12, B16 and C6; DATABASE_SPEC.md 2, 9 and 11; docs/decisions/M18-S9.md (the agreed defaults and their table) and M20-S2.md; lab/window/ (all of it: kit.sh, server.sh, window-3.sh and regress.sh are the pattern); crates/bench/src/vector/sweep.rs and recall.rs; crates/bench/src/gate4/ (all of it); crates/base/src/settings/vector.rs; slice M20-S4 in the plan file above, whose checklist this script serves.

Goal: Write the script of window 4, so that Gate 4 runs unattended from an empty server to the judge, and prove it small in the Linux VM.

Files:
  - Add lab/window/window-4.sh, lab/window/sweep-check.sh, lab/window/tests/window-4.sh
  - Change lab/window/README.md

Build:
1. window-4.sh holds a list of steps for kit.sh and nothing else. Each real command is the run's own default: no scale, run count, rate or setting is changed.
2. Steps, in this order: prepare, setup, check-machine, datasets, build and facts as in window 1; vector-sweep over the whole dataset; sweep-check; vector-recall; regress.sh against the commit of Gate 3 from --with, for engine_get, engine_commit and sql_point; gate4-vector; t4-check; gate4-load; gate4-combined; by-hand; judge and report. Free space is checked as `quiet.sh --need-gb 400` does.
3. sweep-check.sh <sweep record> <commit>: apply the rule of M18-S9 to the record: the row with the lowest p99 among those with recall at 10 of at least 0.97. It agrees when that row is the pair of defaults in the commit, or when the defaults reach 0.97 too and their p99 differs from the best by no more than the spread of the runs. Otherwise it disagrees, prints both rows with recall, p99, bytes and rounds, and the window stops before gate4-vector. It changes no setting and gives no advice.
4. After a disagreement the owner decides. When the defaults change, there is a new commit: `start --commit <new>` on the same server runs every step again but those that prepare the machine. No result of Gate 4 exists by then, so nothing is thrown away. When the owner keeps the defaults, `sign sweep` with their reason lets the window go on.
5. t4-check: ask `bench judge gate4` for the T4 conditions of the gate4-vector records alone. If one failed, the window ends there.
6. Evidence, each with its command: during the judged window of gate4-vector 60 seconds of `iostat -x 1` and memory.max and memory.peak of the server's scope; by-hand, on the prepared folder of gate4-vector: for five ids drawn by the seed, the ten nearest through `psql` with the index and again after SET enable_indexscan = off, and how many agree; on the folder of the combined run: a branch made by hand, one row of docs deleted there, and its search on the branch and on main.
7. A step that ends with a finding does what window-2.sh does.
8. rehearse: small commands with --rehearsal: the sweep and the recall with --scale 50000, gate4-vector and gate4-combined at the sizes of their own tests. sweep-check is rehearsed with one record that agrees and one that does not. The judge must answer that the result does not count.
9. README.md: the steps, the estimated hours of each and which the rehearsal measures, and what a disagreement means.

Tests to write:
- tests/window-4.sh with the fake commands of M02-S9: the order above; a stop in each step goes on there; every real command is free of --scale, --runs and --rehearsal; a failed t4-check starts no load.
- tests/window-4.sh: sweep-check on hand-made records: the same row, a better row inside the spread, a better row outside it, defaults below 0.97, no row that reaches 0.97; only the first two agree. After a disagreement neither a new `start` on the same commit nor a crash gets to gate4-vector, and `sign sweep` without a reason is refused.

Check: `cargo xtask check bench`, then `shellcheck lab/window/*.sh lab/window/tests/*.sh`, then `lab/window/window-4.sh rehearse`

Do not build: a change to a run, to a default, to the judge, to kit.sh or server.sh. If the kit lacks something, stop and report it. Do not run the gate.

Done when: the rehearsal goes from start to the judge with one stop in the middle, no finished step ran twice, and a disagreeing sweep never reaches the gate by itself.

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

## M20-S4 Run Gate 4 and decide

- **Kind:** Gate
- **Category:** Gate 4
- **Stage:** 4
- **Runs after:** M20-S6

### Files

- Change: `lab/rivals/pgvector.md`
- Add: `docs/decisions/M20-S4.md`
- Add: `lab/results/gate4-vector/`
- Add: `lab/results/gate4-combined/`
- Add: `lab/results/vector-sweep/`
- Add: `lab/results/regress/`

### How

1. Tick every box under "Ready to rent". Read the limits and the choices behind them before any number exists.
2. Rent the server and start `lab/window/window-4.sh`. It repeats the settings sweep, then runs T4 alone, three full runs, then loads the large database and runs everything together, three full runs.
3. If the sweep disagrees with the defaults, decide before the gate starts.
4. Check recall, memory and disk traffic without our own tools.
5. Delete the server when the script says so. Decide: go on, fix and run again, or change the design.

### Why

The claim that search, branches and small memory go together is what sets this database apart. It has to be true in one process before more is built on it.

### Impact

M21 may start, or the work stops here with a written reason. Red tier: this decision is the basis for every public claim about vector search.

### Ready to rent

- [ ] All slices of M18, M19 and M20 up to M20-S6 are merged, CI is green, and you did both milestone checks and M19-S8.
- [ ] **Long runs green** (contracts A9): `lab/long-run/run.sh --proof <commit>` accepts the last seven long runs, the last of them on the commit you will run, and the nightly workflow, started by hand, is green on it. They repeat the crash suites that Gate 4 does not.
- [ ] `lab/window/window-4.sh rehearse` passed on that commit. Stop it once and start it again: no finished step runs twice.
- [ ] The workflow `lab-setup` is green on that commit.
- [ ] The planted faults were caught: the first four items of the milestone check below. If one was missed, rent nothing.
- [ ] You agreed to the defaults of `vector.probes` and `vector.rerank` in M18-S9 after seeing the whole table.
- [ ] You compared `crates/bench/src/gate4/report.rs` with spec section 2, word by word, and read the choices in `docs/decisions/M20-S1.md` to `M20-S3.md`, above all these: queries are rows of the table with their own row left out; searches come at 50 per second; everything is measured from outside, through the server; reads and searches are judged on main while the branches are read and written beside them. If you disagree with one, change it now. After the first number it is too late.
- [ ] You read `lab/rivals/pgvector.md`. Sign it or send it back.
- [ ] The commit is written down and frozen. `git status` is clean. You merge nothing into `main` until the window is closed.
- [ ] Price, stock, spending limit and the way to stop paying are looked up today. Expect 41 hours, at most 65. You can be reached about 6 hours after the start, when the sweep has its answer.

### Owner checklist

- [ ] Rent the server as in M02-S1, and read the name of the empty drive twice. Then `lab/window/window-4.sh start --host <host> --commit <commit> --with <commit of Gate 3> --lab-drive <drive> --hours 65`, and `lab/window/window-4.sh watch`.
- [ ] After the first hour read `lab/window/state/4/evidence/machine.md`. A drive p99 above 400 microseconds: delete the server and rent another kind.
- [ ] **The sweep.** If it agrees with the defaults, the script goes on by itself. If it does not, it stops and shows you both rows. Talk the table through before you decide: merge new defaults and start again on the new commit, on the same server, or keep them with `lab/window/window-4.sh sign sweep` and your reason. Never change a default after a number of Gate 4 exists.
- [ ] While `gate4-vector` searches, look once yourself: `ssh <host> iostat -x 1` must show well over 100 MB per second read from the lab drive. No reads would mean that a cache answers. The script keeps a sample, and `memory.max` and `memory.peak` of the server's scope: 67108864 at most.
- [ ] If T4 fails, the script ends the window. The combined run cannot pass, and the reason is easier to find in this run.
- [ ] If `gate4-combined` stops with a finding, stop here. The script keeps the folder. Do not start the run again, and do not delete the server before the evidence is with you.
- [ ] Read the recall that was counted without our tools, in `by-hand.md`: for five ids the ten nearest with the index and by the exact way. Good result: nearly all agree. Then the branch: the deleted row is gone there and still first on main.
- [ ] Look at the meaning, not only at the numbers: the dataset's text is on its Hugging Face page. For two of the ids read the titles of the ten neighbours. They should be about the same subject.
- [ ] Read `lab/results/regress/<commit>.md`: is the engine or a point query slower than at Gate 3, on this same server? It is not judged. A slowdown you cannot explain is a reason to look before you decide.
- [ ] `cargo run -p bench -- report <files>`, on your own computer. Read "Where we lose" first, then the notes about queries from outside the data and about changed data. Then `cargo run -p bench -- judge gate4 <files>`. Exit code 0 means every condition passed. Exit code 3 means that one failed or that something blocks the result.
- [ ] Distrust what is too good: a search p99 below ten times the drive's own p99, or recall of exactly 1.0, is more often a mistake than a success. Look into it while you still have the server.
- [ ] When the script prints `SAFE TO DELETE` and nothing above needs the machine any more, delete the server, check on the provider's page that billing has ended, and run `lab/window/window-4.sh close`.
- [ ] Decide. **Go:** every condition passed. **Fix and run again:** you know why one failed. Write new slices for M18 or an earlier milestone, then repeat every run on the new commit, in a new window. **Change:** a target cannot be reached with this design. Write what you would give up, and change the spec with its own date before anything is built. More clusters per search raise recall and time together, so changing that default after seeing a failure is a fix that needs all runs again.
- [ ] Add the result files, which the script copied to `lab/results/`, to this slice's branch, unchanged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M20-S4 of docs/development-plan/M20-search-gate.md.

Read first: DATABASE_SPEC.md 2, 9 (Milestone 4 gate) and 11; docs/development-plan/00-contracts.md A8, A10, B22 and C6; crates/bench/src/gate4/report.rs; docs/decisions/M20-S1.md, M20-S2.md and M20-S3.md; lab/rivals/pgvector.md; every result file named below; docs/decisions/M17-S6.md as a pattern.

Results from the owner (fill in before pasting):
- Commit of all runs: ____
- Limits and choices read before the first run (yes or no), and any that you changed: ____
- lab/rivals/pgvector.md signed (yes or no), reason if no: ____
- Result files of gate4-vector: ____
- Result files of gate4-combined: ____
- Runs that were stopped, repeated or thrown away, and why: ____
- Long runs green on this commit, as contracts A9 defines it (yes or no): ____
- Sweep: agreed with the defaults (yes or no), and what you decided if not, with your reason: ____
- Slower than at Gate 3 in lab/results/regress/, and the reason (or no): ____
- Every step of window 4 finished, `SAFE TO DELETE` printed, server deleted, hours paid: ____
- Disk traffic seen during searches, and memory.peak seen in the scope: ____
- Recall checked with psql: ids used, and how many of ten agreed for each: ____
- Neighbours read by a person, two examples: ____
- Branch checked by hand (yes or no, and what was seen): ____
- Exit code of `bench judge gate4`: ____
- Decision (go, fix and run again, or change the design): ____
- Reason for the decision in your own words: ____
- Decided by (GitHub login) and date: ____

Goal: Record what was run, what the judge said and what the owner decided. The results document and every correction of later files belong to M20-S5.

If a blank is empty, stop and ask for it. Never fill one in, never start a run, and never round, correct or leave out a number.

Files:
  - Change lab/rivals/pgvector.md
  - Add docs/decisions/M20-S4.md
  - Add lab/results/gate4-vector/, lab/results/gate4-combined/, lab/results/vector-sweep/, lab/results/regress/

Write:
1. Check that each named file is in its folder and that git shows it as added and not changed afterwards. Run `cargo run -p bench -- judge gate4 <files>`. If its exit code differs from the blank, or a file is missing, or files come from different commits, stop and report it.
2. lab/rivals/pgvector.md: change only the status line, to "Status: signed by <login> on <date>" or "Status: not signed", with the owner's reason.
3. docs/decisions/M20-S4.md, in the format of contracts A10. First paragraph: whether Gate 4 passed, how many conditions passed and failed, and the decision. If the judge lists blocked reasons, say there that the result does not count, and why.
4. A table with one row per condition of the judge: run, target, the spec's own words, measured in each run, limit, passed or failed. Quote the targets exactly: T1 "Everything below runs in 64 MB"; T2 "p99 point read under 1 ms"; T3 "10,000 live branches"; T4 "Vector search over 1 million vectors, 95% recall@10, p99 under 20 ms". Say that T2, T3 and T4 of the combined run come from one window of one server process.
5. A section "How it was measured", five sentences at most: through the server from outside, the three rates, where the queries come from, what was judged on main, and what was only reported.
6. A section "Not judged": recall for queries from outside the data and after 30% changes, filtered search, reads and searches on branches, pgvector in both memory sizes, the sweep against the defaults, the table of lab/results/regress/. Losses first.
7. A section "Runs": every run with its file, start time, number of runs, and every one that was stopped, repeated or thrown away with the owner's reason. A thrown-away run without a reason is a question to the owner.
8. A section "Decision": the owner's words, unchanged. With anything but a go add "Next": no slice of M21 may start, which slices have to be written, and that every run is repeated on the new commit, not only the failed one.
9. A failed condition is called failed. Do not write "close", "nearly" or "in practice". Do not quote text of the dataset: name ids and subjects only.

Check: `cargo run -p bench -- judge gate4 <files>` gives the exit code named in the blank (documents only otherwise)

Do not build: docs/milestone-4-results.md, changes to the plan, the spec or a switch (all M20-S5), a fix, a new measurement.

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

## M20-S5 Write the results and correct the later prompts

- **Kind:** Build
- **Category:** Results and corrections
- **Stage:** 5
- **Runs after:** M20-S4

### Files

- Add: `docs/milestone-4-results.md`
- Add: `docs/gpu-machine.md`
- Change: `DATABASE_SPEC.md`
- Change: `crates/base/src/settings/experimental.rs`
- Change: `crates/cli/tests/it_defaults.rs`
- Change: `docs/public-release-checklist.md`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/M21-gpu.md`
- Change: `docs/development-plan/M22-gpu-gate.md`
- Change: `docs/development-plan/M23-change-feed-views.md`
- Change: `docs/development-plan/M24-object-storage.md`
- Change: `docs/development-plan/M25-graph.md`
- Change: `docs/development-plan/M26-natural-language.md`

### How

1. Write the results in plain words, the failures and losses as clearly as the wins.
2. Compare what phase 4 built with the names and numbers in the later prompts, and correct the ones that are wrong.
3. After a go, turn vectors and full-text search on by default, and show that a database without them pays nothing.
4. Write down what a rented machine with an NVIDIA card must have, so that you can look for one when M21-S11 and M22-S3 come.

### Why

The next phase needs a different and expensive machine. Knowing what it must have, before money is spent, comes cheaper than changing it later.

### Impact

Phase 5 starts from true statements, and vector and text search are part of the product. It unblocks M21. Red tier: it changes the contracts, and defaults that every user gets.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M20-S5 of docs/development-plan/M20-search-gate.md.

Read first: docs/decisions/M20-S4.md (the decision; if it is not a go, only steps 1 and 2 apply); DATABASE_SPEC.md 2, 3, 4, 5, 6.7, 6.8, 9 and 13; docs/development-plan/00-contracts.md, all of it; docs/decisions/ for M18 to M20, M19-S8.md above all; docs/milestone-3-results.md as a pattern; the result files that M20-S4 names; crates/base/src/settings/experimental.rs; crates/cli/tests/it_defaults.rs; the public items of crates/search/src/lib.rs; lab/machine/README.md and lab/machine/this-machine.example.toml.

Goal: Publish the result of Gate 4 inside the repository, correct what later sessions will read, carry out the owner's decision on the switches, and prepare the choice of the GPU machine.

Files:
  - Add docs/milestone-4-results.md, docs/gpu-machine.md
  - Change DATABASE_SPEC.md, crates/base/src/settings/experimental.rs, crates/cli/tests/it_defaults.rs, docs/public-release-checklist.md
  - Change docs/development-plan/00-contracts.md, docs/development-plan/M21-gpu.md, docs/development-plan/M22-gpu-gate.md
  - Change docs/development-plan/M23-change-feed-views.md, docs/development-plan/M24-object-storage.md, docs/development-plan/M25-graph.md, docs/development-plan/M26-natural-language.md

Build:
1. docs/milestone-4-results.md, every number copied from `cargo run -p bench -- report <files>` or a result file, with the file's name beside it. In this order: (a) one paragraph: passed or failed, how many conditions, the decision; (b) T4 alone, quoted exactly with its test conditions, then measured in each run, limit, passed or failed; (c) T1, T2, T3 and T4 together, the same way, with the sentence that all come from one window of one process; (d) "Where we lose": every measure in which pgvector is better, with the memory each had; (e) what was reported and not judged: higher rates, filters, k = 100, queries from outside the data, after 30% changes, branches; (f) these reads beside Gate 2's, which were measured inside the engine and not through the server; (g) load and index build: seconds and peak memory; (h) the owner's blind judgement of search results from docs/decisions/M19-S8.md, as counts; (i) what the runs do not show: one dataset, one model, one language, English entity texts; (j) machine, commit, versions, settings, seeds, dataset hash and licence; (k) the commands to repeat it. A failed condition is called failed.
2. With a decision other than go: write the same document, add "What happens next" from docs/decisions/M20-S4.md, and stop here. Change no switch, no contract and no prompt.
3. Contracts and prompts. Compare the code of M18 and M19 with contracts B16, B17 and B21 and with every prompt of M21 to M26: types, functions, kernels, settings, files, metrics, error codes; numbers that Gate 4 settled. Look above all at what M21 needs: the form in which codes and vectors lie in blocks, the k-means step, how a search is split into reading and computing, the planner's vector and text rules, and the list for later phases in docs/decisions/M17-S7.md. Correct a line only when the code or a signed document proves it wrong. List each change in docs/decisions/M20-S5.md as file, slice, old line, new line, proof. Never change a target, a gate, a reserved id, or a slice's scope, stage or kind; list such a wish for the owner.
4. Run `python3 docs/development-plan/tools/check_plan.py` after the edits. It must report no error that was not there before.
5. DATABASE_SPEC.md: change the "Current milestone" line to "5 (GPU module)". Nothing else, unless the owner's decision settles a row of section 13.
6. experimental.rs: the defaults of vectors and full_text become true, and its unit test names exactly the eleven switches that are now on. Spec rule 4.1 says "Unused features cost nothing". The memory plan of M06-S2 gives VectorCentres a floor of 6 MB once vectors are on, so show that a database without a vector index can still use that memory as cache: run `cargo xtask bench engine_get`, `sql_point` and `engine_commit` with --save before, make the change, run them again, and compare the budget lines in the sys views. If a number is worse beyond its noise, stop and report it.
7. docs/gpu-machine.md, for the owner's rentals in M21-S11 and M22-S3. Two parts. "What we need and why": a dedicated x86_64 server, not a shared card; one NVIDIA card whose memory holds the largest test of M22 with room for hash tables, and the lowest generation that docs/gpu.md will support (M21-S1 fixes it, so leave it open); the card on a full 16-lane slot, because transfer time is part of the gate; a processor with AVX2 and at least 8 cores, or the comparison with our own CPU path would flatter the card; RAM for the test data twice, once for each server that is compared; a local NVMe drive; Linux with a driver that the chosen CUDA toolkit supports, and the right to install it; billing by the hour with a spending limit. "What to write down before renting": card model and memory, driver, slot, processor, RAM, drive, price per hour, how to stop paying, whether the disk is kept. Name no price and no provider's offer from memory; the owner looks them up. Say that this list is for Gate 5 (M22-S3), that M21-S11 needs only some x86_64 machine with one whole card of that generation for a day, and that no other slice needs a card.
8. docs/public-release-checklist.md: add open boxes that phase 4 brings: licences of stop word lists and stemmers in the notices, and a page for users of pgvector that says what is the same and what differs. Tick nothing.

Tests to write:
- it_defaults.rs: a new folder without config.toml creates a table with vector(3) and a tsvector column, both indexes, and answers one query of each; the folder refuses to open with experimental.vectors = false and names the switch.
- it_defaults.rs: a folder that used neither holds no row in the engine tables 80 to 99 and opens with both switched off.

Check: `cargo xtask check base cli`, then `python3 docs/development-plan/tools/check_plan.py`

Do not build: a new measurement or gate run, fixes in search, GPU code, a rental.

Done when: the results say plainly what passed and failed, every corrected line has its proof in the decision file, and the owner can look for a machine with docs/gpu-machine.md in hand.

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

The owner does these by hand. The first four belong to "Ready to rent" of M20-S4: do them before a server is rented, on your own computer and in the Linux VM, with result files and folders of the rehearsal. Do the rest after every slice has merged.

- **Judge an altered result:** copy one file of `lab/results/gate4-vector/`, set one of the three values of `v_recall` in `runs` to 0.9499, and run `cargo run -p bench -- judge gate4` with the copy in place of the original. Expect exit code 3 and T4 named as failed, although the median is still good. Delete the copy.
- **Take numbers from two processes:** in a copy of a `gate4-combined` file set `c_server_starts` to 2. Expect the combined condition to fail.
- **Fake data is refused:** in a copy add the note `synthetic: no recall`. Expect the answer that the result does not count.
- **Make search sloppy on purpose:** start the server on a folder with 50,000 real embeddings and an index, and in `psql` `SET vector.probes = 1;`. For two ids compare the ten nearest with the index and after `SET enable_indexscan = off;`. The ten neighbours must agree clearly less often. If they still agree fully, the check compares the index with itself: stop.
- **Search without a floor under it:** start `offshootdb serve` in 64 MB with `lab/machine/run-in-64m.sh`, create a table of vectors by hand, delete every row, and search. Expect zero rows and no error.
- **Defaults:** make a new database with default settings, create a vector index and a text index in it, then set `experimental.vectors = false` and start it again. Expect a refusal that names the switch.
- **Read the results aloud:** the first paragraph of `docs/milestone-4-results.md` must say what passed and what failed without a softening word. Follow three numbers from it back to the files.
- **Plan still sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`.
