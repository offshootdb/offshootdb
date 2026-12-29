# OffshootDB development plan: shared contracts

Every milestone file is written against this file. A name here is final. When a slice needs something another milestone owns, it calls the interface below and never reaches into that milestone's private modules. `DATABASE_SPEC.md` says what to build. This file says what the parts are called and how they meet. Where this file narrows or changes the spec, B25 lists it.

"M05" is a milestone, "M05-S4" a slice, "T1" to "T6" the hard targets of spec section 2, and "Gate 1" to "Gate 5" the milestone gates of spec section 9.

## Part A. Repository conventions

### A1. Layout

The repository is `offshootdb/offshootdb` on GitHub, public since 26 December 2026 (B25 item 12). Crate names are neutral. A crate may depend only on crates above it in this list.

| Path | Holds | Owner |
|---|---|---|
| `crates/base` | Errors, ids, branding, settings, column types, batches, key encoding, memory budget, metrics | M01 |
| `crates/env` | Disk, clock, randomness and background tasks: interfaces, real versions, simulator | M01 |
| `crates/kernels` | CPU kernels: scalar, x86_64 and aarch64 versions, run-time choice | M01 creates, M03 and M18 fill |
| `crates/format` | Encodings, block writer, block reader | M03 |
| `crates/engine` | Log, write buffer, segments, manifest, index, filters, cache, compaction, branches, encryption, commits | M05 to M08 |
| `crates/gpu` | GPU module and its safe client: an ordinary crate for `sql`, and a separate library with the feature `cuda` or `mock`. CUDA sources in `crates/gpu/cuda/` | M21 |
| `crates/search` | Vector and full-text index logic | M18, M19 |
| `crates/sql` | Parser wrapper, catalog, planner, executor, transactions, system tables, row security, branch diff and merge | M10 to M15 |
| `crates/server` | PostgreSQL wire protocol, TLS, sign-in, connection handling | M12 |
| `crates/cli` | The one program: `serve`, `check`, `salvage`, `backup`, `restore`, `upgrade` | M12 creates |
| `crates/testkit` | Test helpers only: seeds, models, golden files, counting allocator. Never a normal dependency | M01 |
| `crates/datagen` | Seeded dataset generators, and shaping of real datasets that `bench` reads from files | M04 |
| `crates/bench` | Measuring, rivals (feature `rivals`), gate runs | M02 |
| `xtask` | Developer commands (A5) | M01 |
| `fuzz` | cargo-fuzz targets, its own workspace, nightly Rust | M01 |
| `lab` | Benchmark machine set-up, window scripts (A12), the long run, dataset manifests, rival settings, results | M02 |
| `compat` | ORM and driver suites in Python, Node and Java | M12, M13 |
| `docs` | `format.md`, `storage.md`, `encryption.md`, `backup.md`, results, decisions, this plan | each owner |

`clients/` and `examples/` (Apache 2.0) and `enterprise/` (commercial) are created only when something goes in them. No crate above depends on `enterprise/`.

### A2. Errors

`crates/base/src/error.rs` holds the only error type that crosses a crate boundary.

```rust
pub type Result<T> = std::result::Result<T, Error>;
#[non_exhaustive]
pub enum Error {
    Corrupt { what: &'static str, file: String, offset: u64 },   // bad checksum, bad length, impossible value
    VersionTooNew { what: &'static str, found: u16, max: u16 },
    Io { op: &'static str, path: String, kind: std::io::ErrorKind },
    SyncFailed { path: String },             // the engine stops accepting writes; never retry the sync
    OverBudget { line: BudgetLine, wanted: u64 },
    DiskFull, ReadOnly { why: &'static str }, ShuttingDown, Cancelled, Timeout,
    Conflict { why: &'static str },          // first commit wins; the caller may retry
    KeyDestroyed { domain: DomainId },
    NotFound { what: &'static str }, AlreadyExists { what: &'static str },
    InvalidArgument(String),
    NotSupported(&'static str),              // unfinished or switched off
    Sql(Box<SqlError>),                      // SqlError { state: SqlState, message, detail, hint, position, schema, table, column, constraint }; the last four are names, never values
}
impl Error { pub fn code(&self) -> u16; }    // stable number, see B21
```

- Two SQLSTATE codes of our own: `KD001` (the encryption key was destroyed) and `KD002` (the tenant domain does not exist).
- Library code never calls `unwrap`, `expect`, `panic!` or unchecked indexing on anything read from disk, the network or a user. Clippy lints `unwrap_used`, `expect_used`, `panic` and `indexing_slicing` are denied in `format`, `engine`, `sql` and `server` outside tests. An `allow` needs a reason comment.
- Messages never contain row values, keys or key material. They name files, offsets, ids and counts.
- `crates/format` does not know file names. It returns `Corrupt` with an empty `file` and an offset inside the block; the engine fills in the name and adds the block's position.

### A3. Disk, clock, randomness and background work

`crates/env/src/lib.rs`. No other crate calls `std::fs`, `std::time`, `std::thread::spawn` or a random number generator. `clippy.toml` bans them; `cli`, `bench`, `xtask`, `testkit` and tests are exempt.

```rust
#[derive(Clone)] pub struct Env { pub disk: Arc<dyn Disk>, pub clock: Arc<dyn Clock>, pub rng: Arc<dyn Rng>, pub tasks: Arc<dyn Tasks> }
impl Env { pub fn real(root: &std::path::Path) -> Result<Env>; }
pub trait Disk: Send + Sync {
    fn open(&self, path: &DbPath, opts: OpenOpts) -> Result<Arc<dyn DiskFile>>;   // OpenOpts { create, write, direct }
    fn list(&self, dir: &DbPath) -> Result<Vec<DirEntry>>;                        // DirEntry { name, len }
    fn rename(&self, from: &DbPath, to: &DbPath) -> Result<()>;                   // durable only after sync_dir
    fn remove(&self, path: &DbPath) -> Result<()>;
    fn create_dir(&self, path: &DbPath) -> Result<()>;
    fn sync_dir(&self, dir: &DbPath) -> Result<()>;
    fn free_bytes(&self) -> Result<u64>;
    fn lock(&self, path: &DbPath) -> Result<Box<dyn Send + Sync>>;                // AlreadyExists while another holder lives; dropped = released
}
pub trait DiskFile: Send + Sync {
    fn len(&self) -> Result<u64>;
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()>;                   // direct files: offset, length and address in 4096s
    fn submit_reads(&self, reads: Vec<ReadReq>) -> Result<ReadTicket>;            // ReadReq { offset, buf: AlignedBuf }; all in flight together
    fn wait(&self, ticket: ReadTicket) -> Result<Vec<ReadReq>>;
    fn read_many(&self, reads: Vec<ReadReq>) -> Result<Vec<ReadReq>>;             // submit_reads then wait
    fn sync_data(&self) -> Result<()>;                                            // after one failure every later call fails with SyncFailed
    fn truncate(&self, len: u64) -> Result<()>;
}
pub fn read_across(reads: Vec<(Arc<dyn DiskFile>, ReadReq)>) -> Result<Vec<ReadReq>>;   // one parallel round over several files
pub trait Clock: Send + Sync { fn wall_micros(&self) -> i64; fn mono(&self) -> Mono; }
pub trait Rng: Send + Sync { fn fill(&self, out: &mut [u8]); }
pub enum Step { Worked, IdleUntil(Mono), Idle, Done }
pub trait Task: Send { fn name(&self) -> &'static str; fn step(&mut self) -> Result<Step>; }     // one short piece of work per call
pub trait Tasks: Send + Sync {
    fn spawn(&self, task: Box<dyn Task>) -> TaskHandle;                           // real: a thread; simulator: a queue in seeded order
    fn wake(&self, id: TaskId);
    fn wait_until(&self, ready: &mut dyn FnMut() -> bool, deadline: Option<Mono>) -> Result<()>;  // real: parks; simulator: lets other tasks run, one at a time in seeded order
}
```

- Real disk: `io_uring` with direct I/O on Linux. It falls back at start-up to `pread` and `pwrite` on a small thread pool when the kernel or a container refuses `io_uring`, and on macOS.
- The engine is synchronous. Parallel disk reads come from `submit_reads` and `read_across`, not from an async runtime. Only `crates/server` uses `tokio`, on one thread, for sockets.
- Background work (log writer, flush, compaction, clean-up) is always a `Task` made of short steps, so the simulator can interleave and crash it at any step.
- Fixed meanings: a read fills its whole buffer or fails with `UnexpectedEof`. New, renamed and removed names are durable only after `sync_dir`. `list` returns files only, sorted. `create_dir` succeeds when the folder exists. No lock is held across `wait_until`.
- `DbPath` is a relative path inside the data folder. `AlignedBuf` is 4,096-byte aligned.

`read_secret(source: &str) -> Result<Vec<u8>>` reads a master key from outside the data folder (`file:<path>` or `env:<name>`, M08).

Simulator, `crates/env/src/sim/` (feature `sim`):

```rust
pub struct Sim;  // Sim::new(seed: u64, faults: Faults) -> Sim
impl Sim { pub fn env(&self) -> Env; pub fn run(&self, steps: u64) -> Result<()>; pub fn crash(&self) -> Sim; pub fn cut_power_after(&self, disk_ops: u64); pub fn advance(&self, by: Duration); pub fn trace(&self) -> String; }
pub struct Faults { torn_writes, reorder_unsynced, drop_unsynced, sync_error_rate, read_error_rate, bit_flip_rate, disk_full_at, short_reads, lost_renames }   // Faults::none(), Faults::crashes()
```

