# M18 · Vectors

**Goal:** Store embeddings and find the nearest ones from disk, inside the same 64 MB, with the types, operators and index commands of pgvector. An index follows every insert, update and delete in the same commit, on every branch, and keeps its quality while the data changes.<br>
**Phase:** 4, search<br>
**Depends on:** M17 (Gate 3 approved)<br>
**Spec:** sections 6.7, 6.1 (6 MB of cluster centres), 5 (row "Vector columns and search"), 7 and 9 (milestone 4); target T4, judged at Gate 4<br>
**Switches:** `experimental.vectors`<br>
**Reserved ids:** engine tables 80 to 89 (80 and 81 used), error codes 1800 to 1899, encodings 64 to 79 and block kinds 64 to 71 (none used). The tables of each index get ordinary storage ids from 1,000 up, as secondary indexes do<br>
**Goes live when:** Gate 4 is approved in M20. Until then `experimental.vectors` stays off by default, and T4 is not claimed.

This file has one slice more than its brief: M18-S10 teaches the engine to read many key ranges in one parallel round. Without it a search would wait for the disk once per cluster. It stands after M18-S5 because it runs in the same stage.

Several slices compare with pgvector 1.0 on a real PostgreSQL 18. The top of `M10-sql-core.md` installed PostgreSQL in the Linux machine; add pgvector once, before M18-S2: `limactl shell dev bash -lc 'sudo apt-get install -y postgresql-18-pgvector'`. It has the PostgreSQL licence, serves as a judge in tests only, and is never shipped or copied.

How an index works, in short: rows are grouped into clusters of about 250 similar vectors. The centre of each cluster stays in memory. On disk each row has a code of one bit per dimension, stored by cluster, and a copy at one byte per dimension. A search picks the nearest 64 clusters, reads their codes, checks the best few hundred rows against the byte copies, and the last few against the real vectors.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M18-S1 | Scaffold: search crate and the bytes of a vector index | Build | 1 | none |
| M18-S2 | Vector types, operators and distance kernels | Build | 2 | M18-S1 |
| M18-S3 | Clustering inside the budget | Build | 2 | M18-S1 |
| M18-S4 | 1-bit codes | Build | 2 | M18-S1 |
| M18-S5 | Storing and maintaining the index | Build | 2 | M18-S1 |
| M18-S10 | Many ranges in one parallel read | Build | 2 | M18-S1 |
| M18-S6 | Search from disk | Build | 3 | M18-S2, M18-S3, M18-S4, M18-S5, M18-S10 |
| M18-S7 | SQL: CREATE INDEX, ORDER BY distance LIMIT k | Build | 3 | M18-S2, M18-S3, M18-S4, M18-S5 |
| M18-S8 | Splits, merges and drift | Build | 3 | M18-S3, M18-S4, M18-S5 |
| M18-S9 | Recall harness and tuning | Build | 4 | M18-S6, M18-S7, M18-S8 |

