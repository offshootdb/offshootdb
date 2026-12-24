# M25 · Plan for graph queries

**Goal:** Decide on paper how SQL follows connections over many steps, first with recursive queries and then with the graph syntax of the SQL standard, inside 64 MB. Then cut the work into slices that can be built.<br>
**Phase:** 6, sync, object storage, graph, natural language<br>
**Depends on:** M20 (Gate 4 approved)<br>
**Spec:** section 5 (row "Graph queries"), sections 4, 6.8, 8 and 9 (milestone 6: "Write a separate plan for each before starting"); target T1<br>
**Switches:** none here. The plan proposes `experimental.graph`<br>
**Reserved ids:** none here. The table at the top of `M23-change-feed-views.md` reserves a block for M30<br>
**Goes live when:** never by itself, because these are documents. The feature goes live through M30, the milestone file written here.

These slices write no code. They depend on M20 because the plan builds on `Snapshot::scan_many`, which M18-S10 added for vector search: many short key ranges in one parallel read is also what one step through a graph needs. `DATABASE_SPEC.md` may still name an earlier milestone as the current one while you run them. That is fine: a plan may be ready early. No slice of M30 starts before the owner has set the "Current milestone" line to 6.

The rules for both files that M25-S1 writes stand at the top of `M23-change-feed-views.md`, under "How a build plan is written".

Two terms used below. A **recursive query** is SQL's `WITH RECURSIVE`: a query that runs again on its own last result until nothing new comes. **SQL/PGQ** is the part of the SQL standard (ISO/IEC 9075-16) that names tables as vertices and edges and matches patterns such as `(a)-[knows]->(b)` in them.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M25-S1 | Plan the graph queries | Build | 1 | none |
| M25-S2 | Sign the plan for graph queries | Owner | 2 | M25-S1 |

