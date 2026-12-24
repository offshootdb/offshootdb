# M04 · Compression benchmark and Gate 1

**Goal:** Measure the block format against Parquet, RocksDB, SQLite, DuckDB and PostgreSQL on generated and real data, then decide whether it is good enough to build an engine on.<br>
**Phase:** 1, block format and compression benchmark<br>
**Depends on:** M03<br>
**Spec:** sections 9 (Milestone 1 gate), 11, 12, 13<br>
**Switches:** none<br>
**Reserved ids:** none<br>
**Goes live when:** the owner records a go at Gate 1 in M04-S6. Until then nothing in M05 starts.

**What it needs from M02.** Building starts as soon as the slices named in contracts B24 are merged: M02-S2, M02-S5 and M02-S6 for M04-S1, and M02-S4 for M04-S3. It does not wait for the rented server or for the signed rivals. The gate does: no number of Gate 1 counts before M02-S7 is signed.

**One window.** Only M04-S6 needs a server. It runs in window 1 (contracts A12), right after M02-S1 and M02-S7, on the same machine. The list "Ready to rent" is in M02-S1.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M04-S1 | Scaffold: dataset trait and the gate 1 run | Build | 1 | M02-S2, M02-S5, M02-S6 |
| M04-S2 | Chat and tool call generators | Build | 2 | M04-S1 |
| M04-S3 | Orders, events, embeddings and real datasets | Build | 2 | M04-S1, M02-S4 |
| M04-S4 | Gate 1 measurements | Build | 2 | M04-S1 |
| M04-S5 | Open format questions | Build | 2 | M04-S1 |
| M04-S6 | Run Gate 1 and decide | Gate | 3 | M02-S7, M04-S2, M04-S3, M04-S4, M04-S5 |

## M04-S1 Scaffold: dataset trait and the gate 1 run

- **Kind:** Build
- **Category:** Benchmark tools
- **Stage:** 1
- **Runs after:** M02-S2, M02-S5, M02-S6

### Files

- Change: `Cargo.lock`
- Change: `crates/datagen/Cargo.toml`
- Change: `crates/datagen/src/lib.rs`
- Change: `crates/bench/Cargo.toml`
- Change: `crates/bench/src/lib.rs`
- Change: `crates/bench/src/runs.rs`
- Add: `crates/datagen/src/rng.rs`
- Add: `crates/datagen/src/words.rs`
- Add: `crates/datagen/src/fingerprint.rs`
- Add: `crates/datagen/src/chat.rs`
- Add: `crates/datagen/src/toolcalls.rs`
- Add: `crates/datagen/src/orders.rs`
- Add: `crates/datagen/src/events.rs`
- Add: `crates/datagen/src/embeddings.rs`
- Add: `crates/datagen/src/real.rs`
- Add: `crates/datagen/examples/show.rs`
- Add: `crates/datagen/tests/prop_words.rs`
- Add: `crates/bench/src/source.rs`
- Add: `crates/bench/src/gate1/mod.rs`
- Add: `crates/bench/src/gate1/ours.rs`
- Add: `crates/bench/src/gate1/size.rs`
- Add: `crates/bench/src/gate1/decode.rs`
- Add: `crates/bench/src/gate1/pointread.rs`
- Add: `crates/bench/src/gate1/verdict.rs`
- Add: `crates/bench/src/gate1/questions.rs`
- Add: `crates/bench/tests/it_ours.rs`

### How

1. Say what a dataset is: a name, a schema, and rows in key order from a seed.
2. Finish the parts that two later slices share: random numbers, the word list, the fingerprint, and the code that writes and reads a table in our own format.
3. Write the order of the gate 1 run, with each measurement still a stub. One dataset of one run is one part, so a stop costs minutes and not hours.
4. Register two named runs, `gate1` and `gate1-questions`.

### Why

Generators, measurements and format questions are written at the same time in the next stage. They share the dataset trait and one way to build our own blocks, so that two slices cannot measure two different things.

### Impact

`cargo xtask lab gate1` exists and stops with a clear message until its parts land. It unblocks M04-S2 to M04-S5. Amber tier: ours.rs decides what counts as our size.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M04-S1 of docs/development-plan/M04-compression-benchmark.md.

Read first: docs/development-plan/00-contracts.md A3, A4, A8, B0, B1, B3, C2; DATABASE_SPEC.md 6.3, 6.5, 9, 11, 12; docs/format.md; crates/format/src/ (the public API of M03); crates/bench/src/record.rs, runs.rs, progress.rs, manifest.rs, latency.rs, measure.rs and rivals/mod.rs.

Goal: Fix the dataset trait and the frame of the gate 1 run. Finish the code that later slices share. Leave generators and measurements as stubs that return NotSupported with their slice id.

Files:
  - Change Cargo.lock, crates/datagen/Cargo.toml, crates/datagen/src/lib.rs
  - Change crates/bench/Cargo.toml, crates/bench/src/lib.rs, crates/bench/src/runs.rs
  - Add crates/datagen/src/rng.rs, crates/datagen/src/words.rs, crates/datagen/src/fingerprint.rs
  - Add crates/datagen/src/chat.rs, crates/datagen/src/toolcalls.rs, crates/datagen/src/orders.rs, crates/datagen/src/events.rs, crates/datagen/src/embeddings.rs, crates/datagen/src/real.rs
  - Add crates/datagen/examples/show.rs, crates/datagen/tests/prop_words.rs
  - Add crates/bench/src/source.rs, crates/bench/src/gate1/mod.rs, crates/bench/src/gate1/ours.rs, crates/bench/src/gate1/size.rs, crates/bench/src/gate1/decode.rs, crates/bench/src/gate1/pointread.rs, crates/bench/src/gate1/verdict.rs, crates/bench/src/gate1/questions.rs
  - Add crates/bench/tests/it_ours.rs

