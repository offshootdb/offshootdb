# M23 · Plan for the change feed and self-updating views

**Goal:** Decide on paper how a client follows every change of a branch without a gap or a duplicate, and how a stored view keeps itself up to date from those changes. Then cut both into slices that can be built.<br>
**Phase:** 6, sync, object storage, graph, natural language<br>
**Depends on:** M20 (Gate 4 approved)<br>
**Spec:** section 5 (rows "Change feed" and "Self-updating views"), sections 4, 6.2, 6.4, 6.6 and 9 (milestone 6: "Write a separate plan for each before starting")<br>
**Switches:** none here. The plan proposes `experimental.change_feed` and `experimental.live_views`<br>
**Reserved ids:** none here. The table below reserves blocks for the milestones that this plan creates<br>
**Goes live when:** never by itself, because these are documents. The features go live through M27 and M28, the milestone files written here.

These slices write no code. Milestone 6 follows the GPU, so `DATABASE_SPEC.md` may still name an earlier milestone as the current one while you run them. That is fine: a plan may be ready early. No slice of M27 or M28 starts before the owner has set the "Current milestone" line to 6. M22-S4 corrects the files M23 to M26, but not the ones written here. So if a plan is older than Gate 5, compare its milestone file with `docs/decisions/M22-S4.md` before you run its first slice. The same holds for M29 to M31.

This file has one slice more than its brief. The feed and the views each need a design and a milestone file of their own, so the views are M23-S3. It stands before M23-S2, because the owner signs both together.

**How a build plan is written.** M23-S1, M23-S3, M24-S1, M25-S1 and M26-S1 each write two files: a design document in `docs/plans/`, and a milestone file from which later sessions build. These rules hold for all five.

1. The first line of the design document is "Status: draft, not signed". For each point of the prompt it gives the options, what each costs, and one answer with its reason. A default named in the prompt stands unless the code or a signed document proves it wrong.
2. The design document ends with three parts. "Where it is built and proven": the slices for the feature table of `README.md`. "Additions to the contracts": the exact lines for B21 to B24 and for the new section, ready to copy. "Decisions for the owner": one question per line, each with a recommendation.
3. When the decision file of the owner's slice exists already, this is a second run. Its answers are fixed, and only what they touch changes.
4. The milestone file has the form of `M05-log-buffer-recovery.md`, heading for heading: header lines, slice map, then for each slice Files, How, Why, Impact, an owner checklist for Owner and Gate slices, and the prompt. The milestone check comes last. `tools/plan_model.py` shows what the script reads. "Phase" is written as in this file, and "Depends on" names the milestone of the plan.
5. The shape follows contracts C2 to C4. A scaffold first: it adds every module with its final signatures, the bytes, the settings, the switch, the error codes, the fuzz targets and the benchmarks. Then stages of slices that run side by side and never list the same file. Then at most one wiring slice. An Owner slice in which a person uses the feature ends it, or a Gate slice where something has to be measured.
6. Every path is written out. A file under Change exists in the repository, or an earlier slice adds it. Open each file before you list it. The code exists by now, so use its real names, not those you expect.
7. A prompt has 350 to 950 words before the rules, and it stands alone: the session that gets it runs on Sonnet 5.6 and knows nothing else. It names files, signatures, algorithms, constants with default and range, every error with its code, and what happens on a crash, a full disk, a refused reservation and damaged input. A slice that needs more words is two slices.
8. A Build prompt has "Tests to write" with kind and file (contracts A4), an exact Check command (A5), "Do not build" and "Done when". One named test proves the "Done when" of the spec's row. It must also catch faults that are planted on purpose, or nobody knows whether it can.
9. The last line of each prompt is the marker that `tools/plan_model.py` calls `MARKER`, alone on its line. `check_plan.py --expand M27` puts the rules in its place and renews the table in `README.md`.
10. No number that nobody measured, no claim that a target is met, no "to be decided". An open question stands in the design document together with a default.

Five plans may be written at the same time, so numbers are given out here once. They become final when the owner signs and they stand in the contracts.

