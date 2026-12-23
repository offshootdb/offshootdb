# M07 · Branches

**Goal:** Let anyone make a branch of the whole database in one small write, work on it alone, and then keep the result or throw it away. Ten thousand branches stay open at once, share the same files, and give their space back when they are dropped. A whole table can be dropped from one branch in one small write too.<br>
**Phase:** 2, storage engine<br>
**Depends on:** M06<br>
**Spec:** sections 6.4, 5 (instant branches, keep or discard a branch) and 9 (2c); target T3<br>
**Switches:** `experimental.branches`<br>
**Reserved ids:** block kinds 40 to 47 (40 used), log record types 40 to 47 (none used), manifest edits 48 to 55 (48 to 52 used), engine tables 10 to 14 (none used), error codes 700 to 799<br>
**Goes live when:** it is merged, the milestone check below has passed and Gate 2 approves it. Until then `experimental.branches` stays off by default.

M07 runs beside M08. Both change `engine.rs`, `state.rs`, `snapshot.rs`, `bulk.rs`, the commit path, the segment files and the manifest edits. Keep both sides when you merge, with one exception: both add `View::has_live_children` to `state.rs`, and only M07's version stays. M07-S9, M07-S10 and M07-S11 are listed before M07-S8 because they run first.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M07-S1 | Scaffold: branch module, records and hooks | Build | 1 | none |
| M07-S2 | Persistent segment list | Build | 2 | M07-S1 |
| M07-S3 | Create and drop branches | Build | 2 | M07-S1 |
| M07-S4 | Fork points keep versions | Build | 2 | M07-S1 |
| M07-S5 | Reads and commits on a branch, with unflushed parent rows | Build | 2 | M07-S1 |
| M07-S6 | Reachability and clean-up | Build | 3 | M07-S2, M07-S3, M07-S4, M07-S5 |
| M07-S7 | Compaction across branches | Build | 3 | M07-S2, M07-S3, M07-S4, M07-S5 |
| M07-S9 | Fast-forward | Build | 3 | M07-S2, M07-S3, M07-S4, M07-S5 |
| M07-S10 | Dropping a whole table | Build | 4 | M07-S6, M07-S7, M07-S9 |
| M07-S11 | Space of dropped tables | Build | 5 | M07-S10 |
| M07-S8 | 10,000 branches: model, crash and memory tests | Build | 6 | M07-S6, M07-S7, M07-S9, M07-S10, M07-S11 |

## M07-S1 Scaffold: branch module, records and hooks

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `docs/storage.md`
- Change: `fuzz/Cargo.toml`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/base/src/settings/branch.rs`
- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/fuzz.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/buffer/table.rs`
- Change: `crates/engine/src/segment/mod.rs`
- Add: `crates/engine/src/segment/branch_page.rs`
- Change: `crates/engine/src/manifest/edit.rs`
- Change: `crates/engine/src/manifest/store.rs`
- Change: `crates/engine/src/compaction/mod.rs`
- Change: `crates/engine/src/compaction/retention.rs`
- Change: `crates/engine/src/compaction/merge.rs`
- Add: `crates/engine/src/compaction/fork_retention.rs`
- Add: `crates/engine/src/branch/mod.rs`
- Add: `crates/engine/src/branch/record.rs`
- Add: `crates/engine/src/branch/tree.rs`
- Add: `crates/engine/src/branch/node_store.rs`
- Add: `crates/engine/src/branch/list.rs`
- Add: `crates/engine/src/branch/swap.rs`
- Add: `crates/engine/src/branch/lifecycle.rs`
- Add: `crates/engine/src/branch/fast_forward.rs`
- Add: `crates/engine/src/branch/buffer_view.rs`
- Add: `crates/engine/src/branch/relabel.rs`
- Add: `crates/engine/src/branch/reach.rs`
- Add: `crates/engine/src/branch/gc.rs`
- Add: `crates/engine/src/branch/drops.rs`
- Change: `crates/engine/tests/fuzz_quick.rs`
- Add: `crates/engine/tests/prop_branch_records.rs`
- Add: `crates/engine/tests/golden_branch_edits.rs`
- Add: `crates/engine/golden/v1/manifest-branches.man`
- Add: `crates/engine/benches/branch_create.rs`
- Add: `crates/engine/benches/branch_read_depth.rs`
- Add: `fuzz/fuzz_targets/branch_page.rs`

### How

1. Write down the few new bytes: five manifest edits and one small page in a segment.
2. Finish the branch records: names, parents, fork points, and the rule for which rows a branch sees.
3. Give today's code one hook in each place the next slices need, with today's behaviour behind it.
4. Add the settings, error codes, fuzz target and empty benchmarks.
5. Leave the rest as stubs that refuse to work, or that say "may hold rows" where that is the safe answer.

### Why

Nine sessions build on these names, four of them at once. The rule for what a branch sees must be written once, in one place, or each part would invent its own.

### Impact

M07-S2 to M07-S5 can start together, and a database without branches is stored exactly as before. Red tier: new bytes on disk. Merging it is your sign-off of the new section in `docs/storage.md`, so read that section first.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S1 of docs/development-plan/M07-branches.md.

Read first: docs/development-plan/00-contracts.md A2, A4, A6, B0, B2, B4 to B7, B21, B22, C1 and C2; DATABASE_SPEC.md 6.4; docs/storage.md (signed); all of crates/engine/src/.

Goal: Fix the bytes branches need, and add the branch module with final signatures and every hook the next slices fill. Nothing changes for a database without branches.

Files:
  - Change docs/storage.md, fuzz/Cargo.toml, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs, crates/engine/Cargo.toml, crates/engine/src/lib.rs, crates/engine/src/fuzz.rs, crates/engine/src/engine.rs, crates/engine/src/state.rs, crates/engine/src/snapshot.rs, crates/engine/src/recover.rs, crates/engine/src/bulk.rs, crates/engine/src/buffer/table.rs, crates/engine/src/segment/mod.rs, crates/engine/src/manifest/edit.rs, crates/engine/src/manifest/store.rs, crates/engine/src/compaction/mod.rs, crates/engine/src/compaction/retention.rs, crates/engine/src/compaction/merge.rs, crates/engine/tests/fuzz_quick.rs
  - Add crates/base/src/settings/branch.rs, crates/engine/src/segment/branch_page.rs, crates/engine/src/compaction/fork_retention.rs, crates/engine/src/branch/mod.rs, crates/engine/src/branch/record.rs, crates/engine/src/branch/tree.rs, crates/engine/src/branch/node_store.rs, crates/engine/src/branch/list.rs, crates/engine/src/branch/swap.rs, crates/engine/src/branch/lifecycle.rs, crates/engine/src/branch/fast_forward.rs, crates/engine/src/branch/buffer_view.rs, crates/engine/src/branch/relabel.rs, crates/engine/src/branch/reach.rs, crates/engine/src/branch/gc.rs, crates/engine/src/branch/drops.rs
  - Add crates/engine/tests/prop_branch_records.rs, crates/engine/tests/golden_branch_edits.rs, crates/engine/golden/v1/manifest-branches.man, crates/engine/benches/branch_create.rs, crates/engine/benches/branch_read_depth.rs, fuzz/fuzz_targets/branch_page.rs

Build:
1. branch/mod.rs: declarations, and this design as its doc comment. A row carries the id of the branch that wrote it. A view is a list of Source { branch, min_seq, max_seq }, nearest first: the branch up to the snapshot, then each ancestor up to its child's fork point. A source shows rows with a seq from min_seq to max_seq; min_seq is 0 unless a table was dropped (M07-S10). A branch writes only above its fork point, so the first source that has a key decides, deletes included. Levels and segments stay global. For each branch that wrote rows a node lists the segments that hold them; children use it with their own cap, never a copy. Lists only save reads: a segment they have not seen may hold rows of every branch.
2. docs/storage.md, new section "Branches" with the line "Status: draft until the owner merges M07-S1". Manifest edits: 48 create (id u32, parent u32, fork seq u64, created i64, flags u8 with bit 0 dropped, name length u8, name), 49 drop (id u32), 50 next branch id (u32), 51 table rows dropped (table u32, branch u32, seq u64), 52 that drop forgotten (same fields; never in log notes, as it concerns files only). A snapshot group holds the creates by rising id, edit 50, then the open 51s. Without 50 a dropped id could return and show old rows. Segment: branch pages, kind 40, between top pages and footer, their count u32 at the footer's next spare offset. Page body: count u16, 6 zero bytes, up to 125 entries of 32 bytes in rising branch order: branch u32, deletes u32 (stops at its maximum), rows u64, lowest seq u64, highest seq u64. No user data, so never sealed. Count 0: every row belongs to MAIN. Add crash points for create, drop, dropped tables and segment removal.
3. settings/branch.rs (default; range): max_branches (20,000; 1 to 10,000,000), max_depth (256; 1 to 4,096), max_buffer_ancestors (8; 1 to 64), use_lists (true), rewrite_dead_percent (30; 5 to 100), clean_up_millis (1,000; 10 to 3,600,000). Set the built flag of experimental.branches. Codes: NotFound "branch" 700, "table" 703, AlreadyExists "branch name" 701, Conflict "target moved" 702, Corrupt "branch page" 710, "branch list" 711.
4. tree.rs: Tree<K: Ord + Clone, V: Clone> with new, from_sorted, get, insert, remove, range, iter, len, memory_bytes. A clone is cheap and never changes. For now: Arc<BTreeMap> with Arc::make_mut.
5. record.rs, complete: BranchRecord { id, name, parent, fork_seq, created_micros, depth, dropped } and BranchTable, Trees by id, by name and by (parent, child): get, live(id), by_name, children, sources(branch, seq), create, drop. MAIN ("main") is built in and never stored. sources leaves out a source whose cap is at or below its own fork_seq, but MAIN always stays last. create wants a rising id, an existing parent and fork_seq at or above the parent's. drop frees the name, keeps the record (name empty) while it has children, and erases dropped records without children, going upwards; erased() counts them. Names: 1 to 63 bytes of [A-Za-z0-9._/-], first not "." or "-".
6. drops.rs: Drops, a Tree keyed (table, branch, seq) with add and remove, complete. manifest: BranchEdit { Create, Drop, NextId, DropRows, ForgetDrop }, State.branches and State.drops. Each part of State sits behind an Arc, so a branch edit copies no segment list. Engine::open with a branch record and the switch off is NotSupported("experimental.branches"); drops need no switch.
7. state.rs. Shared::install_with(manifest, make: FnOnce(&State) -> Result<Vec<Edit>>, opened) builds the edits under the install mutex; install calls it. Shared::set_lists(f: FnOnce(&View) -> NodeStore) replaces only the lists, under the same mutex. Before install_with applies the edits it asks swap::change for the new View.lists. The live list keeps each snapshot's branch, seq and Arc<[Source]>, and MergeSeqs gains `views`, a copy of these. View::has_live_children(branch): some live branch descends from it. It replaces M08's stub.
8. snapshot.rs: snapshot and snapshot_at take any live branch. Below the branch's fork_seq snapshot_at is NotFound "snapshot"; below kept_from it still works at exactly a child's fork point or a live snapshot's cap on that branch. Until M07-S5, reads on a branch other than MAIN are NotSupported("M07-S5") and commits stay refused.
9. Retention gains may_drop_delete(&self, branch) -> bool, true for MAIN only, and merge.rs asks it. engine.rs gives the Compactor fork_retention::factory(), KeepVisible for now. The first View takes swap::at_open. WriteTable gets a Presence.
10. Stubs. S2: NodeStore (new() is empty and complete: may_hold is true, own_bytes 0), list::flat, branch_page::{BranchRows, encode_pages, parse_page}, SegmentReader::read_branches. S3: Lifecycle, a field of Engine made at open, and on Engine create_branch, drop_branch, branches, branch_id(name) -> Result<Option<BranchId>>. S5: Presence (first_seq says Some(Seq(0))), make_room (always flush_now: right but slow), Relabel. S6: Reach, GcTask, Engine::clean_up. S7: swap::{change, at_open, cover_missing, verify}, giving an empty store. S9: Engine::fast_forward. S10: Engine::drop_table_rows.