## M25-S1 Plan the graph queries

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/plans/graph-queries.md`
- Add: `docs/development-plan/M30-graph-queries.md`
- Change: `docs/development-plan/README.md`

### How

1. Write down what `WITH RECURSIVE` does in PostgreSQL 18, with its refusals, as the first part to build.
2. Design the operator so that a chain of a million steps and a step to a million neighbours both stay inside the memory limit.
3. Say how endless loops are found, and what stops a query that explodes.
4. Test whether the chosen parser reads the graph syntax, and compare the ways out if it does not.
5. Turn a graph pattern into ordinary joins and recursion, so that rights, row security and branches keep working by themselves.
6. Fix the graphs, questions and answers of the final measurement.

### Why

Graph questions grow without warning: three steps from a well-known person can reach half of the data. Without a design for that, the first real question uses up memory or never ends.

### Impact

M30 can be built from its own file, recursive queries first. They also close a known gap: asyncpg reads enum types with `WITH RECURSIVE`. It unblocks M25-S2. Amber tier: documents only, and the owner reads them for the signature.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M25-S1 of docs/development-plan/M25-graph.md.

Read first: docs/development-plan/M23-change-feed-views.md, all before its slice map (rules for both files, reserved ids); DATABASE_SPEC.md 2 (T1), 5 (row "Graph queries"), 6.8 and 8; docs/development-plan/00-contracts.md B2, B5, B9, B10, B14, B16, B21 and B22; docs/parser-choice.md and docs/decisions/M10-S2.md; docs/catalog.md; compat/known-gaps.md; crates/sql/src/parse/, plan/logical.rs, bind/select.rs, opt/rules.rs, opt/estimate.rs, exec/mod.rs, exec/cte.rs, exec/spill.rs, exec/hashjoin.rs, exec/indexjoin.rs, exec/bloom.rs, rls/apply.rs, txn/readset.rs; crates/engine/src/many.rs; PostgreSQL 18 documentation, section "Recursive Queries". Papers: Deutsch et al., "Graph Pattern Matching in GQL and SQL/PGQ"; ten Wolde et al., "DuckPGQ: Efficient Property Graph Queries in an analytical RDBMS"; Then et al., "The More the Merrier: Efficient Multi-Source Graph Traversal".

The spec may still name an earlier milestone as current. This plan comes before its milestone, so that is no conflict.

Goal: Design graph queries, cut into slices. Spec 5: "Recursive queries first, then SQL/PGQ syntax", done when "Multi-hop queries inside T1". Documents only.

Files:
  - Add docs/plans/graph-queries.md, docs/development-plan/M30-graph-queries.md
  - Change docs/development-plan/README.md

Build:
docs/plans/graph-queries.md:
1. WITH RECURSIVE as in PostgreSQL 18: first the part without recursion, then the recursive part again and again over the rows of the last round, until a round is empty. UNION drops every row seen before, UNION ALL none. List each refusal with SQLSTATE: 42P19 for the forms PostgreSQL forbids (the name used twice, under an aggregate, in a subquery, on the side of an outer join that may be null), 0A000 for two queries that call each other. A LIMIT outside stops the rounds early. Today's 0A000 (M11-S3) goes.
2. The operator RecursiveUnion with a WorkTableScan. Two extremes decide the design. A chain of 1,000,000 nodes has a million rounds of one row: a round may cost one index lookup and little else, so inner operators are rewound, not built again, and a hash table over an unchanged table is kept. Operator (contracts B9) has no such call: propose one with a safe default. A node with 1,000,000 edges makes one huge round: a RowStore spills it.
3. The set of rows seen. Compare: hash partitions on disk; sorted runs, each with a Bloom filter, merged above 8. Give the cost of a one-row round once the set is on disk. Default: the runs.
4. A step through a graph: collect the round's keys, sort them, drop repeats, and read all edge ranges with Snapshot::scan_many over the key or an index that starts with the source column. Say when the planner takes this, a hash join or an index join, how it guesses rounds and rows, and what a missing index costs.
5. Loops: UNION on the vertex alone ends by itself, a path column does not. SEARCH and CYCLE clauses as in PostgreSQL. They need an array of rows, a type we do not have: compare a form of our own that prints like PostgreSQL's with refusing them. Give the memory of 1,000,000 paths of 20 steps.
6. Explosion: statement_timeout, temp_file_limit, memory, cancel in every round; EXPLAIN ANALYZE shows rounds, rows, seen set and spill. The query fails with a clear error; the server goes on.
7. Snapshot, branch, SERIALIZABLE (ranges widen in the read set), and row security: the filter works inside each round, and rls/apply.rs matches every plan node by name, the new ones too.
8. Syntax of SQL/PGQ. Send 20 statements with CREATE PROPERTY GRAPH and GRAPH_TABLE through `show` of lab/parser-compare (M10-S1) to the parser chosen in M10-S2. PostgreSQL 18 has neither; look up whether a newer version does, since it could be a judge for this part. If our parser refuses them, compare: a small parser of our own in parse/ for these forms, a newer version, a change offered to the library, waiting. Think of error positions and fuzzing.
9. Scope of version 1: CREATE and DROP PROPERTY GRAPH over existing tables with keys, labels and properties; GRAPH_TABLE with fixed patterns, WHERE, both directions and COLUMNS; then {n,m} with a limit, and ANY SHORTEST. An open quantifier without ANY SHORTEST is refused: its answer can be endless. All else is 0A000 with a position.
10. Meaning: the binder turns a graph into plain scans, joins, UNION ALL and RecursiveUnion, before row security is applied. So it holds no data, and base tables are read with the caller's rights and policies. Catalog tables from 120 on, per branch, with dependencies: dropping a used table is 2BP01.
11. Shortest path: rounds from one side or from both, ties, no path, start equals end.
12. The final measurement: a generated graph of 100 million edges with a few very large nodes, and a public one whose licence allows it. Neighbours within 1 to 4 steps of random and of the largest nodes, shortest paths up to 6, one chain of a million, through the server with memory.max=64M, swap off, direct I/O. Answers equal a plain breadth-first search in crates/bench. Times are reported, not judged.
13. At least 12 failures with SQLSTATE and what still works.

docs/development-plan/M30-graph-queries.md, about nine slices: scaffold; RecursiveUnion with the seen set; binding, SEARCH, CYCLE and EXPLAIN; steps through scan_many; graph catalog and syntax; GRAPH_TABLE; comparison with PostgreSQL and random graphs; lab run, in a short rental window of its own (contracts A12); an Owner slice. Recursive queries are complete and usable before any PGQ slice. The proof is the run of point 12. It must catch a planted query that visits a node twice, and one that drops the last round.

Check: `python3 docs/development-plan/tools/check_plan.py --expand M30`, then `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, a separate graph store, another query language, changes to the contracts or a signed document.

