# M21 · GPU module

**Goal:** Let large scans, joins, totals and batches of vector searches run on an NVIDIA card when one is present and switched on, and choose the card only where it really wins. Every answer stays the one the processor gives, and a card that fails, fills up or disappears costs time, never a query.<br>
**Phase:** 5, GPU module<br>
**Depends on:** M20 (Gate 4 approved)<br>
**Spec:** sections 4 (rule 3), 5 (both GPU rows), 6.8, 7, 8.1 and 13 (cuDF); contracts B18. T1 does not apply while the module is loaded<br>
**Switches:** `experimental.gpu`. With it off, nothing is loaded and `SET gpu.mode = 'auto'` or `'force'` is `NotSupported` naming the switch<br>
**Reserved ids:** error codes 2100 to 2199 (2100 to 2104 used). No encodings, block kinds, log records, manifest edits or engine tables: this milestone writes nothing to disk<br>
**Goes live when:** Gate 5 is approved in M22-S3. Even then `experimental.gpu` stays off by default (contracts B22), and only people who turn it on use the card.

How it works, in short. The planner looks for a connected part of a query, such as scan, filter, join and total, and compares its time on both sides. If the card wins clearly, the stored blocks go to the card as they are, still compressed, and the card unpacks them, decides which rows the snapshot sees, and computes. Nothing is handed on before that whole part is finished. So when anything goes wrong, the ordinary operators do it again from the start, and nobody sees a difference except in time.

This file has one slice more than its brief. M21-S10 teaches the engine to hand out stored blocks and lets scans use free memory as a cache. Without it every row would be unpacked by the processor first, and the card could never be five times faster.

**No card until the code is finished.** A mock card does the same work slowly in ordinary code, so M21-S1 to M21-S10 are written and tested on your own computer. NVIDIA's compiler needs no card either: every kernel is compiled in the Linux VM before it is merged. Only M21-S11 rents a machine, window 5 of contracts A12, estimated at 15 hours, between 8 and 30. It runs the device tests of all slices on a real card. They check answers, not speed, so a virtual machine with one whole card is enough. That machine is deleted before any repair starts. Until M21-S11 has passed, no kernel counts as working, and nothing in M22 starts.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M21-S1 | Write docs/gpu.md | Build | 1 | none |
| M21-S2 | Choose own kernels or cuDF | Owner | 2 | M21-S1 |
| M21-S3 | Scaffold: GPU crate, C table, mock device | Build | 3 | M21-S2 |
| M21-S4 | Decode on the GPU | Build | 4 | M21-S3 |
| M21-S5 | Filter and aggregate | Build | 4 | M21-S3 |
| M21-S6 | Hash join | Build | 4 | M21-S3 |
| M21-S7 | Batched vector search and k-means | Build | 4 | M21-S3 |
| M21-S8 | Cost model and placement | Build | 4 | M21-S3 |
| M21-S10 | Stored blocks for the card, and warm scans | Build | 4 | M21-S3 |
| M21-S9 | Wiring, fallback and equal results | Build | 5 | M21-S4, M21-S5, M21-S6, M21-S7, M21-S8, M21-S10 |
| M21-S11 | First run on a real card | Owner | 6 | M21-S9 |