| Written by | Design document | Milestone file | Switch | Contracts section | Ids |
|---|---|---|---|---|---|
| M23-S1 | `docs/plans/change-feed.md` | `M27-change-feed.md` | `experimental.change_feed` | B26 | log records 112 to 115, manifest edits 116 to 119, engine tables 100 to 109, error codes 2700 to 2799 |
| M23-S3 | `docs/plans/live-views.md` | `M28-live-views.md` | `experimental.live_views` | B27 | engine tables 110 to 119, error codes 2800 to 2899 |
| M24-S1 | `docs/plans/object-storage.md` | `M29-object-storage-tier.md` | `experimental.object_tier` | B28 | log records 120 to 123, manifest edits 124 to 127, block kinds 80 to 87, error codes 2900 to 2999 |
| M25-S1 | `docs/plans/graph-queries.md` | `M30-graph-queries.md` | `experimental.graph` | B29 | engine tables 120 to 129, error codes 3000 to 3099 |
| M26-S1 | `docs/plans/natural-language.md` | `M31-natural-language.md` | none, it is a separate program | B30 | none |

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M23-S1 | Plan the change feed | Build | 1 | none |
| M23-S3 | Plan the self-updating views | Build | 2 | M23-S1 |
| M23-S2 | Sign the plan for feed and views | Owner | 3 | M23-S1, M23-S3 |

## M23-S1 Plan the change feed

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/plans/change-feed.md`
- Add: `docs/development-plan/M27-change-feed.md`
- Change: `docs/development-plan/README.md`

### How

1. Say exactly what "no gaps or duplicates" promises, to a client that stores its position and to one that does not.
2. Follow the log from the writer to the reader: a commit in parts, a bulk commit, a dropped table, a schema change, a restart.
3. Decide what one change carries, how long old log files wait for a slow reader, and what happens after that.
4. Choose the ways of delivery: SQL functions, PostgreSQL's replication protocol, or both.
5. Cut the work into slices, with one test that crashes both sides at random.

### Why

The log was built for recovery. It forgets old files, does not say whether a row is new or changed, and gives a lost sequence number out again. A feed that ignores one of these loses changes without a word.

### Impact

The owner can judge the feed before any code exists, and M27 can be built from its own file. It unblocks M23-S3. Amber tier: documents only, and the owner reads them for the signature in M23-S2.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M23-S1 of docs/development-plan/M23-change-feed-views.md.

Read first: docs/development-plan/M23-change-feed-views.md, all before its slice map (rules for both files, reserved ids); DATABASE_SPEC.md 4, 5 (Sync rows), 6.2 and 6.6; docs/development-plan/00-contracts.md A3, B2, B4 to B14, B21 and B22; docs/storage.md, docs/encryption.md, docs/backup.md, docs/catalog.md; crates/engine/src/log/, bulk.rs, compaction/retention.rs, backup/walk.rs, backup/pins.rs and backup/archive.rs; crates/server/src/service.rs, pgservice.rs and proto/machine.rs; crates/sql/src/exec/dml.rs, domain/runs.rs, mergefn.rs and ddl/rewrite.rs; PostgreSQL 18 documentation on logical decoding, the streaming replication protocol and logical replication message formats.

The spec may still name an earlier milestone as current. This plan comes before its milestone, so that is no conflict.

Goal: Design the change feed and cut it into slices. Spec 5: "Subscribe to the log from a sequence number", done when "No gaps or duplicates after a restart". Documents only.

Files:
  - Add docs/plans/change-feed.md, docs/development-plan/M27-change-feed.md
  - Change docs/development-plan/README.md

Build:
docs/plans/change-feed.md:
1. The promise. A position is the database's identity (docs/backup.md), a seq and the number of the change in its commit. A reader that names p gets every later change of its branch in commit order, each once per stream. A client that stores p together with its data sees no gap and no duplicate. One that only confirms to the server may get again what followed its last confirmation, and knows it by its position. A restored database has a new identity and refuses old positions (55000): the same seqs now mean other commits.
2. Only commits at or below LogWriter::durable_seq() leave the server, because a seq lost in a crash is given out again.
3. Reading: the current file up to an end that the log writer publishes after each sync; one read shared by many subscriptions; a commit of 1 GB in parts, with bounded memory; type 4 records, whose rows lie in segments that merges replace (keep them as ArchiveKeep does); notes (96, 97), today written only while the archive is on, for what never is a commit: dropped tables (edit 51) and key destruction.
4. Whose rows. Storage ids become table names through the catalog of that commit. Index entries and engine tables stay out. A table rewrite is a schema message, not a million inserts. After a restart at p the catalog of p may be merged away (kept_from). Default: a durable hold, a manifest edit that makes Retention treat (branch, p) as a live snapshot, here for tables 20 to 59 only. Views (M23-S3) will use it too.
5. What a change carries. The log has the whole new row, for a delete only the key, and never says whether a put was new. Compare: a mark in log rows and in the op column of blocks (new format level); reading the version before (merged away); an extra row in table 101 in the same commit, for subscribed tables only, that flush drops: the kind and, under REPLICA IDENTITY FULL, the old row. Default: the last. Show it for bulk commits, COPY, fast-forward and merge, which do not pass through dml.rs.
6. Subscriptions: named, durable, one branch, a list of tables (table 100). One made inside a REPEATABLE READ transaction starts at that snapshot, so a first copy and the feed meet exactly. An older start needs a log that still has it, else 55000. Each confirmation is a commit: say how often.
7. Slow readers. What keeps log files over a restart (LogPins live in memory, edit 101 is the pattern). Past feed.max_lag_bytes, or when the disk runs low, the subscription is lost: said at its next read and in sys.health. No commit waits or fails for a reader. On a quiet table empty confirmations move it on.
8. Delivery: (a) SQL functions for any driver: create, list, read after a position with a row limit and a waiting time, confirm, drop; waiting holds no worker (Next::Wait); (b) the logical replication protocol with pgoutput, for Debezium and PostgreSQL subscribers: list every command and message it needs; commit s has LSN s and ends at s + 1. Default: both over one reader, (a) first.
9. Branches: own commits only; a start below the fork is refused and names the parent; fast-forward and merge are one commit; after branch_drop one last message.
10. Rights: SELECT on each table, and a REPLICATION role option for (b). Under row security (b) refuses the table; (a) tests old and new image alone, as branch_diff does, so a row that leaves a role's view arrives as a delete. Say on which snapshot.
11. Encryption: a commit with parts of a destroyed domain says so. The destruction is an event too: copies that readers made are theirs to delete.
12. Memory at 64 MB for 1, 16 and 100 readers. Without a subscription no byte is written and no log file kept.
13. At least 15 failure points on both sides, each with what the client sees and does next.

docs/development-plan/M27-change-feed.md, about eight slices: scaffold with all bytes; log reader; subscriptions, holds and retention; rows into changes; SQL functions; protocol; crash suite "feed"; an Owner slice with a real consumer. The proof is a model test: server and client crash at random, and the client's list equals the model's commits. It must catch three planted faults: a skipped commit, one sent twice, one sent before it was durable.

Check: `python3 docs/development-plan/tools/check_plan.py --expand M27`, then `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, view maintenance and its rule for sums of floats (M23-S3), changes to the contracts or a signed document.