Done when: both extremes of point 2 have a worked cost in reads and memory, and every form of the syntax is either planned or refused by name.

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

## M25-S2 Sign the plan for graph queries

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M25-S1

### Files

- Change: `docs/plans/graph-queries.md`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/README.md`
- Add: `docs/decisions/M25-S2.md`

### How

1. Draw a graph of six people on paper and follow four queries through the document.
2. Decide how far the graph syntax goes in the first version, and what to do if the parser does not read it.
3. Read the measurement that will decide at the end.
4. Paste the prompt with your answers. It records the signature and copies the new lines into the contracts.

### Why

Recursive queries are needed by ordinary tools. The graph syntax is a choice, and its price depends on the parser. You decide whether it is worth that price now.

### Impact

The scope, ids and switch of M30 are fixed, and it can be built after the current milestone line says 6. Red tier: it changes the contracts, and a wrong rule for rights would show rows to people who may not see them.

### Owner checklist

- [ ] Draw six people A to F with these arrows: A to B, B to C, C to A, A to D, D to E. F stands alone. Keep it beside you.
- [ ] Story 1, a loop. Ask "whom can A reach". Follow the rounds of the document. Good result: B and D, then C and E, then A itself through C, then nothing new. It ends, and nobody appears twice.
- [ ] Story 2, the same with paths. With `UNION ALL` and a column that holds the path, A, B, C, A, B would go on for ever. Good result: the document says what stops it, and how the user asks for loops to be cut.
- [ ] Story 3, shortest path from A to E, from E to A, from A to A and from A to F. Good result: two steps; none; the document says what "from A to A" gives; none.
- [ ] Story 4, a star. A knows a million people. Good result: the document gives the memory of this step and says where the rows go when it is full.
- [ ] Story 5, rights. A policy hides every row that names D from you. Ask again whom A can reach. Good result: B, C and A. E does not appear either, because the only way to E leads through D. No error or plan tells you that D exists.
- [ ] Decide on the graph syntax. If the parser reads it: default yes, after recursive queries. If it does not: look at the cost of a small parser of our own. Default then: build recursive queries, and leave the syntax for later unless you have a user who asks for it.
- [ ] Decide whether recursive queries get on by default after M30's own checks. Default: yes, because asyncpg and others use them.
- [ ] Read the final measurement in the document. Is it hard enough? It must contain the largest nodes and a very long chain, not only friendly random ones. Change it now, not after the first number.
- [ ] Read the first prompt of `M30-graph-queries.md` and the one of the recursive operator. Search the repository for five names from them. Each must exist, or an earlier slice must add it.
- [ ] If anything is unclear, write down your answers so far, paste the prompt with "not signed", and run M25-S1 again.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M25-S2 of docs/development-plan/M25-graph.md.

Read first: docs/plans/graph-queries.md, above all its last three parts; docs/development-plan/M23-change-feed-views.md, the table of reserved numbers; docs/development-plan/00-contracts.md A10, B9, B21 to B25 and C1; docs/decisions/M10-S2.md; the slice map of docs/development-plan/M30-graph-queries.md; docs/decisions/README.md.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Story 1, a loop: whom A reaches, in which round: ____
- Story 2, paths in a loop, agrees with the document (yes or no): ____
- Story 3, shortest paths A to E, E to A, A to A, A to F: ____
- Story 4, a star, agrees (yes or no): ____
- Story 5, rights: whom A reaches when D is hidden: ____
- Does the chosen parser read the graph syntax, as the document reports: ____
- Graph syntax (now, later, or never) and the way chosen for the parser: ____
- SEARCH and CYCLE clauses (built or refused): ____
- Recursive queries on by default after M30 (yes or no): ____
- Final measurement accepted (yes or no), changes to it: ____
- Answers to the other questions under "Decisions for the owner": ____
- Names searched in the repository, and which were missing: ____
- Exact text changes, or "none": ____
- Decision (signed or not signed): ____

Goal: Record the owner's decision on graph queries, and put the signed names and ids into the contracts. You record; you do not judge or improve the design.

If a blank is empty, stop and ask for it. Never fill one in, and never guess what the owner meant.

Files:
  - Change docs/plans/graph-queries.md
  - Change docs/development-plan/00-contracts.md, docs/development-plan/README.md
  - Add docs/decisions/M25-S2.md

Write:
1. docs/decisions/M25-S2.md first, in the format of docs/decisions/README.md: every blank in the owner's words, who decided and when, and what was rejected.
2. Compare stories 1, 3 and 5 with the document. The right answers are: A reaches B and D, then C and E, then A; A to E takes two steps, E to A and A to F have no path; with D hidden A reaches B, C and A. If the owner's result or the document says otherwise, stop and show the difference: one of them misreads the rules.
3. The plan is not signed when the owner says so, when a story has a "no", or when an answer differs from the document's recommendation in a way that changes a slice, for example no graph syntax now. Then leave its status line and the contracts as they are, and say that M25-S1 has to run again with this decision file.
4. If it is signed, apply the listed text changes word for word. If one contradicts another part of the document or the contracts, stop and show both places. Then set its first line to "Status: signed by <login> on <date>, version 1".
5. docs/development-plan/00-contracts.md: copy the lines of "Additions to the contracts" as they stand. Rows go to the end of the tables in B21, B22 and B23, and waits into B24. A new call on the Operator trait goes into the block of B9. B29 stands after B25, in the order of the numbers, before Part C. Compare every number with the tables first: if one is taken, stop and name both users of it.
6. A change of the parser or its version is a new dependency decision. Without the owner's plain words on version and licence it gets no line in B23: say that it is open.
7. docs/development-plan/README.md: in the feature table, the row "Graph queries" gets the slices from "Where it is built and proven". Change no other row.
8. Leave DATABASE_SPEC.md alone. Say at the end that no slice of M30 starts before its "Current milestone" line names milestone 6.

Check: `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, a parser, changes to the slices of M30, an answer to a question that the owner left open. List such questions at the end.

