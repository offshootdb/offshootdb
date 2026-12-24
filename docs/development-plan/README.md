# OffshootDB: development plan

Prepared 23 December 2026, and reordered on 24 December so that servers are rented for as few hours as possible. This breaks `DATABASE_SPEC.md` into <!--n:milestones-->27 milestones and <!--n:slices-->215 slices. Each slice is one piece of work for one Claude Code session on Sonnet 5.6, with a prompt ready to paste. <!--n:hand-->26 of the slices are done by you.

PHASE-MAP

Red milestones end in a gate: a measured run, then your decision. No phase starts until the gate before it is approved.

## How to use it

1. **Pick a milestone** whose "Depends on" milestones are merged. M01 comes first. M02 depends on nothing: its first slice (M02-S8) can start the same day. No server is rented for building.
2. **Run its slices stage by stage.** Many milestones open with a design document and your sign-off, then a scaffold slice. The scaffold adds the empty modules with their final signatures, settings, dependencies, error codes and switches.
3. **Run every slice of a stage at the same time,** one session per slice, each in its own git worktree. Slices in one stage never share a file, so their branches merge without conflicts.
4. **Merge the stage, then start the next.** Each slice is one pull request. CI must be green on Linux x86_64, Linux aarch64 and macOS.
5. **Do the owner slices yourself.** The next stage waits for them. Each has a checklist, and a prompt that records your result.
6. **Do the milestone check** at the bottom of the milestone file. Sessions test their own work; this check is your own look at the result. In a gate milestone the planted faults of that check come before the rental, not after it.
7. **Leave the switch off** until the gate named in contracts B22 is approved.

To run a slice, open a new Claude Code session on Sonnet 5.6 at the root of its worktree and paste the prompt. The prompt names what to read, what to build, what to test and where to stop.

```
git worktree add ../offshootdb-m05-s4 -b m05-s4
cd ../offshootdb-m05-s4
claude --model claude-sonnet-5-6
```

On a laptop with 16 GB of memory, run two or three Build sessions at a time. Compiling the rival databases for the benchmarks needs a lot of memory, so run that session alone, with `CARGO_BUILD_JOBS=2`.

## When a server is rented

Six short windows, and nothing between them. The rules are in [contracts A12](00-contracts.md). Every window has a script that sets the server up, runs everything, goes on after a stop, copies the results off, and says when you may delete the server. Before each one you tick a list called "Ready to rent".

| Window | What runs | Merged first | Hours (range) | Cost before tax |
|---|---|---|---|---|
| 1 | Machine check, rivals signed, Gate 1: M02-S1, M02-S7, M04-S6 | M03, M02-S2 to M02-S6, M02-S9, M04-S1 to M04-S5 | 16 (10 to 26) | 8 to 20 dollars |
| 2 | Gate 2 with 60 power cuts: M09-S6 | M05 to M08, M09 up to M09-S9 | 52 (35 to 95) | 25 to 65 dollars |
| 3 | Gate 3: M17-S6, with a virtual machine near Neon for about 9 hours | M10 to M16, M17 up to M17-S9 | 88 (55 to 160) | 42 to 110 dollars, and Neon's usage |
| 4 | Settings sweep and Gate 4: M20-S4 | M18, M19, M20 up to M20-S6 | 41 (25 to 65) | 20 to 51 dollars |
| 5 | First run on a real NVIDIA card: M21-S11 | M21 up to M21-S9 | 15 (8 to 30) | about 18 dollars |
| 6 | Gate 5: M22-S3 | M22 up to M22-S6, no open fault from window 5 | 42 (25 to 80) | about 73 euros |

- **Every number here is an assumption,** worked out from the descriptions of the runs. Nothing was measured. The rehearsals will give better ones. The cost of windows 1 to 4 is the expected hours at 0.479 and at 1.25 dollars an hour, window 5 at 1.20 dollars, window 6 at 1.73 euros. Look prices up on the day.
- **A failed gate costs its whole window again,** because all runs of a gate share one commit and one machine.
- **Building stops while a gate is open.** The spec asks for that. It comes to about 12 days over the whole plan, and your time to decide. No slice of the next phase starts early.