Tests to write:
- prop_branch_records.rs (property): random creates, drops and dropped tables against a plain model that walks parents. sources, names and erased records agree, also after a rewrite and reopen; no id comes back.
- golden_branch_edits.rs (golden): each edit, and a dropped parent with a live child.
- unit: open with the switch off; a branch edit keeps the segment list's Arc pointer; bad names.

Check: `cargo xtask check base engine --sim compaction --fuzz manifest_file,branch_page`

Do not build: any stub's body.

Done when: M05's and M06's tests pass unchanged, and M07-S2 to M07-S5 need no hot file.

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

## M07-S2 Persistent segment list

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M07-S1

### Files

- Change: `crates/engine/src/branch/tree.rs`
- Change: `crates/engine/src/branch/node_store.rs`
- Change: `crates/engine/src/branch/list.rs`
- Change: `crates/engine/src/segment/branch_page.rs`
- Change: `crates/engine/src/segment/layout.rs`
- Change: `crates/engine/src/segment/writer.rs`
- Change: `crates/engine/src/segment/reader.rs`
- Add: `crates/engine/tests/prop_branch_tree.rs`
- Add: `crates/engine/tests/prop_branch_pages.rs`
- Add: `crates/engine/tests/mem_branch_lists.rs`
- Add: `crates/engine/tests/golden_branch_segment.rs`
- Add: `crates/engine/golden/v1/segment-branches.seg`
- Add: `crates/engine/golden/v1/segment-branches.rows`
- Add: `fuzz/corpus/branch_page/`

### How

1. Build a sorted tree whose old versions stay valid after a change, because only the changed path is copied.
2. Keep, for each branch that wrote something, a small list of the segments that hold its rows.
3. Let every segment say in a few small pages which branches wrote rows in it, and between which sequence numbers.
4. Combine these into one flat list for any branch.
5. Prove that 10,000 branches cost under 1 KB of memory each.

### Why

Without a list, every read on a branch would ask every segment about the branch and about each of its ancestors. With one full list per branch, each compaction would have to rewrite thousands of them.

### Impact

A read can skip a segment that holds nothing for its branch, without touching the disk. It unblocks M07-S6, M07-S7 and M07-S9. Red tier: new pages in segment files, and a wrong list would hide rows.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S2 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design); docs/storage.md, sections "Branches" and on the segment file; docs/development-plan/00-contracts.md A2, A4, B2, B4, B7 and B21; DATABASE_SPEC.md 6.1 and 6.4; crates/engine/src/branch/{tree,node_store,list,record}.rs, crates/engine/src/segment/, crates/engine/src/levels.rs and crates/engine/tests/golden_segment.rs.

Goal: Build the persistent tree, the segment list of each writing branch, and the segment pages the lists are made from. For a segment the lists have not seen, the answer is always "it may hold rows".

Files:
  - Change crates/engine/src/branch/tree.rs, crates/engine/src/branch/node_store.rs, crates/engine/src/branch/list.rs
  - Change crates/engine/src/segment/branch_page.rs, crates/engine/src/segment/layout.rs, crates/engine/src/segment/writer.rs, crates/engine/src/segment/reader.rs
  - Add crates/engine/tests/prop_branch_tree.rs, crates/engine/tests/prop_branch_pages.rs, crates/engine/tests/mem_branch_lists.rs, crates/engine/tests/golden_branch_segment.rs
  - Add crates/engine/golden/v1/segment-branches.seg, crates/engine/golden/v1/segment-branches.rows, fuzz/corpus/branch_page/

Build:
1. tree.rs: replace the inside of Tree with a persistent B-tree; the API stays. Nodes sit in Arc and hold at most 32 keys. insert and remove go through Arc::make_mut, so they copy only the nodes on the path that another clone still holds. from_sorted fills leaves to three quarters. After a removal, join a node with fewer than 8 keys to a neighbour when both together have at most 24, so the tree never grows thin. range and iter use a stack and allocate nothing per item. memory_bytes() counts every node once.
2. node_store.rs: NodeEntry { segment, min_seq, max_seq, rows: u32, deletes: u32 } is 32 bytes; the counts stop at their maximum. Node { entries: Box<[NodeEntry]>, held: Option<Reservation> }, sorted by segment id. A node's id is the id of the branch that wrote the rows. NodeStore holds nodes: Tree<BranchId, Arc<Node>> and segments: Tree<SegmentId, SegInfo { main_rows, other_deletes }>, the segments with branch pages that it has seen. MAIN gets no node, because nearly every segment holds its rows. No level is stored, so a move to another level changes nothing here.
3. The one rule everything rests on: a segment with branch pages is in `segments` only when every branch with a row in it has its entry. Write it on the type.
4. may_hold(&SegmentReader, &Source) -> bool. A segment without branch pages: true for MAIN when its lowest seq is at or below the cap, false for all others. A segment with branch pages that is not in `segments`: true. Otherwise MAIN needs main_rows above 0 and the lowest seq at or below the cap, and any other branch a node that names the segment with min_seq at or below the cap. For a segment with fixed_seq, that seq is both lowest and highest.
5. edit(branch, remove: &[SegmentId], add: &[NodeEntry], held) replaces one node under the same id; an entry for the same segment is replaced. Children reach the node by that id, so one step serves them all. A node without entries leaves the tree. Entries of removed segments do no harm, since a segment id is never used twice. Also: cover(segment, SegInfo), uncover(segment), covers(segment), branches() (every id with a node), segments_of(branch), and own_bytes(branch, &Levels) -> u64, an estimate: the sum of segment bytes times the branch's share of its rows.
6. list.rs: flat(store, &Levels, sources) -> Vec<ListEntry>, l0 first, then by level, inside a level in source order. max_seq is the smaller of the source's cap and the entry's max_seq. A segment the store has not seen is named for every source. M15 uses it to skip what two branches share. It lists by branch, not by table, so such a caller must also compare the dropped tables of both (M07-S10).
7. branch_page.rs: encode_pages and parse_page as docs/storage.md, through frame_block and open_kind with kind 40. Check count 1 to 125, zero bytes, branch at least 1 and strictly rising, also from page to page, rows at least 1, deletes at most rows, lowest at or below highest. Anything else is Corrupt { what: "branch page" }.
8. writer.rs: count rows, deletes, lowest and highest seq per branch while rows pass; a branch comes back in every table. Each new branch grows the writer's reservation by 64 bytes. finish writes branch pages only when a branch other than MAIN wrote a row. Nothing else in the file changes.
9. layout.rs, reader.rs: the pages stand between top pages and footer. Compare the count with the file's length before allocating. branch_pages() gives the count. read_branches() -> Result<Vec<BranchRows>> reads at most 64 pages at a time and keeps nothing. With count 0 it returns one entry for MAIN made from the segment's meta. Rows must add up to the segment's rows. verify() also counts the real rows per branch and compares.

Tests to write:
- prop_branch_tree.rs (property): random inserts, removals and ranges against a BTreeMap, with up to 20 old clones kept: each clone still equals its own old model. Sizes 0, 1, 32, 33 and 100,000. After 100,000 inserts and removals the tree uses at most three times the memory of one built by from_sorted.
- prop_branch_tree.rs: one insert into 100,000 keys with a second clone alive copies at most as many nodes as the tree is deep.
- prop_branch_pages.rs (property): segments with 1 to 5,000 branches over several tables. read_branches equals a count over the input. Exactly 125 and 126 branches; a segment with only MAIN has count 0 and no branch page.
- mem_branch_lists.rs (memory): 10,000 records with 20-byte names and 10,000 nodes of 8 entries take under 1,000 bytes per branch together.
- golden_branch_segment.rs (golden): segment-branches.seg reads back as its .rows file; one changed byte in a branch page makes read_branches and verify fail.
- unit: may_hold for each case of 4, and flat with some segments not seen.