`crash()` returns the disk as a real crash could leave it: any subset of unsynced writes, torn at 512-byte sectors, and renames that may be lost without `sync_dir`.

### A4. Tests

| Kind | Where | Proves |
|---|---|---|
| Unit | `#[cfg(test)]` in the module | One function, edge cases, every error path |
| Property | `crates/<crate>/tests/prop_<area>.rs` (`proptest`) | Round trips, ordering, equivalence of two versions |
| Model | `crates/<crate>/tests/model_<area>.rs` | The engine equals a simple in-memory model under random operations |
| Crash | `crates/<crate>/tests/crash_<area>.rs` on `Sim` | Acknowledged commits survive, nothing half-applied appears |
| Golden | `crates/<crate>/tests/golden_<area>.rs`, files in `crates/<crate>/golden/v<N>/` | New code reads old bytes |
| Fuzz | `crates/<crate>/src/fuzz.rs` (feature `fuzzing`), one `pub fn <target>(data: &[u8])` each; thin callers in `fuzz/fuzz_targets/` | Corrupt input gives an error, never a crash |
| Concurrency | `crates/<crate>/tests/loom_<area>.rs` (`loom`, `--cfg loom`) | Every interleaving of one small lock-free part |
| Memory | `crates/<crate>/tests/mem_<area>.rs` with `testkit::alloc` | Peak heap stays inside the budget |
| Integration | `crates/<crate>/tests/it_<area>.rs` | Several parts together |
| Regression | `crates/<crate>/tests/regress_<slice>.rs` | A bug found once stays fixed |

- `testkit::seeds(default_count)` gives the seeds to run. `TEST_SEED=<n>` runs one. A failing random test prints the full command that replays it.
- Fuzz functions run in two ways: on stable Rust inside `xtask check` (the saved corpus plus 20,000 seeded inputs per target, through `crates/<crate>/tests/fuzz_quick.rs`, which a scaffold adds with one test per target calling `testkit::fuzzrun::quick`), and for hours under `cargo-fuzz` in the long run (A9).
- A test that needs Linux is marked `#[cfg_attr(not(target_os = "linux"), ignore = "linux only")]`. `xtask check` prints each one it skipped.
- A test that takes over 60 seconds is marked `#[ignore = "slow"]` and runs in the long run (A9).

### A5. Developer commands (`xtask`, M01)

| Command | Does |
|---|---|
| `cargo xtask check <crate>... [--fuzz t1,t2] [--sim suite] [--features f]`, or `--all` | Format check, clippy with warnings denied, all tests of those crates, short fuzz of the named targets, 200 seeds of the named crash suite (suite `x` is the file `tests/crash_x.rs`), loom tests, name check, licence check when `Cargo.lock` changed. Prints `CHECK PASSED` or `CHECK FAILED`, and what it skipped |
| `cargo xtask sim <suite> --seeds N` | More crash seeds. `--seed X` replays one and prints the trace |
| `cargo xtask fuzz <target> --secs N` | Real fuzzing (nightly Rust) |
| `cargo xtask bench <name> [--save before]` | One micro-benchmark. Prints the change against the saved run |
| `cargo xtask golden <crate> --check` / `--write v<N>` | Compare or add golden files. `--write` refuses to replace an existing version |
| `cargo xtask linux <command>` | Runs the command in the local Linux VM (io_uring, cgroups) |
| `cargo xtask mem64 <test>` | On Linux: runs one test in a cgroup with `memory.max=64M` and swap off |
| `cargo xtask lab <run>` | On the machine of a rental window (A12), or small as a rehearsal in the Linux VM: `cargo run --release -p bench --features rivals -- run <run>`, which writes a result file (A8) |
| `cargo xtask plan` | Checks this plan's files and rebuilds its page |

Each crate's `Cargo.toml` has `[package.metadata.check]` with `features`, `miri` and `mem64` lists. `xtask check`, CI and the long run read them, and scaffolds fill them in. The `rivals` feature is checked by the long run on the owner's computer (A9), not in CI, whose machines are too small to build it.

### A6. Settings and switches

`crates/base/src/settings/`: one file per area, combined in `settings/mod.rs`. Sources, last wins: defaults, `config.toml` in the data folder, environment variables with the branding prefix, SQL `SET` for session settings (M12).

```rust
pub struct Settings { pub memory: MemorySettings, pub log: LogSettings, /* one per area */ pub experimental: ExperimentalSettings }
impl Settings { pub fn from_sources(file: Option<&str>, vars: &[(String, String)]) -> Result<Settings>; pub fn require(&self, feature: Feature) -> Result<()>; }   // NotSupported when off
// crates/env/src/settings_file.rs
pub fn load_settings(env: &Env, dir: &DbPath) -> Result<Settings>;
```

Unknown keys are errors. Every setting has a default, a range and a one-line description, and `offshootdb serve --print-settings` lists them. New features sit behind `experimental.*` (B22).

### A7. Kernels

`crates/kernels/src/<kernel>/{mod,scalar,x86,neon}.rs`. `mod.rs` exports one safe function that checks its arguments and picks a version once per process. Each optimized version has a property test proving identical output to `scalar` on random input, all lengths from 0 to 2,100 and all alignments from 0 to 63. `KERNELS=scalar` forces the scalar versions. The checksum kernel has `mod.rs`, `scalar.rs` and an `x86.rs` for processors with AVX-512 and VPCLMULQDQ. It has no other version, because the `crc32c` crate already uses the CPU instruction. Inline assembly needs a benchmark showing at least 20% over intrinsics on a real workload, recorded in the decision file.

### A8. Benchmarks and the lab

- Micro-benchmarks: `crates/<crate>/benches/<area>.rs` (`criterion`). They compare two versions on one machine.
- Lab runs: `cargo xtask lab <run>`. A result counts only from "the lab machine", which in this plan means the server rented for that window (A12). The same command at a small scale in the Linux VM is a rehearsal: its record says `virtualised`, so it can never count. Each run writes `lab/results/<run>/<date>-<n>.json` with this record (`crates/bench/src/record.rs`):

```rust
pub struct RunRecord { pub run: String, pub started_utc: String, pub commit: String, pub dirty: bool, pub seed: u64, pub machine: Machine, pub systems: Vec<SystemInfo>, pub dataset: DatasetInfo, pub settings: BTreeMap<String, String>, pub metrics: Vec<Metric>, pub notes: Vec<String> }
pub struct Metric { pub name: String, pub system: String, pub unit: String, pub p50: Option<f64>, pub p99: Option<f64>, pub p999: Option<f64>, pub mean: Option<f64>, pub samples: u64, pub runs: Vec<f64> }
```

- `Metric.runs` holds one number per full run: the p99 of that run for a latency, the value itself for anything else.
- A run with `dirty: true`, or one started with `--rehearsal`, never counts for a gate. A gate metric needs at least 3 full runs. Latency is measured from the time a request was due, so a stall is not hidden.
- **A stop never costs finished work.** Every run loops over its full runs, and over its datasets where it has several, through `progress::each_part` (`crates/bench/src/progress.rs`, M02-S2). A finished part is saved with its commit, machine, seed, scale and settings, and is never measured again, whether its number was good or bad. An interrupted part starts from its own beginning. Under any other commit, machine, seed, scale or setting nothing is reused. The record's notes name every stop.
- **Repeating a finished run** is the owner's decision alone, with a written reason such as a machine that was not quiet: `window-<n>.sh again <run> --reason "<text>"` (A12). It repeats the whole run, never one part of it. The old result files stay, and the gate's decision file names them.
- **A finding** (a lost commit, a wrong answer, a killed server) is saved with `Progress::finding`. No restart goes past it, and nothing can clear it but a new commit.
- Speed of two commits is compared only inside one window, on that window's machine: the commit of the last gate against the frozen one. Between windows the machine changes, so their speeds are never compared as if it had not.
- Rival settings live in `lab/rivals/<system>.md` with a reason for each. Changing one needs the owner.

### A9. Continuous integration

- `.github/workflows/ci.yml`, on every pull request on Linux x86_64 and Linux aarch64, and on every push to `main` on those and macOS: format, clippy, all tests, short fuzz, 200 seeds of every crash suite, golden check, name check, `cargo-deny`. A merge needs all of the pull request's run green.
- **The long run,** `lab/long-run/run.sh` (M02-S9), on the owner's own computer, at night while work is going on: one hour of fuzzing per target group, 20,000 new crash seeds per suite, slow tests in the Linux VM, and the tests of the `rivals` feature. It costs nothing. Each run writes `lab/results/long/<date>-<n>.json` with the commit, the seeds and the outcome of every job.
- `.github/workflows/nightly.yml`, hosted, once a week and by hand: what the owner's aarch64 computer cannot do. That is, on x86_64, Miri on the modules that hold `unsafe` pointer code, AddressSanitizer, one hour of fuzzing for `format` (its AVX2 paths), and the jobs that later milestones add to this file. Started by hand with `everything`, it also runs all crash suites, fuzz groups and slow tests. "Nightly" in a milestone file means the long run and this workflow together.
- A failure of either opens or updates one issue labelled `nightly`, with the seed or input attached.
- **"Long runs green"** in a gate checklist means: the last seven long runs were complete and green, each on seeds of its own, the last of them on the frozen commit, and the workflow was green on that commit too. `lab/long-run/run.sh --proof <commit>` checks the first part.
- **No machine is ever registered as a self-hosted runner,** and nothing scheduled needs a rented one.
- **Cost of the workflow:** hosted Linux x86_64 cost 0.006 dollars a minute on 24 December 2026, and a free plan included 12 dollars a month. A weekly run is estimated at 2 to 3 dollars once all jobs exist, so at most about 14 dollars a month beside the checks of pull requests. M01-S1 set the limit at 20 dollars. Since the repository is public (26 December 2026) these runs are free.
- `cargo-deny` (`deny.toml`) allows Apache-2.0, MIT, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0 and NCSA (fuzzing only). It bans `rocksdb`, `rusqlite`, `duckdb`, `parquet` and `postgres` everywhere except `crates/bench`.

