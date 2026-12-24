# M24 · Plan for the object storage tier

**Goal:** Decide on paper how files that nobody reads any more move to S3-compatible storage and stay readable there, while everything that is in use stays as fast as before. Then cut the work into slices that can be built.<br>
**Phase:** 6, sync, object storage, graph, natural language<br>
**Depends on:** M20 (Gate 4 approved)<br>
**Spec:** section 5 (row "Object storage tier"), sections 4, 6.2 to 6.4, 6.6, 8 and 9 (milestone 6: "Write a separate plan for each before starting"); targets T1 and T2 must keep holding<br>
**Switches:** none here. The plan proposes `experimental.object_tier`<br>
**Reserved ids:** none here. The table at the top of `M23-change-feed-views.md` reserves a block for M29<br>
**Goes live when:** never by itself, because these are documents. The feature goes live through M29, the milestone file written here.

These slices write no code. They depend on M20 because its combined run is the measure of "hot path unchanged". `DATABASE_SPEC.md` may still name an earlier milestone as the current one while you run them. That is fine: a plan may be ready early. No slice of M29 starts before the owner has set the "Current milestone" line to 6.

The rules for both files that M24-S1 writes stand at the top of `M23-change-feed-views.md`, under "How a build plan is written".

M14 also left something to this plan: backups go to a folder today, and a store in the cloud needs the same client as this tier. So the plan covers both uses.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M24-S1 | Plan the object storage tier | Build | 1 | none |
| M24-S2 | Sign the plan for object storage | Owner | 2 | M24-S1 |

