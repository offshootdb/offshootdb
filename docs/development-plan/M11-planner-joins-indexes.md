# M11 · Planner, joins, indexes and constraints

**Goal:** Make SQL fast and safe on real data. A planner that knows the data chooses the plan, joins and sorts spill to disk instead of failing, secondary indexes are built while writers run, and unique, foreign key and check constraints hold under concurrent writes.<br>
**Phase:** 3, SQL<br>
**Depends on:** M10<br>
**Spec:** section 5 (row "Joins, indexes, constraints"), sections 6.8, 9 (3b) and 10; contracts B1, B2, B5 and B9<br>
**Switches:** none. The settings of PostgreSQL that turn single plan types off, such as `enable_hashjoin`, exist for tests and for finding faults<br>
**Reserved ids:** engine tables 50 to 59 (50 to 55 used), error codes 1100 to 1199 of the block 1000 to 1199 that it shares with M10. No log records, manifest edits, block kinds or encodings<br>
**Goes live when:** it is merged and the milestone check below has passed. Until M12 adds a server, only programs that link the crate and the example shell can use it. Users reach it after Gate 3.

This file has one slice more than its brief: sequences and identity columns are M11-S11, because constraints alone fill M11-S8. Several slices record answers of a real PostgreSQL 18. The top of `M10-sql-core.md` says how to install it in the Linux machine; the prompts call its folder `PG18_BIN`.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M11-S1 | Scaffold: planner, joins, indexes, constraints | Build | 1 | none |
| M11-S2 | Statistics and ANALYZE | Build | 2 | M11-S1 |
| M11-S3 | Rewrite rules | Build | 2 | M11-S1 |
| M11-S4 | Spill files, external sort and hash aggregate | Build | 2 | M11-S1 |
| M11-S5 | Hash join that spills | Build | 2 | M11-S1 |
| M11-S6 | Merge join, index join, set operations and windows | Build | 2 | M11-S1 |
| M11-S7 | Secondary indexes | Build | 2 | M11-S1 |
| M11-S8 | Constraints | Build | 2 | M11-S1 |
| M11-S11 | Sequences and identity columns | Build | 2 | M11-S1 |
| M11-S9 | Cost-based plans and EXPLAIN | Build | 3 | M11-S2, M11-S3, M11-S4, M11-S5, M11-S6, M11-S7, M11-S8, M11-S11 |
| M11-S10 | Large joins inside 64 MB | Build | 4 | M11-S9 |

## M11-S1 Scaffold: planner, joins, indexes, constraints

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `fuzz/Cargo.toml`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Add: `crates/base/src/settings/exec.rs`
- Add: `crates/base/src/settings/planner.rs`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/bulk.rs`
- Add: `crates/engine/src/sample.rs`
- Add: `crates/engine/tests/it_bulk_unique.rs`
- Change: `docs/catalog.md`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/sqlstate.rs`
- Change: `crates/sql/src/fuzz.rs`
- Change: `crates/sql/src/catalog/info.rs`
- Change: `crates/sql/src/catalog/tables.rs`
- Change: `crates/sql/src/catalog/lookup.rs`
- Change: `crates/sql/src/catalog/ddl.rs`
- Change: `crates/sql/src/bind/mod.rs`
- Change: `crates/sql/src/bind/ddl.rs`
- Add: `crates/sql/src/bind/index.rs`
- Add: `crates/sql/src/bind/constraint.rs`
- Add: `crates/sql/src/bind/sequence.rs`
- Add: `crates/sql/src/bind/analyze.rs`
- Add: `crates/sql/src/bind/explain.rs`
- Change: `crates/sql/src/plan/logical.rs`
- Change: `crates/sql/src/plan/physical.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Add: `crates/sql/src/opt/mod.rs`
- Add: `crates/sql/src/opt/optimize.rs`
- Add: `crates/sql/src/opt/rules.rs`
- Add: `crates/sql/src/opt/decorrelate.rs`
- Add: `crates/sql/src/opt/stats.rs`
- Add: `crates/sql/src/opt/analyze.rs`
- Add: `crates/sql/src/opt/autoanalyze.rs`
- Add: `crates/sql/src/opt/estimate.rs`
- Add: `crates/sql/src/opt/cost.rs`
- Add: `crates/sql/src/opt/joinorder.rs`
- Add: `crates/sql/src/opt/choose.rs`
- Add: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/exec/mod.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/exec/dml.rs`
- Change: `crates/sql/src/exec/nestloop.rs`
- Add: `crates/sql/src/exec/counters.rs`
- Add: `crates/sql/src/exec/spill.rs`
- Add: `crates/sql/src/exec/changes.rs`
- Add: `crates/sql/src/exec/extsort.rs`
- Add: `crates/sql/src/exec/hashagg.rs`
- Add: `crates/sql/src/exec/bloom.rs`
- Add: `crates/sql/src/exec/hashjoin.rs`
- Add: `crates/sql/src/exec/mergejoin.rs`
- Add: `crates/sql/src/exec/indexjoin.rs`
- Add: `crates/sql/src/exec/setop.rs`
- Add: `crates/sql/src/exec/window.rs`
- Add: `crates/sql/src/exec/cte.rs`
- Add: `crates/sql/src/exec/apply.rs`
- Add: `crates/sql/src/index/mod.rs`
- Add: `crates/sql/src/index/build.rs`
- Add: `crates/sql/src/index/maintain.rs`
- Add: `crates/sql/src/index/lookup.rs`
- Add: `crates/sql/src/constraint/mod.rs`
- Add: `crates/sql/src/constraint/check.rs`
- Add: `crates/sql/src/constraint/unique.rs`
- Add: `crates/sql/src/constraint/foreign.rs`
- Add: `crates/sql/src/constraint/gate.rs`
- Add: `crates/sql/src/constraint/alter.rs`
- Add: `crates/sql/src/constraint/sequence.rs`
- Add: `crates/sql/src/constraint/identity.rs`
- Change: `crates/sql/src/session/mod.rs`
- Change: `crates/sql/src/session/settings.rs`
- Add: `crates/sql/benches/sort_agg.rs`
- Add: `crates/sql/benches/hash_join.rs`
- Add: `crates/sql/benches/index_ops.rs`
- Add: `crates/sql/benches/plan_time.rs`
- Change: `crates/sql/tests/fuzz_quick.rs`
- Change: `crates/sql/tests/it_bind_errors.rs`
- Add: `crates/sql/tests/it_spill.rs`
- Add: `crates/sql/tests/it_catalog_m11.rs`
- Add: `crates/sql/tests/golden_catalog_m11.rs`
- Add: `crates/sql/golden/v1/catalog-m11.rows`
- Add: `fuzz/fuzz_targets/spill_batch.rs`

### How

1. Add every module of the milestone with its final signatures.
2. Finish what several slices share: spill files, the list of a statement's changes, the new catalog rows.
3. Give each new plan step a place in the physical plan and in the code that builds operators.
4. Fix the order in which a write checks rows, indexes and constraints.
5. Everything else returns `NotSupported` with the slice that builds it.

### Why

Eight slices build next at the same time. They touch the same plan types, the same catalog and the same write path, so those have to be settled first.

### Impact