## M18-S1 Scaffold: search crate and the bytes of a vector index

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `docs/catalog.md`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/base/src/settings/vector.rs`
- Change: `crates/kernels/Cargo.toml`
- Change: `crates/kernels/src/lib.rs`
- Add: `crates/kernels/src/distance/mod.rs`
- Add: `crates/kernels/src/distance/scalar.rs`
- Add: `crates/kernels/src/distance/x86.rs`
- Add: `crates/kernels/src/distance/neon.rs`
- Add: `crates/kernels/src/hamming/mod.rs`
- Add: `crates/kernels/src/hamming/scalar.rs`
- Add: `crates/kernels/src/hamming/x86.rs`
- Add: `crates/kernels/src/hamming/neon.rs`
- Add: `crates/kernels/benches/distance.rs`
- Add: `crates/kernels/benches/hamming.rs`
- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/engine.rs`
- Add: `crates/engine/src/many.rs`
- Add: `crates/engine/benches/scan_many.rs`
- Add: `docs/vectors.md`
- Add: `crates/search/Cargo.toml`
- Add: `crates/search/src/lib.rs`
- Add: `crates/search/src/fuzz.rs`
- Add: `crates/search/src/vector/mod.rs`
- Add: `crates/search/src/vector/def.rs`
- Add: `crates/search/src/vector/host.rs`
- Add: `crates/search/src/vector/notes.rs`
- Add: `crates/search/src/vector/params.rs`
- Add: `crates/search/src/vector/types_io.rs`
- Add: `crates/search/src/vector/rotate.rs`
- Add: `crates/search/src/vector/quant8.rs`
- Add: `crates/search/src/vector/codes.rs`
- Add: `crates/search/src/vector/centres.rs`
- Add: `crates/search/src/vector/kmeans.rs`
- Add: `crates/search/src/vector/store.rs`
- Add: `crates/search/src/vector/maintain.rs`
- Add: `crates/search/src/vector/build.rs`
- Add: `crates/search/src/vector/check.rs`
- Add: `crates/search/src/vector/search.rs`
- Add: `crates/search/src/vector/maintain_background.rs`
- Add: `crates/search/benches/codes.rs`
- Add: `crates/search/benches/centres.rs`
- Add: `crates/search/benches/vector_search.rs`
- Add: `crates/search/tests/support/mod.rs`
- Add: `crates/search/tests/fuzz_quick.rs`
- Add: `crates/search/tests/prop_vector_forms.rs`
- Add: `crates/search/tests/golden_vector.rs`
- Add: `crates/search/golden/v1/vector-index.rows`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/catalog/info.rs`
- Change: `crates/sql/src/catalog/tables.rs`
- Change: `crates/sql/src/catalog/bootstrap.rs`
- Change: `crates/sql/src/catalog/lookup.rs`
- Change: `crates/sql/src/catalog/ddl.rs`
- Change: `crates/sql/src/types/mod.rs`
- Change: `crates/sql/src/bind/mod.rs`
- Change: `crates/sql/src/index/mod.rs`
- Change: `crates/sql/src/opt/mod.rs`
- Change: `crates/sql/src/exec/mod.rs`
- Add: `crates/sql/src/types/vector.rs`
- Add: `crates/sql/src/types/bits.rs`
- Add: `crates/sql/src/bind/extension.rs`
- Add: `crates/sql/src/index/vector.rs`
- Add: `crates/sql/src/opt/vector_rule.rs`
- Add: `crates/sql/src/exec/vectorscan.rs`
- Add: `crates/sql/tests/golden_catalog_m18.rs`
- Add: `crates/sql/golden/v1/catalog-m18.rows`
- Add: `fuzz/fuzz_targets/vector_text.rs`
- Add: `fuzz/fuzz_targets/vector_binary.rs`
- Add: `fuzz/fuzz_targets/vector_rows.rs`

### How

1. Create the search crate with every module of the milestone and its final signatures.
2. Write `docs/vectors.md`: how a vector is turned, rounded and coded, and the rows of the three tables of an index.
3. Finish exactly that code now, in its simple form, with a golden file, because it decides the bytes on disk.
4. Give the shared parts a form that is right but slow, such as a search that looks at every row, so later slices can test against something that works.
5. Add the catalog rows, settings, switch, fuzz targets and empty benchmarks.

### Why

Five slices build next at the same time, and three after them. They meet in the same rows on disk, so these rows must have one definition, written down before anyone stores one.

### Impact

M18-S2 to M18-S5 and M18-S10 can start together. A database without vectors is stored as before. Red tier: new rows on disk and catalog tables. Merging it is your sign-off of `docs/vectors.md`, so read that document first.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S1 of docs/development-plan/M18-vectors.md.

Read first: docs/development-plan/00-contracts.md A1 to A7, B0 to B2, B5, B8, B9, B16, B21, B22, C2; DATABASE_SPEC.md 6.7; docs/catalog.md; crates/kernels/src/filter/ (pattern); crates/engine/src/engine.rs, memory.rs, snapshot.rs; crates/sql/src/catalog/, index/, database.rs. Paper: "RaBitQ" (arXiv 2405.12497).

Goal: Create crates/search, fix the bytes of a vector index, and finish the small parts later slices share.

These points narrow contracts B16 on purpose and are no conflict: all domains share one set of three tables that start with the domain column; the vectors table is keyed by row and names the cluster, or a delete could not find it; SearchParams gains max_distance.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock, docs/catalog.md, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs, crates/kernels/Cargo.toml, crates/kernels/src/lib.rs, crates/engine/Cargo.toml, crates/engine/src/lib.rs, crates/engine/src/engine.rs
  - Add docs/vectors.md, crates/base/src/settings/vector.rs, crates/kernels/src/distance/mod.rs, crates/kernels/src/distance/scalar.rs, crates/kernels/src/distance/x86.rs, crates/kernels/src/distance/neon.rs, crates/kernels/src/hamming/mod.rs, crates/kernels/src/hamming/scalar.rs, crates/kernels/src/hamming/x86.rs, crates/kernels/src/hamming/neon.rs, crates/kernels/benches/distance.rs, crates/kernels/benches/hamming.rs, crates/engine/src/many.rs, crates/engine/benches/scan_many.rs
  - Add crates/search/Cargo.toml, crates/search/src/lib.rs, crates/search/src/fuzz.rs, crates/search/src/vector/mod.rs, crates/search/src/vector/def.rs, crates/search/src/vector/host.rs, crates/search/src/vector/notes.rs, crates/search/src/vector/params.rs, crates/search/src/vector/types_io.rs, crates/search/src/vector/rotate.rs, crates/search/src/vector/quant8.rs, crates/search/src/vector/codes.rs, crates/search/src/vector/centres.rs, crates/search/src/vector/kmeans.rs, crates/search/src/vector/store.rs, crates/search/src/vector/maintain.rs, crates/search/src/vector/build.rs, crates/search/src/vector/check.rs, crates/search/src/vector/search.rs, crates/search/src/vector/maintain_background.rs
  - Add crates/search/benches/codes.rs, crates/search/benches/centres.rs, crates/search/benches/vector_search.rs, crates/search/tests/support/mod.rs, crates/search/tests/fuzz_quick.rs, crates/search/tests/prop_vector_forms.rs, crates/search/tests/golden_vector.rs, crates/search/golden/v1/vector-index.rows
  - Change crates/sql/Cargo.toml, crates/sql/src/database.rs, crates/sql/src/catalog/info.rs, crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/bootstrap.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/types/mod.rs, crates/sql/src/bind/mod.rs, crates/sql/src/index/mod.rs, crates/sql/src/opt/mod.rs, crates/sql/src/exec/mod.rs
  - Add crates/sql/src/types/vector.rs, crates/sql/src/types/bits.rs, crates/sql/src/bind/extension.rs, crates/sql/src/index/vector.rs, crates/sql/src/opt/vector_rule.rs, crates/sql/src/exec/vectorscan.rs, crates/sql/tests/golden_catalog_m18.rs, crates/sql/golden/v1/catalog-m18.rows, fuzz/fuzz_targets/vector_text.rs, fuzz/fuzz_targets/vector_binary.rs, fuzz/fuzz_targets/vector_rows.rs

Build:
1. Settings vector (default; range): rows_per_cluster (250; 32 to 10,000), probes (64; 1 to 65,536, session), rerank (400; 10 to 100,000, session), search_bytes (3 MB; 1 MB to 1 GB), build_bytes (3 MB; 2 MB to 64 GB), background (true), sweep_minutes (1,440). Corrupt "vector index" 1800, "vector value" 1801. engine.rs: open with a Vector or HalfVector column in any schema and the switch off is NotSupported("experimental.vectors"); add_shrinker(order, name, free).
2. many.rs: Snapshot::scan_many(table, ranges: &[KeyRange], columns, window_bytes) -> Result<ManyScan>; next() -> Result<Option<(usize, Batch)>>, ranges in the given order. For now one scan each.
3. Kernels, mod.rs and scalar.rs complete: distance l2_sq, dot, cosine_parts, l1, l2_sq_u8(q, lo, step, bytes), dot_u8, widen_half, narrow_half (to even); hamming xor_count, and_or_count, plane_counts(planes, codes, out). Equal bits on every CPU: 16 sums, element i goes to sum i mod 16 in rising order, multiply, then add, never fused; at the end s[j] += s[j + 8], then 4, 2, 1.
4. docs/vectors.md, first line "Status: draft until the owner merges M18-S1", describes 5 to 9; write that code complete, f32 unless said.
5. Index vector: the value; for cosine divided by its length. Null, or zero under cosine: no entry. Pad with zeros to code_bits = max(256, dims rounded up to 64).
6. rotate.rs: signs from SplitMix64(seed), 4 * code_bits. Four rounds: flip signs; Hadamard transform over the largest power of two m, on the first m values in rounds 1 and 3, the last m in 2 and 4, times 1/sqrt(m); if m < code_bits, each pair (i, i + half) becomes (a + b, a - b)/sqrt(2).
7. quant8.rs: lo, step = (hi - lo)/255, byte = round((v - lo)/step), value = lo + step * byte; err = length of the difference, rounded up. When a square could overflow: err infinite, epoch -1 below.
8. codes::encode(x, c), both as their bytes read back: r = x - c; bit i = r[i] > 0, lowest bit first; dist = |r|; ip = sum|r[i]| / (sqrt(code_bits) * |r|), 1 when dist is 0; cr = <c, r>.
9. store.rs, schemas. centres: [domain], cluster I32; parent, epoch I32, state I16 (1 open, 2 closed), rows I64, lo, step, centre Bytes, and on row -1 only: stamp Uuid, clusters I32, history Bytes (last 32 changes: stamp before, up to 8 cluster ids, or "many"), filled_to Bytes. codes: [domain], cluster, rest of the row key; epoch, code BitVector, dist, ip, cr (inner product only). vectors: row key; cluster, lo, step, err, body Bytes. block_bytes 16, 32, 16 KB. Our column ids from 1, key columns 1,000 plus position. Without row -1 there is one open cluster 0 with centre zero and epoch 0. A stamp changes with every centre row.
10. def.rs: Metric { L2, InnerProduct, Cosine }::distance -> f64, the one function SQL uses too; VectorDef (ids, columns, cast, dims, seed); VectorIndex { def, domain, centres, notes, budget, cancel }. host.rs: TableReads { seq, get_many, scan }, for Snapshot; IndexHost { begin -> Arc<dyn TableReads>, lock(row keys) -> Vec<bool>, commit(ops) -> bool (false: conflict, nothing written), check }; RowFilter { columns, keep(keys, rows, out) }; VectorStream { rewind, next }; WorkCx { env, budget, spill keys, check() }. database.rs keeps one CentreCache and Notes. notes.rs: queue of (branch, index, domain, cluster, reason), 1,024 entries. SearchParams with Default, SearchOutcome { hits, complete, stats }.
11. Right but slow, complete: CentreSet::read, nearest, assign; CentreCache (reads every time); kmeans::train (evenly spaced rows as centres); search::exact over the user's table, which search calls until S6.
12. bind/mod.rs sends CREATE and DROP EXTENSION to extension.rs. Catalog, complete: 80 extensions: name; schema, version. 81 vector_indexes: index; centres, vectors, column, cast, metric, dims, seed, format. Row 22 of the index: codes as storage, method, operator class and WITH in options. IndexDef gains method. CatalogWriter adds and drops both; drop and truncate queue all three storages in 26. The first vector index on a branch sets the format in table 20 to 3; accept 1 to 3, so an older program refuses the branch instead of changing rows without their index.
13. Bench groups, empty: kernel_distance, kernel_hamming, scan_many, vector_codes, vector_centres, vector_search. The rest: stubs naming their slice.

Tests to write:
- prop_vector_forms.rs: rotation keeps lengths and distances within 1e-5; err holds; dims 1, 3, 768, 1,000, 1,536, 4,000; equal rows and extreme values.
- golden_vector.rs, golden_catalog_m18.rs (golden). support/mod.rs: an IndexHost on Sim, and made-up vectors that have near neighbours: 16 hidden numbers (one of 100 topics plus a spread) times a fixed random matrix, plus 5% noise.

Check: `cargo xtask check base kernels engine search sql --sim catalog --fuzz vector_text,vector_binary,vector_rows,catalog_row`

Do not build: any stub's body.

Done when: the check passes and no parallel slice needs a mod.rs or Cargo.toml.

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

## M18-S2 Vector types, operators and distance kernels

- **Kind:** Build
- **Category:** SQL types
- **Stage:** 2
- **Runs after:** M18-S1

### Files

- Change: `crates/kernels/src/distance/scalar.rs`
- Change: `crates/kernels/src/distance/x86.rs`
- Change: `crates/kernels/src/distance/neon.rs`
- Change: `crates/kernels/benches/distance.rs`
- Add: `crates/kernels/tests/prop_distance.rs`
- Change: `crates/search/src/vector/types_io.rs`
- Change: `crates/sql/src/types/vector.rs`
- Change: `crates/sql/src/types/bits.rs`
- Change: `crates/sql/src/types/pgtype.rs`
- Change: `crates/sql/src/types/text_io.rs`
- Change: `crates/sql/src/types/binary_io.rs`
- Change: `crates/sql/src/types/cast.rs`
- Change: `crates/sql/src/parse/ast.rs`
- Change: `crates/sql/src/parse/convert.rs`
- Change: `crates/sql/src/parse/print.rs`
- Change: `crates/sql/src/bind/extension.rs`
- Change: `crates/sql/src/bind/coerce.rs`
- Change: `crates/sql/src/expr/func.rs`
- Change: `crates/sql/src/expr/ops.rs`
- Change: `crates/sql/src/expr/compare.rs`
- Change: `crates/sql/src/expr/agg.rs`
- Add: `crates/sql/src/expr/func/vecfn.rs`
- Change: `crates/sql/src/opt/analyze.rs`
- Change: `crates/sql/src/syscat/types.rs`
- Change: `crates/sql/src/syscat/class.rs`
- Add: `crates/sql/tests/it_vector_types.rs`
- Add: `crates/sql/tests/prop_vector_types.rs`
- Add: `crates/sql/tests/fixtures/pg18-vectors.cases`
- Add: `crates/sql/tests/fixtures/pg18-vectors.tsv`
- Change: `compat/pgdiff/record.sh`
- Change: `compat/pgdiff/run.sh`
- Add: `compat/pgdiff/scripts/m18-vectors.sql`
- Add: `crates/sql/tests/slt/m18-vectors.slt`
- Add: `fuzz/corpus/vector_text/`
- Add: `fuzz/corpus/vector_binary/`

### How

1. Add the types `vector(n)`, `halfvec(n)` and `bit(n)` with pgvector's text and binary forms.
2. Add its operators, functions, sums and averages, all built on one set of distance functions.
3. Make those functions fast with wide registers, in a fixed order of adding, so every CPU gives the same bits.
4. Accept `CREATE EXTENSION vector`, and show the types where client libraries look for them.
5. Compare with recorded answers of a real pgvector.

### Why

Applications already speak pgvector. If a type, an error or a distance differs, they break. And if two CPUs gave different distances, a restored backup could order rows differently.

### Impact

Vectors can be stored, compared and searched exactly, without an index. It unblocks M18-S6 and M18-S7. Red tier: the stored form of three types. Read the rule for types without a length.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S2 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A2, A4, A7, B1, B9, B12, B16 and B22; crates/kernels/src/distance/ and level.rs; crates/search/src/vector/def.rs and types_io.rs; crates/sql/src/types/, expr/, syscat/types.rs and syscat/class.rs; docs/decisions/M13-S5.md (arrays); compat/pgdiff/record.sh and README.md. The README of pgvector 1.0 on GitHub, for behaviour only. Copy none of its code.

Goal: pgvector's types, operators and functions with its results and error codes, on distance kernels that give the same bits on every CPU.

Files:
  - Change crates/kernels/src/distance/scalar.rs, crates/kernels/src/distance/x86.rs, crates/kernels/src/distance/neon.rs, crates/kernels/benches/distance.rs, crates/search/src/vector/types_io.rs
  - Change crates/sql/src/types/vector.rs, crates/sql/src/types/bits.rs, crates/sql/src/types/pgtype.rs, crates/sql/src/types/text_io.rs, crates/sql/src/types/binary_io.rs, crates/sql/src/types/cast.rs, crates/sql/src/parse/ast.rs, crates/sql/src/parse/convert.rs, crates/sql/src/parse/print.rs, crates/sql/src/bind/extension.rs, crates/sql/src/bind/coerce.rs
  - Change crates/sql/src/expr/func.rs, crates/sql/src/expr/ops.rs, crates/sql/src/expr/compare.rs, crates/sql/src/expr/agg.rs, crates/sql/src/opt/analyze.rs, crates/sql/src/syscat/types.rs, crates/sql/src/syscat/class.rs, compat/pgdiff/record.sh, compat/pgdiff/run.sh
  - Add crates/kernels/tests/prop_distance.rs, crates/sql/src/expr/func/vecfn.rs, crates/sql/tests/it_vector_types.rs, crates/sql/tests/prop_vector_types.rs, crates/sql/tests/fixtures/pg18-vectors.cases, crates/sql/tests/fixtures/pg18-vectors.tsv
  - Add compat/pgdiff/scripts/m18-vectors.sql, crates/sql/tests/slt/m18-vectors.slt, fuzz/corpus/vector_text/, fuzz/corpus/vector_binary/

Build:
1. Stored form. With a length: ColumnType::Vector, HalfVector, BitVector. Without one (a column of plain `vector`, as some frameworks create, and the result of most functions): ColumnType::Bytes holding f32 or half values little-endian, or for bit a u32 bit count, then the bytes. Every function takes both, through one accessor that yields &[f32].
2. pgtype.rs: vector 16,370, its array 16,371, halfvec 16,372 and 16,373, bit 1560 and 1561. typmod is the length. Length 1 to 16,000, else 22023 `dimensions for type vector must be at least 1`, `... cannot exceed 16000`. vector and halfvec appear in pg_type in the extension's schema, public without one, because asyncpg looks there. sparsevec and varbit are 0A000.
3. types_io.rs, text: [1,2.5,-3], spaces allowed around numbers; output without spaces, shortest digits. 22P02 for bad text; 22003 out of range; 22000 for NaN, infinity, no elements, and `expected 3 dimensions, not 2`; 54000 over 16,000. No message holds a value (contracts A2). Binary: length i16, i16 zero, then big-endian floats or halves. Check the length against the bytes left before allocating. Float to half rounds to even; a finite value past the range is 22003.
4. bits.rs: B'101' and X'1F' in convert.rs and print.rs, bit(n) with first bit highest, default 1, up to 1,000,000. Assignment of another length is 22026; an explicit cast cuts or pads with zeros on the right. Comparison operators, <~> and <%>; the others are 0A000. bit works without the switch.
5. Operators for vector and halfvec: <-> <#> <=> <+> give float8 through Metric::distance and kernels::distance::l1; + - * by element (22003 when a result overflows); ||; = <> < <= > >= by elements, then length. -0 equals 0. Different lengths are 22000 `different vector dimensions 3 and 2`. Cosine with a zero vector is NaN. A string constant beside a vector becomes a vector.
6. vecfn.rs: l2_distance, inner_product, cosine_distance, l1_distance, vector_dims, vector_norm, l2_norm, l2_normalize, binary_quantize (bit = value above 0), subvector (from 1), hamming_distance, jaccard_distance; aggregates sum and avg (f64 per element, 22000 on mixed lengths, null for no rows). All immutable, strict and leakproof only if no error depends on a value.
7. cast.rs: int, real, double and numeric arrays to vector and halfvec, vector to real[], between vector and halfvec, a length check for vector(n); contexts as in pgvector's pg_cast, recorded with the fixture. An array with null is 22004.
8. compare.rs: group_key and sort_key for all three. They cannot be a key or a btree column: 0A000. ANALYZE takes null share and width only.
9. x86.rs (AVX2 with F16C) and neon.rs: first compile the scalar body under the target feature, then write intrinsics only where the bench gains. Keep the 16 sums and the order of docs/vectors.md; no fused multiply-add. Two AVX2 or four NEON registers hold them; the tail goes to its own sums.
10. extension.rs: CREATE EXTENSION [IF NOT EXISTS] vector [SCHEMA s] [VERSION v] [CASCADE] writes table 80, version "1.0.0"; a second one is 42710 or a notice. Other names stay 0A000. DROP EXTENSION (add it to ast.rs if it is missing) is 2BP01 while a column or index uses it, 0A000 with CASCADE. pg_extension shows the row. The types work without it.
11. With experimental.vectors off, naming vector or halfvec, their functions, or this extension is NotSupported and names the switch.
12. record.sh: lines `X <sql>` run once before the cases, here CREATE EXTENSION vector. run.sh: a script that starts with `-- needs: vector` is skipped, and printed as skipped, when the judge lacks it. If no PostgreSQL 18 with pgvector is at hand, stop and ask. Never write a .tsv or .slt by hand.

Tests to write:
- prop_distance.rs (property): every version equals scalar bit for bit, lengths 0 to 2,100, alignments 0 to 63, huge and tiny values; all 65,536 halves widen right and narrow back.
- it_vector_types.rs: 300 recorded cases; distances within 1e-6 relative, small whole numbers exact, everything else equal. Each error code. pg_type, pg_extension, two extension schemas, the switch off.
- prop_vector_types.rs (property): text and binary round trips; grouping and order against a plain comparison; sum and avg over any split of the rows.
- m18-vectors.sql: 150 statements with exact nearest neighbour queries, joins, averages per group, null vectors.

Check: `cargo xtask check kernels search sql --fuzz vector_text,vector_binary`, then `KERNELS=scalar cargo xtask check kernels`

Hot path: `cargo xtask bench kernel_distance` (1,536 dimensions, f32 and bytes), before and after.

Do not build: any index or planner change (M18-S7), sparse vectors, code from pgvector.

Done when: every recorded answer matches, and scalar, AVX2 and NEON agree in every bit.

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

## M18-S3 Clustering inside the budget

- **Kind:** Build
- **Category:** Search code
- **Stage:** 2
- **Runs after:** M18-S1

### Files

- Change: `crates/search/src/vector/kmeans.rs`
- Change: `crates/search/src/vector/centres.rs`
- Change: `crates/search/benches/centres.rs`
- Add: `crates/search/tests/prop_kmeans.rs`
- Add: `crates/search/tests/it_centres.rs`
- Add: `crates/search/tests/mem_kmeans.rs`

### How

1. Take a sample of the vectors, write it to a temporary file, and split it into at most 16 groups.
2. Split each group again in the same way, until every group is about 250 rows large.
3. Keep only the resulting centres, at one byte per dimension.
4. Hold the centres of recently used indexes in memory, and share one copy between branches that have the same ones.
5. When memory is refused, read the centres from disk for each search: slower, with the same answer.

### Why

A common way of clustering keeps all centres at full precision, twice. For a million vectors that is 48 MB, and we have three. Splitting in small steps needs a fixed amount for any table.

### Impact

A build gets good clusters within 3 MB, and a search finds the nearest ones from about 6 MB for a million vectors. It unblocks M18-S6, M18-S7 and M18-S8. Amber tier: bad clusters cost recall and speed, never a wrong distance.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S3 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A2 to A4, B2, B8, B16 and C6; DATABASE_SPEC.md 6.1 and 6.7; crates/search/src/vector/ (def.rs, host.rs, quant8.rs, rotate.rs and store.rs are complete); crates/kernels/src/distance/mod.rs; crates/engine/src/crypt/spillseal.rs and memory.rs (WorkMemory). Papers: Arthur and Vassilvitskii, "k-means++" (2007); Nister and Stewenius, "Scalable Recognition with a Vocabulary Tree" (2006).

Goal: Find good cluster centres for a table of any size in fixed memory, and answer "which centres are nearest" from memory, or from disk when memory is short.

Files:
  - Change crates/search/src/vector/kmeans.rs, crates/search/src/vector/centres.rs, crates/search/benches/centres.rs
  - Add crates/search/tests/prop_kmeans.rs, crates/search/tests/it_centres.rs, crates/search/tests/mem_kmeans.rs

Build:
kmeans.rs
1. All vectors here are rotated index vectors in the 8-bit form of quant8.rs. Centres under work are f32; their distance to a vector is kernels::distance::l2_sq_u8. Every metric clusters by L2. Everything lives in one WorkMemory of vector.build_bytes on BudgetLine::Query.
2. split(part: &mut dyn VectorStream, k, seed, cx) -> Result<Vec<Centre>>, k from 2 to 16. Work on at most 256 * k vectors of the part, spread evenly, read again from the stream in each pass. Start: k-means++ on the first 1,024 of them, with a generator seeded by `seed`, never env.rng inside. Then up to 10 passes: assign, add up in f64, new means; stop when under 1% of the vectors change group.
3. A group that becomes empty restarts at the vector farthest from its centre in the largest group, at most 3 times, then it is left out. When all vectors are equal, return one centre. The caller decides what that means.
4. train(sample, rows, def, max_clusters, cx): target = max(rows_per_cluster, rows / max_clusters rounded up); want = rows / target rounded up. want of 1 gives the mean. Write the sample through SpillWriter with the spill keys of WorkCx, so an encrypted database leaves no readable vector in tmp/. Then a work list of (file, vectors, centres wanted): wanted at most 16, call split and finish; more, split into 16, copy each vector to its group's file, and share the wanted number among the groups by size, each at least 1, by largest remainder. Remove a file as soon as it is used. A group with fewer vectors than centres wanted takes what it has.
5. The last split of a branch gives its centres one parent number, for item 9. The same sample, seed and settings give the same centres, bit for bit.
6. def.max_clusters(bytes) = bytes / (code_bits + code_bits / 16 + 48), where bytes is the VectorCentres floor. At 64 MB and 1,536 dimensions that is about 3,700 clusters, so a million rows have about 270 per cluster.
7. Call cx.check() for every batch of 256 vectors. An error or cancel removes all files.

centres.rs
8. CentreSet: ids, epochs, states, lo, step, bytes in chunks of 64 centres behind Arc, a group table, and one reservation on BudgetLine::VectorCentres. nearest(q, n): by L2 or, for inner product, by the largest <q, c>; ties by lower id. Closed centres are returned when near but do not count towards n, because they may still hold late rows.
9. assign(x) looks at the mean of each parent group (8-bit, made at load), then at the open centres of the 8 nearest groups. With fewer than 256 centres it looks at all.
10. CentreCache::get(reads, def, domain). Read row -1 at the caller's snapshot. No row: the one implicit cluster. Otherwise the stamp names the set, whatever the branch, so 10,000 branches share one copy. A cached older set whose stamp is in `history`: copy only the chunks that change and read the named centres with get_many. Else read all. Readers of the old set keep it.
11. Sets in use are pinned by Arc. The least recently used go when another one needs room, and in the shrinker, order 15, registered through Engine::add_shrinker. KeyDestroyed from the read drops that domain's sets, so nothing of a deleted tenant stays in use.
12. When the reservation is refused, return Centres::Stream: nearest and assign then walk the centre rows in batches of 64 and keep the best n. Same answer as from memory. Count vector_centres_streamed_total.
13. A centre of wrong length, an id outside 0 to clusters - 1, a gap, or a number that is not finite is Corrupt { what: "vector index" }.

Tests to write:
- prop_kmeans.rs (property): random clustered data, dims 3, 100 and 1,536: the mean distance to the nearest centre is at most 1.3 times that of 20 passes of a plain k-means in the test with as many centres; group sizes stay under 8 times the target; same seed, same bytes.
- prop_kmeans.rs: 0, 1 and 2 vectors, all equal, two different values, fewer vectors than centres.
- it_centres.rs: nearest and assign from memory, patched and streamed agree with a plain loop (assign: the nearest open centre in at least 90 of 100 cases, never a closed one); two branches with one stamp share memory; a set in use survives its successor; a refused reservation; a destroyed domain; each damaged row.
- it_centres.rs: with encryption on, a marker vector is in no file of tmp/ during training.
- mem_kmeans.rs (memory): train on 100,000 vectors of 1,536 dimensions with 3 MB: heap peak at most 3 MB plus 512 KB, and tmp/ is empty afterwards.

Check: `cargo xtask check search`

Hot path: `cargo xtask bench vector_centres` (nearest 64 of 3,700, one assign, 1,536 dimensions). Save the first numbers with --save before.

Do not build: choosing sample rows from a table (M18-S5), changing clusters later (M18-S8), GPU versions (M21).

Done when: the quality bound holds on all seeds, memory stays fixed for any size of input, and a search never fails because the centres do not fit.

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

## M18-S4 1-bit codes

- **Kind:** Build
- **Category:** Search code
- **Stage:** 2
- **Runs after:** M18-S1

### Files

- Change: `crates/search/src/vector/codes.rs`
- Change: `crates/search/src/vector/rotate.rs`
- Change: `crates/search/benches/codes.rs`
- Change: `crates/kernels/src/hamming/scalar.rs`
- Change: `crates/kernels/src/hamming/x86.rs`
- Change: `crates/kernels/src/hamming/neon.rs`
- Change: `crates/kernels/benches/hamming.rs`
- Add: `crates/kernels/tests/prop_hamming.rs`
- Add: `crates/search/tests/prop_codes.rs`
- Add: `crates/search/tests/it_code_quality.rs`

### How

1. Prepare a query once for each cluster: subtract the centre and round each number to four bits.
2. Compare it with a code by counting bits, which is very fast.
3. Turn the count into an estimated distance, and a second number that says how far the estimate can be off.
4. Make the counting use wide registers.
5. Check on real-looking data that the estimate is right on average and the error stays inside the limit as often as the paper says.

### Why

A search looks at about 16,000 rows. With full vectors that is 100 MB from disk per query; with codes it is about 3 MB. It only works if we know how far to trust each estimate.

### Impact

Any stored code gives a distance with an error limit in well under a microsecond. It unblocks M18-S6, M18-S7 and M18-S8. Amber tier: no new bytes, since M18-S1 fixed the code. A wrong limit would cost recall without an error, so read the quality test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S4 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md (rotation, 8-bit form, code: final); docs/development-plan/00-contracts.md A4, A7, B1 and B16; DATABASE_SPEC.md 6.7 and 7; crates/search/src/vector/codes.rs, rotate.rs, quant8.rs and def.rs; crates/kernels/src/hamming/ and level.rs. Papers: Gao and Long, "RaBitQ: Quantizing High-Dimensional Vectors with a Theoretical Error Bound for Approximate Nearest Neighbor Search" (arXiv 2405.12497), sections 3 and 4; "RaBitQ-SSD: Split Codes and Pipelined I/O for SSD-Resident Vector Search" (arXiv 2610.02652), for how bounds save reads. Ideas only, no code.

Goal: Estimate the distance between a query and a stored 1-bit code, without bias and with an error limit, at the speed of counting bits.

Files:
  - Change crates/search/src/vector/codes.rs, crates/search/src/vector/rotate.rs, crates/search/benches/codes.rs
  - Change crates/kernels/src/hamming/scalar.rs, crates/kernels/src/hamming/x86.rs, crates/kernels/src/hamming/neon.rs, crates/kernels/benches/hamming.rs
  - Add crates/kernels/tests/prop_hamming.rs, crates/search/tests/prop_codes.rs, crates/search/tests/it_code_quality.rs

Notation: B = code_bits, q = the rotated query, c = the centre as decoded, x = the row's 8-bit vector as decoded, r = x - c, p = q - c. A code row holds the bits, dist = |r|, ip and cr.

Build:
1. QueryCode::new(def, q, c) for one cluster: p in f32, |p|, lo = min(p), step = (max(p) - min(p)) / 15. Each element becomes u[i] = floor((p[i] - lo) / step + d[i]), kept in 0 to 15. d[i] in [0, 1) is a fixed series from SplitMix64(seed xor 0x5EED), so rounding has no bias over many rows, as in the paper, and the same query gives the same result every time. Store u as 4 bit planes of B / 64 words, and the sum of u. With step = 0 all u are 0.
2. For a code let a = the sum over planes j of 2^j * ones(code AND plane j), and n = ones(code). Then
   t = (2 * step * a + 2 * lo * n - step * sum(u) - B * lo) / sqrt(B), an estimate of <r, p> * ip / dist, and
   s = dist * t / ip estimates <r, p>.
   w = dist * |p| * sqrt((1 - ip^2) / ip^2) * 1.9 / sqrt(B - 1) is its error limit. EPSILON = 1.9 is the paper's value and a named constant.
3. Scores, smaller is nearer. L2 and cosine: dist^2 + |p|^2 - 2 * s, limit 2 * w. Inner product: -(s + <q, c> + cr), limit w. A row with dist 0 has t = 0 and limit 0. ip outside (0, 1.0001], or a number that is not finite, is Corrupt { what: "vector index" }.
4. estimate(query, codes: &[u8], dist, ip, cr, scores: &mut [f32], limits: &mut [f32]) works on up to 1,024 rows of one cluster whose codes lie side by side, as they do in a ColumnVector. Counts come from kernels::hamming::plane_counts in one call. The rest is a plain loop over arrays without branches.
5. The caller skips rows whose epoch differs from the centre's: they were coded against another centre and have no estimate (M18-S6). Say so on the function.
6. Work in f32 with the order of operations as written here; sums over dimensions follow the lane rule of docs/vectors.md. The same input gives the same scores on every CPU.
7. hamming kernels: plane_counts(planes: &[u64], codes: &[u8], out: &mut [(u32, u32)]) gives (a, n) per code; xor_count and and_or_count for SQL's bit type. Scalar uses u64::count_ones. x86.rs: AVX2 with the nibble table (Mula's method) and byte sums added every 31 steps, before they overflow; keep it only where it beats scalar with POPCNT, which needs its own target feature. neon.rs: vcnt and widening adds. No AVX-512.
8. rotate.rs: make it faster without changing a bit: the Hadamard steps as loops over blocks that the compiler can widen, signs applied by xor on the sign bit. golden_vector.rs must pass unchanged.
9. benches/codes.rs, group vector_codes: QueryCode::new, estimate over 250 rows, rotate and encode, at 1,536 dimensions.

Tests to write:
- prop_hamming.rs (property): every version equals a loop over single bits, for code lengths of 4 to 256 words, 0 to 1,024 codes, alignments 0 to 63, all ones and all zeros.
- prop_codes.rs (property): estimate against the formulas in f64 on the unrounded parts, within 1e-4 relative; equal scores for KERNELS=scalar in a child process; dist 0; a constant query; a query equal to the centre; dims 3 padded to 256.
- it_code_quality.rs: 20,000 vectors from the clustered generator of tests/support and 100 queries, dims 384 and 1,536, all three metrics. The mean of (estimate - true) / limit is within 0.02 of 0. The true score lies below score - limit for at most 5% of the rows; 1.9 should give about 3%. Print the share. Of the true ten nearest at least 95% are among the best 400 estimates of 5,000 rows. The comment says that made-up data shows the arithmetic is right and nothing about T4.
- unit: worked example with B = 256 and numbers you can follow by hand.

Check: `cargo xtask check kernels search --fuzz vector_rows`, then the same with KERNELS=scalar in front

Hot path: `cargo xtask bench kernel_hamming` and `cargo xtask bench vector_codes`, before and after.

Do not build: reading codes from disk or choosing clusters (M18-S6), other code sizes than one bit, changes to encode or to the stored rows. If the quality test fails with the formulas as written, stop and show the numbers; do not raise EPSILON.

Done when: the estimate has no bias, the limits hold, and all CPU versions agree in every bit.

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

## M18-S5 Storing and maintaining the index

- **Kind:** Build
- **Category:** Search code
- **Stage:** 2
- **Runs after:** M18-S1

### Files

- Change: `crates/search/src/vector/store.rs`
- Change: `crates/search/src/vector/maintain.rs`
- Change: `crates/search/src/vector/build.rs`
- Change: `crates/search/src/vector/check.rs`
- Add: `crates/search/tests/model_vector_index.rs`
- Add: `crates/search/tests/it_vector_build.rs`
- Add: `crates/search/tests/crash_vector_build.rs`
- Add: `crates/search/tests/mem_vector_build.rs`
- Add: `fuzz/corpus/vector_rows/`

### How

1. For each changed row work out its cluster, its code and its byte copy, and write them in the same commit as the row.
2. Find the old entry of a row through its byte copy, which names its cluster.
3. Build an index for existing rows in small commits, each of which also notes how far it came. After a crash it goes on from there.
4. Let writers go on during the build. They keep their own rows right, and the build leaves those alone.
5. Write a checker that recomputes every entry and compares it, and use it after every random test.

### Why

An entry that is missing makes a document impossible to find, and nobody gets an error. An index that belongs to the same commit as its rows cannot drift apart from them, on any branch or snapshot.

### Impact

Index entries follow rows exactly, and an index can be built beside running writers with a few megabytes. It unblocks M18-S6, M18-S7 and M18-S8. Red tier: stored data, and it deletes entries. Read `maintain.rs` and the checker.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S5 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A2 to A4, B2, B5, B7, B8, B16 and C6; crates/search/src/vector/ (def.rs, host.rs, notes.rs, quant8.rs, codes.rs and tests/support are complete; centres.rs and kmeans.rs work, simply); crates/engine/src/commit/, snapshot.rs and sample.rs; docs/decisions/M11-S7.md for how secondary indexes are built.

Goal: Keep a vector index equal to the user's table in every snapshot and on every branch, and build it for existing rows in small steps that survive a crash.

Files:
  - Change crates/search/src/vector/store.rs, crates/search/src/vector/maintain.rs, crates/search/src/vector/build.rs, crates/search/src/vector/check.rs
  - Add crates/search/tests/model_vector_index.rs, crates/search/tests/it_vector_build.rs, crates/search/tests/crash_vector_build.rs, crates/search/tests/mem_vector_build.rs
  - Add fuzz/corpus/vector_rows/

M18-S3 and M18-S4 improve clustering and codes at the same time. The simple forms from S1 are right.

Build:
1. The rule that everything rests on, on top of store.rs: a row with an indexable vector has exactly one row in `vectors` and exactly one in `codes`, under the cluster that `vectors` names. The code row is a function of the byte vector and one centre. Every change of a code row goes with a Put or Delete in `vectors`, so two writers of one entry meet in one key, and the first commit wins.
2. store.rs: CentreRow, HeadRow, CodeRow, VectorRow to and from Vec<Value>. Check rows that are read: lengths, finite numbers, cluster from 0, step at least 0, else Corrupt { what: "vector index" }. history: encode and decode with every count checked.
3. maintain::entries(cx, changes: &[RowChange { key, had_row, new: Option<&[f32]> }]) -> Result<Vec<WriteOp>>, up to 1,024 rows at once. cx has def, centre cache, notes and a TableReads. Rows with had_row are looked up in `vectors` with one get_many. A new row needs no read.
   - new vector: check dims (22000 through InvalidArgument), prepare for the metric, rotate, quantise. None (null, or zero under cosine) means no entry.
   - the entry exists and lo, step and body are equal in every bit: write nothing.
   - otherwise assign, encode against that centre with its epoch, Put `codes`, Put `vectors`, and Delete the old code row when the cluster changed.
   - no new vector: Delete both.
   - an entry that is missing is written, not reported: the build may not have come this far.
4. A vector whose squares overflow gets err infinite and epoch -1; search always checks it exactly.
5. Tell Notes the change of size per cluster. It is only a hint: a rollback may leave it wrong.
6. build::Build::new(def, cx), step(host: &mut dyn IndexHost) -> Result<More | Wait(Mono) | Done(BuildReport)>: one training or one round per call, for background use; build::run(def, host, cx) loops over it. With a domain column go domain after domain in key order. For each:
   a. Row -1 with filled_to: go on after that key. Without it: sample. For a table without a domain column take Snapshot::sample with random ranges and scan_raw, about 64 rows per wanted centre. Inside one domain scan its range and keep every row until 64 * max_clusters are held, then every second, then every fourth, thinning the file each time.
   b. Up to 2 * rows_per_cluster rows: no centres and no row -1; the implicit cluster 0 serves. Otherwise kmeans::train with def.seed. Write centre rows 0 to n - 1 with epoch 1, in commits of at most half of buffer.max_commit_bytes, and row -1 last, with clusters, a new stamp and filled_to = the start. Until row -1 is there nobody uses the centres. Rows that writers coded meanwhile keep epoch 0, which marks them as old.
   c. Rounds: host.begin() gives a view; read the next rows in key order, at most 512 and at most half of buffer.max_commit_bytes of entries; host.lock(keys); leave out rows it refuses (somebody changes them now) and rows that have an entry in this view; entries() for the rest; where row -1 exists, add it with the new filled_to; host.commit. On false try again with half the rows, down to 1, at most 100 times, then Conflict.
   d. filled_to never passes the first refused row, since its writer may roll back; come back to it, after 1 ms, doubling to 100 ms, when only such rows are left.
   e. At the end filled_to becomes null.
7. filled_to is a row key: it lies in row -1 of its own domain and nowhere else (contracts C6). Log lines hold counts only.
8. host.check() in every step: cancel, or the index is gone. The caller cleans up.
9. check::verify(reads, def, domain) -> Result<VerifyReport { rows, entries, missing, extra, wrong, old_epoch, clusters, largest }>: walk the user's table and `vectors` side by side and recompute each byte vector; walk `codes` and recompute each code. An old epoch is counted, not wrong. One batch of each in memory.

Tests to write:
- model_vector_index.rs (model): random inserts, updates of vector, key and other columns, deletes, nulls, zero vectors, on up to 5 branches and at old snapshots, with and without a domain column, all three metrics, dims 3 and 768, keys of one int, uuid and two texts. Every 20 steps verify finds nothing missing, extra or wrong.
- it_vector_build.rs, Sim tasks: 6 writers and a build at once, with rows locked for long and rolled back; then verify. A build on 0, 1 and 501 rows, equal vectors, 300 tenants of 1 to 5,000 rows; cancel; a drop in the middle.
- crash_vector_build.rs, suite "vector_build": power cut at any disk call, reopen, run again, up to 5 times. Then verify is clean, and work before filled_to is not done twice (count puts).
- mem_vector_build.rs (memory): 100,000 rows of 1,536 dimensions with 3 MB: heap peak at most 3.5 MB beyond the engine's own.
- unit: each op list of 3; a damaged row of each kind.

Check: `cargo xtask check search --sim vector_build --fuzz vector_rows`

Do not build: search (M18-S6), SQL and locks (M18-S7), splitting clusters (M18-S8), builds through Engine::bulk.

Done when: verify is clean on every seed, a crash costs at most one round of work, and no writer waits for the build.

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

## M18-S10 Many ranges in one parallel read

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M18-S1

### Files

- Change: `crates/engine/src/many.rs`
- Change: `crates/engine/src/pageio.rs`
- Change: `crates/engine/src/iter/source.rs`
- Change: `crates/engine/src/iter/visible.rs`
- Change: `crates/engine/benches/scan_many.rs`
- Add: `crates/engine/tests/prop_scan_many.rs`
- Add: `crates/engine/tests/it_scan_many.rs`
- Add: `crates/engine/tests/mem_scan_many.rs`

### How

1. For all asked ranges together, find out which index pages they need and read those at once.
2. The index pages name the data blocks. Read these in large groups, all blocks of a group at the same time.
3. While one group is being worked on, the next is already on its way.
4. Hand the pages to the scan that exists, so what a snapshot sees is still decided in one place.
5. Count the waits for the disk and prove that 64 ranges need as many as one.

### Why

A search reads 64 small pieces of a table. One after another, each with its own waits, that takes over 10 milliseconds on a fast disk. All at once it takes one or two.

### Impact

Any part of the product can read many short ranges in the time of one. It unblocks M18-S6, and M19 uses it for full-text search. Red tier: it feeds the code that decides which version of a row is visible. Read the comparison with plain scans.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S10 of docs/development-plan/M18-vectors.md.

Read first: docs/development-plan/00-contracts.md A3, A4, B2, B5 to B8; DATABASE_SPEC.md 6.3; crates/engine/src/many.rs (from M18-S1), pageio.rs, cache.rs, levels.rs, index/, iter/source.rs, iter/visible.rs, read.rs, scan.rs, snapshot.rs and branch/node_store.rs (may_hold); docs/decisions/M06-S5.md, M06-S9.md, M07-S5.md and M08-S9.md; crates/engine/tests/prop_scan.rs and it_read_rounds.rs as patterns.

Goal: Read many short key ranges of one table with as few waits for the disk as one range needs. The rows are exactly those that Snapshot::scan returns for each range.

Files:
  - Change crates/engine/src/many.rs, crates/engine/src/pageio.rs, crates/engine/src/iter/source.rs, crates/engine/src/iter/visible.rs, crates/engine/benches/scan_many.rs
  - Add crates/engine/tests/prop_scan_many.rs, crates/engine/tests/it_scan_many.rs, crates/engine/tests/mem_scan_many.rs

Build:
1. The signature is final: Snapshot::scan_many(table, ranges: &[KeyRange], columns: &[ColumnId], window_bytes: u64) -> Result<ManyScan>; next() -> Result<Option<(usize, Batch)>>. Ranges come back in the order given, all batches of one before the next. A range without rows gives nothing. Ranges may touch, overlap or repeat. At most 65,536 ranges, else InvalidArgument. No range means no work.
2. The idea, for the doc comment: this function only fetches pages early. Which rows are visible is decided by VisibleScan, unchanged, one per range. So a mistake here can cost a read, and cannot change a row.
3. pageio.rs: HeldPages, a map from PageId to PageRef with the reservation of its pages. PageIo::with_held(Arc<HeldPages>) -> PageIo looks there first, then in the cache, then on the disk. Pages in it were checked when they were read, by the same code as all others. round() and begin() both use it.
4. Plan. For each range, each Source of the snapshot's branch, and each run and deep level: the segments that overlap, less those whose lowest seq is above the cap and those that may_hold excludes; then through TopIndex the index pages from the low to the high key. Write tables need no pages.
5. Round 1: all different index pages, each once, through PageIo::round with keep = true, at most 256 pages per call. They are few and are wanted again by the next search.
6. From these pages take the blocks that overlap each range. A block that several ranges share is read once and kept until the last of them is done.
7. Windows. Cut the ranges, in order, into groups whose blocks sum to at most window_bytes, at least one range each. Submit the blocks of a group with PageIo::begin, one Pending per segment and keep = false, so codes and postings never push hot pages out of the cache. Start group 1 and group 2 together; when group 1 is used up, drop its pages, take group 2, start group 3. So computing and reading overlap. Never more than two groups are in memory.
8. A range whose own blocks are larger than window_bytes runs as an ordinary scan with its read-ahead.
9. Memory: held pages are on BudgetLine::Query. On OverBudget halve the window and try again; when not even one block fits beside the running range, go on with ordinary scans, one after another. Slow, never an error that a plain scan would not give.
10. source.rs, visible.rs: LevelSource and VisibleScan take the PageIo they are given, and with held pages start no read-ahead of their own. Change nothing about seqs, deletes, relabelling or filters. If more than this is needed, stop and say what.
11. The snapshot's view is held until ManyScan is dropped, so compaction may replace files meanwhile. Dropping it early waits for nothing and leaks nothing.
12. Domains: a range inside a destroyed domain is KeyDestroyed, as for scan. Pages are held as stored and opened by LevelSource.
13. An error of any page ends the scan with that error, with file and offset, and next() returns the same error again.
14. Metrics: scan_many_rounds_count (histogram; a round counts when a page came from the disk), scan_many_ranges_total. Give the time of each round to the LatencyProbe.
15. benches/scan_many.rs, group scan_many: 64 ranges of 250 rows of 215 bytes out of 1 million, block target 32 KB, on the real disk, cold and warm, beside the same ranges through scan.

Tests to write:
- prop_scan_many.rs (property), on the simulator: the tables, runs, bulk runs and levels of prop_scan.rs, on MAIN and on branches up to 5 deep, with 0 to 200 random ranges, open ones and crossed ones included, any window from 1 byte to 16 MB, at any seq: for each range the same batches of rows as Snapshot::scan.
- prop_scan_many.rs: the same while a new view without the old segments is installed between two calls of next().
- it_scan_many.rs, with a disk that counts calls: 64 ranges in one compacted segment, cold cache, a window that holds them all: 2 rounds. With warm index pages: 1. With a window of a quarter: 1 plus 4, and two groups in flight at once (the disk sees the second submit before the first group is used). A shared block is read once.
- it_scan_many.rs: a flipped bit in one block; a deleted tenant; dropping the scan after the first batch.
- mem_scan_many.rs (memory): 1,000 ranges over 100 MB with a window of 1 MB: heap peak at most 2 MB of pages plus 512 KB. With only 200 KB on the Query line it still finishes.

Check: `cargo xtask check engine`

Hot path: `cargo xtask bench scan_many`, before and after, and `cargo xtask bench scan_rows`, which must not change.

Do not build: parallel work on several threads, reading several tables at once, new bytes on disk, use in search (M18-S6).

Done when: every range equals its plain scan on all seeds, and the counted rounds are exactly those listed.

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

## M18-S6 Search from disk

- **Kind:** Build
- **Category:** Search code
- **Stage:** 3
- **Runs after:** M18-S2, M18-S3, M18-S4, M18-S5, M18-S10

### Files

- Change: `crates/search/src/vector/search.rs`
- Change: `crates/search/src/vector/params.rs`
- Change: `crates/search/benches/vector_search.rs`
- Add: `crates/search/tests/prop_search.rs`
- Add: `crates/search/tests/it_search.rs`
- Add: `crates/search/tests/mem_search.rs`

### How

1. Find the nearest clusters from the centres in memory.
2. Read their codes in one parallel round and keep the rows with the best estimates.
3. Check those against the byte copies. Stop as soon as no other row can be better.
4. Read the last few real rows, apply the filter, and compute exact distances.
5. When too few rows are found, look at four times as much once. After that say so, and the caller searches exactly.

### Why

This is the query that applications send all day. It must stay near one or two megabytes of memory and a handful of waits for the disk, and it must never return a row that the filter or the snapshot hides.

### Impact

The nearest rows come back with exact distances, from any snapshot and branch. It unblocks M18-S9 and later M19 and M20. Amber tier: it only reads, but read how the filter is applied before the best k are chosen.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S6 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A2 to A4, B2, B5, B8, B14, B16, B17 and C6; DATABASE_SPEC.md 2 (T4) and 6.7; crates/search/src/vector/ (all); crates/engine/src/many.rs and snapshot.rs; docs/decisions/M18-S3.md, M18-S4.md, M18-S5.md and M18-S10.md. Paper: "RaBitQ-SSD" (arXiv 2610.02652), for overlapping reads with computing.

Goal: Return the k nearest rows of one snapshot that pass a filter, with exact distances, from codes on disk, in at most vector.search_bytes of memory.

Files:
  - Change crates/search/src/vector/search.rs, crates/search/src/vector/params.rs, crates/search/benches/vector_search.rs
  - Add crates/search/tests/prop_search.rs, crates/search/tests/it_search.rs, crates/search/tests/mem_search.rs

search() with the signature of B16 returns the hits of search_outcome(). Keep search::exact from M18-S1: tests compare with it.

Build:
1. Arguments: k from 1 to 10,000 and dims as the index, else InvalidArgument. Under cosine a zero query returns no hits and complete = false. An index with a domain column needs index.domain, else InvalidArgument.
2. One reservation on BudgetLine::Query, at most vector.search_bytes, for everything below. If less is to be had, because other searches run, use smaller windows and groups, down to 512 KB; under that OverBudget. Call cancel before each round of reads.
3. Prepare the query as docs/vectors.md says for rows: length 1 for cosine, pad, rotate. Take Centres from the cache and nearest(probes).
4. Codes: scan_many over the range of each chosen cluster, nearest first, columns epoch, code, dist, ip, cr and the key, window a third of the budget. One QueryCode per cluster, estimate() per batch.
5. Keep the `rerank` rows with the smallest scores in a heap, with their keys in an arena that is packed again when half of it is dead. Note whether the heap ever dropped a row. A row whose epoch is not its centre's goes, without an estimate, to an extra list that is always checked; from 1,024 such rows on, work off the list at once. Report such rows, and clusters with over twice the wanted rows, to Notes.
6. Byte vectors: sort the kept rows by score - limit, rising. In groups of 128 read `vectors` with get_many and compute the distance d to the byte vector. A row that is missing or names another cluster is Corrupt { what: "vector index" }: both tables are read at one snapshot. The true distance lies in d - err to d + err for L2 and cosine lengths, and within |q| * err for inner product; widen both by 2e-6 * (|q| + |x|) for rounding, then turn them into the metric's own distance (cosine: d^2 / 2). Keep the k-th smallest upper end U. Stop when the next row's score - limit lies above U. Extra rows are never skipped.
7. Real rows: sort by lower end, rising. In groups of k + k / 2 (at least 16), then doubling up to 64, get_many on the user's table for the indexed column and filter.columns(). Call filter.keep first, then compute Metric::distance on the original f32 values, after the index's cast. Keep the best k by (distance, encoded key). Stop when the next lower end is above the k-th exact distance or above max_distance. So a filtered row never takes the place of one that passes, and a filter runs on few rows.
8. A row that the filter refuses influences nothing that is returned but the counts in stats.
9. complete is true when k hits were found; when max_distance ended the search; or when every cluster was probed and no candidate was dropped. Otherwise try once more from the start with 4 times the probes and 4 times rerank. If hits are still missing return them with complete = false: the caller then searches exactly (M18-S7).
10. SearchStats: clusters, codes, extra, reranked, rows read, filtered, attempts, disk rounds. Histograms vector_search_micros and vector_search_rounds_count.
11. ties: equal distances sort by key, so a result repeats exactly.
12. benches/vector_search.rs, group vector_search: 100,000 clustered rows of 768 dimensions after compact_all, 64 MB of memory, cold and warm: k of 10 and 100, with and without a filter that keeps 10%. Print rounds, bytes read and recall against exact beside the time.

Tests to write:
- prop_search.rs (property), on the simulator: with probes = all clusters and rerank = all rows the hits equal exact, distances bit for bit, for all metrics, on random rows, updates, deletes, branches, old snapshots, tenants, filters that keep 0 to 100%, and k above the number of rows.
- prop_search.rs: with default settings every hit is a visible row that passes the filter, has its exact distance, and appears once; hits are in order; with complete = true and no max_distance there are k hits, or as many as exact finds.
- it_search.rs: a filter that keeps one row in 10,000 gives complete = false or the row; max_distance with no row inside; huge vectors; equal vectors; rows with an old epoch are found; a cluster of 20,000 rows; an index without centres; one damaged code row, one missing `vectors` row; cancel within 50 ms; a destroyed tenant is KeyDestroyed.
- it_search.rs: rounds counted on a fresh engine over one compacted segment, no filter: codes 2 (3 when windows need it), the byte vectors at most 2 per group, real rows at most 2 per group.
- it_search.rs: recall at 10 over 20,000 clustered rows and 200 queries is at least 0.95 with the default settings. If it is lower, report which step loses the rows. It guards against mistakes and says nothing about T4.
- mem_search.rs (memory): 8 searches at once with 3 MB each stay inside their reservations plus 512 KB in all.

Check: `cargo xtask check search`

Hot path: `cargo xtask bench vector_search`. Save the first numbers with --save before.

Do not build: SQL (M18-S7), several threads for one query, hybrid ranking (M19), a cache of results. T4 is judged at Gate 4.

Done when: a full probe equals exact search on every seed, and no search returns a row that the snapshot, the domain or the filter hides.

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

## M18-S7 SQL: CREATE INDEX, ORDER BY distance LIMIT k

- **Kind:** Build
- **Category:** SQL
- **Stage:** 3
- **Runs after:** M18-S2, M18-S3, M18-S4, M18-S5

### Files

- Change: `crates/sql/src/index/vector.rs`
- Change: `crates/sql/src/index/maintain.rs`
- Change: `crates/sql/src/index/build.rs`
- Change: `crates/sql/src/bind/index.rs`
- Change: `crates/sql/src/opt/vector_rule.rs`
- Change: `crates/sql/src/opt/choose.rs`
- Change: `crates/sql/src/opt/cost.rs`
- Change: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/plan/physical.rs`
- Change: `crates/sql/src/exec/vectorscan.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/ddl/rewrite.rs`
- Change: `crates/sql/src/txn/writeset.rs`
- Change: `crates/sql/src/txn/view.rs`
- Change: `crates/sql/src/session/settings.rs`
- Change: `crates/sql/src/syscat/class.rs`
- Change: `crates/sql/src/syscat/deparse.rs`
- Add: `crates/sql/tests/it_vector_index.rs`
- Add: `crates/sql/tests/it_vector_plans.rs`
- Add: `crates/sql/tests/it_vector_txn.rs`
- Add: `crates/sql/tests/it_vector_writers.rs`
- Add: `compat/pgdiff/scripts/m18-vector-index.sql`
- Add: `crates/sql/tests/slt/m18-vector-index.slt`

