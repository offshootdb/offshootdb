# M02 · Benchmark lab

**Goal:** A machine, a set of approved datasets, fairly configured rivals and measuring code that can be trusted. Every later gate is judged with these parts.<br>
**Phase:** 1, block format and compression benchmark<br>
**Depends on:** nothing<br>
**Spec:** sections 8, 11, 12; the measuring behind targets T1 to T6<br>
**Switches:** none<br>
**Reserved ids:** none<br>
**Goes live when:** the owner signs M02-S7. The lab is a tool. Nothing in it ships with the product.

M02-S1 can start on the same day as M01-S1. M02-S2 waits for the workspace from M01-S2. Merge M01-S3 (key encoding) before M02-S5, and M01-S7 (`xtask`) before M02-S7.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M02-S1 | Rent and check the lab machine | Owner | 1 | none |
| M02-S2 | Scaffold: records, dataset manifests, lab commands | Build | 2 | M02-S1, M01-S2 |
| M02-S3 | Lab machine set-up and facts | Build | 3 | M02-S2 |
| M02-S4 | Choose the real datasets and approve their licences | Owner | 3 | M02-S2 |
| M02-S5 | Rivals with fair settings | Build | 3 | M02-S2, M01-S3 |
| M02-S6 | Measuring that can be trusted | Build | 3 | M02-S2 |
| M02-S7 | Check the rivals and the numbers by hand | Owner | 4 | M02-S3, M02-S4, M02-S5, M02-S6, M01-S7 |

## M02-S1 Rent and check the lab machine

- **Kind:** Owner
- **Category:** Lab machine
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `lab/machine/this-machine.example.toml`
- Add: `docs/decisions/M02-S1.md`

### How

1. Rent one x86_64 Linux server that you do not share with anyone.
2. Confirm its processor, memory, drives and kernel with the commands below.
3. Measure the raw speed of the drive before any of our software touches it.
4. Lock down sign-in and set a spend limit.
5. Say yes or no to three helper crates the benchmark tools need.
6. Paste the prompt with your results. It records the facts in the repository, without any address or account data.

### Why

Target T2 is a p99 point read under 1 ms. A drive whose own p99 is slower than that can never show it, and a shared cloud disk gives a different p99 every hour. The machine has to be known and quiet before a number means anything.

### Impact

Every later result is tied to one described machine. It unblocks M02-S2. Green tier: documents only, no code.

### Owner checklist

- [ ] Choose a bare metal server, not a virtual machine: x86_64, at least 8 physical cores with AVX2 (AVX-512 is a plus), at least 64 GB of RAM, and at least two local NVMe drives, one of them with 1.5 TB free that will hold nothing but the lab. Prefer data centre drives with power loss protection. Latitude.sh and Scaleway Elastic Metal are two providers to look at. Prices and stock change, so check them on the day.
- [ ] Choose hourly or monthly billing. Set a spend limit or a billing alert, and put a reminder in your calendar to cancel the server. On most bare metal offers, switching the server off does not stop the bill. Only deleting it does.
- [ ] Install a current Ubuntu LTS or Debian stable with kernel 6.1 or newer. Put the system on the smaller drive.
- [ ] Allow SSH keys only. Set `PasswordAuthentication no`, restart SSH, and check with `sudo sshd -T | grep -i passwordauthentication`. A good result is `passwordauthentication no`. Close every port except SSH in the firewall.
- [ ] Run `systemd-detect-virt`. A good result is `none`.
- [ ] Run `uname -r` (6.1 or newer), `stat -fc %T /sys/fs/cgroup` (`cgroup2fs`) and `cat /proc/sys/kernel/io_uring_disabled` (`0`, or no such file on older kernels).
- [ ] Run `lscpu`, `free -h` and `grep -o -w -E 'avx2|avx512f|avx512vbmi' /proc/cpuinfo | sort -u`. At least `avx2` must appear.
- [ ] Run `sudo nvme list` and `lsblk -o NAME,MODEL,SIZE,MOUNTPOINTS`, then `sudo nvme smart-log /dev/<drive>`. A good result is `critical_warning: 0` and `media_errors: 0`.
- [ ] Format the lab drive with ext4 and mount it at `/lab` with `noatime`. This erases the drive, so read its name twice. Check that it is not the system drive.
- [ ] Measure the raw drive: `fio --name=qd1 --filename=/lab/fio.dat --size=200G --rw=randread --bs=4k --iodepth=1 --ioengine=io_uring --direct=1 --runtime=300 --time_based --percentile_list=50:99:99.9`. Write down p50, p99 and p99.9 in microseconds. A point read needs two rounds of reads plus our own work, so treat a p99 above 400 microseconds as a reason to ask for another machine.
- [ ] Measure it while it is being written: the same command with `--name=mixed --rw=randrw --rwmixread=70 --iodepth=16`. Write down the read p99.
- [ ] Measure a durable write: `fio --name=sync --filename=/lab/sync.dat --size=4G --rw=write --bs=4k --fdatasync=1 --ioengine=psync --runtime=60 --time_based`. Write down the p99 of the sync. A very low number usually means the drive has power loss protection. Check the drive's data sheet as well. Then delete both files.
- [ ] Decide on three helper crates for the benchmark tools. None of them reaches the product. `serde_json` (MIT or Apache-2.0) reads and writes the JSON result files that contracts A8 asks for. `arrow-array`, `arrow-buffer` and `arrow-schema` (Apache-2.0) are already pulled in by the `parquet` crate and let us use its fastest reader, which is the fair one to compare with. `aws-lc-rs`, already allowed for the engine, computes SHA-256 of the datasets.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S1 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A8, A10, B23 and B25 item 9; DATABASE_SPEC.md 2, 8 and 11; docs/decisions/README.md if it exists.

Results from the owner (fill in before pasting):
- Processor model: ____
- Physical cores and threads: ____
- SIMD flags found (avx2, avx512f, avx512vbmi): ____
- RAM in GB: ____
- Output of systemd-detect-virt: ____
- Distribution and kernel version: ____
- Cgroup file system type, and io_uring_disabled value: ____
- System drive model and size: ____
- Lab drive model, size and free space: ____
- Lab drive file system and mount options: ____
- fio random read, queue depth 1, p50 / p99 / p99.9 in microseconds: ____
- fio mixed run, read p99 in microseconds: ____
- fio sync write, p99 of the sync in microseconds: ____
- Power loss protection (yes, no or unknown): ____
- Billing (hourly or monthly), spend limit set (yes or no): ____
- Password sign-in off (yes or no): ____
- serde_json approved for bench and for tests in datagen (yes or no): ____
- arrow-array, arrow-buffer and arrow-schema approved for bench (yes or no): ____
- aws-lc-rs approved in bench for SHA-256 (yes or no): ____
- Decided by (GitHub login) and date: ____

