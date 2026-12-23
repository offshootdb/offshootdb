# OffshootDB: build specification for Claude Code

This file is the source of truth for the project. Read all of it before writing code.

**Current milestone: 1 (block format and compression benchmark).** Work only on the current milestone. When its gate is reached, whether passed or failed, stop, report the measurements, and wait for approval.

---

## 1. Goal

A PostgreSQL-compatible database, written from scratch in Rust, that:

- runs well in 64 MB of RAM and gets faster when given more
- takes much less disk space than PostgreSQL or SQLite for the same data
- creates branches instantly, and keeps them as fast to query as the original
- stores and searches vectors natively
- uses a GPU for large queries when one is present, and never needs one

It must work as an ordinary database for ordinary applications. AI and agent workloads are what it is designed to be best at.

### Not goals

- Being faster than every database at everything. Section 3 says where it should win and where it should not.
- Running LLMs, generating embeddings, or storing prompts inside the engine. Those belong in a layer above it.
- Multi-node clustering. Nothing in this file requires it.

---

## 2. Hard targets

These are design estimates, not measured results. The work exists to find out whether they hold. Never report one as achieved without a reproducible benchmark.

| ID | Target | Test conditions |
|---|---|---|
| T1 | Everything below runs in 64 MB | Linux cgroup with `memory.max=64M`, swap off, direct I/O |
| T2 | p99 point read under 1 ms | Local NVMe, uniform random keys, dataset of at least 100 GB, no warm cache |
| T3 | 10,000 live branches | All open at once, each with its own writes; creating one copies no table data |
| T4 | Vector search over 1 million vectors, 95% recall@10, p99 under 20 ms | 1,536 dimensions, real embeddings, recall measured against exact search |
| T5 | Smaller on disk than RocksDB with zstd | Same data, after both have fully compacted |
| T6 | No acknowledged commit is ever lost | Random crash points, torn writes, failed fsync |

Test T2, T3 and T4 separately first, then in one combined run.

---

## 3. Expected position against other databases

| Workload | Compare with | Target |
|---|---|---|
| Data much larger than RAM | RocksDB, SQLite | Win |
| Size on disk | PostgreSQL, SQLite | Win clearly |
| Many branches or idle databases | Neon, Dolt | Win clearly |
| Everyday transactions | PostgreSQL | Match or beat |
| Large analytical scans, CPU only | DuckDB, ClickHouse | Within 2-3x |
| Everything cached in RAM | Redis, LMDB | Lose, but stay close |

---

## 4. Rules that must always hold

1. **Unused features cost nothing.** A database with no vectors, no extra branches, no encryption and no GPU pays no meaningful RAM, disk or speed for them.
2. **Memory is a dial.** 64 MB is the minimum it runs well in. Extra memory becomes cache. Every large allocation comes from one central budget.
3. **The GPU is optional.** Every query has a CPU path that returns the same result.
4. **No silent data loss.** Lossy compression, such as vector quantization, is used only for indexes, or where the user declared a lossy type.
5. **Correctness beats speed.** An optimization that weakens durability or isolation is rejected.
6. **Every on-disk structure is versioned and checksummed.**
7. **No plaintext leaks when encryption is on.** This includes index keys, min/max statistics, compression dictionaries, the log and spill files.

---

## 5. Feature matrix