### How

1. Accept pgvector's `CREATE INDEX` for `hnsw` and `ivfflat`, and build our own index with a notice.
2. Maintain it with every insert, update and delete, in the transaction that makes the change.
3. Recognise `ORDER BY embedding <-> $1 LIMIT 10`, compare the costs, and use the index when it is cheaper.
4. Pass every filter of the query, row security included, into the search. When the index finds too few rows, run the exact plan.
5. Show a transaction its own new rows in the result.

### Why

People should be able to move an application from pgvector by changing the connection string. That only works if the same statements run, the plan uses the index by itself, and no row that should be there is missing.

### Impact

Unmodified pgvector applications create indexes and search. It unblocks M18-S9 and M19. Red tier: it changes the write path and decides which rows a query returns. Read `vectorscan.rs` and the rule about locks.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S7 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A2, B5, B7 to B10, B14, B16, B22 and C6; docs/catalog.md; docs/decisions/M11-S7.md, M12-S10.md, M13-S4.md, M18-S1.md and M18-S5.md; crates/search/src/vector/def.rs, host.rs, maintain.rs, build.rs and search.rs; crates/sql/src/index/, opt/, exec/, txn/, bind/index.rs, ddl/rewrite.rs; docs/decisions/M15-S9.md. pgvector's README, for behaviour only.

