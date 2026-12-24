# M22 · GPU gate, Gate 5

**Goal:** Measure on the rented NVIDIA machine whether the GPU makes large scans at least five times faster, whether it ever makes a query meaningfully slower, and whether its answers equal those of the CPU. Then decide what becomes of the GPU module.<br>
**Phase:** 5, GPU module<br>
**Depends on:** M21<br>
**Spec:** sections 4 (rule 3), 5 (both GPU rows), 6.8, 9 (Milestone 5 gate) and 11. T1 does not apply while the module is loaded<br>
**Switches:** none of its own. `experimental.gpu` stays off by default unless the owner decides otherwise in M22-S3<br>
**Reserved ids:** none<br>
**Goes live when:** the owner records a go at Gate 5 in M22-S3 and M22-S4 is merged. Even then the module is used only where someone turns it on.

**One window.** Only M22-S3 needs a machine, window 6 of contracts A12: a whole x86_64 server with one NVIDIA card on 16 lanes. It is the second rental for the GPU. The first, M21-S11, showed that the kernels are right, so this one only measures. Everything else is written and tested with the mock of M21 on your own computer. The runs are estimated at 42 hours, between 25 and 80.

This file has one slice more than its brief. The comparison of answers between CPU and GPU is M22-S5, because timing and equality need different care and would not fit one session.

**Three choices the owner should think about before the first number.** The slices below use the strict reading of each.

1. **Which CPU path?** The spec compares with "our own CPU path". Today that path uses one core per query, because the planner has no parallel plans. Five times one core is less impressive than it sounds. The gate judges what the spec says, and prints beside it the same work spread over all cores.
2. **From memory or from the drive?** A scan that waits for the drive cannot be made faster by a GPU. The gate asks for five times in both cases. If you want to judge only scans from memory, say so before the run, and the results will say it in their first paragraph.
3. **What is "meaningfully slower"?** Proposed: more than 5% slower, outside the noise. You confirm or change it in M22-S3 before the run.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M22-S1 | Gate 5 runs | Build | 1 | none |
| M22-S2 | Never meaningfully slower | Build | 2 | M22-S1 |
| M22-S5 | Same answers on CPU and GPU | Build | 2 | M22-S1 |
| M22-S6 | Script of window 6 | Build | 3 | M22-S1, M22-S2, M22-S5 |
| M22-S3 | Run Gate 5 and decide | Gate | 4 | M22-S6 |
| M22-S4 | Write the results and correct the later prompts | Build | 5 | M22-S3 |

## M22-S1 Gate 5 runs

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `crates/bench/src/lib.rs`
- Change: `crates/bench/src/runs.rs`
- Change: `crates/bench/src/gate3/server.rs`
- Change: `crates/bench/src/gate3/olap.rs`
- Add: `crates/bench/src/gate5/mod.rs`
- Add: `crates/bench/src/gate5/scan.rs`
- Add: `crates/bench/src/gate5/sweep.rs`
- Add: `crates/bench/src/gate5/equal.rs`
- Add: `crates/bench/src/gate5/report.rs`
- Add: `lab/gate5/scans/`
- Add: `crates/bench/tests/it_gate5_scan.rs`
- Add: `crates/bench/tests/it_gate5_judge.rs`

### How

1. Prepare one large database and three ways to run a statement on it: CPU only, planner's choice, GPU forced.
2. Write six statements that read a very large table, and time them with the GPU on and off, transfer included.
3. Take turns between the two, so that heat and noise hit both alike.
4. Put the comparison with all processor cores beside each factor.
5. Write the judge now, before any number exists.

### Why

GPU results are easy to flatter: leave out the copy to the card, warm up only one side, or compare with a slow CPU path. Each of these is closed here before anyone measures.

### Impact