Check: `cargo xtask check engine --sim segment --fuzz branch_page,segment_file`

Do not build: keeping lists up to date after a flush or merge (M07-S7), using them in reads (M07-S5), deleting segments (M07-S6).

Done when: old versions of a tree never change, a segment without branches has no new page, and the memory test holds.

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

## M07-S3 Create and drop branches

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M07-S1

### Files

- Change: `crates/engine/src/branch/lifecycle.rs`
- Add: `crates/engine/tests/it_branch_life.rs`
- Add: `crates/engine/tests/crash_lifecycle.rs`

### How

1. Take a snapshot at the fork point first, so nothing it needs can be cleaned away meanwhile.
2. Check the name, the number of branches and the depth.
3. Write one record to the manifest, then show the new branch to everyone.
4. Drop a branch with one record too. Keep a dropped parent's record as long as a child needs it.
5. Crash it at every step and look for lost, half-made or reused branches.

### Why

Creating a branch is the promise of this product. It has to cost the same for a table of ten rows and one of a billion, and it must be either there or not there after a crash.

### Impact

Branches can be made, listed and dropped, from now or from an earlier point. It unblocks M07-S6 and M07-S9. Red tier: a lost record loses a whole branch, and dropping deletes data.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S3 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design); docs/storage.md, section "Branches"; docs/development-plan/00-contracts.md A2 to A4, B4, B5, B7 and B22; DATABASE_SPEC.md 2 (T3) and 6.4; crates/engine/src/branch/lifecycle.rs, record.rs and buffer_view.rs; crates/engine/src/state.rs (install_with), snapshot.rs and manifest/store.rs; crates/engine/tests/crash_manifest.rs as a pattern.

Goal: Create, list and drop branches. Creating costs one manifest write, whatever the size of the data and the number of branches, and copies no table data. After a crash a branch is there completely or not at all.

Files:
  - Change crates/engine/src/branch/lifecycle.rs
  - Add crates/engine/tests/it_branch_life.rs, crates/engine/tests/crash_lifecycle.rs

Build:
1. Every call here first asks settings.require(Feature::Branches); off means NotSupported("experimental.branches"). After a failed sync, create and drop return the same ReadOnly as a commit.
2. create_branch(name, from, at), in this order:
   (a) Check the name with record.rs (InvalidArgument; the message says which rule, not the name).
   (b) Take the fork point: snapshot(from) when at is None, otherwise snapshot_at(from, at), with its errors: above the visible seq InvalidArgument, below the fork point of `from` or already compacted away NotFound "snapshot". The snapshot is in the live list from this moment, so no merge can drop a version the new branch needs. Hold it until the end.
   (c) buffer_view::make_room(engine, snapshot sources). It may flush and wait, so no lock is held here.
   (d) Shared::install_with, which holds the install mutex, so one branch is made at a time. Its closure sees the current State and checks again: `from` is still live (NotFound "branch"), the name is free (AlreadyExists "branch name"; "main" always counts as taken), the number of live branches is below branch.max_branches and the depth at most branch.max_depth (InvalidArgument naming the setting). It returns one Create edit: next id, parent, fork seq, wall clock time, name. install_with writes the edit and then shows the new View.
   (e) Release the snapshot. From here the record protects the fork point.
   Before (d) refuse with DiskFull below log.min_free_bytes, like a commit, and take the record's memory: Lifecycle holds one BudgetLine::BranchMeta reservation of 400 bytes per record. It is taken at open, grown here, and shrunk after an error or for each record that a drop erases. A refusal is OverBudget.
3. An error of the closure writes nothing. DiskFull leaves everything as it was. After SyncFailed the engine stops writes as M05 does; the doc comment says that the branch may or may not exist after reopening.
4. The closure does no I/O, takes no lock and never waits: flush and merges use the same mutex.
5. drop_branch(id): MAIN is InvalidArgument, an unknown or dropped id NotFound "branch". One Drop edit through install_with, checked in its closure. It works on a full disk, because dropping is how space comes back. The name is free at once. A dropped branch with children keeps its record, so children go on reading its rows. Snapshots that are open on it keep working until they are closed. A commit that runs at the same moment either lands before the drop or gets NotFound; both are correct, and the doc comment says so. Drop deletes no file: clean-up does (M07-S6).
6. branches(): the live ones with MAIN first, then by id. own_bytes is the estimate of NodeStore::own_bytes. branch_id(name) looks one name up, "main" included. Both read the current View and take no other lock.
7. Metrics: branch_create_micros (histogram), branch_live_count (gauge).

Tests to write:
- it_branch_life.rs (integration): create from MAIN, from a branch, from a past seq and from the seq of an open snapshot. `at` before the fork point of `from` is NotFound. A second create with the same name fails, and works after a drop. Dropping a parent keeps the child and its chain of sources; dropping the child then erases both records. Limits of number and depth. Everything is the same after close and open. With the switch off every call and the next open are NotSupported naming it.
- it_branch_life.rs: with 10 and with 5,000 branches and 1 and 2,000 segments (made as manifest edits), the simulator's trace of one create shows one write of 4,096 bytes and one sync on the manifest, and nothing else, apart from the rare rewrite of the manifest.
- it_branch_life.rs: two tasks create the same name; exactly one wins. One task drops `from` while another creates from it: either NotFound, or a child whose record names it.
- it_branch_life.rs: with low disk space create is DiskFull and drop works. With a sync error both fail from then on, and no new branch is shown.
- crash_lifecycle.rs, suite "lifecycle": 1 to 4 tasks create and drop at random with names from a small set, over up to 5 crashes in a row, with every crash fault on. After each reopen every acknowledged create is there unless its drop was asked for, no acknowledged drop has come back, parents and fork points are unchanged, and no id was ever used for two branches.

Check: `cargo xtask check engine --sim lifecycle`

Do not build: reads or commits on a branch (M07-S5), keeping old versions in merges (M07-S4), clean-up (M07-S6), fast-forward (M07-S9), SQL functions (M12-S8).

Done when: 200 crash seeds pass, and one create does the same disk work with 10 and with 5,000 branches.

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

## M07-S4 Fork points keep versions

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M07-S1

### Files

- Change: `crates/engine/src/compaction/fork_retention.rs`
- Change: `crates/engine/src/compaction/merge.rs`
- Add: `crates/engine/tests/prop_fork_retention.rs`
- Add: `crates/engine/tests/it_fork_merge.rs`

### How

1. When a merge starts, note every point in time at which somebody can look at a branch: the newest one, open snapshots, and the fork points of its children.
2. Keep exactly the versions that one of these points shows.
3. Never drop a delete that hides a parent's row.
4. Drop everything of a branch that nobody can reach.
5. Compare each answer before and after with a simple model.

### Why

Compaction throws old versions away. A branch made last week still looks at last week's rows, so throwing away the wrong version would change its data without a word.

### Impact

Merges are safe with any number of branches, and they still remove what nobody can see. It unblocks M07-S6 and M07-S7. Red tier: this code decides which data is deleted for good.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S4 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design) and record.rs; docs/development-plan/00-contracts.md A4, B5, B6, B7 and C6; DATABASE_SPEC.md 6.4; crates/engine/src/compaction/ (merge.rs, retention.rs with KeepVisible, fork_retention.rs, task.rs); crates/engine/src/state.rs (begin_merge, MergeSeqs, kept_from, the live list); crates/engine/tests/prop_merge.rs.

Goal: Decide which row versions a merge may drop when branches exist. Every live branch and every open snapshot must give the same answers after the merge as before, and nothing else is kept.

Files:
  - Change crates/engine/src/compaction/fork_retention.rs, crates/engine/src/compaction/merge.rs
  - Add crates/engine/tests/prop_fork_retention.rs, crates/engine/tests/it_fork_merge.rs

Build:
1. ForkRetention::new(&View, &MergeSeqs), returned by factory(). begin_merge calls it under the view mutex, so only copy what you need: the BranchTable of View.state (a cheap clone), floor, and the Source lists of the live snapshots (views). In the same step kept_from rises to floor. So nobody can later pick a point in time whose versions this merge drops: snapshot_at and create_branch refuse any seq below floor that is not already a fork point or a live cap. Write this argument on the type.
2. The caps of a branch b are the fork_seq of every child record of b, which BranchTable::children lists, and b's caps in the live snapshots' lists (collect these once into a sorted map). Records exist only for branches that are live or have a live descendant, and a child's fork point is never below its parent's. That is why direct children are enough: a grandchild sees b at the child's fork point.
3. keep(table, branch, versions, keep). Versions come newest first. A key with many versions comes in several calls, each starting with the last version of the call before, whose flag is ignored. Let n be the next newer version in the call; the first one has none. Keep v when one of these holds:
   (a) a cap c has v <= c < n, or v <= c for the first version;
   (b) b is live (MAIN always is) and v is the first version or n > floor, as in KeepVisible: this serves snapshot_at from floor on.
   Find c by bisection in the sorted caps, once per version. Do not loop over the caps: MAIN can have 10,000 children, and most keys have one version. Example with b live, floor 95: versions 90, 60, 30 and a cap at 70: keep 90 and 60, drop 30.
4. A branch with neither a record nor a live cap was dropped and erased: keep nothing, deletes included. A dropped branch with a record keeps only what (a) says.
5. Work out the caps when the branch changes and remember the last list, behind a Mutex, because the trait takes &self and one merge calls it from one thread. The list has 8 bytes per child; a BudgetLine::BranchMeta reservation follows its size. If it is refused, keep every version of that branch and count retention_kept_all_total: too much kept is safe, too little is not. The next merge does better.
6. may_drop_delete(branch): true for MAIN only. A delete on another branch hides a row that its parent wrote, which sits under another row key, so the merge cannot see that it is still needed. It goes away with its branch.
7. merge.rs drops a kept delete today when job.bottom is true and no older kept version of its key follows. M07-S1 added the question may_drop_delete. Check both conditions with tests for this case: MAIN deleted a row that a child still sees through an older version. Dropping the delete would bring the row back on MAIN.
8. With only MAIN and no branch record the result must be the same as KeepVisible, version by version, for any floor.
9. Counter: compaction_versions_kept_for_forks_total, versions that only (a) kept.