### A10. Decisions and documents

Each slice records its choices in `docs/decisions/<slice>.md` (for example `docs/decisions/M05-S4.md`): the choice, the reason, what was rejected, the paper or source of an idea, and who decided. `docs/decisions/README.md` explains the format and is not edited by slices. Owner sign-offs are recorded the same way, with the date and the owner's GitHub login.

### A11. Git

One branch and one worktree per slice: `git worktree add ../offshootdb-m05-s4 -b m05-s4`. Commits are small, start with the slice id (`M05-S4: group commit`), and pass the tests of the crates they touch. Each slice becomes one pull request, opened by the person running it.

### A12. Rental windows

No server is rented outside a window. A window is one rented machine, one frozen commit and one script.

| Window | For | Machine | Slices that need it | Script, written in |
|---|---|---|---|---|
| 1 | Gate 1 | CPU server | M02-S1, M02-S7, M04-S6 | `lab/window/window-1.sh`, M02-S9 |
| 2 | Gate 2 | CPU server whose power can be cut from outside | M09-S6 | `lab/window/window-2.sh`, M09-S9 |
| 3 | Gate 3 | CPU server, and for some hours a virtual machine near Neon | M17-S6 | `lab/window/window-3.sh`, M17-S9 |
| 4 | Gate 4 | CPU server | M20-S4 | `lab/window/window-4.sh`, M20-S6 |
| 5 | First run on a real card | Virtual or whole x86_64 machine with one whole NVIDIA card | M21-S11 | `lab/window/window-5.sh`, M21-S9 |
| 6 | Gate 5 | Whole x86_64 machine with one NVIDIA card on 16 lanes | M22-S3 | `lab/window/window-6.sh`, M22-S6 |

- **CPU server:** x86_64, not shared, at least 8 physical cores with AVX2, 64 GB of RAM, two local NVMe drives of which one has 1.5 TB free, billed by the hour until it is deleted. Each window may use another model. Inside a window the machine never changes.
- **Ready to rent.** The slice that rents starts with a list under that name. Nobody rents before every box is ticked. It always holds: all code merged; the rehearsal passed on the commit that will run; the set-up tried on x86_64; the planted faults of that gate caught; limits, choices and rival settings read; the commit frozen; price, stock and the way to stop paying looked up that day.
- **Script.** `window-<n>.sh` holds only the list of steps, each with its command, its small command for the rehearsal, and its result files. `lab/window/kit.sh` runs on the owner's computer (bash 3.2) and `lab/window/server.sh` on the server, as a systemd unit that goes on after a lost connection and after a reboot. Three kinds of step: `step` runs on the server, `hold` waits for `sign <name>` from the owner, `laptop` runs on the owner's computer.
- **Commands** of `window-<n>.sh`: `rehearse`, `start`, `status`, `watch`, `sign <name>`, `again <run> --reason <text>`, `fetch`, `close`. `start` can be given again at any time and goes on where the last one stopped. It refuses a commit that is not on `main`, a changed working tree, and a commit without a passed rehearsal.
- **Code** reaches the server as a `git bundle` over ssh. No key of the repository, of the provider or of any account is stored there. One exception: during its one step the Neon key of window 3 lies in memory, below `/run`, on the virtual machine near Neon.
- **Ledger.** The server writes one line per finished step: commit, command, exit code, start, end, SHA-256 of each result file. A finished step never runs again on that commit, unless the owner says so with `again` (A8). Steps that only prepare the machine count for every commit on it. A failed step stops the window and says why; nothing is tried again by itself. After a finding (A8) no later gate step runs.
- **Safe to delete.** `watch` copies results and evidence to the owner's computer and compares every SHA-256. Only when all steps are finished, all copies are equal and no finding has its evidence still on the server does it print `SAFE TO DELETE`. The script never deletes a server. The owner does, and `close` asks for it and records the hours.
- **Order inside a window:** machine check, then what is cheap and may fail, then the long runs. A run that failed or was interrupted by the machine goes on. A gate that failed does not: every run is repeated on the new commit, in a new window.
- **What the owner has to see** (row counts and sizes from other tools, disk traffic, memory limits) is written by the script to `lab/window/state/<n>/evidence/` on the owner's computer, with the command above each output. That folder is never committed.

## Part B. Shared contracts

### B0. Rules for every contract

- **Stubs fail closed.** A scaffold ships each module with final signatures. Until its body lands, a function returns `Err(Error::NotSupported("<slice id>"))`. It never returns a made-up success.
- **Structs written with only field names** in the blocks below take the obvious type; the owner's scaffold fixes it.
- **Tables for the engine's own data** (idempotency keys, audit rows, the SQL catalog) are ordinary engine tables with reserved ids (B21). The tables of each secondary, vector or text index are engine tables too, with ids from 1,000 up; the reserved ids of M18 and M19 hold only their catalog rows. They get snapshots, branches, encryption, compaction and backups without extra code.
- **On-disk integers** are little-endian, except inside memcomparable keys.
- **Every file starts** with 8 magic bytes, a version and a checksum. Every later part of a file is covered by a CRC32C.

### B1. Ids, types and batches (`crates/base`, M01)

```rust
pub struct Seq(pub u64); pub struct BranchId(pub u32); pub struct SegmentId(pub u64); pub struct TableId(pub u32);
pub struct ColumnId(pub u32); pub struct DomainId(pub u32) /* 0 = none */; pub struct KeyId(pub u32) /* 0 = none */;
pub const MAIN: BranchId = BranchId(1);
pub const BATCH_ROWS: usize = 1024;
pub enum ColumnType { Bool, I16, I32, I64, F32, F64, Decimal { precision: u8, scale: u8 } /* i128, precision up to 38 */, Numeric /* any precision, bytes as in numeric.rs */, Date, Time, Timestamp, TimestampTz, Interval, Uuid, Text, Bytes, Json, Vector { dims: u16 }, HalfVector { dims: u16 }, BitVector { bits: u32 } }
pub enum Value { Null, Bool(bool), I16(i16), I32(i32), I64(i64), F32(f32), F64(f64), Decimal(i128), Numeric(Box<[u8]>), Date(i32), Time(i64), Timestamp(i64), TimestampTz(i64), Interval { months: i32, days: i32, micros: i64 }, Uuid([u8; 16]), Text(Box<str>), Bytes(Box<[u8]>), Json(Box<str>), Vector(Box<[f32]>), HalfVector(Box<[u16]>), BitVector(Box<[u8]>) }
pub struct ColumnVector { pub data: ColumnData, pub validity: Option<Bitmap> }      // ColumnData: one typed Vec per type; text and bytes as offsets + bytes
pub struct Batch { pub rows: usize, pub columns: Vec<ColumnVector>, pub selection: Option<Selection> }   // at most BATCH_ROWS rows
pub struct ColumnDef { pub id: ColumnId, pub ty: ColumnType, pub nullable: bool, pub missing: Option<Value> /* what a row written before this column existed shows */ }
pub const MAX_KEY_BYTES: usize = 2_704;                                             // PostgreSQL's btree limit
pub struct TableSchema { pub table: TableId, pub version: u32, pub columns: Vec<ColumnDef>, pub key: Vec<ColumnId>, pub key_desc: Vec<bool> /* empty: all ascending */, pub domain_column: Option<ColumnId>, pub block_bytes: u32 /* default 65_536 */ }
// keyenc.rs: byte order equals value order
pub fn encode_key(values: &[Value], desc: &[bool], out: &mut Vec<u8>) -> Result<()>;
pub fn decode_key(bytes: &[u8], types: &[ColumnType], desc: &[bool]) -> Result<Vec<Value>>;
pub fn shortest_separator(low: &[u8], high: &[u8]) -> Vec<u8>;
```