## M24-S1 Plan the object storage tier

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/plans/object-storage.md`
- Add: `docs/development-plan/M29-object-storage-tier.md`
- Change: `docs/development-plan/README.md`

### How

1. Decide what moves, what always stays local, and when a file counts as cold.
2. Write the steps of a move and of a deletion, with the state after a crash at every point.
3. Keep a slow or absent store away from commits, from hot reads and from the few worker threads.
4. Compare the ready-made client library with a small client of our own.
5. Say what backups, checks, upgrades and a copied data folder do with files that are not there.
6. Give the owner a formula for the monthly bill, without prices.

### Why

An object store answers far more slowly than a local drive, fails in new ways and charges for each request, and a wrong deletion there is final. Each of these can break something that works today.

### Impact

The owner can judge cost and risk before a client library enters the product. M29 can be built from its own file. It unblocks M24-S2. Amber tier: documents only, and the owner reads them for the signature.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M24-S1 of docs/development-plan/M24-object-storage.md.

Read first: docs/development-plan/M23-change-feed-views.md, all before its slice map (rules for both files, reserved ids); DATABASE_SPEC.md 4, 5 (row "Object storage tier"), 6.2 to 6.4, 6.6 and 8; docs/development-plan/00-contracts.md A3, B2, B4 to B8, B11, B13, B15 and B21 to B23; docs/storage.md, docs/encryption.md, docs/backup.md; crates/env/src/lib.rs; crates/engine/src/segment/reader.rs, pageio.rs, compaction/picker.rs, compaction/task.rs, branch/gc.rs, backup/types.rs, backup/fsstore.rs, upgrade.rs and health.rs; crates/server/src/workers.rs; docs/milestone-4-results.md; Amazon's S3 documentation on conditional requests, checksums and Signature Version 4.

The spec may still name an earlier milestone as current. This plan comes before its milestone, so that is no conflict.

Goal: Design the tier and cut it into slices. Spec 5: "Cold segments on S3-compatible storage", done when "Cold data readable, hot path unchanged". Documents only.

Files:
  - Add docs/plans/object-storage.md, docs/development-plan/M29-object-storage-tier.md
  - Change docs/development-plan/README.md

Build:
docs/plans/object-storage.md:
1. What stays local for good: log, manifest, keyring, every level but the last, and segments with rows of engine tables or of vector and text indexes. Commit, flush, recovery and local merges never wait for the store. Without it only statements that need a cold block fail.
2. The unit is a whole segment, byte for byte, so seals and checksums stay valid. Its index, filter, top and footer pages stay in a small local file, so a cold point read is one local round and one ranged GET. Work out the local share per TB from spec 6.3.
3. Which segments: level 7, not read for a set time (known only since the last start), or beyond a limit of local bytes. New rows over a cold range force a merge that downloads and uploads again. Compare: leave cold segments alone until the new data over them reaches a share of their size; or a level of its own below level 7. Estimate bytes up and down for each.
4. A move: PUT under identity, segment id and 16 random hex digits (after a crash an id can come again) with If-None-Match: * and CRC32C; HEAD; manifest edit 124; remove the local file once users() is 1. A table of all crash points. An object that no manifest names goes after a grace time.
5. A deletion: durable list first, object after the grace time, only under its own identity. A copied data folder has the same identity, and the two would delete each other's objects. Default: an owner object that every open replaces by a conditional write. Who lost it reads on, but uploads and deletes nothing.
6. Waiting. A GET holds one of 4 to 8 workers, so a few cold scans could stop every fast query. Compare: a limit on workers that may wait, workers of their own, giving the worker back. Also: timeout, cancel, retries with random pauses from env.rng, memory of parallel GETs, bringing back a segment that is read often.
7. The seam: trait ObjectStore in crates/env (put_new, get_range, head, delete, list), real and simulated. The simulator can lose the answer to a request that worked, delay, answer 503 and 403, cut or change a body, and lose an object.
8. The client: crate object_store or our own over rustls. For each: number and licences of new crates, growth of the binary, async runtime in a synchronous engine (A3), cryptography other than aws-lc-rs (forbidden by B8). A trial build outside the repository is allowed. A segment has at most 4 GB, so one PUT is enough. Default: our own, five calls and Signature Version 4, tested with Amazon's published examples.
9. Providers, from their documentation with link and date: conditional PUT, conditional replace, CRC32C, consistent listing. A probe at start refuses a store that lacks one.
10. Secrets through read_secret, never in config.toml or logs. TLS only. An unencrypted database would store plain rows there: refused unless a setting allows it.
11. Backups. cut() will name cold segments. Compare copying them with only naming them. Default: copy, once per chain of incremental backups, so no backup depends on the live bucket; a restore brings all files back. Also a BackupStore for M14 over the same client: put never replaces, exclusive() is a lease that a dead holder loses.
12. check, salvage, upgrade (new format level), sys views, health, a full disk (moving files helps), dropped branches, a destroyed key (the object stays, unreadable).
13. The bill: formulas with named prices for storage, PUT, GET and traffic, for moves, cold reads, repeated merges and backups; a setting that limits requests per month. No price from memory.
14. Test servers: MinIO and Garage are AGPL and stay out. Default: the simulator, a small HTTP fake in crates/testkit, and a real bucket from the long run on the owner's computer (contracts A9). No rented server waits for it.
15. A table of at least 15 failures: SQLSTATE, what still works, what ends it. An unreadable cold block is an error, never a missing row.

docs/development-plan/M29-object-storage-tier.md, about ten slices: scaffold with bytes and simulator; client; local page file and cold reads; mover and deletion; picker; waiting; backup store; wiring with crash suite "tier"; lab run, in a short rental window of its own (contracts A12); an Owner slice with a real bucket. The proof: a model test with every fault of point 7, where each answer is right or an error, and which catches a planted early removal of the local file; and engine_get, engine_commit, sql_point and gate4-combined with the tier off, on, and on beside cold scans.

Check: `python3 docs/development-plan/tools/check_plan.py --expand M29`, then `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, a dependency, a bucket, changes to the contracts or a signed document.

Done when: each crash point and failure has one answer, none lets a commit or a hot read wait for the network, and the owner can choose a client from numbers.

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

## M24-S2 Sign the plan for object storage

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M24-S1

