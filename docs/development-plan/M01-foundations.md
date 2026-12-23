# M01 · Foundations

**Goal:** Create the repository, the workspace and the shared interfaces, and build the safety net every later slice leans on: a simulated disk that crashes, a test kit, developer commands and CI. It ends by planting bugs on purpose and seeing each one caught.<br>
**Phase:** 1, block format and compression benchmark<br>
**Depends on:** nothing<br>
**Spec:** sections 6.1, 7, 8, 10 and 14; contracts A1 to A11, B1 and B2<br>
**Switches:** none. The settings code for all `experimental.*` switches is built here.<br>
**Reserved ids:** error codes 100 to 399, shared with M03<br>
**Goes live when:** it is merged. Nothing here is a product feature.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M01-S1 | Create the repository and install the tools | Owner | 1 | none |
| M01-S2 | Scaffold: workspace, crates, interfaces | Build | 2 | M01-S1 |
| M01-S3 | Key encoding and numeric bytes | Build | 3 | M01-S2 |
| M01-S4 | Real disk, clock, randomness and tasks | Build | 3 | M01-S2 |
| M01-S5 | Simulator | Build | 3 | M01-S2 |
| M01-S6 | Test kit | Build | 3 | M01-S2 |
| M01-S7 | Developer commands and CI | Build | 3 | M01-S2 |
| M01-S9 | Settings, memory budget and metrics | Build | 3 | M01-S2 |
| M01-S8 | Prove the safety net catches planted bugs | Build | 4 | M01-S3, M01-S4, M01-S5, M01-S6, M01-S7, M01-S9 |

## M01-S1 Create the repository and install the tools

- **Kind:** Owner
- **Category:** Owner set-up and decisions
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `.gitignore`
- Add: `LICENSE.md`
- Add: `docs/decisions/README.md`
- Add: `docs/decisions/M01-S1.md`

### How

1. Install Rust, a dated nightly for fuzzing, and a small Linux virtual machine.
2. Make the folder a git repository and push it to a private GitHub repository.
3. Protect `main`, and decide how much CI may cost each month.
4. Fetch the official licence text and settle who holds the copyright.
5. Paste the prompt. It records your answers and puts the licence file in place.

### Why

Every later session works in a branch of this repository and runs these tools. Without the Linux machine, `io_uring` and the 64 MB limit cannot be tried on a Mac at all.

### Impact

The repository exists, `main` accepts only pull requests, and the tool versions are written down. It unblocks M01-S2. Amber tier: it places the licence file, so read that diff.

### Owner checklist

- [ ] Install Rust: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`, open a new terminal, then `rustup update stable && rustc --version`. Expect 1.100 or later. Note the exact version.
- [ ] Install a dated nightly, a few days old: `rustup toolchain install nightly-2026-12-20 --component miri,rust-src,rustfmt`. If a component is missing on that day, take the day before. Note the date that worked.
- [ ] Install the checking tools: `cargo install --locked cargo-deny cargo-fuzz`. Note both versions.
- [ ] Install Lima: `brew install lima`. From the repository root, create the machine with the parent folder writable, so later worktrees are visible in it: `limactl create --name=dev --cpus=4 --memory=6 --disk=60 --mount="$(dirname "$PWD")":w template:ubuntu-24.04`, then `limactl start dev`.
- [ ] Check it: `limactl shell dev uname -rm` shows kernel 6.1 or later and `aarch64`; `limactl shell dev stat -fc %T /sys/fs/cgroup` prints `cgroup2fs`; `limactl shell dev sysctl kernel.io_uring_disabled` prints 0.
- [ ] Install compilers inside it: `limactl shell dev bash -lc 'sudo apt-get update && sudo apt-get install -y build-essential pkg-config git curl && curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y'`.
- [ ] Before the first commit, set the name and address git will record. The history becomes public one day, so GitHub's noreply address is the safer choice: `git config --global user.email` shows the current one.
- [ ] Create `.gitignore` with the four lines `/target/`, `/fuzz/target/`, `.DS_Store` and `__pycache__/`. Then `git init -b main && git add -A && git status`. Expect only the spec, the plan and `.gitignore`. Commit.
- [ ] Create the private repository: `gh repo create offshootdb/offshootdb --private --source . --push`. Then `gh repo view offshootdb/offshootdb --json visibility` must print `PRIVATE`.
- [ ] Protect `main`: `gh api -X PUT repos/offshootdb/offshootdb/branches/main/protection -F "required_pull_request_reviews[required_approving_review_count]=0" -F enforce_admins=true -F required_status_checks=null -F restrictions=null`. If GitHub refuses and asks for an upgrade, the organisation's plan does not protect private repositories: upgrade it, or note that you will merge by discipline until it is upgraded. The green CI rule is added after M01-S7 merges (see the milestone check).
- [ ] In the organisation settings, require two-factor sign-in and set a monthly spending limit for Actions. On 23 December 2026 GitHub listed 0.006 dollars a minute for Linux x64, 0.005 for Linux arm64 and 0.062 for macOS, so macOS is most of the bill. Check the current page, then decide the limit, whether macOS runs on every pull request (the contracts say yes), and whether the nightly run is on from the start.
- [ ] Download the licence text into the repository root: `curl -fsSL https://raw.githubusercontent.com/spdx/license-list-data/main/text/FSL-1.1-ALv2.txt -o licence-source.txt`. Compare it by eye with https://spdx.org/licenses/FSL-1.1-ALv2.html, then run `shasum -a 256 licence-source.txt` and note the result.
- [ ] Decide who holds the copyright (you or a company). Ask your lawyer to confirm the text, the holder and the year. A "not yet" is fine while the repository is private. It must be a yes before it goes public.
- [ ] Create a branch for this slice (`git switch -c m01-s1`), fill in the blanks below and paste the prompt. Delete `licence-source.txt` when the session is done.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S1 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A10, A11 and C4; DATABASE_SPEC.md 8.1 and 8.2; licence-source.txt in the repository root (the text the owner downloaded).

Results from the owner (fill in before pasting):
- Date: ____
- Owner's GitHub login: ____
- Stable Rust version (exact, for example 1.100.1): ____
- Nightly date (nightly-YYYY-MM-DD): ____
- cargo-deny version: ____
- cargo-fuzz version: ____
- Lima machine name, Ubuntu version, kernel version: ____
- cgroup v2 confirmed (yes or no): ____
- io_uring allowed in the machine (yes or no): ____
- Repository address and visibility: ____
- main is protected (yes, or no with the reason): ____
- Actions spending limit per month: ____
- macOS CI on every pull request (yes or no): ____
- Nightly run on from the start (yes or no): ____
- SHA-256 of licence-source.txt: ____
- Address the licence text came from: ____
- Copyright holder, exactly as it must appear: ____
- Copyright year: ____
- Lawyer confirmed text, holder and year (yes with the date, or not yet): ____

Goal: Record what the owner set up and decided, and put the official licence text in place without writing a word of it yourself.

If any blank above is still empty, stop and ask for it. Never fill one in, guess it or read it from the machine instead.

Files:
  - Add .gitignore
  - Add LICENSE.md
  - Add docs/decisions/README.md
  - Add docs/decisions/M01-S1.md

Steps:
1. .gitignore: the owner normally created it already. Make sure it holds /target/, /fuzz/target/, .DS_Store and __pycache__/, one per line. Add only what is missing.
2. LICENSE.md: compute the SHA-256 of licence-source.txt. If it differs from the value above, stop. Otherwise copy the file with cp, then replace only the two placeholders in its one copyright line, the year and the licensor name, with the values above. Show the output of diff between the two files. Exactly one line may differ. Never write, reword, reformat, shorten or complete licence text, and do not take the text from memory.
3. docs/decisions/README.md, under 60 lines: what a decision file is; one file per slice named after the slice; the headings every file uses (Decision, Reason, Rejected, Source, Decided by, Date); that an owner sign-off uses the same headings plus the owner's GitHub login; that a later change adds a new dated section and never edits an old one; that nobody writes secrets, addresses of machines, account data or measured numbers without the command that produced them. Add one short example that is clearly marked as an example.
4. docs/decisions/M01-S1.md in that format, one section each for: tools and versions; Linux machine; repository and protection; CI budget; licence and copyright holder. Copy the values as given. Where the lawyer answered "not yet" or main is not protected, write it under a heading "Open" with the sentence: the repository must not become public while this is open.

Check: none (documents only)

Do not build: any Rust file, Cargo.toml, toolchain file or workflow (M01-S2 and M01-S7). Do not change repository settings, and do not commit licence-source.txt. Change nothing else.

Done when: the four files exist, the diff of the licence shows one changed line, every value in M01-S1.md matches the block above, and each open point is listed under "Open".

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

## M01-S2 Scaffold: workspace, crates, interfaces

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 2
- **Runs after:** M01-S1

### Files