Done when: status line, decision file and contracts agree, and every blank stands in the decision file with the owner's words.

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

- **The plan is sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`, and the table in `docs/development-plan/README.md` lists M30.
- **The check really looks:** in `docs/development-plan/M30-graph-queries.md` change one file under "Change:" in the last slice to a name that does not exist, for example `crates/sql/src/exec/nosuch.rs`, and run the check again. Expect `PLAN CHECK FAILED` with that slice and "no slice adds it". Undo it with `git checkout docs/development-plan/M30-graph-queries.md`.
- **Recursive queries stand alone:** in the slice map of M30 no slice for recursive queries runs after a slice for the graph syntax.
- **The judge is real:** if you have PostgreSQL 18 from M10 at hand, put the six people into a table `knows(a text, b text)` there and run `WITH RECURSIVE r(p) AS (SELECT b FROM knows WHERE a = 'A' UNION SELECT k.b FROM r JOIN knows k ON k.a = r.p) SELECT * FROM r;`. Expect the five letters A to E, each once, and no F. The document must give the same answer.
- **Still refused today:** the same statement on our own server ends with `recursive queries are not supported yet`. If it runs, somebody built code in these slices.
- **Nothing but documents changed:** `git log --name-only --format= --grep '^M25-'` lists paths under `docs/` only.
- **Nothing was left open:** `grep -n -i -E "tbd|to be decided|\?\?\?" docs/plans/graph-queries.md docs/development-plan/M30-graph-queries.md` prints nothing.