M11-S2 to M11-S8 and M11-S11 can start together and merge without conflicts. Red tier: it adds catalog rows that stay on disk and changes the write path, so read `catalog/tables.rs`, `exec/dml.rs` and `bulk.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S1 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A6, B0 to B2, B5, B9, B21 and C2; docs/catalog.md; all of crates/sql/src/, above all plan/, exec/, catalog/ and session/mod.rs; crates/engine/src/bulk.rs, engine.rs and crypt/spillseal.rs; crates/base/src/settings/sql.rs.

Goal: Add every module of this milestone with final signatures, and finish what eight parallel slices share.

Files:
  - Change fuzz/Cargo.toml, docs/catalog.md, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/engine/src/lib.rs, crates/engine/src/engine.rs, crates/engine/src/bulk.rs
  - Add crates/base/src/settings/exec.rs, crates/base/src/settings/planner.rs, crates/engine/src/sample.rs, crates/engine/tests/it_bulk_unique.rs
  - Change crates/sql/Cargo.toml, crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/sqlstate.rs, crates/sql/src/fuzz.rs, crates/sql/src/catalog/info.rs, crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/bind/mod.rs, crates/sql/src/bind/ddl.rs, crates/sql/src/plan/logical.rs, crates/sql/src/plan/physical.rs, crates/sql/src/plan/lower.rs
  - Change crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs, crates/sql/src/exec/dml.rs, crates/sql/src/exec/nestloop.rs, crates/sql/src/session/mod.rs, crates/sql/src/session/settings.rs, crates/sql/tests/fuzz_quick.rs, crates/sql/tests/it_bind_errors.rs
  - Add crates/sql/src/bind/index.rs, crates/sql/src/bind/constraint.rs, crates/sql/src/bind/sequence.rs, crates/sql/src/bind/analyze.rs, crates/sql/src/bind/explain.rs
  - Add crates/sql/src/opt/mod.rs, crates/sql/src/opt/optimize.rs, crates/sql/src/opt/rules.rs, crates/sql/src/opt/decorrelate.rs, crates/sql/src/opt/stats.rs, crates/sql/src/opt/analyze.rs, crates/sql/src/opt/autoanalyze.rs, crates/sql/src/opt/estimate.rs, crates/sql/src/opt/cost.rs, crates/sql/src/opt/joinorder.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/explain.rs
  - Add crates/sql/src/exec/counters.rs, crates/sql/src/exec/spill.rs, crates/sql/src/exec/changes.rs, crates/sql/src/exec/extsort.rs, crates/sql/src/exec/hashagg.rs, crates/sql/src/exec/bloom.rs, crates/sql/src/exec/hashjoin.rs, crates/sql/src/exec/mergejoin.rs, crates/sql/src/exec/indexjoin.rs, crates/sql/src/exec/setop.rs, crates/sql/src/exec/window.rs, crates/sql/src/exec/cte.rs, crates/sql/src/exec/apply.rs
  - Add crates/sql/src/index/mod.rs, crates/sql/src/index/build.rs, crates/sql/src/index/maintain.rs, crates/sql/src/index/lookup.rs
  - Add crates/sql/src/constraint/mod.rs, crates/sql/src/constraint/check.rs, crates/sql/src/constraint/unique.rs, crates/sql/src/constraint/foreign.rs, crates/sql/src/constraint/gate.rs, crates/sql/src/constraint/alter.rs, crates/sql/src/constraint/sequence.rs, crates/sql/src/constraint/identity.rs
  - Add crates/sql/benches/sort_agg.rs, crates/sql/benches/hash_join.rs, crates/sql/benches/index_ops.rs, crates/sql/benches/plan_time.rs, crates/sql/tests/it_spill.rs, crates/sql/tests/it_catalog_m11.rs, crates/sql/tests/golden_catalog_m11.rs, crates/sql/golden/v1/catalog-m11.rows, fuzz/fuzz_targets/spill_batch.rs

Build:
1. Settings. exec: work_mem_bytes (4 MB; 1 MB to 64 GB), floor_bytes (1 MB; 512 KB to 16 MB), temp_limit_bytes (0, no limit). planner: statistics_target (100; 1 to 1,000), auto_analyze (true), stats_cache_bytes (1 MB), join_dp_limit (10; 1 to 12), disabled_rules (empty). session/settings.rs maps PostgreSQL's names with its units: work_mem, temp_file_limit, default_statistics_target; enable_seqscan, indexscan, indexonlyscan, nestloop, hashjoin, mergejoin, hashagg, sort; seq_page_cost 1, random_page_cost 2, cpu_tuple_cost 0.01, cpu_index_tuple_cost 0.005, cpu_operator_cost 0.0025. Codes: Corrupt "spill file" 1100, "index entry" 1101, "statistics" 1102.
2. Engine. bulk.rs: BulkWriter::refuse_duplicates(), complete: AlreadyExists { what: "bulk key" } wherever the writer would drop the older of two writes with one key, in a sort buffer or a merge. engine.rs: spill_keys(), if missing. sample.rs (S2): Snapshot::sample(table, want, seed) -> Result<TableSample { ranges: Vec<RawRange>, total_ranges, rows_guess, stored_bytes }>, Snapshot::scan_raw(table, &RawRange, columns) -> Result<Scan>.
3. Catalog, complete, described in docs/catalog.md (keys before the semicolon): 50 indexes: relation, index; unique, nulls_not_distinct, state I16 (1 building, 2 valid), run Uuid, build_branch, changes_storage, columns Json, predicate_sql, constraint_id. 51 constraints: relation, id; kind (n, c, u, f, or r for the mirror row under a referenced table), name, columns, index, other relation and columns, match, actions, deferrable, deferred, validated, check_sql. 52 sequences: id; type, start, step, min, max, cache, cycle, owner relation and attnum. 53 sequence_values: id; last, called. 54 table_stats: storage; stamp, rows, bytes, sampled, at. 55 column_stats: storage, kind, id; null_frac, width, distinct, correlation, common Bytes, histogram Bytes. Indexes and sequences also get rows in 22 (kinds i and S) and 23, so names clash as in PostgreSQL. SQL text is print.rs text.
4. info.rs: IndexDef, ConstraintDef, SequenceDef; Relation gains indexes, constraints, referenced_by. CatalogWriter gains add_index, set_index_state, drop_index, add_constraint, set_validated, drop_constraint, create_sequence, alter_sequence. Each writes the rows in 22 of the tables concerned again, for a foreign key both. Dropping a table takes its indexes, owned sequences, constraints and statistics along, and queues index storages in 26 by the same rule; a foreign key from another table is 2BP01, or is dropped alone under CASCADE. truncate gives indexes new storage too, and is 0A000 for a referenced table.
5. Plans. JoinKind gains Right, AntiNullAware, Mark { null_aware } (adds a nullable Bool), Single (a second match is 21000). nestloop.rs learns them, complete: it tests `on` for every pair, so Mark is SQL's OR over the pairs, and AntiNullAware keeps the rows where that is false. Physical ops: HashJoin, MergeJoin, IndexJoin { probe }, IndexScan, Apply, SetOp, Unique, Window, CteStore, CteScan; Scan and IndexScan carry order: ScanOrder (Forward until S9); Aggregate gains method and sets. Every node gets id and est: Estimate { rows, width, start_cost, total_cost }. Update and Delete input also carries the old values that indexes and constraints need. lower.rs makes the simplest right choice: a nested loop unless enable_nestloop is off, Sort where order is needed. session/mod.rs gets its physical plan from choose::plan_for(&mut PlanState, plan, args, cx), with PlanState kept in Prepared. Today: optimize::run, which returns its input, then lower.
6. counters.rs, complete: OpCounters per node id, handed out by build() (rows, batches, opens, nanos, peak_bytes, spill_bytes, spill_files, passes). EvalCtx gains the Sequences and the session's last values. Database holds run_id (random per open), sequences, gate and stats_epoch.
7. spill.rs, complete. MemGrant::open(cx): reserves floor_bytes or fails with 53200 before any work. try_grow(bytes) -> bool is false above work_mem_bytes or on OverBudget. grow_for_row may pass the limit for one row, else 53200. SpillFile over M08's SpillWriter with Engine::spill_keys(): append(&Batch), finish, reader(), read(n). The 64 KB buffer of each open file is part of the grant (lend it as M06's WorkMemory), so it is never refused midway. Lengths are checked on reading. Past temp_limit_bytes: 53400. Below twice log.min_free_bytes free: 53100, so spilling never stops commits. RowStore: push, read(n), len; memory first, then a SpillFile.
8. changes.rs, complete: StatementChanges, old and new row per key of each table, under a MemGrant; get_many and prefix show the ReadView with these changes on top.
9. dml.rs, in this order: identity::fill, defaults, check::rows, primary key; at the end of the statement maintain::entries, unique::check, foreign::check, which may add changes and starts this line again; then the sink. WriteSink gains condition(Condition) for the commit. session/mod.rs commits through gate::commit, then calls autoanalyze::note. A hook without work returns at once.

Tests to write:
- it_spill.rs: every type round-trips; a flipped byte is Corrupt; both limits; no file is left after drop, error or reopening.
- it_catalog_m11.rs: each new writer call, on a branch and on MAIN; drop and truncate with dependents. golden_catalog_m11.rs (golden).
- it_bulk_unique.rs: duplicates in one run and across runs.
- it_bind_errors.rs: take out the cases that expect 0A000 for a part this milestone builds; list each with its slice in M11-S1.md for S10.
- fuzz: spill_batch; catalog_row covers tables 50 to 55.

Check: `cargo xtask check base engine sql --fuzz spill_batch,catalog_row --sim catalog,sql`

Do not build: any other body. Name the slice in each stub.

Done when: the check passes, other M10 tests pass unchanged, and S2 to S8 and S11 need no shared file.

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

## M11-S2 Statistics and ANALYZE

- **Kind:** Build
- **Category:** Query planning
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/engine/src/sample.rs`
- Change: `crates/sql/src/opt/stats.rs`
- Change: `crates/sql/src/opt/analyze.rs`
- Change: `crates/sql/src/opt/autoanalyze.rs`
- Change: `crates/sql/src/bind/analyze.rs`
- Add: `crates/engine/tests/prop_sample.rs`
- Add: `crates/sql/tests/prop_stats.rs`
- Add: `crates/sql/tests/it_analyze.rs`
- Add: `crates/sql/tests/mem_analyze.rs`

### How

1. Ask the engine for random pieces of a table without reading all of it.
2. Read those pieces through a normal snapshot and keep a fair sample of rows.
3. For each column work out nulls, width, number of different values, the most common ones and a histogram.
4. Store the result in the branch, so a new branch starts with its parent's numbers.
5. Repeat it in the background when enough rows have changed.

### Why

A planner without numbers guesses. One wrong guess about a filter can turn a join of a second into one of an hour.

### Impact

Every table can have statistics that cost little to make and are never needed for a right answer. It unblocks M11-S9. Amber tier: wrong numbers make slow plans, not wrong rows. Read how tables with a tenant column are treated.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S2 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B1, B2, B5 to B7, B9 and C6; docs/catalog.md (tables 54 and 55); crates/engine/src/sample.rs, levels.rs, index/top.rs, index/page.rs and branch/buffer_view.rs; crates/sql/src/opt/, expr/compare.rs and exec/spill.rs (MemGrant). Paper: Haas and Stokes, "Estimating the Number of Classes in a Finite Population" (1998).

Goal: Build ANALYZE and the background task that repeats it: small samples, stored per branch, in fixed memory.

Files:
  - Change crates/engine/src/sample.rs, crates/sql/src/opt/stats.rs, crates/sql/src/opt/analyze.rs, crates/sql/src/opt/autoanalyze.rs, crates/sql/src/bind/analyze.rs
  - Add crates/engine/tests/prop_sample.rs, crates/sql/tests/prop_stats.rs, crates/sql/tests/it_analyze.rs, crates/sql/tests/mem_analyze.rs