Tests to write:
- prop_fork_retention.rs (property): random trees of up to 30 branches with drops, random versions of 5 keys with puts and deletes, random live snapshots and floors, and a merge over a random run of neighbouring versions, in calls cut at random places. The model keeps for each view a full copy of its data, made when it was forked. Before and after the merge every live branch at the newest seq and at every seq from floor on, every snapshot and every child gives the model's answer.
- prop_fork_retention.rs: nothing too much is kept: with floor at the visible seq, for each kept version there is a view whose answer changes when it is removed.
- prop_fork_retention.rs: ForkRetention and KeepVisible agree when only MAIN exists.
- it_fork_merge.rs (integration): real segments and MergeJob, with bottom true. A child's delete still hides the parent's row. MAIN deletes a row at 100 and a child forked at 70 still sees it, while MAIN does not. An erased branch leaves no row behind. A fork at the exact seq of a version sees that version.
- it_fork_merge.rs: snapshot_at with an older seq, just before and at every step of a running MergeJob on the simulator, is either refused with NotFound or reads the right rows, also after the job is installed.
- unit: 0 versions, 1 version with 10,000 caps, 10,000 versions with 1 cap.

Check: `cargo xtask check engine --sim compaction`

Hot path: `cargo xtask bench merge_rows`, before and after, with only MAIN.

Do not build: removing whole segments or choosing what to compact (M07-S6), list changes (M07-S7).

Done when: the model agrees over all seeds in both directions, too little and too much, and a merge with only MAIN drops what it dropped before.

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

## M07-S5 Reads and commits on a branch, with unflushed parent rows

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 2
- **Runs after:** M07-S1

### Files