Done when: every failure point says what the client gets next, and the prompts of M27 name only files and types that exist or that an earlier slice adds.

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

## M23-S3 Plan the self-updating views

- **Kind:** Build
- **Category:** Design document
- **Stage:** 2
- **Runs after:** M23-S1

### Files

- Add: `docs/plans/live-views.md`
- Add: `docs/development-plan/M28-live-views.md`
- Change: `docs/development-plan/README.md`

### How

1. Say which sequence number a view stands for, and make that number visible.
2. Write the rule by which each SQL operator turns changed rows into changed view rows, and refuse the operators that have no safe rule.
3. Put the view's rows and its sequence number into one commit, so that no change counts twice.
4. Settle the cases where a stored total turns wrong or tells too much: fast-forward, row security, a destroyed tenant, sums of floats.
5. Cut the work into slices, with a test that compares every view with a full recompute.

### Why

A total that is wrong by one change looks like a right one. Only a rule that ties each view to one sequence number can be tested.

### Impact

M28 can be built from its own file once M27 is merged. It unblocks M23-S2. Amber tier: documents only, but they decide what a tenant's deletion means for totals over all tenants.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M23-S3 of docs/development-plan/M23-change-feed-views.md.

Read first: docs/development-plan/M23-change-feed-views.md, all before its slice map (rules for both files, reserved ids); docs/plans/change-feed.md; DATABASE_SPEC.md 4, 5 (Sync rows), 6.4 and 6.6; docs/development-plan/00-contracts.md B2, B5 to B10, B14, B18, B21 and B22; docs/catalog.md, docs/encryption.md, docs/branch-merge.md, and docs/gpu.md if it exists; crates/engine/src/snapshot.rs, branch/changes.rs, branch/fast_forward.rs, compaction/retention.rs; crates/sql/src/plan/logical.rs, opt/, exec/, index/maintain.rs, merge/diff.rs, merge/apply.rs, domain/func.rs, branchfn.rs. Papers: Budiu et al., "DBSP: Automatic Incremental View Maintenance for Rich Query Languages"; Griffin and Libkin, "Incremental Maintenance of Views with Duplicates".