| Area | Feature | Approach | Milestone | Done when |
|---|---|---|---|---|
| Storage | Compressed blocks | Columns inside row groups, lightweight encodings | 1 | Milestone 1 gate |
| Storage | Crash-safe writes | Write-ahead log with group commit | 2 | T6 |
| Storage | Low-RAM reads | Two-level index, filters kept on disk | 2 | T2 inside T1 |
| Storage | Compaction | Leveled, rate-limited, within the memory budget | 2 | T2 holds while compaction runs |
| Storage | Snapshots (MVCC) | Sequence number on every row version | 2 | Isolation tests pass |
| Agents | Instant branches | Shared immutable segments | 2 | T3 |
| Agents | Keep or discard a branch | Drop, fast-forward; later row-level diff and merge | 2, 3 | Merge conflicts are reported, never guessed |
| Agents | Safe retries | Idempotency key per commit, conditional writes | 2 | Replaying a commit has no second effect |
| Agents | Audit trail | Optional actor ID and run ID per commit | 2 | Can list every change made by one run |
| Privacy | Per-tenant deletion | One key per encryption domain; destroy the key to delete | 2 | Data unreadable in segments, log and backups |
| SQL | PostgreSQL dialect | Parser, types, catalog, planner, executor | 3 | sqllogictest suite passes |
| SQL | Transactions | Read committed, snapshot, then serializable | 3 | Isolation tests pass at each level |
| SQL | Joins, indexes, constraints | Hash, merge and index joins, all able to spill to disk | 3 | Large joins finish inside T1 |
| SQL | PostgreSQL wire protocol | Server mode around the embedded library | 3 | psql, psycopg, node-postgres and JDBC connect |
| SQL | ORM support | `pg_catalog` and `information_schema` | 3 | SQLAlchemy, Django and Prisma run migrations |
| SQL | Backups | Consistent online backup, point-in-time restore | 3 | Restore verified by an automated test |
| Privacy | Row-level security | Enforced in the planner, not the client | 3 | Cannot be bypassed through views or indexes |
| AI | Vector columns and search | Clustered index with 1-bit codes, on disk | 4 | T4 |
| AI | Hybrid search | Vector, full-text and SQL filters in one query | 4 | Results respect the snapshot, branch and row security |
| Search | Full-text search | Inverted index stored as ordinary segments | 4 | Ranked search with SQL filters |
| GPU | Accelerated analytics | Scan, filter, aggregate and join kernels | 5 | At least 5x over our own CPU path on large scans |
| GPU | Per-step CPU/GPU choice | Planner cost model that includes transfer time | 5 | GPU mode is never meaningfully slower than CPU mode |
| Sync | Change feed | Subscribe to the log from a sequence number | 6 | No gaps or duplicates after a restart |
| Sync | Self-updating views | Incremental maintenance driven by the log | 6 | View equals a full recompute at the same sequence number |
| Scale | Object storage tier | Cold segments on S3-compatible storage | 6 | Cold data readable, hot path unchanged |
| Graph | Graph queries | Recursive queries first, then SQL/PGQ syntax | 6 | Multi-hop queries inside T1 |
| AI | Natural language queries | Semantic layer **above** the engine, read-only by default | 6 | Every generated query is validated before it runs |

---

## 6. Architecture

### 6.1 Memory budget at the 64 MB minimum

| Use | RAM |
|---|---|
| Shared write buffer | 16 MB |
| Branch metadata: 10,000 at about 1 KB | 10 MB |
| Vector cluster centres: 4,000 x 1,536 bytes | 6 MB |
| Top-level block index for 1 TB | 3 MB |
| Process overhead: code, stacks, allocator | 8 MB |
| Cache, query memory, connections | 21 MB |

Unused lines return to the cache. Build one budget manager that hands out reservations. A query that cannot reserve memory spills to disk or fails cleanly. It never exceeds the budget.

### 6.2 Write path

1. A commit is appended to the write-ahead log and made durable. Group commits together.
2. Rows enter one write buffer shared by all branches, ordered by branch, key and sequence number.
3. A full buffer is flushed to an immutable sorted segment. Small writes from many branches share one segment.
4. Background compaction merges segments into levels, with a size ratio of about 10.

### 6.3 Point read path

The goal is **two rounds of disk reads** in the usual case:

1. The top-level index in RAM gives, for each level, the address of one 4 KB index page and one 4 KB filter page. Read these for all levels **in parallel**.
2. Read the single data block that may hold the key.

Sizing: 1 TB is about 15.3 million 64 KB blocks. At 24 bytes per entry, a 4 KB index page covers about 170 blocks, giving about 90,000 top-level entries. At 32 bytes each, that is about 3 MB. This relies on shortened separator keys.

Filters use about 10 bits per key and stay on disk. For a billion keys they take 1.25 GB, so they must never be fully loaded.

### 6.4 Branches

- A branch is a pointer to an immutable list of segments, plus the sequence number where it forked.
- Each list entry holds a segment ID, a branch ID and the highest visible sequence number. The list is flat, so reads never walk a chain of parent branches on disk.
- Lists use a persistent tree, so branches share the parts that have not changed.
- A new branch can still see its parent's unflushed rows up to the fork point. Limit how many ancestors a buffer lookup may check, and flush when the limit is reached.
- Fork points count as live snapshots. Compaction must not drop versions a branch can still see.
- Segments are deleted only when no branch, snapshot or backup can reach them.