- Change: `crates/engine/src/branch/buffer_view.rs`
- Change: `crates/engine/src/branch/relabel.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/read.rs`
- Change: `crates/engine/src/iter/source.rs`
- Change: `crates/engine/src/iter/visible.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Add: `crates/engine/tests/prop_relabel.rs`
- Add: `crates/engine/tests/it_branch_reads.rs`
- Add: `crates/engine/tests/model_branch_reads.rs`

### How

1. Remember for each write buffer which branches have rows in it, so a read skips the ones that have none.
2. Read a key by asking the branch first, then its parent, and so on. The first one that knows the key decides.
3. Scan, in both orders, by making the rows of all ancestors look like rows of one branch, so the existing merge works as it is.
4. When a new branch would see too many ancestors in the buffer, flush the buffer first.
5. Let commits and recovery work on any live branch.

### Why

A branch made a moment ago must see its parent's rows that are not in a segment yet. Missing them would show the user a database that never existed.

### Impact

A branch behaves like a full database of its own. It unblocks M07-S6, M07-S7 and M07-S9. Red tier: isolation between branches and recovery.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S5 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design), record.rs, node_store.rs, buffer_view.rs and relabel.rs; docs/development-plan/00-contracts.md A2 to A4, B2, B5, B6 and B7; DATABASE_SPEC.md 6.3 and 6.4; crates/engine/src/{snapshot,read,levels,state,rowkey,bulk,recover}.rs, iter/, commit/ and buffer/table.rs.

Goal: Make reads, scans, commits and recovery work on every live branch, with rows its ancestors have not flushed. MAIN alone keeps its speed.

Files:
  - Change crates/engine/src/branch/buffer_view.rs, crates/engine/src/branch/relabel.rs, crates/engine/src/snapshot.rs, crates/engine/src/read.rs, crates/engine/src/iter/source.rs, crates/engine/src/iter/visible.rs, crates/engine/src/bulk.rs, crates/engine/src/recover.rs
  - Change crates/engine/src/commit/path.rs, crates/engine/src/commit/conflict.rs
  - Add crates/engine/tests/prop_relabel.rs, crates/engine/tests/it_branch_reads.rs, crates/engine/tests/model_branch_reads.rs

Build:
1. Presence, one per WriteTable: a mutex over a map from branch to the seq of its first row. note(branch, seq) does nothing for MAIN; a new branch grows a BudgetLine::WriteBuffer reservation by 64 bytes. path.rs calls it between admission and log append; OverBudget drops the admission and waits as for a full table. first_seq(MAIN) is the table's lowest seq, or None when it is empty.
2. buffer_probes(view, sources): the pairs (source, table) where first_seq is at or below the cap, by source, then active before frozen. A snapshot works it out once; later rows are above its seq. MAIN alone skips the Presence.
3. make_room(engine, sources), called before a create: count the sources with a pair in (2). More than branch.max_buffer_ancestors: call flush_now(). Such rows never grow in number, so once is enough. Hold no lock.
4. read.rs: PointReader takes sources instead of branch and seq. Memory: ask the pairs in order; the first hit is at source h with seq q. Something newer can then only be in runs and levels of the sources before h, and for h itself in l0 runs above q (a bulk commit can be newer than a frozen table). Without a hit everything stays. Candidates: by source, then l0 newest first, then levels 1 to 7. Levels::find with the source's own row key gives at most one segment each. Leave out segments whose lowest seq is above the cap or highest below min_seq, and those where View.lists.may_hold says no (unless branch.use_lists is off). Round 1 asks for the pages of all candidates in one PageIo::round, at most 128 pages; further sources are read only if the first group finds nothing. Round 2: the first candidate with a version at or below its cap decides; a delete means "no row", and so does one below min_seq (0 until M07-S10). get_many does the same. newest_seqs uses sources(branch, the highest possible seq) and skips sources with a cap at or below `above`.
5. relabel.rs, Relabel { own, shown, min_seq, cap }. TableSource and LevelSource take one. They seek and cut ranges with the branch `own`; the RowKeys they hand out, and the separators the fast path compares, carry `shown` in bytes 4 to 8. Rows above the cap or below min_seq are cut out of the block. A nearer source has only newer visible rows, so the merged streams give a key's versions newest first, and MergeCursor and the visible rule stay as they are.
6. visible.rs: VisibleScan::open builds today's table, run and level sources once per Source, with segments left out as in 4. `shown` is the snapshot's branch. The fast path wants the header's seqs inside min_seq and cap. Backward: each source picks its newest row between min_seq and cap; the highest seq still wins, because nearer sources have newer rows. When the Query line refuses the open blocks, OverBudget.
7. path.rs: under the commit lock the branch must be live in the current View, or NotFound "branch". conflict.rs: a request snapshot below the branch's fork_seq is Conflict "snapshot too old", and the look into the live list asks for this branch. Under the lock only versions above c count, and those are the branch's own. If M08 is merged already, its CommitCtx::newest_since and visible_rows must cover all sources too.
8. bulk.rs: allow any live branch, checked again under the commit lock. Its conflict walk needs only this branch's rows: those of its ancestors are older.
9. recover.rs: a record of MAIN or of a recorded branch is replayed. A branch id of 0, or at or above the next branch id, is Corrupt { what: "log record" }. Any other id is an erased branch: count its seq, skip its rows; segments of its type 4 records are added, and clean-up removes them. A fork_seq above the recovered last seq means lost commits: Corrupt { what: "log file" }, except in the read-only mode for damaged logs.

Tests to write:
- In all: make branches with manifest edits before Engine::open (M07-S3 is built at the same time) and set compaction.paused (fork points are safe only after M07-S4).
- prop_relabel.rs (property): several branches in tables, runs and levels; with random min_seq and caps the merged streams equal a sorted list in both orders; seeks to existing and missing keys; fast path on and off.
- model_branch_reads.rs (model): 12 branches, up to 6 deep. Random commits and bulk commits, flushes, reopen, snapshots. get, get_many and bounded scans in both orders equal a model with a full copy per branch. The same with use_lists off.
- it_branch_reads.rs: a child sees the parent's unflushed rows up to the fork point, none after; its delete hides the parent's row in the buffer and in segments; its flushed row wins over the parent's buffered one; with stale snapshots, one key changed on two branches is no conflict, on one branch it is.
- it_branch_reads.rs: in a chain of 20 branches with a row each, with make_room before each step, buffer_probes never names more than 8 ancestors. Replay skips an erased branch and refuses an unknown id.

Check: `cargo xtask check engine --sim recovery`

Hot path: `cargo xtask bench engine_get` and `cargo xtask bench scan_rows` on MAIN, before and after.

Do not build: create and drop (M07-S3), list upkeep (M07-S7), fast-forward (M07-S9).

Done when: the model agrees with lists on and off, and MAIN alone needs the same read_rounds and is no slower beyond noise.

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

## M07-S6 Reachability and clean-up

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M07-S2, M07-S3, M07-S4, M07-S5

### Files

- Change: `crates/engine/src/branch/reach.rs`
- Change: `crates/engine/src/branch/gc.rs`
- Change: `crates/engine/src/compaction/picker.rs`
- Change: `crates/engine/src/compaction/task.rs`
- Add: `crates/engine/tests/crash_gc.rs`
- Add: `crates/engine/tests/it_clean_up.rs`

### How

1. Find out which branches anybody can still reach: live ones, their ancestors, and those with an open snapshot.
2. Remove a segment at once when all its rows belong to unreachable branches.
3. Ask compaction to rewrite a segment when a large part of it is dead.
4. Take a segment out of the manifest first. Delete the file only when no reader holds it any more.
5. If anything is unclear, keep the file.

### Why

Agents make and drop branches all day. Without clean-up the disk fills with rows nobody can see, and with careless clean-up a branch loses its data.

### Impact

Dropped branches give their space back in the background. It unblocks M07-S8. Red tier: it deletes files.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S6 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design), record.rs, node_store.rs, reach.rs and gc.rs; docs/storage.md, sections "Branches" and crash points; docs/development-plan/00-contracts.md A2 to A4, B4, B6, B7, B13 and C6; DATABASE_SPEC.md 6.4; crates/engine/src/state.rs (install, the live list), segment/reader.rs (read_branches, users), compaction/picker.rs, compaction/task.rs and compaction/limiter.rs; crates/engine/tests/prop_picker.rs.

Goal: Give back the space of dropped branches. A segment goes only when no branch, snapshot or backup can reach a row in it, and its file only when no reader holds it. On doubt keep it.

Files:
  - Change crates/engine/src/branch/reach.rs, crates/engine/src/branch/gc.rs, crates/engine/src/compaction/picker.rs, crates/engine/src/compaction/task.rs
  - Add crates/engine/tests/crash_gc.rs, crates/engine/tests/it_clean_up.rs

Build:
1. reach.rs: Reach::capture(view, live list) under the view mutex. A branch is reachable when it is MAIN, when it has a record (live, or dropped with a live descendant), or when it is a source of a live snapshot. Write this argument beside it: unreachable is final. Ids are never used twice, a child can only be made from a live branch, and nobody can open a snapshot on an erased one. So no lock is needed between deciding and acting.
2. fate(rows: &[BranchRows], limit) -> Fate. Remove: every branch in the segment is unreachable. Rewrite(percent): dead rows are at least branch.rewrite_dead_percent of all rows. Otherwise Keep. When read_branches fails, it is Keep, with a warning that names the file and a counter.
3. One pass, clean_up() -> Result<CleanReport { looked_at, removed, removed_bytes, to_rewrite, kept_on_doubt }>: candidates are the segments that the nodes of unreachable branches name (NodeStore::branches and segments_of), plus every segment with branch pages that the lists have not seen. Leave out segments of view.pending: the manifest does not name them yet. Read the branch pages of one segment at a time, with tokens from the Limiter.
4. task.rs, Compactor::remove_dead(ids): under the state mutex mark those that are not busy as busy and skip the others; one Shared::install with a RemoveSegment edit for up to 64 of them; put their readers on the obsolete list; release busy. M06's clean-up step then deletes a file only when users() is 1, so no View, snapshot, scan or backup holds a handle to it. A crash in between is harmless: recovery removes files in seg/ that the manifest does not name. This path writes no segment and must work on a full disk.
5. A backup (M14) keeps files alive by holding clones of their SegmentReader handles, which users() counts. Write this on clean_up and test it.
6. picker.rs, the dead rule: PickInput gets dead, a map from segment to percent, which clean_up fills through the Compactor. When no score reaches 1, take the segment of levels 1 to 7 with the highest percent, alone, and write it back to its own level; dropping rows keeps a level sorted and without overlaps. L0 is left out, it is merged soon anyway. ForkRetention drops every dead row, so the output is never chosen again.
7. picker.rs and task.rs, M06's rule for a last-level segment with many deletes. Branches force some deletes to stay. Make the rule exact: oldest_live becomes the lowest of the live snapshots' seqs and the fork points of MAIN's children, and only MAIN's deletes count, meta.deletes less SegInfo.other_deletes. Then the delete always goes, and no segment is rewritten for nothing. A segment with branch pages that the lists have not seen is not chosen.
8. GcTask, an env Task that M07-S8 starts: a pass is due after open, when BranchTable::erased() has risen, and after the last snapshot on an erased branch closed. At least branch.clean_up_millis lies between two passes. One segment per step. No work means Idle. An error is logged and tried again, except one from Shared::install, which stops the task as it stops compaction.
9. Metrics: gc_segments_removed_total, gc_removed_bytes, gc_kept_on_doubt_total.

Tests to write:
- it_clean_up.rs (integration): load a branch until it fills whole segments, drop it, call clean_up: those segments are gone from the manifest and then from seg/, and no row was rewritten. The same with an open snapshot on the dropped branch: nothing goes, the snapshot still reads every row, and after it closes the files go. The same with a live child. With a cloned SegmentReader the files stay until it is dropped.
- it_clean_up.rs: a segment shared by MAIN and dropped branches is rewritten once above the limit, never below it. MAIN's rows stay the same.
- it_clean_up.rs: picking ends: MAIN deleted half its rows, 50 children still see them, one child deleted 1,000 rows of its own. After the merges go quiet no job starts for 10 simulated minutes. After all children are dropped the deletes go.
- it_clean_up.rs: a damaged branch page: the segment is kept and counted. A full disk: remove_dead still works. The input of a running merge is not touched.
- crash_gc.rs, suite "gc": tasks create, commit on, snapshot and drop branches while flushes, merges and clean-up passes run; crash after a random number of disk calls, up to 4 times in a row. After each reopen every live branch equals the model at the recovered seq, every segment the manifest names exists and passes verify, and seg/ holds nothing else. In every tenth seed the crash comes between the manifest edit and the delete.
- crash_gc.rs: after all branches are dropped, a clean-up and the merges it asked for, no segment outside L0 holds a share of dead rows above the limit.

Check: `cargo xtask check engine --sim gc`

Do not build: keeping lists up to date (M07-S7), starting the task (M07-S8), backups (M14).

Done when: 200 crash seeds pass without one missing or left-over file, picking always ends, and every test that adds doubt keeps the file.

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

## M07-S7 Compaction across branches

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M07-S2, M07-S3, M07-S4, M07-S5

### Files

- Change: `crates/engine/src/branch/swap.rs`
- Add: `crates/engine/tests/prop_branch_swap.rs`
- Add: `crates/engine/tests/it_branch_lists.rs`

### How

1. Whenever segments are swapped, read which branches have rows in the old and the new files.
2. Change the list of each of those branches once, and no other list.
3. If something fails, mark the new segment as "not seen". Reads then ask it, which is slower and still right.
4. Build all lists from the segment files when the database opens.
5. Check the lists against the files after every step of a long random run.

### Why

A merge replaces files under thousands of branches at once. If every branch had to be told separately, compaction would slow down with each new branch.

### Impact

Lists stay current through every change of files, so reads on a branch ask only the segments that matter. It unblocks M07-S8. Red tier: a list that lacks a segment hides rows.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S7 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design), swap.rs, node_store.rs, tree.rs and record.rs; docs/storage.md, section "Branches"; docs/development-plan/00-contracts.md A3, A4, B2, B6 and B7; DATABASE_SPEC.md 6.1 and 6.4; crates/engine/src/state.rs (Shared::install_with, View, pending), levels.rs, bulk.rs, recover.rs, compaction/merge.rs and segment/reader.rs; crates/env/src/lib.rs (read_across).

Goal: Keep each writing branch's list of segments right through flushes, merges, bulk commits, clean-up and restarts. A merge edits the list of each branch that has rows in its files once, and no other list, however many branches share them.

Files:
  - Change crates/engine/src/branch/swap.rs
  - Add crates/engine/tests/prop_branch_swap.rs, crates/engine/tests/it_branch_lists.rs

Build:
1. The safety rule of node_store.rs: a segment counts as seen only when every branch with a row in it has its entry. A segment not seen is asked by every read. So every doubt below ends in "not seen", and a mistake can cost a read but never hide a row. Order inside change: first the entries, then cover().
2. change(view: &View, edits: &[Edit], opened: &[SegmentReader], budget) -> NodeStore. install_with calls it under the install mutex, before it applies the edits, and throws the result away if apply fails. It has no error to return: M06 treats an error of install as the loss of the manifest, and lists are not worth that. When no added or removed segment has branch pages, return the store as it is, at the cost of one comparison per segment.
3. A segment that is in RemoveSegment and AddSegment with only another level changes nothing. For the rest call read_branches on each added and removed segment and walk the results side by side in branch order. The handles come from `opened`, or from the View for removed segments and for those of a bulk commit. Each branch gets one NodeStore::edit with all its removals and additions together. Then cover the added segments and uncover the removed ones.
4. Memory. The old and new pages in work hold a BudgetLine::BranchMeta reservation. Each new Node takes one of 64 bytes plus 32 per entry and keeps it in Node.held, so a node that an old snapshot still holds stays counted until the last View lets go. If any of these is refused, or a page of an added segment cannot be read, leave the added segments not seen, and count branch_lists_missed_total. If the pages of a removed segment cannot be read, walk all nodes once and take its id out.
5. Bulk commits: M06 puts their segments into the View through Shared::change, as pending, before any install. They are not seen until the flush that names them in the manifest runs through install. That is right without extra code. Test it.
6. at_open(levels, budget) -> NodeStore: read the branch pages of all segments that have any, up to 64 files per round with read_across, collect (branch, entry) pairs under a reservation, sort, build the nodes with from_sorted, then cover. When the budget refuses, cover what fits and leave the rest not seen. A damaged page is an error of open that names the file, like any damaged segment. A database without branch pages reads nothing here.
7. cover_missing(shared) -> Result<bool>: take one segment with branch pages that is not seen and not pending, read its pages without a lock, then through Shared::set_lists add its entries and cover it, if the View still has it. true means that more are waiting. M07-S8 calls it from GcTask, so a short lack of memory heals by itself.
8. verify(view) -> Result<()>: for each segment that counts as seen, read its pages again and compare: every branch in it has an entry with equal seqs and counts, and no node names it for a branch without rows. A difference is Corrupt { what: "branch list" } with the segment's file. M16's checker calls it.
9. Metrics: branch_nodes_touched_total, branch_list_entries_count and branch_lists_missing_count (gauges), branch_lists_missed_total.

Tests to write:
- prop_branch_swap.rs (property): random segments over 200 branches; random flushes, merges, moves, bulk runs and removals, with refused reservations and read errors at random. After each step verify is Ok, and may_hold is true for every branch, segment and seq that really has a row. Without faults the store equals one from at_open.
- it_branch_lists.rs (integration): an engine with small tables runs random creates, commits, drops, flushes, merges, bulk commits, clean-up and reopen. After each install verify is Ok, and nothing is missing once the pending bulk is flushed.
- it_branch_lists.rs: sharing. MAIN has 40 segments. Merge the same two MAIN segments with 10 and with 5,000 children that wrote nothing: branch_nodes_touched_total rises by the same number both times. With 5,000 children that wrote one row each, a merge touches at most one list per branch that has a row in its files.
- it_branch_lists.rs: reads on snapshots taken before, during and after a merge give the same rows, while the merge is stepped on the simulator.
- it_branch_lists.rs: a get on a child, for a key of MAIN, reads no page of a segment in which only other branches wrote. Count pages with lists on and with branch.use_lists off; the rows are equal, the pages are fewer.
- it_branch_lists.rs: with the BranchMeta line full, flush and merge still work and reads are right; once memory is back, cover_missing finishes the lists.
- unit: 0 segments; a branch whose last segment goes; a move.

Check: `cargo xtask check engine --sim compaction`

Do not build: which versions a merge keeps (M07-S4), what to remove (M07-S6), new pages on disk.

Done when: verify never finds a difference over all seeds, no fault hides a row, and the number of lists a merge touches does not depend on how many branches share its files.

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

## M07-S9 Fast-forward

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 3
- **Runs after:** M07-S2, M07-S3, M07-S4, M07-S5

### Files

- Change: `crates/engine/src/branch/fast_forward.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/recover.rs`
- Add: `crates/engine/tests/it_fast_forward.rs`
- Add: `crates/engine/tests/crash_fast_forward.rs`

### How

1. Check that the target has not changed since the source left it.
2. Collect what the source changed: the newest version of each key it touched, deletes too.
3. Write these changes to the target as one commit, all or nothing.
4. Check again, under the commit lock, that the target did not move in the meantime.

### Why

This is how good work on a branch becomes the real data. If it overwrote a change made on the target meanwhile, somebody's work would vanish without a word.

### Impact

A branch can be kept in one step, in time that depends on what it changed and not on the size of the database. It unblocks M07-S8. Red tier: durability and lost updates.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S9 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design), record.rs, relabel.rs, fast_forward.rs and lifecycle.rs; docs/development-plan/00-contracts.md A2 to A4, B4, B5, B7, B9 and C6; DATABASE_SPEC.md 5 (Agents) and 6.4; crates/engine/src/{snapshot,bulk,recover,row,state,levels}.rs, iter/ and commit/; compaction/merge.rs (how it handles schema versions).

Goal: fast_forward(target, source) makes the target equal to the source in one durable commit, or changes nothing. A commit on the target after the source left it is a Conflict.

Files:
  - Change crates/engine/src/branch/fast_forward.rs, crates/engine/src/commit/path.rs, crates/engine/src/bulk.rs, crates/engine/src/recover.rs
  - Add crates/engine/tests/it_fast_forward.rs, crates/engine/tests/crash_fast_forward.rs

Build:
1. Design, for the doc comment: the source's changes are written to the target as one ordinary commit with a new seq. A pointer to the source would be instant, but after a thousand branches kept that way every read on MAIN would ask a thousand sources. The cost is the size of the change, once.
2. Checks: the switch (NotSupported "experimental.branches"); both live (NotFound "branch"); target and source differ (InvalidArgument). Take a snapshot of the source; it pins the rows until the end. The target must be one of the source's ancestors, at any distance, or InvalidArgument "the source does not come from the target". fork = the target's cap; find it by walking the records, because sources() leaves out a branch that shows no rows.
3. Did the target move? (a) In files, first: for each segment in the levels of the snapshot's View whose highest seq is above fork, read_branches(); a highest seq of the target above fork is Conflict "target moved". (b) In this process: heads, a map from branch to the seq of its newest commit with rows since open, kept under the commit lock. commit, the bulk commit and the replay in recover.rs set it. Check it now, and again under the lock of the final commit. A row in no segment at (a) was committed or replayed in this process, so nothing is missed.
4. The changes: the sources in front of the target are the source branch and any branches between. For each registered table, the engine's own included (the SQL catalog travels this way, B9), open the table, run and level sources of iter/source.rs over these branches only, each with a Relabel that shows the target's id, and Columns::All. Merge them with MergeCursor and take the first version of each key, deletes included. Skip segments by may_hold. A source without changes returns the visible seq and writes nothing, after the check of 3.
5. Lose no column. A merge may have put rows of several schema versions into one block, so for each row take the newest registered version under which nothing is lost: every column that version lacks holds its missing value here, or null if it has none. The version the row was first written under always fits. For this, path.rs gets commit_guarded(req, guard: HeadGuard { branch, max_head }, versions: &[u32]), one version per operation, inside the crate only; bulk.rs gets write_as(version, op) and commit_guarded(req, guard). All commit stages run as for any commit.
6. Small changes, up to half of buffer.max_commit_bytes of encoded rows: one commit through commit_guarded. Beyond that, hand what was collected to a BulkWriter on the target and stream the rest. An error abandons it without a trace.
7. Commits that reach the source meanwhile are not included. Its record does not change. After success the target has moved, so a second fast-forward from the same source is a Conflict: the doc comment says to drop the source or branch again from the target.
8. A row added to the target, deleted again and compacted away does not count as moved after a restart; the target then holds what it held at the fork. The engine's own housekeeping commits do count: a needless Conflict is safe.
9. Hold no lock while reading or writing the changes. If the target is dropped meanwhile: NotFound.
10. Metrics: branch_forward_rows_total, branch_forward_micros (histogram).

Tests to write:
- it_fast_forward.rs (integration): inserts, updates and deletes over three tables; afterwards every key and a full scan of target and source are equal. A grandchild whose middle branch also has changes. A source without changes. A source that deleted a row it had added itself.
- it_fast_forward.rs: a commit on the target before, during (at every step on the simulator) and after: either a Conflict without any change, or the commit comes later and wins. The same after a flush, a merge and a reopen.
- it_fast_forward.rs: rows under three schema versions, one of which lacks a column the older one has: each value is still there on the target.
- it_fast_forward.rs: an old snapshot of the target and a child forked before do not see the change; a child forked after does.
- it_fast_forward.rs: a change ten times buffer.max_commit_bytes is visible as a whole; DiskFull in the middle leaves the target and tmp/ as they were.
- crash_fast_forward.rs, suite "fast_forward": small and large changes, commits on other branches at the same time, crash after a random number of disk calls. After reopening the target has all of the change or none, and all of it when the call had returned Ok. The source is unchanged.
- unit: heads after replay; the guard at exactly the fork seq passes, one above fails.

Check: `cargo xtask check engine --sim fast_forward`

Hot path: `cargo xtask bench engine_commit`, before and after (heads touches every commit).

Do not build: merging two branches that both changed (M15), SQL functions (M12-S8), changing the source's fork point.

Done when: no seed shows half a change or a lost commit on the target, and an unchanged row is never copied (branch_forward_rows_total equals the number of keys changed).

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

## M07-S10 Dropping a whole table

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M07-S6, M07-S7, M07-S9

### Files

- Change: `crates/engine/src/branch/drops.rs`
- Change: `crates/engine/src/branch/node_store.rs`
- Change: `crates/engine/src/branch/fast_forward.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Add: `crates/engine/tests/prop_drops.rs`
- Add: `crates/engine/tests/it_drop_table.rs`
- Add: `crates/engine/tests/crash_drop_table.rs`