The spec may still name an earlier milestone as current. This plan comes before its milestone, so that is no conflict.

Goal: Design views that keep themselves up to date, and cut the work into slices. Spec 5: "Incremental maintenance driven by the log", done when "View equals a full recompute at the same sequence number". Documents only.

Files:
  - Add docs/plans/live-views.md, docs/development-plan/M28-live-views.md
  - Change docs/development-plan/README.md

Build:
docs/plans/live-views.md:
1. The promise. A view states the seq v that it covers. Its rows, duplicates counted, equal its query on Engine::snapshot_at(branch, v). v never goes back. Compare work inside the writer's commit (fresh, but writers of one group conflict) with work in the background. Default: background, v and lag shown, and a function that waits until a view covers a seq. A writer never waits for a view.
2. Statement: CREATE MATERIALIZED VIEW with an option that makes it update itself, REFRESH as full recompute, relation kind m, rows in an engine table. A feed can follow a view.
3. Queries of version 1: filter, projection, inner join, UNION ALL, DISTINCT, GROUP BY with count, sum, avg, min and max. All else is 0A000 naming the part, also functions that are volatile or depend on a setting such as TimeZone.
4. The rule of each operator, with rows that carry a weight, as in DBSP. Filter, projection and UNION ALL work on the changes alone. Join: changed A with old B, plus new A with changed B. Old is the snapshot at v, new the one at s, so no copy of the inputs is kept; say what a missing index costs. Groups and DISTINCT keep a count and vanish at 0. When the smallest or largest value leaves, read the group again. Prove each rule, with one example.
5. Sums and averages of floats: adding and taking away again does not give the digits of a recompute. Default: recompute a touched group whole, in key order. For a direct query that adds in another order, or on a GPU, the tolerance of contracts B18 applies. Say what "equals" means then.
6. Input: the net change between v and s. Keys from the feed's reader, or from Snapshot::changes_from when the log is gone; old rows at v, new rows at s. Rows at v must outlive merges and restarts: use the durable hold of the feed's plan. A setting names the share of changed rows above which a full recompute is cheaper.
7. Commit: the view's rows and its state row (table 110: branch, v, status) in one commit, on condition that the state row is unchanged. So neither a crash nor a second worker counts a change twice. Large ones through BulkWriter.
8. Branches: one maintainer reads the log once for all 10,000. A branch costs nothing until its base tables change. A child inherits rows and v. The trap: fast-forward and merge copy the view's rows, and the base changes arrive on the target under a new seq and would count again. Default: bring the source's views up to date under the branch lock, then fast-forward with a state that means "exact at this very commit"; a merge leaves view rows out and maintains the target's view from the merge commit. Show it with seqs.
9. Row security: a stored total holds rows that a policy hides. Default: refuse a self-updating view over a protected table, and ENABLE ROW LEVEL SECURITY on a table that feeds one.
10. Tenants. Spec 6.6: "Destroying a key does not remove a tenant's contribution to cross-tenant totals. Track those views and recompute them." A view whose first key column is the domain column dies with the key. Every other view over such tables lies in domain 1 and may hold a tenant's own values (group keys, min, max). domain_destroy marks these stale in a durable step before the key goes, drops their rows at once, and recomputes them without the tenant; reading one meanwhile is 55000. Old backups keep old totals: say so.
11. Changes of the base: dropping a used column is 2BP01, a type change is refused, TRUNCATE and dropped rows (edit 51) mean a recompute.
12. Memory: batches in one MemGrant, spill, DiskFull; a view that keeps failing shows status and reason, never a wrong row.
13. At least 12 failure points with the state after each.