### 6.5 Block format

- Target 64 KB on disk per block, with rows stored column by column inside.
- Encode values in batches of 1,024, so CPU SIMD and GPUs can decode them in parallel.
- Every column batch must be decodable on its own, so a point read does not decode the whole block.

Header fields required from version 1:

| Field | Purpose |
|---|---|
| Magic bytes (neutral, not based on the product name) and format version | Identification, upgrades |
| Checksum (CRC32C, over the stored bytes) | Detect corruption without needing the key |
| Row count, column count, column offsets | Partial decoding |
| Encoding ID per column | New encodings later |
| Lowest and highest sequence number | MVCC and views |
| Encryption domain and key ID (0 means none) | Deletion by key |
| Min/max per column | Skipping blocks |
| Reserved space | Changes we have not foreseen |

Encodings:

| Data | Hot blocks | Cold blocks |
|---|---|---|
| Integers, dates | Bit-packing, delta, frame of reference, run-length | Same |
| Floats | ALP | Same |
| Short or repeated strings | Dictionary, FSST | Same, or zstd if smaller |
| Long text, JSON | FSST | zstd with a trained dictionary |
| Vectors | Raw at the declared type | Same |

- Combine encodings where it helps, and pick them by sampling the data.
- Exceptions (values that do not fit an encoding) must be patchable in parallel. Serial patching is a bottleneck on GPUs.
- Hot blocks never use zstd. Blocks that do are decoded on the CPU.

### 6.6 Encryption and deletion

- Compress first, then encrypt. Encrypted data does not compress.
- Off by default. When on, a block or index page holds rows from one encryption domain only, usually one tenant. Very small tenants will compress worse. Measure this and document it.
- Encrypt log records with the same key.
- Use an audited cryptography library. Never write our own.
- Keep keys out of ordinary backups, otherwise restoring a backup undoes a deletion.
- Destroying a key does not remove a tenant's contribution to cross-tenant totals. Track those views and recompute them.

### 6.7 Vector search

- Group vectors into clusters. Keep only the cluster centres in RAM, at 1 byte per dimension.
- Store 1-bit codes (RaBitQ-style) on disk, sorted by cluster. One million 1,536-dimension codes take about 192 MB, so they cannot stay in RAM.
- Search: find the nearest clusters, read their codes in parallel, then re-check the best candidates against fuller vectors.
- Starting point: 64 clusters of about 250 vectors each, which is about 3 MB read per query. Tune this for recall.
- Keep a separate index per encryption domain. Embeddings can reveal their source text.
- Follow pgvector's type names and distance operators, so existing applications work.

### 6.8 Query execution and GPU

- Operators exchange batches of columns, never single rows.
- Keep the logical plan separate from physical operators. An operator may have a CPU version, a GPU version, or both.
- The planner picks a version for each step from estimated rows, bytes to move, transfer time and GPU start-up cost. Keep neighbouring GPU steps together to avoid copying data back and forth.
- GPU suits: large scans, joins, aggregations, batched vector search, building vector indexes.
- CPU always handles: point reads, small writes, commits, recovery, branching.
- The GPU code is a separate module, loaded only when a GPU is present and enabled. T1 does not apply while it is loaded.

---

## 7. Language and low-level code

- Stable Rust. Linux first, on x86_64 and aarch64. Provide a plain file I/O fallback so it can be developed on macOS.
- Write a clear scalar version first. Measure it. Many bit-packing loops vectorize automatically when laid out well.
- Use CPU intrinsics (`std::arch`) only in a small set of kernels: bit-unpacking, delta decoding, filtering, vector distance, checksums and key comparison.
- Use inline assembly only when a benchmark shows at least a 20% gain over intrinsics on a real workload.
- Every optimized kernel keeps its scalar version, and randomized tests must prove that both give identical output.
- Detect CPU features at run time. Keep `unsafe` inside named kernel and I/O modules, and state the safety argument beside each use.
- GPU kernels are written in CUDA, in their own directory.

## 8. Dependencies