Goal: pgvector's CREATE INDEX and nearest neighbour queries work unchanged on our index, inside transactions, on branches and under row security.

Files:
  - Change crates/sql/src/index/vector.rs, crates/sql/src/index/maintain.rs, crates/sql/src/index/build.rs, crates/sql/src/bind/index.rs, crates/sql/src/opt/vector_rule.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/cost.rs, crates/sql/src/opt/explain.rs, crates/sql/src/plan/physical.rs, crates/sql/src/exec/vectorscan.rs, crates/sql/src/exec/build.rs
  - Change crates/sql/src/ddl/rewrite.rs, crates/sql/src/txn/writeset.rs, crates/sql/src/txn/view.rs, crates/sql/src/session/settings.rs, crates/sql/src/syscat/class.rs, crates/sql/src/syscat/deparse.rs
  - Add crates/sql/tests/it_vector_index.rs, crates/sql/tests/it_vector_plans.rs, crates/sql/tests/it_vector_txn.rs, crates/sql/tests/it_vector_writers.rs, compat/pgdiff/scripts/m18-vector-index.sql, crates/sql/tests/slt/m18-vector-index.slt

M18-S6 builds search at the same time. Until then search answers exactly. Tests that compare with exact results set vector.probes and vector.rerank above the size of the table, so they hold for both.