docs/development-plan/M28-live-views.md, depending on M27, about eight slices: scaffold; change plans of each operator; the maintainer; groups, min, max and floats; branches, fast-forward and merge; tenants and rights; statement, sys view and EXPLAIN; model and crash suite "views"; an Owner slice. The proof is a model test: random tables, random supported queries, branches, merges, destroyed tenants, crashes. After every step each view equals its query at v. It must catch three planted faults: a change counted twice, a lost delete, a fast-forward counted twice.

Check: `python3 docs/development-plan/tools/check_plan.py --expand M28`, then `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, changes to the feed's plan (report them), to the contracts or to a signed document.

Done when: every operator has a proved rule, and no failure point leaves a change missing or counted twice.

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

## M23-S2 Sign the plan for feed and views

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 3
- **Runs after:** M23-S1, M23-S3

### Files

- Change: `docs/plans/change-feed.md`
- Change: `docs/plans/live-views.md`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/README.md`
- Add: `docs/decisions/M23-S2.md`

### How

1. Walk through six short stories with the two documents and a pencil.
2. Answer the questions that the documents leave to you.
3. Read the first and the hardest prompt of each new milestone file.
4. Paste the prompt with your answers. It records the signature and copies the new lines into the contracts.

### Why

A feed is a promise to other people's systems. Once somebody builds on it, what a position means cannot change any more.

### Impact

The ids, switches and names of M27 and M28 stand in the contracts, and both can be built after the current milestone line says 6. Red tier: it changes the contracts and fixes new bytes on disk.

### Owner checklist

- [ ] Story 1, restart. A client confirmed position 105, received 106 to 108, stored them, and crashed before it confirmed again. Follow the document. Good result: a client that kept its own position asks for "after 108" and gets 109 first. One that relies on the server gets 106 again and can tell from the position that it has it.
- [ ] Story 2, slow reader. A subscriber is away for a week while the database writes. Good result: at the limit you choose, the subscription is declared lost with an error that names the reason. The disk does not fill, no commit waits, and nobody is told "all is well".
- [ ] Story 3, restore. You restore last night's backup, and a client comes back with this morning's position. Good result: refused, because the numbers now belong to other commits.
- [ ] Story 4, deleted tenant. A tenant's key is destroyed while a reader is behind. Good result: the reader is told that changes were left out, and that the tenant is gone.
- [ ] Story 5, fast-forward. On main a total is 10. On a branch one row adds 5, and the branch's total is 15. After the fast-forward the total on main must be 15. Follow the document with its sequence numbers. If you can reach 20, send it back.
- [ ] Story 6, total over all tenants. Tenant A has 100, tenant B has 40, the view shows 140. B's key is destroyed. Good result: the view gives an error for a while and then 100. It never shows 140 again. The document says that old backups still hold 140.
- [ ] Decide the delivery. Default: SQL functions first, then PostgreSQL's replication protocol, both on one reader. If nobody you know needs Debezium or a PostgreSQL subscriber, leave the protocol for later. That saves its slice.
- [ ] Decide how much log may wait for a slow reader before it is lost. Default: 10 GB, and never when the disk runs low.
- [ ] Decide whether views may lag. Default: yes, with the lag shown and a function to wait. Always exact would make writers of the same group wait for each other.
- [ ] Decide on row security. Default: no self-updating view over a protected table.
- [ ] Read the first prompt and the hardest one in `M27-change-feed.md` and in `M28-live-views.md`. Search the repository for five names from them, for example `git grep -n "durable_seq" crates/`. Each must exist, or an earlier slice must add it.
- [ ] Compare the ids under "Additions to the contracts" with contracts B21. No number may stand there twice.
- [ ] If anything is unclear, write down your answers so far, paste the prompt with "not signed", and run M23-S1 or M23-S3 again.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M23-S2 of docs/development-plan/M23-change-feed-views.md.