### Files

- Change: `docs/plans/object-storage.md`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/README.md`
- Add: `docs/decisions/M24-S2.md`

### How

1. Walk through six stories, most of them accidents, with the document and a pencil.
2. Work out one month's bill for a database you can imagine, with prices you look up yourself.
3. Choose the client library and the provider for the tests.
4. Paste the prompt with your answers. It records the signature and copies the new lines into the contracts.

### Why

Your users' data will lie on somebody else's machines, and a deletion there cannot be undone. You also pay the bill.

### Impact

The client, the ids and the switch of M29 are fixed, and it can be built after the current milestone line says 6. Red tier: it fixes new bytes on disk, approves a dependency, and settles when a file may be deleted.

### Owner checklist

- [ ] Story 1, power cut in a move. The object is complete in the bucket, the manifest does not name it yet, and the power fails. Good result: after the restart the local file is still in use, and the object is removed later as one that nobody names. No row was ever at risk.
- [ ] Story 2, the store is away. The network fails for an hour. Good result: commits and all reads of local data go on as before. A query that needs a cold block gives an error that names the store after a set time. It never returns fewer rows.
- [ ] Story 3, a copied folder. Somebody copies the data folder to a second machine and starts both. Good result: only one of them may upload and delete. The other says so and still reads.
- [ ] Story 4, a lost object. A rule in the bucket deletes files older than 90 days. Good result: `check` finds it and names the segment, a query over it is an error, and the last backup holds a copy. Read what the document says about such rules, because you must never set one.
- [ ] Story 5, restore. The bucket of the live database is gone for good. Good result: the newest backup restores everything without it.
- [ ] Story 6, four slow reports. Four users start scans over cold data at the same moment on a machine with four workers. Good result: a lookup by key from a fifth user still answers at once.
- [ ] Work out the bill. Take 1 TB of cold data, 100,000 cold point reads and one full scan a month, and one full backup. Look up today's prices on the provider's own page and put them into the formulas. Compare the sum with the price of a 1 TB local drive. If it is not clearly cheaper, ask yourself who needs this feature.
- [ ] Choose the client: the library `object_store` or a small one of our own. Look at the number of new crates, the licences and whether a second cryptography library comes along. Contracts B8 allows only one, so taking the library may mean changing that rule. Default: our own.
- [ ] Decide on plain data in the bucket. Default: refused for an unencrypted database unless a setting allows it.
- [ ] Decide on backups. Default: a backup copies cold files too, once.
- [ ] Choose a provider and a spending limit for the test that the long run repeats at night. Open the account yourself. No session needs its key before M29.
- [ ] Read the first prompt of `M29-object-storage-tier.md` and the one about moving and deleting. Search the repository for five names from them. Each must exist, or an earlier slice must add it.
- [ ] If anything is unclear, write down your answers so far, paste the prompt with "not signed", and run M24-S1 again.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M24-S2 of docs/development-plan/M24-object-storage.md.

Read first: docs/plans/object-storage.md, above all its last three parts; docs/development-plan/M23-change-feed-views.md, the table of reserved numbers; docs/development-plan/00-contracts.md A10, B8, B21 to B25 and C1; DATABASE_SPEC.md 8; the slice map of docs/development-plan/M29-object-storage-tier.md; docs/decisions/README.md.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Story 1, power cut in a move, agrees with the document (yes or no): ____
- Story 2, store away, agrees (yes or no): ____
- Story 3, copied folder, agrees (yes or no): ____
- Story 4, lost object, agrees (yes or no): ____
- Story 5, restore without the bucket, agrees (yes or no): ____
- Story 6, four slow reports, agrees (yes or no): ____
- Bill worked out: provider, date of the prices, sum per month, local drive for comparison: ____
- Client (object_store with its exact version, or our own) and the reason: ____
- New dependencies approved, each with licence, or "none": ____
- Plain data of an unencrypted database in the bucket (refused by default, or allowed): ____
- Backups of cold files (copied or only named): ____
- Local bytes kept, or age after which a file counts as cold: ____
- Grace time before an object is deleted: ____
- Provider and spending limit for the nightly test: ____
- Answers to the other questions under "Decisions for the owner": ____
- Names searched in the repository, and which were missing: ____
- Exact text changes, or "none": ____
- Decision (signed or not signed): ____

Goal: Record the owner's decision on the object storage tier, and put the signed names, ids and dependencies into the contracts. You record; you do not judge or improve the design.

If a blank is empty, stop and ask for it. Never fill one in, never look up or correct a price, and never ask for a key or write one down.

Files:
  - Change docs/plans/object-storage.md
  - Change docs/development-plan/00-contracts.md, docs/development-plan/README.md
  - Add docs/decisions/M24-S2.md

Write:
1. docs/decisions/M24-S2.md first, in the format of docs/decisions/README.md: every blank in the owner's words, who decided and when, what was rejected, and for each approved dependency its purpose, licence and size as docs/plans/object-storage.md gives them.
2. The plan is not signed when the owner says so, when a story has a "no", or when an answer differs from the document's recommendation in a way that changes a slice. Then leave its status line and the contracts as they are, and say that M24-S1 has to run again with this decision file.
3. If the chosen client brings a cryptography library other than aws-lc-rs, contracts B8 forbids it. Stop, unless the owner's blank says in plain words that B8 changes. Then change that one line of B8 and say so in the decision file.
4. If it is signed, apply the listed text changes word for word. If one contradicts another part of the document or the contracts, stop and show both places. Put the decided values for local bytes, age and grace time into the document where they differ. Then set its first line to "Status: signed by <login> on <date>, version 1".
5. docs/development-plan/00-contracts.md: copy the lines of "Additions to the contracts" as they stand. Rows go to the end of the tables in B21, B22 and B23, and waits into B24. B28 stands after B25, in the order of the numbers, before Part C. Compare every number with the tables first: if one is taken, stop and name both users of it. A dependency that the owner did not approve gets no row.
6. docs/development-plan/README.md: in the feature table, the row "Object storage tier" gets the slices from "Where it is built and proven". Change no other row.
7. Leave DATABASE_SPEC.md alone. Say at the end that no slice of M29 starts before its "Current milestone" line names milestone 6.

Check: `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, a Cargo.toml entry, a bucket, changes to the slices of M29, an answer to a question that the owner left open. List such questions at the end.