Build:
1. bind/index.rs: USING hnsw or ivfflat, classes vector_ and halfvec_ with l2_ops, ip_ops, cosine_ops. ivfflat without a class means L2; hnsw without one is 42704, as in pgvector. The column has a length, or is a cast of one column: (embedding::halfvec(1536)), (embedding::vector(3)); else 22023 "column does not have dimensions". Up to 4,000 dimensions, else 54000. WHERE is allowed. Options m 2 to 100, ef_construction 4 to 1,000, lists 1 to 32,768, else 22023; keep them for pg_get_indexdef. Notice: `index "i" is built as a clustered index; the options of hnsw have no effect on it`. UNIQUE, INCLUDE, several columns, ASC and DESC, l1_ops, bit and sparsevec classes are 0A000. Switch off: NotSupported naming experimental.vectors.
2. index/vector.rs, two IndexHosts. OwnCommits: begin takes a new snapshot; lock asks LockTable for Update on each row of the user's table with OnBusy::Skip, under an owner of its own; commit carries the snapshot, the newest schema versions and the condition RowUnchangedSince on row 81 of the index, so a drop or rewrite stops it. InBlock: the ReadView, no locks, writes into the WriteSet.
3. CREATE INDEX outside a block, by M11's steps: one commit adds it as building; build::run with OwnCommits; one commit makes it valid. Error or cancel removes it. A building vector index left by a crash is not abandoned on its own branch: M18-S8 goes on with it. In a block: hold Whole, use InBlock.
4. maintain.rs hands vector indexes to vector::entries. An UPDATE that leaves key, value and WHERE result as they were writes nothing once the index is valid. The background work may move an entry that the user's row does not know of. So, after the row locks are granted, read `vectors` on a new snapshot with this transaction's writes on top, and give these ops that snapshot's seq as base (writeset.rs: put_from and delete_from). Otherwise a transaction would fail with 40001 though no user touched its row.
5. rewrite.rs: copy the centre rows to the new storage first, then entries. TRUNCATE starts empty.
6. vector_rule.rs, called from choose.rs: a Limit over a Sort with one ascending key `column <op> value`, over a Scan with nothing but projections and filters between; Barrier over Filter over Scan (M15) counts as the Scan. value holds no column of the table; the operator, cast and class agree; the index is valid and its WHERE is implied; with a domain column the filter fixes it. No LIMIT, k over 10,000, DESC, joins or any plan node you do not know: no index. A filter `distance < constant`, or 1 - cosine above one, also becomes max_distance.
7. cost.rs: codes of `probes` clusters, `rerank` byte rows, and k / selectivity real rows, times 5 when that is over rerank; against the exact plan, which wins for small tables and rare values. enable_indexscan and enable_seqscan work as for other indexes.
8. exec/vectorscan.rs, VectorScan { index, value, k, filter, exact }. All filter terms go into one RowFilter: a policy's first, then those inside its Barrier, then those above it, each only for rows still alive. exact is the plan as it was. When the outcome is not complete, or value is null, a zero vector under cosine or of NaN, run exact and return only its rows.
9. Own writes: rows this transaction changed are left out through the filter, then its visible new rows are measured and merged. SERIALIZABLE: record the whole range of the user's table as read.
10. EXPLAIN: "Index Scan using i on t", "Order By: (embedding <-> '[1,2,3]'::vector)"; ANALYZE adds clusters, codes, rows checked, and whether exact ran; under a policy's Barrier it adds none of them, because they count hidden rows.
11. Settings: vector.probes, vector.rerank. pgvector's names are accepted with its ranges: ivfflat.probes (-1 or 1 to 32,768) and hnsw.ef_search (1 to 1,000) raise probes and rerank, never lower them; the others of README 1.0 have no effect (M18-S9 documents it). Also maintenance_work_mem (caps vector.build_bytes), max_parallel_maintenance_workers and max_parallel_workers (no effect).
12. pg_am, pg_opclass, pg_index and pg_get_indexdef show method, class and options as written.