Read first: docs/plans/change-feed.md and docs/plans/live-views.md, above all their last three parts; docs/development-plan/M23-change-feed-views.md, the table of reserved numbers; docs/development-plan/00-contracts.md A10, B21 to B25 and C1; the slice maps of docs/development-plan/M27-change-feed.md and docs/development-plan/M28-live-views.md; docs/decisions/README.md.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Story 1, restart, agrees with the document (yes or no): ____
- Story 2, slow reader, agrees (yes or no): ____
- Story 3, restore, agrees (yes or no): ____
- Story 4, deleted tenant, agrees (yes or no): ____
- Story 5, fast-forward, total on main at the end: ____
- Story 6, total over all tenants, agrees (yes or no): ____
- Delivery (functions, protocol, or both and in which order): ____
- Log that may wait for a slow reader: ____
- Views may lag (yes or no): ____
- Self-updating views over tables with row security (refused or allowed): ____
- Answers to the other questions under "Decisions for the owner", feed: ____
- Answers to the other questions under "Decisions for the owner", views: ____
- Names searched in the repository, and which were missing: ____
- Exact text changes, or "none": ____
- Decision for the feed (signed or not signed): ____
- Decision for the views (signed or not signed): ____

Goal: Record the owner's decision on both plans, and put the signed names and ids into the contracts. You record; you do not judge or improve a design.

If a blank is empty, stop and ask for it. Never fill one in, and never guess what the owner meant.

Files:
  - Change docs/plans/change-feed.md, docs/plans/live-views.md
  - Change docs/development-plan/00-contracts.md, docs/development-plan/README.md
  - Add docs/decisions/M23-S2.md

Write:
1. docs/decisions/M23-S2.md first, in the format of docs/decisions/README.md: every blank in the owner's words, who decided and when, and what was rejected.
2. A plan is not signed when the owner says so, when a story has a "no", when story 5 does not end at 15, or when an answer differs from the document's recommendation in a way that changes a slice. Then leave its status line and the contracts as they are, and say that M23-S1 (feed) or M23-S3 (views) has to run again with this decision file. The feed can be signed without the views, never the other way round.
3. For a signed plan apply the listed text changes word for word. If one contradicts another part of the document or the contracts, stop and show both places. Then set its first line to "Status: signed by <login> on <date>, version 1".
4. docs/development-plan/00-contracts.md: copy the lines of "Additions to the contracts" as they stand. Rows go to the end of the tables in B21, B22 and B23, and waits into B24. B26 (feed) and B27 (views) stand directly after B25 and before Part C. Before that compare every number with the tables: if one is taken, stop and name both users of it.
5. docs/development-plan/README.md: in the feature table, the rows "Change feed" and "Self-updating views" get the slices from "Where it is built and proven". Change no other row.
6. Leave DATABASE_SPEC.md alone. Say at the end that no slice of M27 or M28 starts before its "Current milestone" line names milestone 6.

Check: `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, a new design, changes to the slices of M27 or M28, an answer to a question that the owner left open. List such questions at the end.

Done when: status lines, decision file and contracts agree, and every blank stands in the decision file with the owner's words.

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

- **The plan is sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`, and the table in `docs/development-plan/README.md` lists M27 and M28.
- **The check really looks:** in `docs/development-plan/M27-change-feed.md` delete one path from the "Files:" list inside the second prompt, but not from the list above it. Run the check again. Expect `PLAN CHECK FAILED` and an error that names this slice and the path. Undo it with `git checkout docs/development-plan/M27-change-feed.md`.
- **Nothing but documents changed:** `git log --name-only --format= --grep '^M23-'` lists paths under `docs/` only.
- **Nothing was left open:** `grep -n -i -E "tbd|to be decided|\?\?\?" docs/plans/change-feed.md docs/plans/live-views.md docs/development-plan/M27-change-feed.md docs/development-plan/M28-live-views.md` prints nothing.
- **Break the promise with a pencil:** take three rows from the table of failure points in `docs/plans/change-feed.md`, and for each try to find an order of events that loses a change or delivers one twice unnoticed. Expect to fail. If you succeed, the plan is not signed any more: run M23-S1 again with what you found.
- **Ids are unique:** in contracts B21 no log record, manifest edit, table id or error code of M27 and M28 lies in another milestone's block.
- **The name stays off the wire:** `grep -n -i offshoot docs/plans/change-feed.md docs/plans/live-views.md` finds it at most in running text, never in the name of a function, message, column or file on disk.