## M21-S1 Write docs/gpu.md

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/gpu.md`

### How

1. Say which steps go to the card and which never do.
2. Fix the small C interface between the server and the module, and who owns which memory.
3. Write down when an answer must be equal to the last bit, and the one exception: sums of floats.
4. Fix one rule for every failure: the processor does the work again.
5. Compare our own kernels with NVIDIA's library cuDF, with licences, and list what you have to decide.

### Why

Six sessions build parts of this at the same time, and two of the choices in it are yours. A second way to every answer is also a second chance to be wrong, so the rules for equality come before the first kernel.

### Impact

You can decide in M21-S2 with everything on one page, and nothing has been rented yet. It unblocks M21-S2. Red tier: it fixes when two answers count as equal, and where unsafe code is allowed.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S1 of docs/development-plan/M21-gpu.md.

Read first: DATABASE_SPEC.md 4, 5 (both GPU rows), 6.8, 7, 8 and 13; docs/development-plan/00-contracts.md A1, A3, A4, B2, B3, B9, B16, B18, B22, B23 and C6; docs/format.md; docs/vectors.md; docs/gpu-machine.md; crates/sql/src/plan/physical.rs, exec/build.rs and expr/agg.rs; docs/decisions/M06-S9.md, M15-S9.md and M16-S7.md; docs/development-plan/M22-gpu-gate.md, which measures what this document promises. Papers, ideas only: Sirius (arXiv 2508.04701), G-ALP (ir.cwi.nl/pub/35205).

Goal: Write docs/gpu.md, the design of the GPU module, exact enough for six sessions to build against it at once.

Files:
  - Add docs/gpu.md

Build, one section each, with these names:
1. "Parts". First line of the file: "Status: draft, not signed". crates/gpu is built twice: as an ordinary crate that crates/sql uses (abi.rs, the safe client host.rs), and as a shared library, the module, with feature cuda (device.rs, mem.rs, cuda/*.cu) or mock. Only the library links CUDA. So crates/gpu stands above crates/search in contracts A1, and unsafe is allowed in host.rs and device.rs. The owner signs both.
2. "C table". One exported function, gpu_module_entry(host_version: u32, api: *mut Api) -> Status. Api: version, size, then functions: open, info and close a device; pin and unpin host memory; open and close a stream; alloc and free a buffer; upload (queued, gives a ticket), wait(ticket), download; run(stream, step id, argument bytes, *mut StepOut), which returns when the step is done; last error text. StepOut: rows, bytes, flags, nanos. Status: Ok, OutOfMemory, Lost, NeedsCpu, BadCall, Failed. Step ids in blocks of 16: select, decode, eval, group, join, vector. Another version is refused.
3. "Memory and streams". A stream belongs to one fragment; closing it frees all its buffers. Slabs of 256 MB from the driver on demand, given back when empty, all but two. Host memory for copies is pinned and reserved on BudgetLine::Query. The driver's own memory is outside our budget. gpu.streams fragments run at once; in auto the next one does not wait but runs on the CPU, in force it waits.
4. "Steps". A fragment is a connected part of a plan: one Scan; then Filter, Project, Barrier and HashJoin (Inner, Left, Right, Semi, Anti) in any order; at the end rows or a hash Aggregate. A second shape is a batch of nearest neighbour searches. Never: point reads, writes, commits, recovery, branching (spec 6.8), volatile functions, sealed tables unless gpu.allow_sealed. Types on the card: bool, integers, Decimal, floats, date, time, timestamps, uuid, vectors. Text and Numeric travel as numbers given out by the host (value ids). Floats are never group or join keys.
5. "Chunks". 1,024 slots per batch, up to 16,384 batches, one mask bit per slot. Stored blocks go over encoded; zstd and long text are decoded by the CPU. Why stored blocks are safe: only blocks that no other source of the snapshot overlaps.
6. "Kernel rules". No multiply-add fusion, no flush to zero, exact division and square root. Every index read from data is checked against its array. A kernel never raises an SQL error: it sets a flag for overflow, division by zero, bad data or a hash clash, counted for live rows only, and the step answers NeedsCpu.
7. "Sums of floats". All results equal the CPU's bit for bit but sum and avg of floats. For n finite values x: |gpu - cpu| <= 2 * n * u * sum(|x|), for avg divided by n; u is 2^-53, or 2^-24 where agg.rs adds in float4. Show why (each order of adding is off by at most n * u * sum(|x|)). NaN and infinities are counted apart and agree exactly. If n * max(|x|) passes half the largest value of the type, NeedsCpu.
8. "Failures and fallback". Nothing leaves a fragment before it is complete. Any Status but Ok: drop everything, run the same plan part with ordinary operators on the same snapshot, count it. A client never sees an error of the card. Lost or Failed switches the module off until a restart. A crash inside the driver ends the server; recovery (T6) holds as ever.
9. "Cost model". Inputs, formula and guards as M21-S8 describes in the plan.
10. "Settings, counters, EXPLAIN": gpu.mode (session: off, auto, force), gpu.library, gpu.device, gpu.memory_bytes, gpu.chunk_bytes, gpu.streams, gpu.feed_tasks, gpu.max_result_bytes, gpu.allow_sealed; metrics gpu_steps_total, gpu_steps_rerun_total, gpu_steps_declined_total, gpu_steps_busy_total, gpu_sent_bytes, gpu_received_bytes, gpu_transfer_micros, gpu_kernel_micros; view sys.gpu; how to keep one session on the CPU.
11. "Testing without a card". The mock, and GPU_TEST_FAULTS, read by both modules when a device opens: oom=N, lost=N; mock only: wrong=digit|row|null|zero|float|swap|overflow:N, mem=BYTES, link=BYTES_PER_SECOND:NANOS, slow=GROUP:PERCENT. lost=N is how a test takes the card away.
12. "Building and running": `cargo rustc -p gpu --release --features cuda --crate-type cdylib`, the same with mock; compiling needs the toolkit but no card, also on aarch64 Linux, if NVIDIA's page says so for the chosen version; a static musl program cannot load a library (M16-S7), so the card needs a dynamic glibc build; the service settings PrivateDevices and MemoryDenyWriteExecute need a drop-in.
13. "Own kernels or cuDF": features, what it lacks (our encodings, value ids, our rules for errors), size on disk, extra libraries and their licences, Linux only, effort. "Licences and versions": CUDA toolkit, driver, oldest card generation, what NVIDIA's agreement says about shipping the static CUDA runtime, and the toolkit's header libraries Thrust, CUB and libcu++. Read each on its official page and note address and date. Write nothing from memory; unknown stays "not found".
14. "Open questions", each with a default: the choice above; header libraries (yes); module in the core (yes, for now); sealed data on the card (no); oldest generation.

Check: none (documents only)

Do not build: code, build files, prices, measured numbers.

Done when: M21-S3 could be written from the text alone, and every licence statement has an address and a date.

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

## M21-S2 Choose own kernels or cuDF

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M21-S1

### Files

- Change: `docs/gpu.md`
- Add: `docs/decisions/M21-S2.md`

### How

1. Read `docs/gpu.md` and decide the open questions, first of all whether we write our own kernels.
2. Work out one small case of the float rule by hand.
3. Paste the prompt with your answers. Nothing is rented yet.

### Why

The spec leaves the choice of cuDF to you, and says that the module may one day be a paid part. The card's generation and the version of NVIDIA's tools are fixed here too, because the kernels are compiled for them long before a card is rented.

### Impact

The next eight slices know what to build. It unblocks M21-S3. Red tier: it signs the rule for equal answers and an exception for unsafe code.

### Owner checklist

- [ ] Read `docs/gpu.md` once from start to end. Good result: you can explain in two sentences what happens when the card runs out of memory in the middle of a query.
- [ ] Decide own kernels or cuDF. The plan's default is our own: the blocks need our own unpacking anyway, and cuDF is a large library with more parts below it. cuDF would save the work on joins and totals. If you choose cuDF, M21-S3 to M21-S7 do not fit any more and have to be written anew first.
- [ ] Decide whether our kernels may use the header libraries that come with the CUDA toolkit (Thrust, CUB, libcu++), for sorting and running sums. Default: yes. Read their licences through the links in the document.
- [ ] Decide where the module lives: in the core for now (default), or as a paid part (spec 8.1). A paid part has to live in `enterprise/`, and the plan has to change before M21-S3.
- [ ] Decide whether rows of an encrypted database may lie readable in the memory of the card. Default: no.
- [ ] Check the float rule by hand: add 0.1, 0.2 and 0.3 from left to right and from right to left with `python3 -c "print((0.1+0.2)+0.3, 0.1+(0.2+0.3), 2*3*2**-53*0.6)"`. Good result: the two sums differ, and by less than the third number. Decide whether you accept that `sum` and `avg` of floats may differ in the last digits between the two paths. PostgreSQL gives the same warning for parallel plans.
- [ ] Accept or refuse unsafe code in two files of `crates/gpu` (`host.rs` and `device.rs`). Without it no C library can be called.
- [ ] Fix the oldest card generation and the toolkit version. Look first which cards can be rented by the hour today, and choose a generation that has at least two offers. Install that toolkit in the Linux VM, without a driver, by NVIDIA's own guide: `nvcc --version` shows the version.
- [ ] Rent nothing. That is M21-S11, after all kernels are merged.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S2 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md; docs/decisions/README.md; docs/development-plan/00-contracts.md A1, A10, B18, B22, B23 and C5; DATABASE_SPEC.md 6.8, 7, 8.1 and 13.

Goal: Record the owner's decisions on the GPU design. This slice is documents only. You record; you do not judge or improve.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Own kernels or cuDF, with the reason: ____
- Header libraries Thrust, CUB and libcu++ allowed (yes or no): ____
- Module in the core for now, or a paid part: ____
- Rows of encrypted databases in the card's memory (yes or no): ____
- Rule for sums of floats accepted as written (yes, or the change): ____
- Unsafe code in crates/gpu/src/host.rs and crates/gpu/src/device.rs accepted (yes or no): ____
- crates/gpu may be used by crates/sql, as docs/gpu.md says (yes or no): ____
- Oldest card generation, toolkit version: ____
- nvcc runs in the Linux VM without a card (yes or no, and the version it prints): ____
- Exact text changes to docs/gpu.md, or "none": ____
- Decision (signed or not signed): ____

Files:
  - Change docs/gpu.md
  - Add docs/decisions/M21-S2.md

Build:
1. If any blank above is empty, stop and ask for it. Never fill one in, and never guess what the owner meant.
2. If the decision is "not signed", or unsafe code or the use of crates/gpu by crates/sql is refused, write only docs/decisions/M21-S2.md with the reasons, leave the status line as it is, and say that M21-S1 has to run again.
3. If the owner chose cuDF or a paid module: record it, sign the document if they say so, and write as the first line of the decision file: "M21-S3 to M21-S7 must be planned anew before anyone starts them". Change no other file of the plan.
4. If it is signed: apply the listed text changes to docs/gpu.md word for word. If one contradicts another part of the document or contracts B18, stop and show both places. Then set the first line to "Status: signed by <login> on <date>, version 1", and move every answered question from "Open questions" to a section "Decided by the owner".
5. docs/decisions/M21-S2.md, in the format of contracts A10: each decision with the owner's reason, what was rejected, date and login. Then a list of what M21-S3 takes over: toolkit version, card generations for the compiler, header libraries yes or no, the default of gpu.allow_sealed. Then a list for the owner: contracts A1 (place of crates/gpu) and B23 (CUDA toolkit, header libraries, who uses libloading) do not say this yet.

Check: none (documents only)

Do not build: code, a change to the contracts or the spec, an answer to a question the owner left open.

Done when: the status line and the decision file agree, and every blank above appears in the decision file with the owner's words.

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

## M21-S3 Scaffold: GPU crate, C table, mock device

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 3
- **Runs after:** M21-S2

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/base/src/settings/gpu.rs`
- Add: `crates/gpu/Cargo.toml`
- Add: `crates/gpu/build.rs`
- Add: `crates/gpu/src/lib.rs`
- Add: `crates/gpu/src/abi.rs`
- Add: `crates/gpu/src/host.rs`
- Add: `crates/gpu/src/device.rs`
- Add: `crates/gpu/src/mem.rs`
- Add: `crates/gpu/src/fuzz.rs`
- Add: `crates/gpu/src/mock.rs`
- Add: `crates/gpu/src/mock/select.rs`
- Add: `crates/gpu/src/mock/decode.rs`
- Add: `crates/gpu/src/mock/eval.rs`
- Add: `crates/gpu/src/mock/group.rs`
- Add: `crates/gpu/src/mock/join.rs`
- Add: `crates/gpu/src/mock/vector.rs`
- Add: `crates/gpu/src/step/mod.rs`
- Add: `crates/gpu/src/step/select.rs`
- Add: `crates/gpu/src/step/decode.rs`
- Add: `crates/gpu/src/step/eval.rs`
- Add: `crates/gpu/src/step/group.rs`
- Add: `crates/gpu/src/step/join.rs`
- Add: `crates/gpu/src/step/vector.rs`
- Add: `crates/gpu/cuda/common.h`
- Add: `crates/gpu/cuda/runtime.cu`
- Add: `crates/gpu/cuda/select.cu`
- Add: `crates/gpu/cuda/decode.cu`
- Add: `crates/gpu/cuda/eval.cu`
- Add: `crates/gpu/cuda/group.cu`
- Add: `crates/gpu/cuda/join.cu`
- Add: `crates/gpu/cuda/vector.cu`
- Add: `crates/gpu/benches/gpu_decode.rs`
- Add: `crates/gpu/benches/gpu_group.rs`
- Add: `crates/gpu/benches/gpu_join.rs`
- Add: `crates/gpu/benches/gpu_vector.rs`
- Add: `crates/gpu/tests/support/mod.rs`
- Add: `crates/gpu/tests/it_device.rs`
- Add: `crates/gpu/tests/prop_pool.rs`
- Add: `crates/gpu/tests/prop_select.rs`
- Add: `crates/gpu/tests/fuzz_quick.rs`
- Add: `fuzz/fuzz_targets/gpu_column.rs`
- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/lib.rs`
- Add: `crates/engine/src/blockscan.rs`
- Add: `crates/engine/benches/block_scan.rs`
- Change: `crates/search/src/vector/mod.rs`
- Change: `crates/search/src/vector/host.rs`
- Add: `crates/search/src/vector/accel.rs`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/txn/view.rs`
- Change: `crates/sql/src/session/settings.rs`
- Change: `crates/sql/src/opt/mod.rs`
- Change: `crates/sql/src/opt/choose.rs`
- Add: `crates/sql/src/opt/gpu_cost.rs`
- Change: `crates/sql/src/exec/mod.rs`
- Change: `crates/sql/src/exec/build.rs`
- Add: `crates/sql/src/exec/gpu_ops.rs`
- Add: `crates/sql/src/gpu/mod.rs`
- Add: `crates/sql/src/gpu/loader.rs`
- Add: `crates/sql/src/gpu/ids.rs`
- Add: `crates/sql/src/gpu/chunk.rs`
- Add: `crates/sql/src/gpu/fragment.rs`
- Add: `crates/sql/src/gpu/shape.rs`
- Add: `crates/sql/src/gpu/program.rs`
- Add: `crates/sql/src/gpu/feed.rs`
- Add: `crates/sql/src/gpu/transfer.rs`
- Add: `crates/sql/src/gpu/vector.rs`
- Add: `crates/sql/src/gpu/stage/mod.rs`
- Add: `crates/sql/src/gpu/stage/filter.rs`
- Add: `crates/sql/src/gpu/stage/aggregate.rs`
- Add: `crates/sql/src/gpu/stage/join.rs`
- Add: `crates/sql/src/gpu/stage/knn.rs`
- Add: `crates/sql/tests/support/gpu.rs`
- Add: `crates/sql/tests/it_gpu_off.rs`
- Add: `crates/sql/tests/prop_gpu_chunk.rs`

### How

1. Create the GPU crate with the C table, a safe client over it, and the code that talks to a real card.
2. Write a mock card in ordinary Rust that offers the same table and can be told to fail.
3. Finish the pieces every later slice needs: moving rows to the card and back, picking rows, and numbers that stand for texts.
4. Add every other module as a stub that says "not possible here", so the planner never uses it.
5. Compile everything with NVIDIA's compiler, which needs no card, so that the first rented hour finds wrong behaviour and not typing mistakes.

### Why

Six slices build next at the same time. If each wrote its own copying and error handling, six versions of the most dangerous code would meet at the end.

### Impact