Tests to write:
- it_vector_index.rs: every code above; each class; an index on an empty table filled later; partial, cast, tenant and hidden-key tables; ALTER TYPE, TRUNCATE, DROP; verify after each.
- it_vector_plans.rs: 40 queries that must, or must not, use the index; results equal the exact plan with enable_indexscan off.
- it_vector_txn.rs: own inserts, updates and deletes, savepoints, rollback, a branch, an old snapshot, SERIALIZABLE; a role with a policy never sees another's row, with rows of others nearer.
- it_vector_writers.rs (Sim tasks): 6 writers at each level beside an OwnCommits host that moves entries: no 40001 that the same run without it lacks; verify clean.
- m18-vector-index.sql: 60 statements, exact answers only; record the .slt from PostgreSQL with pgvector. If none is at hand, stop and ask.

Check: `cargo xtask check sql --sim index,txn`

Hot path: `cargo xtask bench sql_point`: no change without vectors.

Do not build: the background task (M18-S8), starting it (M18-S9), index use below a join.

Done when: no query without a distance limit in WHERE returns fewer rows than the exact plan, and no writer fails because of the index.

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

## M18-S8 Splits, merges and drift

- **Kind:** Build
- **Category:** Search code
- **Stage:** 3
- **Runs after:** M18-S3, M18-S4, M18-S5