- Add: `Cargo.toml`
- Add: `Cargo.lock`
- Add: `rust-toolchain.toml`
- Add: `deny.toml`
- Add: `clippy.toml`
- Add: `.cargo/config.toml`
- Add: `CLAUDE.md`
- Add: `crates/base/Cargo.toml`
- Add: `crates/base/src/lib.rs`
- Add: `crates/base/src/error.rs`
- Add: `crates/base/src/ids.rs`
- Add: `crates/base/src/branding.rs`
- Add: `crates/base/src/types.rs`
- Add: `crates/base/src/batch.rs`
- Add: `crates/base/src/bitmap.rs`
- Add: `crates/base/src/sync.rs`
- Add: `crates/base/src/numeric.rs`
- Add: `crates/base/src/keyenc.rs`
- Add: `crates/base/src/budget.rs`
- Add: `crates/base/src/metrics.rs`
- Add: `crates/base/src/fuzz.rs`
- Add: `crates/base/src/settings/mod.rs`
- Add: `crates/base/src/settings/load.rs`
- Add: `crates/base/src/settings/memory.rs`
- Add: `crates/base/src/settings/experimental.rs`
- Add: `crates/env/Cargo.toml`
- Add: `crates/env/src/lib.rs`
- Add: `crates/env/src/path.rs`
- Add: `crates/env/src/buf.rs`
- Add: `crates/env/src/across.rs`
- Add: `crates/env/src/settings_file.rs`
- Add: `crates/env/src/real/mod.rs`
- Add: `crates/env/src/real/open.rs`
- Add: `crates/env/src/real/disk_pread.rs`
- Add: `crates/env/src/real/disk_uring.rs`
- Add: `crates/env/src/real/clock.rs`
- Add: `crates/env/src/real/rng.rs`
- Add: `crates/env/src/real/tasks.rs`
- Add: `crates/env/src/sim/mod.rs`
- Add: `crates/env/src/sim/core.rs`
- Add: `crates/env/src/sim/disk.rs`
- Add: `crates/env/src/sim/tasks.rs`
- Add: `crates/env/src/sim/faults.rs`
- Add: `crates/kernels/Cargo.toml`
- Add: `crates/kernels/src/lib.rs`
- Add: `crates/format/Cargo.toml`
- Add: `crates/format/src/lib.rs`
- Add: `crates/datagen/Cargo.toml`
- Add: `crates/datagen/src/lib.rs`
- Add: `crates/bench/Cargo.toml`
- Add: `crates/bench/src/lib.rs`
- Add: `crates/testkit/Cargo.toml`
- Add: `crates/testkit/src/lib.rs`
- Add: `crates/testkit/src/seeds.rs`
- Add: `crates/testkit/src/model.rs`
- Add: `crates/testkit/src/golden.rs`
- Add: `crates/testkit/src/alloc.rs`
- Add: `crates/testkit/src/generate.rs`
- Add: `crates/testkit/src/fuzzrun.rs`
- Add: `xtask/Cargo.toml`
- Add: `xtask/src/main.rs`
- Add: `xtask/src/check.rs`
- Add: `xtask/src/sim.rs`
- Add: `xtask/src/fuzz.rs`
- Add: `xtask/src/bench.rs`
- Add: `xtask/src/golden.rs`
- Add: `xtask/src/linux.rs`
- Add: `xtask/src/mem64.rs`
- Add: `xtask/src/name.rs`
- Add: `xtask/src/plan.rs`
- Add: `xtask/src/lab.rs`
- Add: `fuzz/Cargo.toml`
- Add: `fuzz/Cargo.lock`
- Add: `fuzz/rust-toolchain.toml`
- Add: `fuzz/fuzz_targets/key_decode.rs`
- Add: `fuzz/fuzz_targets/settings_parse.rs`

### How

1. Set up the workspace, the pinned compiler, the lints and the licence rules.
2. Write the small shared types in full, with tests: errors, ids, column types, batches, paths, aligned buffers.
3. Fix the meaning of every disk, clock and task call in doc comments, so the real and the simulated version agree.
4. Add every other module as a stub that refuses to work until its slice lands.

### Why

Six sessions work at the same time in the next stage. They can only do that when names, signatures and meanings are fixed first.

### Impact