- Days and microseconds count from 2000-01-01. The integer minimum and maximum mean minus and plus infinity, as in PostgreSQL.
- Nulls sort last in ascending and first in descending order. An index that asks for the other order is `NotSupported` (M11-S7); `ORDER BY` supports both.
- `key_desc` gives each key column its direction. Everything that encodes or compares a row key passes it on (`encode_key`'s `desc`): blocks, separators, write buffer, scans.
- An SQL array is stored as `Bytes` and an enum as `I64`, both laid out in `docs/catalog.md` (M10, M13). A `vector`, `halfvec` or `bit` without a length is stored as `Bytes` too (`docs/vectors.md`, M18).
- A column id is never used again. `missing` is fixed when the column is first registered and never changes, so `ADD COLUMN ... DEFAULT <constant>` rewrites nothing.

`crates/base/src/branding.rs` is the only file that holds the product name: `DISPLAY_NAME`, `BINARY_NAME`, `ENV_PREFIX`, `DEFAULT_DATA_DIR`. `xtask check` fails when the name appears in any other Rust file.

### B2. Memory budget and metrics (`crates/base`, M01; eviction in M06)

```rust
pub enum BudgetLine { WriteBuffer, BranchMeta, VectorCentres, TopIndex, Process, Cache, Query, Connections }
impl Budget {
    pub fn new(total: u64, floors: &[(BudgetLine, u64)]) -> Arc<Budget>;      // floors: spec 6.1 at 64 MB
    pub fn try_reserve(self: &Arc<Self>, line: BudgetLine, bytes: u64) -> Result<Reservation>;   // OverBudget; asks the cache to shrink first
    pub fn on_pressure(&self, shrink: Box<dyn Fn(u64) -> u64 + Send + Sync>);  // the cache registers here (M06)
    pub fn usage(&self) -> BudgetUsage;                                        // used and peak per line
}
impl Reservation { pub fn grow(&mut self, by: u64) -> Result<()>; pub fn shrink(&mut self, by: u64); pub fn bytes(&self) -> u64; }   // Drop gives it back
```

Any allocation that can pass 64 KB, or that grows with data, holds a `Reservation`. `crates/format` has no budget: it reports sizes (`memory_bytes`, `decoded_bytes`) and the caller holds the reservation. A query that gets `OverBudget` spills or fails cleanly.

Metrics (`metrics.rs`): `counter!`, `gauge!` and `histogram!` with fixed memory, named `area_thing_unit` (`log_sync_micros`). They are cheap enough to stay on.

### B3. Blocks (`crates/format`, M03)

`docs/format.md` is the signed layout. The version 1 block has a 64-byte open header, then a body that is sealed when encryption is on:

| Part | Fields |
|---|---|
| Open header (never secret) | magic `[u8; 8]`, `format_version u16`, `kind u8`, `flags u8` (sealed, cold), `header_len u32`, `stored_len u32`, `checksum u32` (CRC32C over the stored bytes with this field as zero), `domain u32`, `key_id u32`, `nonce [u8; 12]`, 20 reserved bytes |
| Body header | row count, column count, table id, schema version, lowest and highest sequence number, shortened first key of each batch, reserved space, then per column: id, type, key flags (descending or not), encoding id, offset, length, null count, min and max (up to 16 bytes, with an "exact" flag) |
| Column data | batches of 1,024 values, each decodable alone, exceptions stored as separate position and value arrays |

Three internal columns come first in every data block: branch, sequence number, operation (put or delete). Blocks are packed without padding between them; a direct read covers the surrounding 4 KB pages. A trained zstd dictionary is stored inside the block that uses it. When a block is sealed, the additional data is the open header with `stored_len` and `checksum` as zero; tying a block to its place in a file is the sealer's job (M08).

```rust
pub enum Temperature { Hot, Cold }
pub struct BlockSpec { pub target_bytes: u32, pub temperature: Temperature, pub long_value_limit: u32 /* 8192 */ }
impl BlockWriter {
    pub fn new(schema: Arc<TableSchema>, spec: BlockSpec) -> BlockWriter;
    pub fn push(&mut self, rows: &RowBatch) -> Result<()>;                // RowBatch { meta: Vec<RowMeta>, batch: Batch }; sorted; RowMeta { branch, seq, op }
    pub fn is_full(&self) -> bool;
    pub fn pending_rows(&self) -> usize; pub fn memory_bytes(&self) -> usize;   // finish cuts at the target size: call it until pending_rows() is 0 before a table, a domain or the input ends
    pub fn finish(&mut self, sealer: Option<&dyn Sealer>) -> Result<EncodedBlock>;   // EncodedBlock { bytes, stats }: the data block, then its long value blocks; stats.block_len is the data block alone
}
impl<'a> BlockReader<'a> {
    pub fn open(bytes: &'a [u8], opener: Option<&dyn Opener>, scratch: &'a mut Vec<u8>) -> Result<BlockReader<'a>>;   // checks magic, version, checksum, every length
    pub fn header(&self) -> &BlockHeader;
    pub fn read_meta(&self, batch: usize, out: &mut Vec<RowMeta>) -> Result<()>;
    pub fn read_batch(&self, column: ColumnId, batch: usize, out: &mut ColumnVector) -> Result<()>;
    pub fn read_value(&self, column: ColumnId, row: u32) -> Result<Value>;
    pub fn find(&self, branch: BranchId, key: &[Value], max_seq: Seq) -> Result<Option<u32>>;    // newest visible version of the key
    pub fn with_long_values(self, source: &'a dyn LongValues) -> BlockReader<'a>;                 // without a source, a long value is an error, never an empty value
    pub fn long_ref(&self, column: ColumnId, row: u32) -> Result<Option<LongRef>>; pub fn decoded_bytes(&self, column: ColumnId, batch: usize) -> Result<usize>;
}
pub trait LongValues { fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()>; fn append(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()>; }   // append has a default body that calls read
pub fn open_kind<'a>(bytes: &'a [u8], kinds: &[u8], opener: Option<&dyn Opener>, scratch: &'a mut Vec<u8>) -> Result<OpenBlock<'a>>;   // same checks for the engine's own page kinds (M05-S3)
pub fn frame_block(kind: u8, temperature: Temperature, header_len: u32, body: &[u8], sealer: Option<&dyn Sealer>) -> Result<Vec<u8>>;
pub trait Encoding: Send + Sync {
    fn id(&self) -> EncodingId; fn name(&self) -> &'static str;
    fn estimate(&self, sample: &ColumnVector) -> Option<usize>;           // None: does not apply
    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()>;
    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()>;
    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value>;
}
pub trait Sealer: Send + Sync { fn domain(&self) -> DomainId; fn key_id(&self) -> KeyId; fn next_nonce(&self) -> Result<[u8; 12]>; fn seal(&self, nonce: &[u8; 12], aad: &[u8], body: &mut Vec<u8>) -> Result<()>; }
pub trait Opener: Send + Sync { fn open(&self, domain: DomainId, key_id: KeyId, nonce: &[u8; 12], aad: &[u8], body: &mut Vec<u8>) -> Result<()>; }
```

Encoding ids: 1 plain, 2 constant, 3 bit-packed, 4 frame of reference, 5 delta, 6 run-length, 7 boolean bitmap, 8 dictionary, 9 FSST, 10 zstd, 11 zstd with dictionary, 12 ALP, 13 ALP-RD, 14 raw fixed width. An encoding may hold a child encoding (dictionary codes are bit-packed). Hot blocks never use 10 or 11.

### B4. Data folder, log and manifest (`crates/engine`, M05)

```
lock   reserve   CURRENT   manifest/000001.man   log/000001.log   seg/000001.seg   keys/keyring   tmp/   config.toml
```

- **Log record:** a 64-byte header with length, CRC32C, type (B21), flags, domain, key id, row count, first sequence number, `durable_seq` (the highest sequence number known to be synced when this record was written), record number in the file, commit time, branch and part number, then the payload. The checksum starts from the file's random salt, so a record stored as a user's value never passes as a real one. The log writer pads each group to 4 KB for direct I/O.
- **Torn tail or corruption?** In the newest log file, a bad record that a later record's `durable_seq` covers is `Error::Corrupt`, and the database does not open for writes. A bad record that nothing later covers is treated as a torn write, and recovery ends there. Damage to the very last group cannot be told from a torn write; an empty commit after 100 ms of quiet, and at close, narrows that gap.
- **Older log files** are read exactly to the end that the next file's header names. Otherwise the torn tail of one crash would look like damage after the next.
- **After recovery** the engine always starts a new log file. It never appends to an old one.
- **A failed sync** stops all writes until a restart. It is never retried.
- **Manifest:** a log of edits (add and remove segment, register schema, branch and key changes), rewritten as a whole when it doubles in size, switched by writing `CURRENT.tmp`, syncing, renaming and syncing the folder.

- **Other files:** `keys/keyring` (magic part `KEY`) and spill files `tmp/<n>.spl` (magic part `TMP`), both laid out in `docs/encryption.md`.
- **`reserve`** is disk space given up when the disk is full (`disk.reserve_bytes`, M16), so a full database can still start and drop a table.
- **Format level:** one number per folder, manifest edit 108, with 109 for an upgrade that has started. No edit means level 1. A program writes the folder's own level until `upgrade` raises it. A milestone that changes bytes after Gate 2 adds a level, its upgrade step and a golden folder.
- **Log notes:** while the log archive is on (M14), record types 96 (note) and 97 (begin or end of a full list of notes) repeat every manifest edit in the log except those that only concern files. Point-in-time restore needs them, because branches, schemas and keys are otherwise only in the manifest.

```rust
pub struct LogWriter; impl LogWriter { pub fn append(&self, rec: LogRecord) -> Result<LogTicket>; pub fn append_all(&self, recs: Vec<LogRecord>) -> Result<LogTicket>; pub fn durable_seq(&self) -> Seq; pub fn current_file(&self) -> LogFileId; pub fn wait(&self, t: LogTicket) -> Result<()>; pub fn rotate(&self) -> Result<LogFileId>; }
pub struct LogReader; impl LogReader { pub fn open(env: &Env, from: LogFileId) -> Result<LogReader>; pub fn next(&mut self) -> Result<Option<LogRecord>>; }
pub enum Edit { AddSegment(SegmentMeta), RemoveSegment(SegmentId), RegisterSchema(TableSchema), LogStart(LogFileId), Branch(BranchEdit), Key(KeyEdit), Backup(BackupEdit) }
impl Manifest { pub fn create(env: &Env) -> Result<Manifest>; pub fn open(env: &Env) -> Result<(Manifest, State)>; pub fn next_segment_id(&self) -> SegmentId; pub fn apply(&self, edits: &[Edit]) -> Result<()>; }   // all or nothing, durable on return
```

### B5. Engine (`crates/engine`, M05; extended by M06 to M08)

Rows sort by table, branch, key, then sequence number with the newest first. A block holds rows of one table and one schema version, from any number of branches.

```rust
impl Engine {
    pub fn open(env: Env, settings: Settings) -> Result<Arc<Engine>>;
    pub fn close(&self) -> Result<()>;
    pub fn register_schema(&self, schema: TableSchema) -> Result<()>;            // global and append-only; branches choose a version through the catalog
    pub fn snapshot(&self, branch: BranchId) -> Result<Snapshot>;
    pub fn snapshot_at(&self, branch: BranchId, seq: Seq) -> Result<Snapshot>;   // NotFound when already compacted away
    pub fn commit(&self, req: CommitRequest) -> Result<CommitInfo>;              // returns after the commit is durable
    pub fn commit_async(&self, req: CommitRequest) -> Result<CommitTicket>;
    pub fn flush_now(&self) -> Result<()>; pub fn compact_all(&self) -> Result<()>;                 // M06-S10
    pub fn clean_up(&self) -> Result<CleanReport>;                                              // M07
    pub fn open_with_keys(env: Env, settings: Settings, keys: Arc<dyn KeyProvider>) -> Result<Arc<Engine>>;   // M08; open() builds the provider from encryption.master_key_source
    pub fn stats(&self) -> EngineStats;                                                         // has background_idle
    pub fn last_table_id(&self) -> TableId; pub fn latest_schema(&self, table: TableId) -> Option<Arc<TableSchema>>; pub fn budget(&self) -> Arc<Budget>;   // M10-S3
    pub fn last_column_id(&self, table: TableId) -> ColumnId; pub fn domain_id(&self, name: &str) -> Result<DomainId>;   // M13-S1
    pub fn changed_since(&self, branch: BranchId, table: TableId, key: &[Value], seq: Seq) -> Result<bool>;   // M12-S1
    pub fn spill_keys(&self) -> SpillKeys;                                                      // M11-S1, seals SQL spill files
    pub fn drop_table_rows(&self, branch: BranchId, table: TableId) -> Result<()>;              // M07-S10
    pub fn open_read_only(env: Env, settings: Settings, keys: Arc<dyn KeyProvider>) -> Result<Arc<Engine>>; pub fn health(&self) -> Health;   // M16-S1
    pub fn add_shrinker(&self, order: u8, name: &'static str, free: Box<dyn Fn(u64) -> u64 + Send + Sync>);   // M18-S1, memory given back under pressure
}
impl Snapshot {
    pub fn seq(&self) -> Seq; pub fn branch(&self) -> BranchId;
    pub fn get(&self, table: TableId, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>>;
    pub fn get_many(&self, table: TableId, keys: &[Vec<Value>], columns: &[ColumnId]) -> Result<Vec<Option<Vec<Value>>>>;
    pub fn scan(&self, table: TableId, range: KeyRange, columns: &[ColumnId], filter: Option<ScanFilter>, order: ScanOrder) -> Result<Scan>;   // ScanFilter: simple column comparisons, a hint only. ScanOrder: Forward, Backward (Backward from M06-S9)
    pub fn sample(&self, table: TableId, want: usize, seed: u64) -> Result<TableSample>;            // M11-S1, for ANALYZE
    pub fn scan_raw(&self, table: TableId, range: &RawRange, columns: &[ColumnId]) -> Result<Scan>; // M11-S1, between separators
    pub fn scan_many(&self, table: TableId, ranges: &[KeyRange], columns: &[ColumnId], window_bytes: u64) -> Result<ManyScan>;   // M18-S10, many ranges in one parallel read
    pub fn scan_blocks(&self, table: TableId, range: KeyRange, columns: &[ColumnId], filter: Option<ScanFilter>, window_bytes: u64) -> Result<BlockScan>; pub fn table_shape(&self, table: TableId) -> TableShape;   // M21-S10, stored blocks for the GPU
    pub fn chain(&self) -> Vec<(BranchId, Seq)>; pub fn at_ancestor(&self, branch: BranchId, seq: Seq) -> Result<Snapshot>;       // M15-S4
    pub fn changes_from(&self, base: &Snapshot, table: TableId, columns: &[ColumnId]) -> Result<ChangeScan>;                      // M15-S4
}
impl Scan { pub fn next_batch(&mut self) -> Result<Option<Batch>>; }
pub struct CommitRequest { pub branch: BranchId, pub writes: WriteBatch, pub snapshot: Option<Seq> /* conflict check from here */, pub reads: Option<ReadSet> /* serializable */, pub conditions: Vec<Condition> /* set by the product itself */, pub client_conditions: Vec<Condition> /* need experimental.safe_retries */, pub idempotency: Option<IdemKey>, pub actor: Option<ActorTag> }
pub struct CommitInfo { pub seq: Seq, pub replayed: bool }
pub enum WriteOp { Put { table: TableId, row: Vec<Value> }, Delete { table: TableId, key: Vec<Value> } }
pub struct WriteBatch { pub ops: Vec<WriteOp>, pub schema_versions: BTreeMap<TableId, u32>, pub bases: Vec<(u32, Seq)> }
// schema_versions: no entry means the newest version; a branch on an older version must set it.
// bases (M12): from this op on, conflicts count from this seq; empty means CommitRequest.snapshot
impl Engine { pub fn bulk(&self, branch: BranchId) -> Result<BulkWriter>; }                   // M06-S11
impl BulkWriter { pub fn tag(&mut self, idempotency: Option<IdemKey>, actor: Option<ActorTag>) -> Result<()> /* before the first write, M08 */; pub fn write(&mut self, op: WriteOp) -> Result<()>; pub fn write_based(&mut self, op: WriteOp, base: Seq) -> Result<()> /* M12 */; pub fn refuse_duplicates(&mut self) /* M11, unique index builds */; pub fn commit(self, req: CommitRequest /* its writes are empty */) -> Result<CommitInfo>; pub fn abandon(self); }
```

- **`KeyRange` follows row key order.** On a descending key column `low` holds the greater value.
- **Filters are hints.** Rows that fail the filter may still come back, so the caller filters again. A filter on a column outside the key may skip reading values, never a block's keys: the block may hold the newest version of a row whose older version, elsewhere, still matches.
- **Columns added later.** A row written under a schema version without a column shows that column's `missing` value, or null.
- **Large commits.** `commit` refuses more than `buffer.max_commit_bytes` (4 MB at 64 MB of memory). Larger ones use `BulkWriter`: rows go to segments first, and one log record of type 4 makes them all visible at once. SQL switches to it by itself (M12-S2).

**Commit stages** (`commit/stages.rs`): an ordered list the commit path runs under the commit lock before the log append. One file each, in this order: `idempotency.rs` (M08), `conflict.rs` (M05), `conditions.rs` (M08), `serial.rs` (M12), `audit.rs` (M08). Idempotency runs first, or a replay would conflict with its own first run. M08-S3 adds two methods with empty defaults: `tap` sees every write and may add rows, also for bulk commits, and `prepare` reads before the lock is taken.

```rust
pub trait CommitStage: Send + Sync { fn name(&self) -> &'static str; fn check(&self, ctx: &mut CommitCtx) -> Result<StageOutcome>; }   // StageOutcome: Continue, AlreadyDone(CommitInfo)
```

### B6. Reading, cache and compaction (`crates/engine`, M06)

- **Bytes.** `docs/storage.md` fixes the index, filter, top and footer pages. M06 fills them and does not change them.
- **Two rounds.** Round 1: for every level, one 4 KB index page and one 4 KB filter page, all in parallel. Round 2: the one data block. `Snapshot::get` counts its rounds in `read_rounds`.
- **Index:** `index/page.rs` (4 KB pages of separator key, block offset, length) and `index/top.rs` (in memory, about 32 bytes per page). **Filters:** `filter.rs`, about 10 bits per key, hash of table, branch and key, 4 KB pages, never loaded as a whole.
- **Cache:** `cache.rs`, `Cache::get_or_load(id: PageId, load) -> Result<PageRef>`; it shrinks when the budget asks. Scans do not fill it, except from M21-S10 on when at least a tenth of the memory is unreserved.
- **Compaction:** `compaction/{picker,merge,limiter,retention,partition,task}.rs`. Size ratio 10. Two hooks let other milestones change its behaviour without editing it:

```rust
pub trait Retention: Send + Sync { fn keep(&self, table: TableId, branch: BranchId, versions: &[Seq], keep: &mut Vec<bool>) -> Result<()>;   // M06: newest only plus live snapshots. M07: fork points too
    fn may_drop_delete(&self, branch: BranchId) -> bool; }   // M07: false for every branch with a parent, or the parent's row would come back
// versions come newest first. A key with many versions comes in several calls; each starts with the last version of the call before, whose flag is ignored
pub trait Partition: Send + Sync { fn same_block(&self, a: &RowMeta, a_domain: DomainId, b_domain: DomainId) -> bool; }                        // M06: always true. M08: same domain only
```

### B7. Branches (`crates/engine/src/branch/`, M07)

```rust
impl Engine {
    pub fn create_branch(&self, name: &str, from: BranchId, at: Option<Seq>) -> Result<BranchId>;   // copies no table data
    pub fn drop_branch(&self, id: BranchId) -> Result<()>;
    pub fn fast_forward(&self, target: BranchId, source: BranchId) -> Result<Seq>;                   // Conflict when target moved since the fork. Writes the source's changes as one commit
    pub fn branch_id(&self, name: &str) -> Result<Option<BranchId>>;
    pub fn branches(&self) -> Result<Vec<BranchInfo>>;                                               // BranchInfo { id, name, parent, fork_seq, created_micros, own_bytes }
}
pub struct ListEntry { pub segment: SegmentId, pub branch: BranchId, pub max_seq: Seq }
```

- A branch points to the root of a persistent tree of `ListEntry`, grouped by level. The list is flat: a read never walks from branch to parent on disk.
- For each branch that wrote rows, one node lists the segments that hold them. A child uses its parent's node with its own cap, the fork point, and never copies it. Compaction keeps the same visible rows, so it edits a node once and every branch that shares it sees the new segment. It never rewrites one list per branch.
- The tree lives in memory. It is built from small branch pages inside each segment (block kind 40), so lists and files cannot disagree on disk.
- `drop_table_rows` frees a dropped or rewritten table on one branch with a manifest edit instead of one delete per row. Older snapshots and child branches still see the rows they could see before, compaction removes the rest, and it does not count as a move of the branch, so a later fast-forward still works. M07-S11 gives the space back.
- Dropping the parent of a live branch is allowed. The parent's rows stay until no branch, snapshot or backup can reach them.
- `branch.max_buffer_ancestors` (default 8) limits how many ancestors a write buffer lookup checks.

### B8. Encryption, safe retries and audit (`crates/engine`, M08)

- `experimental.safe_retries` gates idempotency keys and conditions set by a client. Conditions the product sets itself, such as the SQL layer's check of a table's catalog row, always work.
- Library: `aws-lc-rs` (also used by TLS in M12). AES-256-GCM and HKDF-SHA-256. No other cryptography crate.
- Each domain has a random 256-bit key, wrapped by a master key from a `KeyProvider`. Each file gets its own key: `HKDF(domain key, random 16-byte salt in the file header, purpose)`. Nonces are counters inside one file, so a nonce never repeats under a key.
- The switch `experimental.encryption` only allows encryption. A database is encrypted when it was created with `encryption.enabled = true` and a master key source.
- `TableSchema.domain_column` is the first key column, not null, of type Text, Uuid, I32 or I64. Its value as text is the domain's name. Domain 1 is the database's own, for tables without such a column.
- `keys/keyring` is never part of a backup. Destroying a key records "started" in the manifest, rewrites the keyring without the key under a new wrapping key, removes the old file, then records "destroyed". A crash in between is finished at the next open.
- After that, a key or range inside the domain gives `KeyDestroyed`. A wider scan leaves those rows out, like deleted rows. A key that is missing without a recorded destruction is always an error.

```rust
pub trait KeyProvider: Send + Sync { fn wrap(&self, key: &[u8; 32]) -> Result<Vec<u8>>; fn unwrap(&self, wrapped: &[u8]) -> Result<Zeroizing<[u8; 32]>>; }
impl Engine { pub fn create_domain(&self, name: &str) -> Result<DomainId>; pub fn destroy_domain(&self, id: DomainId) -> Result<()>; pub fn domains(&self) -> Result<Vec<DomainInfo>>; pub fn rotate_domain(&self, id: DomainId) -> Result<KeyId>; }
pub struct IdemKey(pub [u8; 16]);                         // plus a hash of the request: the same key with other writes is InvalidArgument
pub enum Condition { RowExists { table, key }, RowAbsent { table, key }, RowUnchangedSince { table, key, seq } }
pub struct ActorTag { pub actor: Box<str>, pub run: Option<Box<str>> }     // at most 128 bytes each
impl Engine { pub fn changes_by_run(&self, branch: BranchId, run: &str) -> Result<Scan>; }
```

### B9. SQL core (`crates/sql`, M10 and M11)

The SQL dialect and behaviour follow PostgreSQL 18. `parse/` turns the chosen library's tree into our own `ast`, so only that folder knows the library.

```rust
impl Database { pub fn open(env: Env, settings: Settings) -> Result<Arc<Database>>; pub fn session(self: &Arc<Self>, who: SessionAuth) -> Result<Session>; }
impl Session {
    pub fn execute(&mut self, sql: &str) -> Result<Vec<QueryResult>>;                                // simple query: several statements
    pub fn prepare(&mut self, sql: &str, params: &[Option<PgType>]) -> Result<Prepared>;             // Prepared { params, columns, plan }
    pub fn run(&mut self, p: &Prepared, args: &[Value], sink: &mut dyn RowSink) -> Result<CommandTag>;
    pub fn bind_portal(&mut self, p: &Prepared, args: &[Value]) -> Result<PortalId>;                 // M12, with sync, status and set_branch
    pub fn fetch(&mut self, portal: PortalId, max_rows: usize) -> Result<Fetched>;                   // Fetched: Rows, Done, Wait(LockTicket)
    pub fn cancel_handle(&self) -> CancelHandle;
}
pub trait Operator: Send { fn open(&mut self, cx: &ExecCtx) -> Result<()>; fn next(&mut self, cx: &ExecCtx) -> Result<Option<Batch>>; fn close(&mut self, cx: &ExecCtx); }
pub struct ExecCtx { pub snapshot: ReadView /* has Snapshot's methods; from M12 it also shows the transaction's own writes and records reads */, pub memory: Arc<Budget>, pub writes: Arc<dyn WriteSink>, pub eval: EvalCtx, pub params: Vec<Value>, pub budget: Reservation, pub spill: SpillDir, pub cancel: CancelHandle, pub env: Env, pub who: SessionAuth }
```

- `LogicalPlan` (`plan/logical.rs`) and `PhysicalPlan` (`plan/physical.rs`) are separate enums. A physical step carries `Place::Cpu` or `Place::Gpu` (M21).
- **The catalog is stored in engine tables** (ids 20 to 49) in the same branch as the data. A schema change on a branch is therefore local to it, transactional, and carried by backup and fast-forward.
- **Every change to a table,** an index or a constraint included, rewrites its row in catalog table 22. Writers set a condition on that row, so a concurrent `DROP` or `ALTER` is caught.
- **Secondary indexes** are engine tables. Not unique: indexed columns, then primary key. Unique: the key is the indexed columns plus a tie column that is filled only when an indexed column is null, and the primary key is a value; otherwise two sessions could both insert the same value. On a table with a domain column the index must start with that column, and a `UNIQUE` index without it is refused, because one index page never mixes domains. **Views** store their SQL text and owner.
- Text compares by bytes (`C` collation). Any other collation is `NotSupported`.
- Every operator that holds rows spills to `tmp/` when the budget refuses, and checks `cancel` at least once per batch.

### B10. Transactions (`crates/sql/src/txn/`, M12)

- Optimistic: writes stay in a private write set (spilled when large, then committed through `BulkWriter`) until commit. First commit wins; the loser gets SQLSTATE `40001`.
- `READ COMMITTED` (default): a new snapshot per statement. A write conflict inside one statement reruns that statement on a new snapshot, at most 10 times.
- `REPEATABLE READ`: one snapshot. `SERIALIZABLE`: also sends the keys and ranges it read as `CommitRequest.reads`, checked by `commit/serial.rs`.
- `UPDATE`, `DELETE` and `INSERT` take locks in the same table as `FOR UPDATE`, and schema changes lock the tables they alter, so a second writer waits as in PostgreSQL. The commit check stays the last word. Background work that moves index entries passes its own base per operation, so it never makes a user's transaction fail. At `READ COMMITTED` each statement passes its own snapshot in `WriteBatch.bases`.
- `SELECT ... FOR UPDATE`, `FOR SHARE`, `SKIP LOCKED` and `NOWAIT` use an in-memory lock table with deadlock detection. Savepoints are nested write sets.
- A connection chooses a branch with the database name (`mydb@feature`) or `SET branch = 'feature'`. Branch functions: `branch_create(name, from)`, `branch_drop(name)`, `branch_fast_forward(target, source)`, `branch_list()`; M15 adds `branch_diff`, `branch_schema_diff` and `branch_merge`, each with `(target, source, ...)`.
- **Retries and audit from SQL** (M12-S10): `SET LOCAL commit.idempotency_key = '<uuid>'`, `SET commit.actor`, `SET commit.run`.
- **Run history and tenants from SQL** (M13-S10): `run_changes(run)`, `CREATE TABLE ... WITH (domain_column = <column>)`, `domain_create(name)`, `domain_destroy(name)`, `domain_list()`.

### B11. Server and sign-in (`crates/server`, M12)

- Our own protocol code (`proto/`), fuzzed. One `tokio` thread handles sockets. A fixed pool of worker threads (default: the number of cores, at least 4 and at most 8, 512 KB stacks) runs queries. A worker never waits for a client or a row lock. Each connection reserves memory from `Connections`; when none is left, a new client gets `53300`.
- TLS through `rustls` with `aws-lc-rs`. Password sign-in is SCRAM-SHA-256 only. The server listens on `127.0.0.1` unless told otherwise, and refuses to listen elsewhere without TLS unless `server.allow_insecure = true`.
- Roles, memberships and passwords are read from and written to `main` only. Privileges on objects are stored per branch. `SessionAuth { role: RoleId, superuser: bool, bypass_rls: bool }`.

### B12. System tables and compatibility (`crates/sql/src/syscat/`, M13)

`pg_catalog`, `information_schema` and `sys` (M16) are virtual tables built from the catalog, one file per group, through one registry (`syscat/defs.rs` and `scan.rs`, M13-S1). `compat/<suite>/` holds a pinned suite with a `run.sh` that starts the server on a free port and exits non-zero on any failure. Each suite keeps its gaps in `compat/<suite>/gaps.toml` (test, SQLSTATE, text, reason); `compat/known-gaps.md` is generated from them. A silent wrong answer is never a "known gap".

### B13. Backup and restore (`crates/engine/src/backup/`, M14)

```rust
pub fn backup(engine: &Engine, to: &dyn BackupStore, base: Option<BackupId>) -> Result<BackupInfo>;       // consistent at one sequence number, writers keep running
pub fn restore(env: &Env, from: &dyn BackupStore, id: BackupId, to: RestorePoint) -> Result<RestoreReport>;   // RestorePoint: End, Seq(Seq), Time(i64)
pub trait BackupStore: Send + Sync { fn put(&self, name: &str, data: &mut dyn std::io::Read) -> Result<()>; fn get(&self, name: &str) -> Result<Box<dyn std::io::Read>>; fn list(&self, prefix: &str) -> Result<Vec<String>>; fn remove(&self, name: &str) -> Result<()>; fn exclusive(&self) -> Result<Box<dyn Send + Sync>>; }
pub fn verify(store: &dyn BackupStore, id: BackupId) -> Result<VerifyReport>; pub fn prune(store: &dyn BackupStore, keep: Keep, dry_run: bool) -> Result<PruneReport>;
```

`docs/backup.md` fixes the bytes. Point-in-time restore replays archived log files and the notes in them (B4). A running server locks its data folder, so an online backup starts through SQL: `backup_start(kind)`, `backup_status()`, `backup_cancel()`, `backup_list()`. A backup never holds the keyring and says so in its report. `restore` refuses a folder that is not empty.

### B14. Row security, diff and merge (`crates/sql`, M15)

- `rls/`: policies in the catalog. The planner adds the policy filter below every user filter, and a user function that could leak never runs before it. Any statement the planner cannot protect is refused.
- `merge/`: `diff(base, ours, theirs, table)` streams changed rows and skips shared segments. "Ours" is the target, "theirs" the source. A merge starts from the last common state, applies non-conflicting changes in one commit, and writes nothing when any conflict exists. When that common state is no longer kept, the merge is refused (55000). A merge moves rows, never schema. Every merge and every SQL fast-forward leaves a note in table 66. Conflicts come back as rows: table, key, base, ours, theirs.

### B15. Operations (`crates/cli`, `crates/server`, M16)

`offshootdb check <dir>` reads every checksum, key order, branch list and index entry, and never writes. `offshootdb salvage <damaged> --to <new>` copies what is readable and never changes the damaged folder. A running server is checked through SQL: `check_start(kind)`, `check_status()`, `check_problems()`, `check_cancel()`. `offshootdb upgrade <dir>` is the only thing that changes a format version in place. `sys.*` views show metrics, sessions, branches, compaction and settings. `settings_reload()` applies changed settings. `/metrics`, `/healthz` and `/healthz/ready` are on a separate port, off by default; `/healthz` stays 200 on a full disk, or a watchdog would restart the database again and again.

### B16. Vectors (`crates/search/src/vector/`, M18)

Types `vector(n)`, `halfvec(n)` and `bit(n)`; operators `<->` (L2), `<#>` (negative inner product), `<=>` (cosine), `<+>` (L1), as in pgvector. `CREATE INDEX ... USING ivfflat` and `USING hnsw` are both accepted and both build our clustered index, with a notice. Each index is three engine tables: centres, 1-bit codes by cluster, and refinement vectors by row key, each naming its cluster. On a table with a domain column all three start with that column, so every domain has its own centres, codes and vectors. `docs/vectors.md` fixes the bytes.

```rust
pub struct SearchParams { pub k: usize, pub probes: u32 /* 64 */, pub rerank: u32 /* 400 */, pub max_distance: Option<f64> }
pub fn search_outcome(snap: &Snapshot, index: &VectorIndex, query: &[f32], params: &SearchParams, filter: Option<&dyn RowFilter>) -> Result<SearchOutcome>;   // { hits, complete, stats }; not complete: the caller searches exactly
pub fn search(snap: &Snapshot, index: &VectorIndex, query: &[f32], params: &SearchParams, filter: Option<&dyn RowFilter>) -> Result<Vec<Hit>>;   // Hit { key, distance }; exact distances
```

### B17. Full-text (`crates/search/src/text/`, M19)

Types `tsvector` and `tsquery`, the `@@` operator, `to_tsvector`, `plainto_tsquery`, `websearch_to_tsquery`, `ts_rank`, and our `bm25(...)`. `USING gin` builds an inverted index on a `tsvector`: five engine tables (groups by term, bodies, fresh words of waiting documents, documents by row key, numbers by document). Writers only touch the small ones and one background task packs, so two sessions that insert the same word never conflict. `docs/full-text.md` fixes the bytes.

- `bm25([weights,] vector, query)` counts documents under the same snapshot and row security as the query, so hidden documents change no score.
- `ORDER BY hybrid_rank(distance, score [, vector_weight, text_weight]) DESC LIMIT n` combines a vector list and a text list by reciprocal rank fusion with the constant 60. Row filters are applied before ranking, never after `LIMIT`.
- `ts_headline`, `ts_rank_cd`, own text search configurations, and `gin` on arrays, JSON or trigrams are `NotSupported`.

### B18. GPU (`crates/gpu`, M21)

A separate library loaded with `libloading` when `experimental.gpu` is on and a device exists. It talks through one versioned C table of functions (`crates/gpu/src/abi.rs`). An error, a lost device or a full device memory makes the step run again on the CPU. The session setting `gpu.mode` is `off`, `auto` or `force`. The view `sys.gpu` shows the device and its state, and `gpu_steps_total`, `gpu_steps_rerun_total`, `gpu_steps_declined_total` and `gpu_steps_busy_total` count steps. Nothing leaves a GPU step before it is complete, and no SQL error ever comes from the card: the CPU runs the step again. A mock device (`crates/gpu/src/mock/`, faults through `GPU_TEST_FAULTS`) can plant a wrong result, run out of memory, vanish and charge transfer time, so everything but speed is tested without a GPU. Results must equal the CPU's exactly, except sums of floats, where the documented tolerance applies.

### B21. Reserved ids

A milestone uses only ids in its own block, so parallel branches never clash. An id is never reused. Log records and manifest edits share one column: the lower half of a block is for log records, the upper half for manifest edits, so one number never means two things.

| Milestone | Encoding ids | Block kinds | Log records and manifest edits | Engine table ids | Error codes |
|---|---|---|---|---|---|
| M01, M03 | 1 to 63 | 1 to 15 | none | none | 100 to 399 |
| M05 | none | 16 to 31 | 1 to 31 | 1 to 9 | 500 to 599 |
| M06 | none | 32 to 39 | 32 to 39 | none | 600 to 699 |
| M07 | none | 40 to 47 | 40 to 55 | 10 to 14 | 700 to 799 |
| M08 | none | 48 to 55 | 56 to 71 | 15 to 19 | 800 to 899 |
| M10, M11 | none | none | 72 to 87 | 20 to 39 and 50 to 59 | 1000 to 1199 |
| M12 | none | none | 88 to 95 | 60 to 64 | 1200 to 1299 |
| M13 | none | none | none | 40 to 49 | 1300 to 1399 |
| M14 | none | 56 to 63 | 96 to 103 | none | 1400 to 1499 |
| M15 | none | none | none | 65 to 69 | 1500 to 1599 |
| M16 | none | none | 104 to 111 | 70 to 79 | 1600 to 1699 |
| M18 | 64 to 79 | 64 to 71 | none | 80 to 89 | 1800 to 1899 |
| M19 | 80 to 95 | 72 to 79 | none | 90 to 99 | 1900 to 1999 |
| M21 | none | none | none | none | 2100 to 2199 |
| M27 (planned in M23) | none | none | 112 to 119 | 100 to 109 | 2700 to 2799 |
| M28 (planned in M23) | none | none | none | 110 to 119 | 2800 to 2899 |
| M29 (planned in M24) | none | 80 to 87 | 120 to 127 | none | 2900 to 2999 |
| M30 (planned in M25) | none | none | none | 120 to 129 | 3000 to 3099 |
| M33 (planned in M32) | none | none | 128 to 135 | 130 to 139 | 3300 to 3399 |

User tables start at id 1,000. SQL clients see PostgreSQL's SQLSTATE codes; the numbers above are for logs and support.

### B22. Experimental switches

| Switch | Milestone | Turned on by default after |
|---|---|---|
| `experimental.branches` | M07 | Gate 2 |
| `experimental.encryption`, `experimental.safe_retries`, `experimental.audit` | M08 | Gate 2 |
| `experimental.server` | M12 | Gate 3 |
| `experimental.serializable` | M12 | Gate 3 |
| `experimental.backup` | M14 | Gate 3 |
| `experimental.row_security`, `experimental.branch_merge` | M15 | Gate 3 |
| `experimental.vectors` | M18 | Gate 4 |
| `experimental.full_text` | M19 | Gate 4 |
| `experimental.gpu` | M21 | Never by default; the owner decides after Gate 5 |
| `experimental.change_feed`, `experimental.live_views`, `experimental.object_tier`, `experimental.graph` | M27 to M30 | Set by their own plans, and added by their own scaffolds |
| `experimental.live_branches` | M33 | Set by its own plan (M32), and added by its own scaffold |

Every switch of M07 to M21 is listed from M01 on with a `built` flag in `crates/base/src/settings/experimental.rs`, which each milestone's scaffold flips. Turning on one that is not built yet is `NotSupported`. A switched-off feature returns `NotSupported` and names the switch. It is never silently ignored: with `experimental.row_security` off, `ENABLE ROW LEVEL SECURITY` is an error. A database that already uses a feature refuses to open with its switch off. Merge notes (table 66) are the exception, because an ordinary fast-forward writes them too.

### B23. Allowed dependencies

Versions are the newest on 23 December 2026. The scaffold that adds a crate pins the newest compatible version on its own day.

| Crate | Used by | Licence |
|---|---|---|
| `io-uring` 0.7, `rustix` 1.1 | `env` | MIT or Apache-2.0 |
| `zstd` 0.14 | `format` | BSD-3-Clause |
| `crc32c` 0.6 | `kernels` | MIT or Apache-2.0 |
| `aws-lc-rs` 1.20, `zeroize` 1.9 | `engine`, `server` | ISC and Apache-2.0; Apache-2.0 or MIT |
| `rustls` 0.23, `tokio` 1.55 | `server` | Apache-2.0, ISC or MIT; MIT |
| `sqlparser` 0.64 or `pg_query` 18.1 | `sql` (owner decides, M10-S2) | Apache-2.0; MIT, with PostgreSQL's own licence for the bundled C code |
| `serde` 1, `toml` 1, `thiserror` 2, `tracing` 0.1 | `base` | MIT or Apache-2.0; MIT |
| `clap` 4 | `cli`, `xtask`, `bench` | MIT or Apache-2.0 |
| `jiff-tzdb` 1 (time zone data) and `regex` 1 (the `~` operators) | `sql`, if the owner agrees in M10-S2 | MIT or Unlicense; MIT or Apache-2.0 |
| `rust-stemmers` 1.2, `unicode-segmentation` 1.14 | `search` | MIT and BSD-3-Clause; MIT or Apache-2.0 |
| `libloading` 0.9 | `gpu` (safe client) | ISC |
| CUDA toolkit: static runtime, Thrust, CUB, libcu++ | the separate GPU library only, never the main program | as recorded in M21-S2 |
| PostgreSQL 18's stop word lists (data) | `search`, if the owner agrees in M19-S2 | PostgreSQL Licence |
| Tests and tools only: `proptest`, `criterion`, `loom`, `libfuzzer-sys`, `rand_chacha`, `sqllogictest`, `cargo-deny`, `cargo-fuzz` | | permissive |
| Benchmarks only: `rocksdb`, `rusqlite`, `duckdb`, `parquet`, `postgres` | `bench` | permissive |
| Benchmarks only, if the owner agrees in M02-S8: `serde_json`, `arrow-array`, `arrow-buffer`, `arrow-schema`, `aws-lc-rs` (dataset checksums) | `bench` | permissive |
| Separate programs on the machine of a window (A12), never linked, if the owner agrees in M17-S1 and M20-S1: ClickHouse, Valkey or Redis, LMDB, Dolt, Doltgres, Neon (hosted), pgvector | | the owner checks each |

Anything else needs the owner's yes first, with its purpose, licence and size.

### B24. Waits outside a milestone's own "Depends on"

| Slice | Waits for | Uses |
|---|---|---|
| M02-S2 | M01-S2 | The workspace, `crates/bench`, `Batch` |
| M02-S5 | M01-S3 | Key encoding |
| M02-S9 | M01-S7 | `cargo xtask lab`, `cargo xtask nightly` |
| M02-S1 | M04-S2, M04-S3, M04-S4, M04-S5 | Everything window 1 runs, so the server is rented once |
| M03-S3 | M01-S7 | `xtask check`, fuzz workspace |
| M04-S1 | M02-S2, M02-S5, M02-S6 | Records, rivals, measuring. Not the signature of M02-S7 |
| M04-S3 | M02-S4 | Manifests of the approved datasets |
| M04-S6 | M02-S7 | Signed rivals, before any number of Gate 1 counts |
| M15-S3 | M13-S9 | Write paths of `RETURNING` and `ON CONFLICT` |
| M15-S6 | M13-S2, M13-S3, M13-S10 | Rows of `pg_policy`, `pg_get_expr`, the visibility hook of `run_changes` |
| M16-S1 | M13-S1 | Virtual tables |
| M16-S2 | M13-S2 | `pg_stat_activity` |

### B25. Assumptions and changes to the spec

1. **Name.** OffshootDB is final (owner, 23 December 2026). The rule of spec 8.2 that the name never goes on disk or over the network stays.
2. **Row order.** Spec 6.2 sorts the write buffer by branch, key and sequence number. Here the table id comes first, because a block holds the columns of one table. Many small branches then share a block.
3. **Decisions** go in `docs/decisions/<slice>.md`, not one `docs/decisions.md`, so parallel slices never edit the same file.
4. **More than three crates** exist in milestone 1, because spec section 10 wants replaceable disk, time and randomness from day one.
5. **Fuzzing uses nightly Rust.** Everything shipped builds on stable.
6. **PostgreSQL 18** is the version whose behaviour we match.
7. **Added to the spec:** TLS, SCRAM sign-in, roles and grants (M12); integrity checker, metrics, upgrades and packaging (M16).
8. **A block body is encrypted whole,** so a point read decrypts one block of about 64 KB. M08 measures the cost.
9. **Lab machine:** a rented x86_64 Linux server with local NVMe, only in the windows of A12 (owner, 24 December 2026). An NVIDIA machine is rented twice, in M21-S11 and M22-S3, each time after the tests with the mock have passed, and a virtual machine near Neon's region for some hours in M17-S6. Building stops while a gate is open, as spec section 9 asks. No slice of the next phase starts early.
10. **BranchBench:** the address in spec section 9 now holds the benchmark's second version. Gate 3 means commit `22dda59ca82da43dc56a2461568fd52a914523a2`. The repository showed no licence on 23 December 2026, so the owner asks its authors for permission first.
11. **Added to the spec:** realtime for apps and live branches (owner, 24 December 2026). M32 plans them at the end of phase 6, and M33 and M34 build them. No other milestone moves.
12. **Public repository:** public since 26 December 2026 (owner). Spec section 13 had it private until milestone 2 passes its gate.

## Part C. Rules every slice follows

**C1. On-disk bytes.** Only a milestone's design slice and scaffold define new on-disk structures. `docs/format.md`, `docs/storage.md`, `docs/encryption.md` and `docs/backup.md` are signed by the owner. A later milestone may add a section for its own reserved ids (M07 and M14 do); the owner's Red-tier merge signs it. After Gate 2, every released version of every structure stays readable for good.

**C2. Hot files.** Inside a milestone only the scaffold slice or the one wiring slice in the last stage may touch these: `Cargo.toml` (root and crates), `Cargo.lock`, `crates/*/src/lib.rs`, any `mod.rs`, `crates/base/src/settings/mod.rs`, `crates/base/src/ids.rs`, `crates/base/src/error.rs`, `fuzz/Cargo.toml`, `deny.toml`, `clippy.toml`, `.github/workflows/*`, `xtask/src/main.rs`, `CLAUDE.md`, and the signed documents. The scaffold therefore also adds the milestone's dependencies, settings, error codes, fuzz targets, benchmark entries and empty modules. Two milestones that run side by side may both add a line to one of them. Keep both lines.

**C3. Milestone shape.** A design slice and an owner sign-off when new bytes or a big choice are involved, then one scaffold slice, then stages of parallel slices that each fill only files they own, then at most one wiring slice, then owner work. Two slices in one stage never list the same file.

**C4. Three kinds of slice.** **Build:** a Claude session writes code and its tests. **Owner:** a person does the checklist; the prompt only records the result. **Gate:** an Owner slice whose checklist is a measured run in a rental window (A12) and a decision to go on or stop.

**C5. Merge tiers.** **Green:** CI is enough. **Amber:** the owner skims the diff. **Red:** the owner reads the diff and its tests before merging. Red covers durability, on-disk bytes, recovery, encryption, isolation, sign-in, row security and anything that deletes data. Each slice's Impact names its tier.

**C6. Hard limits in code.** No acknowledged commit is lost for speed. No lossy compression of a stored value unless its declared type is lossy. No plaintext of an encrypted domain in any file, including statistics, dictionaries, spill files and error messages. No query answer that ignores the snapshot, the branch or row security. No result that differs between the CPU and GPU paths beyond B18. A gate, a dataset or a rival's settings never change to make a result pass.