### Files

- Change: `crates/search/src/vector/maintain_background.rs`
- Add: `crates/search/tests/model_vector_splits.rs`
- Add: `crates/search/tests/crash_vector_split.rs`
- Add: `crates/search/tests/it_vector_drift.rs`

### How

1. Watch for clusters that grew too large, became too small, or hold rows coded against an old centre.
2. Split a large cluster into several, and move its rows in small commits. Rows are searchable at every moment.
3. After a split, look at the neighbours: some of their rows may now be nearer to a new centre.
4. Empty a small cluster into its neighbours, and use its number again later.
5. Continue an index build that a crash interrupted.

### Why

Most applications create the index on an empty table and fill it afterwards. Without this, a million rows would sit in one cluster. And as new topics arrive, old centres fit worse and results would get worse, slowly and silently.

### Impact

An index stays as good as a fresh one, whatever happens to the table. It unblocks M18-S9. Red tier: it moves and deletes index entries in the background. Read the crash suite and the rule about branches.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S8 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A3, A4, B2, B5, B7, B8, B16 and C6; crates/search/src/vector/ (host.rs, notes.rs, centres.rs, kmeans.rs, codes.rs, maintain.rs, build.rs, check.rs); docs/decisions/M11-S2.md (the rule for background commits on a parent branch), M18-S3.md and M18-S5.md. Papers: Xu et al., "SPFresh: Incremental In-Place Update for Billion-Scale Vector Search" (2023); Chen et al., "SPANN" (2021). Ideas only.

Goal: Keep clusters near vector.rows_per_cluster while rows change, in small commits that a crash can interrupt anywhere, without disturbing readers or writers.

Files:
  - Change crates/search/src/vector/maintain_background.rs
  - Add crates/search/tests/model_vector_splits.rs, crates/search/tests/crash_vector_split.rs, crates/search/tests/it_vector_drift.rs

Build:
1. trait Hosts: Send + Sync { indexes(branch) -> Vec<Arc<VectorDef>>, host(branch, index) -> Box<dyn IndexHost>, may_commit(branch) -> bool, built(branch, index) }. M18-S9 implements it; your tests use the host of tests/support. VectorTask::new(hosts, notes, centres, settings, env) is one env Task for the database. A step is one round of reads, one split(), or one commit.
2. Work comes from Notes: writers report sizes, searches report large clusters and rows with an old epoch. After open and every vector.sweep_minutes a sweep counts the rows of every cluster by a scan over `codes` for epoch only, one cluster per step. So a restart loses nothing.
3. target = max(rows_per_cluster, rows / max_clusters), as in kmeans::train. Read the real size at the host's view before acting. Large: over 2 * target. Small: under target / 8, and at least two open clusters exist.
4. Split of cluster c with n rows (without row -1: the implicit cluster 0, whose row is then written too): k = n / target rounded up, at most 16. The stream for kmeans::split: row keys from `codes`, byte vectors from `vectors`, 256 at a time. Then commits through the host:
   a. New centres take numbers of closed clusters that hold no row in this view, with epoch + 1, else new numbers from `clusters`, with epoch 1. They take c's parent number, or a new one when that group has 32 open centres. c becomes closed. Row -1 gets a new stamp, history and count. If they fit in half of buffer.max_commit_bytes, the moves of b are in the same commit.
   b. Rows of c in rounds of at most 512: lock, assign over all open centres, encode against the new centre, Delete the old code row, Put the new one, Put `vectors` with the new cluster and unchanged bytes. Rows that cannot be locked wait for a later round.
   Why no row is ever lost (write it on the module): a closed cluster keeps its centre and is searched when near. Transactions that chose it before may still add rows; the next sweep moves them. Its number is used again only with a higher epoch, and a row with another epoch is always checked exactly.
5. One centre comes back when the vectors are equal: open a second cluster with the same centre and move every second row.
6. Neighbours. For the 8 open clusters nearest to c: take each new centre as a query, estimate its distance to their rows from the codes alone, and fetch only rows whose estimate is below their own dist. Move those that are really nearer.
7. Small cluster: close it, then b. A row that fits no other cluster better than twice its present distance still moves.
8. Old epoch, or epoch -1 with finite values: assign and encode again.
9. Never pass max_clusters: target grows by the formula of 3.
10. Manners. After each step rest as long as the step took; no rest while a cluster is over 32 * target. Hold at most vector.build_bytes, from BudgetLine::Query; on OverBudget wait 10 seconds. On a conflict try again on a new view, at most 5 times, then leave it to the next sweep. After an error leave that index alone for 10 minutes and log it once.
11. A commit moves the branch, and a fast-forward from a child would then be a Conflict (B7). Ask may_commit(branch) before every commit; false means wait.
12. A building index of this branch: Build::step through its host, then built(). It is not split before that.
13. KeyDestroyed, or an index that is gone: drop its notes. vector.background = false: the task sleeps, and search stays right, only slower.
14. Metrics: vector_splits_total, vector_merges_total, vector_moved_rows_total, vector_largest_cluster_rows (gauge).

Tests to write:
- model_vector_splits.rs (model): random inserts from shifting clusters, updates and deletes on 3 branches, task steps in between, all metrics, with and without a domain. After every 50 steps check::verify is clean; every row is found in the clusters that nearest(all) returns; an old snapshot gives the same rows as before the split. When quiet, no open cluster is over 2 * target and at most one is small per index, and the task stops working by itself.
- model_vector_splits.rs: writers hold a centre set from before a split and commit after it, also after the number was used again: their rows are found, then moved.
- crash_vector_split.rs, suite "vector_split": writers and the task, power cut at any disk call, reopen, up to 5 times: verify is clean, no row is missing from its clusters, and work ends.
- it_vector_drift.rs: start with an empty index and insert 50,000 clustered rows; then replace 30% of them with rows around other centres. After each phase measure the share of the true ten nearest that lie in the 8 nearest clusters, over 200 queries: at most 0.05 below an index built fresh on the same rows. Print both.
- it_vector_drift.rs: 5,000 equal vectors; delete all rows; 200 small tenants cause no work; may_commit false causes no commit; a build resumed after a crash.

Check: `cargo xtask check search --sim vector_split`

Do not build: starting the task (M18-S9), locks (M18-S7), moving centres without a split, copies of a row in several clusters.

Done when: no seed loses a row or never ends, and a filled index is as good as a built one within the limit above.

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

## M18-S9 Recall harness and tuning

- **Kind:** Build
- **Category:** Wiring and benchmark
- **Stage:** 4
- **Runs after:** M18-S6, M18-S7, M18-S8

### Files