The workspace compiles, and M01-S3 to M01-S7, M01-S9 and M02-S2 can start. Amber tier: no bytes reach a disk yet, but every later slice builds on these signatures, so read `types.rs` and `crates/env/src/lib.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S2 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A1 to A9, B0, B1, B2, B21, B22, B23 and C2; DATABASE_SPEC.md 7, 8 and 10; docs/decisions/M01-S1.md.

Goal: Create the workspace, finish the small shared types, and stub every other module with its final signature.

Files:
  - Add Cargo.toml, Cargo.lock, rust-toolchain.toml, deny.toml, clippy.toml, .cargo/config.toml, CLAUDE.md
  - Add crates/base/Cargo.toml, crates/base/src/lib.rs, crates/base/src/error.rs, crates/base/src/ids.rs, crates/base/src/branding.rs, crates/base/src/types.rs, crates/base/src/batch.rs, crates/base/src/bitmap.rs, crates/base/src/sync.rs, crates/base/src/numeric.rs, crates/base/src/keyenc.rs, crates/base/src/budget.rs, crates/base/src/metrics.rs, crates/base/src/fuzz.rs
  - Add crates/base/src/settings/mod.rs, crates/base/src/settings/load.rs, crates/base/src/settings/memory.rs, crates/base/src/settings/experimental.rs
  - Add crates/env/Cargo.toml, crates/env/src/lib.rs, crates/env/src/path.rs, crates/env/src/buf.rs, crates/env/src/across.rs, crates/env/src/settings_file.rs
  - Add crates/env/src/real/mod.rs, crates/env/src/real/open.rs, crates/env/src/real/disk_pread.rs, crates/env/src/real/disk_uring.rs, crates/env/src/real/clock.rs, crates/env/src/real/rng.rs, crates/env/src/real/tasks.rs
  - Add crates/env/src/sim/mod.rs, crates/env/src/sim/core.rs, crates/env/src/sim/disk.rs, crates/env/src/sim/tasks.rs, crates/env/src/sim/faults.rs
  - Add crates/kernels/Cargo.toml, crates/kernels/src/lib.rs, crates/format/Cargo.toml, crates/format/src/lib.rs, crates/datagen/Cargo.toml, crates/datagen/src/lib.rs, crates/bench/Cargo.toml, crates/bench/src/lib.rs
  - Add crates/testkit/Cargo.toml, crates/testkit/src/lib.rs, crates/testkit/src/seeds.rs, crates/testkit/src/model.rs, crates/testkit/src/golden.rs, crates/testkit/src/alloc.rs, crates/testkit/src/generate.rs, crates/testkit/src/fuzzrun.rs
  - Add xtask/Cargo.toml, xtask/src/main.rs, xtask/src/check.rs, xtask/src/sim.rs, xtask/src/fuzz.rs, xtask/src/bench.rs, xtask/src/golden.rs, xtask/src/linux.rs, xtask/src/mem64.rs, xtask/src/name.rs, xtask/src/plan.rs, xtask/src/lab.rs
  - Add fuzz/Cargo.toml, fuzz/Cargo.lock, fuzz/rust-toolchain.toml, fuzz/fuzz_targets/key_decode.rs, fuzz/fuzz_targets/settings_parse.rs

Build:
1. Workspace: edition 2024, publish = false, licence FSL-1.1-ALv2, the exact stable version, all versions in [workspace.dependencies]. Release keeps overflow-checks on. Workspace lints deny unsafe_code (allowed by attribute only in env/src/buf.rs, env/src/real/, testkit/src/alloc.rs and kernels), unsafe_op_in_unsafe_fn and undocumented_unsafe_blocks, and accept cfg(loom). fuzz is its own workspace on the dated nightly. Alias `cargo xtask`. Each crate has [package.metadata.check] with features (env: sim; base: fuzzing), miri test filters and mem64 test names; M01-S7 reads them. Later slices may not touch Cargo.toml, so add what they need now: base: thiserror, serde, toml, tracing; env: rustix, tracing, io-uring (Linux), rand_chacha (feature sim); testkit: base, env with sim, proptest, rand_chacha; xtask: base, clap, toml; dev: proptest and testkit in base and env; loom under cfg(loom) in base and testkit.
2. deny.toml as A9 (bans use wrappers = ["bench"], unknown sources denied, our own unpublished crates skipped). clippy.toml bans the calls of A3 (exempt code allows them by attribute) and allows unwrap, expect, panic and indexing in tests. format's lib.rs denies the four lints of A2.
3. error.rs: A2 exactly, Clone and PartialEq. Codes: Corrupt 100, VersionTooNew 101, Io 110, SyncFailed 111, DiskFull 112, OverBudget 120, ReadOnly 130, ShuttingDown 131, Cancelled 132, Timeout 133, Conflict 140, KeyDestroyed 150, NotFound 160, AlreadyExists 161, InvalidArgument 170, NotSupported 180, Sql 190. SqlState([u8; 5]). SqlError::new(state, message) leaves every other field None; its schema, table, column and constraint are Option<String> and hold names, never values. Error::io(op, path, &std::io::Error) maps full disk and quota to DiskFull. No blanket From.
4. types.rs: B1. Dates count days and timestamps microseconds from 2000-01-01; the integer minimum and maximum mean minus and plus infinity, as in PostgreSQL. ColumnType::accepts(&Value), can_be_key() (false for Json and the vector types), Value::same_bits. TableSchema::validate: a key, key_desc empty or as long as the key and false for a domain_column, known and unique column ids, precision 1 to 38, scale up to precision, dims over 0, up to 1,600 columns, block_bytes 4,096 to 1 MB, a missing value of the column's type and not null where nulls are forbidden.
5. batch.rs, bitmap.rs: ColumnData has one Vec per type; text, bytes, json and numeric use VarBytes { offsets: Vec<u32>, bytes }. Selection is Vec<u16>, ascending. Null rows hold zero or empty values. Bitmap: u64 words, lowest bit first, 1 = present, unused bits zero. ColumnVector: new, push, get, is_null, len, clear, heap_bytes. push of a wrong type, or past u32 offsets, is InvalidArgument.
6. env lib.rs: A3 plus task_fn(name, closure) -> Box<dyn Task>. ReadTicket wraps Box<dyn Any + Send>: the backend owns the buffers until the read ends. TaskHandle: id, is_done, stop(self) -> Result<()>. Mono(u64) is nanoseconds. Write these meanings as doc comments: a read fills its whole buffer or fails with Io UnexpectedEof; open with create keeps an existing file; list returns files only, sorted; create_dir succeeds when the folder exists; new, renamed and removed names are durable only after sync_dir; a failed sync is final for that path; no lock may be held across wait_until.
7. path.rs, buf.rs complete: DbPath::{new, root, join, parent, name, as_str}; parts of [A-Za-z0-9._-], 1 to 255 bytes, never "." or "..". AlignedBuf::zeroed(len) -> Result.
8. Settings as A6: Settings::from_sources in base (a stub) and load_settings in env/src/settings_file.rs. Finish the second; M01-S8 tests it. SettingDef { key, help, default, kind, session, set, get }, one DEFS table per area, joined in settings/mod.rs. Feature lists every switch of B22.
9. Stubs: B2, keyenc, real::{RealOptions { force_pread, read_threads, ring_entries, task_stack_bytes }, RealInfo { uring, uring_refused }, real_with(root, opts) -> Result<(Env, RealInfo)>}, Sim, Faults (bools, f64 rates, disk_full_at: Option<u64>) and Sim::cut_power_after(&self, disk_ops: u64). numeric.rs: NumericSign, NumericParts { sign, weight: i16, dscale: u16, digits: Vec<u16> }, encode, decode, order_part. A stub returns NotSupported("<slice id>"); one that cannot return an error is unimplemented!("<slice id>"). mod.rs files only declare and re-export. testkit modules hold a doc line, except seeds(default_count: u64) -> Vec<u64>, which lib.rs re-exports with `pub use seeds::*`. xtask: one module per command of A5; each prints that M01-S7 builds it and exits 2. fuzz.rs: key_decode and settings_parse, complete.
10. CLAUDE.md, under 60 lines: the contracts, the rules file, the commands.

Tests to write:
- unit, in each module: every Error variant has its own code, and a full disk becomes DiskFull
- push then get returns the same bits for every type, with nulls, NaN payloads and -0
- Bitmap at lengths 0, 1, 63, 64, 65 and 1,024
- DbPath refuses "../x", "/x", "", "a//b" and a NUL; AlignedBuf is aligned and zeroed at 0, 1 and 4,097 bytes
- TableSchema::validate refuses each broken case

Check: `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features && cargo deny check`

Do not build: any stub's body, workflows, or more than a doc line in format, datagen, bench and kernels.

Done when: the check passes, no crate depends on one below it in A1 outside dev-dependencies, and only branding.rs holds the product name.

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

## M01-S3 Key encoding and numeric bytes

- **Kind:** Build
- **Category:** On-disk bytes
- **Stage:** 3
- **Runs after:** M01-S2

### Files

- Change: `crates/base/src/keyenc.rs`
- Change: `crates/base/src/numeric.rs`
- Add: `crates/base/tests/prop_keyenc.rs`
- Add: `crates/base/tests/golden_keyenc.rs`
- Add: `crates/base/golden/v1/keys.txt`

### How

1. Turn the values of a key into bytes that sort the same way the values do.
2. Follow PostgreSQL's order for nulls, NaN, zero and intervals.
3. Define the bytes of a number of any precision, so they sort too.
4. Find the shortest key that separates two neighbours, for small indexes.
5. Fix the bytes with a hand-checked golden file.

### Why

Every table, index and merge compares keys as raw bytes. One wrong comparison means rows that exist cannot be found.

### Impact

Any key can be compared with a plain byte compare. It unblocks M01-S8, and M03, M05 and M06 store these bytes. Red tier: these bytes go to disk and cannot change later without a new version.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S3 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A2, B0, B1 and C1; DATABASE_SPEC.md 6.3; crates/base/src/types.rs, crates/base/src/keyenc.rs and crates/base/src/numeric.rs (from M01-S2).

Goal: Encode the values of a key into bytes whose plain byte order equals PostgreSQL's order of the values, for every type that can be a key. These bytes go to disk, so they are final once merged.

Files:
  - Change crates/base/src/keyenc.rs, crates/base/src/numeric.rs
  - Add crates/base/tests/prop_keyenc.rs, crates/base/tests/golden_keyenc.rs, crates/base/golden/v1/keys.txt

Build:
1. Each value starts with a marker byte: 0x01 present, 0x02 null. So null sorts last in ascending order and, because descending inverts every byte of the value including the marker, first in descending order. That is PostgreSQL's default. desc has one entry per value, or is empty for all ascending; any other length is InvalidArgument.
2. Present values, all big-endian:
   - Bool: 0x00 or 0x01. I16, I32, I64, Date, Time, Timestamp, TimestampTz: the integer with its sign bit flipped. Decimal: the i128 with its sign bit flipped, 16 bytes. Uuid: its 16 bytes.
   - F32, F64: turn -0 into 0 and every NaN into the one positive quiet NaN. If the sign bit is set invert all bits, otherwise flip only the sign bit. NaN then sorts above infinity, as in PostgreSQL.
   - Text and Bytes: each 0x00 becomes 0x00 0xFF, and 0x00 0x01 ends the value. A shorter string sorts before a longer one with the same start, also when more key columns follow.
   - Interval: (months * 30 + days) * 86,400,000,000 + micros as i128, sign bit flipped, 16 bytes. Equal intervals such as 1 month and 30 days give equal keys, as in PostgreSQL.
   - Numeric: the order part of its bytes, see 4.
   - Json and the vector types: InvalidArgument.
3. encode_key appends to out. MAX_KEY_BYTES = 2,704 (PostgreSQL's own btree limit) for one whole key; longer is InvalidArgument, and out is cut back to its old length on every error. decode_key checks every length and refuses whatever encode_key would not write (unknown marker, bad escape, text that is not UTF-8, bool above 1, another NaN, -0, an interval out of range, bytes left over) as Corrupt { what: "key" }. It never allocates more than the input length. decode_key returns values equal under SQL, not always bit for bit: -0 comes back as 0, any NaN as the one NaN, a numeric without trailing zeros, an interval split again into months, days and micros (each limited to its type, the rest carried down). Say this in the doc comment: columns keep their exact bits elsewhere.
4. numeric.rs, the bytes of Value::Numeric, close to PostgreSQL's binary format (base 10,000 digits, weight, display scale):
   - byte 0, class: 0x10 minus infinity, 0x20 negative, 0x30 zero, 0x40 positive, 0x50 plus infinity, 0x60 NaN
   - for negative and positive: weight + 32,768 as u16, then each digit + 1 as u16, then the end mark 0x0000. For negative numbers all of these bytes are inverted.
   - last two bytes, every class: display scale as u16, big-endian like the rest, at most 16,383, zero for infinities and NaN
   encode removes leading and trailing zero digits (adjusting weight), turns an empty digit list into zero, and refuses a digit over 9,999. decode refuses anything encode would not write. order_part is everything but the last two bytes, so 1.5 and 1.50 differ only in the display scale and give the same key.
5. shortest_separator(low, high): the bytes of high up to and including the first byte that differs from low, or one byte more than low when low is a prefix of high. For low < high the result is above low and at most high, and no shorter one exists. For low >= high return high unchanged.
6. No unwrap, panic or unchecked index on input bytes. No unsafe.

Tests to write:
- prop_keyenc.rs (property), with a comparison function written separately from the encoder: for random pairs of rows of 1 to 4 key columns of every type and mixed desc flags, byte order equals value order, equality included. Decoding gives an SQL-equal row. For three rows a < b < c the property holds across column borders (text "a" then 2 against text "ab" then 1). Any single changed byte decodes to an error or to a row that encodes to exactly those bytes.
- prop_keyenc.rs: shortest_separator against a brute-force search on keys of up to 4 bytes from a 3-letter alphabet, and the bounds on random keys.
- prop_keyenc.rs: numeric order against an exact comparison of digit strings, including weights at both ends of i16.
- golden_keyenc.rs with keys.txt: one line per case (type, value, desc, hex), at least two per type plus null, NaN, -0, both infinities, "a\0b", 1 month, -1.50 and 0.00. Work out at least one line per type by hand from the rules above before the encoder runs, and say in M01-S3.md which ones.
Take proptest's rng_seed from TEST_SEED, default 1, and print it on failure. testkit is not ready in this stage.

Check: `cargo fmt --all --check && cargo clippy -p base --all-targets --all-features -- -D warnings && cargo test -p base --all-features`

Do not build: numeric arithmetic or text conversion (M10-S5), NULLS FIRST or LAST that differs from the default, the fast compare kernel (M03), settings and budget (M01-S9).

Done when: the check passes, order holds for every key type in both directions, and the hand-made golden lines match the encoder without a change to either.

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

## M01-S4 Real disk, clock, randomness and tasks

- **Kind:** Build
- **Category:** I/O code
- **Stage:** 3
- **Runs after:** M01-S2

### Files

- Change: `crates/env/src/across.rs`
- Change: `crates/env/src/real/open.rs`
- Change: `crates/env/src/real/disk_pread.rs`
- Change: `crates/env/src/real/disk_uring.rs`
- Change: `crates/env/src/real/clock.rs`
- Change: `crates/env/src/real/rng.rs`
- Change: `crates/env/src/real/tasks.rs`
- Add: `crates/env/tests/it_disk_rules.rs`
- Add: `crates/env/tests/it_real_tasks.rs`

### How

1. Write a plain disk with `pread` and `pwrite` that works on Linux and macOS.
2. Add parallel reads through `io_uring` on Linux, and fall back when the machine refuses it.
3. Make every sync a true sync, and make a failed sync final.
4. Run background tasks as threads that can be woken and stopped.
5. Write the rules of a disk as one test that any disk can be put through.

### Why

This is the only code that touches a real disk. If it treats a short write or a failed sync as success, no later layer can tell.

### Impact

`Env::real` works on Linux and macOS. It unblocks M01-S8 and, later, every measurement. Red tier: durability. Read the sync and write loops line by line.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S4 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A2, A3 and B23; DATABASE_SPEC.md 7 and 10; crates/env/src/lib.rs (the doc comments fix what each call means), crates/env/src/buf.rs and crates/env/src/real/mod.rs (from M01-S2). After a failed fsync, Linux may drop the unwritten pages, so a second fsync that succeeds proves nothing.

Goal: Build the real Env: a disk that tells the truth about every write and sync, parallel reads, clock, randomness and task threads.

Files:
  - Change crates/env/src/across.rs, crates/env/src/real/open.rs, crates/env/src/real/disk_pread.rs, crates/env/src/real/disk_uring.rs, crates/env/src/real/clock.rs, crates/env/src/real/rng.rs, crates/env/src/real/tasks.rs
  - Add crates/env/tests/it_disk_rules.rs, crates/env/tests/it_real_tasks.rs

Build:
1. disk_pread.rs, struct RealDisk, shared by both read paths. All paths are the root joined with a DbPath. Direct files: O_DIRECT on Linux, F_NOCACHE on macOS. If O_DIRECT is refused with EINVAL, open normally and warn once through tracing. On a direct file, an offset, length or address that is not a multiple of 4,096 is InvalidArgument before any system call, on every platform.
2. write_at: loop over pwrite. Retry EINTR. After a short write on a direct file, continue from the last multiple of 4,096. Zero bytes written is Io WriteZero. ENOSPC and EDQUOT are DiskFull.
3. sync_data: fdatasync on Linux, F_FULLFSYNC on macOS. Any error, EINTR included, is SyncFailed. Mark the path as failed in a set held by the disk; every later sync_data on any handle of that path returns SyncFailed without a system call. Never retry. sync_dir opens the folder and uses fsync (Linux) or F_FULLFSYNC (macOS; if a folder refuses it with ENOTSUP or EINVAL, use fsync and say so in a comment). A failed sync_dir is final for that folder in the same way.
4. Fallback reads: a pool of read_threads (default 8, 128 KB stacks), started at the first use. Each read loops over pread, retries EINTR and continues after short reads. End of file before the buffer is full is Io UnexpectedEof. A batch of one read runs on the caller's thread inside wait.
5. disk_uring.rs (Linux): a pool of at most 32 rings of ring_entries (default 64). submit_reads takes a ring, queues up to 64 reads, submits once and puts ring and buffers inside the ReadTicket. wait submits any reads beyond 64 as completions arrive, and returns the buffers in request order. A short completion continues from where it stopped. EINTR, EAGAIN and ECANCELED on one read are redone with pread. When all rings are busy, use the fallback pool. A ticket dropped without wait blocks in Drop until the kernel is done, then frees the buffers: write this safety argument beside the unsafe code.
6. open.rs, real_with: create the root folder if missing, build a ring, probe for the read operation, and do one test read. On ENOSYS, EPERM, EACCES, EINVAL or ENOMEM use the fallback and put the reason in RealInfo.uring_refused. force_pread skips the ring. lock uses flock without waiting, on a file opened close-on-exec.
7. across.rs, read_across: group the requests by file, submit every group before waiting for any, return the buffers in the order given. If one submit or wait fails, still wait for all the others, then return the first error.
8. clock.rs: wall_micros from the system clock (negative before 1970), mono from Instant. rng.rs: getrandom through rustix on Linux, looping until full; /dev/urandom on macOS, where rustix has no getrandom. If the source fails, panic: there is no safe weaker source for keys.
9. tasks.rs: one thread per task with its own condition variable and a "woken" flag, so a wake before the sleep is not lost. IdleUntil sleeps with a timeout. After every step that worked, and on wake, bump a shared counter under a mutex and notify waiters if there are any. wait_until reads the counter, tests ready(), and sleeps only if the counter has not moved. A deadline gives Timeout. stop() finishes the current step, joins the thread and returns the task's error. Dropping the handle does the same and ignores the result; from inside its own thread it does not join. A panic in a step is caught once and recorded as Io { op: "task", path: <task name> }, and every wait_until then returns it, so nobody waits for a dead task.

Tests to write:
- it_disk_rules.rs (integration): one function rules(env: &Env) that checks every doc comment of Disk and DiskFile: whole reads, end of file, 1 to 200 reads in one batch in shuffled order, misaligned direct calls, create on an existing file, sorted list, rename over a file, truncate, second lock refused and free after drop, dropped ticket. Run it with force_pread and, on Linux, with io_uring. M01-S8 adds the simulator to this file, so keep rules() free of real-disk details.
- unit in disk_pread.rs: on Linux a write to /dev/full is DiskFull; a sync on a handle that cannot sync fails, and so does every later one, without a second system call (count them).
- it_real_tasks.rs (integration): 1,000 wake-and-wait rounds lose no wake; stop during IdleUntil returns within one second; a panicking task fails the waiters; 16 waiters on one task all return.

Check: `cargo fmt --all --check && cargo clippy -p env --all-targets --all-features -- -D warnings && cargo test -p env && limactl shell --workdir "$PWD" dev bash -lc 'CARGO_TARGET_DIR=$HOME/target-m01-s4 TMPDIR=/var/tmp cargo test -p env'`

The last part runs the same tests on Linux. If the machine is not running, say that the Linux half was not run.

Do not build: the simulator (M01-S5), `cargo xtask linux` (M01-S7), asynchronous writes, registered buffers.

Done when: the check passes on both systems, RealInfo reports uring = true inside the Linux machine, and no path in this slice turns a failed or partial write, read or sync into success.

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

## M01-S5 Simulator

- **Kind:** Build
- **Category:** Test infrastructure
- **Stage:** 3
- **Runs after:** M01-S2

### Files

- Change: `crates/env/src/sim/core.rs`
- Change: `crates/env/src/sim/disk.rs`
- Change: `crates/env/src/sim/tasks.rs`
- Change: `crates/env/src/sim/faults.rs`
- Add: `crates/env/tests/prop_sim_disk.rs`
- Add: `crates/env/tests/it_sim_tasks.rs`

### How

1. Keep a fake disk in memory that knows, for each file, what is safely synced and what is not.
2. On a crash, keep the synced bytes and a random part of the rest, torn at 512 bytes.
3. Run all tasks one at a time in an order chosen by the seed.
4. Move the clock only when nothing can run.
5. Prove the simulator is honest: it loses what a real crash may lose, and never what was synced.

### Why

T6 says no acknowledged commit is ever lost. A real power cut can be tried a few dozen times; this can be tried millions of times, and each failure can be replayed.

### Impact

Every crash suite from M05 on runs on it. It unblocks M01-S8. Amber tier: it is test code, but a simulator that is too kind would hide lost data, so read the crash rules.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S5 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A2, A3 and A4; DATABASE_SPEC.md 10; crates/env/src/lib.rs (the doc comments fix what each call means) and crates/env/src/sim/mod.rs (from M01-S2).

Goal: Build a simulated Env. The same seed gives the same run, byte for byte. A crash leaves the disk as the worst real power cut could.

Files:
  - Change crates/env/src/sim/core.rs, crates/env/src/sim/disk.rs, crates/env/src/sim/tasks.rs, crates/env/src/sim/faults.rs
  - Add crates/env/tests/prop_sim_disk.rs, crates/env/tests/it_sim_tasks.rs

Build:
1. Randomness: ChaCha8 from rand_chacha, with separate streams derived from the seed for scheduling, faults, crashes and Env.rng, so adding a disk call does not change the schedule. Use BTreeMap, never HashMap. No real clock, address or thread id may influence a result or the trace.
2. disk.rs. A file is an inode with: durable bytes, current bytes, and the ordered list of writes and truncates since the last good sync. Reads see current bytes. sync_data makes current durable and clears the list. Direct handles check offset, length and address alignment. lock works as documented and is released by a crash.
3. Names (create, rename, remove) are an ordered list of changes, each durable or not. sync_dir(dir) makes durable every change that touches dir, plus the earlier changes to the same files' names.
4. Crash image, built from the crash stream. For each file start from the durable bytes and apply a random part of the unsynced list. Split each write at 512-byte sector boundaries. torn_writes: any subset of a write's sectors survives. drop_unsynced: whole writes may be lost. reorder_unsynced: any subset of the writes may survive; without it, only a prefix does. The length may grow even when the data did not arrive; the missing sectors read as zeros. An unsynced truncate may or may not have happened. lost_renames: a random prefix of the changes that are not durable survives, and durable ones always do. With all crash flags off, everything written survives.
5. Other faults: sync_error_rate gives SyncFailed, final for that file, and its unsynced writes stay unsynced for good. read_error_rate gives Io. bit_flip_rate flips one bit in the returned buffer. short_reads makes 1 read in 64 fail with UnexpectedEof after filling part of the buffer. disk_full_at limits the total bytes; the failing write may leave whole sectors of itself behind and returns DiskFull. free_bytes agrees with it. Faults::none() and Faults::crashes() (every crash flag, no error rates).
6. Scheduler (tasks.rs). Each task has its own OS thread, but exactly one thread, the holder of the baton, runs at any time; the test's own thread is "main". Handover uses one mutex and one condition variable per thread. When the holder ends a step or calls wait_until with ready() false, the scheduler picks the next one at random from: tasks ready to step, and waiters that have not tested ready() since the last progress. Progress means a step returned Worked or Done, a wake, or a waiter passing. ready() always runs on its own thread.
7. If nobody can run, move the clock to the earliest IdleUntil or deadline. A passed deadline gives Timeout. If there is none, panic with "simulator deadlock", the seed and the name and state of every task. After 10 million turns without main finishing, panic with "no progress". Reading the clock never moves it; advance() does.
8. run(steps) gives the baton away for that many turns, or until everything is idle with no timer. cut_power_after(n): after n more mutating disk calls (write, sync, truncate, create, rename, remove, sync_dir) the disk freezes, also in the middle of a step. From then on every disk call and wait_until returns ShuttingDown. This is how tests crash between two disk calls.
9. crash() returns a new Sim with the crash image, a seed derived from the old one, the same faults, no tasks and a later clock. The old Sim is dead: its calls return ShuttingDown. Calling crash() twice gives two independent images. Dropping a Sim wakes and joins all its threads; 20,000 simulators in one process must not leak one.
10. trace(): one line per disk call, step, clock move and fault: number, simulated time, task, operation, path, offset, length, CRC32 or FNV of the data, result. Keep the last 100,000 lines and count the dropped ones.

Tests to write:
- prop_sim_disk.rs (property): random writes, syncs, renames and crashes against a small model that tracks what must survive. Synced data and synced names always survive. Every byte after a crash comes from the durable bytes, a write that was made, or zero.
- prop_sim_disk.rs, honesty: over 200 seeds each of these happens at least once: an unsynced write vanishes; a write is torn; a later write survives while an earlier one is lost; a rename without sync_dir is lost; a rename survives while the file's unsynced contents do not.
- it_sim_tasks.rs: the same seed gives an identical trace() twice, and 20 seeds give at least 15 different traces, with 8 tasks and faults. Two tasks that wait for each other give the deadlock panic with both names. A task that waits for a second task, which waits for the first to go on after its own wait, finishes. A timer fires without real time passing. cut_power_after inside a step stops it between two writes. After dropping 1,000 simulators the process has no extra threads (Linux).

Check: `cargo fmt --all --check && cargo clippy -p env --all-targets --all-features -- -D warnings && cargo test -p env --features sim`

Do not build: the real disk (M01-S4), seed loops and printing of replay commands (M01-S6), engine-specific checks.

Done when: the check passes, traces repeat byte for byte, and each kind of loss in the honesty test has been seen while no synced byte was ever lost.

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

## M01-S6 Test kit

- **Kind:** Build
- **Category:** Test infrastructure
- **Stage:** 3
- **Runs after:** M01-S2

### Files

- Change: `crates/testkit/src/seeds.rs`
- Change: `crates/testkit/src/model.rs`
- Change: `crates/testkit/src/golden.rs`
- Change: `crates/testkit/src/alloc.rs`
- Change: `crates/testkit/src/generate.rs`
- Change: `crates/testkit/src/fuzzrun.rs`
- Add: `crates/testkit/tests/it_seeds.rs`
- Add: `crates/testkit/tests/it_model.rs`
- Add: `crates/testkit/tests/it_golden.rs`
- Add: `crates/testkit/tests/it_fuzzrun.rs`
- Add: `crates/testkit/tests/mem_alloc.rs`
- Add: `crates/testkit/tests/prop_generate.rs`

### How

1. Run a test over many seeds and print the exact command that replays a failure.
2. Compare a system with a simple model, and cut a failing list of operations down to the shortest one.
3. Keep golden files that can be added but never overwritten.
4. Count heap use and its peak.
5. Generate awkward schemas and batches, and run fuzz targets on the normal compiler.

### Why

A failure nobody can replay is a failure nobody can fix. These helpers make the good way of testing the short way.

### Impact

Every kind of random, golden and memory test in contracts A4 has a ready helper. It unblocks M01-S8 and every test from M03 on. Green tier: test-only code, and M01-S8 proves it works.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S6 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A3, A4 and B1; DATABASE_SPEC.md 10; crates/testkit/src/lib.rs, crates/base/src/types.rs, crates/base/src/batch.rs and crates/env/src/sim/mod.rs (from M01-S2).

Goal: Write the helpers every later test uses. A failing random test must always end with a command a person can paste to see the same failure.

Files:
  - Change crates/testkit/src/seeds.rs, crates/testkit/src/model.rs, crates/testkit/src/golden.rs, crates/testkit/src/alloc.rs, crates/testkit/src/generate.rs, crates/testkit/src/fuzzrun.rs
  - Add crates/testkit/tests/it_seeds.rs, crates/testkit/tests/it_model.rs, crates/testkit/tests/it_golden.rs, crates/testkit/tests/it_fuzzrun.rs, crates/testkit/tests/mem_alloc.rs, crates/testkit/tests/prop_generate.rs

Build:
1. seeds.rs. seeds(default_count) reads the environment: TEST_SEED=<n> gives only n; otherwise the range from TEST_SEED_START (default 1) of TEST_SEEDS (default: default_count) seeds. A value that does not parse is a panic, not a silent default.
   TestRng wraps ChaCha8 with new(seed), below(n), range(a, b), chance(p), bytes(len), pick(slice).
   for_each_seed(default_count, run: impl Fn(u64)): on a panic print seed, message and the replay line "TEST_SEED=<n> cargo test -p <crate> --test <file> <test name> -- --exact --nocapture", then panic again. Take the crate from CARGO_PKG_NAME at run time, the file from the executable's name without its hash, the test name from the thread name.
   for_each_sim(default_count, faults: impl Fn(&mut TestRng) -> Faults, run: impl Fn(&Sim, &mut TestRng)): the same with a fresh Sim per seed. Print sim.trace() on failure, or always when TEST_TRACE=1.
   first_failure(count, run) -> Option<(u64, String)>: catches panics and returns the first failing seed, for tests that expect a bug to be found.
   run_prop(cases, strategy, test): runs proptest with a fixed rng_seed from TEST_SEED (default 1), no regression file, and prints the smallest failing input with the replay line.
2. model.rs. trait Model { type Op: Clone + Debug; type System; fn next_op(&self, rng: &mut TestRng) -> Op; fn apply(&mut self, system: &mut System, op: &Op) -> Result<(), String>; fn check(&self, system: &System) -> Result<(), String>; }. run_model(default_count, ops_per_seed, make: impl Fn(u64) -> (M, M::System)) applies operations, checks after every 16 and at the end. On failure shrink the list: remove halves, quarters and so on down to single operations, rebuilding both sides with make(seed) each time, until no single removal still fails, or 2,000 replays or 60 seconds. A panic counts as a failure. Print the shortest list, one operation per line, and the replay line.
3. golden.rs. check(crate_dir, version, name, bytes) compares with <crate_dir>/golden/v<version>/<name>. On a difference panic with the first differing offset and 32 bytes of hex from both around it. When GOLDEN_WRITE=v<version> is set, write the file only if it does not exist; if it exists with other bytes, panic with "golden files are never replaced". A missing file without GOLDEN_WRITE is a failure. read and list(crate_dir, version) serve tests that read old bytes. Names with "/" or ".." are refused.
4. alloc.rs. CountingAlloc implements GlobalAlloc over the system allocator with atomics: current, peak, count, largest single request. A test installs it with #[global_allocator]. measure(f) -> (R, AllocReport) holds a global lock so two measured sections in one process never overlap, resets the peak, and reports growth over the start. This module needs unsafe because GlobalAlloc is an unsafe trait; it is the one test-only exception to the rule on unsafe. Give each block its SAFETY comment. Counting must not allocate.
5. generate.rs (the name gen is reserved in edition 2024). schema(rng, options) returns schemas that pass TableSchema::validate, half of them with a mixed key_desc. batch(rng, schema, rows) picks a pattern per column: constant, sorted, few distinct, runs, random; with 0%, 10% or 100% nulls where allowed. It mixes in edge values: integer minimum and maximum, NaN with odd payloads, -0, infinities, empty text, 4-byte characters, bytes with 0x00 and 0xFF, and rarely one 1 MB value. value(ty) and column_type() are proptest strategies.
6. fuzzrun.rs. quick(target, run: fn(&[u8])) replays every file in fuzz/corpus/<target>/ (missing folder is fine), then 20,000 seeded inputs: half random with mostly short lengths up to 64 KB, half mutations of the corpus and earlier inputs (bit flips, cuts, repeats, splices, length fields set to 0, 1, 0x7F.. and 0xFF..). Run them on a worker thread while the caller watches: an input that takes over 10 seconds is a hang. On a panic or hang write the input to target/fuzz-failures/<target>-<hash>, print the path and "FUZZ_INPUT=<path> cargo test ...", and fail; after a hang end the process. FUZZ_INPUT runs that one file. Crates call it from tests/fuzz_quick.rs, one test per target, named like the target.
7. Rule for the crate docs: base and env use testkit only from their tests/ folder. A unit test inside base would see two copies of base, and the types would not match.

Tests to write:
- it_seeds.rs: run this test binary again as a child process with a planted failure at seed 7; the output holds the replay line, and running that line fails the same way with one seed.
- it_model.rs: a set with a planted bug (removing 13 after adding 5 does nothing) shrinks to at most 3 operations.
- it_golden.rs: write once, write again refused, one changed byte reported at its offset.
- it_fuzzrun.rs: a planted panic on byte 0xFF at offset 3 is found, its file is written and replays; a planted endless loop is reported as a hang (child process).
- mem_alloc.rs: measure reports a 1 MB vector within 1%, and a freed one shows in the peak only.
- prop_generate.rs: every generated schema validates, every batch fits its schema, the same seed gives the same bytes.
Simulator helpers cannot run until M01-S5 merges. Compile them here; M01-S8 tests them.

Check: `cargo fmt --all --check && cargo clippy -p testkit --all-targets -- -D warnings && cargo test -p testkit`

Do not build: the simulator, `cargo xtask` commands (M01-S7), tests of other crates.

Done when: the check passes, and each planted failure above is found, shortened where it applies, and replayed from the printed line alone.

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

## M01-S7 Developer commands and CI

- **Kind:** Build
- **Category:** Pipelines
- **Stage:** 3
- **Runs after:** M01-S2

### Files

- Change: `xtask/src/main.rs`
- Change: `xtask/src/check.rs`
- Add: `xtask/src/cargo_out.rs`
- Change: `xtask/src/sim.rs`
- Change: `xtask/src/fuzz.rs`
- Change: `xtask/src/bench.rs`
- Change: `xtask/src/golden.rs`
- Change: `xtask/src/linux.rs`
- Change: `xtask/src/mem64.rs`
- Change: `xtask/src/name.rs`
- Change: `xtask/src/plan.rs`
- Change: `xtask/src/lab.rs`
- Add: `xtask/tests/it_commands.rs`
- Add: `.github/workflows/ci.yml`
- Add: `.github/workflows/nightly.yml`
- Add: `.github/scripts/nightly-issue.sh`

### How

1. Build one command, `cargo xtask check`, that runs everything a slice must pass and says what it skipped.
2. Add the smaller commands for crash seeds, fuzzing, benchmarks, golden files and the Linux machine.
3. Run the same command in CI on three platforms for every pull request.
4. Run the long work every night and open one issue when it fails.

### Why

Each session must be able to prove its own work with one line, and CI must run exactly that line. Two different checks would drift apart.

### Impact

From here on every prompt can end with `cargo xtask check`. It unblocks M01-S8 and M03-S3. Amber tier: a check that passes wrongly would hide every later mistake, so read `check.rs` and both workflows, and merge only after `ci-ok` is green on its own pull request.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S7 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A4, A5, A8, A9 and A11; docs/decisions/M01-S1.md (tool versions, Linux machine name, macOS choice); xtask/src/main.rs, Cargo.toml, deny.toml and the [package.metadata.check] tables (features, miri, mem64; from M01-S2); docs/development-plan/tools/ (Python scripts that exist already).

Goal: Build the developer commands of A5 and the two workflows, so a slice, a pull request and the nightly run all use the same checks.

Files:
  - Change xtask/src/main.rs, xtask/src/check.rs, xtask/src/sim.rs, xtask/src/fuzz.rs, xtask/src/bench.rs, xtask/src/golden.rs, xtask/src/linux.rs, xtask/src/mem64.rs, xtask/src/name.rs, xtask/src/plan.rs, xtask/src/lab.rs
  - Add xtask/src/cargo_out.rs, xtask/tests/it_commands.rs
  - Add .github/workflows/ci.yml, .github/workflows/nightly.yml, .github/scripts/nightly-issue.sh

Build:
1. Exit codes everywhere: 0 passed, 1 a check failed, 2 wrong use or a missing tool (print its install command). Pass child output through. Read Cargo.toml files with the toml crate; serde_json is not allowed. A hidden --root option points the commands at another folder, for tests.
2. check <crate>... [--fuzz a,b] [--sim suite] [--all]. Run every step even after a failure: format; name check; cargo-deny when Cargo.lock or fuzz/Cargo.lock differs from the merge base with origin/main or is uncommitted, or when there is no such base, and always with --all; clippy on all targets with warnings denied; all tests, with the features from the metadata; every tests/loom_*.rs with --cfg loom, --release and target/loom as target folder; the named fuzz targets through the crate's tests/fuzz_quick.rs; the named crash suites with TEST_SEEDS=200. The ordinary test step sets TEST_SEEDS=25. --all takes every crate, every suite and every fuzz target, and prints a target that no tests/fuzz_quick.rs names as "not wired" (true for base until M01-S8). A crate, target or suite named on the command line that does not exist is exit 2, never a skip.
3. cargo_out.rs parses test output: passed, failed and ignored tests with their reasons. At the end print the steps with times, every ignored test, then CHECK PASSED or CHECK FAILED with the failed steps, as the last line. A crate that has test files but ran 0 tests is a failure.
4. sim <suite> --seeds N | --seed X [--start S]: suite "log" is the one file crates/*/tests/crash_log.rs; none or two is an error. --seed sets TEST_SEED and TEST_TRACE=1.
5. fuzz <target> --secs N runs cargo fuzz from fuzz/, whose toolchain file picks the nightly, with a 2 GB memory limit and a 10 second limit per input. fuzz --list prints the targets.
6. bench <name> [--save before]: the name is a criterion group that appears in exactly one crates/*/benches/*.rs. Use criterion's baselines. Print machine, system, commit and whether the tree is dirty.
7. golden <crate> --check | --write v<N>: runs that crate's golden_* tests, with GOLDEN_WRITE=v<N> for a write. Refuse a write when git shows a changed or deleted file in golden/v<N>/.
8. linux <command...>: on Linux run it directly. Otherwise `limactl shell --workdir <repo> <machine>` with CARGO_TARGET_DIR and TMPDIR on the machine's own disk, because direct I/O does not work on the shared folder. Machine name from LINUX_VM, default from M01-S1.md. If it is stopped, print the start command and exit 2.
9. mem64 <test>: build the test binary first, outside the limit (cargo test --no-run prints its path). Then run only the binary with systemd-run --user --scope, MemoryMax=64M and MemorySwapMax=0, one test thread, and print memory.peak. If user scopes are not allowed, try sudo -n. Killed by the kernel prints "went over 64 MB" and exits 1. Not on Linux: go through linux.
10. name: read the product name from base::branding and search every .rs file outside target/ without regard to case. Only crates/base/src/branding.rs may hold it. Print file and line. plan: run check_plan.py, then build_page.py, passing the exit code on. lab <run>: refuse unless lab/machine/this-machine.toml exists (M02 makes it), then `cargo run --release -p bench --features rivals -- run <run>` with any further flags.
11. ci.yml: on pull requests and pushes to main; ubuntu-24.04, ubuntu-24.04-arm and macos-26 (if the owner declined macOS on pull requests, stop: A9 needs it); `cargo xtask check --all`, with cargo-deny installed at the recorded version; 60 minute limit; newer pushes cancel older runs; a last job ci-ok that fails unless all others passed. On Linux also run mem64 on every test in the mem64 lists. permissions: contents: read. Use only actions/checkout and actions/cache, pinned by full commit SHA. Look the SHAs up with `git ls-remote`; do not recall them.
12. nightly.yml: only when the repository variable NIGHTLY is "on", plus manual start. Jobs: one hour of fuzzing per target group; 20,000 new seeds per crash suite, from run number times 20,000; slow tests; Miri for the listed filters; AddressSanitizer; the lab job only when LAB_RUNNER is "on". A last job, with only issues: write, calls nightly-issue.sh: it opens or comments on one issue labelled nightly, with job names, seeds and artifact links. The script takes its text from files, never as shell code, and prints no environment.

Tests to write:
- unit in cargo_out.rs: saved outputs with passes, failures, ignored tests, zero tests and a compile error are each read correctly.
- it_commands.rs (integration, temporary folders): the name in a comment, in capitals and in a string is found, but not in branding.rs; an unknown suite, target or crate gives exit 2; lab without the machine file refuses; a failing step gives exit 1 and CHECK FAILED last.

Check: `cargo run -p xtask -- check --all`

Do not build: benchmarks or lab set-up (M02), fuzz_quick.rs (M01-S8), changes to the Python tools.

Done when: the check ends with CHECK PASSED, and badly formatting one file makes it end with CHECK FAILED (restore the file after). The workflows first run when the owner pushes this branch, so report them as not yet run.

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

## M01-S9 Settings, memory budget and metrics

- **Kind:** Build
- **Category:** Core library
- **Stage:** 3
- **Runs after:** M01-S2

### Files

- Change: `crates/base/src/settings/load.rs`
- Change: `crates/base/src/settings/memory.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Change: `crates/base/src/budget.rs`
- Change: `crates/base/src/metrics.rs`
- Add: `crates/base/tests/prop_settings.rs`
- Add: `crates/base/tests/prop_budget.rs`
- Add: `crates/base/tests/loom_budget.rs`