Build:
1. datagen/src/lib.rs: trait Dataset: Send + Sync { name(&self) -> &str; kind(&self) -> Kind (Text, Table, Vectors); is_real(&self) -> bool; schema(&self) -> Arc<TableSchema>; clock(&self, scale: Scale) -> Option<WriteClock>; rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> }. RowIter is a boxed Send iterator of Result<Batch>. Rows are in key order, keys are unique, every batch but the last has 1,024 rows. Scale(n) means about n MiB of raw data. WriteClock { column, start_micros, tick_micros }: the time column that says when a row was written, and a tick in which about 10 rows are written. raw_bytes(&Batch): fixed types at their width, text, bytes and json as length plus 4, nulls as 0. synthetic() lists the five generators.
2. rng.rs, complete: DataRng over ChaCha8 (rand_chacha), new(seed, label, part), next_u64, below(n) without bias, chance(num, den), pick. The output must be the same on every platform. So no part of datagen may call ln, exp, powf, sin or any other function whose result depends on the system's maths library. Only + - * / and sqrt on floats are allowed. Say so at the top of the file.
3. words.rs, complete: 30,000 made-up words from syllable tables, short words at the frequent ranks, no word list copied from anywhere. Zipf sampling with exponent 1 through a table of cumulative integer weights (2^40 / rank) and a binary search. sentence(rng, n) with capitals and punctuation, and a small set of words with two-byte and three-byte UTF-8 letters.
4. fingerprint.rs, complete: 64-bit FNV-1a over a canonical form of each value (type tag, null flag, little-endian bytes), independent of batch boundaries.
5. examples/show.rs: `cargo run -p datagen --example show -- <dataset> --seed 1 --rows 20` prints rows for a person to read, then the fingerprint and raw bytes at scale 1.
6. bench/src/gate1/ours.rs, complete, over the public API of crates/format only. OurTable::build(dataset, seed, scale, spec: BlockSpec) sets RowMeta to branch MAIN, put, and seq = 1 + (time - start_micros) / tick_micros, or 1 + row / 10 without a clock. A null time, or one before the start, counts as the start. Equal sequence numbers everywhere would flatter us. It keeps all blocks, long value blocks and dictionaries in memory. sizes() gives block_bytes, long_bytes, dictionary_bytes, internal_bytes (the three internal columns), blocks and keys, so nothing we would store is left out. decode_all(&mut self) opens every block with its checksum, reads the row metadata and every column of every batch into reused vectors, and returns the raw bytes. read_in_block(block, key) opens the block, finds the key and reads every column; a long value counts as its pointer. read_long resolves it. verify() decodes everything and compares fingerprints with the input. A table that fails verify never yields a size.
7. gate1/mod.rs, complete: datasets = synthetic() at args.scale (default 1000) plus every manifest in lab/datasets, whole (with --rehearsal cut to the same scale). One dataset of one run is one part of progress::each_part, and a part returns its Gathered, histograms as buckets, so that a restart knows what run 1 chose. For each run and dataset call size::measure, then, unless the kind is Vectors, decode::measure and pointread::measure. Each takes (&DatasetRun { dataset, seed, scale, run, work_dir, postgres_bin }, &mut Gathered). Gathered has add_value(metric, system, unit, value), add_latency(metric, system, &Histogram), add_system(SystemInfo), note(text), and set(key, value) and get(key) for settings, so that run 2 knows which profile run 1 chose. It turns the runs into Metric entries. Write one RunRecord per dataset, then print the report and the verdict. Any error stops the run before a record of that dataset is written.
8. Signatures left as stubs: verdict::judge(&[RunRecord]) -> Result<Verdict>; questions::run(&RunArgs); source::open_real(&DatasetManifest, &Path) -> Result<Box<dyn Dataset>>; in real.rs trait RawSource { rows(&self) -> Result<RowIter<'_>> } and RealDataset::new(name, kind, schema, key: RealKey (Columns or RowNumber), clock: Option<WriteClock>, source: Arc<dyn RawSource>).
9. runs.rs: add `gate1` with its judge, and `gate1-questions`.

Tests to write:
- prop_words.rs (property): fixed fingerprints for seeds 1, 2 and 3; below(n) stays in range; the most frequent word appears about twice as often as the second.
- it_ours.rs (integration): a small dataset inside the test (3,000 rows, all column types, nulls, one 20 KB text) passes verify hot and cold; 500 random keys read back equal; sizes() adds up to the bytes held; 0 rows and 1 row work.
- it_ours.rs: with measurements replaced by the test, a run stopped in run 2 goes on there, with the profile run 1 chose, and the record equals one without a stop except for its notes.
- unit: raw_bytes on each type; `gate1` returns NotSupported and writes no file.

Check: `cargo xtask check datagen bench`, then `cargo test -p bench --features rivals`

Do not build: generators (M04-S2, M04-S3), measurements and gate rules (M04-S4), questions (M04-S5), any change to crates/format.

Done when: the check passes, our own table round-trips hot and cold, and `gate1` names the slice it waits for.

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

## M04-S2 Chat and tool call generators

- **Kind:** Build
- **Category:** Test data
- **Stage:** 2
- **Runs after:** M04-S1

### Files

- Change: `crates/datagen/src/chat.rs`
- Change: `crates/datagen/src/toolcalls.rs`
- Add: `crates/datagen/tests/prop_chat.rs`
- Add: `crates/datagen/tests/prop_toolcalls.rs`

### How

1. Generate chat messages for tenants of very different sizes, in key order, without holding them in memory.
2. Generate tool calls as valid JSON with repeated keys, nesting and a few very long outputs.
3. Copy the habits of real data that matter for compression: repeated prompts, common phrases, odd lengths.
4. Record a fingerprint per seed, so the data can never change unnoticed.

### Why

Agent and chat data is what the database is meant to be best at. Text that is too random or too regular would make the size results meaningless.

### Impact

Gate 1 has its two text-heavy datasets, the same on every machine. It unblocks M04-S6. Green tier: test data only.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M04-S2 of docs/development-plan/M04-compression-benchmark.md.

Read first: docs/development-plan/00-contracts.md A4, A8, B1; DATABASE_SPEC.md 11 and 12; crates/datagen/src/lib.rs, rng.rs, words.rs and fingerprint.rs (from M04-S1, final); docs/decisions/M02-S8.md (serde_json in tests).

Goal: Write the Chat and Tool calls datasets. They must stream in key order in constant memory, give the same bytes for the same seed on every platform, and carry the repetition that real chat and agent logs have.

Files:
  - Change crates/datagen/src/chat.rs, crates/datagen/src/toolcalls.rs
  - Add crates/datagen/tests/prop_chat.rs, crates/datagen/tests/prop_toolcalls.rs

Build:
1. Both files open with a comment: this data is made up, what it imitates, what it leaves out, and that results on it must always be shown beside a real dataset. Every distribution below is a named constant with a comment.
2. Chat schema: tenant i64, session uuid, seq i32, role text, created timestamptz, body text. Key: tenant, session, seq. Kind Text.
3. Chat tenants: 200. Shares follow 1/rank, and the seed decides which tenant gets which rank, so the large ones are spread over the key range. Split the row count with integer arithmetic so that the shares add up exactly. A tenant may have 0 rows at a small scale.
4. Chat sessions, per tenant in time order: start times rise over 180 days from 2026-01-01T00:00:00Z. The session id is a version 7 UUID made from the start time in milliseconds and random bits. Starts differ by at least 1 ms, so ids rise and key order needs no sort. Lengths come from a fixed table between 2 and 200 messages with a median of about 8.
5. Chat messages: 30% of sessions open with a system message, taken unchanged from the tenant's own set of 20 prompts of 100 to 600 words. Then user and assistant take turns, and one assistant message in ten is followed by a tool message holding one line of JSON. User messages have 3 to 60 words. Assistant messages have 40 to 400 words in paragraphs, 15% with a fenced code block and 10% with a list. A quarter of all sentences start with one of the tenant's 300 stock phrases. 3% of messages use the non-ASCII words. One message in 500 is empty. One in 1,000 is a pasted document of 9 to 60 KB, which crosses the 8 KB limit for long values. Gaps between messages are 1 to 120 seconds, with random microseconds.
6. Tool calls schema: tenant i64, run uuid, step i32, tool text, status text, started timestamptz, duration_ms i32, arguments json, result json, error text (nullable). Key: tenant, run, step. Kind Text. Tenants and run ids are made as in chat, with 50 tenants and runs of 1 to 80 steps.
7. Tool calls content: 30 tools (search, read file, run command, HTTP request, database query and so on), chosen by 1/rank. Each tool has a fixed set of argument keys and one result shape, up to 4 levels deep, with arrays of objects that repeat the same keys. Values mix words, numbers, booleans, null, ISO times, paths and ids. Result sizes: 90% under 2 KB, 9% from 2 to 32 KB, 1% from 32 to 200 KB. The large ones are log output: lines with a time, a level, a path and a message, stored as one JSON string. status is ok for 92%, error for 6%, timeout for 2%; error text is set only when status is not ok, and comes from 40 templates. JSON is written without spaces, keys in a fixed order per tool, with every control character, quote and backslash escaped.
8. clock(): created and started, with a tick chosen so that about 10 rows fall in each tick at the given scale.
9. Rows for a scale come from a constant ROWS_PER_MIB in each file, measured once, so that Scale(n) gives n MiB of raw data within 20%.
10. Memory: at most one session or run and one batch at a time, whatever the scale. No float arithmetic is needed anywhere here, so use none.

Tests to write:
- prop_chat.rs and prop_toolcalls.rs, each (property): recorded fingerprints for seeds 1, 2 and 3 at Scale(1), which CI checks on three platforms; the same seed twice gives equal batches; two seeds differ; keys rise strictly by base::keyenc order over random seeds; every batch but the last has 1,024 rows; raw size within 20% at Scale(1) and Scale(8).
- prop_chat.rs: at Scale(8) the largest tenant holds between 10% and 25% of the rows; there is at least one body over 8 KB and one empty body; all text is valid UTF-8 and some of it is not ASCII; sequence numbers in a session start at 0 without gaps.
- prop_toolcalls.rs: every arguments and result value parses with serde_json (a test dependency, already approved); error is null exactly when status is ok; at Scale(8) at least one result is over 32 KB.
- unit: Scale(0) gives no rows and no error.

Check: `cargo xtask check datagen`

Also run `cargo run -p datagen --example show -- chat --seed 1 --rows 20` and the same for toolcalls, and paste two rows of each in your final answer, so that a person can judge them.

Do not build: other datasets (M04-S3), anything in crates/bench, a claim that this data is realistic enough to stand alone.

Done when: both datasets stream in key order, the fingerprints are recorded and stable, and the JSON is always valid.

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

## M04-S3 Orders, events, embeddings and real datasets

- **Kind:** Build
- **Category:** Test data
- **Stage:** 2
- **Runs after:** M04-S1, M02-S4

### Files

- Change: `crates/datagen/src/orders.rs`
- Change: `crates/datagen/src/events.rs`
- Change: `crates/datagen/src/embeddings.rs`
- Change: `crates/datagen/src/real.rs`
- Change: `crates/bench/src/source.rs`
- Add: `crates/datagen/tests/prop_tables.rs`
- Add: `crates/datagen/tests/prop_real.rs`
- Add: `crates/bench/tests/it_source.rs`

### How

1. Generate orders, sensor events and random vectors from a seed.
2. Open an approved real dataset only after its hash has been checked.
3. Convert its columns to our types without changing a value, and fail loudly when that is impossible.
4. Put its rows in key order.

### Why

Business tables, sensor readings and vectors stress different encodings. Real data is the check on all of them, and a changed or unapproved file would make a result impossible to repeat.

### Impact

All five datasets of the spec and every approved real one can be loaded the same way. It unblocks M04-S6. Green tier: test data and loaders only.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M04-S3 of docs/development-plan/M04-compression-benchmark.md.

Read first: docs/development-plan/00-contracts.md A3, A4, A8, A9, B1; DATABASE_SPEC.md 11 and 12; crates/datagen/src/lib.rs, rng.rs, words.rs, fingerprint.rs and real.rs (from M04-S1); crates/bench/src/source.rs, manifest.rs and rivals/parquet.rs; lab/datasets/README.md, every manifest in lab/datasets/, and docs/decisions/M02-S4.md.

Goal: Write the Orders, Events and Embeddings datasets, and load the approved real datasets through the same trait.

Files:
  - Change crates/datagen/src/orders.rs, crates/datagen/src/events.rs, crates/datagen/src/embeddings.rs, crates/datagen/src/real.rs
  - Change crates/bench/src/source.rs
  - Add crates/datagen/tests/prop_tables.rs, crates/datagen/tests/prop_real.rs
  - Add crates/bench/tests/it_source.rs

Build:
1. Each generator file opens with a comment: the data is made up, what it imitates and what it leaves out. Distributions are named constants. Streaming, constant memory, ROWS_PER_MIB measured once so that Scale(n) is n MiB within 20%. Only + - * / and sqrt on floats.
2. Orders (Table), key order_id i64, rising with gaps of 1 to 5: customer i64 (1/rank over 100,000), product i32 (1/rank over 20,000), quantity i16 (mostly 1 to 5, up to 500), unit_price decimal(12,2) fixed per product, discount decimal(4,2) (0 for 70%), total decimal(14,2) computed exactly from the other three with half-up rounding, order_date date, ship_date date (null for 8%, otherwise 0 to 14 days later), status text (6 values), country text (60 two-letter codes by 1/rank), comment text (null for 40%, else 3 to 25 words), updated timestamp. Order dates rise with order_id over three years. clock is updated.
3. Events (Table), key device i64, ts timestamp: 5,000 devices, one reading every 10 seconds with up to 200 milliseconds of jitter, and gaps where a device is offline. temperature f64 is a random walk in tenths, humidity f64 a random walk in hundredths (each an integer divided by 10 or 100), voltage f32 falling slowly in thousandths, raw f64 with full-precision noise, status i16 (0 for 99%). Each reading is null for 0.5% of rows. raw is NaN for 0.01%. More data means more readings per device, not more devices. clock is ts.
4. Embeddings (Vectors), key id i64: embedding vector(1536). Each component is the sum of 12 uniform values minus 6, then the vector is scaled to length 1 with sqrt. The comment says that random vectors are fine for size and useless for recall. No clock.
5. source.rs, open_real (needs the feature `rivals`, otherwise NotSupported): load the manifest, which refuses an unapproved one, then verify every file's length and SHA-256 before opening any. Hash each file once per process. Then read the files in manifest order with the Arrow reader, only the listed columns, 1,024 rows at a time.
6. Conversions, exactly these: the same integer width, or a narrower one when every value fits; floats of the same width; text; bool; dates; timestamps in milliseconds, microseconds or nanoseconds to microseconds, where a remainder is an error; text to uuid and text to timestamptz (RFC 3339 with an offset); a list of 1,536 floats to vector(1536). 64-bit list values are rounded to f32, which is what any vector column does. Note it in DatasetInfo. A null in a column not marked nullable, a value that does not fit, a list of another length, or a column missing in one file is Error::Corrupt or InvalidArgument with the file, column and row number. Never put the value in the message: it may be personal.
7. DatasetInfo: source from the manifest, sha256 = SHA-256 over the listed file hashes in order.
8. real.rs, RealDataset. RowNumber: add a first column `row` i64 from 0 and keep the file order. Columns: collect all rows, sort by base::keyenc::encode_key, and emit batches of 1,024. Refuse more than 8 GB of raw data for the sorted case, and refuse duplicate keys with their count. Scale(0) means all rows; Scale(n) stops after about n MiB. The seed is ignored. clock: created_date for oasst1, tpep_pickup_datetime for the taxi data when present, else none. open_real reads that column once and takes its 1% and 99% points as start and end, because the taxi data holds some impossible dates; tick = (end - start) x 10 / rows, at least 1.
9. datagen reads no files itself, because contracts A3 does not exempt it. Only source.rs does.

Tests to write:
- prop_tables.rs (property), for all three generators: recorded fingerprints for seeds 1, 2 and 3 at Scale(1); keys rise strictly; raw size within 20% at Scale(1) and Scale(8); batches are full. Orders: total equals the formula. Events: NaN, null and at least one gap are present at Scale(8). Embeddings: each length is 1 within 0.0001.
- prop_real.rs (property), with an in-memory RawSource: random row orders give the same sorted output; duplicates are refused; row numbers have no gaps; 0 rows work.
- it_source.rs (integration, feature `rivals`): small Parquet files written by the test. Each conversion works; each refusal in step 6 names file, column and row and does not contain the value; one changed byte is refused before any row is read; a manifest without approval is refused.
- it_source.rs, ignored with the reason "needs the lab datasets": each approved dataset opens and its row count equals the manifest.

Check: `cargo xtask check datagen bench`, then `cargo test -p bench --features rivals --test it_source`

Do not build: downloads, new manifests (M02-S4), chat and tool calls (M04-S2), measurements (M04-S4).

Done when: three generators have stable fingerprints, an altered or unapproved file cannot be read, and no conversion changes a value silently.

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

## M04-S4 Gate 1 measurements

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M04-S1

### Files

- Change: `crates/bench/src/gate1/size.rs`
- Change: `crates/bench/src/gate1/decode.rs`
- Change: `crates/bench/src/gate1/pointread.rs`
- Change: `crates/bench/src/gate1/verdict.rs`
- Add: `crates/bench/tests/it_gate1.rs`

### How

1. Measure the size of each dataset in every system, after each has finished its background work.
2. Measure how fast one thread decodes our hot blocks and the same data in Parquet, both from memory.
3. Time single row reads from hot blocks in memory.
4. Apply the four rules of the spec, with the limits written in the code and nowhere else.

### Why

The gate decides whether years of work are built on this format. The measurement has to lean against us wherever it could lean either way, and nobody may be able to adjust it on the day.

### Impact

One command measures and judges the four rules. It unblocks M04-S6. Red tier: read it in full, because a mistake here approves the wrong format.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M04-S4 of docs/development-plan/M04-compression-benchmark.md.

Read first: docs/development-plan/00-contracts.md A8, B3, C6; DATABASE_SPEC.md 6.3, 9 (Milestone 1 gate), 11 and 12; crates/bench/src/gate1/mod.rs and ours.rs (from M04-S1, final); crates/bench/src/record.rs, runs.rs, latency.rs, measure.rs, rivals/mod.rs and rivals/parquet.rs; the files in lab/rivals/.

Goal: Measure size, decode speed and single row reads, and judge them by the four rules of the spec. Where a choice could favour us or the rival, favour the rival and record the choice in the decision file.

Files:
  - Change crates/bench/src/gate1/size.rs, crates/bench/src/gate1/decode.rs, crates/bench/src/gate1/pointread.rs, crates/bench/src/gate1/verdict.rs
  - Add crates/bench/tests/it_gate1.rs

Build:
1. size.rs. Ours: build the table cold and hot with the default BlockSpec (65,536 bytes, long values over 8,192), run verify(), then report cold_bytes and hot_bytes = blocks + long value blocks + dictionaries. Also report cold_bytes_with_index = cold_bytes + 24 bytes per block, and cold_bytes_with_index_and_filter = that + 10 bits per key. The engine will add these pages later (spec 6.3), and the rivals already include theirs. Report internal_bytes on its own.
2. Rivals: all of rivals::ALL. In the first run load every profile, settle, check the row count and fingerprint of a full scan, and take size_on_disk. Keep the smallest profile per system. Later runs load only that one. Metric rival_bytes per system; every rejected profile's size goes into the settings map. For Vectors nothing more is measured.
3. decode.rs, one thread, everything in memory. Ours: OurTable::decode_all on the hot table, which includes checksums and row metadata, because a real scan needs both. Parquet: decode_native for every profile, keeping the fastest, even when another profile won on size. Both are divided into the same raw_bytes, so the ratio is a ratio of times. Use measure::throughput with 5 seconds of warm-up and at least 10 seconds per run. Swap the order of the two systems from run to run. Metric decode, unit bytes_per_second.
4. Equal instructions: our kernels pick AVX2 at run time, while Arrow is compiled for whatever the build allows. When the processor has AVX2 and this program was built without it, return InvalidArgument with the text: set RUSTFLAGS="-C target-cpu=native". Record the build's target features in settings.
5. Equal work: if our reader does not check UTF-8 when it decodes text, have the Parquet side read text columns as binary, so that it does not pay for a check we skip. Record which case applies.
6. pointread.rs. Use the hot table. Prepare 1,000,000 uniform random existing keys per run, with the number of the block that holds each. Finding the block is the index's work and is not timed. Time each read alone: open the block with its checksum, find the key, read every column, black_box the row. Metric point_read in nanos, from a Histogram. Also report point_read_opened (checksum already checked, as in a warm cache) and point_read_with_long (long values resolved). If all blocks together are smaller than 256 MB, add a note that the processor cache may help.
7. verdict.rs. The limits are constants beside the spec's own words: "no more than 15% larger than Parquet with zstd level 3", "smaller than RocksDB with zstd", "decodes at least 3x faster than Parquet with zstd", "One row can be read from an in-memory hot block in under 20 microseconds". No argument, setting or environment variable reaches this file.
8. For every dataset that is not Vectors, use the median over runs: rule 1 passes when cold_bytes_with_index <= 1.15 x the smallest Parquet; rule 2 when cold_bytes_with_index_and_filter < the smallest RocksDB; rule 3 when our decode >= 3.0 x the fastest Parquet; rule 4 when the p99 of point_read < 20,000 nanos. The spec names no percentile for rule 4. p99 is the strict reading; print p50 beside it. A missing metric is a failed condition with measured None.
9. Verdict.blocked is non-empty, and the gate is then not passed, when: any record has gate_problems(); records come from different commits, machines or seeds; chat, toolcalls, orders, events or embeddings is missing; there is no real Text or no real Table dataset; the target features setting is missing. The verdict passes only with every condition true and nothing blocked.
10. The report line for embeddings gives sizes only and says that no rule applies.

Tests to write:
- all in crates/bench/tests/it_gate1.rs. With hand-made records: each rule exactly at its limit, just inside and just outside (1.15 passes, equal to RocksDB fails, 3.0 passes, 20,000 nanos fails).
- one failing dataset among passing ones fails the gate; embeddings never fail it; each blocked reason alone blocks it; a missing metric fails.
- integration, feature `rivals`: a small dataset inside the test goes through size, decode and point read for all rivals except PostgreSQL and gives every named metric. No test asserts a speed or a size ratio.
- a rival that returns one changed value stops the run with an error.

Check: `cargo xtask check bench`, then `RUSTFLAGS="-C target-cpu=native" cargo test -p bench --features rivals --test it_gate1`

Do not build: other block sizes or limits (M04-S5), any change to ours.rs, the format or a rival. Do not run the gate and do not report whether a rule is met: that is M04-S6.

Done when: `bench judge gate1` gives the right answer on every hand-made record, and nothing outside verdict.rs can change a limit.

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

## M04-S5 Open format questions

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M04-S1

### Files

- Change: `crates/bench/src/gate1/questions.rs`
- Add: `crates/bench/tests/it_questions.rs`

### How

1. Measure four block sizes on every dataset, changing nothing else.
2. Measure how many bytes are lost to padding when a block holds fewer than 1,024 wide rows.
3. Measure four limits for storing long values apart.
4. Measure what each encoding contributes, by leaving it out.
5. Print tables. The choice is the owner's, in M04-S6.

### Why

The spec left three questions open until they could be measured. After the storage engine exists, each of them is much more expensive to change.

### Impact

The owner can settle the open rows of spec section 13 with numbers. It unblocks M04-S6. Green tier: a measuring tool that changes nothing else.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M04-S5 of docs/development-plan/M04-compression-benchmark.md.

Read first: docs/development-plan/00-contracts.md A8 and B3; DATABASE_SPEC.md 6.5, 11 and 13; docs/format.md (bit-packing, batches, long values, limits); crates/bench/src/gate1/mod.rs and ours.rs (from M04-S1, final); crates/format/src/block.rs, header.rs, picker.rs, longvalue.rs and encoding/mod.rs; crates/bench/src/measure.rs and latency.rs.

Goal: Write the run `gate1-questions`, which measures the open questions of spec section 13. It reports numbers and recommends nothing.

Files:
  - Change crates/bench/src/gate1/questions.rs
  - Add crates/bench/tests/it_questions.rs

Build:
1. One RunRecord per dataset, for the same datasets as gate1 (the five generators at a default scale of 200, and every approved manifest whole). The variant goes in Metric.system, for example "block_16k". Every variant is built from the same rows, passes OurTable::verify(), and changes one thing only. The base is a 65,536 byte block with long values over 8,192.
2. Block size: 16,384, 65,536, 131,072 and 262,144 bytes, set in both BlockSpec.target_bytes and TableSchema.block_bytes. Metrics q1_cold_bytes, q1_hot_bytes, q1_decode (bytes_per_second, one thread, measured as OurTable::decode_all), q1_point_read (nanos, 200,000 uniform random rows, block opened with its checksum) and q1_rows_per_block. If docs/format.md forbids a size, write a note with the limit it names. Do not go round it.
3. Padding: for each block, take the columns whose encoding packs whole batches of 1,024 values, directly or as a child (bit-packed, frame of reference, delta, dictionary codes, and what else docs/format.md marks as packed). The padding share of such a column is 1 - rows / (1,024 x batches). Multiply it by the bytes of its packed part, which the header gives. Sum over all blocks. Metrics q2_padding_bytes and q2_padding_share (of the stored bytes), each for the four block sizes, plus the share of blocks that hold fewer than 1,024 rows. Write in the decision file where this is exact and where it is an estimate. If the header does not give the packed part, use the whole column length and call the result an upper bound.
4. Long value limit: 2,048, 4,096, 8,192 and 16,384 bytes, on datasets that have a text, json or bytes column. Metrics q3_cold_bytes and q3_hot_bytes (long value blocks included), q3_scan_other (decode of all columns except the long ones), q3_point_read (row without resolving) and q3_point_read_long (row with its long value resolved). When a dataset has no value over 2,048 bytes, write one note and skip it.
5. Encodings: take the rows of up to 200 blocks spread evenly over the table, column by column. For each column chunk, encode it with every encoding of the registry in encoding/mod.rs whose estimate() is not None and that the temperature allows (hot never uses zstd). Keep each size. Then, for each encoding, the cost of leaving it out is the sum over chunks of (smallest size without it - smallest size with it). Metrics q4_loss_bytes and q4_loss_share per encoding, for hot and cold apart, and q4_chosen, the number of chunks where it was the smallest. Also q4_picker_gap: how much larger the picker's real choice is than the smallest single encoding, which shows how good the sampling is. This works from outside through the Encoding trait. Do not add a switch to crates/format.
6. Internal columns: q5_internal_bytes with the sequence numbers that ours.rs assigns, and again with one sequence number for all rows. The difference shows what compaction could save by levelling old sequence numbers. If ours.rs offers no way to set them, compute the second case by encoding the sequence column alone.
7. The printed report has one table per question, variants as columns and datasets as rows, with the base marked. Under each table one line says what was held constant. It names no winner. Latency tables show p50, p99 and p99.9.
8. Long runs lose work when they stop. One dataset of one run is one part of progress::each_part (contracts A8). Write each dataset's record as soon as its last run is done.

Tests to write:
- all in crates/bench/tests/it_questions.rs (integration). A small dataset inside the test (rows of about 3 KB) gives every q1 to q5 metric, and q2 reports padding above zero.
- 2,048 narrow integer rows in one block give a padding of exactly zero.
- a column of one repeated value: leaving out the constant encoding costs bytes, leaving out zstd in hot blocks costs none.
- a dataset without long values gives the note and no q3 metric.
- a second start with the same commit, seed and scale measures no finished part again.
- no two variants differ in more than one setting (checked on the list of variants).

Check: `cargo xtask check bench`

Do not build: gate rules (M04-S4), changes to the format, the picker or any default. Recommend no value in code, report or final answer; the owner decides in M04-S6.

Done when: one command writes all five tables for a small dataset, and each variant differs from the base in one thing.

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

## M04-S6 Run Gate 1 and decide

- **Kind:** Gate
- **Category:** Gate 1
- **Stage:** 3
- **Runs after:** M02-S7, M04-S2, M04-S3, M04-S4, M04-S5

### Files

- Add: `docs/milestone-1-results.md`
- Add: `docs/decisions/M04-S6.md`
- Add: `lab/results/gate1/`
- Add: `lab/results/gate1-questions/`
- Change: `DATABASE_SPEC.md`

### How

1. Read the limits and tick "Ready to rent" in M02-S1 before any number exists.
2. Let window 1 run the questions and, after your signature of the rivals, the gate, three full runs each.
3. Read the results, the losses first. When the script says `SAFE TO DELETE`, delete the server.
4. Decide: go on, fix and run again, or change the design. Settle the three open format questions.
5. Paste the prompt. It writes the results document and lists every later prompt that your decisions change.

### Why

Everything after this stands on the block format. This is the cheapest moment to find out that it is not good enough.

### Impact

M05 may start, or the work stops here with a written reason. Red tier: this decision fixes the format the engine is built on.

### Owner checklist

- [ ] Before renting: check that all M04 slices are merged. Check out `main` and run `git status`. It must be clean.
- [ ] Before renting, and before any number exists, open `crates/bench/src/gate1/verdict.rs` and compare its four limits with spec section 9, word by word. Read the choices recorded in `docs/decisions/M04-S4.md`, above all these: our size includes an allowance for index and filter pages, and the 20 microsecond rule is judged at p99, because the spec names no percentile. If you disagree with a choice, say so now. After the run it is too late.
- [ ] In window 1 the script checks each real dataset, waits for a quiet machine before each measuring step, and runs `gate1-questions`. Then it waits for your signature of the rivals (M02-S7) and runs `gate1` built with `RUSTFLAGS="-C target-cpu=native"`. Each makes three full runs. `lab/window/window-1.sh watch` shows where it is.
- [ ] If a step stops with an error, keep the output, find the cause, and give `start` again. Finished parts stay as they are. Never start again with other settings.
- [ ] On your own computer run `cargo run -p bench -- report lab/results/gate1/*.json` and read "Where we lose" first. Then run `cargo run -p bench -- judge gate1 lab/results/gate1/*.json`. If files of an older run lie in that folder, name only the files of this run. Exit code 0 means every condition passed on every dataset. Exit code 3 means at least one failed or the result does not count.
- [ ] Look for numbers that are too good. A decode speed near the machine's memory bandwidth, or a size far below every rival, is more often a mistake than a success. Compare the three runs with each other: a spread above 5% means the machine was not quiet. Find the cause while you still have the server, and repeat the whole run with `lab/window/window-1.sh again gate1 --reason "<cause>"`.
- [ ] Check one size without our code: the script wrote the taxi data to one Parquet file with the DuckDB command line, zstd level 3, and noted its size in `lab/window/state/1/evidence/by-hand.md`. Compare it with the Parquet size in the result. They should be close. If DuckDB's file is clearly smaller, our Parquet settings are not the best ones, and the result does not stand.
- [ ] When the script prints `SAFE TO DELETE` and nothing above needs the machine any more, delete the server, check on the provider's page that billing has ended, and run `lab/window/window-1.sh close`. Your decision needs no server.
- [ ] Decide. **Go:** every condition passed. **Fix and run again:** a condition failed and you know why. Write new slices for M03, then repeat the whole gate in a new window, never only the failed part. **Change:** the design is wrong, so `docs/format.md` goes back to M03-S1 and M03-S2. If a gate itself looks wrong, write down why and decide it as a change to the spec with its own date, not as part of reading this result.
- [ ] Decide the three open rows of spec section 13: block size, padding, and the limit for long values. Keeping the default is a decision too.
- [ ] Add the result files, which the script copied to `lab/results/`, to this slice's branch, unchanged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M04-S6 of docs/development-plan/M04-compression-benchmark.md.

Read first: DATABASE_SPEC.md 9, 11, 12 and 13; docs/development-plan/00-contracts.md A8, A10, B3, B25 and C1; docs/decisions/M02-S1.md, docs/decisions/M02-S7.md, docs/decisions/M04-S4.md and docs/decisions/M04-S5.md; docs/format.md; every result file named below; docs/development-plan/M05-log-buffer-recovery.md and docs/development-plan/M06-memory-index-compaction.md.

Results from the owner (fill in before pasting):
- Result files of gate1: ____
- Result files of gate1-questions: ____
- Exit code of `bench judge gate1`: ____
- Machine was quiet and the three runs agreed within 5% (yes or no, and what was odd): ____
- Runs that were stopped, repeated with `again` or thrown away, and why: ____
- Rivals signed before the first gate1 step (yes or no): ____
- Every step of window 1 finished, `SAFE TO DELETE` printed, server deleted, hours paid: ____
- Checks done by hand and their outcome: ____
- Decision (go, fix and run again, or change the design): ____
- Reason for the decision in your own words: ____
- Block size chosen (keep 64 KB, or another): ____
- Padding (keep "pad the last batch", or what else): ____
- Limit for long values (keep 8 KB, or another): ____
- Change the "Current milestone" line of the spec to milestone 2 (yes or no; yes only with a go): ____
- Decided by (GitHub login) and date: ____

Goal: Write down what Gate 1 showed and what the owner decided, and list what that changes in the rest of the plan.

If a blank is empty, stop and ask for it. Never fill one in. Never run the benchmark, and never round, correct or leave out a number.

Files:
  - Add docs/milestone-1-results.md
  - Add docs/decisions/M04-S6.md
  - Add lab/results/gate1/
  - Add lab/results/gate1-questions/
  - Change DATABASE_SPEC.md

Write:
1. Run `cargo run -p bench -- report <gate1 files>` and `cargo run -p bench -- judge gate1 <gate1 files>`. Take every number from their output or from the files. Do not type one from memory. If the judge's exit code differs from the owner's blank, or the files are missing or changed, stop and report it.
2. docs/milestone-1-results.md, in this order. (a) One paragraph that says plainly whether Gate 1 passed, how many conditions passed and how many failed, and what the owner decided. (b) The four rules, quoted exactly: "Cold format: no more than 15% larger than Parquet with zstd level 3"; "Cold format: smaller than RocksDB with zstd"; "Hot format: decodes at least 3x faster than Parquet with zstd"; "One row can be read from an in-memory hot block in under 20 microseconds". (c) A table with one row per dataset and rule: measured, limit, passed or failed. (d) "Where we lose": every metric in which any rival is better, whether or not a rule covers it. (e) Embeddings: sizes only, with the sentence that no rule applies. (f) All sizes for all five rivals. (g) Machine, commit, seeds, versions, settings, dataset hashes and licences. (h) What the synthetic data cannot show. (i) How to repeat the run, with the exact commands.
3. If the judge lists blocked reasons, or the rivals were not signed before the first gate1 step, say in the first paragraph that the result does not count, and why. A failed condition is called failed, not "close" or "nearly".
4. The answers to the open questions: one short section each for block size, padding and long values, with the measured table and the owner's choice. Add the encoding table and the internal column table without a recommendation.
5. docs/decisions/M04-S6.md in the format of contracts A10: the decision, the owner's reason, what was rejected, date and login.
6. In the same file a section "What this changes later". Compare the owner's choices with docs/development-plan/ (contracts B1, B3, B25 and the prompts of M05, M06, M07, M08, M09 that name a block size, the 8 KB limit, padding or an encoding). For each place give the file, the slice, the exact line as it is now and the line it should become. List them only. Do not edit any file in docs/development-plan/. If nothing changes, say so. If a choice changes bytes on disk, say that docs/format.md needs a new version and the owner's signature first.
7. DATABASE_SPEC.md: in section 13, change only the rows the owner settled. Put the choice in the Default column and "Settled at Gate 1, see docs/decisions/M04-S6.md" in the last column. With a go and a yes in the blank, change the "Current milestone" line to "2 (storage engine)". Change nothing else, above all no target and no gate.
8. With any decision other than go, write under "Next" that no slice of M05 may start, and what has to happen before the gate is run again: all of it, on a clean commit.

Check: `cargo run -p bench -- judge gate1 <gate1 files>` gives the exit code named in the blank (documents only otherwise)

Do not build: a fix, a new measurement, a change to a gate, a dataset, a rival's settings or the plan's files.

Done when: a reader can see within one paragraph what passed and what failed, every number can be traced to a result file, and every later line that must change is listed.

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

The owner does these by hand. The first three need no server and belong to "Ready to rent" of M02-S1; make the result files for them with a rehearsal.

- Run `cargo run -p datagen --example show -- chat --seed 1 --rows 20`, and the same for `toolcalls`, `orders` and `events`. Read the rows. They should look like plausible, clearly made-up data. Run one of them on the laptop and in the Linux VM: the fingerprint must be the same. Window 1 compares all four on the server.
- Copy one gate 1 result file, change our decode number to 2.9 times the Parquet number, and run `cargo run -p bench -- judge gate1` with the copy in place of the original. Expect exit code 3 and that dataset's rule named as failed.
- In another copy set `"dirty": true`. Expect the judge to say that the result does not count. Leave out the files of one dataset and expect the same, with the dataset named.
- Build without `RUSTFLAGS` and start `cargo run --release -p bench --features rivals -- run gate1 --scale 10` on an x86_64 machine. Expect a refusal that tells you to build for this processor. Window 1 does this before its first measurement; read the answer in `lab/window/state/1/evidence/`.
- Search the code for the four limits: `grep -rnF -e 1.15 -e 20_000 crates/bench/src/gate1/`. They must appear in `verdict.rs` only.
- Read the first paragraph of `docs/milestone-1-results.md` aloud. It must say what passed and what failed without a softening word. Follow three numbers from the document back to the result files.
- Confirm that no dataset file and no quoted message from a real dataset is in the repository: `git ls-files | grep -iE "parquet|jsonl|csv"` prints nothing from `lab/`.