Goal: Record the lab machine and the three dependency decisions, so that later slices and every result file can refer to them.

If a blank is empty, stop and ask for it. Never fill one in yourself, estimate it, or run a command to replace it.

Files:
  - Add lab/machine/this-machine.example.toml
  - Add docs/decisions/M02-S1.md

Write:
1. lab/machine/this-machine.example.toml, a template that the owner copies to lab/machine/this-machine.toml on the lab machine. Top-level keys: label = "lab-1", arch, cpu_model, cores, threads, simd (list), ram_gb, virtualised, distro, kernel, system_drive, lab_drive, lab_filesystem, lab_mount_options, power_loss_protection, turbo ("on", "off" or "unset"), work_dir = "/lab/work", datasets_dir = "/lab/datasets", postgres_bin = "/usr/lib/postgresql/18/bin". A table [fio] with randread_qd1_p50_us, randread_qd1_p99_us, randread_qd1_p999_us, mixed_read_p99_us, sync_p99_us. Set turbo to "unset"; M02-S3 explains how to fill it. One comment line above each key says what it is and which command shows it.
2. docs/decisions/M02-S1.md in the format of contracts A10: the machine and why it was chosen, what was rejected (cloud virtual machines, because shared disks make p99 meaningless), the measured drive numbers with their fio commands, and one line for each dependency decision with its purpose and licence.
3. In the same decision file compare the measured queue depth 1 p99 with target T2, quoted exactly: "p99 point read under 1 ms". Say in one sentence how much room the drive leaves for two rounds of reads. Do not say that T2 can or will be met.
4. If the machine misses a requirement (virtualised is not "none", kernel older than 6.1, no avx2, less than 64 GB of RAM, cgroup file system other than cgroup2fs, io_uring disabled, or drive p99 of 1 ms or more), write it under a heading "Problems" and tell the owner in your final answer. Do not soften it.

Leave out of both files: IP addresses, host names, provider account data, serial numbers, prices, e-mail addresses.

Check: none (documents only)

Do not build: scripts for the machine (M02-S3), any Rust code (M02-S2), or this-machine.toml itself, which never enters the repository.

Done when: both files exist, every value in them comes from a filled blank, and every missed requirement is named.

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

## M02-S2 Scaffold: records, dataset manifests, lab commands

- **Kind:** Build
- **Category:** Benchmark tools
- **Stage:** 2
- **Runs after:** M02-S1, M01-S2

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `crates/bench/Cargo.toml`
- Change: `crates/bench/src/lib.rs`
- Add: `crates/bench/src/main.rs`
- Add: `crates/bench/src/record.rs`
- Add: `crates/bench/src/runs.rs`
- Add: `crates/bench/src/manifest.rs`
- Add: `crates/bench/src/latency.rs`
- Add: `crates/bench/src/measure.rs`
- Add: `crates/bench/src/cgroup.rs`
- Add: `crates/bench/src/compare.rs`
- Add: `crates/bench/src/report.rs`
- Add: `crates/bench/src/baseline.rs`
- Add: `crates/bench/src/rivals/mod.rs`
- Add: `crates/bench/src/rivals/rocksdb.rs`
- Add: `crates/bench/src/rivals/sqlite.rs`
- Add: `crates/bench/src/rivals/duckdb.rs`
- Add: `crates/bench/src/rivals/parquet.rs`
- Add: `crates/bench/src/rivals/postgres.rs`
- Add: `crates/bench/tests/it_record.rs`
- Add: `crates/bench/tests/it_manifest.rs`
- Add: `lab/.gitignore`
- Add: `lab/README.md`
- Add: `lab/datasets/README.md`
- Add: `lab/rivals/README.md`
- Add: `lab/results/README.md`

### How

1. Add the benchmark dependencies, with every rival behind the feature `rivals`.
2. Write the result record completely: what is stored, how the commit is read, and when a record may not count.
3. Write the dataset manifest completely: what it holds, and why an unapproved or altered file is refused.
4. Fix the signatures for measuring, comparing, reporting and rivals. Leave the bodies as `NotSupported`.
5. Add one program, `bench`, that lists and starts named runs.

### Why

Three sessions work on rivals, measuring and scripts at the same time after this. They can only do so if the types between them are already fixed.

### Impact

Named runs, result files and dataset checks exist. It unblocks M02-S3 to M02-S6, and later M04-S1. Amber tier: it adds dependencies and defines the record every gate is judged on.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S2 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A1, A3, A5, A8, A9, B0, B1, B23, C2; DATABASE_SPEC.md 8, 11, 12; docs/decisions/M02-S1.md; lab/machine/this-machine.example.toml; crates/bench/ and crates/base/src/ (from M01-S2); xtask/src/lab.rs.

Goal: Create the frame of the benchmark crate and the lab folders. Records and manifests are finished here. Measuring and rivals get final signatures and return NotSupported.

Files:
  - Change Cargo.toml, Cargo.lock, crates/bench/Cargo.toml, crates/bench/src/lib.rs
  - Add crates/bench/src/main.rs, crates/bench/src/record.rs, crates/bench/src/runs.rs, crates/bench/src/manifest.rs
  - Add crates/bench/src/latency.rs, crates/bench/src/measure.rs, crates/bench/src/cgroup.rs, crates/bench/src/compare.rs, crates/bench/src/report.rs, crates/bench/src/baseline.rs
  - Add crates/bench/src/rivals/mod.rs, crates/bench/src/rivals/rocksdb.rs, crates/bench/src/rivals/sqlite.rs, crates/bench/src/rivals/duckdb.rs, crates/bench/src/rivals/parquet.rs, crates/bench/src/rivals/postgres.rs
  - Add crates/bench/tests/it_record.rs, crates/bench/tests/it_manifest.rs
  - Add lab/.gitignore, lab/README.md, lab/datasets/README.md, lab/rivals/README.md, lab/results/README.md