### How

1. Read settings from defaults, then the file, then environment variables, and refuse anything unknown or out of range.
2. Keep one count of all reserved memory with a guaranteed floor for each use, without a lock.
3. Ask the cache to shrink before refusing a request.
4. Add counters, gauges and histograms whose size never grows.

### Why

T1 is a promise about total memory. It can only be kept when every large allocation asks one place first and can be told no.

### Impact

Code can reserve memory, read settings and count events. It unblocks M01-S8, and the budget is what M05 and M06 build on. Amber tier: a wrong budget breaks T1, but nothing is written to disk.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S9 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A2, A6, B2 and B22; DATABASE_SPEC.md 4 and 6.1; crates/base/src/settings/mod.rs, crates/base/src/sync.rs, crates/base/src/error.rs and crates/base/src/branding.rs (from M01-S2).

Goal: Build the settings loader, the one memory budget every large allocation goes through, and the metrics that stay on in production.

Files:
  - Change crates/base/src/settings/load.rs, crates/base/src/settings/memory.rs, crates/base/src/settings/experimental.rs
  - Change crates/base/src/budget.rs, crates/base/src/metrics.rs
  - Add crates/base/tests/prop_settings.rs, crates/base/tests/prop_budget.rs, crates/base/tests/loom_budget.rs