## Rules that hold across the plan

- **Shared interfaces** are fixed in [the contracts](00-contracts.md). A slice builds against those names and never against another milestone's internals.
- **On-disk ids.** Each milestone owns a block of encoding ids, log record types, table ids and error codes (contracts B21), so parallel branches never clash.
- **Signed documents.** `docs/format.md`, `docs/storage.md`, `docs/encryption.md` and `docs/backup.md` fix the bytes on disk. They change only with your sign-off.
- **Hot files** (contracts C2) are touched only by a milestone's scaffold or its last wiring slice. Two milestones merged in the same week may both add a line to one of them. Keep both lines.
- **Merge tiers.** Green: CI is enough. Amber: you skim the diff. Red: you read the diff and its tests before merging. Red covers durability, on-disk bytes, encryption, isolation, sign-in, row security and deletion. Each slice's Impact names its tier. Well over half of the slices are Red, because this is a storage engine. Plan your own reading time for that.
- **Targets and gates never move to fit a result.** A failed gate stops the work and comes back to you with the measurements.

## How quality is enforced

| When | What runs | Who |
|---|---|---|
| In every slice | The tests the prompt names, and `cargo xtask check` for the crates it changed | The session |
| At every merge | All tests, 200 crash seeds per suite, short fuzzing, golden files, licence check, on three platforms | CI |
| Every night of work | The long run: an hour of fuzzing per group, 20,000 new crash seeds per suite, slow tests | Your own computer, for nothing |
| Every week | On x86_64: memory sanitizers, fuzzing of the block format, client and backup suites | Hosted CI, at most about 14 dollars a month (assumed) |
| After every milestone | The milestone check | You |
| Before every rental | The rehearsal in the Linux VM, the planted faults, for Gates 3 and 4 seven green long runs | You |
| After every phase | The gate, at least three full runs. From Gate 3 on, also the speed of this commit against that of the last gate, on the same server | You, in a rental window |

## Milestones