Build:
1. Dependencies: serde, toml, clap, rand_chacha, serde_json, aws-lc-rs (SHA-256 only). Behind the feature `rivals`, off by default: rocksdb (zstd), rusqlite (bundled), duckdb (bundled), parquet (arrow, zstd, snap), arrow-array, arrow-buffer, arrow-schema, postgres. If docs/decisions/M02-S1.md lacks a yes for serde_json, the arrow crates or aws-lc-rs, stop and ask. If cargo-deny refuses a transitive licence, or two zstd-sys versions collide, stop and name the crate. Never widen deny.toml.
2. record.rs, complete: RunRecord and Metric exactly as A8. Machine { label, cpu_model, sockets, cores, threads, simd, ram_bytes, swap_bytes, kernel, distro, virtualised, governor, turbo: Option<bool>, smt, drives: Vec<Drive { name, model, bytes, scheduler }>, filesystem, mount_options, fio: Option<Fio { p50_us, p99_us, p999_us, taken_utc }> }. SystemInfo { name, version, settings: BTreeMap<String, String> }. DatasetInfo { name, source, rows, raw_bytes, scale, sha256: Option<String> }. Unknown fields are errors. Metric.runs holds one value per full run: the p99 for a latency, the value itself otherwise. Better::of(unit): lower is better for bytes, nanos, micros and seconds, higher for per_second and bytes_per_second; any other unit is InvalidArgument.
3. RunRecord::start fills the time, commit and dirty from git. dirty is true for any changed tracked file and any untracked file outside lab/results. write(dir) refuses a non-finite number, writes a temporary file, then links it to the first free `<YYYY-MM-DD>-<n>.json`, so it never overwrites. gate_problems() lists: dirty, fewer than 3 runs in a metric, missing machine facts, virtualised other than "none".
4. runs.rs: RunArgs { seed, scale: Option<u64> (each run has its own default), runs, work_dir, datasets_dir, out_dir, postgres_bin, machine }. RunDef { name, about, run: fn(&RunArgs) -> Result<Vec<PathBuf>>, judge: Option<fn(&[RunRecord]) -> Result<Verdict>> }. Verdict { gate, conditions: Vec<Condition { dataset, rule, measured: Option<f64>, limit, unit, passed }>, blocked: Vec<String> }. RUNS holds `baseline`.
5. main.rs: `bench list`, `bench run <name> [--seed] [--scale] [--runs 3]`, `bench report <files>`, `bench compare <before> <after>`, `bench judge <name> <files>`, `bench dataset verify <name>`. `run` needs lab/machine/this-machine.toml and lab/machine/facts.json. Exit codes: 0, 1 failure, 2 usage, 3 a verdict that is not a pass. `cargo xtask lab <run>` is meant to start `cargo run --release -p bench --features rivals -- run <run>`. If a finished xtask/src/lab.rs does something else, report it and leave it alone.
6. manifest.rs, complete: name, kind (text, table, vectors), licence, licence_url, approved_by, approved_on, rows, key (column names, or "#row" for the row number), [[files]] { url, file, sha256, bytes }, [[columns]] { source, name, type, nullable }. Types: bool, i16, i32, i64, f32, f64, text, json, date, timestamp, timestamptz, uuid, decimal(p,s), vector(n). load(name) refuses unknown keys, an empty approval, a file name with a separator or "..", and a name that is not [a-z0-9-]. verify(dir) checks length, then SHA-256, in 1 MB pieces, and returns the paths or Corrupt.
7. Stub signatures. Histogram { new, record(ns), merge, quantile(q) -> Option<u64>, count, max, mean }. open_loop(cfg: &OpenLoop { metric, system, rate_per_sec, workers, warm_up, min_time, runs }, make: &dyn Fn(usize) -> Result<Worker>) -> Result<Load { offered, achieved, saturated, metric }>. throughput(cfg: &Throughput { metric, system, unit, warm_up, min_time, runs }, op: &mut dyn FnMut() -> Result<u64>) -> Result<Metric>. Worker is a boxed FnMut(u64) -> Result<()> + Send. CgroupUse::read(). compare(before, after) -> Result<Comparison { ratio, low, high, change }>, Change { Faster, Slower, NoClearChange, TooFewRuns }. markdown(records, ours) -> Result<String>. baseline::run.
8. rivals/mod.rs, complete. trait Rival: Send { name, version, settings, load(&mut self, schema: &TableSchema, rows: &mut dyn Iterator<Item = Result<Batch>>) -> Result<u64>, settle(&mut self), size_on_disk(&self) -> Result<u64>, reader(&self) -> Result<Box<dyn RivalReader>> }. trait RivalReader: Send { point_read(&mut self, key, columns) -> Result<Option<Vec<Value>>>, scan(&mut self, columns, each: &mut dyn FnMut(&Batch) -> Result<()>) -> Result<u64>, decode_native(&mut self, columns) -> Result<u64> }. decode_native decodes from memory into the rival's own arrays and defaults to NotSupported. RivalOpts { dir, profile, cache_bytes, threads, postgres_bin }. open(name, opts), profiles(name), ALL. Without the feature, open returns NotSupported("bench feature rivals").
9. lab/.gitignore: machine/this-machine.toml, machine/facts.json, datasets/files/, work/. The README files give the manifest format, the settings table (setting, value, default, reason, source) and the record rules of A8.

Tests to write:
- it_record.rs (integration): round trip; NaN refused; two writes on one day give -1 and -2; the dirty rule in a temporary git repository; each gate problem alone.
- it_manifest.rs (integration): a good manifest; each refusal in step 6; one changed byte gives Corrupt; every .toml file in lab/datasets loads (none exists yet).
- unit: run names are unique; every stub returns NotSupported.

Check: `cargo xtask check bench` once M01-S7 is merged. Before that: `cargo fmt --all --check && cargo clippy -p bench --all-targets -- -D warnings && cargo test -p bench`. In both cases also `cargo check -p bench --features rivals`.

Do not build: adapters (M02-S5), measuring (M02-S6), machine scripts (M02-S3), manifests (M02-S4), generators (M04).

Done when: the check passes, `bench list` prints baseline, and an unapproved or altered dataset is refused.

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

## M02-S3 Lab machine set-up and facts

- **Kind:** Build
- **Category:** Lab scripts
- **Stage:** 3
- **Runs after:** M02-S2

### Files

- Add: `lab/machine/setup.sh`
- Add: `lab/machine/facts.sh`
- Add: `lab/machine/run-in-64m.sh`
- Add: `lab/machine/quiet.sh`
- Add: `lab/machine/drop-caches.sh`
- Add: `lab/machine/README.md`
- Add: `lab/machine/tests/run.sh`
- Add: `lab/machine/tests/fixtures/`
- Add: `crates/bench/tests/it_lab_scripts.rs`

### How

1. One script sets the machine up for steady numbers, and can be run again safely.
2. One script writes down what the machine is, in the form the result record expects.
3. One script refuses to start a run on a busy or badly tuned machine.
4. One script runs a program inside 64 MB with swap off, and proves the limit was applied.
5. Test all of them against a pretend machine made of small files and fake commands.

### Why

A result from a machine that was busy, throttled or swapping looks like any other number. The scripts make such a run impossible to start by accident.

### Impact