Build:
1. load.rs, Settings::from_sources(file, vars): start from the defaults, apply the TOML text, then the variables. Refuse a file over 1 MB before parsing. Flatten tables to dotted keys and look each up in the DEFS tables. An unknown key, a wrong type or a value out of range is InvalidArgument naming the key, the source (file or variable) and the allowed range, never the value itself. For a variable, the name is ENV_PREFIX plus the key in capitals with "." as "_" (memory.total_bytes becomes MEMORY_TOTAL_BYTES after the prefix). A variable with the prefix that matches no key is an error. Byte sizes accept a plain integer or a number with KB, MB, GB or TB (powers of 1,024); a product that overflows u64 is an error.
2. Settings::describe() returns one row per setting (key, value, default, range, source, help) for --print-settings, in key order.
3. memory.rs: memory.total_bytes, default 64 MB, range 64 MB to 16 TB. experimental.rs: one bool per switch of B22, all false, and a table with a "built" flag per Feature, all false for now. Turning on a switch that is not built is NotSupported naming it. Each milestone's scaffold flips its own flag. require(feature) returns NotSupported("experimental.<name>") when the switch is off.
4. budget.rs. State, all AtomicU64 from crate::sync: used[line], committed, total_used, plus peaks. floors must sum to at most total, or new() panics with a clear message (it is called once at start-up with checked numbers). Meaning: committed = the Cache floor plus, for every other line, max(used, floor). The Cache may borrow anything unused, because it can give it back. Other lines may not take another line's floor.
   try_reserve(line, bytes), for a line other than Cache: (a) raise used[line] by compare-and-swap; (b) add only the part that goes above the floor to committed, by compare-and-swap, failing when it would pass total; (c) add bytes to total_used by compare-and-swap, failing when it would pass total. On failure at (c), call the pressure hook with the missing amount and retry, at most 8 times. On any final failure undo the earlier steps and return OverBudget. Cache does only used and total_used, and never calls the hook. All sums are checked; an overflow is OverBudget.
   Release in the order used, committed, total_used. Reservation::grow follows the same path and leaves the old size intact on failure. shrink by more than is held is limited to what is held. Drop releases everything.