Done when: status line, decision file and contracts agree, every blank stands in the decision file with the owner's words, and no secret stands anywhere.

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

After both slices have merged, the owner does these by hand.

- **The plan is sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`, and the table in `docs/development-plan/README.md` lists M29.
- **The check really looks:** in the slice map of `docs/development-plan/M29-object-storage-tier.md` change the stage of the scaffold from 1 to 3 and run the check again. Expect `PLAN CHECK FAILED` with the name of that slice. Undo it with `git checkout docs/development-plan/M29-object-storage-tier.md`.
- **No code and no dependency came in:** `git log --name-only --format= --grep '^M24-'` lists paths under `docs/` only. `Cargo.lock` is not among them.
- **No secret was written down:** `git log -p --grep '^M24-' | grep -n -i -E "AKIA|secret_access|BEGIN .*PRIVATE"` prints nothing.
- **Break the plan with a pencil:** choose three rows from the table of crash points in `docs/plans/object-storage.md`, and for each try to find an order of events in which the only copy of a segment is deleted. Expect to fail. If you succeed, the plan is not signed any more: run M24-S1 again with what you found.
- **Hot path:** follow one commit and one lookup of a local row through the document. Neither may touch a line that speaks of the network.
- **Nothing was left open:** `grep -n -i -E "tbd|to be decided|\?\?\?" docs/plans/object-storage.md docs/development-plan/M29-object-storage-tier.md` prints nothing.