Runs start from a known state and carry the machine's facts. It unblocks M02-S7 and the 64 MB runs of M09. Amber tier: one script runs as root on the lab machine, so read it before running it.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S3 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A5, A8, A9, B25 item 9; DATABASE_SPEC.md 2 and 11; docs/decisions/M02-S1.md; lab/machine/this-machine.example.toml; crates/bench/src/record.rs (Machine, Drive and Fio are the exact field names facts.sh must write); lab/README.md.

Goal: Write the scripts that prepare the lab machine, describe it, and guard each run.

Files:
  - Add lab/machine/setup.sh, lab/machine/facts.sh, lab/machine/run-in-64m.sh, lab/machine/quiet.sh, lab/machine/drop-caches.sh, lab/machine/README.md
  - Add lab/machine/tests/run.sh, lab/machine/tests/fixtures/
  - Add crates/bench/tests/it_lab_scripts.rs

Build:
1. All scripts: bash, `set -euo pipefail`, clean under shellcheck, `--help`, and errors that say what to do next. They read values from lab/machine/this-machine.toml (path can be replaced with LAB_TOML). System files are read below ${LAB_ROOT:-} so tests can point them at a fixture folder. Keep facts.sh and quiet.sh within bash 3.2, because the tests also run on macOS.
2. setup.sh (root, Ubuntu or Debian, refuses anything else; safe to run twice; `--dry-run` prints each action). It installs build-essential, clang, libclang-dev, cmake, pkg-config, git, jq, fio, nvme-cli, shellcheck, the cpupower tool, and PostgreSQL 18 from the PostgreSQL project's apt repository with its signing key. It then stops and disables the packaged PostgreSQL service, because the benchmark starts its own. It turns swap off now and comments it out in /etc/fstab after saving a copy. It disables the automatic apt timers. It creates work_dir and datasets_dir for the calling user. It never formats, partitions or mounts a drive.
3. setup.sh also installs a systemd unit, lab-tune.service, that sets the performance governor and the `none` I/O scheduler on NVMe drives at every boot. Turbo is applied only when this-machine.toml says "on" or "off".
4. setup.sh installs a root-owned copy of drop-caches.sh in /usr/local/lib/lab/, plus a sudoers file, checked with `visudo -c`, that lets the lab user run exactly that copy, without arguments and without a password. It must not name a script inside the repository: a branch could change that script and gain root. It must not name run-in-64m.sh, which starts any command it is given. For that script it runs `loginctl enable-linger` for the lab user instead.
5. facts.sh writes lab/machine/facts.json through a temporary file, with exactly the fields of Machine. Sources: lscpu, /proc/meminfo, uname -r, /etc/os-release, systemd-detect-virt, /sys/block/*/{size,device/model,queue/scheduler}, findmnt for work_dir, the cpufreq governor and turbo files, the SMT file. turbo is null when the kernel does not say. `--fio` also runs a 60 second queue depth 1 random read with direct I/O and stores p50, p99 and p99.9. It never writes a host name, an address, a serial number or a user name. Build the JSON with jq, never by joining strings.
6. quiet.sh exits 0 when the machine is ready. Otherwise it exits 1 and prints every reason, not only the first: 1-minute load average of 0.5 or more; a governor other than performance; swap in use; a scheduler other than none on the lab drive; turbo different from this-machine.toml; an apt or dpkg process running; less free space on work_dir than `--need-gb` (default 200); drive temperature of 70 degrees Celsius or more (from /sys/class/hwmon, which needs no root); and, with `--fio`, a 10 second random read whose p99 is over 1.5 times randread_qd1_p99_us. `--wait <seconds>` tries again every 10 seconds, because a build has often just finished.
7. drop-caches.sh: sync, then write 3 to /proc/sys/vm/drop_caches. Fail clearly when not root.
8. run-in-64m.sh [--mb N] -- <command>: systemd-run --user --scope with MemoryMax (default 64M) and MemorySwapMax=0, so the command never runs as root. Inside the scope, first read memory.max and memory.swap.max back and stop with exit code 125 when they differ from what was asked. After the command, print peak bytes from memory.peak and the oom and oom_kill counts from memory.events to stderr. If oom_kill is above 0, exit 137. Otherwise return the command's own exit code. README.md says that page cache and the wrapper shell count towards the limit.
9. README.md: the order for a new machine (copy the example file, setup.sh, reboot, facts.sh --fio, quiet.sh), what each refusal means, how to undo setup.sh, and how to choose turbo: "off" gives steadier numbers, "on" is how customers run. The owner picks once and never changes it between two runs that are compared.

Tests to write:
- lab/machine/tests/run.sh with fixtures (a pretend /proc, /sys and /etc, and fake lscpu, uname, findmnt, systemd-detect-virt in a bin folder): facts.sh gives the expected JSON; a machine without cpufreq still gives valid JSON; quiet.sh passes on the good fixture and names both reasons on one with high load and swap; setup.sh --dry-run changes nothing and never prints mkfs; no output holds the fixture's host name or serial number.
- crates/bench/tests/it_lab_scripts.rs (integration): runs run.sh; parses the expected facts file into Machine, so a renamed field breaks the test; runs shellcheck on every script, and prints that it skipped this when shellcheck is missing.
- same file, Linux only, ignored elsewhere: run-in-64m.sh kills a program that touches 100 MB, and exits 137.

Check: `cargo xtask check bench` once M01-S7 is merged. Before that: `cargo fmt --all --check && cargo clippy -p bench --all-targets -- -D warnings && cargo test -p bench`. Also `shellcheck lab/machine/*.sh lab/machine/tests/run.sh`. If shellcheck is missing, ask the person to install it.

Do not build: reading cgroup files from Rust (M02-S6), registering a CI runner (M02-S7), any change to xtask.

Done when: the fixture tests pass, shellcheck is clean, and no script names a drive to erase.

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

## M02-S4 Choose the real datasets and approve their licences

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 3
- **Runs after:** M02-S2

### Files

- Add: `lab/datasets/oasst1.toml`
- Add: `lab/datasets/nyc-yellow-taxi.toml`
- Add: `lab/datasets/dbpedia-openai-1m.toml`
- Add: `docs/decisions/M02-S4.md`

### How

1. Read the licence page of each candidate and decide yes or no.
2. Download the approved files to the lab machine, from an address that names an exact version.
3. Write down the size and SHA-256 of each file.
4. Paste the prompt. It writes one manifest per approved dataset. The data itself never enters the repository.

### Why

Generated data can make compression look better or worse than it is. The spec asks for at least one real dataset for text and one for tables, with checked licences. The licence is your decision, not a session's.

### Impact

M04 can load real data and refuses any file that was not approved or has changed. It unblocks M04-S3. Green tier: small text files only.

### Owner checklist

- [ ] Text: open `https://huggingface.co/datasets/OpenAssistant/oasst1`. Confirm the card says Apache-2.0 and lists 88,838 messages. The messages were written by volunteers and may contain personal remarks, so the files stay on the lab machine and are never quoted in results.
- [ ] Table: open the NYC TLC trip record page, `https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page`, and the terms it links to. There is no standard licence name, so read the terms and save the page as a PDF outside the repository. Choose three consecutive months of yellow taxi trips. Check that all three files have the same columns, since the city has added columns over the years.
- [ ] Vectors: open `https://huggingface.co/datasets/KShivendu/dbpedia-entities-openai-1M`. Confirm the card says MIT, 1 million rows and 1,536 dimensions. Then check two things the card does not settle: the terms of DBpedia, whose text it contains, and OpenAI's terms on using its embeddings.
- [ ] If you want a larger text set as well, for example a Wikipedia dump (CC BY-SA), note it as a wish. It gets its own manifest in a later pull request by the same steps.
- [ ] ClickBench's data is not on this list, because it has no clear dataset licence. Do not add it.
- [ ] For the two Hugging Face sets, copy the download address that contains the commit hash (`/resolve/<commit>/...`), not `main`, so the file cannot change under you.
- [ ] On the lab machine, download each approved set into its own folder: `mkdir -p /lab/datasets/oasst1 && cd /lab/datasets/oasst1 && curl -L --fail -O <url>`. The folder name is the dataset name. Repeat for `nyc-yellow-taxi` and `dbpedia-openai-1m`.
- [ ] Run `sha256sum *` and `stat -c '%s %n' *` in each folder and keep the output. Hugging Face shows a SHA-256 for each large file. Compare it. A good result is the same value.
- [ ] Get the column names and types of one file per set, for example with the DuckDB command line: `duckdb -c "DESCRIBE SELECT * FROM '<file>'"`, and the row count with `SELECT count(*)`.
- [ ] After the prompt's pull request is merged, run `cargo run -p bench -- dataset verify oasst1` on the lab machine, and the same for the others. A good result is no error. Then change one byte in a copy and see it refused.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S4 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A8 and A10; DATABASE_SPEC.md 11 and 12; lab/datasets/README.md (the manifest format); crates/bench/src/manifest.rs (what load refuses and which type names exist).

Results from the owner (fill in before pasting):
- oasst1 approved (yes or no), licence as shown, licence page address: ____
- oasst1 files (address with commit, file name, SHA-256, bytes) and total rows: ____
- oasst1 columns and types as DuckDB prints them: ____
- NYC yellow taxi approved (yes or no), terms in one sentence, terms page address: ____
- NYC yellow taxi months chosen, files (address, file name, SHA-256, bytes) and total rows: ____
- NYC yellow taxi columns and types as DuckDB prints them, the same in all files (yes or no): ____
- dbpedia-openai-1m approved (yes or no), licence as shown, licence page address: ____
- dbpedia-openai-1m: what you found on DBpedia's and OpenAI's terms: ____
- dbpedia-openai-1m files (address with commit, file name, SHA-256, bytes) and total rows: ____
- dbpedia-openai-1m columns and types as DuckDB prints them: ____
- Larger text set wanted later (name or none): ____
- Approved by (GitHub login) and date: ____

Goal: Turn the owner's approvals into one manifest per dataset, so that a benchmark can only load data that was approved and is unchanged.

If a blank is empty, stop and ask for it. Never look up a hash, a size, a row count or a licence yourself, and never fill one in. A dataset marked "no" gets no manifest: leave its file out and say so.

Files:
  - Add lab/datasets/oasst1.toml
  - Add lab/datasets/nyc-yellow-taxi.toml
  - Add lab/datasets/dbpedia-openai-1m.toml
  - Add docs/decisions/M02-S4.md

Write:
1. Each manifest in the exact format of lab/datasets/README.md. name equals the file name without .toml. approved_by and approved_on come from the last blank. SHA-256 values are 64 lower-case hexadecimal characters; if one is not, stop and ask.
2. oasst1.toml: kind text. Columns, in this order: message_tree_id (uuid), created_date (timestamptz), message_id (uuid), parent_id (uuid, nullable), role (text), lang (text), text (text). Key: message_tree_id, created_date, message_id. The file may publish ids and dates as text; name the target type here, and M04-S3 parses them. Leave out user_id and the review and label columns; a comment says that nothing about a person is needed.
3. nyc-yellow-taxi.toml: kind table. Key: "#row", because the data has no key of its own. Take every column in file order with the type that holds the published value without change: whole numbers i32 or i64, times timestamp, money and distances f64 as published, flags text. Do not turn a published float into a decimal, because that would change the data. Mark a column nullable unless the owner's facts show that it never is null.
4. dbpedia-openai-1m.toml: kind vectors. Key "#row". One column only: the embedding, as vector(1536). A comment says that the gate reports size only for embeddings, and that M18 adds the text columns if it needs them.
5. If a column named above is missing from the owner's list, or a type cannot hold the published value, stop and ask.
6. docs/decisions/M02-S4.md in the format of contracts A10: for each dataset the decision, the licence, the pages read, what remains uncertain (the upstream terms of dbpedia-openai-1m above all), and the rule that no dataset file, sample row or quoted message is ever committed. Record that ClickBench was rejected because its dataset licence is unclear, and any larger text set the owner wants later.

Check: `cargo test -p bench` (documents only otherwise; the manifests must load, which `cargo run -p bench -- dataset verify <name>` shows on the lab machine)

Do not build: loaders (M04-S3), downloads or scripts that fetch data. Do not open the addresses.

Done when: every approved dataset has a manifest whose values all come from the blanks, every refused one has none, and the decision file names what is still uncertain.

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

## M02-S5 Rivals with fair settings

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 3
- **Runs after:** M02-S2, M01-S3

### Files

- Change: `crates/bench/src/rivals/rocksdb.rs`
- Change: `crates/bench/src/rivals/sqlite.rs`
- Change: `crates/bench/src/rivals/duckdb.rs`
- Change: `crates/bench/src/rivals/parquet.rs`
- Change: `crates/bench/src/rivals/postgres.rs`
- Add: `crates/bench/tests/it_rivals.rs`
- Add: `lab/rivals/rocksdb.md`
- Add: `lab/rivals/sqlite.md`
- Add: `lab/rivals/duckdb.md`
- Add: `lab/rivals/parquet.md`
- Add: `lab/rivals/postgres.md`

### How

1. Put each of the five systems behind the same small interface.
2. Give each its best sensible settings, and try more than one where the best is not obvious.
3. Make each finish its background work before its size is read.
4. Write every setting down with its reason and source.
5. Prove with one shared test that each system returns exactly the rows it was given.

### Why

A win against a badly configured rival is worth nothing, and the spec forbids it. The settings have to be written down before the first comparison, so nobody can adjust them to fit a result.

### Impact

Any later run can load, settle, size and read five rivals through one interface. It unblocks M02-S7, M04-S1 and M09. Amber tier: the owner reads the settings files in M02-S7.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S5 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A4, A8, A9, B1, B23, C6; DATABASE_SPEC.md 8, 9 and 11; crates/bench/src/rivals/mod.rs (the traits are final); lab/rivals/README.md; crates/base/src/batch.rs and crates/base/src/types.rs.

Goal: Fill the five adapters and write one settings file for each. Every rival gets settings its own experts would call sensible.

Compiling these libraries needs a lot of memory. On a small machine set CARGO_BUILD_JOBS=2, or run this session on the lab machine.

Files:
  - Change crates/bench/src/rivals/rocksdb.rs, crates/bench/src/rivals/sqlite.rs, crates/bench/src/rivals/duckdb.rs, crates/bench/src/rivals/parquet.rs, crates/bench/src/rivals/postgres.rs
  - Add crates/bench/tests/it_rivals.rs
  - Add lab/rivals/rocksdb.md, lab/rivals/sqlite.md, lab/rivals/duckdb.md, lab/rivals/parquet.md, lab/rivals/postgres.md

Build:
1. Rules for all. Rows arrive sorted by key. load returns the row count. size_on_disk before settle is InvalidArgument. It adds up every file the system needs to serve the data and leaves out text logs. settings() returns every value actually used, read back from the system where it can be. Each file has a `pub const PROFILES: &[&str]`, the first one being the default. The caller tries all of them and keeps the smallest; the rejected sizes are reported too. An unknown profile is InvalidArgument. load into a folder that is not empty is AlreadyExists.
2. Same data, same meaning: integers, floats, dates and times keep their width; decimals are stored as the system's decimal, or as a scaled integer where it has none; uuid as 16 bytes; vectors as 32-bit floats. Each settings file has a table of our type against theirs.
3. RocksDB. Key: base::keyenc::encode_key (if that is still a stub, wait for M01-S3 and say so). Value: null bitmap, then the other columns; variable-length parts have a varint length. Profiles are the product of block size (16, 32, 64 KB) and number style (varint, fixed). zstd level 3 on all levels; at the bottommost level zstd with a 16 KB dictionary and 1.6 MB of training data. Partitioned index and filters, whole-key bloom filter of 10 bits, dynamic level sizes, direct reads and direct I/O for compaction, log off during load. settle: flush, compact the full range with the bottommost level forced, wait until no compaction is pending. Also report data, index and filter bytes from the table properties as settings, so a reader can see what each costs.
4. SQLite. Profiles: page size 4096, 8192 or 16384, each with and without WITHOUT ROWID. WAL mode, synchronous=FULL, prepared statements, one transaction per 10,000 rows. settle: ANALYZE, VACUUM, wal_checkpoint(TRUNCATE). A busy checkpoint is an error, not a warning.
5. DuckDB. Appender for loading, newest storage version, threads from RivalOpts, no primary key index because its own guide advises against one for bulk data; point reads then rely on zone maps, and the settings file says that this is not what DuckDB is for. settle: FORCE CHECKPOINT, close, open again.
6. Parquet. zstd level 3 always. Profiles: dictionary with plain fallback; dictionary with delta fallback (writer version 2); the same with byte stream split for floats and vectors. Row groups of 1,048,576 rows, page index on. decode_native reads the whole file into memory once when the reader is made, then decodes with the Arrow reader on one thread at batch sizes 1,024 and 8,192 and keeps the faster size. It passes every array to black_box. It converts nothing to our Batch, because that would charge Parquet for our format. point_read returns NotSupported.
7. PostgreSQL. Refuse any major version other than 18. initdb into dir, start with pg_ctl on a Unix socket inside dir with TCP off, stop on drop even after an error. It must not run as root: say so clearly. shared_buffers from cache_bytes, default_toast_compression=lz4, max_wal_size 16 GB, binary COPY, then the primary key. settle: VACUUM (FULL, FREEZE, ANALYZE), CHECKPOINT. Size is pg_total_relation_size.
8. Each lab/rivals file: version, every setting with value, default, reason and a link to the system's own documentation, what was considered and rejected, and a section "Where this may be unfair to the rival". Do not write any performance number there.

Tests to write:
- all in crates/bench/tests/it_rivals.rs (integration), which needs the feature `rivals`.
- one shared test, run for every rival and every profile: 5,000 rows with bool, i32, i64, f64 (NaN, -0, infinities), decimal, timestamptz, uuid, text with nulls and non-ASCII, bytes and vector(8). A scan returns the same rows in key order, 200 point reads match, a missing key gives None.
- 0 rows, 1 row, and one text value of 1 MB.
- size before settle fails; size after settle equals the files on disk; settle twice gives the same size.
- 100,000 compressible rows are smaller than their raw bytes in RocksDB, Parquet and DuckDB, which shows that compression is really on.
- PostgreSQL tests are ignored with the reason "needs PostgreSQL 18" and run when PG18_BIN is set. After a forced error no server process is left.

Check: `cargo xtask check bench` once M01-S7 is merged. Before that: `cargo fmt --all --check && cargo clippy -p bench --all-targets --features rivals -- -D warnings`. Then in both cases `cargo test -p bench --features rivals`, and with PostgreSQL 18 present `PG18_BIN=<folder> cargo test -p bench --features rivals -- --include-ignored postgres`.

Do not build: timing or statistics (M02-S6), the gate 1 run (M04-S4), limits for 64 MB (M09-S2).

Done when: every rival returns the rows it was given under every profile, and every setting in the code appears in its file with a reason.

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

## M02-S6 Measuring that can be trusted

- **Kind:** Build
- **Category:** Benchmark
- **Stage:** 3
- **Runs after:** M02-S2

### Files

- Change: `crates/bench/src/latency.rs`
- Change: `crates/bench/src/measure.rs`
- Change: `crates/bench/src/cgroup.rs`
- Change: `crates/bench/src/compare.rs`
- Change: `crates/bench/src/report.rs`
- Change: `crates/bench/src/baseline.rs`
- Add: `crates/bench/tests/prop_latency.rs`
- Add: `crates/bench/tests/it_measure.rs`
- Add: `crates/bench/tests/it_compare.rs`
- Add: `crates/bench/tests/it_baseline.rs`

### How

1. Count latencies in a small fixed table with less than 1% error.
2. Start each request at its planned time, and measure from that time, so a stall shows up in every request it delayed.
3. Compare two results with an interval, and say "no clear change" when the runs overlap.
4. Write a report that lists losses first.
5. Test the measuring itself with planted stalls and planted slowdowns.
6. Join the rivals and the measuring in one small `baseline` run.

### Why

Most benchmark mistakes flatter the author: a stalled client stops asking, an average hides the tail, noise is read as a win. If the tools have these faults, every gate has them too.

### Impact

Latency, throughput, memory and comparisons come from one tested place. It unblocks M02-S7, M04-S1 and every gate. Amber tier: a mistake here would bend every later decision.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S6 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A4, A8, C6; DATABASE_SPEC.md 2 and 11; crates/bench/src/record.rs, runs.rs, latency.rs, measure.rs, cgroup.rs, compare.rs, report.rs, baseline.rs (stubs with final signatures) and crates/bench/src/rivals/mod.rs. Background: Gil Tene on coordinated omission, and the bucket layout of HdrHistogram. Take ideas, not code.

Goal: Fill the measuring half of the benchmark crate, and prove that it finds what it should and stays silent on noise.

Files:
  - Change crates/bench/src/latency.rs, crates/bench/src/measure.rs, crates/bench/src/cgroup.rs, crates/bench/src/compare.rs, crates/bench/src/report.rs, crates/bench/src/baseline.rs
  - Add crates/bench/tests/prop_latency.rs, crates/bench/tests/it_measure.rs, crates/bench/tests/it_compare.rs, crates/bench/tests/it_baseline.rs

Build:
1. latency.rs. Values are nanoseconds. Below 128 each value has its own bucket. Above that, each power of two is split into 128 equal buckets, up to 2^40, so the error stays under 1%. The table never grows. A larger value goes in the last bucket and raises a `clamped` count that the report prints. quantile returns the middle of its bucket, never above the exact maximum. It returns None when fewer than 10 samples lie beyond the quantile, so p99.9 needs 10,000 samples. merge adds two tables.
2. measure.rs, open_loop. Request i is due at start + i / rate. Workers take the next number from one atomic counter, sleep until 50 microseconds before it is due, then spin. A late request starts at once. Latency is the finish time minus the due time, never minus the actual start. Requests due in warm_up run but are not counted. A run lasts at least min_time and ends when every request due by then has finished. Each of cfg.runs runs is complete and separate: its p99 goes in Metric.runs, while p50, p99, p99.9 and mean come from the merged table.
3. If a run finishes fewer than 98% of the offered requests per second, set saturated. The report must then print "could not keep up at N per second" in place of latencies. The first error from a worker ends the measurement with that error. A failed request never counts as a fast one.
4. throughput: call op until min_time has passed after warm_up; each run gives units per second. At least one full call per run.
5. Time comes from a small private trait with a real clock and a manual clock, so tests need no quiet machine.
6. cgroup.rs. Find the group from /proc/self/cgroup (version 2 line only), then read memory.max, memory.swap.max, memory.peak and memory.events. "max" becomes None. Parse from strings, so every system can test it. Off Linux read() is NotSupported; a missing memory.peak is NotFound.
7. compare.rs. With fewer than 5 runs on either side the answer is TooFewRuns: two sets of 3 runs separate by chance one time in ten. Otherwise draw 10,000 resamples of each side with a fixed seed, take the ratio of medians each time, and use the 2.5% and 97.5% points as the interval. Report Faster or Slower only when the interval excludes 1 and the ratio of the real medians differs from 1 by at least 2%. Respect Better::of(unit). Different units or names, or a median of zero or less, are InvalidArgument.
8. report.rs. markdown(): first machine, commit, seed, dataset and versions; then a section "Where we lose", naming every metric in which any rival is better, written even when empty; then the full table with p50, p99, p99.9, runs and samples; then settings and notes. A record with gate_problems() starts with a line that it does not count for a gate, and the reasons. A metric that one system lacks prints "not measured", never 0.
9. baseline.rs, the run behind `cargo xtask lab baseline`. Data: seeded rows (id i64 key, grp i32, amount f64, created timestamptz, body text of 40 to 200 bytes), 10 million by default, `--scale` sets the count. For each name in rivals::ALL and its default profile: load, settle, size_on_disk, full scan, then point reads of uniform random existing keys at 1,000 per second with 4 workers. Every one of the runs repeats all of it from an empty folder. Metrics: load_rows, scan_rows, size, point_read. A step that returns NotSupported becomes a note. Any other error ends the run. Compare each scan's row count and a checksum over its values with the input, and fail on a difference. Remove the work folders unless KEEP_WORK=1. Without the feature the run returns NotSupported.

Tests to write:
- prop_latency.rs (property): against a sorted list of the same values, every quantile is within 1%; merging equals recording everything in one table; the extremes 0, 2^40 and u64::MAX do not panic.
- it_measure.rs (manual clock): a server that answers in 100 microseconds but stops once for 1 second at 1,000 requests per second shows a p99 above 100 milliseconds; a server at half the offered rate is saturated; an error stops the load; warm-up requests are not counted.
- it_compare.rs: over 1,000 seeded pairs of 5 runs with 1% noise, a planted 5% slowdown is reported as Slower in at least 95%; with no change planted, a change is reported in at most 5%; 4 runs give TooFewRuns.
- it_baseline.rs: baseline against an in-memory test Rival with 1,000 rows; a Rival that drops one row makes the run fail; a Rival without point reads gives a note.
- unit: cgroup texts from three kernels, including "max" and a missing peak file; the report lists a planted loss first.

Check: `cargo xtask check bench` once M01-S7 is merged. Before that: `cargo fmt --all --check && cargo clippy -p bench --all-targets -- -D warnings && cargo test -p bench`

Do not build: rival adapters (M02-S5), scripts (M02-S3), the gate rules (M04-S4).

Done when: the planted stall and the planted slowdown are found, noise alone is not, and the report cannot hide a loss.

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

## M02-S7 Check the rivals and the numbers by hand

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 4
- **Runs after:** M02-S3, M02-S4, M02-S5, M02-S6, M01-S7

### Files

- Change: `lab/rivals/README.md`
- Add: `lab/results/baseline/`
- Add: `docs/decisions/M02-S7.md`

### How

1. Set the lab machine up with the scripts and run the baseline.
2. Check sizes and row counts with each rival's own command line tool, not with our code.
3. Compare speeds with numbers that others have published for similar machines.
4. Read the five settings files, and ask someone who knows each system if you can.
5. Connect the nightly jobs to the machine while the repository is private.
6. Sign, or send a rival back.

### Why

A rival with a wrong setting makes us look better than we are, and a test cannot find that. A person has to look at the settings and at the numbers.

### Impact

The rivals are signed as fair before the first comparison with our own format. It completes M02 and unblocks M04-S1. Amber tier: read the settings files, since this signature is what later results rest on.

### Owner checklist

- [ ] Check that M01-S7 is merged, because `cargo xtask lab` comes from there.
- [ ] On the lab machine, clone the repository with a read-only deploy key. Copy `lab/machine/this-machine.example.toml` to `lab/machine/this-machine.toml` and fill it in. Decide on turbo, on or off, and keep it.
- [ ] Read `lab/machine/setup.sh`, run it with `--dry-run`, then with `sudo`. Reboot. Run `lab/machine/facts.sh --fio` and `lab/machine/quiet.sh --wait 600 --fio`. A good result is exit code 0 and fio numbers close to those of M02-S1.
- [ ] Run `KEEP_WORK=1 cargo xtask lab baseline` in `tmux`, so a lost connection does not stop it. A good result is one new file in `lab/results/baseline/` with `"dirty": false` and three runs per metric.
- [ ] Check the row counts yourself: `sqlite3 <file> "SELECT count(*) FROM <table>"`, and the same in `duckdb`. Both must equal the rows in the result file. The table and file names are in the settings part of the result.
- [ ] Check the sizes yourself with `du -sb` on each work folder. A good result is close to the size in the result file, the difference being text logs only.
- [ ] For each rival, find one published result on similar hardware, preferably from its own project. Write down the number and the link. The same order of magnitude is fine. If ours is more than three times slower for the rival, treat its settings as wrong until explained.
- [ ] Read the five files in `lab/rivals/`, above all the section "Where this may be unfair to the rival". Optional but worth it: ask one experienced user of each system to read its file.
- [ ] Register the lab machine as a self-hosted Actions runner with the label `lab`, under its own user without general sudo rights, on the private repository only. Only the nightly workflow on `main` may use it. Never let a pull request run on it.
- [ ] Put a reminder where you plan the public release: remove the runner before the repository becomes public. Anyone could otherwise run code on your machine.
- [ ] Copy the result file to `lab/results/baseline/` in this slice's branch with `scp`, then delete the kept work folders.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M02-S7 of docs/development-plan/M02-benchmark-lab.md.

Read first: docs/development-plan/00-contracts.md A8, A9 and A10; DATABASE_SPEC.md 11; lab/rivals/README.md, lab/rivals/rocksdb.md, lab/rivals/sqlite.md, lab/rivals/duckdb.md, lab/rivals/parquet.md, lab/rivals/postgres.md; lab/results/README.md; the result file named below.

Results from the owner (fill in before pasting):
- Result file in lab/results/baseline/: ____
- quiet.sh passed before the run (yes or no): ____
- Turbo setting kept for all runs (on or off): ____
- Row counts checked with each system's own tool (yes or no, and any difference): ____
- Sizes checked with du (yes or no, and any difference): ____
- RocksDB: published number, link, fair (yes or no), reason if no: ____
- SQLite: published number, link, fair (yes or no), reason if no: ____
- DuckDB: published number, link, fair (yes or no), reason if no: ____
- Parquet: published number, link, fair (yes or no), reason if no: ____
- PostgreSQL: published number, link, fair (yes or no), reason if no: ____
- Outside readers of the settings files (GitHub logins or "none"): ____
- Runner with the label lab registered on the private repository (yes or no), under its own user (yes or no): ____
- Signed by (GitHub login) and date: ____

Goal: Record whether the rivals are fairly set and the measuring is believable, before any of our own numbers are compared with them.

If a blank is empty, stop and ask for it. Never fill one in, never look up a published number yourself, and never run the benchmark again to replace a result.

Files:
  - Change lab/rivals/README.md
  - Add lab/results/baseline/
  - Add docs/decisions/M02-S7.md

Write:
1. Check that the named result file is in lab/results/baseline/ and that `cargo run -p bench -- report <file>` reads it. Do not edit the file. If the report says that the record does not count for a gate, copy its reasons into the decision file. If the file is missing, stop and ask.
2. lab/rivals/README.md: add a table "Signed settings" with system, version from the result file, profile, signed (yes or no), signed by, date. Below it write one sentence: a change to any settings file after this date needs a new signature from the owner.
3. docs/decisions/M02-S7.md in the format of contracts A10: for each rival our baseline number from the result file, the published number with its link, how far apart they are, and the owner's verdict with its reason. Then the outside readers, the hand checks, and the turbo setting.
4. In the same file a section "Runner": what was registered, that only the nightly workflow on main may use it, that no pull request may, and that it must be removed before the repository becomes public. No host name, no address, no token.
5. If any rival is marked "no", write "Not signed" at the top of the decision file, list exactly which setting is in doubt, and say in your final answer that M04-S1 must wait for a correction of that adapter and a new baseline. Do not correct the setting here.

Do not judge the results. The baseline holds no numbers of our own engine, so do not mention any target or gate.

Check: `cargo run -p bench -- report <the named file>` (documents only otherwise)

Do not build: any change to an adapter, a settings file, a script or a workflow.

Done when: every rival has a signature or a named doubt, the result file is in the repository unchanged, and the decision file says who signed and when.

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

- On the lab machine run `cargo run -p bench -- list`. Expect `baseline`. Run it again with a made-up name after `run`. Expect a clear error and exit code 1 or 2, not a crash.
- Break the quiet check on purpose: start `yes > /dev/null &` four times, wait a minute, and run `lab/machine/quiet.sh`. Expect exit code 1 and the load average named as a reason. Stop the four jobs and see it pass with `--wait 600`.
- Break a dataset on purpose: copy a dataset folder, change one byte in the copy with a hex editor, and point `datasets_dir` at the copy. `cargo run -p bench -- dataset verify <name>` must refuse it as corrupt. Set the path back.
- Delete `approved_by` from a manifest on a scratch branch and run the same command. Expect a refusal that names the missing approval.
- Run `lab/machine/run-in-64m.sh -- python3 -c "x = b'x' * (100 * 1024 * 1024)"`. Expect exit code 137 and an out-of-memory count above zero. Run it with 10 MB in place of 100 and expect exit code 0 and a peak well under 64 MB.
- Change one line of a tracked file without committing, run a small baseline with `cargo run --release -p bench --features rivals -- run baseline --scale 100000`, and read the report. Expect the line that it does not count for a gate, with the uncommitted change as the reason. Delete that result file.
- Read one result file and confirm that it holds no host name, address or user name.