### How

1. Write one small record to the manifest: rows of this table on this branch up to this sequence number are gone for everybody who looks later.
2. Let every read and scan ask these records first, before it opens a file.
3. Hold new snapshots back for the moment of the switch, so that nobody ever sees half of it.
4. Treat a later write that rests on the dropped rows as a conflict.
5. Teach fast-forward what a dropped table means on either side.

### Why

Deleting a table row by row writes as much as filling it did. Each of these commits would also count as a move of the branch and block a later fast-forward from its children.

### Impact

A table of any size goes in one small write, on MAIN also with `experimental.branches` off. It unblocks M07-S11 and M07-S8, and later `DROP TABLE`, `TRUNCATE`, dropped indexes and table rewrites (M10-S6, M11-S7, M13-S4). Red tier: it hides stored rows and changes when a commit becomes visible.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S10 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/mod.rs (its doc comment is the design), drops.rs, record.rs, node_store.rs and fast_forward.rs; docs/storage.md, section "Branches"; docs/development-plan/00-contracts.md A2 to A4, B2, B4, B5, B7 and C6; crates/engine/src/{state,snapshot,read,bulk,recover}.rs, commit/path.rs and commit/conflict.rs.

Goal: Engine::drop_table_rows(branch, table) takes all rows of a table off one branch with one manifest write. Snapshots and children from before still see them. A crash leaves the whole drop or none of it.

Files:
  - Change crates/engine/src/branch/drops.rs, crates/engine/src/branch/node_store.rs, crates/engine/src/branch/fast_forward.rs, crates/engine/src/state.rs, crates/engine/src/snapshot.rs, crates/engine/src/bulk.rs, crates/engine/src/recover.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/conflict.rs
  - Add crates/engine/tests/prop_drops.rs, crates/engine/tests/it_drop_table.rs, crates/engine/tests/crash_drop_table.rs