M21-S4 to M21-S8 and M21-S10 can start together, all of them without a card. With the switch off nothing changes. Red tier: it holds unsafe code at a C border. Read `host.rs` and `device.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S3 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md (signed, final) and docs/decisions/M21-S2.md; docs/development-plan/00-contracts.md A2 to A6, B0, B2, B9, B18, B22, B23 and C2; crates/sql/src/plan/physical.rs, exec/mod.rs, exec/build.rs, exec/spill.rs, opt/choose.rs, txn/view.rs and database.rs; crates/search/src/vector/host.rs; crates/format/src/encoding/raw.rs and column.rs.

Goal: Create crates/gpu, finish what six parallel slices share, and stub the rest.

If M21-S2 chose cuDF or a paid module, stop. The signed document allows unsafe in crates/gpu/src/host.rs and device.rs, and lets sql use crates/gpu. The owner decided both: no conflict with rule 6 or contracts A1.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs
  - Add crates/base/src/settings/gpu.rs, fuzz/fuzz_targets/gpu_column.rs
  - Add crates/gpu/Cargo.toml, crates/gpu/build.rs, crates/gpu/src/lib.rs, crates/gpu/src/abi.rs, crates/gpu/src/host.rs, crates/gpu/src/device.rs, crates/gpu/src/mem.rs, crates/gpu/src/fuzz.rs, crates/gpu/src/mock.rs, crates/gpu/src/mock/select.rs, crates/gpu/src/mock/decode.rs, crates/gpu/src/mock/eval.rs, crates/gpu/src/mock/group.rs, crates/gpu/src/mock/join.rs, crates/gpu/src/mock/vector.rs
  - Add crates/gpu/src/step/mod.rs, crates/gpu/src/step/select.rs, crates/gpu/src/step/decode.rs, crates/gpu/src/step/eval.rs, crates/gpu/src/step/group.rs, crates/gpu/src/step/join.rs, crates/gpu/src/step/vector.rs
  - Add crates/gpu/cuda/common.h, crates/gpu/cuda/runtime.cu, crates/gpu/cuda/select.cu, crates/gpu/cuda/decode.cu, crates/gpu/cuda/eval.cu, crates/gpu/cuda/group.cu, crates/gpu/cuda/join.cu, crates/gpu/cuda/vector.cu
  - Add crates/gpu/benches/gpu_decode.rs, crates/gpu/benches/gpu_group.rs, crates/gpu/benches/gpu_join.rs, crates/gpu/benches/gpu_vector.rs, crates/gpu/tests/support/mod.rs, crates/gpu/tests/it_device.rs, crates/gpu/tests/prop_pool.rs, crates/gpu/tests/prop_select.rs, crates/gpu/tests/fuzz_quick.rs
  - Change crates/engine/Cargo.toml, crates/engine/src/lib.rs, crates/search/src/vector/mod.rs, crates/search/src/vector/host.rs
  - Add crates/engine/src/blockscan.rs, crates/engine/benches/block_scan.rs, crates/search/src/vector/accel.rs
  - Change crates/sql/Cargo.toml, crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/txn/view.rs, crates/sql/src/session/settings.rs, crates/sql/src/opt/mod.rs, crates/sql/src/opt/choose.rs, crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs
  - Add crates/sql/src/opt/gpu_cost.rs, crates/sql/src/exec/gpu_ops.rs, crates/sql/src/gpu/mod.rs, crates/sql/src/gpu/loader.rs, crates/sql/src/gpu/ids.rs, crates/sql/src/gpu/chunk.rs, crates/sql/src/gpu/fragment.rs, crates/sql/src/gpu/shape.rs, crates/sql/src/gpu/program.rs, crates/sql/src/gpu/feed.rs, crates/sql/src/gpu/transfer.rs, crates/sql/src/gpu/vector.rs
  - Add crates/sql/src/gpu/stage/mod.rs, crates/sql/src/gpu/stage/filter.rs, crates/sql/src/gpu/stage/aggregate.rs, crates/sql/src/gpu/stage/join.rs, crates/sql/src/gpu/stage/knn.rs, crates/sql/tests/support/gpu.rs, crates/sql/tests/it_gpu_off.rs, crates/sql/tests/prop_gpu_chunk.rs

Build:
1. Crate gpu: base, kernels, format, tracing, libloading 0.9. Features mock, cuda, fuzzing, none by default; the check table lists mock and fuzzing. docs/gpu.md has the commands that make the module. gpu_module_entry exists only with cuda or mock (cuda wins). build.rs does nothing without cuda; else it runs nvcc on cuda/*.cu with the signed generations, -fmad=false, warnings as errors, and links the static runtime. No nvcc: an error that names the toolkit version. sql gets gpu; its tests get feature mock. Benches are empty groups named like their files.
2. Settings as docs/gpu.md, with default and range: mode auto (session), library "" (file or environment only, absolute), device 0, memory_bytes 0 (80% of the free card), chunk_bytes 256 MB (8 MB to 1 GB), streams 2 (1 to 8), feed_tasks 4 (1 to 16), max_result_bytes 256 MB, allow_sealed as signed. Codes: 2100 module cannot be loaded, 2101 other version, 2102 no device, 2103 device lost, 2104 self-test failed. Set the built flag. SET gpu.mode to auto or force with the switch off is NotSupported naming it; SHOW then says off.
3. abi.rs, host.rs, complete: Module::open(path) and from_api(Api); Device, Stream, Buf (freed on drop), Pinned, Ticket; enum GpuError { OutOfMemory, Lost, Busy, NeedsCpu(Why), Failed(String) }, GpuResult. After Lost no call reaches the module again. A panic inside the module becomes Failed. The library is never unloaded: the driver keeps threads.
4. mem.rs, complete, safe Rust: a pool over slabs: best fit, 256-byte steps, neighbours joined, peak and used. device.rs and runtime.cu, complete: per Stream one copy and one compute queue, events for tickets, waits that sleep instead of spin, the context set on every calling thread, a table from step id to C function, driver errors mapped to Status: no memory, or lost (illegal address, launch failure, ECC, fallen off the bus), else Failed.
5. mock.rs, complete: memory through the same pool, every fault of GPU_TEST_FAULTS, a virtual clock for StepOut.nanos, real sleeping only for link and slow.
6. Two steps complete in all three forms (step/, mock/, cuda/): select (mask to row list in slot order, gather of any type with "no row" giving null, append) and decode for encoding 14. Argument structs are repr(C), their size asserted on both sides, and become bytes field by field, so no step file needs unsafe. step::decode::plan_column(class, bytes, ..) -> Fit::Card or Fit::Host; all but 14 are Host until S4.
7. sql/gpu, complete: ids.rs, ValueIds: a u32 for each different value, by its exact bytes, back to the value, at most 1,000,000 and 64 MB under a Query reservation, else NeedsCpu. chunk.rs: DeviceChunk { slots, columns, mask }, from_batches, to_batches. fragment.rs: FragmentSpec as docs/gpu.md "Steps"; traits Source { next }, Stage { push(chunk, next), finish(next) }, Sink { take, finish }; GpuCx; run(), which asks cancel between chunks. loader.rs: GpuHost { state, epoch, try_lease }, with a constructor from a Device for tests.
8. Stubs naming their slice: decode kernels S4; eval, group, program.rs, stage/filter.rs, stage/aggregate.rs S5; join S6; vector, stage/knn.rs, gpu/vector.rs S7; shape.rs, gpu_cost.rs, transfer.rs S8; blockscan.rs, feed.rs S10; gpu_ops.rs, GpuHost::start S9. Each supports() and matches() answers "no", so no plan changes.
9. Hooks. choose::plan_for ends with gpu_cost::place(plan, cx), which returns its input; PlanState plans again when gpu.mode or GpuHost::epoch() changed. build.rs hands a node with Place::Gpu to gpu_ops::build. ReadView gets scan_blocks and table_shape. accel.rs: trait VectorAccel, and WorkCx gains accel: Option<Arc<dyn VectorAccel>>, None everywhere. ExecCtx gains gpu; where a test builds one by hand change only that line.

Tests to write:
- tests/support/mod.rs: devices() gives the mock, and with cuda also the card, 2 GB at most. Every device test runs on all.
- it_device.rs: copies of 0 bytes to 300 MB, queued uploads, two streams on two threads, a buffer used after its stream closed is an error, wrong version, each fault, StepOut sizes.
- prop_pool.rs (property): random alloc and free never overlap, and all slabs come together again. prop_select.rs (property): against a plain loop.
- prop_gpu_chunk.rs (property): every supported type to the card and back, nulls and masks included, bit for bit.
- it_gpu_off.rs: switch off: no library, no task, settings as in 2. fuzz_quick.rs: gpu_column, plan_column on any bytes.

Check: `cargo xtask check base gpu engine search sql --fuzz gpu_column`, then in the Linux VM, with the toolkit and no card, `cargo test -p gpu --release --features cuda,mock --no-run`. M21-S11 runs it on a card

Hot path: `cargo xtask bench sql_point` before and after.

Do not build: any stub's body.

Done when: both checks pass, and no later slice of stage 4 needs a mod.rs, lib.rs or Cargo.toml.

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

## M21-S4 Decode on the GPU

- **Kind:** Build
- **Category:** GPU kernels
- **Stage:** 4
- **Runs after:** M21-S3

### Files

- Change: `crates/gpu/src/step/decode.rs`
- Change: `crates/gpu/src/mock/decode.rs`
- Change: `crates/gpu/cuda/decode.cu`
- Change: `crates/gpu/benches/gpu_decode.rs`
- Add: `crates/gpu/tests/prop_decode.rs`
- Add: `crates/gpu/tests/prop_visible.rs`
- Add: `fuzz/corpus/gpu_column/`

### How

1. Let the processor read only the small headers of each column and make a list of batches for the card.
2. Unpack all batches at the same time on the card, one small group of threads for each.
3. Write the values that did not fit an encoding afterwards, all at once.
4. Work out on the card which rows the snapshot sees.
5. Compare every value with the ordinary reader, on good and on damaged bytes.

### Why

The cable to the card is the slowest part. Compressed blocks cross it several times faster than unpacked values, so the card has to do the unpacking.

### Impact

Stored blocks become columns on the card without passing through the processor's decoders. It unblocks M21-S9. Red tier: it decides which version of a row counts, so read the rule in step 7 and its test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S4 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md, sections "Chunks" and "Kernel rules" (signed); docs/format.md, sections on column data, packed batches and encodings 2 to 8 and 12 to 14 (signed); docs/development-plan/00-contracts.md A4, B1, B3 and B18; crates/gpu/src/step/decode.rs and select.rs, crates/gpu/src/mock/, crates/gpu/cuda/common.h and select.cu (patterns from M21-S3); crates/format/src/encoding/ (column.rs, packed.rs, patch.rs, delta.rs, alp.rs, alprd.rs, dict.rs); crates/engine/src/iter/visible.rs. Papers: "The FastLanes Compression Layout", "G-ALP" (ir.cwi.nl/pub/35205).

Goal: Decode fixed-width values on the card, bit for bit as crates/format does, and compute which rows one snapshot sees.

If docs/decisions/M21-S2.md chose cuDF, stop.

Files:
  - Change crates/gpu/src/step/decode.rs, crates/gpu/src/mock/decode.rs, crates/gpu/cuda/decode.cu, crates/gpu/benches/gpu_decode.rs
  - Add crates/gpu/tests/prop_decode.rs, crates/gpu/tests/prop_visible.rs, fuzz/corpus/gpu_column/

Build:
1. plan_column(class, bytes, at, first_slot_batch, out: &mut Vec<BatchDesc>) -> Fit. It parses with ColumnView and reads each batch's small header, nothing else. BatchDesc, 64 bytes, repr(C): encoding, class, lane bits, width, flags, rows, patch count, offsets of packed words, reference or bases, patch positions, patch values, shared part and validity, all from the start of the uploaded bytes, and the batch's place in the chunk. Check every offset plus length in u64. Anything odd is Fit::Host, never an error: the CPU reader then reports the damage with its exact text.
2. Fit::Card: encodings 2, 3, 4, 5, 6, 7, 8, 12, 13, 14 for classes 1 to 7 and 9. Encoding 8 with a nested column of 14 is looked up on the card. For class 8 with encoding 8 or 2 decode the codes, then map them through a table of value ids that the caller uploads (DictMap). Encodings 1, 9, 10 and 11 are Fit::Host.
3. Output: 1,024 slots per batch at a fixed stride, values as docs/gpu.md lists them (bool one byte, Decimal 16 bytes), validity as one bit per slot. Slots past the batch's rows and null slots hold zero.
4. Kernels. Unpack: value i is in lane i mod S, row i div S, so each value is independent; use one thread per value. Lane bits 16, 32 and 64, width 0 to the lane's bits, references with wrapping. Delta: one thread per lane adds up its T rows from its base; then place value l * T + r. Runs: each slot finds its run by bisection in the ends. 128-bit frame: 16-byte reference plus u64 difference. Integer to float (ALP): the same two multiplications in the same order as alp.rs, from the same power tables, copied as bit patterns with a test that compares them with alp.rs. ALP-RD: left part from the shared list, right bits below it.
5. Patches run as a second launch over all patches of all batches at once. Positions rise strictly, so no two write one slot. A null slot gets zero afterwards.
6. Kernels never trust data: a dictionary code, run end, patch position, exponent or factor outside its array or range is not used for an access, sets BAD_DATA and leaves zero. That positions and ends rise is checked too.
7. visible(args): the mask of a chunk. Inputs: per batch its rows and whether it is the first of its block; optional columns branch, seq and op; own branch, lowest and highest seq; the key columns, or none when the block header proves one version per key. Rows stand by branch, key, newest first. candidate(i) = branch is own and seq lies inside both bounds. A row is visible when it is a candidate, its op is put, and the row before it in the same block is not a candidate with equal branch and key. The row before slot 0 of a batch is slot 1,023 of the batch before it, unless the block starts here. An op other than 0 or 1 sets BAD_DATA. So a newest delete hides the older put: it is a candidate too.
8. mock/decode.rs calls crates/format's decode_batch and does the mask with a plain loop: an independent reference, no copy of the kernels.
9. StepOut.nanos from device timers; rows = slots written.
10. benches/gpu_decode.rs, group gpu_decode: each encoding on 64 MB of encoded data, output bytes per second, upload apart.

Tests to write:
- The device tests run on every device of tests/support.
- prop_decode.rs (property): columns made by the encoders of crates/format: every encoding and class it takes, rows 1, 1,023, 1,024, 1,025, 5,000 and 65,536, no, some and only nulls, no patches up to 1,024 per batch, every width, extremes, NaN payloads and -0, several blocks in one chunk. Equal to the format reader bit for bit.
- prop_decode.rs: change any single byte, or many, and repair nothing: Fit::Host, BAD_DATA, or exactly what the format reader gives. The device stays usable: a good chunk right after it is right. 5,000 cases per seed on the mock, 500 on the card.
- prop_visible.rs (property): random blocks with several branches, up to 3,000 versions of a key over many batches, deletes, all bounds, keys of one to three fixed-width columns: the mask equals a plain rule written from contracts B5 in the test.
- unit: BatchDesc has 64 bytes on both sides; cut inputs of every length; the corpus holds one column per encoding.

Check: `cargo xtask check gpu --fuzz gpu_column`, then in the Linux VM, with the toolkit and no card, `cargo test -p gpu --release --features cuda,mock --test prop_decode --test prop_visible --no-run`. M21-S11 runs it on a card

Hot path: `cargo bench -p gpu --features cuda --bench gpu_decode`. M21-S11 runs it and keeps the first numbers.

Do not build: reading blocks from the engine or giving out value ids (M21-S10), decoding of plain, FSST or zstd text on the card, a new encoding or any change in crates/format.

Done when: mock and format reader agree in every bit, no damaged byte harms the device, the kernels compile without a warning, and the same tests are ready for the card (M21-S11).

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

## M21-S5 Filter and aggregate

- **Kind:** Build
- **Category:** GPU kernels
- **Stage:** 4
- **Runs after:** M21-S3

### Files

- Change: `crates/gpu/src/step/eval.rs`
- Change: `crates/gpu/src/step/group.rs`
- Change: `crates/gpu/src/mock/eval.rs`
- Change: `crates/gpu/src/mock/group.rs`
- Change: `crates/gpu/cuda/eval.cu`
- Change: `crates/gpu/cuda/group.cu`
- Change: `crates/gpu/benches/gpu_group.rs`
- Change: `crates/sql/src/gpu/program.rs`
- Change: `crates/sql/src/gpu/stage/filter.rs`
- Change: `crates/sql/src/gpu/stage/aggregate.rs`
- Change: `crates/sql/src/expr/agg.rs`
- Add: `crates/gpu/tests/prop_eval.rs`
- Add: `crates/gpu/tests/prop_group.rs`
- Add: `crates/sql/tests/prop_gpu_program.rs`
- Add: `crates/sql/tests/prop_gpu_agg.rs`

### How

1. Translate an expression into a short list of simple steps, each done for all rows at once.
2. For what the card cannot compute, such as the month of a date, let the processor work out every possible value once and send a table.
3. Keep exact totals as whole numbers in pieces, so the order of adding does not matter.
4. Give each group a number in the order in which it first appears.
5. Send back totals, not results: the processor finishes them with the code it always uses.

### Why

Totals over many rows are where a card gains most. They are also where a small difference does most harm, because nobody checks a sum by hand.

### Impact

Filters, computed columns and `GROUP BY` can run on the card with exact results. It unblocks M21-S9. Red tier: it computes answers. Read the rules for live rows, float sums and equal values in `min` and `max`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S5 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md, sections "Steps", "Kernel rules" and "Sums of floats" (signed); docs/development-plan/00-contracts.md A4, B1, B9, B14, B18 and C6; crates/sql/src/gpu/; crates/gpu/src/step/select.rs, crates/gpu/src/mock/select.rs and crates/gpu/cuda/select.cu (patterns); crates/sql/src/expr/tree.rs, eval.rs, ops.rs, compare.rs and agg.rs; crates/sql/src/exec/hashagg.rs; crates/sql/tests/prop_expr.rs.

Goal: Filters, projections and hash aggregation on the card, with the CPU's results.

If docs/decisions/M21-S2.md chose cuDF, stop.

Files:
  - Change crates/gpu/src/step/eval.rs, crates/gpu/src/step/group.rs, crates/gpu/src/mock/eval.rs, crates/gpu/src/mock/group.rs, crates/gpu/cuda/eval.cu, crates/gpu/cuda/group.cu, crates/gpu/benches/gpu_group.rs
  - Change crates/sql/src/gpu/program.rs, crates/sql/src/gpu/stage/filter.rs, crates/sql/src/gpu/stage/aggregate.rs, crates/sql/src/expr/agg.rs
  - Add crates/gpu/tests/prop_eval.rs, crates/gpu/tests/prop_group.rs, crates/sql/tests/prop_gpu_program.rs, crates/sql/tests/prop_gpu_agg.rs

Build:
1. step/eval.rs: a Program is a list of Op { code, type, out, a, b, c, live, constant } over column registers (value and validity), one launch per op over the chunk. Ops: constants; + - * and negation on i16, i32, i64, i128, f32, f64; / and % ; abs; comparisons with NaN equal to itself and greatest; IS NULL, NOT, three-valued AND and OR, select (CASE), first non-null; casts that widen integers, integer to Decimal and to float8, float4 to float8, Decimal to a larger scale; membership in a sorted list; Lookup (step 4).
2. Flags where ops.rs raises errors: integer and Decimal overflow, also at a declared precision; division by zero; a float that becomes infinite from finite input, or zero from non-zero in * and /. A flag counts only for slots set in the mask and in register `live`. program.rs sets live as eval() works: each AND term for rows not yet false, CASE and COALESCE per branch. So rows a policy hides (its terms come first) and untaken branches raise nothing.
3. program::supports(expr, columns) -> bool and compile(). Not supported: volatile functions, subqueries, float to integer, Numeric results, comparisons of types the table above lacks. Text works for =, <> and IN by value id, char(n) with equal n.
4. Lookup tables. An expression over one column only, without volatile parts, that has no op (extract, date_trunc in the session's zone, LIKE, lower, substring) is computed by expr::eval once per possible value: per value id, or per whole number between the chunk's lowest and highest for bool, i16, i32 and date, at most 65,536 values; for timestamps without zone per day when only the day matters. Results outside the card's types become value ids. A live row that uses an entry whose evaluation failed sets a flag.
5. stage/filter.rs: Filter narrows the mask term by term and moves nothing; Project adds registers as columns; Barrier is a border no term crosses. Slot order never changes, so scan order holds.
6. agg functions: count(*), count, sum, avg, min, max, bool_and, bool_or, FILTER. Not supported: DISTINCT, ORDER BY inside, grouping sets, text min and max, statistics functions.
7. Exact sums: split a value into 32-bit limbs, the top one signed, and add each into a 64-bit counter; settle carries every 2^31 rows. i16 and i32 use one i64. 192 bits in all: no overflow, any order. Floats: add finite values in f64, count NaN and both infinities apart, keep n and the largest |x| for the guard in docs/gpu.md.
8. min and max: 64-bit keys that sort as the type; i128 in two launches, high half, then low half among equals. For floats -0 and 0 are equal, and so are all NaNs: find in agg.rs which of two equal values the CPU keeps, first or last, and pick the same by slot position.
9. Groups. Key: up to 8 columns, 64 bytes, nulls as one bit each. hash64 with the statement's seed. Launch 1 claims a slot in an open table by the hash and keeps the lowest row position; launch 2 numbers new groups by that position and stores their keys; launch 3 compares every row's key with its group's: a difference sets HASH_CLASH. No thread waits for another. A row without a slot after 64 steps is kept back until the table has doubled. No room: OutOfMemory.
10. While all states fit 24 KB, each 1,024-slot batch totals in local memory first and adds once per group; else directly with atomics. Without GROUP BY use one reduction, and one group also for no rows.
11. keep_best { call, desc, k } from a Sort with top above: send only groups whose value, rounded to f64, is not worse than the k-th best. Rounding keeps order, so none that belongs is lost, and all ties come. NaN counts as greatest; nulls always go. Only for count, sum, min and max.
12. agg.rs: AggState gains load(group, &Totals { count, exact, float, extreme }), so finish() computes scale, rounding and types as always.
13. bench gpu_group: 16 million rows, 1, 6, 10,000 and 5 million groups.

Tests to write:
- prop_eval.rs, prop_group.rs (property), on every device of tests/support: against a plain loop; keys all equal, all different, 90% null; sums at the ends of i64 and i128; a table that doubles.
- prop_gpu_program.rs (property): random trees of prop_expr.rs over random batches, masks and lookups: equal bits to eval(); when eval() fails the card flags, and when it does not the card never flags. supports() accepts over half of them.
- prop_gpu_agg.rs (property): FragmentSpec with raw chunks against exec/hashagg.rs: equal rows; float sums inside the documented bound, and the largest gap printed; keep_best with a CPU Sort above equals no keep_best; wrong=digit in the mock is found.

Check: `cargo xtask check gpu sql`, then in the Linux VM, with the toolkit and no card, `cargo test -p gpu --release --features cuda,mock --test prop_eval --test prop_group --no-run`. M21-S11 runs it on a card

Hot path: `cargo bench -p gpu --features cuda --bench gpu_group`, run by M21-S11.

Do not build: placement (M21-S8), sorting, joins (M21-S6), a compiler at run time.

Done when: no seed shows a difference but float sums inside the bound.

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

## M21-S6 Hash join

- **Kind:** Build
- **Category:** GPU kernels
- **Stage:** 4
- **Runs after:** M21-S3

### Files

- Change: `crates/gpu/src/step/join.rs`
- Change: `crates/gpu/src/mock/join.rs`
- Change: `crates/gpu/cuda/join.cu`
- Change: `crates/gpu/benches/gpu_join.rs`
- Change: `crates/sql/src/gpu/stage/join.rs`
- Add: `crates/gpu/tests/prop_join.rs`
- Add: `crates/sql/tests/prop_gpu_join.rs`

### How

1. Collect the smaller side on the card, sort it by a hash of its key, and keep one entry per different key.
2. Look up all rows of the larger side at the same time, and first only count their partners.
3. Reserve exactly the space the result needs, then write it, in portions when it is large.
4. If the smaller side does not fit on the card, give up at once and let the processor do it.
5. Compare with a double loop for every kind of join and for keys that repeat a million times.

### Why

Large joins spend most of their time waiting for memory, and the card's memory is many times faster. One key that fills half a table breaks careless designs, so it is planned for from the start.

### Impact

Joins inside a fragment stay on the card, so rows do not travel back and forth between steps. It unblocks M21-S9. Red tier: a lost or doubled row is a wrong answer without an error. Read the property tests.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S6 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md, sections "Steps", "Kernel rules" and "Failures and fallback" (signed); docs/development-plan/00-contracts.md A4, B1, B9 and B18; crates/sql/src/gpu/ (chunk.rs, ids.rs and fragment.rs are complete); crates/gpu/src/step/select.rs, crates/gpu/src/mock/select.rs and crates/gpu/cuda/select.cu (patterns; gather and append are complete); crates/sql/src/exec/hashjoin.rs and plan/physical.rs; crates/sql/tests/prop_hashjoin.rs. Paper, ideas only: Rui and Tu, "Fast Equi-Join Algorithms on GPUs" (2017).

Goal: Join chunks on the card with a build side that lies there, for five kinds of join, with the rows the CPU's hash join gives.

If docs/decisions/M21-S2.md chose cuDF, stop.

Files:
  - Change crates/gpu/src/step/join.rs, crates/gpu/src/mock/join.rs, crates/gpu/cuda/join.cu, crates/gpu/benches/gpu_join.rs, crates/sql/src/gpu/stage/join.rs
  - Add crates/gpu/tests/prop_join.rs, crates/sql/tests/prop_gpu_join.rs

Build:
1. stage/join.rs, supports(kind, keys, residual) -> bool: Inner, Left, Right, Semi, Anti; 1 to 4 keys, both sides of one type: bool, integers, Decimal of equal scale, date, time, timestamps, uuid, or text by value id (char(n) with equal n). No float or Numeric keys. A residual only for Inner, where the fragment runs it as a Filter after the join. Full, Mark, Single and AntiNullAware stay on the CPU.
2. Build side, collected before the first chunk of the left side. BuildSide::Card is a pipeline (Scan, Filter, Project) that ends in a sink here. BuildSide::Host is any other plan: run its ordinary operators and send their batches with DeviceChunk::from_batches. Gather the live rows, only the columns needed above, and append them. Both sides use the fragment's one ValueIds, so equal text has equal ids.
3. Growing doubles and copies on the card. No room is OutOfMemory: the fragment runs again on the CPU. Nothing goes to disk. At most 2^31 - 2 rows.
4. Keys become 64-bit words (i128 and uuid two each), nulls apart. A row with a null key is never entered unless the key is null_safe; for Right it is kept and comes out unmatched. hash64: per word h = (h xor w) * 0x9E3779B97F4A7C15, then h = h xor (h >> 32), started from the statement's seed; finish with one more round.
5. Table: sort (hash64, row number) by hash with a stable radix sort, so equal input gives an equal table. Runs of one hash hold the rows of one key; compare each row's key with the first of its run, and a difference sets HASH_CLASH (the CPU does it then). An open table with twice as many slots as runs maps a hash to (first, count). So a key with a million rows costs one slot, and no other key walks over it.
6. Probe a chunk: hash each live row, find the slot, compare the full key with the run's first row. Launch 1 gives the number of matches per slot of the chunk, as u64 after a running sum, because one chunk can match far more than 2^32 pairs.
   - Semi: the mask keeps rows with a match. Anti: rows without one, null keys included. Nothing is copied.
   - Inner: the pairs. Left: the pairs, and one row with "no row" on the build side for each live row without a match.
   - Right: as Inner, plus one bit per run that was hit; finish() then gives every build row whose bit is not set, and those with null keys, with nulls on the left.
7. Output in portions of at most 16 million rows: a portion's slot j finds its probe row by bisection in the running sum, then build row = first + distance. Portions stand in probe order. gather makes the new chunk; the next stage gets it before the next portion is made. Ask cancel between portions.
8. An empty build side: Inner, Semi and Right end without asking the source; Left and Anti pass everything.
9. mock/join.rs: a HashMap from key bytes to rows and plain loops, not a copy of the kernels. It honours wrong=row and wrong=null.
10. Row numbers inside the kernels are checked against the sizes of both sides.
11. benches/gpu_join.rs, group gpu_join: 64 million probe rows against 10,000, 1 million and 50 million build rows, and one key with 30% of the build rows; build and probe apart.

Tests to write:
- prop_join.rs (property), on every device of tests/support: random keys of every supported type and pairs of them, 0 to 200,000 rows, 0, 10 and 90% nulls, few and many equal keys, null_safe, every kind, random masks and chunk sizes, against a double loop over sorted lists. Compare as bags.
- prop_join.rs: one key on 1 million build rows joined with 5 probe rows, in several portions; no build rows; only null keys; a test-only switch that cuts the hash to 4 bits: HASH_CLASH, never a wrong row.
- prop_join.rs: with a pool too small at each possible allocation: OutOfMemory, everything is freed, and the next join on the same device is right.
- prop_gpu_join.rs (property): FragmentSpecs with one to three joins, host and card build sides, text keys, against exec/hashjoin.rs on the same batches: equal bags for every kind. wrong=row and wrong=null in the mock are each found.
- unit: supports() for 40 key pairs.

Check: `cargo xtask check gpu sql`, then in the Linux VM, with the toolkit and no card, `cargo test -p gpu --release --features cuda,mock --test prop_join --no-run`. M21-S11 runs it on a card

Hot path: `cargo bench -p gpu --features cuda --bench gpu_join`. M21-S11 runs it and keeps the first numbers.

Do not build: joins larger than the card's memory in parts, sort-merge joins, the choice of sides (M11-S9 made it), placement (M21-S8), expression kernels (M21-S5).

Done when: every kind equals the double loop on all seeds with the mock, the kernels compile without a warning, one repeated key costs memory only for its own rows, and a full card is an OutOfMemory and nothing worse.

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

## M21-S7 Batched vector search and k-means

- **Kind:** Build
- **Category:** GPU kernels
- **Stage:** 4
- **Runs after:** M21-S3

### Files

- Change: `crates/gpu/src/step/vector.rs`
- Change: `crates/gpu/src/mock/vector.rs`
- Change: `crates/gpu/cuda/vector.cu`
- Change: `crates/gpu/benches/gpu_vector.rs`
- Change: `crates/search/src/vector/accel.rs`
- Change: `crates/search/src/vector/kmeans.rs`
- Change: `crates/search/src/vector/centres.rs`
- Change: `crates/search/src/vector/maintain.rs`
- Change: `crates/sql/src/gpu/vector.rs`
- Change: `crates/sql/src/gpu/stage/knn.rs`
- Add: `crates/gpu/tests/prop_vector.rs`
- Add: `crates/search/tests/it_accel.rs`
- Add: `crates/sql/tests/prop_gpu_knn.rs`

### How

1. Compute distances on the card with the same steps in the same order as the processor, so both give the same bits.
2. Recognise a query that asks for the nearest rows of many vectors at once, and answer all of them in one pass over the table.
3. Keep only the best few per question on the card, and fetch those rows in the ordinary way.
4. Let the index build hand its large rounds of comparing to the card.
5. When the card is busy or fails, compute that round on the processor.

### Why

One search is too small for a card. A thousand searches at once, or a million rows looking for their cluster, are exactly what it is good at, and today they take minutes.

### Impact

Batches of exact searches and vector index builds can use the card, with the same rows and the same index as before. It unblocks M21-S9. Amber tier: rows are fetched and measured again by the ordinary code. Read how ties are ordered.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S7 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md, sections "Steps" and "Kernel rules" (signed); docs/vectors.md (order of adding, 8-bit form, final); docs/development-plan/00-contracts.md A4, A7, B9, B14, B16 and B18; crates/kernels/src/distance/scalar.rs; crates/search/src/vector/def.rs, host.rs, kmeans.rs, centres.rs and maintain.rs; crates/sql/src/gpu/ (chunk.rs and fragment.rs are complete); crates/sql/src/exec/apply.rs, exec/sort.rs and opt/vector_rule.rs; crates/gpu/src/step/select.rs and crates/gpu/cuda/select.cu (patterns); docs/decisions/M18-S3.md and M18-S5.md.

Goal: Answer many exact nearest neighbour searches in one pass over the table, and speed up a vector index build. Results are those of the CPU.

If docs/decisions/M21-S2.md chose cuDF, stop.

Files:
  - Change crates/gpu/src/step/vector.rs, crates/gpu/src/mock/vector.rs, crates/gpu/cuda/vector.cu, crates/gpu/benches/gpu_vector.rs
  - Change crates/search/src/vector/accel.rs, crates/search/src/vector/kmeans.rs, crates/search/src/vector/centres.rs, crates/search/src/vector/maintain.rs
  - Change crates/sql/src/gpu/vector.rs, crates/sql/src/gpu/stage/knn.rs
  - Add crates/gpu/tests/prop_vector.rs, crates/search/tests/it_accel.rs, crates/sql/tests/prop_gpu_knn.rs

Build:
1. Distances. One pair of vectors is one thread: 16 sums, element i to sum i mod 16 in rising order, multiply, then add, the final additions in the order of docs/vectors.md. Same number types as scalar.rs. Square root and division are correctly rounded on the card, so l2_sq, dot, cosine_parts, l1 and l2_sq_u8, and the f64 that Metric::distance makes of them, equal the CPU's bit for bit. A bit that differs is a fault, not a tolerance.
2. Step nearest(rows chunk, column, queries, metric, k, state): distances of all live rows to all queries, in tiles of rows by queries that fit the free memory. Sort key per pair: class (0 number, 1 NaN, 2 null vector), distance with -0 as 0, position of the row in scan order: the order exec/sort.rs gives. state holds the k best per query from earlier chunks. Drop pairs that are not below a query's present k-th entry, append the rest, sort by query and key, cut to k. halfvec values widen first.
3. stage/knn.rs, matches(plan) -> Option<KnnSpec>: an Apply, inner or left with a condition that is true, whose inner side is Limit k over Sort by one ascending key, `column <op> outer vector` with <->, <#>, <=> or <+>, over Projects, Filters, Barriers and one Scan. No other outer reference inside, no OFFSET, k a constant of 1 to 1,000, filters that program::supports, a Vector or HalfVector column with a length. Else None.
4. Running it: read the outer rows with their ordinary operators into a RowStore. Take up to 4,096 of them, or as many as fit. For each such group scan the inner table once through the fragment's source and filter stage and call nearest. Keep the table's key columns of candidates beside the state.
5. Results from the CPU: get_many on cx.snapshot for the winning keys, then the inner projection and the distance through expr::eval, per outer row in key order as 2 sorts. The card only chose rows; every value a client sees was computed by the CPU. A key that get_many does not find is Failed.
6. An outer vector that is null or has other dimensions: the CPU path decides (NeedsCpu), so its error or its null order is the CPU's.
7. accel.rs, trait VectorAccel: Send + Sync, object safe: nearest_centres(set: &CentreSet, rows) -> Option<Vec<u32>>, split_pass(vectors, centres) -> Option<Pass { nearest, sums }>, hold(vectors). None means "not now", and the caller does it itself. No type of crates/gpu in search.
8. centres.rs: assign_many(rows, accel): the rule of assign() for each row: the 8 nearest group means, then the open centres of these groups, ties by lower id, all with fewer than 256 centres. On the card in two launches with the set uploaded once per stamp. maintain.rs calls it for its up to 1,024 rows. The result is the one assign() gives, so an index does not depend on the card.
9. kmeans.rs, split(): the at most 256 * k vectors are held on the card for its passes. sums: one thread per centre and dimension adds its members in row order in f64, as the CPU does, so centres are equal bit for bit and "same seed, same centres" holds.
10. sql/gpu/vector.rs implements the trait over GpuHost: only when rows * centres * dimensions is at least 2^26 for the call, gpu.mode of the session is not off (auto for background work), and try_lease succeeds at once. A lease lasts one call. Any GpuError: None, counted as a rerun. Lost: None from then on.
11. mock/vector.rs calls crates/kernels.
12. benches/gpu_vector.rs, group gpu_vector: 1, 100 and 1,000 queries over 100,000 rows of 1,536 dimensions; assign_many of 512 rows with 3,700 centres; one split pass.

Tests to write:
- prop_vector.rs (property), on every device of tests/support: all functions equal crates/kernels bit for bit, dims 1 to 2,100, huge, tiny, NaN, -0; nearest against a full sort with many equal distances, nulls, NaN, k above the rows, chunks of any size.
- it_accel.rs: train and Build::run with the mock and without give byte-equal centres and index rows; an accel that says None every third time, and one that fails, change nothing; check::verify is clean.
- prop_gpu_knn.rs (property): random tables with a policy, branch, own filters, equal vectors, 0 to 300 outer rows, inner and left: rows, order and distances equal the Apply on the CPU.
- unit: 20 plans matches() must take or refuse.

Check: `cargo xtask check gpu search sql --sim vector_build`, then in the Linux VM, with the toolkit and no card, `cargo test -p gpu --release --features cuda,mock --test prop_vector --no-run`. M21-S11 runs it on a card

Hot path: `cargo bench -p gpu --features cuda --bench gpu_vector`, run by M21-S11; `cargo xtask bench vector_centres` before and after, which must not get slower.

Do not build: search through the codes of an index on the card, placement (M21-S8), other clustering, new bytes on disk.

Done when: an index built with the card equals one built without it, and no search returns another row.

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

## M21-S8 Cost model and placement

- **Kind:** Build
- **Category:** Query planning
- **Stage:** 4
- **Runs after:** M21-S3

### Files

- Change: `crates/sql/src/opt/gpu_cost.rs`
- Change: `crates/sql/src/gpu/shape.rs`
- Change: `crates/sql/src/gpu/transfer.rs`
- Add: `crates/sql/tests/it_gpu_place.rs`
- Add: `crates/sql/tests/gpu_place/`
- Add: `crates/sql/tests/prop_gpu_cost.rs`

### How

1. Find the parts of a plan that could run on the card.
2. At start, measure how fast this card, this cable and this processor do each kind of work.
3. For each part compare both times, with copying and start-up included, and take the card only when it wins clearly.
4. Try the comparison again with guesses ten times too high and too low. If the card then loses, stay on the processor.
5. Check once more with the real size of the table just before the work starts.

### Why

The promise is that switching the card on never makes a query meaningfully slower. Small queries lose milliseconds by going there, and estimates are often wrong, so the default has to be the processor.

### Impact

The planner uses the card by itself where it pays, and leaves every small query alone. It unblocks M21-S9, and M22 measures how well it chooses. Amber tier: a wrong choice costs time, never an answer.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S8 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md, sections "Steps", "Cost model" and "Settings, counters, EXPLAIN" (signed); docs/development-plan/00-contracts.md A4, B9, B14 and B18; DATABASE_SPEC.md 4 (rules 1 and 3), 5 (row "Per-step CPU/GPU choice") and 6.8; crates/sql/src/opt/choose.rs, cost.rs, estimate.rs and stats.rs; crates/sql/src/plan/physical.rs; crates/sql/src/gpu/fragment.rs and loader.rs (from M21-S3); crates/engine/src/blockscan.rs (TableShape); docs/development-plan/M22-gpu-gate.md, slice M22-S2, which looks for your mistakes.

Goal: Mark plan nodes with Place::Gpu where the card is clearly faster, transfer and start-up included, and never where the numbers are unsure.

Files:
  - Change crates/sql/src/opt/gpu_cost.rs, crates/sql/src/gpu/shape.rs, crates/sql/src/gpu/transfer.rs
  - Add crates/sql/tests/it_gpu_place.rs, crates/sql/tests/gpu_place/, crates/sql/tests/prop_gpu_cost.rs

M21-S5, S6, S7 and S10 build program::supports, stage::join::supports, stage::knn::matches and feed::supports at the same time; today they say no. Take them through a trait Caps, so that your tests can say yes.

Build:
1. shape.rs, from_plan(&PhysicalPlan, &dyn Caps) -> Option<FragmentSpec>: the tree under a node, as docs/gpu.md defines a fragment. None for a Scan with points, an IndexScan, a volatile function anywhere below, or LockRows inside. A build side is Card when it is Scan, Filter and Project only, else Host. An Inner residual becomes a Filter. A Sort with top directly above an Aggregate gives keep_best. Text columns may serve only groups, join keys, =, <>, IN or a lookup, and statistics must say at most 65,536 different values; force skips the second test.
2. transfer.rs, Rates: nanos per call; bytes per second up, down and into pinned memory; for card and CPU each: decoding per value by encoding family, a simple operation, an aggregate call with few and with many groups, a build row and a probe row with a small and a large table, a vector element; wake_nanos.
3. measure(host, cx) -> Result<Rates>, called by M21-S9 at start, under 3 seconds and 256 MB: made-up tables of 1 and 8 million rows in memory, the card through fragment::run, the CPU through the ordinary operators on one thread, 5 times each, the median counts. Two sizes separate the fixed part from the part per row. A value outside a wide plausible range, or a spread over 3 times, is an error, and the host stays Off "calibration failed". Rates::fixed(..) serves tests.
4. wake_nanos: the first call after a second of rest may wait for a sleeping card. Start with 50 ms, then the highest of the last 8 seen.
5. t_cpu: the fragment's steps by CPU rates. t_card: wake if at rest, calls, staging, upload, card steps, download, results into batches. Upload and card work of different chunks overlap: take the larger sum plus one chunk of the smaller. Reading from the drive is equal on both sides and left out. Upload counts the stored bytes of the columns read. Rows that are not stored alone (TableShape) count at full width, and at the CPU's decoding cost on both sides.
6. place(plan, cx) returns at once when the host is not Ready, gpu.mode is off, or no Scan stores 8 MB. A key lookup must not reach the loop. Then walk from the root; at each node with a FragmentSpec compare the fragments that end at each depth below it, and take the cheapest total. So neighbouring steps stay together, because each border costs a download and an upload.
7. Guards for auto, all needed: t_card * 1.3 + 2 ms < t_cpu; the same with every guessed number (default selectivity, table never analysed, unknown parameter, guessed distinct count) ten times lower and higher, one by one and all together; at the high end the result fits gpu.max_result_bytes, and build sides and groups fit 70% of the card's memory; no Limit above that could stop a fragment of rows early. MARGIN 1.3 and SAVING 2 ms are named constants with their reason.
8. confirm(spec, shapes, rates) -> bool, called when the operator opens, before a byte is copied: real stored bytes from TableShape in place of planned ones, all guards again. False: the CPU does it, counted as declined. This catches statistics from a table that was a hundred times larger.
9. force: every node with a FragmentSpec is placed, largest first, without costs or guards; confirm answers true.
10. Feedback: when real card time over predicted time has a mean above 1.25 in the last 16 fragments, multiply card times by it, at most 10, never below 1. So a busy card makes itself less attractive. epoch() stays.

Tests to write:
- it_gpu_place.rs with gpu_place/: 50 plans with fixed Rates and statistics, each with the marked plan and one sentence why: small table, large scan, few and many groups, build side too large, text columns, LIMIT, two joins, a CPU step in the middle, sealed table, unknown parameter, 1% and 99% selectivity, never analysed.
- prop_gpu_cost.rs (property), random plans, rates and statistics: only nodes Caps allows are marked; off marks none; force marks at least what auto does; auto keeps the margin at all guard points; a slower link or longer wake never adds a mark.
- it_gpu_place.rs: confirm refuses a table with a hundredth of its planned rows; wake and feedback; measure() on the mock gives rates near those its virtual clock was told, and an impossible rate fails it; a key lookup never calls into shape.rs (counter).

Check: `cargo xtask check sql`

Hot path: `cargo xtask bench plan_time` and `cargo xtask bench sql_point`, before and after, with a Ready host on the mock and without one.

Do not build: kernels or stages (M21-S4 to S7), the operator and tests with the real Caps (M21-S9), parallel plans, a setting for any constant above.

Done when: every plan of gpu_place/ is the one its sentence explains, and no guard point of any seed breaks the margin.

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

## M21-S10 Stored blocks for the card, and warm scans

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M21-S3

### Files

- Change: `crates/engine/src/blockscan.rs`
- Change: `crates/engine/src/cache.rs`
- Change: `crates/engine/src/pageio.rs`
- Change: `crates/engine/src/iter/source.rs`
- Change: `crates/sql/src/txn/view.rs`
- Change: `crates/sql/src/gpu/feed.rs`
- Add: `crates/engine/tests/prop_blockscan.rs`
- Add: `crates/engine/tests/it_warm_scan.rs`
- Change: `crates/engine/benches/block_scan.rs`
- Add: `crates/sql/tests/it_gpu_feed.rs`
- Add: `crates/sql/tests/mem_gpu_feed.rs`

### How

1. For each stored block of the table find out whether anything newer lies in its key range.
2. Hand out blocks that stand alone as they are, and merge the rest into rows as every scan does.
3. Copy only the needed columns into memory the card can read by itself, several blocks at once, while the card works on the batch before.
4. Turn texts into numbers through each block's own dictionary.
5. Let ordinary scans keep blocks in memory that would otherwise stay empty.

### Why

A row counts only if no newer version of it exists somewhere else. Checking that row by row would cost as much as the query itself. Checking it once per block costs almost nothing.

### Impact

A large table reaches the card at the speed of memory and cable. Tables that fit into free memory are scanned from there, with and without a card. It unblocks M21-S9. Red tier: it decides which blocks may skip the merge of versions. Read the list in step 3 and the property test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S10 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md, sections "Chunks" and "Memory and streams" (signed); docs/storage.md (order, separators) and docs/format.md (header, internal columns); docs/development-plan/00-contracts.md A3, A4, B2, B3, B5 to B8 and C6; crates/engine/src/blockscan.rs (signatures), many.rs, pageio.rs, cache.rs, levels.rs, index/, iter/source.rs, iter/visible.rs, sample.rs, branch/buffer_view.rs and rowkey.rs; crates/sql/src/txn/view.rs and gpu/; crates/gpu/src/step/decode.rs; docs/decisions/M06-S9.md, M07-S5.md and M18-S10.md.

Goal: Give a scan as stored blocks where that is safe and as merged rows elsewhere, feed both to the card, and let scans fill unused memory.

Files:
  - Change crates/engine/src/blockscan.rs, crates/engine/src/cache.rs, crates/engine/src/pageio.rs, crates/engine/src/iter/source.rs, crates/engine/benches/block_scan.rs, crates/sql/src/txn/view.rs, crates/sql/src/gpu/feed.rs
  - Add crates/engine/tests/prop_blockscan.rs, crates/engine/tests/it_warm_scan.rs, crates/sql/tests/it_gpu_feed.rs, crates/sql/tests/mem_gpu_feed.rs

Build:
1. Snapshot::scan_blocks(table, range: &KeyRange, columns, filter: Option<&ScanFilter>, window_bytes) -> Result<BlockScan>; next() -> Result<Option<Piece>>: Piece::Stored(StoredBlock { page, at, header, need }) or Piece::Rows(Batch), in key order; together exactly the rows of Snapshot::scan, less those the filter rules out.
2. The base is the level that holds most blocks of the table (sample.rs finds it). Its index pages give each block's range of keys, from its separator to the next. For every other source of the snapshot, ancestors and write tables included, find whether it holds a key in that range: a write table by seek, a run or level by the separators of its blocks, which may say yes too often, never too rarely. Compare keys without table and branch.
3. A block is Stored only if all hold: no other source has a key in its range; it lies wholly inside the asked range; it holds rows of the base source's branch only, by min and max of the branch column; not sealed; no long values in an asked column; its schema version has every asked column; neither separator cuts between versions of one key. All else is Rows: neighbouring blocks form one range for VisibleScan. Every key belongs to exactly one piece.
4. need: Visible { min_seq, cap, check_seq, check_op, check_versions }: seq when the header's lowest or highest lies outside the bounds, op when deletes is not 0, versions unless lowest and highest are equal. A bulk segment stores 0 and gives every row its fixed_seq: compare that once, and check neither seq nor versions. With check_versions the caller also needs the key columns.
5. A Stored block whose min and max rule out the filter is left out. That is safe only here, because no other source holds a version of its keys.
6. Read in windows as many.rs does: two groups in flight, each block once. Pages from PageIo were checked when read: use BlockHeader::parse and do not compute the checksum again.
7. Snapshot::table_shape(table) -> TableShape { stored_bytes, rows, alone_share, sealed }, from memory only. alone_share = e^(-r / b), r rows in other sources, b base blocks: right for keys spread at random, too low otherwise.
8. Warm scans. Today no scan fills the cache (M06-S9), so a table that fits in memory is read from the drive every time. Cache::insert_if_room(id, page) keeps a page only when at least a tenth of memory.total_bytes is unreserved, evicts nothing, and enters the small queue. LevelSource and BlockScan offer it their blocks. model_cache.rs must pass unchanged.
9. view.rs: scan_blocks returns None when the transaction wrote to the table, and records the whole range as read for SERIALIZABLE. On None feed.rs answers NeedsCpu before copying anything.
10. feed.rs, supports(relation, columns) and the Source. Two pinned buffers of gpu.chunk_bytes, halved until the Query line allows them; under 8 MB each: NeedsCpu. Give each whole block, up to the buffer's size or 16,384 batches, a place for each asked column's bytes, in steps of 8. gpu.feed_tasks env tasks copy blocks and call step::decode::plan_column. Upload, and fill the other buffer while the card works.
11. Fit::Card: decode there, then `visible` with need. Fit::Host and Rows go over raw. A block with one Host column still sends the others encoded.
12. Text: read the block's dictionary on the CPU, at most 4,096 entries, intern each in ValueIds, upload the map from code to id. Other text is decoded and interned value by value.
13. Until M21-S4 is merged plan_column says Host for all but raw columns, and `visible` is not built: then send a block that needs it as Rows.
14. Counters gpu_sent_bytes, block_scan_stored_total, block_scan_merged_total. Bench block_scan: 1 GB in memory, 3 of 12 columns, 1 and 4 tasks.

Tests to write:
- prop_blockscan.rs (property), on the simulator, with histories as in prop_scan.rs and model_branch_reads.rs: deletes, many versions, runs, levels, 5 branches, bulk commits, random ranges, filters and seqs. Decode Stored pieces with BlockReader and apply `need` by a plain rule: the rows equal Snapshot::scan after the filter. At least half of the cases hold both kinds of piece.
- prop_blockscan.rs: the same while segments are replaced between two pieces, sealed, and with a column added later. A block forced to Stored under a newer row must make the test fail.
- it_warm_scan.rs: the second scan of a table that fits reads nothing from the disk; a larger table evicts no page of point reads.
- it_gpu_feed.rs on the mock: chunks equal the scan for every type, text with and without dictionary, a changed row in the middle, own writes refused.
- mem_gpu_feed.rs (memory): pinned and other memory stay inside the reservations plus 1 MB; a small budget gives NeedsCpu.

Check: `cargo xtask check engine sql`, then `cargo xtask mem64 mem_engine`

Hot path: `cargo xtask bench scan_rows` and `engine_get`, before and after; `block_scan`, first numbers.

Do not build: kernels (M21-S4), placement (M21-S8), a cache of decoded blocks, new bytes on disk, merging versions on the card.

Done when: no seed finds a row too many or too few, and a warm table is scanned without the drive.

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

## M21-S9 Wiring, fallback and equal results

- **Kind:** Build
- **Category:** Wiring and tests
- **Stage:** 5
- **Runs after:** M21-S4, M21-S5, M21-S6, M21-S7, M21-S8, M21-S10

### Files

- Change: `Cargo.lock`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/gpu/loader.rs`
- Change: `crates/sql/src/exec/gpu_ops.rs`
- Change: `crates/sql/src/exec/counters.rs`
- Change: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/index/vector.rs`
- Change: `crates/sql/src/sysviews/mod.rs`
- Add: `crates/sql/src/sysviews/gpu.rs`
- Add: `crates/sql/tests/prop_gpu_plans.rs`
- Add: `crates/sql/tests/it_gpu_faults.rs`
- Add: `crates/sql/tests/it_gpu_trade.rs`
- Add: `crates/sql/tests/it_gpu_explain.rs`
- Add: `crates/sql/tests/it_gpu_load.rs`
- Add: `lab/window/window-5.sh`
- Add: `lab/window/tests/window-5.sh`
- Change: `lab/window/README.md`

### How

1. Load the module in the background at start, test it with known answers, measure it, and only then let the planner use it.
2. Write the operator that runs a fragment and, whatever goes wrong, runs the ordinary operators instead.
3. Show in `EXPLAIN` and in a view what ran on the card, what was copied and what was done again.
4. Run thousands of random queries on both paths and compare every row and every error.
5. Break the card in every way the mock knows, and write the script that repeats the main tests on a real one in window 5.

### Why

Each part was tested alone. The promise to the user is about the whole: the same answer with the card, without it, and when it dies in the middle.

### Impact

Large queries use the card when `experimental.gpu` is on. It unblocks M21-S11, the first run on a real card. Red tier: it decides when an answer from the card is trusted. Read `gpu_ops.rs` and the list of faults that must be found.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S9 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md (signed), all of it; docs/development-plan/00-contracts.md A2 to A4, A9, B9, B14, B18, B22 and C6; the M21 files in docs/decisions/; all of crates/sql/src/gpu/ and crates/gpu/src/; crates/sql/src/exec/build.rs, exec/gpu_ops.rs, opt/explain.rs, opt/gpu_cost.rs and sysviews/mod.rs; crates/sql/tests/support/queries.rs, prop_plans.rs and trade/; docs/development-plan/M22-gpu-gate.md; lab/window/ and contracts A12.

Goal: Load the module safely, run fragments with the CPU as a net below them, show what happened, and prove equal results on random plans with every fault.

Files:
  - Change Cargo.lock, lab/window/README.md, crates/sql/Cargo.toml, crates/sql/src/database.rs, crates/sql/src/gpu/loader.rs, crates/sql/src/exec/gpu_ops.rs, crates/sql/src/exec/counters.rs, crates/sql/src/opt/explain.rs, crates/sql/src/index/vector.rs, crates/sql/src/sysviews/mod.rs
  - Add crates/sql/src/sysviews/gpu.rs, crates/sql/tests/prop_gpu_plans.rs, crates/sql/tests/it_gpu_faults.rs, crates/sql/tests/it_gpu_trade.rs, crates/sql/tests/it_gpu_explain.rs, crates/sql/tests/it_gpu_load.rs, lab/window/window-5.sh, lab/window/tests/window-5.sh

Build:
1. loader.rs. GpuHost::start, called by Database::open only with experimental.gpu on: one env Task opens library and device, runs the self-test and transfer::measure, then says Ready. Opening the database never waits for it. No library, driver or device, another version, a static program: Off with a reason, one log line, no error, no second try. The self-test runs each step on small inputs with answers written in the code; one wrong bit is Off, code 2104. close() waits for running fragments, then closes the device.
2. try_lease gives one of gpu.streams streams or None. After Lost or Failed the host is Off until a restart, and epoch() moves, so prepared plans plan again.
3. gpu_ops.rs, GpuOp { plan, spec, state }. open: confirm() first; false is declined. auto: try_lease, and None means the CPU at once; force waits for a lease with cx.cancel. Then, in the first next():
   a. run the whole fragment. Results go to host batches under a Query reservation; over gpu.max_result_bytes, or refused by the budget: NeedsCpu.
   b. close the stream, then hand out batches. So a slow client never holds the card.
   c. any GpuError: drop all results, close the stream, build the same plan part with every node on Place::Cpu, and run it on the same ReadView. Count gpu_steps_rerun_total and keep the reason. So no row comes twice.
   d. cancel and statement_timeout, asked between chunks, end as 57014, never as a rerun. Errors of the engine (Corrupt, Io) lead to the CPU run too, which reports them.
   e. close() at any time gives everything back. A second open() starts again.
4. A fragment without join or groups keeps the order of its Scan; the planner relies on it for ORDER BY on the key. Others promise none.
5. index/vector.rs hands gpu/vector.rs to WorkCx.accel, for CREATE INDEX and the background task.
6. counters.rs, explain.rs. A node on the card prints as "GPU Hash Join"; JSON gets "Place": "GPU". ANALYZE adds one line to the fragment's top node: chunks, stored and merged pieces, kB sent and received, transfer and kernel time; or "run again on the CPU: out of memory", "not used: smaller than planned", "not used: busy". Under a policy's Barrier none of these numbers: they count hidden rows (M15-S9).
7. sysviews/gpu.rs, sys.gpu, one row, superusers only: state (off, starting, ready, lost), reason, device, driver, memory_bytes, memory_used_bytes, link_up and link_down as measured, steps, steps_rerun, steps_declined, steps_busy, sent_bytes, received_bytes, last_rerun_reason, module (real or mock).
8. SET gpu.mode = 'force' without a ready host works and gives a notice with the reason.
9. window-5.sh, steps for kit.sh, no lab drive: setup with driver and toolkit of docs/gpu.md; one card of the signed generation, no other process; the module; all tests of crates/gpu with cuda; prop_gpu_plans and it_gpu_trade on the module; the gpu benches; trade data at scale 10, one total in auto and in off. A wrong answer is a finding. rehearse takes the mock.
10. The tests take the module from TEST_GPU_LIBRARY if set, else the mock inside the process.

Tests to write:
- prop_gpu_plans.rs (property), the differential test that M22-S5 runs again: per seed random tables (nulls, extremes, NaN, -0, text, decimals, dates, versions, a branch, sometimes a policy or an open write) and 100 queries of support/queries.rs plus vector batches. Run each with gpu.mode off, auto and force, chunks at their smallest: equal rows as bags, in order under a full ORDER BY, equal SQLSTATE; float sums inside the bound of docs/gpu.md, computed from sum(abs(x)). Each kind of step ran on the card over 100 times in all.
- prop_gpu_plans.rs: the same with random oom=N and lost=N: equal answers, and steps_rerun rises.
- it_gpu_faults.rs: each wrong=... fault alone is found by the comparison above; if one is not, stop and say so. With overflow the CPU gives 22003 and the card an answer.
- it_gpu_faults.rs: oom at every allocation of one fragment, and lost at every call: right answer, all memory back, the next statement works. 8 sessions on one stream. Cancel within 200 ms. A portal read row by row holds no lease. With 64 MB of memory.total_bytes answers stay right.
- it_gpu_trade.rs: q01 to q22 at scale 0.01 in force against the recorded answers. List the queries without a GPU step.
- it_gpu_explain.rs: each line of 6, text and JSON; a policy; sys.gpu; a new mode under a prepared statement.
- it_gpu_load.rs, #[ignore = "slow"]: builds the mock as a library and loads it; a missing file, a file that is no library, another version, no setting: one log line, state Off, queries work.

Check: `cargo xtask check gpu search sql --sim sql,txn`, then `cargo test -p sql --release --test it_gpu_load -- --ignored`, then `lab/window/window-5.sh rehearse`, whose real step is `TEST_GPU_LIBRARY=$PWD/target/release/libgpu.so cargo test -p sql --release --test prop_gpu_plans --test it_gpu_trade`

Hot path: `cargo xtask bench sql_point`, with the switch off and with it on.

Do not build: claims about speed (M22), a package with the module, other constants in gpu_cost.rs. If a kernel is wrong, add the failing case, then stop and name its slice.

Done when: every planted fault is found, no fault of the card reaches a client, and M21-S9.md names the differential test, its file, the seeds for the card and those queries.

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

## M21-S11 First run on a real card

- **Kind:** Owner
- **Category:** Rental window 5
- **Stage:** 6
- **Runs after:** M21-S9

### Files

- Change: `docs/gpu-machine.md`
- Add: `docs/decisions/M21-S11.md`

### How

1. Tick every box under "Ready to rent".
2. Rent any x86_64 machine with one whole NVIDIA card of the signed generation, by the hour.
3. Start `lab/window/window-5.sh`. It runs every device test of M21 on the card.
4. Try the two things a script cannot judge, then delete the machine.
5. If something is wrong, repair it at home with the mock, and rent again for a few hours. Paste the prompt.

### Why

A mock shows that the logic is right. Only a card shows that the kernels are. Kernels that have never run on a card will have faults, and a fault is cheapest on a small machine that is given back while you repair it.

### Impact

The GPU module has run on real hardware and gave the processor's answers. It completes M21 and unblocks M22. Red tier: kernels were merged without having run on a card, and this slice is the check on all of them.

### Ready to rent

- [ ] All slices of M21 up to M21-S9 are merged, CI is green, and every kernel compiles in the Linux VM without a warning.
- [ ] `lab/window/window-5.sh rehearse` passed with the mock on the commit you will run.
- [ ] You did the items of the milestone check below, "Break it on purpose" above all. If a planted fault was missed, rent nothing.
- [ ] The commit is written down and frozen.
- [ ] `docs/gpu-machine.md` has two or three offers with today's prices from the providers' own pages, stock, spending limit and the way to stop paying. The card must have the generation `docs/gpu.md` asks for. A shared machine is fine, a shared card is not. Do not rent from private people on a marketplace: this repository is not public. On 24 December 2026 AWS `g4dn.4xlarge` (T4) cost about 1.20 dollars an hour and `g6.4xlarge` (L4) about 1.32.

### Owner checklist

- [ ] Rent it with Ubuntu LTS and your SSH key. Then `lab/window/window-5.sh start --host <host> --commit <commit> --lab-drive none --hours 30`, and `lab/window/window-5.sh watch`.
- [ ] After setup look at `lab/window/state/5/evidence/`: `nvidia-smi` shows one card and no process, `nvcc --version` the signed version.
- [ ] Good result: every test of `crates/gpu` passes with `cuda`, and `prop_gpu_plans` and `it_gpu_trade` pass on the module. The benchmark numbers are first numbers for the decision file. They are no result; M22 measures.
- [ ] Look at the total over `order_line` at scale 10: equal answers in `auto` and in `off`, and the plan of the first names GPU steps.
- [ ] **Fill the card,** by hand: in a second window start a program that takes nearly all of the card's memory, for example a second server that runs a large join in force. The first server's queries stay right, and `last_rerun_reason` says that memory ran out.
- [ ] **Unload the driver,** by hand: stop the server, then `sudo systemctl stop nvidia-persistenced; sudo rmmod nvidia_uvm`, and start the server again. It starts at once, logs one line that no device was found, and answers everything.
- [ ] A test failed: let the script copy the failing seed or input, and delete the machine before you look for the reason. Repair it in a slice of its own, with the failing case as a test for mock and card. Then rent window 5 again and run all of it on the new commit.
- [ ] When the script prints `SAFE TO DELETE`, delete the machine, check on the provider's page that billing has ended, and run `lab/window/window-5.sh close`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M21-S11 of docs/development-plan/M21-gpu.md.

Read first: docs/gpu.md; docs/gpu-machine.md; docs/decisions/README.md, M21-S2.md and M21-S4.md to M21-S9.md; docs/development-plan/00-contracts.md A10, A12, B18 and C6; lab/window/README.md.

Results from the owner (fill in before pasting; the script wrote most of them to lab/window/state/5/evidence/):
- Commit of the window: ____
- Every box under "Ready to rent" ticked before renting (yes or no): ____
- Machine: card, card memory, driver, toolkit, link generation and width, processor, RAM: ____
- Tests of crates/gpu with cuda, passed and failed, last lines: ____
- prop_gpu_plans and it_gpu_trade on the module, seeds and last lines: ____
- First numbers of gpu_decode, gpu_group, gpu_join and gpu_vector, with their commands: ____
- Total at scale 10: answers equal (yes or no), GPU steps named in the plan (yes or no): ____
- Card filled by hand, driver unloaded by hand, outcome of each: ____
- Faults found, with seed or input, or "none": ____
- Earlier rentals of window 5 and what they found, or "none": ____
- `SAFE TO DELETE` printed, machine deleted, hours paid: ____
- Decided by (GitHub login) and date: ____

Goal: Record what the first run on a real card showed. This slice is documents only. You record; you do not judge or improve.

If a blank is empty, stop and ask for it. Never fill one in, and never round, correct or leave out a number.

Files:
  - Change docs/gpu-machine.md
  - Add docs/decisions/M21-S11.md

Write:
1. docs/decisions/M21-S11.md, in the format of contracts A10. First paragraph: whether every device test passed on the card, on which commit, and whether M22 may start. It may start only when no fault is open.
2. A table with one row per slice from M21-S3 to M21-S9: its device tests, passed or failed on the card, seeds.
3. A section "Faults": each with its seed or input, the slice that owns the step, and the commit that repaired it. A fault without a repair is open, and named in the first paragraph.
4. A section "First numbers": the benchmarks with command and machine, and the sentence that they compare with nothing and are no result.
5. docs/gpu-machine.md: a section "The machine of window 5" with the facts above. No price, address, account or host name. Leave the list for Gate 5 as it is.

Check: none (documents only)

Do not build: code, a repair of a kernel, a claim about speed, a change to docs/gpu.md.

Done when: a reader can tell from the first paragraph whether the kernels work on a card, and every fault has an owner.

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

After M21-S9 has merged, the owner does these by hand, before anything is rented. None needs a card. What needs one is in the checklist of M21-S11.

- **All tests:** `cargo xtask check base gpu engine search sql --sim sql,txn,vector_build --fuzz gpu_column`. The last line is `CHECK PASSED`. Then leave `TEST_SEEDS=5000 TEST_SEED_START=100000 cargo test -p sql --release --test prop_gpu_plans` running on your own computer. No failure.
- **The mock on your Mac:** build it with `cargo rustc -p gpu --release --features mock --crate-type cdylib --target-dir target/gpu-mock`. Put `gpu = true` below `[experimental]` and `library = "<absolute path>/target/gpu-mock/release/libgpu.dylib"` below `[gpu]` in the server's `config.toml`, start it and connect with `psql`. `SELECT state, module FROM sys.gpu;` says `ready` and `mock` after a few seconds. Then `CREATE TABLE big (id int PRIMARY KEY, n int); INSERT INTO big SELECT g, g % 97 FROM generate_series(1, 2000000) g;`. After `SET gpu.mode = 'force';` the plan of `EXPLAIN ANALYZE SELECT n, count(*), sum(id) FROM big GROUP BY n ORDER BY n;` names a `GPU` step. After `SET gpu.mode = 'off';` it names none, and the query gives the same 97 rows both times.
- **Take the card away in the middle:** start the same server with `GPU_TEST_FAULTS=lost=50` in front, and run that query in force until the state changes. Every answer is right. `sys.gpu` changes to `lost`, `steps_rerun` is at least 1, and later queries do not wait.
- **Small queries stay home:** in `auto`, `EXPLAIN SELECT * FROM orders WHERE id = 7;` and a total over the table `nation` show no GPU step.
- **Break it on purpose:** on a scratch branch let the rule in step 7 of M21-S4 ignore the row before (`crates/gpu/src/mock/decode.rs` and `crates/gpu/cuda/decode.cu`), and run `cargo xtask check gpu sql`. `prop_visible` must fail. Put it back, let `blockscan.rs` call every block Stored, and run `cargo xtask check engine`: `prop_blockscan` must fail. If either passes, the tests are too weak: do not rent a card. Throw the branch away.