<!--table:milestones-->
| Milestone | Slices | By hand | Stages | Depends on | Goes live when |
|---|---|---|---|---|---|
| [M01 · Foundations](M01-foundations.md) | 9 | 1 | 4 | nothing | it is merged. Nothing here is a product feature. |
| [M02 · Benchmark lab](M02-benchmark-lab.md) | 9 | 4 | 6 | nothing | the owner signs M02-S7. The lab is a tool. Nothing in it ships with the product. |
| [M03 · Block format](M03-block-format.md) | 11 | 1 | 6 | M01 | the owner approves Gate 1 in M04-S6. Nothing is stored for a user before that. |
| [M04 · Compression benchmark and Gate 1](M04-compression-benchmark.md) | 6 | 1 | 3 | M03 | the owner records a go at Gate 1 in M04-S6. Until then nothing in M05 starts. |
| [M05 · Log, write buffer, segments and recovery](M05-log-buffer-recovery.md) | 9 | 1 | 6 | M04 (Gate 1 approved) | it is merged and the milestone check below has passed. Only later milestones use it until Gate 2 approves the storage engine. |
| [M06 · Memory budget, index, filters and compaction](M06-memory-index-compaction.md) | 12 | 0 | 4 | M05 | it is merged and the milestone check below has passed. Only later milestones use it until Gate 2 approves the storage engine. |
| [M07 · Branches](M07-branches.md) | 11 | 0 | 6 | M06 | it is merged, the milestone check below has passed and Gate 2 approves it. Until then `experimental.branches` stays off by default. |
| [M08 · Encryption, safe retries and audit](M08-encryption-retries-audit.md) | 9 | 1 | 6 | M06 | Gate 2 is approved (contracts B22). Until then all three switches stay off, and no real data is stored with encryption on before an outside cryptographer has read `docs/encryption.md`. |
| [M09 · Storage gate, Gate 2](M09-storage-gate.md) | 9 | 1 | 6 | M07, M08 | the owner records a go at Gate 2 in M09-S6 and M09-S7 is merged. Until then nothing in M10 starts, and the repository stays private. |
| [M10 · SQL core](M10-sql-core.md) | 11 | 1 | 6 | M09 (Gate 2 approved) | it is merged and the milestone check below has passed. There is no server yet, so only programs that link the crate and the example shell can use it. Users reach it with M12, after Gate 3. |
| [M11 · Planner, joins, indexes and constraints](M11-planner-joins-indexes.md) | 11 | 0 | 4 | M10 | it is merged and the milestone check below has passed. Until M12 adds a server, only programs that link the crate and the example shell can use it. Users reach it after Gate 3. |
| [M12 · Transactions, server and sign-in](M12-transactions-server.md) | 10 | 1 | 5 | M11 | Gate 3 is approved. Until then the server starts only with `experimental.server` on, and `SERIALIZABLE` works only with `experimental.serializable` on. |
| [M13 · System tables and ORMs](M13-system-tables-orms.md) | 10 | 1 | 4 | M12 | the server does, after Gate 3. `compat.capture`, a developer aid, stays off by default for good. |
| [M14 · Backup and restore](M14-backup-restore.md) | 7 | 1 | 5 | M12 | `experimental.backup` is on by default, after the owner approves Gate 3. Until then it works only with the switch on. |
| [M15 · Row security, branch diff and merge](M15-row-security-merge.md) | 9 | 0 | 4 | M12 | Gate 3 is approved. Until then both switches stay off by default. With `experimental.row_security` off, `CREATE POLICY` and `ENABLE ROW LEVEL SECURITY` are errors, and a database that already uses them does not open. |
| [M16 · Operations](M16-operations.md) | 9 | 1 | 4 | M12 | Gate 3 is approved, together with the server. Packages are built for the owner only; nothing is published before the owner decides it. |
| [M17 · SQL gate, Gate 3](M17-sql-gate.md) | 9 | 1 | 5 | M13, M14, M15, M16 | the owner records a go at Gate 3 in M17-S6 and M17-S7 is merged. A public release is a separate decision of the owner. |
| [M18 · Vectors](M18-vectors.md) | 10 | 0 | 4 | M17 (Gate 3 approved) | Gate 4 is approved in M20. Until then `experimental.vectors` stays off by default, and T4 is not claimed. |
| [M19 · Full-text and hybrid search](M19-full-text-hybrid.md) | 9 | 1 | 6 | M18 | Gate 4 is approved in M20. Until then `experimental.full_text` stays off by default. |
| [M20 · Search gate, Gate 4](M20-search-gate.md) | 6 | 1 | 5 | M19 | the owner records a go at Gate 4 in M20-S4 and M20-S5 is merged. Until then nothing in M21 starts. |
| [M21 · GPU module](M21-gpu.md) | 11 | 2 | 6 | M20 (Gate 4 approved) | Gate 5 is approved in M22-S3. Even then `experimental.gpu` stays off by default (contracts B22), and only people who turn it on use the card. |
| [M22 · GPU gate, Gate 5](M22-gpu-gate.md) | 6 | 1 | 5 | M21 | the owner records a go at Gate 5 in M22-S3 and M22-S4 is merged. Even then the module is used only where someone turns it on. |
| [M23 · Plan for the change feed and self-updating views](M23-change-feed-views.md) | 3 | 1 | 3 | M20 (Gate 4 approved) | never by itself, because these are documents. The features go live through M27 and M28, the milestone files written here. |
| [M24 · Plan for the object storage tier](M24-object-storage.md) | 2 | 1 | 2 | M20 (Gate 4 approved) | never by itself, because these are documents. The feature goes live through M29, the milestone file written here. |
| [M25 · Plan for graph queries](M25-graph.md) | 2 | 1 | 2 | M20 (Gate 4 approved) | never by itself, because these are documents. The feature goes live through M30, the milestone file written here. |
| [M26 · Plan for natural language queries](M26-natural-language.md) | 2 | 1 | 2 | M20 (Gate 4 approved) | never by itself, because these are documents. The feature goes live through M31, the milestone file written here. |
| [M32 · Plan for realtime apps and live branches](M32-realtime.md) | 3 | 1 | 3 | M23 (change feed and views signed) | never by itself, because these are documents. The features go live through M33 and M34, the milestone files written here. |
<!--/table:milestones-->