- Change: `Cargo.lock`
- Change: `.github/workflows/nightly.yml`
- Change: `lab/long-run/run.sh`
- Change: `docs/vectors.md`
- Change: `crates/base/src/settings/vector.rs`
- Change: `crates/bench/Cargo.toml`
- Change: `crates/bench/src/lib.rs`
- Change: `crates/bench/src/runs.rs`
- Add: `crates/bench/src/vector/mod.rs`
- Add: `crates/bench/src/vector/truth.rs`
- Add: `crates/bench/src/vector/recall.rs`
- Add: `crates/bench/src/vector/sweep.rs`
- Add: `crates/bench/tests/it_vector_recall.rs`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/index/vector.rs`
- Change: `crates/sql/src/sysviews/mod.rs`
- Add: `crates/sql/src/sysviews/vectors.rs`
- Change: `crates/sql/src/expr/func/vecfn.rs`
- Change: `crates/sql/src/checker.rs`
- Change: `crates/sql/src/salvage.rs`
- Change: `crates/sql/src/domain/runs.rs`
- Add: `crates/sql/tests/it_vector_milestone.rs`
- Add: `crates/sql/tests/crash_vector_sql.rs`
- Add: `crates/sql/tests/mem_vector.rs`
- Add: `compat/pgvector/README.md`
- Add: `compat/pgvector/run.sh`
- Add: `compat/pgvector/requirements.txt`
- Add: `compat/pgvector/check.py`
- Add: `compat/pgvector/package.json`
- Add: `compat/pgvector/package-lock.json`
- Add: `compat/pgvector/check.mjs`
- Add: `compat/pgvector/gaps.toml`

### How

1. Start the background work with the database, and add a view and a check function so a person can look at an index.
2. Compute the true nearest neighbours of real embeddings by looking at every row, and measure how many of them the index finds.
3. Try many settings over the whole dataset on your own computer, print what each costs and gives, and propose defaults. You see the table and decide. No server is rented for it; window 4 repeats the sweep before Gate 4.
4. Measure again on branches and after a third of the rows changed.
5. Run pgvector's own client libraries against the server.

### Why

Recall is the one property of a vector index that fails without an error. It needs a number, on real data, that anyone can measure again. Random vectors have no structure, so a number from them would mean nothing.

### Impact

The parts work together, and the settings can be chosen from measurements. M20 judges T4 with this harness. Amber tier: read how recall is counted in `truth.rs`, because Gate 4 rests on it.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M18-S9 of docs/development-plan/M18-vectors.md.

Read first: docs/vectors.md; docs/development-plan/00-contracts.md A5, A8, A9, B7, B12, B16, B22 and C6; DATABASE_SPEC.md 2 (T4), 4, 6.7 and 11; the M18 files in docs/decisions/; crates/bench/src/runs.rs, record.rs, source.rs, manifest.rs, latency.rs and gate2/ours.rs; lab/datasets/dbpedia-openai-1m.toml; crates/sql/src/database.rs, index/vector.rs, sysviews/, checker.rs; compat/lib.sh and compat/sqlalchemy/run.sh as patterns.

Goal: Connect the background work, measure recall and cost on real embeddings, and prove that pgvector's clients work. This slice measures. It does not claim T4.

Files:
  - Change Cargo.lock, .github/workflows/nightly.yml, lab/long-run/run.sh, docs/vectors.md, crates/base/src/settings/vector.rs, crates/bench/Cargo.toml, crates/bench/src/lib.rs, crates/bench/src/runs.rs, crates/sql/Cargo.toml, crates/sql/src/database.rs, crates/sql/src/index/vector.rs, crates/sql/src/sysviews/mod.rs, crates/sql/src/expr/func/vecfn.rs, crates/sql/src/checker.rs, crates/sql/src/salvage.rs, crates/sql/src/domain/runs.rs
  - Add crates/bench/src/vector/mod.rs, crates/bench/src/vector/truth.rs, crates/bench/src/vector/recall.rs, crates/bench/src/vector/sweep.rs, crates/bench/tests/it_vector_recall.rs, crates/sql/src/sysviews/vectors.rs, crates/sql/tests/it_vector_milestone.rs, crates/sql/tests/crash_vector_sql.rs, crates/sql/tests/mem_vector.rs
  - Add compat/pgvector/README.md, compat/pgvector/run.sh, compat/pgvector/requirements.txt, compat/pgvector/check.py, compat/pgvector/package.json, compat/pgvector/package-lock.json, compat/pgvector/check.mjs, compat/pgvector/gaps.toml

Build:
1. database.rs starts VectorTask when experimental.vectors is on, and close stops it before the engine. index/vector.rs implements Hosts: indexes from the catalog of each branch that Notes names, all branches once after open; may_commit is true unless the branch has live children and no user commit came after the latest fork, the rule of M11-S2; built() makes the index valid in one commit.
2. sysviews/vectors.rs, sys.vector_indexes: index, table, branch, metric, dimensions, state, clusters, rows, largest_cluster, rows_to_move; a role sees indexes of tables it may SELECT, and no counts where row security hides rows from it. Function vector_index_check(regclass), owner only: one row with the report of check::verify. checker.rs (M16) decodes tables 80 and 81 and calls verify for vector indexes in place of entry_of. salvage.rs copies such an index as building, without rows, so the background fills it. domain/runs.rs leaves out all three storages of an index.
3. truth.rs. Input: a Dataset that is_real(), else InvalidArgument "recall needs real embeddings". Queries: 1,000 rows chosen by the seed. Every row stays in the table; the query's own row is asked for as one extra result and taken out of both lists. True neighbours: search::exact's arithmetic over all rows, several threads, kept under lab/work/ with the dataset's checksum, seed, metric and k in the name. A hit counts when its distance is at most the true k-th distance, so equal distances are not misses. Report mean recall and that of the worst 1% of queries.
4. recall.rs, run `vector-recall`: load the dataset into a table with an id and a vector(1536), CREATE INDEX, wait for background_idle; then recall at 10 and at 100, latency from open_loop at 50 queries a second, bytes and rounds per query, build time, index and table bytes. Then: a branch with 1% changed rows, searched on both sides; a filter that keeps 10%; and a second table of the first 70% of the rows, in which 30% are deleted and the rows held back are inserted, once the background work is quiet. For each the recall against truth computed for that state.
5. sweep.rs, run `vector-sweep`: probes 8 to 256 and rerank 100 to 1,600, doubling, on one built index; with --rebuild also rows_per_cluster 125, 250 and 500. A table: recall, p50, p99, bytes, rounds. Mark the cheapest row that reaches 95% recall at 10. --scale takes a part of the dataset for a laptop; its rows say "part of the data" and are no basis for a default.
6. Records as contracts A8, metric names from vector_, recall in the unit "share". Real data needs the feature `rivals`.
7. Defaults. When 1 to 6 pass, run vector-sweep over the whole dataset in the Linux VM. Propose the row with the lowest p99 among those with recall of at least 0.97, which leaves room above 95%. Show the person running you the whole table and wait. Set vector.probes and vector.rerank to what they agree to, else change nothing. M18-S9.md names the record, the proposal and the answer. docs/vectors.md gets the sections "Settings and what they cost", with the sweep's table and its machine, and "Differences from pgvector": one index for both names, options and settings without effect, rows with null or zero vectors are returned when the limit is not reached, 4,000 dimensions, no L1, bit or sparse index, exact search below a join. Never write a number that was not measured.
8. compat/pgvector: pgvector's Python and Node packages (both MIT) pinned with hashes, with psycopg, asyncpg, SQLAlchemy, Django and node-postgres. check.py and check.mjs follow the packages' own examples, unchanged where possible: CREATE EXTENSION, register, both column types, both indexes, each operator, a filter, averages, a migration up and down. Run first against PostgreSQL with pgvector, then against us; ordered results of small exact cases are equal. gaps.toml by the rules of contracts B12.
9. nightly.yml: install postgresql-18-pgvector beside PostgreSQL, and run compat/pgvector/run.sh. Every seventh long run also runs vector-recall.

Tests to write:
- it_vector_milestone.rs: a table filled through SQL after CREATE INDEX: the background makes clusters, vector_index_check is clean, results on a branch and on main differ only by the branch's changes; a restart in the middle of CREATE INDEX ends with a valid index; the switch off refuses to open.
- crash_vector_sql.rs, suite "vector_sql": transactions with vectors, CREATE and DROP INDEX, branches, fast-forward, background work, power cuts: committed rows are found by a search with all probes, and verify is clean.
- mem_vector.rs (memory, in the mem64 list): 50,000 rows of 1,536 dimensions, memory.total_bytes 64 MB: insert, build, 4 sessions that search while one writes. The process lives under the kernel's limit. Print the peak.
- it_vector_recall.rs: truth against hand-made neighbours, ties, the query's own row; made-up data is refused.

Check: `cargo xtask check search sql bench --sim vector_sql,vector_build,vector_split`, then `cargo xtask mem64 mem_vector`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgvector/run.sh`

Do not build: the T4 run and its judge (M20), a comparison of speed with pgvector (M20). If a test shows a fault in an earlier slice's file, add the failing case, then stop and name the file.

Done when: the check passes, recall is only ever computed on real data, and all five clients pass.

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

After every slice has merged, the owner does these by hand, from the repository root. Start a server as in M12-S9, with `vectors = true` added below `[experimental]` in `~/try/data/config.toml`, and sign in with psql.

- **All tests:** `cargo xtask check base kernels engine search sql --sim vector_build,vector_split,vector_sql --fuzz vector_text,vector_binary,vector_rows`. The last line is `CHECK PASSED`. Then leave `cargo xtask sim vector_split --seeds 10000` and `cargo xtask sim vector_sql --seeds 10000` running. No failure.
- **pgvector's own first example, unchanged:** `CREATE EXTENSION vector;`, `CREATE TABLE items (id bigserial PRIMARY KEY, embedding vector(3));`, `INSERT INTO items (embedding) VALUES ('[1,2,3]'), ('[4,5,6]');`, `CREATE INDEX ON items USING hnsw (embedding vector_l2_ops);`, `SELECT * FROM items ORDER BY embedding <-> '[3,1,2]' LIMIT 5;`. Each works, the index prints a notice, and the rows come back as 1, then 2. Then run an application of your own that uses pgvector, or a public sample such as those in the `pgvector-python` repository, with only the connection string changed.
- **Ten queries against exact search:** take a table of real embeddings with at least 50,000 rows and an index. For ten different query vectors run the search, then `BEGIN; SET LOCAL enable_indexscan = off;`, the same search, `COMMIT;`. Count how many of the ten ids agree each time. Nearly all should, and every distance that appears in both lists is the same number. `EXPLAIN` shows `Index Scan` for the first form and none for the second.
- **Nothing is missing:** on the same table add `WHERE id < 20` to a query with `LIMIT 10`. You get ten rows, and `LIMIT 30` gives the 19 that exist. `UPDATE` one row to the query's own vector, and it comes first at once, also before `COMMIT` in the same session, and not yet in a second window.
- **A branch:** make a branch, connect to it, delete the nearest row and search again: it is gone there and still first on `main`.
- **Look inside:** create an index on an empty table, load 20,000 rows, wait a minute, and run `SELECT * FROM sys.vector_indexes;`. There are about 80 clusters, and `largest_cluster` is at most about 500. `SELECT * FROM vector_index_check('<index>');` shows no missing, extra or wrong entry.
- **Kill it halfway:** start `CREATE INDEX` on the large table and `pkill -9 offshootdb` while it runs. Start the server again. `sys.vector_indexes` shows the index as building, later as valid, without a second `CREATE INDEX`, and the check function finds nothing wrong.
- **Switch it off:** remove `vectors = true` and start the server on the same folder. It must refuse and name `experimental.vectors`.
- **Recall on the whole million:** M18-S9 shows you the table of `vector-sweep` before it sets a default. After the merge run `cargo xtask lab vector-recall` in the Linux VM on your own computer. Recall, bytes and rounds do not depend on the machine; the times do. Read which settings reach 95% recall at 10 on the full million, what they cost, and whether branches and changed rows stay close. This is not T4: Gate 4 measures that inside 64 MB, and window 4 repeats the sweep on a server first.
- **Break it on purpose:** on a scratch branch, leave out the `Delete` of the old code row in `crates/search/src/vector/maintain.rs` and run `cargo xtask check search`. `model_vector_index` must fail. Put it back, let `search.rs` treat rows with an old epoch like all others, and run it again: the tests of M18-S6 or M18-S8 must fail. If either is not caught, stop: the tests are too weak for Gate 4. Throw the branch away.