- **Not allowed in the product:** any existing database, storage or query engine, including RocksDB, SQLite, DuckDB, DataFusion and LMDB.
- **Allowed:** low-level libraries, such as `io-uring`, `zstd`, a CRC32C crate and an audited cryptography crate.
- **Allowed, decided by the owner:** an existing SQL parser library. At milestone 3, compare `sqlparser` (pure Rust) with `pg_query` (PostgreSQL's own parser) on PostgreSQL coverage, memory use, build complexity and licence, then recommend one.
- **Allowed in benchmarks and tests only:** RocksDB, SQLite, DuckDB, Parquet, PostgreSQL.
- **Licences:** this product will be source-available, not open source. Product dependencies must use permissive licences such as Apache 2.0, MIT, BSD or ISC. No GPL, AGPL or SSPL code. Check this automatically in CI, for example with `cargo-deny`.
- Do not copy code from other databases. Implement ideas from papers, and record the source in `docs/decisions.md`.
- Ask before adding any other dependency. Give its purpose, licence and size.

### 8.1 Licensing and repository layout

| Part | Location | Licence |
|---|---|---|
| Engine, SQL, branching, vectors, server | `crates/` | FSL-1.1-ALv2 (each version becomes Apache 2.0 after two years) |
| Client drivers, SDKs, ORM adapters, examples | `clients/`, `examples/` | Apache 2.0 from the start |
| Paid features | `enterprise/` | Commercial licence |

- Core crates never depend on `enterprise/`. The core must build and pass every test without it.
- Possibly paid: single sign-on, audit log export, customer-managed encryption keys, GPU module, fleet management.
- Never paid: crash safety, security fixes, basic backup and restore, data export, tenant deletion.
- Describe the engine as "source-available" or "Fair Source", never as "open source". Only the Apache 2.0 parts are open source.
- No outside contribution is merged without a signed contributor licence agreement.
- Do not write licence or contributor agreement text. Use the official FSL template, and leave the rest to the owner and a lawyer.
- Record human design decisions and reviews in `docs/decisions.md`. They also help show human authorship of AI-assisted code.

### 8.2 Name

The name is final: OffshootDB (owner's decision, 23 December 2026). The domain is bought and the GitHub organisation is https://github.com/offshootdb. These rules still hold:

- Define the display name, binary name, default data folder and environment variable prefix once, in a single `branding` module. Everything else reads from it.
- Keep crate names neutral: `format`, `datagen`, `bench` and so on.
- Never put the name in anything written to disk or sent over the network, including magic bytes, log records, system tables and error codes. Those can never be changed later.
- Do not publish packages under this name without the owner's approval.

---

## 9. Milestones and gates

### Milestone 1: block format and compression benchmark (current)

See section 12 for the exact task.

**Gate**, on every dataset except embeddings:

- Cold format: no more than 15% larger than Parquet with zstd level 3
- Cold format: smaller than RocksDB with zstd
- Hot format: decodes at least 3x faster than Parquet with zstd
- One row can be read from an in-memory hot block in under 20 microseconds

For embeddings, report the size only.

### Milestone 2: storage engine

- 2a: log, write buffer, segments, crash recovery
- 2b: memory budget, two-level index, filters, compaction
- 2c: branches, garbage collection, fast-forward
- 2d: encryption domains, idempotency keys, audit fields

**Gate:** T1, T2, T3, T5 and T6.

### Milestone 3: SQL

- 3a: parser, types, catalog, basic executor
- 3b: optimizer, joins, secondary indexes, constraints, spilling
- 3c: transactions at all three levels, PostgreSQL protocol
- 3d: system tables for ORMs, backups, row-level security, branch diff and merge

**Gate:** all milestone 3 rows in the feature matrix, plus BranchBench (https://github.com/ElaineAng/db-fork) completed and compared with Neon and Dolt.

### Milestone 4: vector and full-text search

**Gate:** T4, then T2, T3 and T4 together inside T1.

### Milestone 5: GPU module

**Gate:** both GPU rows in the feature matrix, and results that match the CPU path.

### Milestone 6: sync, object storage, graph, natural language

Write a separate plan for each before starting.

---

## 10. Testing

- **Make it deterministic from day one.** All disk access, time and randomness go through interfaces that tests can replace. Adding this later is very expensive.
- **Simulation tests** run the engine against a fake disk that crashes, tears writes, reorders unsynced writes and returns errors. Every failure prints a seed that replays it.
- **Model tests** compare the engine with a simple in-memory model under random operations.
- **Fuzz** every decoder and every parser. Corrupt input must return an error, never crash or read out of bounds.
- **Golden files** for each format version confirm that new code reads old data.
- **Compare SQL results** with real PostgreSQL.

## 11. Benchmark rules

- Record hardware, OS, versions, configuration, data size and seed with every result.
- Give other systems sensible settings and enough time to compact. Do not benchmark against a badly configured rival.
- Report p50, p99 and p99.9, not only averages.
- Report losses as clearly as wins.
- Never change a gate, a dataset or a rival's settings to make a result pass. If a gate looks wrong, say so and ask.

---

## 12. First task: Milestone 1

Create a Rust workspace with three crates:

1. `format`: encodings, block writer, block reader
2. `datagen`: repeatable dataset generators, driven by a seed
3. `bench`: comparison with Parquet + zstd, RocksDB + zstd, SQLite and DuckDB

**Datasets:**

| Dataset | Contents |
|---|---|
| Chat | Tenant, session, sequence, role, timestamp, message text |
| Tool calls | JSON with repeated keys, nested values and long outputs |
| Orders | Integers, decimals, dates, short categories, comments |
| Events | Timestamps, device IDs, float readings |
| Embeddings | 1,536-dimension float vectors |

Synthetic data can make compression look better or worse than it is. Include at least one real public dataset for text and one for tables, and check their licences. Random vectors are fine for measuring size, but useless for measuring recall.

**Order of work:**

1. Write a short plan and the exact byte layout in `docs/format.md`. **Stop for review.**
2. Build integer encodings, then strings, then floats, each with round-trip and fuzz tests.
3. Build the block writer and reader, including decoding one column batch at a time.
4. Build the data generators and the benchmark.
5. Run the benchmark and write `docs/milestone-1-results.md`.
6. **Stop at the gate.** Say plainly which conditions passed and which failed.

Do not build the log, compaction, SQL, a server or GPU code in this milestone.

---

## 13. Open questions

Use the default until the owner decides.

| Question | Default | How to settle it |
|---|---|---|
| Best block size | 64 KB | Test 16, 64, 128 and 256 KB in milestone 1 |
| Blocks with fewer than 1,024 wide rows waste space through padding | Pad the last batch | Measure the waste in milestone 1; try larger blocks or smaller batches |
| Where to store very long values | In the block up to 8 KB, separately above that | Measure in milestone 1 |
| Concurrent writers | One process, optimistic transactions, first commit wins | Milestone 2 benchmarks |
| May the GPU module use NVIDIA's cuDF library (ready-made GPU joins, aggregations and filters, Apache 2.0)? | No, write our own kernels | Owner's decision at milestone 5 |
| Which features are paid? | Build everything in the core for now; ask before starting a feature listed as "possibly paid" in section 8.1 | Owner's decision, before the first public release |
| When does the repository become public? | Private until milestone 2 passes its gate | Owner's decision |

---

## 14. How to work on this project

- Before each piece of work, give a short plan. After it, say what changed and what the tests showed.
- Make small commits. Tests pass on every commit.
- When a design in this file turns out to be wrong, stop and explain it with evidence. Do not quietly work around it.
- Record decisions with their reasons, one file per slice, in `docs/decisions/`. Where this file says `docs/decisions.md`, use that folder.
- The work is split into milestones and slices in `docs/development-plan/`. `00-contracts.md` there fixes the shared names and lists every change to this file (section B25).
- Do not leave placeholder code that pretends to work. Return a clear "not supported" error instead.
- Never claim a test or benchmark result that was not actually run.

---

## 15. Reading list

- FastLanes file format (VLDB 2025): https://vldb.org/pvldb/volumes/18/paper/The%20FastLanes%20File%20Format
- G-ALP, lightweight encodings for GPUs: https://ir.cwi.nl/pub/35205
- RaBitQ-SSD, vector search from disk: https://arxiv.org/pdf/2610.02652
- Sirius, a GPU-native SQL engine: https://arxiv.org/html/2508.04701v3
- BranchBench findings: https://daplab.cs.columbia.edu/general/2026/05/26/branchable-databases-arent-ready-for-agentic-workloads.html
- Look up by title: ARIES (recovery), FSST (string compression), ALP (float compression), DBSP (incremental views), Architecture of a Database System