## What can run at the same time

- **Start now:** M02-S8, and the letter to the BranchBench authors (see Open points). M02-S2 follows, then the rest of M02 but M02-S1 and M02-S7.
- **Phase 1:** M03 starts after M01. M04-S1 to M04-S5 need M03 and M02-S2 to M02-S6, not the rented server and not the signed rivals. When they and M02-S9 are merged, window 1 opens: M02-S1, M02-S7, M04-S6.
- **Phase 2:** M05, then M06. M07 and M08 run side by side. M09 needs both.
- **Phase 3:** M10, M11, M12 in order. Then M13, M14, M15 and M16 side by side. M17 needs all four.
- **Phase 4:** M18, M19, M20 in order.
- **Phase 5:** M21 with the mock, window 5, then M22 with the mock, window 6.
- **Phase 6:** M23 to M26 in any order once their "Depends on" is met. The spec asks for a separate plan before each, so these hold design slices and your sign-off only. They write the build plans as M27 to M31.
- **Last of all:** M32, once M23 is signed. It plans realtime for apps and live branches, and writes the build plans M33 and M34. They are built after M27 and M28.

## Where each feature of the spec is built

| Feature | Built in | Proven in |
|---|---|---|
| Compressed blocks | M03-S4, M03-S5, M03-S6, M03-S8, M03-S9 | M04-S6 |
| Crash-safe writes | M05-S4, M05-S9 | M09-S5, M09-S8, M09-S6 |
| Low-RAM reads | M06-S3, M06-S4, M06-S8 | M09-S2, M09-S6 |
| Compaction | M06-S6, M06-S7 | M09-S2, M09-S6 |
| Snapshots (MVCC) | M05-S8, M06-S9 | M12-S2, M17-S3 |
| Instant branches | M07-S2, M07-S3, M07-S7 | M09-S3, M09-S6 |
| Keep or discard a branch | M07-S3, M07-S9, M15-S4, M15-S5, M15-S6 | M15-S8 |
| Safe retries | M08-S6, M12-S10 | M08-S6 |
| Audit trail | M08-S7, M12-S10, M13-S10 | M08-S7 |
| Per-tenant deletion | M08-S4, M08-S5, M08-S9, M13-S10 | M08-S8, M14-S5 |
| PostgreSQL dialect | M10-S4, M10-S5, M10-S7, M10-S8, M10-S9, M10-S11 | M17-S2 |
| Transactions | M12-S2, M12-S3, M12-S4, M12-S10 | M17-S3 |
| Joins, indexes, constraints | M11-S4, M11-S5, M11-S6, M11-S7, M11-S8, M11-S9, M11-S11 | M11-S10 |
| PostgreSQL wire protocol | M12-S5, M12-S6, M12-S7, M12-S8 | M12-S9 |
| ORM support | M13-S2, M13-S3, M13-S4, M13-S5, M13-S9 | M13-S6, M13-S7, M13-S8 |
| Backups | M14-S7, M14-S2, M14-S3 | M14-S5, M14-S6 |
| Row-level security | M15-S2, M15-S3, M15-S9 | M15-S7 |
| Vector columns and search | M18-S2, M18-S3, M18-S4, M18-S5, M18-S6, M18-S7, M18-S10 | M20-S2, M20-S4 |
| Hybrid search | M19-S6 | M19-S7, M19-S8 |
| Full-text search | M19-S2, M19-S3, M19-S4, M19-S5, M19-S9 | M19-S7 |
| Accelerated analytics | M21-S4, M21-S5, M21-S6, M21-S10 | M22-S3 |
| Per-step CPU/GPU choice | M21-S8 | M22-S2, M22-S3 |
| Change feed | M23-S1 | set by its own plan |
| Self-updating views | M23-S3 | set by its own plan |
| Object storage tier | M24-S1 | set by its own plan |
| Graph queries | M25-S1 | set by its own plan |
| Natural language queries | M26-S1 | set by its own plan |
| Live branches (added by the owner, contracts B25) | M32-S1 | set by its own plan |
| Realtime for apps (added by the owner, contracts B25) | M32-S2 | set by its own plan |