Build:
1. The rule, as doc comment of drops.rs. A record (table, branch, D) means: a view of the branch above D shows no row of the table with a seq at or below D, neither its own nor an ancestor's. Views at or below D, and children forked there, see them as before. A row written after D counts, also under the same table id.
2. narrow(drops, sources, table) -> Cow<[Source]>: at the first source with a record D below its max_seq take the highest such D, set min_seq = D + 1 and cut off the sources behind it. Without records it costs one lookup. Snapshot::get, get_many, scan and visible_rows (if M08 is merged) call it before they look at any table or segment; so must every later reader, says its doc comment. NodeStore::may_hold is false for a segment whose highest seq (SegmentMeta::seqs(), never a bulk segment's stored 0) is below min_seq, so it is never opened.
3. drop_table_rows refuses a table id below 1,000, the engine's own (InvalidArgument), an unregistered table (NotFound "table"), a branch not live (NotFound "branch") and a failed sync (ReadOnly). It works on a low disk and needs no switch: MAIN has it with experimental.branches off. Each record holds 64 bytes of BudgetLine::BranchMeta, taken here and at open; a refusal is OverBudget and changes nothing.
4. Then Shared::install_with: its closure checks the branch again, takes D from the new Shared::hold_visible() and returns edit 51, or nothing when that record exists. hold_visible takes the visible seq under the view mutex and keeps new snapshots at it until the new View is in place or the edit has failed. So no snapshot above D ever saw the rows, and two snapshots with one seq agree. Commits, async and bulk ones too, now return only when their seq is visible, so a caller still reads its own write.
5. Last, unless a commit came after D anyway, write an empty commit as the idle mark does and wait for it, so that every snapshot opened after Ok is above D. It has no rows: `heads` stays, and the branch has not moved. If it fails return the error; the drop holds all the same (doc comment). A commit that runs meanwhile lands before D and is gone, or after D and stays.
6. conflict.rs, for commits, the walk of bulk.rs and M08's newest_since: a record counts as a delete of every key of its table at D + 1. So a write to the table with a snapshot at or below D is Conflict "row changed", and RowExists on a dropped row fails.
7. fast_forward.rs. Narrow the source's list per table.
   - A drop on the source side: the list no longer reaches the target, whose rows must go too. Merge the target's own view in as last source, and write a delete for each key only the target has. The commit stays all or nothing; the price, one delete per row, goes into the doc comment.
   - A drop on the target at or above the fork is no move. The table stays dropped, and inherited rows are not copied. But if the source side wrote to it after the fork, its writes build on rows that are gone: Conflict "target moved", checked before anything is written and under the final commit's lock.
8. recover.rs: a D above the recovered last seq is Corrupt { what: "log file" }. Replayed rows at or below D stay hidden.
9. A record holds ids only, so it needs no key, also for a destroyed domain. Backups carry it in State. The audit trail does not list dropped rows.
10. Metrics: table_drops_count (gauge), table_drop_micros (histogram).

Tests to write:
- prop_drops.rs (property): random puts, deletes, drops, forks, snapshots, flushes and merges on 12 branches and 4 tables. The model has a full copy per branch and empties one table at a drop. get, get_many and scans in both orders agree at every branch, snapshot and seq, lists on and off.
- it_drop_table.rs (integration): after Ok a new snapshot finds nothing and opens no segment that holds only older rows; rows put later show; a second drop; a drop on a child hides the parent's rows there and in its later children only; a stale commit; a bulk-loaded table; a bulk commit that lands during the drop; all of it on MAIN with experimental.branches off and with low disk space.
- it_drop_table.rs: fast-forward in each case of 7. While a drop is stepped on the simulator beside commits and new snapshots, two snapshots with one seq agree, and callers read their own commits.
- crash_drop_table.rs, suite "drop_table": the same work with bulk commits, crashes at any disk call, 4 generations, also inside recovery. After reopening and one more commit an acknowledged drop holds, an unfinished one holds whole or not at all, and no row above D is missing.
- unit: narrow with D below, at and above a cap, and with two records.

Check: `cargo xtask check engine --sim drop_table`

Hot path: `cargo xtask bench engine_get` and `cargo xtask bench engine_commit`, before and after, without a dropped table.

Do not build: giving the space back (M07-S11), use in SQL (M10-S6, M11-S7, M13-S4), log notes (M14).

Done when: the model agrees on all seeds, no crash seed shows half a drop, and a database without dropped tables is no slower beyond noise.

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

## M07-S11 Space of dropped tables

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 5
- **Runs after:** M07-S10

### Files

- Change: `crates/engine/src/compaction/fork_retention.rs`
- Change: `crates/engine/src/branch/gc.rs`
- Change: `crates/engine/src/branch/drops.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/recover.rs`
- Add: `crates/engine/tests/prop_drop_retention.rs`
- Add: `crates/engine/tests/it_drop_space.rs`
- Add: `crates/engine/tests/crash_drop_space.rs`
- Add: `crates/engine/tests/mem_drop_table.rs`

### How

1. Let merges leave out dropped rows that no snapshot and no child can see.
2. Remove a file at once when dropped tables are all it holds.
3. Ask compaction to rewrite a file when dropped tables are a large part of it.
4. Forget the record of a drop when no file and no log could bring its rows back.
5. If anything is unclear, keep the rows and the record.

### Why

A record that hides rows does not free a single byte. And a record forgotten one moment too early would bring a dropped table back from the dead.

### Impact

The space of dropped tables comes back by itself, and ten thousand temporary tables a day leave nothing behind but their schemas. It unblocks M07-S8. Red tier: it deletes data and files.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S11 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/drops.rs (its doc comment is the rule), record.rs, node_store.rs, reach.rs and gc.rs; docs/storage.md, section "Branches"; docs/development-plan/00-contracts.md A2 to A4, B2, B4 to B7 and C6; crates/engine/src/{state,flush,recover}.rs, index/top.rs, segment/reader.rs and compaction/; crates/engine/tests/crash_gc.rs.

Goal: Give back the space of dropped tables, without rewriting files that hold nothing else, and forget each record once nothing needs it. On doubt keep rows and record.

Files:
  - Change crates/engine/src/compaction/fork_retention.rs, crates/engine/src/branch/gc.rs, crates/engine/src/branch/drops.rs, crates/engine/src/state.rs, crates/engine/src/flush.rs, crates/engine/src/recover.rs
  - Add crates/engine/tests/prop_drop_retention.rs, crates/engine/tests/it_drop_space.rs, crates/engine/tests/crash_drop_space.rs, crates/engine/tests/mem_drop_table.rs

Build:
1. fork_retention.rs, keep(). Remember the caps per (table, branch), and the seqs D of that pair's records. For a version v let c be the lowest cap at or above v. Case (a) of M07-S4, a cap sees v, holds only when no D has v <= D < c. Case (b), the newest view or snapshot_at sees v, holds only when no D has v <= D < floor. Example with b live, floor 95, D = 80 and a cap at 70: of the versions 60 and 30 keep 60, for the cap. Without the cap both go. A child's fork point counts even when the child dropped the table too: its rows then go with the child, and too much kept is safe.
2. A record is free when no cap of its branch lies at or below D and above the record before it: nobody sees a row it hides. Decide that inside one Shared::begin_merge, and only for D below its floor. begin_merge raises kept_from to that floor, so no snapshot_at and no create_branch can later pick a point at or below D. Write this argument on the function.
3. gc.rs. clean_up also looks at segments of levels 1 to 7, not in view.pending, whose lowest seq (SegmentMeta::seqs(), never a bulk segment's stored 0) is at or below the D of a free record and whose key range touches the prefix (table, branch). L0 is merged soon anyway. holds(segment, record) seeks to the prefix and looks for a row at or below D: Yes, No, or Unknown after 64 blocks.
   - Both bounds inside the prefix and the highest seq at or below D: every row is dropped. Compactor::remove_dead takes the segment; nothing is read or rewritten. The same for a segment with only free tables side by side, each D at or above its highest seq; seek from prefix to prefix to find out, at most 1,000 times.
   - Otherwise, when holds says Yes: add the share of its blocks inside the prefix, estimated from the index alone, to the percent of the picker's dead rule (M07-S6). After the rewrite holds says No, so none is rewritten twice for one record. With more than 10,000 records any share counts as 100 percent, or thousands of tiny tables would stay in large segments for ever.
   A bound that cannot be read, because its domain was destroyed, counts as outside.
4. Forget a record with edit 52, up to 1,000 per install, when:
   (a) no crash can bring its rows back: View::lowest_in_log() is above D. New in state.rs: the lowest seq of a row in the write tables, in pending and, until the first flush after open, in the replayed log. recover.rs notes that one; flush.rs clears it together with LogStart.
   (b) no segment holds a row of the table at or below D from this branch, nor one from an ancestor at or below its cap, since on a child the record also hides the parent's rows. Unknown counts as Yes.
   GcTask remembers one segment per record that said Yes and asks again only when the View no longer has it, so a pass without news reads nothing.
   Records of an erased branch go at once. A record with a newer one for the same table and branch goes when no cap lies between the two and kept_from is above the newer one.
5. A crash between removing rows and edit 52 leaves a record too many, never one too few. Shared::gc_due() marks a pass as due and wakes GcTask if it runs. Call it after a drop, after an install that removed segments, and when a snapshot or branch at or below a D goes.
6. Metric: gc_drops_forgotten_total.

Tests to write:
- prop_drop_retention.rs (property): the trees and the model of prop_fork_retention.rs with random records. Before and after a merge every view gives the model's answer, and each kept version has a view or a child's fork point that needs it.
- it_drop_space.rs (integration): a table with segments of its own: after drop and clean_up they are gone, and compaction_written_bytes did not move. A table that shares segments: one rewrite, the neighbours' rows unchanged. With an old snapshot, or a child from before, nothing goes and all rows are read; the space comes back when it is gone.
- it_drop_space.rs: a record stays while the log can replay its rows, and while a parent has rows it hides from a child. Rows under the same id after the drop survive every pass. Picking ends: no job for 10 simulated minutes.
- crash_drop_space.rs, suite "drop_space": commits, bulk commits, drops, forks, flushes, merges and clean-up; crashes at any disk call, 4 generations, also inside recovery. No dropped row comes back, also after its record was forgotten; no other row is missing; seg/ holds only named files.
- mem_drop_table.rs (memory): 10,000 temporary tables of 1 to 50 rows on MAIN, each filled and dropped, 64 MB settings, experimental.branches off. BranchMeta stays under 1 MB; after compact_all and clean_up no record is left and the line is back where it began.

Check: `cargo xtask check engine --sim drop_space`, then `cargo xtask sim gc --seeds 2000`

Do not build: starting GcTask (M07-S8), new rules in picker.rs, removing the schemas of dropped tables.

Done when: 200 crash seeds bring no dropped row back, the memory test ends with no record, and every test that adds doubt keeps the rows.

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

## M07-S8 10,000 branches: model, crash and memory tests

- **Kind:** Build
- **Category:** Wiring and tests
- **Stage:** 6
- **Runs after:** M07-S6, M07-S7, M07-S9, M07-S10, M07-S11

### Files

- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/stats.rs`
- Change: `crates/engine/src/branch/gc.rs`
- Change: `crates/engine/benches/branch_create.rs`
- Change: `crates/engine/benches/branch_read_depth.rs`
- Add: `crates/engine/examples/branches.rs`
- Add: `crates/engine/tests/model_branches.rs`
- Add: `crates/engine/tests/crash_branches.rs`
- Add: `crates/engine/tests/mem_branches.rs`

### How

1. Start the clean-up task with the engine, and wake it when a dropped branch loses its last snapshot.
2. Compare the whole branch feature with a model that simply keeps a full copy for each branch.
3. Crash everything together: creates, commits, dropped branches and tables, fast-forwards, flushes, merges and clean-up.
4. Open 10,000 branches inside 64 MB and read from each.
5. Measure how creation and reads behave as branches grow in number and depth.

### Why

Each part was tested alone. Branches go wrong where parts meet: a merge during a create, a drop during a read, a crash during both.

### Impact

The branch feature is complete behind its switch, and M09-S3 can measure it. Red tier: it turns on a task that deletes files. Read the two test files as well as the wiring.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M07-S8 of docs/development-plan/M07-branches.md.

Read first: crates/engine/src/branch/ (start with the doc comment of mod.rs); docs/storage.md, section "Branches"; docs/development-plan/00-contracts.md A4, A5, B2, B5, B7 and B22; DATABASE_SPEC.md 2 (T3), 6.1 and 6.4; docs/decisions/M07-S1.md to M07-S11.md; crates/engine/src/engine.rs, snapshot.rs and stats.rs; crates/engine/tests/crash_compaction.rs, crash_gc.rs and mem_engine.rs; crates/engine/examples/folder.rs; crates/testkit/src/model.rs.

Goal: Connect the last wires and prove the whole feature: against a model, under crashes, and with 10,000 open branches inside the memory budget. Gate 2 judges T3 ("10,000 live branches: All open at once, each with its own writes; creating one copies no table data"), not this slice.

Files:
  - Change crates/engine/Cargo.toml, crates/engine/src/engine.rs, crates/engine/src/snapshot.rs, crates/engine/src/stats.rs, crates/engine/src/branch/gc.rs, crates/engine/benches/branch_create.rs, crates/engine/benches/branch_read_depth.rs
  - Add crates/engine/examples/branches.rs, crates/engine/tests/model_branches.rs, crates/engine/tests/crash_branches.rs, crates/engine/tests/mem_branches.rs

Build:
1. engine.rs: start GcTask at every open, also with experimental.branches off: rows of a branch dropped before, and of dropped tables, still have to go. With nothing to do it only sleeps. close() stops it before the lock is given back. In the read-only mode for damaged logs it never starts. At open write one log line: branches, list entries, segments not seen, time.
2. snapshot.rs: dropping a snapshot whose branch has no record any more calls Shared::gc_due(), which wakes GcTask. This must not take the view mutex twice. gc.rs: between two passes GcTask calls swap::cover_missing until it returns false.
3. stats.rs: branches_live, branches_kept (dropped, with children), list_entries, list_bytes, lists_missing, dropped_tables (records of M07-S10). background_idle is false while a clean-up pass is due or running. Reading them takes no lock that a commit needs.
4. examples/branches.rs: `branches <command> <dir> ...` with fill <branch> <rows> (rows of 100 bytes, keys from 0; ends with compact_all), branch <name> <from>, put <branch> <key> <text>, get <branch> <key>, count <branch>, list, forward <target> <source>, drop <name>, wipe <branch> (drop_table_rows), clean (compact_all, clean_up, compact_all). Further arguments such as branch.max_depth=4 are settings. experimental.branches is on unless an argument turns it off. An error prints its text and exits 1.
5. benches/branch_create.rs, group branch_create: one create with 10, 1,000 and 10,000 branches present, and with 100 and 5,000 segments. benches/branch_read_depth.rs, group branch_read_depth: get of a key of MAIN and of an own key at depth 0, 1, 8, 64 and 256, each ancestor with 100 rows, cached and with a cold cache; also from one of 10,000 children of MAIN. Print pages read and read_rounds beside the time.
6. Cargo.toml: add mem_branches to the mem64 list of [package.metadata.check].
7. If M08 is merged already, check that its CommitCtx::newest_since and visible_rows ask all sources of a branch: RowExists on a child holds for a row that only the parent wrote. Test it. Of the two View::has_live_children only M07's may be left.
8. If a test shows a bug in an earlier slice's file, add the failing seed as a regression test, fix it if the file is listed above, and otherwise stop and report the file.

Tests to write:
- model_branches.rs (model, testkit::model, tables of 64 KB): operations are create (from now, from a past seq, from a snapshot), drop, drop_table_rows on one of 3 tables, commit, stale commit, bulk commit, fast-forward, open and close snapshots, get, get_many, scan in both orders, flush_now, compact_all, clean_up, reopen. The model gives every branch its own full copy of the data for each seq, made at the fork, so it shares no idea with the code under test. At the end compare every live branch completely, then again with branch.use_lists off, then run swap::verify.
- crash_branches.rs, suite "branches": 1 to 6 tasks do the same with every crash fault on, small log files and tables, cut_power_after a random number of disk calls, up to 5 generations, in a third of the cases with a crash inside recovery. With S the recovered last seq: every branch whose create was acknowledged is there unless a drop was asked for; its contents equal the model at S; an acknowledged fast-forward is complete; no acknowledged drop, of a branch or a table, comes back; seg/ holds exactly what the manifest names.
- crash_branches.rs: the same with sync_error_rate, and with disk_full_at: drops and clean-up still work, and commits work again once space is back.
- mem_branches.rs (memory, Linux, real disk, 64 MB settings): 1 million rows of 100 bytes on MAIN, then 9,000 branches of MAIN and 1,000 in chains of 20, each with 3 own rows, all with an open snapshot. Flush and merge, then read from every branch an own row, a row of MAIN and a deleted row. BudgetUsage never passes the total, the heap stays inside what is reserved plus 8 MB, and once merging is quiet and the snapshots are closed BudgetLine::BranchMeta holds at most 10 MB. Print its peak too. If it takes over 60 seconds, mark it slow.
- mem_branches.rs: creating branches until the budget refuses gives OverBudget or InvalidArgument and an engine that still works; after dropping them all BranchMeta is back near 0.

Check: `cargo xtask check engine --sim branches`, then `cargo xtask sim branches --seeds 5000` and `cargo xtask mem64 mem_branches`

Hot path: `cargo xtask bench branch_create` and `cargo xtask bench branch_read_depth`. Save the first numbers with --save before. Report them with the machine, and say plainly if creation gets slower with more branches or segments.

Do not build: gate runs (M09-S3), SQL functions (M12-S8), diff and merge (M15).

Done when: 5,000 crash seeds pass, the model agrees with lists on and off, and the memory test passes in the 64 MB cgroup.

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

After every slice has merged, the owner does these by hand, from the repository root. The example program `branches` is in `crates/engine/examples/branches.rs`; shorten the call with `alias br='cargo run -q -p engine --release --example branches --'`.

- **All tests:** `cargo xtask check engine --sim branches --fuzz branch_page,manifest_file` ends with `CHECK PASSED`. Then leave `cargo xtask sim branches --seeds 20000`, `cargo xtask sim gc --seeds 20000` and `cargo xtask sim drop_space --seeds 20000` running. No failure.
- **A branch costs kilobytes:** `br fill /tmp/br main 5000000`, then `du -sk /tmp/br`. Run `br branch /tmp/br try main` and `du -sk /tmp/br` again. The folder grew by a few kilobytes, not by megabytes. `br count /tmp/br try` prints 5000000.
- **Drop the parent, keep the child:** `br put /tmp/br try 7 changed`, `br branch /tmp/br child try`, `br drop /tmp/br try`, `br clean /tmp/br`. Now `br get /tmp/br child 7` prints `changed`, `br get /tmp/br main 7` prints the old row, and `br list /tmp/br` no longer shows `try`.
- **Keep the work, and refuse to overwrite:** `br forward /tmp/br main child`; `br get /tmp/br main 7` now prints `changed`. Make a new branch `b2` from `main`, put a row on `b2` and one on `main`, then `br forward /tmp/br main b2`. It must be refused with "target moved", and `main` keeps its row.
- **Switch it off:** `br list /tmp/br experimental.branches=false` must refuse and name the switch. It must not open the database without the branches.
- **Space comes back:** on a fresh folder run `br fill /tmp/br2 main 100000` and `br clean /tmp/br2`, and note `du -sk /tmp/br2`. Then `br branch /tmp/br2 big main`, `br fill /tmp/br2 big 2000000`, `br drop /tmp/br2 big` and `br clean /tmp/br2`. `du -sk` is back near the first number, apart from log files.
- **Drop a whole table:** `br fill /tmp/br3 main 2000000`, `br branch /tmp/br3 old main`, then `br wipe /tmp/br3 main`. It returns at once, however many rows there were. `br count /tmp/br3 main` prints 0 and `br count /tmp/br3 old` still prints 2000000. After `br put /tmp/br3 main 7 new`, `br get /tmp/br3 main 7` prints `new`. Now `br drop /tmp/br3 old` and `br clean /tmp/br3`: `du -sk /tmp/br3` falls to a small part of its size, apart from log files, and `br count /tmp/br3 main` prints 1. Do it once more on a fresh folder without a branch, with `experimental.branches=false` behind every command. It works the same.
- **64 MB:** `cargo xtask mem64 mem_branches` passes and prints `memory.peak`. This is not T3. Gate 2 measures that on the lab machine.
- **Break it on purpose:** on a scratch branch, leave the children's fork points out of the caps in `crates/engine/src/compaction/fork_retention.rs` and run `cargo xtask check engine --sim branches`. It must end with `CHECK FAILED` and print a seed. Put it back, then leave edit 50 out of the manifest rewrite in `crates/engine/src/manifest/store.rs`. `prop_branch_records` must fail. If either is not caught, the tests are too weak: stop, and do not start M09. Throw the branch away.