The first condition of Gate 5 can be measured with one command, and nobody can move a limit later. It unblocks M22-S2, M22-S5 and M22-S3. Red tier: read `report.rs` and the timing rules in `scan.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M22-S1 of docs/development-plan/M22-gpu-gate.md.

Read first: docs/gpu.md (signed in M21-S2: steps, settings, failure rules, mock); docs/development-plan/00-contracts.md A8, B18, B22 and C6; DATABASE_SPEC.md 4, 5 (rows "Accelerated analytics" and "Per-step CPU/GPU choice"), 6.8, 9 and 11; docs/decisions/ for M21; crates/sql/src/opt/gpu_cost.rs and crates/sql/src/gpu/; crates/bench/src/gate3/server.rs, client.rs and olap.rs; crates/bench/src/gate4/report.rs as a pattern; crates/bench/src/compare.rs and record.rs; crates/sql/tests/trade/schema.sql.

Goal: Build the frame of Gate 5, the run `gate5-scan` and the judge. The spec's rows read: "At least 5x over our own CPU path on large scans" and "GPU mode is never meaningfully slower than CPU mode". The gate adds "results that match the CPU path". Where a choice could favour the GPU, choose against it and record it.

Files:
  - Change crates/bench/src/lib.rs, crates/bench/src/runs.rs, crates/bench/src/gate3/server.rs, crates/bench/src/gate3/olap.rs
  - Add crates/bench/src/gate5/mod.rs, crates/bench/src/gate5/scan.rs, crates/bench/src/gate5/sweep.rs, crates/bench/src/gate5/equal.rs, crates/bench/src/gate5/report.rs
  - Add lab/gate5/scans/, crates/bench/tests/it_gate5_scan.rs, crates/bench/tests/it_gate5_judge.rs

Build:
1. server.rs: ServerSpec also allows the settings of docs/gpu.md that say where the module lies, and none that changes a cost. olap.rs: its loader of the trade data becomes pub(crate).
2. mod.rs, complete. GpuRun builds the module as docs/gpu.md says, starts the server with experimental.gpu on and no memory limit (spec 6.8: T1 does not apply while the module is loaded), and gives a session one of three modes: Cpu (no GPU step), Auto (the planner chooses) and Force (every step that has a GPU version uses it), through the session setting gpu.mode (M21-S3). If a mode cannot be set, stop and report it. uses_gpu(client, sql) reads EXPLAIN (FORMAT JSON).
3. Notes name card, driver, CUDA version, card memory, clock, link generation and width, as nvidia-smi prints them under load. Without a device every run is NotSupported("no GPU"). GATE5_MOCK=1 uses the mock and marks the record "mock", which the judge blocks.
4. Data: the trade data of M11 at --scale 50 by default, prepared once per commit, resumable, with ANALYZE and wait_idle. memory.total_bytes is half of the machine's RAM, and work_mem is so large that nothing spills in either mode. A spill ends the run.
5. lab/gate5/scans/l1.sql to l6.sql, over order_line, orders and part: l1 sum of a product under a date range and two more filters (about 2% of the rows); l2 the same without filters; l3 eight aggregates in few groups; l4 sums in millions of groups (by part), top 100 returned; l5 a join with orders filtered to one year, grouped by month; l6 a join with 10% of part, then one sum. Each must decode at least 5 GB of column values, counted from the block headers; a smaller one ends the run.
6. Before any statement is timed, also after a restart for a cold run, wait until SELECT state FROM sys.gpu says ready: the module loads and tests itself, and until then everything runs on the CPU. Timing: from sending the statement to its last row at the client, so planning, reading, transfer in both directions and start-up count.
   - warm: the blocks lie in our cache as they are stored, still encoded, and the product's counters show no read from the drive. Two rounds are not measured, then 10 pairs of Cpu and Auto, the order inside each pair drawn by the seed.
   - cold: drop-caches.sh and a new server before every execution, 3 pairs. The first use of the card falls into the time.
   If the planner keeps a statement on the CPU in Auto, the factor is about 1 and the condition fails. Never switch to Force to help.
7. Metrics g_cpu_<q>_<warm|cold> and g_gpu_<q>_<warm|cold> in nanos, and g_factor_<q>_<warm|cold>, unit "times": the median of Cpu over the median of Auto. Both modes must return the same rows, else the run ends.
8. Shown, never judged: g_factor_all_cores_<q> for l1, l2 and l3. Our planner has no parallel plans, so Cpu uses one core per query. Run Cpu again split by key range into one session per physical core, add the parts up in the client, and compare that with Auto. The report prints it beside the judged factor. Also DuckDB with all threads on the six statements, bytes moved to and from the card, and the link's share of the time.
9. report.rs, complete: judge(records). Constants beside the spec's words, which no argument or setting can change.
   - "At least 5x over our own CPU path on large scans": g_factor >= 5.0 for each of l1 to l6, warm and cold, in every run.
   - "GPU mode is never meaningfully slower than CPU mode", from gate5-sweep: g_slower = 0, g_undecided = 0 and g_cases >= 250 in every run.
   - "results that match the CPU path", from gate5-equal: g_mismatches = 0, g_errors = 0, g_compared >= 20,000 and g_fallbacks > 0 in every run.
   A missing metric is a failed condition. blocked: gate_problems(), "mock", different commits, machines, drivers or clocks, a missing record, a spill.
10. runs.rs: gate5-scan, gate5-sweep (stub, M22-S2), gate5-equal (stub, M22-S5), and gate5, which holds the judge and prints the order of the others. Loops over runs go through progress::each_part.

Tests to write:
- it_gate5_judge.rs, hand-made records: 5.0 passes and 4.99 fails, for one statement in one run; one mismatch fails; one undecided case fails; each blocked reason alone blocks; numbers against all cores never fail the gate.
- it_gate5_scan.rs with the mock, scale 0.01 and the lower size limit switched off by the test: every metric is there and the record is marked "mock"; a mock that changes one digit of a sum ends the run and names the statement.
- unit: the order inside pairs follows the seed; the factor comes from medians; the parts of a split statement add up.

Check: `cargo xtask check bench`, then `GATE5_MOCK=1 cargo test -p bench --features rivals --test it_gate5_scan --test it_gate5_judge`

Do not build: the sweep (M22-S2), the comparison of answers (M22-S5), kernels, a change to the cost model. Do not run the gate.

Done when: with the mock the run goes through on a computer without a card, and the judge is right on every hand-made record.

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

## M22-S2 Never meaningfully slower

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 2
- **Runs after:** M22-S1

### Files

- Change: `crates/bench/src/gate5/sweep.rs`
- Add: `lab/gate5/suite.toml`
- Add: `crates/bench/tests/it_gate5_sweep.rs`

### How

1. Make a grid of cases: table sizes, shares of matching rows, numbers of groups, sizes of joins.
2. Look for the sizes where the planner changes from CPU to GPU, and measure closely around them.
3. Add every query of the test suite, and cases where the planner's estimates are wrong on purpose.
4. Measure each case with the GPU allowed and not allowed, in turns, until the answer is clear.
5. Call a case slower, not slower, or undecided. Undecided is not a pass.

### Why

A GPU that is five times faster on one query and three times slower on twenty small ones is a bad deal. The losses hide near the point where the planner changes its mind, so the run has to look exactly there.

### Impact

The second GPU row of the spec can be judged with a list of cases instead of a few examples. It unblocks M22-S3. Amber tier: read the rule for "slower" and the list of cases.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M22-S2 of docs/development-plan/M22-gpu-gate.md.

Read first: docs/gpu.md, section on the cost model; docs/development-plan/00-contracts.md A8, B18 and C6; DATABASE_SPEC.md 4 (rules 1 and 3), 5 (row "Per-step CPU/GPU choice"), 6.8 and 11; crates/bench/src/gate5/mod.rs, scan.rs and report.rs (from M22-S1, final); crates/bench/src/compare.rs and measure.rs; crates/bench/src/gate3/oltp.rs and client.rs; crates/sql/src/opt/gpu_cost.rs; docs/decisions/M21-S8.md.

Goal: Write the run `gate5-sweep`. The spec's row reads: "GPU mode is never meaningfully slower than CPU mode". GPU mode means that the module is loaded and the planner chooses (Auto). Look for the worst case, not for the average.

Files:
  - Change crates/bench/src/gate5/sweep.rs
  - Add lab/gate5/suite.toml, crates/bench/tests/it_gate5_sweep.rs

Build:
1. The rule. For one case let ratio be the median time in Auto over that in Cpu, with the 95% interval that compare.rs draws. const SLOWER: f64 = 1.05, beside the words "never meaningfully slower"; the owner confirms it at the gate. The case is
   - slower, when ratio is above 1.05 and the interval lies wholly above 1.0;
   - fine, when the upper end of the interval is at most 1.05;
   - undecided, otherwise.
   Start with 10 pairs, Auto and Cpu in an order drawn by the seed. While undecided add 10 more, up to 80. What is still undecided then counts in g_undecided and is no pass.
2. A sample repeats a short statement until 50 milliseconds have passed and divides. Both modes use the same number of repeats, prepared statements and a warm cache. Two rounds are thrown away first.
3. Grid, over seeded tables (k bigint primary key, date, ints of low, middle and high cardinality, a decimal, a float, a short text). Not the full product, but a covering set: every pair of values of any two dimensions appears at least once. The list is fixed by the seed and stored in the record.
   - rows: 1, 1,000, 10,000, 100,000, 1 million, 10 million, 100 million
   - share of rows that pass the filter: 0, 0.01%, 1%, 10%, 50%, 100%
   - shape: filter returning rows, filter and sum, group by 1, 100, 10,000, 1 million and 50 million groups, join with a build side of 1,000, 1 million and 50 million rows, top 100, a statement with a text column, a scan of blocks that hold zstd
   - columns read: 1, 4, 12
   - vector search: 1, 10, 100 and 1,000 queries at once; index build over 10,000 and 1 million vectors
4. Turning points. For each shape, find by bisection over rows (EXPLAIN only, no timing) the size at which the planner goes to the GPU. Measure at 0.5, 0.8, 0.95, 1.05, 1.25 and 2 times that size. For shapes that never change, note it.
5. Wrong estimates, 40 cases: statistics from when the table had a hundredth, or a hundred times, of its rows; two filters on columns that say the same thing; a parameter unknown to the planner; a join with 30% of its rows on one key.
6. Suite, lab/gate5/suite.toml: q01 to q22 at scales 0.1, 1 and 10, the statements of lab/gate5/scans/, 20 vector, text and hybrid queries from the examples of M18 and M19, and 40 everyday statements of an application: by key, by index, insert, update, small joins. One entry per statement with its file or text and its data.
7. The first statement on a card that sleeps: a scan of 10 million rows one second, one minute and ten minutes after the last use, 10 repeats each, as cases of their own.
8. Loads, in both modes and under the same rule: the transactions of gate3/oltp.rs at 10 warehouses and 200 per second (p99 of 10 windows of 30 seconds, in turns), alone and beside a session that runs l3 all the time; and 8 sessions that run mixed suite statements at once.
9. The price of loading the module: repeat the 30 small statements with the highest ratios against a second server, on a copy of the folder, with experimental.gpu off. The rule of step 1 decides here too. Metric g_loaded_slower, counted into g_slower.
10. Metrics g_cases, g_slower, g_undecided, g_worst_ratio, and the share of cases in which the GPU was chosen. Never judged: g_missed, cases in which Force was over 1.5 times faster than Auto. The report lists the 20 worst cases first, with plan, estimated and real rows, bytes moved and pairs measured.
11. Write the list of cases before the first timing, so none can vanish. A case that fails with an error counts in g_slower. Save every 50 cases, and go on from there after a stop on the same commit, card and driver.

Tests to write:
- it_gate5_sweep.rs, on hand-made samples: ratio 1.10 without overlap is slower; 1.02 with a narrow interval is fine; a wide interval stays undecided after 80 pairs and is not a pass; an added pair can turn undecided into fine.
- unit: the covering set contains every pair of values and is the same for the same seed; bisection finds a planted turning point and stops when there is none.
- it_gate5_sweep.rs with the mock and a cap of 40 cases on small tables: every metric is there, a stop and a new start measure no case twice; a mock that sleeps for 20% of the time in one shape is reported as slower with its name.
- unit: every file named in suite.toml exists.

Check: `cargo xtask check bench`, then `GATE5_MOCK=1 cargo test -p bench --features rivals --test it_gate5_sweep`

Do not build: a new cost model, kernels, a change to report.rs. Never change a constant or a case after seeing a result. Do not run the gate.

Done when: a planted slowdown is named, noise alone is never a pass, and the list of cases stands before the first measurement.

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

## M22-S5 Same answers on CPU and GPU

- **Kind:** Build
- **Category:** Tests
- **Stage:** 2
- **Runs after:** M22-S1

### Files

- Change: `crates/bench/src/gate5/equal.rs`
- Add: `crates/bench/tests/it_gate5_equal.rs`

### How

1. Run every statement three ways: CPU only, the planner's choice, and the GPU wherever it can be used.
2. Compare all rows to the last digit. Only sums of floats get the small tolerance the design allows.
3. Compare errors too: an overflow has to be an overflow on both.
4. Do it again while another program fights for the card's memory.
5. Add 20,000 random plans with new seeds.

### Why

A second path to every answer is a second chance to be wrong. And on a card that is full or busy, the way back to the CPU is used most and tested least.

### Impact

The gate's condition "results that match the CPU path" can be measured with one command. It unblocks M22-S3. Red tier: read how rows are compared, because a loose comparison would approve wrong answers.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M22-S5 of docs/development-plan/M22-gpu-gate.md.

Read first: docs/gpu.md, sections on sums of floats, failures and fallback; docs/development-plan/00-contracts.md A4, A8, B16, B18 and C6; DATABASE_SPEC.md 4 (rule 3: "Every query has a CPU path that returns the same result") and 9 (Milestone 5 gate); crates/bench/src/gate5/mod.rs, scan.rs and report.rs (from M22-S1, final); crates/bench/src/gate3/olap.rs and client.rs; crates/bench/src/gate4/data.rs; docs/decisions/M21-S9.md (the differential test and its file); crates/sql/tests/trade/q01.sql to q22.sql.

Goal: Write the run `gate5-equal`: the same statements on the CPU and on the GPU, compared row by row, also while the card is short of memory.

Files:
  - Change crates/bench/src/gate5/equal.rs
  - Add crates/bench/tests/it_gate5_equal.rs

Build:
1. Statements: lab/gate5/scans/l1.sql to l6.sql on the data of gate5-scan; q01 to q22 at scales 0.1, 1 and 10; 60 statements written here for the corners of each GPU step: 0, 1, 1,023, 1,024 and 1,025 rows, only nulls, NaN, infinities and -0, the smallest and largest integer, decimals of 18 and 38 digits, infinite dates, group keys all equal and all different, a join in which one key holds half of the rows, null join keys, a dictionary of one entry, text that is only compared, LIMIT below an aggregate.
2. Run each in Cpu, Auto and Force, in one session order drawn by the seed. In Force at least one step must report that it ran on the GPU (EXPLAIN ANALYZE), or be on the list of statements that have no GPU step; the list is printed.
3. Comparison, on the values and not on their text:
   - with an ORDER BY that covers all output columns: row by row. Without one: sort both sides by all columns first. With a partial ORDER BY: also check that the order of the key columns holds.
   - number of rows, nulls, integers, decimals, texts, dates, booleans, counts, min and max: equal, floats bit for bit, NaN equal to NaN, -0 apart from 0.
   - sums and averages of floats, and what is computed from them: within the tolerance of docs/gpu.md, which this file quotes with its section and does not define. Report the largest difference seen as g_float_gap.
   A float that differs but is no sum is a mismatch, however small the difference.
4. Errors: overflow (22003), division by zero (22012), a cast that fails. Every mode must give the same SQLSTATE. A statement that fails in one mode and answers in another is a mismatch.
5. Repeat 20 of the statements while a second session changes the tables, each comparison inside one REPEATABLE READ transaction, so that all modes see the same rows. Also on a branch with its own changes, and as a role under a row security policy.
6. Vectors, on the data of gate4/data.rs: 1,000 searches one by one and in batches of 10, 100 and 1,000: the same ids in the same order, and distances within the tolerance; two ids may change places only when their exact distances lie within it. One index build with the k-means step on the CPU and one on the GPU: recall@10 may differ by at most 0.005, because the centres need not be the same.
7. Random plans: run M21-S9's differential test on the real card with TEST_SEEDS=20000 and a TEST_SEED_START that no earlier run used, and add its cases to g_compared. A failing seed counts in g_mismatches, with its replay line.
8. Under pressure: a second server with the module keeps running l4 and l5 in Force, so that both fight for the card's memory. Repeat all statements at scale 1 and the corners of step 1. No error may reach the client, and every answer stays equal. g_fallbacks counts the steps that were run again on the CPU, from the product's counters. If it is 0 there was no pressure: raise the scale of the second server's data, and if that does not help, end the run with an error.
9. Card lost, once per run, in the way docs/gpu.md describes for tests: running statements finish on the CPU with the right answer, and later ones do not wait for the card. If only the mock can do this, note it.
10. Every difference goes to <work_dir>/gate5/wrong/<n>/ with statement, mode, both answers, both plans and settings, and counts in g_mismatches. An error that only one mode shows because of the module itself counts in g_errors. The run goes on to its end. Never leave a statement out because it differs.
11. Metrics: g_compared (statements times modes, plus random cases), g_mismatches, g_errors, g_fallbacks, g_float_gap, g_no_gpu_step. No time is reported here.

Tests to write:
- it_gate5_equal.rs with the mock, scale 0.01: a full run gives every metric and is marked "mock".
- planted faults in the mock, one at a time, each found and stored with both answers: one digit of a decimal sum, a missing row in a join, a null that became 0, -0 for 0 in a min, a float sum outside the tolerance, an overflow flag that is dropped (GPU_TEST_FAULTS=wrong=overflow:N: the CPU gives 22003, the card an answer), two rows swapped by a filter under an ORDER BY on the key. A float sum inside the tolerance is not reported.
- a mock without memory for every third step gives g_fallbacks above 0 and equal answers.
- unit: the comparison of unordered rows with duplicates; NaN; a partial ORDER BY that is broken is found.

Check: `cargo xtask check bench`, then `GATE5_MOCK=1 cargo test -p bench --features rivals --test it_gate5_equal`

Do not build: timing (M22-S1, M22-S2), a repair of a kernel, a wider tolerance, a change to report.rs. If a fault shows, report the statement and the slice of M21 that owns the step.

Done when: every planted fault is found with the mock, and no difference can be left out of the record.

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

## M22-S6 Script of window 6

- **Kind:** Build
- **Category:** Lab scripts
- **Stage:** 3
- **Runs after:** M22-S1, M22-S2, M22-S5

### Files

- Add: `lab/window/window-6.sh`
- Add: `lab/window/check-gpu.sh`
- Add: `lab/window/tests/window-6.sh`
- Change: `lab/window/README.md`

### How

1. List the steps of Gate 5 for the window kit: equal answers first, speed afterwards.
2. Check the card, its slot and its clock before anything is measured, and watch them all the time.
3. Measure one factor through `psql` as well, without our own tools.
4. Run the whole list small with the mock.

### Why

This is the most expensive machine of the plan. A card on a narrow slot, or one that slows down when it gets warm, spoils a result without any error message.

### Impact

Gate 5 is one command and can be tried without a card. It unblocks M22-S3. Amber tier: read what `check-gpu.sh` refuses.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M22-S6 of docs/development-plan/M22-gpu-gate.md.

Read first: docs/development-plan/00-contracts.md A5, A8, A12, B18 and C6; DATABASE_SPEC.md 5 (both GPU rows), 9 and 11; docs/gpu.md; docs/gpu-machine.md; docs/decisions/M21-S11.md: if it does not say that M22 may start, stop; lab/window/ (all of it: kit.sh, server.sh, window-4.sh and window-5.sh are the pattern); lab/gate5/; crates/bench/src/gate5/ (all of it); slice M22-S3 in the plan file above, whose checklist this script serves.

Goal: Write the script of window 6, so that Gate 5 runs unattended from an empty server to the judge, and prove it small with the mock.

Files:
  - Add lab/window/window-6.sh, lab/window/check-gpu.sh, lab/window/tests/window-6.sh
  - Change lab/window/README.md

Build:
1. window-6.sh holds a list of steps for kit.sh and nothing else. Each real command is the run's own default: no scale, run count, rate or setting is changed.
2. Steps, in this order: prepare; setup with the driver and toolkit of docs/gpu.md; check-machine; check-gpu; datasets; build of the server and the module; facts; gate5-equal; gate5-scan; gate5-sweep; by-hand; judge and report. Free space is checked as `quiet.sh --need-gb 400` does. When gate5-equal finds a mismatch the window ends: speed does not matter when answers differ.
3. check-gpu.sh, before the first measurement: exactly one card, of the signed generation, in no other process; link width 16 under load, read while a copy runs; persistence mode on; the clock fixed with `nvidia-smi -lgc` at the highest supported value that is at most 95% of clocks.max.graphics. It writes card, memory, driver, link and clock to evidence/gpu.md. A miss fails the step and names it. A narrower slot makes Gate 5 worthless, so nothing goes on after it.
4. While a run measures, a second process writes link generation and width, temperature, clock and throttle reasons every 5 seconds. Throttling, another clock, or a link narrower than 16 fails the step after the run and names the seconds. The result files stay, and the owner may repeat the whole run with `again`.
5. by-hand: a server with the module and `psql` with `\timing on`: lab/gate5/scans/l2.sql five times in auto and five times on the CPU only, both answers, both times, the factor of the middle values, and EXPLAIN ANALYZE of both.
6. A step that ends with a finding does what window-2.sh does, and copies the folder that gate5-equal names.
7. rehearse: GATE5_MOCK=1, on the owner's computer or in the Linux VM, at the scales of the runs' own tests, with a fake nvidia-smi. The judge must answer that the result does not count.
8. README.md: the steps, the estimated hours of each and which the rehearsal measures, and how to set the clock back.

Tests to write:
- tests/window-6.sh with the fake commands of M02-S9 and a fake nvidia-smi: the order above; a stop in each step goes on there; every real command is free of --scale, --runs, --rehearsal and GATE5_MOCK; a mismatch starts no speed run.
- tests/window-6.sh: check-gpu.sh refuses two cards, another process, an older generation, a width of 8 under load, and a clock that cannot be fixed. A width of 16 at rest that falls to 8 under load is refused too.
- tests/window-6.sh: ten seconds of throttling in the middle of a run fail its step, and the result files are still there.

Check: `cargo xtask check bench`, then `shellcheck lab/window/*.sh lab/window/tests/*.sh`, then `lab/window/window-6.sh rehearse`

Do not build: a change to a run, to the judge, to kit.sh or server.sh, to the cost model. If the kit lacks something, stop and report it. Do not run the gate.

Done when: the rehearsal goes from start to the judge with one stop in the middle, no finished step ran twice, and no run is accepted from a card that throttled.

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

## M22-S3 Run Gate 5 and decide

- **Kind:** Gate
- **Category:** Gate 5
- **Stage:** 4
- **Runs after:** M22-S6

### Files

- Add: `docs/decisions/M22-S3.md`
- Add: `lab/results/gate5-scan/`
- Add: `lab/results/gate5-equal/`
- Add: `lab/results/gate5-sweep/`

### How

1. Settle the three choices at the top of this file before any number exists, and tick every box under "Ready to rent".
2. Rent the machine and start `lab/window/window-6.sh`. It checks the card, holds its clock steady, and runs the comparison of answers, the scans and the sweep, three full runs each.
3. Check a few factors and answers with your own hands.
4. Give the machine back when the script says so.
5. Decide what becomes of the GPU module.

### Why

The module is large, adds a new way to fail, and needs hardware most users do not have. It earns its place only if the numbers say so.

### Impact

The GPU module is accepted, sent back or put aside, with a written reason. It unblocks M22-S4. Red tier: it decides whether a second path for every answer enters the product.

### Ready to rent

- [ ] `docs/decisions/M21-S11.md` says that every device test passed on a real card, and no fault is open.
- [ ] All slices of M21 and M22 up to M22-S6 are merged, CI is green, and you did the milestone check of M21.
- [ ] `lab/window/window-6.sh rehearse` passed with the mock on the commit you will run. Stop it once and start it again: no finished step runs twice.
- [ ] The planted faults were caught: "Judge an altered result", "A mock cannot pass" and "Plant a slow case" of the milestone check below. If one was missed, rent nothing.
- [ ] You compared `crates/bench/src/gate5/report.rs` with the two GPU rows of spec section 5 and the gate in section 9, word by word, and settled the three choices at the top of `docs/development-plan/M22-gpu-gate.md`: one core or all cores, from memory or also from the drive, and 5% as the meaning of "meaningfully". If you change one, change the code and the document now, in a pull request with your reason. After the first number it is too late.
- [ ] The commit is written down and frozen. `git status` is clean.
- [ ] `docs/gpu-machine.md` has two or three offers for a whole machine with one card on 16 lanes, with today's prices from the providers' own pages, stock, spending limit and the way to stop paying. Ask the provider for the slot's width in writing when its page does not say it. On 24 December 2026 Hetzner's auction listed an RTX 6000 Ada machine at about 1.73 euros an hour. Expect 42 hours, at most 80.

### Owner checklist

- [ ] Rent the machine. Then `lab/window/window-6.sh start --host <host> --commit <commit> --lab-drive <drive> --hours 80`, and `lab/window/window-6.sh watch`.
- [ ] After the first two hours read `machine.md` and `gpu.md` in `lab/window/state/6/evidence/`. Good result: one card, full width (16) under load, a fixed clock. A card on a narrow slot makes the result worthless for others: delete the machine and rent another.
- [ ] `gate5-equal` comes first. If `g_mismatches` is not 0, the script ends the window. Copy the folder it names, delete the machine and repair the fault first.
- [ ] While a scan runs, look once yourself: `ssh <host> nvidia-smi --query-gpu=pcie.link.gen.current,pcie.link.width.current,temperature.gpu,clocks_throttle_reasons.active --format=csv -l 5`. No throttling.
- [ ] Check one factor without our tools: `by-hand.md` holds `l2.sql` through `psql`, five times on each path. The factor of the middle values should be close to the reported one. Compare the two answers with your eyes, and the two plans: GPU steps are named in the first and absent in the second.
- [ ] Do the first two items of the milestone check below while you still have the machine.
- [ ] Read the 20 worst cases of the sweep. For each ask: would a user notice, and would they be angry?
- [ ] `cargo run -p bench -- report <files>`, on your own computer, "Where we lose" first. Then `cargo run -p bench -- judge gate5 <files>`. Exit code 0 means every condition passed. Exit code 3 means that one failed or that something blocks the result.
- [ ] Distrust what is too good: a factor far above the ratio between the card's memory speed and the processor's usually means that the CPU side did extra work.
- [ ] When the script prints `SAFE TO DELETE` and nothing above needs the machine any more, delete it, check on the provider's page that billing has ended, and run `lab/window/window-6.sh close`.
- [ ] Decide. **Go:** every condition passed. **Fix and run again:** you know why one failed. Write new slices for M21, then repeat every run on the new commit, in a new window. **Put aside:** the module stays in the repository, off and marked as an experiment, or is removed. That is a respectable outcome: spec rule 4.3 says the GPU is optional.
- [ ] Decide two more things: does `experimental.gpu` stay off by default (the plan's default), and does the module stay in the core or become a paid part (spec 8.1 and 13)?
- [ ] Add the result files, which the script copied to `lab/results/`, to this slice's branch, unchanged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M22-S3 of docs/development-plan/M22-gpu-gate.md.

Read first: DATABASE_SPEC.md 4, 5 (both GPU rows), 6.8, 8.1, 9 (Milestone 5 gate), 11 and 13; docs/development-plan/00-contracts.md A8, A10, B18, B22 and C6; crates/bench/src/gate5/report.rs; docs/decisions/M22-S1.md, M22-S2.md and M22-S5.md; docs/gpu.md; every result file named below; docs/decisions/M20-S4.md as a pattern.

Results from the owner (fill in before pasting):
- Commit of all runs: ____
- Judged CPU path (one core per query as it ships, or another choice, with your reason): ____
- Large scans judged from memory and from the drive (both, or which one, with your reason): ____
- "Meaningfully slower" means more than (5%, or another number, with your reason): ____
- All three settled before the first run (yes or no): ____
- Machine: processor, RAM, card and its memory, driver, link generation and width, fixed clock: ____
- Throttling seen during a run (yes or no): ____
- Result files of gate5-equal: ____
- Result files of gate5-scan: ____
- Result files of gate5-sweep: ____
- Runs that were stopped, repeated or thrown away, and why: ____
- Factor of l2 measured by hand with psql, and answers equal (yes or no): ____
- Of the 20 worst cases, the ones a user would notice: ____
- Exit code of `bench judge gate5`: ____
- Decision (go, fix and run again, or put aside): ____
- Reason for the decision in your own words: ____
- experimental.gpu by default (stays off, or on): ____
- GPU module in the core or paid (or not decided yet): ____
- Every step of window 6 finished, `SAFE TO DELETE` printed, machine deleted, hours paid: ____
- Decided by (GitHub login) and date: ____

Goal: Record what was run, what the judge said and what the owner decided. The results document and every correction of later files belong to M22-S4.

If a blank is empty, stop and ask for it. Never fill one in, never start a run, and never round, correct or leave out a number.

Files:
  - Add docs/decisions/M22-S3.md
  - Add lab/results/gate5-scan/, lab/results/gate5-equal/, lab/results/gate5-sweep/

Write:
1. Check that each named file is in its folder and that git shows it as added and not changed afterwards. Run `cargo run -p bench -- judge gate5 <files>`. If its exit code differs from the blank, or a file is missing, or files come from different commits or drivers, stop and report it.
2. Compare the three choices with the constants in report.rs and sweep.rs at the commit of the runs. If they differ, or if they were not settled before the first run, say so in the first paragraph: the result then does not count.
3. docs/decisions/M22-S3.md, in the format of contracts A10. First paragraph: whether Gate 5 passed, how many conditions passed and failed, and the decision. If the judge lists blocked reasons, say there that the result does not count, and why.
4. A table with one row per condition: the spec's own words, measured in each run, limit, passed or failed. Quote exactly: "At least 5x over our own CPU path on large scans"; "GPU mode is never meaningfully slower than CPU mode"; "results that match the CPU path". For the first give all six statements, warm and cold.
5. Directly below it one sentence that names how many cores the CPU path used, and the factors against all cores. A reader must not find this out later.
6. A section "Worst cases": the 20 cases from the sweep as printed, with the owner's remark for those a user would notice.
7. A section "Runs": every run with its file, start time, number of runs, and every one that was stopped, repeated or thrown away with the owner's reason. A thrown-away run without a reason is a question to the owner.
8. A section "Decision": the owner's words, unchanged, then the default of the switch, and core or paid. With "fix and run again" add which slices have to be written and that every run is repeated on the new commit. With "put aside" add that no later milestone may depend on the module.
9. A failed condition is called failed. Do not write "close", "nearly" or "in practice". No address, price or account name enters any file.

Check: `cargo run -p bench -- judge gate5 <files>` gives the exit code named in the blank (documents only otherwise)

Do not build: docs/milestone-5-results.md, changes to the plan, the spec or a switch (all M22-S4), a fix, a new measurement.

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

## M22-S4 Write the results and correct the later prompts

- **Kind:** Build
- **Category:** Results and corrections
- **Stage:** 5
- **Runs after:** M22-S3

### Files

- Add: `docs/milestone-5-results.md`
- Change: `DATABASE_SPEC.md`
- Change: `crates/base/src/settings/experimental.rs`
- Change: `docs/gpu.md`
- Change: `docs/public-release-checklist.md`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/M23-change-feed-views.md`
- Change: `docs/development-plan/M24-object-storage.md`
- Change: `docs/development-plan/M25-graph.md`
- Change: `docs/development-plan/M26-natural-language.md`

### How

1. Write the results in plain words, with the comparison against all cores beside the one the spec asks for.
2. Write for users when the GPU helps, when it does not, and how to turn it off.
3. Carry out the owner's decision on the switch, which is "off" unless they said otherwise.
4. Correct the prompts of phase 6 where phase 5 changed a name or a rule.

### Why

A single number such as "5x" gets repeated without its conditions. The document has to give the conditions first.

### Impact

Phase 5 is closed, whatever its outcome, and phase 6 starts from true statements. It completes M22. Amber tier: documents and at most one default.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M22-S4 of docs/development-plan/M22-gpu-gate.md.

Read first: docs/decisions/M22-S3.md (the decision governs the steps below); DATABASE_SPEC.md 3, 4, 5, 6.8, 8.1, 9 and 13; docs/development-plan/00-contracts.md A8, B2, B9, B18, B21, B22, B25 and C6; docs/gpu.md; docs/decisions/ for M21 and M22; docs/milestone-4-results.md as a pattern; the result files that M22-S3 names; crates/base/src/settings/experimental.rs; docs/development-plan/M23-change-feed-views.md, M24-object-storage.md, M25-graph.md and M26-natural-language.md.

Goal: Publish the result of Gate 5 inside the repository, tell users when a GPU is worth it, carry out the owner's decision, and correct what later sessions will read.

Files:
  - Add docs/milestone-5-results.md
  - Change DATABASE_SPEC.md, crates/base/src/settings/experimental.rs, docs/gpu.md, docs/public-release-checklist.md
  - Change docs/development-plan/00-contracts.md, docs/development-plan/M23-change-feed-views.md, docs/development-plan/M24-object-storage.md, docs/development-plan/M25-graph.md, docs/development-plan/M26-natural-language.md

Build:
1. docs/milestone-5-results.md, every number copied from `cargo run -p bench -- report <files>` or a result file, with the file's name beside it. In this order: (a) one paragraph: passed or failed, how many conditions, the decision, and in the same paragraph how many cores the CPU path used; (b) the three conditions, quoted exactly, measured in each run, limit, passed or failed; (c) the six large scans: seconds on CPU and GPU, warm and cold, factor, and the factor against all cores, in one table; (d) "Where the GPU loses": every case with a ratio above 1, worst first, and what the planner thought; (e) where DuckDB on the same processor is faster than we are with the card; (f) equality: statements, random plans, fallbacks under pressure, and the tolerance for sums of floats with one example; (g) cases in which the planner left the GPU unused although it would have been faster; (h) card, driver, link, clock, processor, commit, settings, seeds; (i) what this does not show: one card, one machine, one user, data that fits the card's memory or does not, as the runs had it; (j) the commands to repeat it. A failed condition is called failed.
2. With a decision other than go: write the same document and add "What happens next" from docs/decisions/M22-S3.md. Then do step 4 for facts that are true whatever the decision, and steps 6 and 7. Leave out step 3. With "put aside", mark every use of the GPU in the later prompts as not available.
3. experimental.rs: change the default of gpu only when M22-S3 says "on". Contracts B22 says "Never by default; the owner decides after Gate 5", so without that word it stays false and the unit test keeps saying so. If it becomes true, a machine without a card or driver must behave exactly as before: no message at every start, no delay, no error. Show it with M21's test for a missing library, and with `cargo xtask bench sql_point` before and after.
4. Contracts and prompts. Compare the code of M21 with contracts B9 and B18 and with every prompt of M23 to M26 (if M27 to M31 are already written, name in your final answer what they need, and do not change them): the place of a step in PhysicalPlan, settings, error codes 2100 to 2199, metrics, the rule for float sums. A view that is maintained step by step (M23) and one computed on a GPU may differ in the last digits of a float sum: check that the prompt of M23-S3 names this, and add one line if not. Correct a line only when the code or a signed document proves it wrong. List each change in docs/decisions/M22-S4.md as file, slice, old line, new line, proof. Never change a target, a gate, a reserved id, or a slice's scope, stage or kind; list such a wish for the owner.
5. docs/gpu.md gets a section "For users": which statements gain, from which size on in these runs, which never do, what the card needs, how to turn it on, how to see in EXPLAIN what ran where, how to keep one session on the CPU, what happens when the card fails, and that float sums may differ in the last digits. Every number names its result file. The signed parts above it stay as they are.
6. DATABASE_SPEC.md: change the "Current milestone" line to "6 (sync, object storage, graph, natural language)", but only with a go or "put aside". In section 13 change the rows on cuDF and on paid features only as far as M21-S2 and M22-S3 settle them. Nothing else.
7. docs/public-release-checklist.md: open boxes that phase 5 brings: NVIDIA's terms for redistributing parts of its toolkit, whether packages contain the module or offer it apart, and the wording of any public claim, which must name card, processor and number of cores. Tick nothing.
8. Run `python3 docs/development-plan/tools/check_plan.py` after the edits. It must report no error that was not there before.

Tests to write:
- unit in experimental.rs: the default of gpu is what docs/decisions/M22-S3.md says, with the file named in a comment.
- if the default changed: a regression test in crates/sql/tests/regress_m22_s4.rs that a database with default settings on a machine without the library opens, answers and logs one line at most. If it did not change, say that no further test was needed.

Check: `cargo xtask check base sql`, then `python3 docs/development-plan/tools/check_plan.py`

Do not build: a new measurement or gate run, faster kernels, changes to the cost model, a published claim.

Done when: nobody can read a factor without its conditions, the switch is as the owner decided, and every corrected line has its proof in the decision file.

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

The owner does these by hand. Only the first two need the rented machine, so do them in window 6, before you give it back. "Judge an altered result", "A mock cannot pass" and "Plant a slow case" belong to "Ready to rent" of M22-S3: do them before you rent, with result files of the rehearsal. Do the rest after every slice has merged.

- **Take the card away in the middle:** start a server with the module, run `lab/gate5/scans/l4.sql` in a loop in one window, and in another start any program that fills the card's memory. The loop goes on, its answers stay the same, and the sys views show steps that were run again on the CPU.
- **Start without the driver:** `sudo systemctl stop nvidia-persistenced; sudo rmmod nvidia_uvm`, then start the server with `experimental.gpu = true`. It starts, says once that no device was found, and answers everything on the CPU. Load the driver again afterwards.
- **Judge an altered result:** copy one file of `lab/results/gate5-scan/`, set one factor of one run to 4.99, and run `cargo run -p bench -- judge gate5` with the copy in place of the original. Expect exit code 3 and that statement named. Delete the copy.
- **A mock cannot pass:** run `GATE5_MOCK=1 cargo run --release -p bench --features rivals -- run gate5-scan --scale 1` on your own computer and give the file to the judge. Expect the answer that the result does not count.
- **Plant a slow case:** on a scratch branch make the cost of a transfer in `crates/sql/src/opt/gpu_cost.rs` a tenth of what it is, and run the sweep with the mock that charges real transfer times. It must name slower cases. If it finds none, the sweep looks in the wrong places: do not trust its result. Throw the branch away.
- **The default is right:** start `offshootdb serve` on a new folder without a `config.toml` and look at `SELECT * FROM sys.settings WHERE key = 'experimental.gpu';`. It says what you decided in M22-S3.
- **Read the results aloud:** the first paragraph of `docs/milestone-5-results.md` must say what passed, what failed, and how many cores the CPU path used.
- **Nothing left to pay:** the provider's page shows no machine, and the repository has no self-hosted runner.
- **Plan still sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`.