## Open points

These came up while the plan was written. None blocks M01.

**Start early, because they take time**

- **BranchBench has no licence.** Gate 3 in the spec needs it, and its repository showed no licence on 23 December 2026. Ask the authors for permission to run it, add an adapter and publish results. Without a yes, M17-S4 cannot start.
- **GitHub plan and CI cost.** A free plan may not protect `main` in a private organisation repository, and macOS runners cost much more per minute than Linux. Decided in M01-S1. The whole nightly work on hosted machines would cost about 300 dollars a month by Gate 3 (assumed), so the long run stays on your own computer (contracts A9).
- **Lawyer:** the FSL text, the copyright holder and the contributor agreement. Coding can start before this. Going public cannot.
- **Outside reviews:** the encryption design (M08-S2) before anyone stores real data, and sign-in and access (M12-S6) before a public release.

**Your decisions, with the default the plan uses**

- **What a kept branch costs.** Fast-forward writes the branch's changes to the target as one commit. It is safe and keeps reads fast, but a branch with very large changes takes time to keep.
- **What a merge does.** It moves rows, never schema. A row changed on both sides is a conflict, even in different columns. The same branch cannot be merged twice.
- **PostgreSQL's error texts.** PostgreSQL repeats the wrong value in some errors ("Key (id)=(1) already exists"). The plan leaves values out everywhere (contracts A2). Say so if clients should get the full text.
- **Retry keys pile up on `main`** while branches are open, because removing them would count as a change to `main`. The default accepts the growth.
- **Gate limits the spec leaves open:** T2 at 1,000 reads a second, T4 at 50 searches a second, crash and power-cut counts, and "meaningfully slower" as more than 5%. You sign them in the gate checklists before the first number exists.
- **Gate 5 compares with one CPU core,** because no slice builds parallel query plans on the CPU. The result also shows the factor against all cores.
- **What the change feed owes to live branches.** Before you sign the feed in M23-S2, read "What the feed must give" in [M32](M32-realtime.md). Its first point matters even without M32: if confirmations are commits on `main`, anybody who follows `main` blocks every fast-forward.

**Not in this plan**

- **A standby server.** The spec rules out clusters. If a machine is lost, you restore a backup and lose up to about the last minute of commits (M14).
- **PostgreSQL features that are refused with a clear error:** triggers, PL/pgSQL, `CREATE EXTENSION` (except `vector`), generated columns, `CREATE DATABASE` and collations other than `C`. M13-S8 asks which of them your applications need.
- **PostgreSQL search features left out:** `ts_headline`, `ts_rank_cd`, and `gin` indexes on JSON, arrays and trigrams.
- **`WITH RECURSIVE` comes only in phase 6,** as the spec says. Some drivers use it to look up enum types, so you may want it in phase 3.
- **Schemas of dropped tables stay in the manifest.** Each is small, but a database that creates temporary tables without end grows slowly.

**Not verified**

- Dataset terms and licences were read on 23 December 2026, supplier prices on 24 December. The owner slices tell you to check them again.
- Whether a provider's power off is a hard one, and whether its drives have power loss protection. No provider says it clearly. Window 2 finds out in its first hour.
- Every number in the prompts that is not from the spec (buffer sizes, page fill, thresholds) is a design estimate. The gates measure whether they hold.

## The rules every prompt ends with

Each prompt already carries these lines. They are repeated here so they can be read in one place. The source is `tools/rules.txt`; after changing it, run `python3 docs/development-plan/tools/check_plan.py --expand`.

```text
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