5. The hook sits in a Mutex<Option<Arc<..>>> touched only on the pressure path. Clone the Arc and release the mutex before calling it. A second on_pressure replaces the first.
6. metrics.rs: counter!, gauge! and histogram! each make one static per call site, registered in a global list on first use. Counter: 8 cache-line-padded shards, relaxed. Gauge: one i64. Histogram: 8 sub-buckets per power of two over the full u64 range, about 4 KB, with count, sum and max. snapshot() merges entries with the same name and returns them sorted. Names must match area_thing_unit in lower case; check it in a test, not at run time. Use std atomics here always, because loom's cannot live in a static.

Tests to write:
- prop_settings.rs (property): for random valid settings, writing them as TOML and as variables loads the same values; the last source wins; a random unknown key is always refused and the message holds the key and not the value. No two keys map to one variable name.
- prop_budget.rs (property): 8 threads reserve, grow, shrink and drop at random. At no moment is usage().used_total over total. After all drops every line is 0. With the Cache holding everything, a request inside another line's floor calls the hook and succeeds. A hook that frees nothing gives OverBudget and leaves the counts unchanged. bytes = u64::MAX is OverBudget.
- loom_budget.rs (#![cfg(loom)]): two threads race for the last bytes and exactly one wins; reserve against drop never loses a byte; two lines growing past their floors never push committed over total.
- unit: histogram percentiles are within 12.5% on a known set; eight threads adding to one counter lose nothing.
Take proptest's rng_seed from TEST_SEED, default 1, and print it on failure. testkit is not ready in this stage.

Check: `cargo fmt --all --check && cargo clippy -p base --all-targets --all-features -- -D warnings && cargo test -p base --all-features && RUSTFLAGS="--cfg loom" cargo test -p base --release --test loom_budget --target-dir target/loom`

Do not build: reading config.toml from disk (crates/env/src/settings_file.rs), session SET (M12), budget floors for more memory (M06-S2), key encoding (M01-S3).

Done when: the check passes, loom explores every interleaving of its three tests, and no code path in budget.rs takes a lock unless a request failed first.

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

## M01-S8 Prove the safety net catches planted bugs

- **Kind:** Build
- **Category:** Tests
- **Stage:** 4
- **Runs after:** M01-S3, M01-S4, M01-S5, M01-S6, M01-S7, M01-S9

### Files

- Add: `crates/testkit/tests/planted/mod.rs`
- Add: `crates/testkit/tests/planted/store.rs`
- Add: `crates/testkit/tests/crash_planted.rs`
- Add: `crates/testkit/tests/model_planted.rs`
- Add: `crates/testkit/tests/mem_planted.rs`
- Add: `crates/testkit/tests/fuzz_planted.rs`
- Add: `crates/testkit/tests/loom_planted.rs`
- Add: `crates/base/tests/fuzz_quick.rs`
- Add: `crates/env/tests/it_settings.rs`
- Change: `crates/env/tests/it_disk_rules.rs`
- Add: `docs/testing.md`

### How

1. Write a tiny store that counts durably, small enough to read in one sitting.
2. Give it a switch for each classic mistake: no sync, no folder sync, accepting torn data and so on.
3. Check that each mistake is found by the tool meant for it, and that the correct store passes everything.
4. Put the simulated disk through the same rules as the real one.
5. Write the guide to testing, with this store as its example.

### Why

A test tool that never fails proves nothing. This is the evidence that a green run means something before the real engine depends on it.

### Impact

The safety net is proven, and `docs/testing.md` shows later sessions how to use it. It closes M01 and lets M03-S3 start on tested ground. Amber tier: test code only, but if a planted bug slips through, later crash tests cannot be trusted.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M01-S8 of docs/development-plan/M01-foundations.md.

Read first: docs/development-plan/00-contracts.md A2 to A5 and B0; DATABASE_SPEC.md 10; crates/testkit/src/ (all modules), crates/env/src/lib.rs, crates/env/src/sim/, crates/base/src/budget.rs, crates/base/src/fuzz.rs, crates/env/tests/it_disk_rules.rs and crates/env/src/settings_file.rs.

Goal: Show that the test tools find real mistakes. Build a tiny durable store with a switch for each classic bug, and prove that each bug is caught by the matching tool within its default seeds while the correct store passes.

Files:
  - Add crates/testkit/tests/planted/mod.rs, crates/testkit/tests/planted/store.rs
  - Add crates/testkit/tests/crash_planted.rs, crates/testkit/tests/model_planted.rs, crates/testkit/tests/mem_planted.rs, crates/testkit/tests/fuzz_planted.rs, crates/testkit/tests/loom_planted.rs
  - Add crates/base/tests/fuzz_quick.rs, crates/env/tests/it_settings.rs
  - Change crates/env/tests/it_disk_rules.rs
  - Add docs/testing.md

Build:
1. store.rs, under 300 lines: CounterStore holds named counters. enum Bug { None, SkipSync, SkipDirSync, AcceptTorn, IgnoreSyncError, ReadPastBudget, DecoderOffByOne, LostUpdate }. open(env: &Env, budget: &Arc<Budget>, bug: Bug) -> Result<CounterStore>; add(name, by) -> Result<i64>; get(name) -> i64; compact(). One code path, with the wrong branch chosen by the bug, so the difference is easy to read.
2. File "counters.log": 16-byte header (8 magic bytes, version u16, zeros, FNV-1a checksum), then records: length u16, name, by i64, FNV-1a 64 checksum over the rest. No product name in it. add appends one record, syncs, then returns: Ok means durable. A failed sync stops all later adds until reopen. open creates a missing file and syncs it and the folder, reads the file in 4 KB steps under a BudgetLine::Query reservation, stops at the first bad record and cuts the file there, then syncs. compact writes one record per counter to "counters.new", syncs it, renames it over the log and syncs the folder before the next add.
3. The bugs: SkipSync returns before the sync. SkipDirSync leaves out the folder sync after the rename. AcceptTorn does not check the checksum. IgnoreSyncError returns Ok when the sync failed. ReadPastBudget reads the whole file at once without a reservation. DecoderOffByOne reads one byte past the record. LostUpdate drops an add to the counter with the empty name once a compaction has happened.
4. Every test that expects a bug uses testkit::first_failure and asserts Some, with a message that names the bug. Every such test has a twin that runs the same body with Bug::None for the full default seeds and asserts None. If the correct store fails, the store or a tool is wrong: find out which and report it. If a planted bug is not caught, that is a finding about the tool. Do not raise the seed count or change the bug to make it pass; stop and report it.

Tests to write:
- crash_planted.rs, suite "planted", 200 seeds: random adds and compactions by up to 3 tasks sharing the store, power cut after a random number of disk calls, reopen, compare. Each counter must equal the acknowledged adds, plus possibly the adds that were in flight or returned an error. Catches SkipSync, SkipDirSync and AcceptTorn. With sync_error_rate 0.05 it catches IgnoreSyncError.
- crash_planted.rs: crash again during reopen, three times in a row, then compare. The correct store gives the same counters.
- model_planted.rs: against a BTreeMap, with the names "", "a" and "b", catches LostUpdate and prints at most 4 operations after shrinking.
- mem_planted.rs: opening an 8 MB log stays under 256 KB of heap growth for the correct store and is caught going over for ReadPastBudget.
- fuzz_planted.rs: the decoder under testkit::fuzzrun::quick; DecoderOffByOne is caught in a child process, the correct decoder survives 20,000 inputs.
- loom_planted.rs (#![cfg(loom)]): a counter that loads, compares and then stores, instead of compare-and-swap, goes over its limit in some interleaving and loom reports it. The same test on the real Budget passes.
- fuzz_quick.rs in base: key_decode and settings_parse.
- it_settings.rs in env, on the simulator: load_settings with no config.toml gives the defaults, reads a file, and refuses an unknown key, a file over 1 MB and one that is not UTF-8.
- it_disk_rules.rs: run rules() on Sim::new(seed, Faults::none()) for 20 seeds. If the simulator and the real disk disagree, stop and report which rule. Do not edit rules() to fit either.

docs/testing.md, under 250 lines: which kind of test to choose, from the table in A4 plus loom; for each, a short example from this store and the command that runs it; how to replay a seed and read a trace; the environment variables TEST_SEED, TEST_SEEDS, TEST_SEED_START, TEST_TRACE, FUZZ_INPUT, GOLDEN_WRITE; the rules that surprise people (testkit only from tests/ folders, one measured section at a time, no lock across wait_until, bench group names are unique); what to do when a nightly issue appears.

Check: `cargo xtask check base env testkit xtask --fuzz key_decode,settings_parse --sim planted`

Do not build: any part of the engine, new features in testkit or the simulator, golden files for this store.

Done when: the check passes, every planted bug is caught by the tool named for it inside the default seeds, the correct store passes all of them, and M01-S8.md lists for each bug the tool, the first failing seed and the replay line.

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

After every slice has merged, the owner does these by hand.

- **Require green CI.** Run `gh api -X PUT repos/offshootdb/offshootdb/branches/main/protection -F "required_pull_request_reviews[required_approving_review_count]=0" -F enforce_admins=true -F "required_status_checks[strict]=true" -f "required_status_checks[contexts][]=ci-ok" -F restrictions=null`. If you chose nightly runs, also run `gh variable set NIGHTLY --body on --repo offshootdb/offshootdb`.
- **The one command.** On a clean `main`, run `cargo xtask check base env testkit --sim planted`. The last line is `CHECK PASSED`. Above it is a list of skipped tests, and on a Mac it holds only tests marked "linux only" or "slow".
- **CI refuses a bad change.** On a scratch branch, add ten spaces in front of a line of Rust, push and open a pull request. The format step fails, `ci-ok` is red and the merge button is blocked. Close the pull request.
- **A failure can be replayed.** Take a planted bug's replay line from `docs/decisions/M01-S8.md`. Run it twice with `TEST_TRACE=1` in front and send each output to a file. `diff` on the two trace parts shows nothing.
- **Linux from the Mac.** Run `cargo xtask linux cargo test -p env`. It passes inside the Linux machine, and the test that needs `io_uring` ran and was not skipped. Then stop the machine with `limactl stop dev` and run it again: it tells you how to start it and does not pretend to pass.
- **The name stays in one file.** Write the product name in a comment of any Rust file other than `branding.rs`, then run `cargo xtask check base`. It ends in `CHECK FAILED` and names the file and line. Undo it.
- **The licence rule bites.** On a scratch branch, add any GPL-3.0 crate from crates.io to `crates/base/Cargo.toml` and run `cargo xtask check base`. The licence step fails and names the crate. Delete the branch.
- **Break the safety net yourself.** In `crates/testkit/tests/planted/store.rs`, remove the sync from the correct store's `add`, then run `cargo xtask sim planted --seeds 200`. It fails and prints a seed. Put the line back and see it pass.