Build:
1. sample.rs. Find the level that holds most blocks of this table, over every branch the snapshot reads. Its block separators cut the table's keys into ranges without gap or overlap; the first and last are open. They are shortened bytes that need not decode to values, so RawRange keeps bytes, without table and branch. scan_raw compares them with the key part of a row only, so all versions of a key fall into one range. Pick up to `want` ranges at random with the seed, reading at most 64 index pages; of more, choose pages at random and scale total_ranges. No data block is read, and with want = 0 nothing at all. rows_guess comes from the segments' row and block counts plus up to 10,000 counted rows of the write buffer. A table only in the buffer is one open range.
2. analyze.rs. want = 10 * statistics_target. Scan each chosen range with scan_raw, which sees branches, versions and deletes as any scan. rows = mean rows per range * total_ranges, exact when all were read. Keep 300 * statistics_target rows by reservoir sampling (Vitter's algorithm R) with a fixed seed, and note each row's position.
3. Memory: one MemGrant. When the columns do not fit, take them in groups and scan the same ranges of the same snapshot again for each; the same seed picks the same rows.
4. Per column, n sampled rows of N, d different values, f1 values seen once:
   - null_frac; width, the mean bytes. Values over 1,024 bytes count for d by their hash and are never stored.
   - distinct: -1 (grows with the table) when all differ; d when every value was seen twice or more; otherwise n * d / (n - f1 + f1 * n / N), kept between d and N. Above a tenth of N store it as a negative share of N.
   - common: up to statistics_target values with their frequency. All of them when that is every value there is; else those seen at least twice and 1.25 times as often as the average value.
   - histogram: up to statistics_target + 1 bounds with equal counts between them, from the values that are not common ones.
   - correlation between key order and value order.
   Types without an order (json) get null_frac and width only. Cap common and histogram at 64 KB each; drop the rarest first. Index expressions get the same numbers as kind 2.
5. A table with a domain_column gets null_frac, width, distinct and correlation only, its index expressions too. One row of table 55 covers all tenants: a common value or bound in it would lie outside its tenant's key (contracts C6) and outlive a destroyed tenant.
6. stats.rs: load(source, storage) reads the row of table 54 once per plan and takes the rest from a cache by (storage, stamp), at most planner.stats_cache_bytes. A bad row means no statistics and one warning, never a failed query.
7. Write tables 54 and 55 in one commit on the session's branch, with a new stamp. Leave tables 20 and 22 alone, so that ANALYZE never makes another session's write or schema change conflict. On Conflict with a second ANALYZE keep the other's result. A child branch sees its parent's numbers as of the fork until it writes its own. Raise stats_epoch, a counter in Database, so prepared plans notice.
8. bind/analyze.rs: ANALYZE [VERBOSE] [table [(columns)], ...]. Without a table: all tables of the branch, one commit each. Codes 42P01, 42703; a view is skipped with a warning.
9. autoanalyze.rs: note(branch, storage, rows, seq), called after each commit, adds to a map of at most 1,024 entries that drops the smallest. Every 10 seconds the Task takes one table with more than PostgreSQL's 50 + 10% of its rows changed. It uses 1 MB, rests after each range as long as the range took, and leaves a table alone for 10 minutes after an error. Its commit moves the branch and would make a child's fast-forward a Conflict (B7). So on a branch with live children it runs only when a user's commit came after the latest fork. planner.auto_analyze turns it off. S10 starts it.

Tests to write:
- prop_sample.rs (property): over random segments, levels, branches, deletes and keys with many versions the rows of all ranges add up to one full scan. An empty table gives one range.
- prop_stats.rs (property): uniform, Zipf, constant, unique, 90% null, NaN and -0 columns of 200,000 rows: row count within 10%, frequency of common values within 0.02, distinct within a factor of 3 for Zipf and exact for few values, bounds in order.
- it_analyze.rs: a child sees its parent's numbers, then its own; MAIN keeps its own; ANALYZE beside writers, who get no conflict, and another ANALYZE; cancel; a damaged row; 0 rows; a tenant table with an index expression, whose marker values must not be in table 55; the background task under a simulated clock, on, off, and quiet on a parent that did not change since a fork.
- mem_analyze.rs (memory): 60 columns of 1,000 bytes stay inside the grant plus 512 KB.

Check: `cargo xtask check engine sql`

Do not build: use of the numbers for plans (M11-S9), pg_stats (M13), statistics over several columns.

Done when: the bounds hold for all seeds, ANALYZE reads a bounded number of blocks (assert it with the engine's counters), and it never disturbs a writer.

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

## M11-S3 Rewrite rules

- **Kind:** Build
- **Category:** Query planning
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/opt/optimize.rs`
- Change: `crates/sql/src/opt/rules.rs`
- Change: `crates/sql/src/opt/decorrelate.rs`
- Change: `crates/sql/src/exec/cte.rs`
- Change: `crates/sql/src/exec/apply.rs`
- Add: `crates/sql/tests/support/queries.rs`
- Add: `crates/sql/tests/prop_rules.rs`
- Add: `crates/sql/tests/it_subquery.rs`
- Add: `compat/pgdiff/scripts/m11-subqueries.sql`
- Add: `crates/sql/tests/slt/m11-subqueries.slt`

### How

1. Run a fixed list of small rewrites over the logical plan until nothing changes.
2. Move filters down, drop columns nobody reads, and turn outer joins into inner ones where that is safe.
3. Turn subqueries into joins, and keep a slow but right way for those that cannot be turned.
4. Share or inline common table expressions as PostgreSQL does.
5. Prove each rule by running the same query with the rule on and off.

### Why

A subquery that runs once per row is the usual reason why a query never ends. A rule that is nearly right gives wrong answers, which is worse.

### Impact

Subqueries, `EXISTS`, `IN`, `LATERAL` and `WITH` run for the first time. It unblocks M11-S9. Red tier: a wrong rule changes answers without an error, so read the null and outer join cases.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S3 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B9 and B14; crates/sql/src/plan/logical.rs and lower.rs, expr/tree.rs and func.rs, opt/, exec/build.rs, exec/nestloop.rs, exec/spill.rs (RowStore), exec/cte.rs and exec/apply.rs; compat/pgdiff/README.md. Papers: Neumann and Kemper, "Unnesting Arbitrary Queries" (2015); Galindo-Legaria and Joshi, "Orthogonal Optimization of Subqueries and Aggregation" (2001).

Goal: Rewrite logical plans without ever changing an answer, and run every kind of subquery.

Files:
  - Change crates/sql/src/opt/optimize.rs, crates/sql/src/opt/rules.rs, crates/sql/src/opt/decorrelate.rs, crates/sql/src/exec/cte.rs, crates/sql/src/exec/apply.rs
  - Add crates/sql/tests/support/queries.rs, crates/sql/tests/prop_rules.rs, crates/sql/tests/it_subquery.rs, compat/pgdiff/scripts/m11-subqueries.sql, crates/sql/tests/slt/m11-subqueries.slt

Build:
1. optimize.rs: run(plan, cx) applies the rules in one fixed order until nothing changes, at most 20 rounds. A rule is a name and fn(LogicalPlan, &RuleCx) -> Result<(LogicalPlan, bool)>. planner.disabled_rules turns off rules by name; an unknown name is 22023. No recursion deeper than sql.max_depth.
2. Safety, for every rule: a volatile function (random, nextval, clock_timestamp) is never moved, copied, dropped or folded; now() is not folded, because plans are kept; a constant that fails to evaluate stays in place, so its error comes only when a row reaches it.
3. rules.rs, one function each:
   - fold: constants of immutable functions, AND, OR and NOT with known sides, filters that are false or null become Empty.
   - or_factor: (a AND b) OR (a AND c) becomes a AND (b OR c).
   - equal_sets: from x = y and x = constant follows y = constant, for equal types, and only among terms that hold for the same rows (one filter, or inner joins).
   - pull_up: views and subselects without aggregate, DISTINCT, LIMIT, window, set operation or volatile function join their parent. Not on a side that may become null when they compute anything: SELECT 1 AS c there must still give null.
   - outer_to_inner: a filter that cannot be true for the all-null row turns LEFT into inner and FULL into LEFT, RIGHT or inner. Only strict operators and functions prove this.
   - push_filter: through projections, into both sides of inner joins, into each arm of UNION ALL, through GROUP BY for group columns, through windows for columns in every PARTITION BY. A filter above a LEFT JOIN goes to the left side only. A term of ON that names one side goes down only on the side that may become null. Never below LIMIT or DISTINCT ON.
   - drop_join: a LEFT JOIN whose right side is unique on the join columns and is not used above.
   - prune: only the columns someone needs reach a Scan. push_limit: into UNION ALL and the kept side of a LEFT JOIN.
4. decorrelate.rs:
   - EXISTS becomes Semi, NOT EXISTS Anti. x IN (q) as an AND term of WHERE becomes Semi. NOT IN becomes AntiNullAware when it has one key and no outer reference; otherwise use Mark.
   - IN, EXISTS, ANY and ALL below OR, NOT, CASE or in the select list become Mark, whose column is true, false or null by SQL's rules. op ALL is the negation of the negated op ANY.
   - A scalar subquery without outer references becomes Single without keys. One that is an aggregate without GROUP BY, tied by equality, becomes a grouped subquery and a LEFT join. For a row without match use the select list computed over no rows, not null: count gives 0, count(*) + 1 gives 1. Any other scalar is Single.
   - Push the remaining dependence down through filter, projection, inner join and GROUP BY as in the first paper. What still depends (LIMIT inside, outer references two levels up) stays an Apply.
5. apply.rs: for each outer row put its values as constants into a copy of the inner plan, build and run it. It is right for every kind of subquery, LATERAL included, and is what tests compare with. Keep the last result while the values repeat, up to 1 MB. Check cancel per outer row.
6. cte.rs and with: a CTE used once, without MATERIALIZED and without volatile parts, is inlined; NOT MATERIALIZED always; others run once into a RowStore that each CteScan reads at its own pace. A CTE that nobody reads does not run. A real recursive one is 0A000 "recursive queries are not supported yet"; the word RECURSIVE alone is fine. INSERT, UPDATE and DELETE inside WITH are 0A000.
7. tests/support/queries.rs, complete, for later slices too: a seeded generator of 1 to 4 small tables with nulls and duplicates and of SELECTs over them: joins of all kinds, subqueries in every place, GROUP BY, DISTINCT, set operations, CTEs, windows, ORDER BY with LIMIT on a full order. Use it with #[path], so that support/mod.rs stays as it is.

Tests to write:
- prop_rules.rs (property): 200 random queries per seed, each with all rules, with none, and with one random rule off: the same rows. When it fails, name the rule and print the query cut down to its smallest form. Skip windows and set operations until M11-S6 is merged, and count the skips; S10 allows none.
- prop_rules.rs: for each rule at least 5 written cases where it fires (seen in the plan's text) and 3 where it must not.
- it_subquery.rs: NOT IN with a null inside and outside, and with no rows; count over nothing; two rows in a scalar subquery are 21000 "more than one row returned by a subquery used as an expression"; nesting of 5 levels; LATERAL with LIMIT; a CTE with random() read twice gives one value.
- m11-subqueries.sql: at least 150 statements. Record the .slt from PostgreSQL 18 with `record` of compat/pgdiff. If none is at hand, stop and ask.

Check: `cargo xtask check sql`

Do not build: order of joins and any use of costs (M11-S9), new join operators, WITH RECURSIVE (M30, planned in M25), security barriers (M15).

Done when: no rule changes an answer over all seeds, and every subquery of the script gives PostgreSQL's result.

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

## M11-S4 Spill files, external sort and hash aggregate

- **Kind:** Build
- **Category:** SQL execution
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/exec/extsort.rs`
- Change: `crates/sql/src/exec/hashagg.rs`
- Change: `crates/sql/src/exec/sort.rs`
- Change: `crates/sql/src/exec/agg.rs`
- Change: `crates/sql/src/exec/limit.rs`
- Change: `crates/sql/src/exec/nestloop.rs`
- Change: `crates/sql/tests/mem_exec.rs`
- Change: `crates/sql/benches/sort_agg.rs`
- Add: `crates/sql/tests/prop_sort_agg.rs`
- Add: `crates/sql/tests/mem_sort_agg.rs`
- Add: `crates/sql/tests/crash_spill.rs`
- Add: `crates/sql/tests/leak_spill.rs`

### How

1. Sort as much as fits, write it as a sorted run, and merge the runs at the end.
2. Keep only the best rows when the query has a limit.
3. Group in memory, and send rows of new groups to partition files when memory is full.
4. Work through the partitions one after another until none is left.
5. Prove that no temporary file survives a crash and none holds readable data of an encrypted database.

### Why

In 64 MB nearly every big sort or group is larger than memory. Without this they fail, and with careless code they get the whole process killed.

### Impact

`ORDER BY`, `GROUP BY` and `DISTINCT` finish on data of any size inside a fixed grant. It unblocks M11-S9 and M11-S10. Amber tier: temporary files only; read the leak test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S4 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B2, B9 and C6; crates/sql/src/exec/spill.rs, counters.rs and build.rs (complete), exec/sort.rs, exec/agg.rs, exec/limit.rs, exec/nestloop.rs and tests/mem_exec.rs (from M10-S9); crates/sql/src/expr/compare.rs (sort_key, group_key, hash_bytes) and expr/agg.rs (AggState); crates/engine/src/crypt/spillseal.rs; crates/testkit/src/alloc.rs. Paper: Graefe, "Query Evaluation Techniques for Large Databases" (1993).

Goal: Sort and group inputs of any size inside one MemGrant, by writing to temporary files.

Files:
  - Change crates/sql/src/exec/extsort.rs, crates/sql/src/exec/hashagg.rs, crates/sql/src/exec/sort.rs, crates/sql/src/exec/agg.rs, crates/sql/src/exec/limit.rs, crates/sql/src/exec/nestloop.rs, crates/sql/tests/mem_exec.rs, crates/sql/benches/sort_agg.rs
  - Add crates/sql/tests/prop_sort_agg.rs, crates/sql/tests/mem_sort_agg.rs, crates/sql/tests/crash_spill.rs, crates/sql/tests/leak_spill.rs

spill.rs was finished in S1, because S3, S5 and S6 use it at the same time. Do not change it; if it is wrong, stop and say so.

Build:
1. extsort.rs, ExternalSort { keys, limit: Option<u64> }: push(batch), finish(), next(). In memory: the batches, one sort_key per row, and an index array sorted by the first 8 key bytes, then the whole key, then arrival. So the order is stable and the same query always gives the same order.
2. When try_grow refuses, sort what is there, write it as one run with its keys, free it and go on. The first batch after a spill always fits, through grow_for_row. Inputs that fit write nothing.
3. Merge with a loser tree. A run needs one 64 KB chunk in memory. Fan-in = grant / 64 KB - 1, at least 4. With more runs, merge the shortest first in passes. Remove a run's file as soon as it is read. Compare keys by bytes; never decode them.
4. limit (LIMIT plus OFFSET): a heap of that many rows while they fit. A row whose key is not below the worst one is dropped before it is copied. If the heap outgrows the grant, go on as in 2, with each run cut at limit rows.
5. sort.rs keeps its interface and calls this. When the input is known to be sorted on the first keys, sort only within equal ones.
6. hashagg.rs: a map from group_key to group number, hashed with hash_bytes, and the AggStates. Reserve before growing map, keys or states (heap_bytes after each batch).
7. When memory is full, the groups in memory stay and keep taking rows. Rows of other groups go, unchanged and in arrival order, to one of 8 partition files (32 when work_mem is 32 MB or more) by the next hash bits. At the end of the input return the groups in memory, free them, and run each partition the same way with a new seed. Each pass finishes at least one full memory of groups, so it ends; there is no depth limit, only a check of cancel. Rows are spilled instead of half-made states, so sums of floats equal the in-memory result bit for bit.
8. States that grow with the group (string_agg) can pass the grant with one group in memory. For such calls, for DISTINCT and for ORDER BY inside a call, use method Sorted: ExternalSort by group and argument, then one group at a time, equal arguments skipped for DISTINCT. A single result over 256 MB is 54000.
9. Grouping sets: feed each batch once per set with the other group columns null and the set's number as part of the key. The empty set gives one row, also without input. GROUPING() comes from the set number.
10. agg.rs keeps its interface and calls this. DISTINCT is an Aggregate without calls.
11. nestloop.rs: the right side lives in a RowStore. limit.rs: WITH TIES keeps the sort_key of the last row and goes on while keys are equal.
12. mem_exec.rs from M10 expects 53200 for a sort, a group and a join of 200,000 rows. That was the limit of M10. Those three cases must now finish with right rows inside the same budget. Keep a case for a budget below exec.floor_bytes, which is still 53200. Change nothing else there.
13. close() at any time frees memory and files. A second open() starts again.

Tests to write:
- prop_sort_agg.rs (property): random batches of every type, keys, directions, null orders, limits and work_mem from the floor to unlimited, against a plain sort and a map. Same rows, same order, same float bits, and counters show a spill in at least half of the cases.
- prop_sort_agg.rs: all rows in one group; all different; one row of 20 MB; a million group keys fall evenly over the partitions at every depth.
- mem_sort_agg.rs (memory): 100 MB of rows through sort and through group by with a 1 MB grant: heap peak at most the grant plus 1 MB.
- crash_spill.rs, suite "spill": power cut during a sort; after reopening tmp/ is empty. disk_full_at gives 53100, the files go, and a commit right after works. A flipped bit in a run is Corrupt, never a wrong row.
- leak_spill.rs: with encryption on, a marker value in sorted, grouped and joined rows is in no file in tmp/. The same test without encryption must find it.
- mem_exec.rs as in 12.

Check: `cargo xtask check sql --sim spill --fuzz spill_batch`

Hot path: `cargo xtask bench exec_basic` before and after (group by 1,000 keys must not get slower beyond noise), and `sort_spill` and `hash_agg` (10 million rows, with 4 MB and with enough memory). Save the first numbers of the new ones with --save before.

Do not build: hash join (M11-S5), the choice between Hash and Sorted (M11-S9), parallel sorting.

Done when: every case matches the plain version, memory stays inside the grant, and no run leaves a file.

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

## M11-S5 Hash join that spills

- **Kind:** Build
- **Category:** SQL execution
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/exec/hashjoin.rs`
- Change: `crates/sql/src/exec/bloom.rs`
- Change: `crates/sql/src/exec/scan.rs`
- Change: `crates/sql/benches/hash_join.rs`
- Add: `crates/sql/tests/prop_hashjoin.rs`
- Add: `crates/sql/tests/mem_hashjoin.rs`

### How

1. Read the right side, split by hash, and keep as many parts in memory as fit. The others go to files.
2. Run the left side against the parts in memory at once, and write rows for the other parts to files too.
3. Work through the parts on disk one by one, and split a part again when it is still too large.
4. When a part cannot be split because one value fills it, go through it in pieces.
5. Give the scan of the left side a small filter, so rows without a partner are dropped early.

### Why

Most joins of two large tables run this way. It has to survive a build side that is far larger than memory, and one value that makes up half the table.

### Impact

Equality joins of any size finish inside a fixed grant, with SQL's rules for null. It unblocks M11-S9 and M11-S10. Red tier: a join that loses or repeats a row gives a wrong answer without an error, so read the property test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S5 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B2 and B9; crates/sql/src/exec/spill.rs, counters.rs and build.rs (complete), exec/hashjoin.rs, exec/bloom.rs, exec/scan.rs and exec/nestloop.rs; crates/sql/src/plan/physical.rs, expr/compare.rs (group_key, hash_bytes) and expr/eval.rs. Papers: Shapiro, "Join Processing in Database Systems with Large Main Memories" (1986); Nakayama, Kitsuregawa and Takagi, "Hash-Partitioned Join Method Using Dynamic Destaging Strategy" (1988).

Goal: Join two inputs on equal keys inside one MemGrant, for every join kind, size and distribution of keys.

Files:
  - Change crates/sql/src/exec/hashjoin.rs, crates/sql/src/exec/bloom.rs, crates/sql/src/exec/scan.rs, crates/sql/benches/hash_join.rs
  - Add crates/sql/tests/prop_hashjoin.rs, crates/sql/tests/mem_hashjoin.rs

Build:
1. HashJoin { kind, keys: Vec<JoinKey { left, right, null_safe }>, residual, filter }. The right input is always the build side, the left one the probe side; the planner swaps them (Left becomes Right) when that is cheaper. Both key expressions have one type. No keys is an error: that is a nested loop.
2. Build phase, before the left input is opened. Hash each row's group_key with hash_bytes and this statement's seed. Collect rows column by column in 8 partitions (32 when work_mem is 32 MB or more) by the first hash bits.
3. A build row with a null key that is not null_safe never matches. Remember saw_null, and keep the row only for Right and Full.
4. When try_grow refuses, write the largest partition in memory to its file; its later rows go straight there. At the end build one table over the rows in memory: heads and next as u32, and 32 hash bits per row. Reserve it first; if refused, spill one more partition.
5. Probe phase. For a left row of a partition in memory compare the 32 bits, the keys, then the residual, over batches of candidate pairs. A left row of a partition on disk goes to that partition's probe file and is not "unmatched" yet.
6. Kinds:
   - Left: an unmatched left row comes out once, with nulls. A pair that fails the residual is no match. Right, Full: one matched bit per build row; the unmatched ones follow when their partition is done.
   - Semi: each left row at most once. Anti: the left rows without a match, null keys included.
   - AntiNullAware (NOT IN; one key, no residual): no build rows at all, every left row passes; saw_null, none passes; else rows with a null key are dropped and the rest is Anti.
   - Mark { null_aware: false } gives true or false. With null_aware (one key, no residual) an unmatched row is null when there is any build row and its key is null or saw_null is set, else false.
   - Single: Left, but a second match is 21000.
   saw_null and "any build row" count over the whole input, not one partition.
7. Partitions on disk, one at a time: load the build part. If it does not fit, split both of its files again by a new seed. Stop at depth 6, or when one part keeps more than 3/4 of the rows: then one value fills it.
8. Such a part goes in passes: load as many build rows as fit, run the whole probe file against them, drop them, go on. For Left, Semi, Anti, Mark and Single keep one bit per probe row across passes, in a side SpillFile read and written in step with the probe file. Unmatched build rows of a piece come out when its pass ends. A second match for Single may lie in a later pass.
9. bloom.rs, RuntimeFilter: 64-byte lines, about 10 bits per build key, at most an eighth of the grant, for Inner, Right and Semi only. Fill it with every build row, also those on disk, and publish it before the left input opens. scan.rs tests it after its own filter, for plain key columns of that scan; the join tests it before it writes a left row to a file. It turns itself off above the size limit, or when more than 70% of the first 10,000 rows pass. It drops only rows without a partner.
10. Without build rows Inner, Semi and Right end without opening the left side.
11. Output batches hold at most 1,024 rows. One left row with a million partners spans many: keep the place. Check cancel every 1,024 candidate pairs. The output has no defined order.
12. A row larger than work_mem goes through grow_for_row. An error or close() at any point frees memory and files. A second open() starts again. Fill the counters: partitions written, splits, passes, rows the filter dropped.

Tests to write:
- prop_hashjoin.rs (property): random inputs of 0 to 20,000 rows, 1 to 3 keys of every type (Decimal with Numeric, -0 with 0, NaN, char(n)), nulls at 0, 10 and 90%, few and many equal keys, null_safe, a residual, every kind, work_mem from the floor up, against a double loop over lists. Compare as bags. Spilling, splitting and passes each happen in at least 50 cases.
- prop_hashjoin.rs: 100,000 build rows with one key, for every kind; empty sides; only null keys; equal rows with and without the filter, and fewer rows from the scan with it (counter).
- mem_hashjoin.rs (memory): 80 MB joined with 80 MB in a 1 MB grant: heap peak at most the grant plus 1 MB; after an error in the middle the Query line and tmp/ are as before. Cancel stops a pass over one huge value within 100 ms.

Check: `cargo xtask check sql --fuzz spill_batch`

Hot path: `cargo xtask bench hash_join` (1 million rows with 10,000 and with 1 million build rows, in memory and with 4 MB). Save the first numbers.

Do not build: nested loops (M11-S4 has that file), the choice of sides and methods (M11-S9), parallel joins.

Done when: every kind equals the double loop on all seeds in every memory size, and one repeated value cannot break the grant.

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

## M11-S6 Merge join, index join, set operations and windows

- **Kind:** Build
- **Category:** SQL execution
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/exec/mergejoin.rs`
- Change: `crates/sql/src/exec/indexjoin.rs`
- Change: `crates/sql/src/exec/setop.rs`
- Change: `crates/sql/src/exec/window.rs`
- Add: `crates/sql/tests/prop_ordered_joins.rs`
- Add: `crates/sql/tests/prop_setop.rs`
- Add: `crates/sql/tests/prop_window.rs`
- Add: `compat/pgdiff/scripts/m11-windows-sets.sql`
- Add: `crates/sql/tests/slt/m11-windows-sets.slt`

### How

1. Join two sorted inputs by walking both at once.
2. Join a small input with a large table by looking up its keys in groups, so the disk reads run in parallel.
3. Build `UNION`, `INTERSECT` and `EXCEPT` by counting equal neighbours in sorted input.
4. Read one window partition at a time, let it go to disk when it is large, and compute each frame.
5. Compare everything with a simple version and with PostgreSQL.

### Why

A lookup join is what makes the common query of an application fast: a few rows of one table and their partners in another. Set operations and windows do not run at all today.

### Impact

Every query form that the binder accepts has an operator. It unblocks M11-S9. Amber tier: read the frame rules and their tests.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S6 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B2, B5 and B9; crates/sql/src/exec/mergejoin.rs, indexjoin.rs, setop.rs and window.rs (stubs of S1), spill.rs (MemGrant, RowStore) and build.rs; crates/sql/src/plan/physical.rs and lower.rs, expr/tree.rs (WindowCall), expr/agg.rs, expr/compare.rs (sort_key); PostgreSQL 18 documentation, chapters 3.5, 4.2.8 "Window Function Calls", 7.4 "Combining Queries" and 9.22 "Window Functions".

Goal: Build four operators over ordered or keyed input, with PostgreSQL's results and inside one MemGrant each.

Files:
  - Change crates/sql/src/exec/mergejoin.rs, crates/sql/src/exec/indexjoin.rs, crates/sql/src/exec/setop.rs, crates/sql/src/exec/window.rs
  - Add crates/sql/tests/prop_ordered_joins.rs, crates/sql/tests/prop_setop.rs, crates/sql/tests/prop_window.rs, compat/pgdiff/scripts/m11-windows-sets.sql, crates/sql/tests/slt/m11-windows-sets.slt

Build:
mergejoin.rs
1. Both inputs arrive sorted by the keys, ascending, nulls last. Compare sort_key bytes. An input that goes backwards is XX000 "merge join input is not sorted": never a wrong answer.
2. Inner, Left, Right, Full, Semi, Anti, with a residual that is part of the match. A null key matches nothing unless null_safe.
3. The right rows of one key go into a RowStore, so a key with millions of rows spills. Right and Full keep one matched bit for each. Inner, Left, Semi and Anti keep the left order; say so in the doc comment.

indexjoin.rs
4. The trait Probe from S1: probe(cx, keys: &[Vec<Value>], out: &mut ProbeRows), where ProbeRows holds rows and, for each, the number of its key. Build PrimaryProbe here: all key columns through ReadView::get_many, leading ones through one scan per key. M11-S7 builds IndexProbe.
5. IndexJoin takes 64 left rows, then 128, up to 1,024, so a LIMIT above it reads little. It drops null keys, sorts the rest, asks each different key once, then applies the residual. Inner, Left, Semi, Anti, Single and Mark { null_aware: false }. The left order stays. On OverBudget it halves the group; one row that does not fit is 53200.

setop.rs
6. SetOp { op, all }. UNION ALL hands on both inputs, left first. The others get both sides sorted on all columns and count equal rows: INTERSECT ALL the smaller count, EXCEPT ALL left minus right, at least 0; without ALL one row when the rule holds. Nulls are equal here. UNION is UNION ALL, Sort, Unique.
7. Unique { prefix } returns the first row of each run of equal values in the first `prefix` columns, for UNION and DISTINCT ON. A json column is 42883 "could not identify an equality operator for type json".

window.rs
8. Input is sorted by PARTITION BY, then ORDER BY. One Window per different specification; calls with the same one share it. Put a partition into a RowStore. When all calls need only rows up to the current one (row_number, rank, dense_rank, running aggregates), stream it and keep only peers.
9. Functions: row_number, rank, dense_rank, percent_rank, cume_dist, ntile, lag, lead (offset and default), first_value, last_value, nth_value, and every aggregate with FILTER. Peers are rows equal in ORDER BY; without ORDER BY all rows are peers.
10. Frames: ROWS, RANGE and GROUPS, all five kinds of bound, EXCLUDE CURRENT ROW, GROUP, TIES and NO OTHERS. The default is RANGE from UNBOUNDED PRECEDING to CURRENT ROW, which includes later peers, so last_value gives the last peer. row_number, rank, ntile, lag and lead ignore the frame.
11. RANGE with an offset needs exactly one ORDER BY column (42P20) of a number, date or time type, and an offset type that can be added to it. Rows with a null order value have only each other as frame. An offset that overflows means the edge of the partition.
12. A frame that only grows keeps one AggState. A frame that slides: count, and sums and averages of integers and numeric, take out what leaves; min and max keep a queue of candidates; float sums and all other aggregates are computed anew for each different frame, because taking floats out again changes the result. Check cancel every 1,024 steps.
13. Errors: 42P20 for a window function in WHERE, GROUP BY or HAVING (the binder's; test it), 22013 for a negative frame offset, 22004 for a null one, 22014 for ntile below 1, 22016 for nth_value below 1, 0A000 for DISTINCT in a window aggregate. IGNORE NULLS stays a syntax error.
14. close() at any time frees memory and files; a second open() starts again; counters show spill and peak.

Tests to write:
- prop_ordered_joins.rs (property): both joins, every kind, random sorted inputs with nulls, repeated keys and residuals, work_mem from the floor up, against a double loop over lists. Order as promised. An unsorted input is an error. A LIMIT 1 over an IndexJoin asks for at most 64 keys (counter).
- prop_setop.rs (property): all six operations against counts in a map, with nulls and duplicates.
- prop_window.rs (property): random partitions, orders, frames, exclusions and functions against a version in the test that computes each frame from its definition. One partition of 200,000 rows with a 1 MB grant spills and stays right.
- m11-windows-sets.sql: at least 200 statements, among them mixed set operations without brackets (INTERSECT binds tighter), ORDER BY on a UNION, named windows, moving averages of numeric and float8, 0 rows. Record the .slt from PostgreSQL 18 with `record` of compat/pgdiff. If none is at hand, stop and ask.

Check: `cargo xtask check sql`

Do not build: Sort (M11-S4), IndexProbe (M11-S7), the choice of a method (M11-S9), user-defined window functions.

Done when: every operator equals its simple version on all seeds, and the script gives PostgreSQL's rows.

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

## M11-S7 Secondary indexes

- **Kind:** Build
- **Category:** SQL storage
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/index/build.rs`
- Change: `crates/sql/src/index/maintain.rs`
- Change: `crates/sql/src/index/lookup.rs`
- Change: `crates/sql/src/constraint/unique.rs`
- Change: `crates/sql/src/bind/index.rs`
- Change: `crates/sql/benches/index_ops.rs`
- Add: `crates/sql/tests/it_index.rs`
- Add: `crates/sql/tests/it_index_build.rs`
- Add: `crates/sql/tests/model_index.rs`
- Add: `crates/sql/tests/crash_index.rs`
- Add: `compat/pgdiff/scripts/m11-indexes.sql`
- Add: `crates/sql/tests/slt/m11-indexes.slt`

### How

1. Store an index as an ordinary engine table: the indexed columns, then the primary key.
2. Change index entries in the same commit as the row, so both always agree at every snapshot.
3. Build an index on existing rows from one snapshot while writers go on, then repair the entries of rows that changed meanwhile.
4. Read an index in either direction, but only after it is marked valid.
5. Crash it at every step and compare the index with the table.

### Why

Without indexes each query by anything but the primary key reads the whole table. An index that misses one row is worse: the row is there and cannot be found.

### Impact

`CREATE INDEX` works on live tables, on any branch, and the executor can read through it. It unblocks M11-S9, and unique constraints rest on it. Red tier: a wrong entry gives wrong answers, and clean-up deletes data. Read `build.rs` against the numbered steps.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S7 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B1, B5, B7, B9 and C6; docs/catalog.md; crates/sql/src/index/, constraint/unique.rs, exec/dml.rs, exec/changes.rs, exec/indexjoin.rs (Probe), catalog/ddl.rs; crates/engine/src/bulk.rs and commit/conditions.rs. Paper: Mohan and Narang, "Algorithms for Creating Indexes for Very Large Tables Without Quiescing Updates".

Goal: Secondary indexes that always agree with their table, beside running writers and after a crash.

Files:
  - Change crates/sql/src/index/build.rs, crates/sql/src/index/maintain.rs, crates/sql/src/index/lookup.rs, crates/sql/src/constraint/unique.rs, crates/sql/src/bind/index.rs, crates/sql/benches/index_ops.rs
  - Add crates/sql/tests/it_index.rs, crates/sql/tests/it_index_build.rs, crates/sql/tests/model_index.rs, crates/sql/tests/crash_index.rs, compat/pgdiff/scripts/m11-indexes.sql, crates/sql/tests/slt/m11-indexes.slt

Build:
1. Engine tables. Not unique: key = indexed columns, then the table's key columns not there yet. Unique: key = indexed columns, then `tie` Bytes, empty, or the encoded table key when an indexed column is null and nulls are distinct; the table's key columns are values. So two sessions with one value write one key: the second conflicts and runs again. INCLUDE columns are values. A DESC column keeps its type and sets key_desc (contracts B1); all others ascend. A table's domain_column goes in front of the index key, ascending (contracts B9): the index then serves only filters that fix it, and a unique index that lacks it is 0A000.
2. bind/index.rs: CREATE [UNIQUE] INDEX [CONCURRENTLY] [IF NOT EXISTS], DROP INDEX, btree only (others 0A000, unknown ones 42704), up to 32 columns (54011), expressions and WHERE with immutable functions only (42P17), NULLS NOT DISTINCT, INCLUDE, PostgreSQL's names (t_a_idx, t_a_idx1). ASC NULLS FIRST and DESC NULLS LAST are 0A000. text_pattern_ops and varchar_pattern_ops are accepted (text compares by bytes), other classes 0A000. fillfactor gives a notice. json is 42704.
3. maintain::entries: for each changed row remove the old entry and put the new one if they differ in any bit; all removals first. A key over 2,704 bytes is 54000 `index row size exceeds maximum 2704 for index "i"`.
   unique::check: a new key that comes twice in the statement, or whose entry belongs to a row it does not change, is 23505 `duplicate key value violates unique constraint "i"`, detail `Key (a, b) already exists.` SqlError names schema, table and constraint, also in step 5.
4. Building, step A: one commit adds the index in state building with this run id, and a changes table with only the table's key columns. It writes 22 again, so writers that did not know the index run again.
5. Step B: take snapshot S. Scan it into Engine::bulk, with refuse_duplicates for a unique index. Commit at seq b without a conflict snapshot, with a condition on the index's row in 50. AlreadyExists is 23505 `could not create unique index "i"`.
6. Meanwhile each writer changes the index as in 3 and puts the row's key into the changes table. In a unique index it removes the old entry only if that points to its row; else it adds RowUnchangedSince on it, as the bulk commit may be adding it.
7. Step C repairs what the bulk rows hide: writes from before b. With a snapshot F >= b go through the changes table, 1,000 rows at a time, and compute each row's entry at S and F. For each of these keys, once per portion, take the row the index names now and the changed rows with that key, and ask which own it at F: none, remove; one, put it; two in a unique index, 23505. Commit with snapshot F; on Conflict repeat with a new F. Rows first changed after b are right: their writers saw the bulk rows or conflicted.
8. Step D: one commit sets valid, writes 22 again and queues the changes table in 26. Hold S until here.
9. An error or cancel in B to D removes index and changes table in one commit and queues both in 26 for drop_table_rows, as DROP INDEX does. A building index with another run id or build_branch is abandoned (a crash, or a branch made meanwhile): all skip it, its name is free, and the table's next schema change removes it.
10. An index made in the same commit as its table is valid at once. Dropping a constraint's index is 2BP01.
11. lookup.rs, IndexScan: one or more ranges (equality on leading columns, then a range, its bounds swapped on a DESC column; IN gives several), in either ScanOrder: Backward starts at the end of the last one. Take 64 entries, doubling to 1,024. Answer from the index if it holds every needed column; else get_many on the table. A missing row is Corrupt "index entry". IndexProbe: the same for IndexJoin.
12. usable(index, filter): a partial index counts only if the filter has its WHERE term, or a comparison with a constant that implies it. A parameter implies only IS NOT NULL.

Tests to write:
- model_index.rs (model): random DML on random branches, tables with 1 to 5 indexes of all kinds. Every 16 steps each valid index holds exactly the entries of a full scan, in both orders, now and at an old snapshot, and no unique value appears twice.
- it_index_build.rs, Sim tasks: 6 writers insert, delete and move unique values between rows and back during builds; then the same comparison. Duplicates from before and during the build; DROP TABLE, cancel and a new branch during it. A failed build leaves no row after compact_all.
- crash_index.rs, suite "index": the same with power cuts. Then each index is exact or ignored, and CREATE INDEX with its name works.
- it_index.rs: every code and name above, mixed ASC and DESC answered from the index alone, partial, expressions, INCLUDE, nulls, TRUNCATE, a domain column, two unique values swapped in one UPDATE.
- m11-indexes.sql: 80 statements; record the .slt from PostgreSQL 18 (compat/pgdiff); without one, stop and ask.

Check: `cargo xtask check sql --sim index`

Hot path: `cargo xtask bench index_build` (1 million rows) and `index_lookup`; save them.

Do not build: choosing an index (M11-S9), builds inside a transaction (M12-S10), REINDEX.

Done when: no seed leaves a valid index that differs from its table.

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

## M11-S8 Constraints

- **Kind:** Build
- **Category:** SQL integrity
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/constraint/check.rs`
- Change: `crates/sql/src/constraint/foreign.rs`
- Change: `crates/sql/src/constraint/gate.rs`
- Change: `crates/sql/src/constraint/alter.rs`
- Change: `crates/sql/src/bind/constraint.rs`
- Change: `compat/pgdiff/differences.md`
- Add: `crates/sql/tests/it_constraints.rs`
- Add: `crates/sql/tests/it_foreign_keys.rs`
- Add: `crates/sql/tests/model_constraints.rs`
- Add: `compat/pgdiff/scripts/m11-constraints.sql`
- Add: `compat/pgdiff/scripts/m11-unique.sql`
- Add: `crates/sql/tests/slt/m11-constraints.slt`

### How

1. Test `CHECK` and `NOT NULL` on every new row before it is written.
2. Turn `UNIQUE` into a unique index, whose key only one of two writers can take.
3. Check foreign keys from both sides: a child needs its parent, and a parent may not leave its children behind.
4. Close the gap between two sessions, where one deletes the parent while the other adds a child.
5. Add constraints to a table that already has rows without stopping writers.

### Why

A constraint that holds only while one session writes is no constraint. The damage is found months later, when nobody can say which row was right.

### Impact

`UNIQUE`, `CHECK`, `FOREIGN KEY` with all actions and `ALTER TABLE ... ADD CONSTRAINT` hold under concurrent writes. It unblocks M11-S9, and M12-S10 replaces the gate by row locks. Red tier: data integrity, and cascades delete rows. Read `foreign.rs` and `gate.rs` with the model test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S8 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B5, B8 and B9; docs/catalog.md (table 51, rules for changing a table); crates/sql/src/constraint/, bind/constraint.rs, bind/ddl.rs, exec/dml.rs, exec/changes.rs, catalog/info.rs, catalog/ddl.rs and session/mod.rs; crates/engine/src/commit/conditions.rs; PostgreSQL 18 documentation, chapter 5.5 "Constraints" and the page of CREATE TABLE.

Goal: Enforce check, unique and foreign key constraints for every statement and between sessions, with PostgreSQL's error codes.

Files:
  - Change crates/sql/src/constraint/check.rs, crates/sql/src/constraint/foreign.rs, crates/sql/src/constraint/gate.rs, crates/sql/src/constraint/alter.rs, crates/sql/src/bind/constraint.rs, compat/pgdiff/differences.md
  - Add crates/sql/tests/it_constraints.rs, crates/sql/tests/it_foreign_keys.rs, crates/sql/tests/model_constraints.rs, compat/pgdiff/scripts/m11-constraints.sql, compat/pgdiff/scripts/m11-unique.sql, crates/sql/tests/slt/m11-constraints.slt

M11-S7 builds indexes and the unique check at the same time. Use the signatures in index/. Tests that need a unique index are marked #[ignore = "after M11-S7"]; M11-S10 turns them on.

Build:
1. bind/constraint.rs: column and table constraints with PostgreSQL's names (t_a_check, t_a_key, t_a_fkey, a number when taken; a name used twice is 42710). UNIQUE makes a unique index of the same name. CHECK may use only its own row: a subquery is 0A000, an aggregate 42803. Foreign keys: MATCH SIMPLE and FULL, ON DELETE and ON UPDATE with NO ACTION, RESTRICT, CASCADE, SET NULL and SET DEFAULT, column lists after SET, references without columns (the parent's primary key). The parent columns must be its primary key or a unique index that is neither partial nor on expressions, else 42830; types without a shared = are 42804. DEFERRABLE (M13), NOT ENFORCED, EXCLUDE, WITHOUT OVERLAPS and PERIOD are 0A000 with the clause's position, never ignored.
2. check.rs: evaluate each CHECK on whole batches of new rows; false fails, null passes. 23514 `new row for relation "t" violates check constraint "c"`. No message holds a value (contracts A2). Every error of this slice names schema, table and constraint in SqlError, or the column for 23502. NOT NULL comes first, then checks in alphabetical order, as in PostgreSQL.
3. Unique keys are checked at the end of the statement, PostgreSQL's row by row, so UPDATE t SET u = u + 1 may fail there and works here. Add this to differences.md.
4. foreign.rs, child side: for new or changed keys without nulls look up the different parents, in the snapshot with this statement's changes on top. Missing: 23503 `insert or update on table "t" violates foreign key constraint "c"`, detail `Key (a) is not present in table "p".` MATCH FULL with some nulls is 23503 too.
5. foreign.rs, parent side: for removed or changed parent keys find children, through an index whose first columns are the foreign key's, else by one scan of the child table for the whole statement with the keys in a hash set. NO ACTION: children that remain after the statement are 23503. RESTRICT also counts children that the statement itself removes, and is 23001. CASCADE, SET NULL and SET DEFAULT add changes to the child table, which run through dml.rs's order again. Use a work list, not recursion, and visit each row once, so circles end. The changes count under the statement's MemGrant; too many are 54000 until M12.
6. gate.rs. Snapshots alone let one session delete a parent while another adds a child. The gate has, per foreign key, many shared holders or one exclusive one, for the time of one commit. A statement that adds child keys enters shared, and commits with the condition RowExists on each parent row (or its row in the referenced unique index), except parents it writes itself. One that removes parent keys enters exclusive, takes a new snapshot and looks for children again: a new one is a Conflict, so the statement runs again. Enter gates in order of constraint id, so nobody waits in a circle. Wait through env.tasks.wait_until with the cancel handle, never with a mutex held. Release when the commit is visible or has failed. With more than 256 parents enter exclusive and check on a new snapshot instead of conditions.
7. alter.rs: ALTER TABLE ADD CONSTRAINT (all kinds above except PRIMARY KEY, 0A000 until M13), DROP CONSTRAINT [IF EXISTS] [CASCADE] (2BP01 when a foreign key needs it), VALIDATE CONSTRAINT. Adding: one commit stores it with validated = false and writes the row in 22 again, for a foreign key of both tables, so later writes are checked and older writers run again. Then scan a new snapshot. A bad row removes the constraint and gives 23514 `check constraint "c" of relation "t" is violated by some row`, or 23503. A clean scan sets validated in a second commit. NOT VALID stops after the first. UNIQUE builds its index first, then adds the constraint. After a crash in between it stays as NOT VALID and VALIDATE finishes it.

Tests to write:
- it_constraints.rs: every code, message and set of names above; nulls; several violations at once; ADD CONSTRAINT beside writers, on bad rows, cancelled half way.
- it_foreign_keys.rs: each action on DELETE and UPDATE, chains of 5 tables, a table that refers to itself, circles, two paths to one row, parent and child in one INSERT, SET NULL on a NOT NULL column (23502), DROP and TRUNCATE of a parent.
- model_constraints.rs (model), 200 seeds: 6 sessions as Sim tasks insert, update and delete in 3 tables tied by foreign keys and unique keys. After every 50 statements no child lacks its parent and no unique value appears twice. With the gate off by a test-only flag the same test must find an orphan, or it is too weak.
- m11-constraints.sql: 150 statements or more. Record the .slt from PostgreSQL 18 with compat/pgdiff; if none is at hand, stop and ask. m11-unique.sql: 50 more that need a unique index. M11-S10 records them.

Check: `cargo xtask check sql`

Do not build: row locks and waiting (M12), checks at COMMIT (M13), ON CONFLICT (M13), other forms of ALTER TABLE (M13).

Done when: no seed leaves an orphan or a duplicate, and the planted gap is found.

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

## M11-S11 Sequences and identity columns

- **Kind:** Build
- **Category:** SQL integrity
- **Stage:** 2
- **Runs after:** M11-S1

### Files

- Change: `crates/sql/src/constraint/sequence.rs`
- Change: `crates/sql/src/constraint/identity.rs`
- Change: `crates/sql/src/bind/sequence.rs`
- Change: `crates/sql/src/expr/func.rs`
- Add: `crates/sql/src/expr/func/seqfn.rs`
- Add: `crates/sql/tests/it_sequence.rs`
- Add: `crates/sql/tests/crash_sequence.rs`
- Add: `compat/pgdiff/scripts/m11-sequences.sql`
- Add: `crates/sql/tests/slt/m11-sequences.slt`

### How

1. Keep each sequence's definition in the catalog and its last value in a row of its own.
2. Reserve numbers in blocks with one small commit, and hand them out from memory.
3. Accept gaps after a crash or a failed statement, and never give a number twice.
4. Build `serial` and `GENERATED ... AS IDENTITY` on top.

### Why

Almost every application numbers its rows this way. If each new number took a commit of its own, inserts would be slow; if a crash gave a number twice, rows would collide.

### Impact

`serial`, identity columns, `nextval`, `currval`, `lastval` and `setval` work on every branch. It unblocks M11-S9 and the ORM work in M13. Red tier: a repeated number is data loss for an application, so read the order of commit and use.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S11 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B5, B7 and B9; docs/catalog.md (tables 52 and 53, depends); crates/sql/src/constraint/sequence.rs, constraint/identity.rs, bind/sequence.rs, bind/ddl.rs, catalog/ddl.rs, expr/func.rs, expr/func/mathfn.rs as a pattern, exec/mod.rs (EvalCtx) and database.rs; PostgreSQL 18 documentation, chapters 9.17 "Sequence Manipulation Functions" and 5.3 "Identity Columns", and the page of CREATE SEQUENCE.

Goal: Give out numbers that never repeat, at the cost of one small commit for many of them, and build serial and identity columns on top.

Files:
  - Change crates/sql/src/constraint/sequence.rs, crates/sql/src/constraint/identity.rs, crates/sql/src/bind/sequence.rs, crates/sql/src/expr/func.rs
  - Add crates/sql/src/expr/func/seqfn.rs, crates/sql/tests/it_sequence.rs, crates/sql/tests/crash_sequence.rs, compat/pgdiff/scripts/m11-sequences.sql, crates/sql/tests/slt/m11-sequences.slt

Build:
1. Sequences, one object per Database: a map from (branch, sequence id) to { next, reserved_to, step, stamp of the definition } behind one mutex per entry, at most 4,096 entries. Dropping an idle entry loses its unused numbers, which is allowed.
2. next_many(branch, id, n): take from the block. When it is used up: read the row of table 53 at a new snapshot, compute a block of max(32, CACHE, n) values, commit the row with last = the end of the block, with that snapshot as conflict check, and wait until it is durable. Only then hand out a number. On Conflict read again. So a crash skips numbers and never repeats one. The commit is separate from the user's statement: a failed or rolled back statement leaves a gap, as in PostgreSQL.
3. Always read the row again for a new block and never compute it from memory: a fast-forward may have replaced it. A child branch reads its parent's reserved end at the fork and goes on from there. After the fork both branches may give the same numbers; that is expected, and M15 documents what a merge does. A new block on a parent is a commit, so a later fast-forward from its child is a Conflict, as after any write (contracts B7).
4. No row in table 53 means "not started": begin at START. CREATE SEQUENCE and serial write only the definition. This keeps the separate commits of nextval away from the commit that creates the sequence.
5. Limits: INCREMENT not 0 (22023), MINVALUE, MAXVALUE, START inside them (22023), CACHE, CYCLE, AS smallint, integer or bigint, OWNED BY (55000 when schemas differ, 42703 for a missing column). Compute in i128. Past the end without CYCLE: 2200H `nextval: reached maximum value of sequence "s"`. No value in the text (contracts A2).
6. seqfn.rs, all volatile: nextval, currval, lastval, setval with 2 and 3 arguments. EvalCtx has the Sequences and the session's values since S1; if it does not, stop and report it. A constant name is resolved when the statement is bound and kept as an id, so a rename does not matter; other text at run time. currval before nextval in this session is 55000. setval commits at once and drops the block; outside the limits it is 22003. Null in, null out. nextval over a batch of n rows calls next_many once.
7. bind/sequence.rs: CREATE SEQUENCE [IF NOT EXISTS], ALTER SEQUENCE (all options, RESTART [WITH]), DROP SEQUENCE. A sequence used by a column default is 2BP01; CASCADE removes the default. The sequence of an identity column cannot be dropped alone (2BP01). ALTER changes the stamp of the definition, so a cached block is given up. TEMP and UNLOGGED are 0A000.
8. serial, bigserial, smallserial and serial4, serial8, serial2: an owned sequence t_a_seq (names cut to 63 bytes in PostgreSQL's way, numbered when taken), NOT NULL, and a default that calls nextval.
9. identity.rs: GENERATED ALWAYS and BY DEFAULT AS IDENTITY (options), never together with a default (42601), only on the three integer types (22023). fill() runs before the other checks and draws the numbers for the whole batch. For ALWAYS a given value is 428C9 `cannot insert a non-DEFAULT value into column "a"`, with PostgreSQL's detail and hint, unless OVERRIDING SYSTEM VALUE. OVERRIDING USER VALUE ignores given values. UPDATE to anything but DEFAULT is 428C9. SqlError names schema, table and column in both (PostgreSQL leaves these fields empty here).
10. A given value in a BY DEFAULT or serial column does not move the sequence. A later nextval may then collide and give 23505, exactly as in PostgreSQL. Do not repair it silently.

Tests to write:
- it_sequence.rs: 8 sessions draw 10,000 numbers each, all different; every limit in both directions; CYCLE; each code above; INSERT ... SELECT of 5,000 rows makes at most a handful of commits (count them); numbers after a failed insert; a branch made in the middle of a block; a fast-forward in the middle of a block; more than 4,096 sequences in use.
- it_sequence.rs: serial and identity with DEFAULT, missing columns, OVERRIDING in both forms, several per table; the names in 428C9; DROP of column owner and table takes the sequence along.
- crash_sequence.rs, suite "sequence": sessions insert rows with identity keys, power cut at any disk call, reopen, go on. No number that was ever returned to a caller, committed or not, comes again. Repeat over 4 generations.
- m11-sequences.sql: at least 100 statements. Record the .slt from PostgreSQL 18 with `record` of compat/pgdiff. If none is at hand, stop and ask.

Check: `cargo xtask check sql --sim sequence`

Do not build: regclass and pg_get_serial_sequence (M13), TRUNCATE ... RESTART IDENTITY (0A000 until M13), privileges on sequences (M12).

Done when: no seed repeats a number, a multi-row insert costs one reservation, and the script gives PostgreSQL's answers.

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

## M11-S9 Cost-based plans and EXPLAIN

- **Kind:** Build
- **Category:** Query planning
- **Stage:** 3
- **Runs after:** M11-S2, M11-S3, M11-S4, M11-S5, M11-S6, M11-S7, M11-S8, M11-S11

### Files

- Change: `crates/sql/src/opt/estimate.rs`
- Change: `crates/sql/src/opt/cost.rs`
- Change: `crates/sql/src/opt/joinorder.rs`
- Change: `crates/sql/src/opt/choose.rs`
- Change: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/bind/explain.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Change: `crates/sql/src/plan/physical.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/exec/scan.rs`
- Change: `crates/sql/src/opt/optimize.rs`
- Change: `crates/sql/benches/plan_time.rs`
- Change: `crates/sql/tests/it_plans.rs`
- Change: `crates/sql/tests/plans/`
- Add: `crates/sql/tests/it_plan_choice.rs`
- Add: `crates/sql/tests/plan_choice/`
- Add: `crates/sql/tests/it_explain.rs`
- Add: `crates/sql/tests/prop_joinorder.rs`

### How

1. Estimate how many rows each step returns, from the statistics.
2. Give each way of doing a step a cost that includes what it spills when memory is short.
3. Try all join orders for up to ten tables, and build larger joins greedily.
4. Choose index, join method, sort and grouping together, because the order of one step can save the work of the next.
5. Show the plan with `EXPLAIN`, and with `EXPLAIN ANALYZE` what really happened.

### Why

The same query can take a millisecond or an hour, depending only on this choice. And when it goes wrong, someone has to be able to see why.

### Impact

Queries use indexes, good join orders and the right join methods by themselves, and `EXPLAIN` shows estimates next to facts. It unblocks M11-S10. Amber tier: a bad plan is slow, not wrong. Read the safety rules in step 5 of the prompt.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S9 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B2, B5, B6, B9 and B18; DATABASE_SPEC.md 6.8; all of crates/sql/src/opt/, plan/ and index/lookup.rs; the doc comments of the operators in crates/sql/src/exec/ (order, memory, kinds). Papers: Selinger et al., "Access Path Selection in a Relational Database Management System"; Moerkotte and Neumann (2006) on DPccp; Leis et al., "How Good Are Query Optimizers, Really?".

Goal: Choose good physical plans, avoid terrible ones when an estimate is wrong, and show every choice.

Files:
  - Change crates/sql/src/opt/estimate.rs, crates/sql/src/opt/cost.rs, crates/sql/src/opt/joinorder.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/explain.rs, crates/sql/src/bind/explain.rs, crates/sql/src/plan/lower.rs, crates/sql/src/plan/physical.rs, crates/sql/src/exec/build.rs, crates/sql/src/exec/scan.rs, crates/sql/src/opt/optimize.rs
  - Change crates/sql/benches/plan_time.rs, crates/sql/tests/it_plans.rs, crates/sql/tests/plans/
  - Add crates/sql/tests/it_plan_choice.rs, crates/sql/tests/plan_choice/, crates/sql/tests/it_explain.rs, crates/sql/tests/prop_joinorder.rs

Build:
1. estimate.rs. Rows of a table: the statistics, scaled by stored bytes now against then (sample with want = 0), else rows_guess. column = constant: its frequency if common, else the rest shared by the other distinct values. Ranges: common values plus the histogram, linear inside a bucket; two bounds on one column are one range. LIKE 'abc%' is a range. IN adds up, OR is a + b - ab, other terms multiply. Join on a = b: 1 / max(distinct), with common values matched one by one. Semi: min(1, distinct right / distinct left). Groups: the product of the distinct counts, at most the input. Outer joins return at least the kept side, a full unique key at most one row. Defaults as in PostgreSQL: equality 0.005, range 1/3, 200 distinct values. Never below 1 row or NaN.
2. cost.rs, in PostgreSQL's units: one page is 8 KB of stored bytes. A scan costs its stored bytes, plus CPU for the columns it decodes. One key lookup costs an index page and a data block, times random_page_cost; a group of lookups shares its rounds. Correlation near 1 makes index order cheap.
3. Memory: a hash join, group or sort that does not fit work_mem adds the writing and reading of its spill, once per pass.
4. joinorder.rs. A block is a set of inner joins; any other join or Apply is one input of it, planned first. Up to planner.join_dp_limit inputs: dynamic programming over connected subsets (DPccp), bushy trees included, keeping for each subset the cheapest plan, overall and per useful order. Above: greedy, the smallest result first. A cross join only when nothing connects. Above 64 inputs keep the written order.
5. Safety rules, before any cost. A nested loop without an index is allowed only when no equality term exists, or one side has at most one row by a unique key. An index join with a guessed outer side (a default was used) is priced with 10 times the rows. Between two plans within 10% take the one whose cost grows less when all estimates double.
6. choose.rs: for a scan the table, each usable index (point, range, IN), index only when it covers; ordered access for ORDER BY, DISTINCT, merge joins and groups. An order needs no Sort when its columns, after those fixed by equality, are the next key columns with the same directions and null orders, or with all of them reversed (ScanOrder::Backward); a NOT NULL column fits either null order. For a join: hash with either side as build, merge, index join. Aggregate Hash or Sorted. LIMIT prices only the part that is read, so ORDER BY id DESC LIMIT 10 walks the key backwards and stops early. MIN and MAX of a first index column read one entry that is not null. The runtime filter goes to the scan that owns the column, below joins that keep it valid. enable_* off adds a large cost, so a plan always exists.
7. lower.rs builds what choose.rs decided; scan.rs passes the order on. A single-table statement with all key columns fixed skips estimates, costs and statistics.
8. plan_for and PlanState: plan with the real values for the first five runs. Then plan once with unknown values, and keep that if its cost is at most the average of the five. Plan again when stats_epoch changed.
9. explain.rs, columns and words as in PostgreSQL: `QUERY PLAN`, "Hash Join  (cost=0.00..1.00 rows=1 width=4)", Index Scan Backward, Hash Cond, Index Cond, Filter, Sort Key, Join Filter. Options ANALYZE, COSTS, TIMING, SUMMARY, BUFFERS, MEMORY, VERBOSE, SETTINGS, FORMAT TEXT and JSON; others 0A000. ANALYZE runs the statement, writes included, and adds the time, rows, loops, peak memory, spilled kB, files and passes of OpCounters. Show constants as the user wrote them, never values from statistics.
10. Planner memory comes from a MemGrant. Check cancel in the join search.

Tests to write:
- prop_joinorder.rs (property): random join graphs and sizes: with 2 to 8 inputs the search finds the cheapest of all trees (listed by brute force); 9 to 40 inputs end in time and join everything.
- it_plan_choice.rs with plan_choice/: 60 statements with fixed statistics, each with its plan (COSTS OFF) and one sentence why. A changed plan needs a reason in M11-S9.md.
- it_plan_choice.rs: with statistics wrong by 100 times either way no plan has a nested loop without an index over two inputs of more than 1,000 rows. Print each plan's distance from the best, in rows touched.
- it_plan_choice.rs: ORDER BY ... DESC LIMIT 10 over 1 million rows, by key and by index: right rows, no Sort, after compact_all at most 4 data blocks read (counter) plus one per looked-up row.
- it_explain.rs: text and JSON for every operator; actual rows add up; ANALYZE of an INSERT inserts.
- it_plans.rs, plans/: logical plans stay; physical ones that a costed choice changes are replaced and listed in M11-S9.md.

Check: `cargo xtask check sql`

Hot path: `cargo xtask bench plan_time` (1, 5 and 10 tables) and `sql_point`, before and after: a lookup by key must not get slower beyond noise.

Do not build: GPU placement (M21), parallel plans, statistics over several columns, hints.

Done when: the brute-force test passes, and each of the 60 plans is the one its sentence explains.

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

## M11-S10 Large joins inside 64 MB

- **Kind:** Build
- **Category:** Wiring and tests
- **Stage:** 4
- **Runs after:** M11-S9

### Files

- Change: `Cargo.lock`
- Change: `crates/datagen/src/lib.rs`
- Add: `crates/datagen/src/trade.rs`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/examples/shell.rs`
- Change: `crates/sql/tests/it_constraints.rs`
- Change: `crates/sql/tests/it_foreign_keys.rs`
- Change: `crates/sql/tests/prop_rules.rs`
- Add: `crates/sql/tests/it_milestone_m11.rs`
- Add: `crates/sql/tests/it_trade.rs`
- Add: `crates/sql/tests/trade/`
- Add: `crates/sql/tests/mem_sql.rs`
- Add: `crates/sql/tests/prop_plans.rs`
- Add: `crates/sql/tests/slt/m11-unique.slt`
- Add: `compat/pgdiff/trade.sh`
- Change: `compat/pgdiff/src/generate.rs`

### How

1. Start the background task for statistics and turn on the tests that waited for a neighbour.
2. Generate a trading data set of eight tables and write 22 business questions in SQL.
3. Record PostgreSQL's answers and compare ours, with little memory and with much.
4. Run the largest joins in a process that the kernel kills at 64 MB.
5. Run thousands of random queries with parts of the planner switched off, and expect the same rows.

### Why

Each operator was proven alone. This slice shows that a whole query with several of them shares 64 MB without failing, and that no choice of the planner changes an answer.

### Impact

Joins, indexes and constraints work together inside the memory limit, which completes M11 and unblocks M12. Gate 3 judges the feature row, not this slice. Amber tier: mostly tests. Read the list of tests that were switched on.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M11-S10 of docs/development-plan/M11-planner-joins-indexes.md.

Read first: docs/development-plan/00-contracts.md A4, A5, A8, B2, B9 and C6; DATABASE_SPEC.md 2 (T1), 5 (Joins, indexes, constraints), 6.1 and 11; the M11 files in docs/decisions/; crates/sql/src/database.rs, crates/sql/tests/ and crates/sql/tests/support/queries.rs; crates/datagen/src/lib.rs and orders.rs; compat/pgdiff/README.md, pg18.sh and src/generate.rs; crates/engine/Cargo.toml (the mem64 list) as a pattern.

Goal: Prove that whole queries with several large joins finish inside 64 MB with PostgreSQL's answers, and that no plan changes an answer.

Files:
  - Change Cargo.lock, crates/datagen/src/lib.rs, crates/sql/Cargo.toml, crates/sql/src/database.rs, crates/sql/examples/shell.rs, crates/sql/tests/it_constraints.rs, crates/sql/tests/it_foreign_keys.rs, crates/sql/tests/prop_rules.rs, compat/pgdiff/src/generate.rs
  - Add crates/datagen/src/trade.rs, crates/sql/tests/it_milestone_m11.rs, crates/sql/tests/it_trade.rs, crates/sql/tests/trade/, crates/sql/tests/mem_sql.rs, crates/sql/tests/prop_plans.rs, crates/sql/tests/slt/m11-unique.slt, compat/pgdiff/trade.sh

Build:
1. database.rs: open starts the auto-analyze Task, close stops it. shell.rs: `\timing`, and `\trade <scale>`, which creates the trade tables with primary keys only and loads them through Engine::bulk.
2. Turn on what waited: remove the marks "after M11-S7" in it_constraints.rs and it_foreign_keys.rs, and the skips in prop_rules.rs. it_milestone_m11.rs: every case that S1 took out of it_bind_errors.rs (listed in M11-S1.md) now works. If one does not, stop and name its slice. Record m11-unique.slt from scripts/m11-unique.sql with PostgreSQL 18.
3. trade.rs: a seeded generator of eight tables: region, nation, supplier, customer, part, part_supplier, orders, order_line. The shape follows the TPC-H schema; text, names and value rules are our own. Columns are called id, name, total, quantity, ordered_on, <table>_id and so on. Skewed on purpose: the last customer holds 5% of the orders, dates cluster, 1% nulls where allowed. Scale 1 is 6 million order lines. Rows come as a stream; the same seed and scale give the same bytes, with a recorded hash.
4. trade/: schema.sql with primary, foreign and secondary keys, and q01.sql to q22.sql. Write each query yourself from a business question of the same kind as the benchmark's: large aggregates, joins of 2 to 8 tables, EXISTS, NOT EXISTS, NOT IN, correlated averages, LEFT JOIN counts, OR of ANDs, a view, top 10. Do not copy text, data or tools of the TPC. Each file starts with the comment: derived from TPC-H, not comparable with published TPC-H results. Every query ends with a full ORDER BY.
5. trade.sh: loads scale 0.01 and 0.1 from trade.rs into a PostgreSQL 18, runs ANALYZE and the 22 queries, and writes trade/answers/<scale>/qNN.tsv. If none is at hand, stop and ask. Never write an answer from our own output.
6. generate.rs: add the new parts to the random scripts: secondary and unique indexes, foreign keys, checks, subqueries, set operations, windows.

Tests to write:
- it_trade.rs: scale 0.01, all queries, with work_mem at the floor and at 256 MB, with and without secondary indexes, before and after ANALYZE: equal to the answers. Scale 0.1 is #[ignore = "slow"].
- it_trade.rs, on a branch: change 5% of the rows on a child. The parent still gives the recorded answers, the child those of a copy that got the same changes on a fresh database.
- mem_sql.rs (memory), in the mem64 list: memory.total_bytes = 64 MB, scale 0.1, one test per group of queries. Every query finishes with the right rows. Counters show that at least three queries spilled, a hash join among them. Heap peak stays below 64 MB less memory.process_bytes. At the end the Query line is back and tmp/ is empty.
- mem_sql.rs: four sessions at once, each with a five-table join, and a CREATE INDEX beside them: each finishes or fails with 53200, and none is killed. At least one always finishes. A second run alone then works.
- prop_plans.rs (property): 200 random queries of support/queries.rs per seed over tables with random indexes. Run each with the chosen plan and with 4 random sets of switched-off rules and enable_* settings, work_mem at the floor or high, before and after ANALYZE: equal rows, in equal order where ORDER BY is full. On a failure print the seed, both plans and the shortest query.
- prop_plans.rs: over all runs every physical operator, every rule and both scan orders were used at least 20 times. Print the counts.

Check: `cargo xtask check datagen sql --sim index,sequence,spill,sql`, then `cargo xtask mem64 mem_sql`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: speed comparisons with other databases (M17), transactions (M12), new planner rules. If a query is wrong or does not fit, add the failing case, then stop and name the slice that owns the file. Do not shrink data or raise the limit.

Done when: all 22 queries give PostgreSQL's answers at both memory sizes, the 64 MB run ends without a kill, and the random plans agree.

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

After every slice has merged, the owner does these by hand, from the repository root. The program `shell` is in `crates/sql/examples/shell.rs`; `\trade 0.1` in it creates and fills the trade tables with primary keys only, and `\timing` shows how long each statement took.

- **All tests:** `cargo xtask check base engine datagen sql --sim index,sequence,spill,catalog,sql --fuzz spill_batch,catalog_row,sql_parse`. The last line is `CHECK PASSED`. Read the list of skipped tests above it.
- **More seeds:** `cargo xtask sim index --seeds 5000` and `cargo xtask sim sequence --seeds 5000`, left running while you do something else. No failure.
- **See the planner learn:** `cargo run --release -p sql --example shell -- /tmp/plantest`, then `\trade 0.1`. Enter `EXPLAIN SELECT c.name, o.total FROM customer c JOIN orders o ON o.customer_id = c.id WHERE c.id = 42;`. Then `ANALYZE;` and the same `EXPLAIN` again. The estimated rows of `orders` fall from several hundred, a guess, to about what `EXPLAIN ANALYZE` reports as actual rows. Then `CREATE INDEX orders_customer ON orders (customer_id);`, and the plan reads `orders` through `orders_customer`. Last, `EXPLAIN ANALYZE SELECT * FROM orders ORDER BY id DESC LIMIT 10;` shows a backward scan and no Sort, and the scan returned at most about a thousand rows, not the whole table.
- **Watch a join spill:** both tables are stored in the order of the join key, so the planner would merge them. Turn that off with `SET enable_mergejoin = off;`, then `SET work_mem = '1MB';` and `EXPLAIN ANALYZE SELECT count(*) FROM orders o JOIN order_line l ON l.order_id = o.id;`. The hash join shows spilled kB and files, and the count is the same as with `SET work_mem = '256MB';`. Afterwards `ls /tmp/plantest/tmp` shows nothing.
- **Kill an index build:** in the shell enter `CREATE INDEX line_part ON order_line (part_id);` and, while it runs, `kill -9` the process from another window. If it is too quick for you, use a new folder with `\trade 1`. Open the folder again. `EXPLAIN SELECT * FROM order_line WHERE part_id = 7;` does not use `line_part`, and the query gives its rows. Run the same `CREATE INDEX` again: it works, and the query with the index returns the same rows as before.
- **Constraints say no:** create `CREATE TABLE p (id int PRIMARY KEY, email text UNIQUE); CREATE TABLE c (id int GENERATED ALWAYS AS IDENTITY PRIMARY KEY, p_id int REFERENCES p ON DELETE CASCADE, n int CHECK (n > 0));`, one statement at a time. A second equal `email` is 23505, a child without parent 23503, `n = 0` is 23514, an own `id` for `c` 428C9. Delete a parent, and its children are gone.
- **In 64 MB:** `cargo xtask mem64 mem_sql`. It passes and prints `memory.peak` below 64 MB. The kernel's limit is what counts here, not our own count.
- **Break it on purpose:** on a scratch branch, make step C of the index build in `crates/sql/src/index/build.rs` return at once, and run `cargo xtask check sql --sim index`. It must end with `CHECK FAILED` and a seed. Put it back, let `gate::commit` in `crates/sql/src/constraint/gate.rs` skip the gate, and run `cargo xtask check sql`: the constraint model must find an orphan. If either is not caught, the tests are too weak: stop, and do not start M12. Throw the branch away.
