# M15 · Row security, branch diff and merge

**Goal:** Let the database itself decide which rows each user may see and change, whatever query arrives. And let people compare two branches row by row and merge one into the other, with every conflict reported and none guessed.<br>
**Phase:** 3, SQL<br>
**Depends on:** M12<br>
**Spec:** section 5 (rows "Row-level security" and "Keep or discard a branch"), sections 6.4, 9 (3d) and 10; contracts B5, B7, B9, B10 and B14<br>
**Switches:** `experimental.row_security`, `experimental.branch_merge`<br>
**Reserved ids:** engine tables 65 to 69 (65 and 66 used), error codes 1500 to 1599 (1500 and 1501 used). No log records, manifest edits, block kinds or encodings<br>
**Goes live when:** Gate 3 is approved. Until then both switches stay off by default. With `experimental.row_security` off, `CREATE POLICY` and `ENABLE ROW LEVEL SECURITY` are errors, and a database that already uses them does not open.

M15 runs beside M13, M14 and M16. M15-S3 waits for M13-S9 and M15-S6 for M13-S2 (contracts B24). M15-S6 also builds on M13-S3 and M13-S10, so merge those two before you start it. This file has one slice more than its brief: keeping row security safe inside the planner is M15-S9, because deciding which policy applies to which statement fills M15-S3 alone.

Two rules shape the merge. **It moves rows, not schema.** When the target has not changed since the fork, `branch_fast_forward` carries rows and schema together. When both sides changed, the same migration has to run on the target first; the merge then sees equal tables and moves the rows. **It never works from a doubtful starting point.** Every merge leaves a note of what it brought in. A second merge that has no safe common state to compare with is refused, because it could undo later work without a word.

Several slices record answers of a real PostgreSQL 18. The top of `M10-sql-core.md` says how to install it in the Linux machine; the prompts call its folder `PG18_BIN`.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M15-S1 | Scaffold: policies, barriers, diff and merge | Build | 1 | none |
| M15-S2 | Policies | Build | 2 | M15-S1 |
| M15-S3 | Enforcement in the planner | Build | 2 | M15-S1, M13-S9 |
| M15-S9 | Barriers that the optimizer respects | Build | 2 | M15-S1 |
| M15-S4 | Branch diff | Build | 2 | M15-S1 |
| M15-S5 | Three-way merge | Build | 2 | M15-S1 |
| M15-S6 | SQL functions and wiring | Build | 3 | M15-S2, M15-S3, M15-S9, M15-S4, M15-S5, M13-S2, M13-S3, M13-S10 |
| M15-S7 | Try to get around row security | Build | 4 | M15-S6 |
| M15-S8 | Merge against a model | Build | 4 | M15-S6 |

## M15-S1 Scaffold: policies, barriers, diff and merge

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `fuzz/Cargo.toml`
- Change: `docs/catalog.md`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/branch/mod.rs`
- Add: `crates/engine/src/branch/changes.rs`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/sqlstate.rs`
- Change: `crates/sql/src/fuzz.rs`
- Change: `crates/sql/src/catalog/info.rs`
- Change: `crates/sql/src/catalog/tables.rs`
- Change: `crates/sql/src/catalog/lookup.rs`
- Change: `crates/sql/src/catalog/ddl.rs`
- Change: `crates/sql/src/parse/ast.rs`
- Change: `crates/sql/src/parse/convert.rs`
- Change: `crates/sql/src/parse/print.rs`
- Change: `crates/sql/src/bind/mod.rs`
- Change: `crates/sql/src/bind/ddl.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/bind/dml.rs`
- Add: `crates/sql/src/bind/policy.rs`
- Change: `crates/sql/src/plan/logical.rs`
- Change: `crates/sql/src/plan/physical.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Change: `crates/sql/src/opt/rules.rs`
- Change: `crates/sql/src/opt/decorrelate.rs`
- Change: `crates/sql/src/opt/estimate.rs`
- Change: `crates/sql/src/opt/cost.rs`
- Change: `crates/sql/src/opt/choose.rs`
- Change: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/exec/mod.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/exec/dml.rs`
- Change: `crates/sql/src/exec/indexjoin.rs`
- Add: `crates/sql/src/exec/batchinput.rs`
- Change: `crates/sql/src/role/check.rs`
- Change: `crates/sql/src/role/store.rs`
- Change: `crates/sql/src/session/mod.rs`
- Add: `crates/sql/src/mergefn.rs`
- Add: `crates/sql/src/rls/mod.rs`
- Add: `crates/sql/src/rls/policy.rs`
- Add: `crates/sql/src/rls/apply.rs`
- Add: `crates/sql/src/rls/check.rs`
- Add: `crates/sql/src/rls/leakproof.rs`
- Add: `crates/sql/src/merge/mod.rs`
- Add: `crates/sql/src/merge/base.rs`
- Add: `crates/sql/src/merge/diff.rs`
- Add: `crates/sql/src/merge/schema.rs`
- Add: `crates/sql/src/merge/threeway.rs`
- Add: `crates/sql/src/merge/conflict.rs`
- Add: `crates/sql/src/merge/verify.rs`
- Add: `crates/sql/src/merge/apply.rs`
- Add: `crates/sql/benches/row_security.rs`
- Add: `crates/sql/benches/branch_merge.rs`
- Change: `crates/sql/tests/fuzz_quick.rs`
- Change: `crates/sql/tests/it_bind_errors.rs`
- Add: `crates/sql/tests/support/rls.rs`
- Add: `crates/sql/tests/it_catalog_m15.rs`
- Add: `crates/sql/tests/golden_catalog_m15.rs`
- Add: `crates/sql/golden/v1/catalog-m15.rows`
- Add: `fuzz/fuzz_targets/merge_choices.rs`

### How

1. Store policies in one catalog table and the on and off marks in the table's own row.
2. Give each read of a table a mark that says whether row security was decided. An undecided read of a protected table does not run.
3. Add one plan step, the barrier, under which nothing of the user's may run unless it cannot leak.
4. Finish what several slices share: which policies apply to a role, and how to test a batch of rows against one.
5. Fix the types that pass between comparing, deciding and applying a merge. Everything else refuses to work and names its slice.

### Why

Five slices build next at the same time. More important, forgetting a check must end in an error and not in a leak, and that has to be built in before anyone writes the first check.

### Impact

M15-S2, M15-S3, M15-S9, M15-S4 and M15-S5 can start together, and SQL without policies behaves as before. Red tier: two new stored tables, and the place where every statement passes row security. Read `plan/lower.rs`, `session/mod.rs` and `rls/policy.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S1 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B0, B5, B7, B9 to B11, B14, B21, B22, C2 and C6; docs/catalog.md; all of crates/sql/src/, above all catalog/, plan/, opt/, exec/build.rs, role/, session/mod.rs and branchfn.rs; crates/engine/src/branch/mod.rs, record.rs and fast_forward.rs; PostgreSQL 18 documentation, chapter 5.9 "Row Security Policies" and the page of CREATE POLICY.

Goal: Add every module of this milestone with final signatures, make an unprotected read of a protected table impossible, and finish what five parallel slices share.

Files:
  - Change fuzz/Cargo.toml, docs/catalog.md, crates/base/src/error.rs, crates/base/src/settings/experimental.rs, crates/engine/src/lib.rs, crates/engine/src/branch/mod.rs
  - Change crates/sql/Cargo.toml, crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/sqlstate.rs, crates/sql/src/fuzz.rs, crates/sql/src/catalog/info.rs, crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/parse/ast.rs, crates/sql/src/parse/convert.rs, crates/sql/src/parse/print.rs
  - Change crates/sql/src/bind/mod.rs, crates/sql/src/bind/ddl.rs, crates/sql/src/bind/select.rs, crates/sql/src/bind/dml.rs, crates/sql/src/plan/logical.rs, crates/sql/src/plan/physical.rs, crates/sql/src/plan/lower.rs, crates/sql/src/opt/rules.rs, crates/sql/src/opt/decorrelate.rs, crates/sql/src/opt/estimate.rs, crates/sql/src/opt/cost.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/explain.rs
  - Change crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs, crates/sql/src/exec/dml.rs, crates/sql/src/exec/indexjoin.rs, crates/sql/src/role/check.rs, crates/sql/src/role/store.rs, crates/sql/src/session/mod.rs, crates/sql/tests/fuzz_quick.rs, crates/sql/tests/it_bind_errors.rs
  - Add crates/engine/src/branch/changes.rs, crates/sql/src/bind/policy.rs, crates/sql/src/exec/batchinput.rs, crates/sql/src/mergefn.rs, crates/sql/src/rls/mod.rs, crates/sql/src/rls/policy.rs, crates/sql/src/rls/apply.rs, crates/sql/src/rls/check.rs, crates/sql/src/rls/leakproof.rs
  - Add crates/sql/src/merge/mod.rs, crates/sql/src/merge/base.rs, crates/sql/src/merge/diff.rs, crates/sql/src/merge/schema.rs, crates/sql/src/merge/threeway.rs, crates/sql/src/merge/conflict.rs, crates/sql/src/merge/verify.rs, crates/sql/src/merge/apply.rs
  - Add crates/sql/benches/row_security.rs, crates/sql/benches/branch_merge.rs, crates/sql/tests/support/rls.rs, crates/sql/tests/it_catalog_m15.rs, crates/sql/tests/golden_catalog_m15.rs, crates/sql/golden/v1/catalog-m15.rows, fuzz/fuzz_targets/merge_choices.rs

Build:
1. Set the built flag of both switches. Codes: Corrupt "policy" 1500, "merge note" 1501.
2. Catalog, in docs/catalog.md (key columns before the semicolon): 65 policies: relation, name; id, command I16 (0 all, 1 select, 2 insert, 3 update, 4 delete), permissive, roles Json (ids, 0 = PUBLIC), using_sql, check_sql. 66 merged: branch; seq I64, the highest sequence number of that branch whose changes this branch contains. Table 22 "options" gets row_security, force_row_security, security_barrier, security_invoker. Register a table at its first use. The first commit on a branch that uses row security sets the format in table 20 to 2; accept 1 and 2, so an older program refuses the branch instead of ignoring its policies.
3. Database::open: table 65 registered and experimental.row_security off is NotSupported naming it. Table 66 alone is only a note and does not count.
4. info.rs: PolicyDef; Relation gains policies, RowSecurity { enabled, forced }, ViewSecurity { barrier, invoker }. CatalogWriter gains add_policy(def, refs), change_policy, drop_policy, set_row_security, set_view_security; each writes the row in 22 again. refs become rows of table 25, kind n, so DROP of a column or table that a policy uses is 2BP01 and CASCADE drops the policy. Dropping a table drops its own policies.
5. Syntax, what is missing of: the three policy statements, ALTER TABLE ENABLE, DISABLE, FORCE and NO FORCE ROW LEVEL SECURITY, view options in CREATE VIEW and ALTER VIEW SET and RESET. All go to bind/policy.rs.
6. Plans. A logical Scan gets security: Undecided, Open or Guarded; the binder writes Undecided; Insert has the same field for its target. lower.rs refuses Undecided on a relation with row security enabled: XX000 "row security was not decided". New nodes: Barrier { input, why: Policy | View }, an opaque box to every rule for now, and BatchInput { columns }, a leaf that a caller feeds. Insert and Update get checks: Vec<RowCheck { plan, policy: Option<String>, on: NewRow | ExistingRow | UpdatedRow }>, plan being a tree over BatchInput with one bool column; choose.rs plans these like any query. IndexJoin gets guard: Option<Expr>. dml.rs refuses checks with NotSupported("M15-S3"), indexjoin.rs a guard with "M15-S9".
7. batchinput.rs, complete: BatchRunner::new(plan), run(batch, cx) -> one bool or null per row. It reopens its operators for each batch.
8. rls/policy.rs, complete. security_of(rel, role, cx) -> Off, Bypassed or Active: Bypassed for superusers, BYPASSRLS, and, unless forced, the owner and roles that inherit from it. Ask RoleStore, never the flags of SessionAuth, which are as old as the sign-in. Active with the setting row_security off: 42501 `query would be affected by row-level security policy for table "t"`.
   applicable(cx, rel, role, command, Using | Check) -> Quals { permissive: Option<Expr>, restrictive: Vec<(String, Expr)> }: policies for the command or ALL whose list holds PUBLIC, the role, or a role it inherits from. Permissive ones joined by OR, restrictive ones by name. None: no row passes. Check falls back to the USING text. Text is parsed and bound by itself, as a view's is; scans in it get the role of the scan they protect. Text that does not bind is Corrupt "policy"; a policy is never left out.
   RlsCx::enter(rel): a table met again inside its own policy is 42P17 `infinite recursion detected in policy for relation "t"`.
9. session/mod.rs, one function for every statement, EXPLAIN, COPY, portals and cursors included: bind, privileges, rls::apply::protect, plan. protect is a stub: it returns plans without protected tables unchanged, else NotSupported("M15-S3"). Prepared keeps PlanDeps { role, roles_version, row_security, used }; used is set when a protected table was met anywhere, in views, CTEs, subqueries and policies too, also when the role bypasses it. If anything differs at a later run, bind again. RoleStore::version() is the seq of the last change to roles or memberships.
10. Merge types, complete: RowChange { key, base, ours, theirs }, each image Option<Vec<Value>>; trait ChangeSource { next() -> Option<Vec<RowChange>> }, at most 1,024; SchemaChange { kind, name, changed_on, base, ours, theirs }, TableMatch, Compared; Decision; ConflictRow { table, key, base, ours, theirs, reason, token }; MergeCx; Outcome { Merged(MergeReport), Conflicts(RowStore) }. ours is the target, theirs the source.
11. changes.rs signatures: Snapshot::{chain, at_ancestor, changes_from}. mergefn.rs: branch_diff, branch_schema_diff, branch_merge, wired like the branch functions.
12. fuzz.rs: merge_choices; catalog_row covers 65 and 66. support/rls.rs: make a role, a policy and the marks directly through the catalog, for slices that build beside M15-S2.

Tests to write:
- it_catalog_m15.rs: each writer call on a branch and on MAIN; a fork keeps policies; dependents; format 2; opening with the switch off.
- golden_catalog_m15.rs (golden): rows of 65, 66 and the options.
- unit: security_of and applicable for 30 cases; BatchRunner with 0, 1 and 1,024 rows; an Undecided scan and an Undecided Insert refuse.

Check: `cargo xtask check base engine sql --sim catalog,txn --fuzz merge_choices,catalog_row,sql_parse`

Do not build: any other body. Name the slice in each stub.

Done when: all earlier SQL tests pass, stage 2 needs no shared file, and no statement can read a protected table.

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

## M15-S2 Policies

- **Kind:** Build
- **Category:** Security
- **Stage:** 2
- **Runs after:** M15-S1

### Files

- Change: `crates/sql/src/bind/policy.rs`
- Change: `crates/sql/src/role/grant.rs`
- Add: `crates/sql/tests/it_policies.rs`
- Add: `crates/sql/tests/prop_policies.rs`
- Add: `compat/pgdiff/scripts/m15-policies.sql`
- Add: `crates/sql/tests/slt/m15-policies.slt`

### How

1. Accept the policy statements of PostgreSQL, only from the table's owner.
2. Check each condition when it is written, so a policy that cannot work is refused at once.
3. Store the condition as text with full names, and note every table and column it uses.
4. Refuse to drop a role, a table or a column that a policy still needs.
5. Tell the owner where the new rule does not reach: older branches, and views that run with an owner's rights.

### Why

A policy with a mistake in it either hides everything or protects nothing. Both must show when the policy is written, not when a customer complains.

### Impact

Owners can write, change and remove policies with PostgreSQL's syntax and errors. It unblocks M15-S6. Red tier: row security. Read the list of what a condition may contain.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S2 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2, B9, B11, B14 and B22; docs/catalog.md (tables 22, 25 and 65); docs/decisions/M15-S1.md; crates/sql/src/bind/policy.rs, rls/policy.rs (complete), catalog/ddl.rs, catalog/info.rs, bind/ddl.rs, bind/expr.rs, parse/print.rs, role/grant.rs and role/store.rs; PostgreSQL 18 documentation, the pages of CREATE, ALTER and DROP POLICY, ALTER TABLE and CREATE VIEW.

Goal: The statements that define row security, with PostgreSQL's rules and error codes. What the policies do to queries is M15-S3.

Files:
  - Change crates/sql/src/bind/policy.rs, crates/sql/src/role/grant.rs
  - Add crates/sql/tests/it_policies.rs, crates/sql/tests/prop_policies.rs, compat/pgdiff/scripts/m15-policies.sql, crates/sql/tests/slt/m15-policies.slt

Build:
1. Every statement here first calls settings.require(Feature::RowSecurity); off means NotSupported("experimental.row_security"). Only the table's owner may run it: 42501 `must be owner of table t`. Each one is an ordinary schema change (CatalogWriter, locks as in M12-S10), works inside a block and rolls back with it.
2. CREATE POLICY name ON table [AS PERMISSIVE | RESTRICTIVE] [FOR ALL | SELECT | INSERT | UPDATE | DELETE] [TO role, ...] [USING (...)] [WITH CHECK (...)]. Defaults: permissive, ALL, PUBLIC. 42601 `only WITH CHECK expression allowed for INSERT` for USING on INSERT, 42601 `WITH CHECK cannot be applied to SELECT or DELETE`. A policy without any condition is allowed, as in PostgreSQL: with a command that needs one, no row passes through it. A name used twice on the table is 42710 `policy "p" for table "t" already exists`. A view or index is 42809, a system table 42501.
3. TO takes role names, PUBLIC, CURRENT_ROLE, CURRENT_USER and SESSION_USER; the last three become the role of this moment. PUBLIC beside other names gives the warning `ignoring specified roles other than PUBLIC`. An unknown role is 42704.
4. ALTER POLICY changes the name, the roles, USING or WITH CHECK, and leaves what is not named. The command and the kind cannot change (a syntax error, 42601). ALTER has its own texts for a condition that the command does not take; the recorded answers settle them. DROP POLICY [IF EXISTS]; missing is 42704 `policy "p" for table "t" does not exist`. CASCADE and RESTRICT are accepted and make no difference.
5. A condition is bound with the table's columns in scope and must be bool, else 42804 `argument of POLICY must be type boolean`. Aggregates are 42803, window functions 42P20, functions that return rows 0A000. Subqueries over other tables are allowed. A parameter ($1) is 42P02. Bind it once more from the text that print.rs wrote, with an empty search path, and compare the trees apart from positions; if they differ, fail with XX000 and store nothing. Otherwise a policy could later read another table of the same name.
6. refs for CatalogWriter::add_policy: every column of the own table and every table, column, view, type and sequence that a subquery uses. Own columns count too, so DROP COLUMN says 2BP01.
7. ALTER TABLE ... ENABLE, DISABLE, FORCE and NO FORCE ROW LEVEL SECURITY. They only set the marks; policies stay. ENABLE without a policy means that nobody but the owner sees a row: say so in the doc comment, give no notice, as PostgreSQL gives none.
8. Policies live in the branch. ENABLE and CREATE POLICY look at up to 100 other live branches (one catalog read each), and when some have the same relation id without row security, give one notice: `<n> other branches have table "t" without row security`, with "at least" when they stopped early.
9. View options security_barrier and security_invoker in CREATE VIEW, CREATE OR REPLACE VIEW (options not named return to false) and ALTER VIEW SET and RESET. A value that is not bool is 22023, an unknown option 22023 `unrecognized parameter "x"`, check_option 0A000. When a view without security_invoker reads a table with row security enabled, and the view's owner bypasses it, add the notice: `view "v" shows all rows of table "t" to everyone who may read it`, with the hint `Use WITH (security_invoker = true) to apply each reader's policies.` Look through nested views.
10. grant.rs: DROP ROLE of a role that a policy on main names is 2BP01 `role "r" cannot be dropped because some objects depend on it`, detail `target of policy p on table t`. A policy on another branch may keep the number of a dropped role: numbers are never used again, so it applies to nobody. Test that.
11. Texts name tables, columns, roles and policies, never a constant of a condition.

Tests to write:
- it_policies.rs: every code and notice above; each statement inside a block, rolled back; a policy on a branch, unseen on main; ENABLE and DISABLE keep the policies; a prepared statement is bound again after ALTER POLICY (compare the catalog stamp).
- it_policies.rs: DROP COLUMN, DROP TABLE of a table that another table's policy reads, with and without CASCADE; DROP ROLE.
- prop_policies.rs (property): random bool conditions, subqueries included: create, read back, bind again, equal tree. Random CREATE, ALTER, DROP and forks against a plain list per branch.
- m15-policies.sql: 120 statements about definitions and their errors, without queries as a restricted role. Record the .slt from PostgreSQL 18 with `record` of compat/pgdiff. If none is at hand, stop and ask. Our notices of 8 and 9 stay out of it.

Check: `cargo xtask check sql --sim catalog --fuzz sql_parse`

Do not build: filters and checks on queries (M15-S3), pg_policy and what ALTER TABLE RENAME and TYPE do to policies (M15-S6), COMMENT ON POLICY (0A000), CREATE TABLE ... WITH options.

Done when: the recorded answers match, every stored condition reads back as the same tree, and nothing that a policy uses can vanish under it.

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

## M15-S3 Enforcement in the planner

- **Kind:** Build
- **Category:** Security
- **Stage:** 2
- **Runs after:** M15-S1, M13-S9

### Files

- Change: `crates/sql/src/rls/apply.rs`
- Change: `crates/sql/src/rls/check.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/exec/dml.rs`
- Change: `crates/sql/src/exec/upsert.rs`
- Change: `crates/sql/src/session/copy.rs`
- Change: `crates/sql/src/session/settings.rs`
- Add: `crates/sql/tests/it_row_security.rs`
- Add: `crates/sql/tests/it_rls_writes.rs`
- Add: `crates/sql/tests/it_rls_plans_kept.rs`
- Add: `compat/pgdiff/scripts/m15-row-security.sql`

### How

1. Walk each bound statement and find every place that reads or writes a protected table, also inside views, subqueries and policies.
2. Put the policy's filter directly above the read, inside a barrier.
3. Test each new row against the policy before any other check looks at it.
4. Follow PostgreSQL's table of which policy counts for which command.
5. Refuse any kind of statement that nobody has thought about.

### Why

This is the step that keeps one customer's rows from another. An application can forget a `WHERE`. The database must not.

### Impact

Every statement of a restricted role sees and changes only the rows its policies allow. It unblocks M15-S6. Red tier: row security. Read `apply.rs` line by line against the table in step 3 of the prompt.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S3 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2, B9 to B11, B14 and C6; docs/decisions/M15-S1.md, M12-S6.md, M12-S10.md and M13-S9.md; crates/sql/src/rls/ (policy.rs is complete), plan/logical.rs, role/check.rs (ScanCheck), session/mod.rs, session/copy.rs, exec/dml.rs, exec/upsert.rs, exec/batchinput.rs, bind/upsert.rs, txn/statement.rs; PostgreSQL 18 documentation, chapter 5.9 and the page of CREATE POLICY with its table "Policies Applied by Command Type".

Goal: Apply the right policies to every read and write of a protected table, and refuse every plan that cannot be protected.

Files:
  - Change crates/sql/src/rls/apply.rs, crates/sql/src/rls/check.rs, crates/sql/src/exec/build.rs, crates/sql/src/exec/dml.rs, crates/sql/src/exec/upsert.rs, crates/sql/src/session/copy.rs, crates/sql/src/session/settings.rs
  - Add crates/sql/tests/it_row_security.rs, crates/sql/tests/it_rls_writes.rs, crates/sql/tests/it_rls_plans_kept.rs, compat/pgdiff/scripts/m15-row-security.sql

M15-S2 (statements) and M15-S9 (optimizer) are built at the same time. Make policies in tests with tests/support/rls.rs. The barrier is an opaque box until M15-S9: right, but slow.

Build:
1. protect(plan, &mut RlsCx) walks the whole tree: joins, set operations, CTEs, subqueries in every expression, RETURNING, SET lists, VALUES, checks. Match every LogicalPlan, Plan and DdlPlan variant by name, without a catch-all arm, so that a new statement does not compile until someone decides. One that you cannot filter is 0A000 `row security does not support <statement>`.
2. The role of a Scan: the session's current role for ScanCheck::Caller and Target; the view's owner for Owner(role), as in PostgreSQL; the reader's role when the view has security_invoker, for privileges too. current_user inside a policy is always the session's role. A view with security_barrier gets a Barrier { why: View } around its body.
3. security_of decides Off, Bypassed (Scan becomes Open) or Active. Active: Scan becomes Guarded, and is replaced by Barrier { why: Policy } over Filter over Scan. The filter is: for each command below, (permissive joined by OR) AND every restrictive one. No permissive policy means false.
   - plain read: SELECT USING.
   - read under LockRows (all four strengths): UPDATE USING and SELECT USING.
   - target of UPDATE: UPDATE USING; also SELECT USING unless the Scan's check is Target, meaning that no column of the target is read.
   - target of DELETE: DELETE USING; SELECT USING as for UPDATE.
4. Checks on rows, as RowCheck, one for the permissive group and one per restrictive policy by name:
   - INSERT, NewRow: INSERT WITH CHECK; also SELECT USING when the statement reads the target: RETURNING a column, ON CONFLICT with a target, WHERE or SET.
   - UPDATE, NewRow: UPDATE WITH CHECK; also SELECT USING when it reads the target.
   - ON CONFLICT DO UPDATE: NewRow as for INSERT, for every proposed row, also for one that ends as an update; ExistingRow: UPDATE USING and SELECT USING; UpdatedRow: UPDATE WITH CHECK and SELECT USING.
5. A check that is false or null fails: 42501 `new row violates row-level security policy for table "t"`, with a restrictive one `... policy "p" for table "t"`, for ExistingRow `new row violates row-level security policy (USING expression) for table "t"`. No value in any text.
6. dml.rs: NewRow checks run after identity and defaults and before NOT NULL, CHECK, keys and foreign keys, so none of those can tell anything about a forbidden row. upsert.rs: ExistingRow runs before the statement's own WHERE and SET see that row. PostgreSQL evaluates WHERE first; keep our order, which shows less. Such statements stay out of the script and go into M15-S3.md. A conflicting row the role cannot see is still a conflict: DO NOTHING skips it, DO UPDATE is the error above.
7. Protect the policies' own subqueries with the same role, through RlsCx::enter, so a circle is 42P17. Their tables also need SELECT for that role, as in PostgreSQL. Call role::check for them.
8. Not covered, on purpose: TRUNCATE and REFERENCES (privileges only), and the lookups of unique keys, foreign keys and cascades, which always see all rows, as in PostgreSQL. Write this in the doc comment of apply.rs.
9. copy.rs: COPY t TO is a read of t, COPY (query) TO its query, COPY t FROM an Insert; all go through the one function of session/mod.rs. PostgreSQL refuses COPY FROM on a protected table; we check every row.
10. settings.rs: row_security, bool, default on, for SET, SET LOCAL and startup options.
11. A rerun at READ COMMITTED evaluates the policy again on the new snapshot: a row that moved to another tenant while we waited is not touched. SERIALIZABLE records the policy's reads through ReadView. Test both.
12. build.rs: hand the planned checks to the dml operators; each keeps its BatchRunners open for the statement. Without checks inserts must cost nothing more.

Tests to write:
- it_row_security.rs: one table-driven test with a line per cell of 3 and 4, for a permissive, a restrictive and no policy, each as: superuser, BYPASSRLS, owner, owner with FORCE, member of the owner role, plain role, role named by TO through a membership. Expected rows are written by hand.
- it_row_security.rs: self join, UNION, CTE, EXISTS, scalar subquery, view of a view, security_invoker, policy with a subquery on another protected table, a circle, a policy that is null, row_security off, an unknown DdlPlan.
- it_rls_writes.rs: moving a row to another tenant by UPDATE; INSERT ... SELECT; RETURNING; every ON CONFLICT form; a violation in the last of 5,000 rows writes nothing; COPY both ways; NOT NULL and the policy both broken: the policy's error wins.
- it_rls_plans_kept.rs: one Prepared run as role A, SET ROLE B, A again; membership granted and revoked between runs; ALTER ROLE BYPASSRLS; FORCE; the protected table only in a CTE, a view, a subquery and a policy. No run uses the old filter.
- m15-row-security.sql: 200 statements with SET ROLE, for M15-S6 to record.

Check: `cargo xtask check sql --sim txn`

Hot path: `cargo xtask bench sql_point`, before and after, without policies.

Do not build: moving filters through the barrier (M15-S9), statements (M15-S2), system tables and branch functions (M15-S6).

Done when: every cell of the table has a passing test for each kind of role, and removing the call of protect makes statements fail instead of leak.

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

## M15-S9 Barriers that the optimizer respects

- **Kind:** Build
- **Category:** Query planning
- **Stage:** 2
- **Runs after:** M15-S1

### Files

- Change: `crates/sql/src/rls/leakproof.rs`
- Change: `crates/sql/src/opt/rules.rs`
- Change: `crates/sql/src/opt/decorrelate.rs`
- Change: `crates/sql/src/opt/estimate.rs`
- Change: `crates/sql/src/opt/joinorder.rs`
- Change: `crates/sql/src/opt/choose.rs`
- Change: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/exec/indexjoin.rs`
- Change: `crates/sql/benches/row_security.rs`
- Add: `crates/sql/tests/prop_barrier.rs`
- Add: `crates/sql/tests/it_barrier_plans.rs`
- Add: `crates/sql/tests/it_leakproof.rs`

### How

1. Decide for any expression whether it could tell something about a row it was not meant to see, for example by failing.
2. Let only harmless parts of a query pass the barrier, and keep all others above it.
3. Use indexes and key lookups through the barrier, so protected tables stay fast.
4. Test the policy first in a lookup join, before the join's own condition.
5. Hide in `EXPLAIN` what the hidden rows would give away.

### Why

`WHERE 10 / score > 1` looks harmless. If it runs before the policy, a division by zero tells a stranger that a hidden row has score 0. Without care for speed, though, every query on a protected table would read all of it, and people would turn the protection off.

### Impact

Protected tables keep key lookups and index joins, and no user expression meets a hidden row. It unblocks M15-S6. Red tier: row security. Read `leakproof.rs` and the rule for `push_filter`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S9 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B9, B14 and C6; docs/decisions/M15-S1.md, M10-S7.md (the list of leakproof functions), M11-S3.md and M11-S9.md; crates/sql/src/rls/leakproof.rs, plan/logical.rs, plan/physical.rs, expr/tree.rs, expr/func.rs, types/cast.rs, all of opt/, exec/indexjoin.rs and exec/scan.rs; PostgreSQL 18 documentation, "Rules and Privileges" (leaky views, LEAKPROOF).

Goal: Optimize through a Barrier without letting any expression of the user meet a row that the policy hides.

Files:
  - Change crates/sql/src/rls/leakproof.rs, crates/sql/src/opt/rules.rs, crates/sql/src/opt/decorrelate.rs, crates/sql/src/opt/estimate.rs, crates/sql/src/opt/joinorder.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/explain.rs, crates/sql/src/exec/indexjoin.rs, crates/sql/benches/row_security.rs
  - Add crates/sql/tests/prop_barrier.rs, crates/sql/tests/it_barrier_plans.rs, crates/sql/tests/it_leakproof.rs

M15-S3 builds the barriers from policies at the same time. In your tests wrap each Scan yourself: Barrier { why: Policy } over Filter(policy) over Scan with security Guarded.

Build:
1. The law, as the doc comment of leakproof.rs: below a Barrier runs only (a) what stood there when it was made and (b) terms that may_enter. Everything else stays above.
2. may_enter(expr) -> bool: no volatile function, no subquery, no outer reference, and no leaky step whose arguments hold a column. A leaky step over constants, parameters and stable functions only, such as $1::int or 1/0, tells nothing about a row and is allowed. Leaky means: a FuncDef without leakproof, a cast that can fail, a subscript, or anything a match arm does not name. Match every Expr kind without a catch-all. Safe casts are a list: widening integers, integer to numeric without a precision, varchar and char to text, text to varchar without a length. Date to timestamp can overflow, so it is leaky; so is LIKE, as in PostgreSQL. If a flag in func.rs looks wrong, stop and report it.
3. Terms that enter are placed behind the policy's own terms in the same AND. eval() runs AND from left to right, each term only for rows still alive. No rule may reorder that list; fold may drop a true term and turn a false or null one into Empty.
4. rules.rs, each named rule once:
   - push_filter: a term moves below a Barrier only if may_enter. The rest forms one Filter directly above.
   - pull_up: a Barrier is never dissolved. Barrier over a Scan without filter is dropped; Barrier over Empty is Empty.
   - equal_sets: derived terms are ordinary terms and need may_enter. A policy's own terms derive nothing outside the barrier.
   - outer_to_inner, drop_join: a barrier only removes rows, so the right side stays unique, but a match is no longer certain.
   - prune: columns the policy needs are read but do not leave the barrier. push_limit never goes below one.
5. decorrelate.rs: subqueries inside a policy become joins inside the barrier. A dependence of the user's query stops above it and becomes a join key there.
6. choose.rs: Barrier over Filter over Scan is one base table. Its key bounds and index conditions may come from the policy's terms and from those that entered; WHERE id = 5 with a policy tenant = 7 on key (tenant, id) is one key lookup, also on the fast path that skips statistics. MIN and MAX by the first index entry only without a filter, so not here. An index answers alone only when it holds the policy's columns too.
7. IndexJoin over a barrier whose inside is Filter over Scan: allowed when the join keys compare with leakproof operators. The policy goes into guard. indexjoin.rs evaluates guard on the fetched rows before the residual; a row that fails does not exist, for Left, Semi, Anti, Mark and Single too. A barrier with a join inside is planned as an input of its own.
8. joinorder.rs: a Barrier is one input. Join terms that are leaky stay in the join above it. The runtime filter of a hash join may go to the scan: it cannot fail.
9. estimate.rs: rows of a Barrier are those of its Filter. Statistics may be used for planning.
10. explain.rs. If the plan holds a Barrier { why: Policy }, print as with COSTS OFF, and with ANALYZE give actual rows, loops, memory and spill only for steps at or above the barrier; inside it only name and conditions. Add the line "Row security hides estimates and inner counts". An estimate from common values, or "rows removed by filter", would tell what hidden rows hold. Roles that bypass have no such barrier and see everything.
11. benches/row_security.rs: key lookup, index range and a join of 3 tables, each without a policy, with tenant = constant, and with a subquery.

Tests to write:
- prop_barrier.rs (property): tables in which each hidden row holds a trap: d = 0, a text that is no number, i = the highest int4. 200 random queries per seed from support/queries.rs, with 10 / d, t::int, i + 1, LIKE and casts put into WHERE, ON, HAVING and select lists. Run over barriers, and over a copy that holds only the visible rows: equal rows and equal SQLSTATE. No query over barriers may fail where the copy does not. Again with 4 random sets of rules and enable_* off.
- prop_barrier.rs: the same with barriers taken away must fail within the default seeds, or the test is too weak.
- it_barrier_plans.rs: 40 plans as text with one sentence each: what entered, what stayed, which index is used.
- it_leakproof.rs: every function and cast of our tables is listed with its verdict; for each safe one, 1,000 random and extreme values raise no error.
- it_barrier_plans.rs: EXPLAIN and EXPLAIN ANALYZE of a guarded plan hold no number that changes when only hidden rows change, times left out.

Check: `cargo xtask check sql`

Hot path: `cargo xtask bench row_security` (save the first numbers with --save before), and `plan_time` before and after without policies.

Do not build: which policy applies (M15-S3), new operators, LEAKPROOF for functions of users (there are none).

Done when: no seed finds a difference to the copy, and a key lookup on a protected table still reads one key.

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

## M15-S4 Branch diff

- **Kind:** Build
- **Category:** Storage and SQL code
- **Stage:** 2
- **Runs after:** M15-S1

### Files

- Change: `crates/engine/src/branch/changes.rs`
- Change: `crates/sql/src/merge/diff.rs`
- Change: `crates/sql/src/merge/base.rs`
- Change: `crates/sql/src/merge/schema.rs`
- Add: `crates/engine/tests/prop_changes.rs`
- Add: `crates/engine/tests/it_changes_cost.rs`
- Add: `crates/sql/tests/it_diff.rs`
- Add: `crates/sql/tests/it_schema_compare.rs`
- Add: `crates/sql/tests/prop_lineage.rs`

### How

1. Find the last state that both branches share.
2. Read only the rows that one side wrote after that state. Files that both share are not opened.
3. Look up the same keys in the shared state and on the other side.
4. Compare tables, indexes, constraints and policies by what they say, not by their internal numbers.
5. If no safe shared state exists, say so instead of taking a wrong one.

### Why

A branch of a large database may have changed ten rows. Finding them must cost ten rows and not a pass over everything. And if the starting point is wrong, a merge could bring back what someone has already undone.

### Impact

Two branches can be compared in time that depends on what the source changed. It unblocks M15-S6. Red tier: a wrong base makes a merge lose work without an error. Read `base.rs` and its property test.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S4 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B1, B5 to B7, B9 and B14; docs/catalog.md; docs/decisions/M15-S1.md, M07-S9.md; crates/engine/src/branch/ (start with the doc comment of mod.rs), snapshot.rs and iter/; crates/sql/src/merge/, catalog/lookup.rs, catalog/info.rs, parse/print.rs.

Goal: Find the common state of two branches, stream the rows changed since, and list what differs in their schemas.

Files:
  - Change crates/engine/src/branch/changes.rs, crates/sql/src/merge/diff.rs, crates/sql/src/merge/base.rs, crates/sql/src/merge/schema.rs
  - Add crates/engine/tests/prop_changes.rs, crates/engine/tests/it_changes_cost.rs, crates/sql/tests/it_diff.rs, crates/sql/tests/it_schema_compare.rs, crates/sql/tests/prop_lineage.rs

Build:
1. changes.rs, Snapshot::chain() -> Vec<(BranchId, Seq)>: the branch and all ancestors, nearest first, each with the highest seq this snapshot sees there. Walk the records: sources() leaves out a branch without rows.
2. Snapshot::at_ancestor(branch, seq) -> Result<Snapshot>: the state of an ancestor in the chain, also of a dropped one. seq may be at most the chain's own and must be a fork point of a child of that branch or a cap of a live snapshot, because only those versions survive compaction; else NotFound "snapshot". Check and enter it in the live list in one step under the view mutex, or the versions could go in between.
3. Snapshot::changes_from(base, table, columns) -> Result<ChangeScan>: for each branch of self's chain, low is the base's seq there, or 0 when the base does not have it. A key counts when some version has low < seq <= cap. Where the base has a branch that self lacks (it came in by a merge), or a higher seq of one, the keys written there count too. Return each key once, in key order, with the row self shows or none. Use the streams of fast_forward, one Relabel per branch, and MergeCursor. Skip a segment when may_hold says no or its highest seq for that branch is at or below low; skip a block by the seqs in its header. Rows under older schema versions show ColumnDef.missing.
4. Doc comment: a branch's own rows lie together and are cheap; finding what a busy parent wrote after the fork may scan its table. Counter: branch_changes_blocks_total.
5. base.rs. known(snapshot) maps branch to seq: the chain joined with the rows of table 66 at that snapshot, the higher value for each branch. shared(a, b): for branches in both, the lower value. The base is the entry of shared with the highest seq: open it with at_ancestor on the side whose chain has it, else Engine::snapshot_at. Then check that known(base) reaches every entry of shared.
   If not, or without a snapshot: 55000 `branches "a" and "b" were merged before and no common state is kept`, hint `Make a new branch from the target and merge into that.` Never fall back to an older base: a change that was merged and then undone would come back silently.
6. base::notes(ours, theirs) -> Vec<WriteOp>: puts into table 66 for every branch where known(theirs) is higher than known(ours). M15-S5 writes them. base::forward_notes(source, target): the same for the branches in front of the target in the source's chain (M15-S6). A bad row in 66 is Corrupt "merge note".
7. schema.rs, compare(base, ours, theirs) -> Compared { tables, changes }. Objects: schemas, tables, views, indexes, constraints, sequence definitions, policies, row security marks, owners, grants. Pair by relation id first (table ids are unique over all branches), then by schema and name. Each object gets a definition as text from print.rs: names only, no ids, storage, version or stamp, because two branches may give one next_object number to different things. A SchemaChange exists where the texts differ, changed_on target, source or both; the same change on both sides is none.
   A registered catalog table (20 to 69) that this code does not know is NotSupported naming its id. M15-S6 adds 40 to 43.
8. TableMatch { name, base, ours, theirs, columns, mode }. columns pairs by ColumnId when both sides have the same storage, else by name and type. Both need an equal key, and every column of theirs a partner of the same type in ours; ours may have more. Else mode is Impossible(reason naming the column).
   mode Changes: all three have the same storage id. mode Full: one has other storage (TRUNCATE, or a table made on both branches); walk ordered scans of all together.
9. diff.rs, RowChanges(cx, table, Which { Theirs, Either }), a ChangeSource. Changes: take up to 1,024 keys from theirs.changes_from(base), get_many from base and ours. Either also merges ours.changes_from(base) by key. Leave out a key when no asked side differs from the base. Compare images bit by bit over the paired columns, in the order of ours.
10. One MemGrant per diff, batches cut by bytes too. Check cancel per batch. Engine errors pass through.

Tests to write:
- prop_changes.rs (property): random trees of up to 12 branches, small and bulk commits, deletes, fast-forwards, flushes, compaction. For random pairs changes_from names every key in which two full copies differ, with the right row; at_ancestor equals the model's copy, and refuses every seq that is not kept.
- it_changes_cost.rs: 200,000 rows on MAIN in 20 segments, 10 changed on a child: at most 20 data blocks are read. After full compaction the same.
- prop_lineage.rs (property): random forks, merges (notes only) and fast-forwards of up to 10 branches, against a model that keeps the set of commits each state holds. The base found is a state both hold and no such state holds more, or it is refused.
- it_diff.rs: insert, update, delete, a value changed and changed back, no primary key, TRUNCATE on one side, a column added on the target, a dropped parent, siblings, 0 rows, a row of 5 MB.
- it_schema_compare.rs: every kind of object made, dropped and changed on one side, on both alike, on both differently.

Check: `cargo xtask check engine sql --sim branches`

Do not build: decisions and writing (M15-S5), SQL functions and row security on images (M15-S6).

Done when: both property tests pass on all seeds, and a small change in a large table is found without reading the table.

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

## M15-S5 Three-way merge

- **Kind:** Build
- **Category:** SQL code
- **Stage:** 2
- **Runs after:** M15-S1

### Files

- Change: `crates/sql/src/merge/threeway.rs`
- Change: `crates/sql/src/merge/conflict.rs`
- Change: `crates/sql/src/merge/verify.rs`
- Change: `crates/sql/src/merge/apply.rs`
- Change: `crates/sql/src/constraint/sequence.rs`
- Change: `crates/sql/benches/branch_merge.rs`
- Add: `docs/branch-merge.md`
- Add: `crates/sql/tests/prop_threeway.rs`
- Add: `crates/sql/tests/it_merge_verify.rs`
- Add: `crates/sql/tests/it_merge_choices.rs`
- Add: `crates/sql/tests/it_merge_sequences.rs`
- Add: `fuzz/corpus/merge_choices/`

### How

1. For each row the source changed, look at three versions: the shared one, the target's and the source's.
2. Take the source's version only if the target still has the shared one. If both changed it alike, there is nothing to do. Anything else is a conflict.
3. Check the result as a whole: unique keys, foreign keys and checks, with the target's own new rows.
4. If any conflict is left, write nothing and return the list.
5. Accept answers to conflicts from the caller, each tied to exactly the versions the caller saw.

### Why

Two people worked on the same data. The database can join work that does not touch. Where it does touch, only a person knows which version is right.

### Impact

A branch can be merged into a target that has moved on, all or nothing. It unblocks M15-S6 and M15-S8. Red tier: it writes and deletes many rows at once. Read the decision table and `verify.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S5 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B2, B5, B7 to B10, B14 and C6; docs/catalog.md; docs/decisions/M15-S1.md, M11-S7.md, M11-S8.md, M11-S11.md, M12-S2.md and M12-S10.md; crates/sql/src/merge/ (types from M15-S1), exec/changes.rs, exec/spill.rs, index/maintain.rs, index/lookup.rs, constraint/, types/json.rs, types/text_io.rs, txn/writeset.rs.

Goal: Decide row by row what a merge does, check that the result keeps every rule of the target, and hand it over as one commit. ours is the target, theirs the source.

Files:
  - Change crates/sql/src/merge/threeway.rs, crates/sql/src/merge/conflict.rs, crates/sql/src/merge/verify.rs, crates/sql/src/merge/apply.rs, crates/sql/src/constraint/sequence.rs, crates/sql/benches/branch_merge.rs
  - Add docs/branch-merge.md, crates/sql/tests/prop_threeway.rs, crates/sql/tests/it_merge_verify.rs, crates/sql/tests/it_merge_choices.rs, crates/sql/tests/it_merge_sequences.rs, fuzz/corpus/merge_choices/

M15-S4 builds the real ChangeSource at the same time. In tests use one over lists, and a real engine as target.

Build:
1. threeway.rs, decide(base, ours, theirs), pure, by rows and never by columns, first line that fits:
   theirs equals base: Nothing. ours equals theirs: Nothing. ours equals base: Take theirs. Else Conflict: "changed on both sides", "added on both sides" (no base), "deleted on target, changed on source", "changed on target, deleted on source".
   Equal means bit for bit over the paired columns. Different columns changed on each side is a conflict too: joining them would make a row nobody wrote.
2. A row to take is mapped to the target's columns. A column only the target has keeps its value, or gets its default in a new row (0A000 when that is volatile). Collect all in a StatementChanges under one MemGrant; it spills.
3. A SchemaChange made on the source, or on both sides differently, is a conflict without a key; with the definitions as images and a reason that says to make the same change on the target first. A change made only on the target is none. A table with mode Impossible is a conflict only when theirs changed rows in it.
4. verify.rs, over the target with the changes on top:
   - NOT NULL and CHECK of each new row, as the target has them now.
   - unique: the entries of maintain::entries; a value that a row outside the merge or a second merged row holds.
   - foreign keys, both directions: a new child without a parent, a removed parent with a child left. Every action counts as NO ACTION: CASCADE would delete a child that the target added after the fork, which nobody asked for. Search by index, else by one scan per table with the keys in a set.
   Each is a conflict "unique index i", "check c", "foreign key c" or "null in column a" on the merged row, one per row; ours shows the row it collides with.
5. conflict.rs. Images as JSON objects by column name: finite numbers and bool as JSON, all else as text in the type's own format. A hidden key is null. token: 32 hexadecimal digits, two XXH64 with fixed seeds over table name, key and the three images. It names the row and proves that the caller saw these versions.
6. Choices, a JSON array of { "token": "...", "take": "ours" | "theirs" } or { "token": "...", "row": { ... } }, at most sql.max_statement_bytes, parsed without recursion. ours leaves this change out. theirs is for conflicts of decide only. row gives every column of the target, read by types/text_io.rs, with the same key. A schema conflict takes only ours: keep the target's form, leave out rows that cannot be mapped. Unknown field, double token, missing column: 22023 naming the entry's number.
7. A token that fits no conflict of this run means that a row has changed since: 55000 `<n> choices do not match any conflict`, and nothing is written. After choices, verify the whole result again. Only an empty list goes on.
8. apply.rs, run(&MergeCx) -> Result<Outcome>. With conflicts: a RowStore of ConflictRow, sorted by table and key, and no write. Without: deletes first, then puts, index entries through maintain::entries, all into cx.sink; base::notes for table 66; and the source's new rows of tables 17 and 18 (from changes_from) as they are, so a run's history survives a drop of the source. Tables 15, 26, 54 and 55 are not copied. Check cancel per batch. The caller commits; an error leaves only sequence gaps.
9. Sequences, before the first write to the sink: for each one that both sides have, Sequences::raise(branch, id, last) moves the target's last value forward to the source's, never back, in a commit of its own as nextval does, and drops the block kept in memory. A failed merge then skips numbers, which is allowed. CYCLE sequences are left alone. Rows with serial keys added on both branches have equal numbers and are conflicts.
10. docs/branch-merge.md, for users: what moves and what stays behind, the decision table, sequences and uuid keys, schema changes step by step, merging twice, answering conflicts, fast-forward or merge. Each rule once, with SQL.

Tests to write:
- prop_threeway.rs (property): random small tables on three sides against a version in the test that lists all rows. Swapping the sides gives the same conflicts, swapped.
- it_merge_verify.rs: each rule of 4 broken by rows that are fine on their own branch: one email on two new rows, a child added while its parent went, CASCADE, SET NULL, a self reference, a circle, a CHECK added on the target, two unique values swapped (no conflict).
- it_merge_choices.rs: each choice for each reason; a stale token; a choice that makes a new conflict; bad JSON; 10,000 conflicts in 1 MB.
- it_merge_sequences.rs: both directions, bounds, CYCLE, a kept block, nextval beside a merge.
- fuzz corpus: 30 choices, valid and broken.

Check: `cargo xtask check sql --fuzz merge_choices --sim sequence`

Hot path: `cargo xtask bench branch_merge` (10,000 changed rows into 1 million, with 2 indexes and a foreign key). Save the first numbers.

Do not build: base and changes (M15-S4), locks, privileges, commit and SQL function (M15-S6), schema changes, automatic choices.

Done when: no merge writes while a conflict is left, and every rule of docs/branch-merge.md has a test.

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

## M15-S6 SQL functions and wiring

- **Kind:** Build
- **Category:** Wiring
- **Stage:** 3
- **Runs after:** M15-S2, M15-S3, M15-S9, M15-S4, M15-S5, M13-S2, M13-S3, M13-S10

### Files

- Change: `crates/sql/src/mergefn.rs`
- Change: `crates/sql/src/branchfn.rs`
- Change: `crates/sql/src/session/mod.rs`
- Change: `crates/sql/src/rls/check.rs`
- Change: `crates/sql/src/merge/schema.rs`
- Change: `crates/sql/src/syscat/class.rs`
- Change: `crates/sql/src/syscat/constraints.rs`
- Change: `crates/sql/src/syscat/stats.rs`
- Change: `crates/sql/src/syscat/functions.rs`
- Change: `crates/sql/src/ddl/alter.rs`
- Change: `crates/sql/src/domain/runs.rs`
- Add: `crates/sql/tests/it_branch_diff.rs`
- Add: `crates/sql/tests/it_branch_merge.rs`
- Add: `crates/sql/tests/it_rls_catalog.rs`
- Add: `crates/sql/tests/it_rls_alter.rs`
- Add: `crates/sql/tests/slt/m15-row-security.slt`

### How

1. Offer the comparison and the merge as SQL functions that any client can call.
2. Hold the right locks, so nothing moves under a merge, and readers go on.
3. Show each user of a diff only the versions of a row that this user could read on that branch.
4. Fill PostgreSQL's system tables for policies, and hide statistics of protected tables.
5. Keep policies right when columns are renamed or change type, and leave a note when a branch is fast-forwarded.

### Why

The parts work alone. This slice connects them, and connections are where a diff could show rows that a query would have hidden.

### Impact

`branch_diff` and `branch_merge` work from psql, and tools see policies as in PostgreSQL. It unblocks M15-S7 and M15-S8. Red tier: row security on a new way out, and a function that rewrites many rows.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S6 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A2, B7 to B12, B14, B22 and C6; docs/branch-merge.md; in docs/decisions/ the M15 files, M12-S8.md, M12-S10.md and M13-S10.md; crates/sql/src/mergefn.rs, branchfn.rs, merge/, rls/, session/mod.rs, txn/, role/check.rs, and the files below; PostgreSQL 18 documentation, the pages of pg_policy and pg_policies.

Goal: Diff and merge from SQL with the right locks and rights, and row security in diffs, system tables and ALTER TABLE.

Files:
  - Change crates/sql/src/mergefn.rs, crates/sql/src/branchfn.rs, crates/sql/src/session/mod.rs, crates/sql/src/rls/check.rs, crates/sql/src/merge/schema.rs
  - Change crates/sql/src/syscat/class.rs, crates/sql/src/syscat/constraints.rs, crates/sql/src/syscat/stats.rs, crates/sql/src/syscat/functions.rs, crates/sql/src/ddl/alter.rs, crates/sql/src/domain/runs.rs
  - Add crates/sql/tests/it_branch_diff.rs, crates/sql/tests/it_branch_merge.rs, crates/sql/tests/it_rls_catalog.rs, crates/sql/tests/it_rls_alter.rs, crates/sql/tests/slt/m15-row-security.slt

This slice uses M13's current_user, current_setting, pg_get_expr, ALTER TABLE and run_changes. If one is still a stub, stop and name it.

Build:
1. All three functions need experimental.branch_merge and experimental.branches, else NotSupported naming the switch. An unknown branch is 3D000. Arguments are (target, source), as in branch_fast_forward.
2. branch_diff(target, source [, "table" text [, both_sides bool]]), a table in FROM: table_name, change (insert, update, delete, seen from the source), key, base, ours, theirs (all jsonb), conflict bool. Without a table: all that the role may SELECT on both branches, and a notice says how many were left out. A named one without the right: 42501. both_sides also shows what only the target changed, which can cost a scan.
3. branch_schema_diff(target, source): object_type, name, changed_on, base, ours, theirs as text, from Compared. schema.rs gets tables 40 to 43 (types with the stored number of each label, comments).
4. Row security in branch_diff. When security_of is Active for the role on either branch, test every image by itself: ours with the SELECT policies of the target at the target's snapshot, theirs with those of the source, base with both. A hidden image becomes null; key, change and conflict are worked out from what is left, and a row without a visible image goes. A base image that lacks a column of the policy is hidden. rls/check.rs: visible(relation, role, batch, cx), through BatchRunner.
5. branch_merge(target, source [, choices jsonb]): allowed only as the single call of a SELECT outside a block, else 25001. Columns: status ("merged" or "conflict"), table_name, key, base, ours, theirs, reason, token, changes int8. One row "merged" with the number of changed rows, or one per conflict and nothing written.
6. The order inside branch_merge:
   (a) Merging a branch into its own descendant is 55000, hint: merge into a new branch from the source. Same branch: 22023.
   (b) Locks: Whole on the source branch without waiting, else 55006 `branch "s" has open transactions`; Intent on the target branch; Whole on the target's catalog (table 20).
   (c) Find the base, compare schemas, and ask each table's source for a first batch to see which tables changed.
   (d) Take Whole on those tables of the target and AllShare on the tables tied to them by foreign keys, in order of id. Their writers wait, readers do not. Only now take the target's snapshot.
   (e) Run merge::apply with the session on the target branch, commit as any statement does, with the session's actor, run and idempotency key, and put the session's branch back, also after an error. A Conflict at commit repeats from (d), at most sql.statement_retries times.
7. Rights for a merge: superusers, or a role with SELECT on both branches and INSERT, UPDATE and DELETE on the target for each table in (d). Row security Active for the role on such a table, on either branch: 42501 `row security is active for table "t"`, before any conflict is shown.
8. branchfn.rs, fast-forward: take Whole on both branches without waiting (55006), commit base::forward_notes on the source, then Engine::fast_forward carries them to the target. Do this whatever the switch says. A note without the fast-forward is harmless.
9. runs.rs: fill visible(relation, key) for run_changes(run). Where security_of is Active, a change is listed only if the row with that key exists now and passes the role's SELECT policies. The notice about rows left out appears whenever the role reads such a table this way, hidden rows or not.
10. System tables. class.rs: relrowsecurity, relforcerowsecurity, reloptions of views. constraints.rs: pg_policy (polcmd r, a, w, d or *, 0 for PUBLIC, conditions as stored text for pg_get_expr) and pg_policies. stats.rs: pg_stats has no row for a table where security_of is Active for the role. functions.rs: row_security_active(name or oid).
11. ddl/alter.rs. RENAME COLUMN: rewrite the name in the table's own policies as for checks. Renaming a column or table that another table's policy uses, or SET SCHEMA of it: 0A000 with the hint to drop and create the policy again. A type change of a column in any policy: 0A000 `cannot alter type of a column used in a policy definition`.
12. Record m15-row-security.slt from scripts/m15-row-security.sql with PostgreSQL 18; if none is at hand, stop and ask. An answer of ours that differs is a fault: stop and name its slice.

Tests to write:
- it_branch_diff.rs: every change, as superuser and as two tenants; a row that moved between tenants is a delete for one and an insert for the other; different policies on the two branches; LIMIT.
- it_branch_merge.rs: a merge beside writers and readers; the refusals of 6 and 7; a fast-forward, an undo on the target, then a merge of the same source: refused; two merges at once; choices; an idempotency key twice; run_changes on the target lists the source's run after its drop; the migration on the target first, then the merge.
- it_rls_catalog.rs: both policy tables for 20 policies against rows noted from PostgreSQL; pg_stats per role. it_rls_alter.rs: each case of 11, also rolled back.

Check: `cargo xtask check sql server --sim catalog,txn`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: schema changes in a merge, a way to keep old merge bases, sys views (M16), attacks and model tests (M15-S7, M15-S8).

Done when: psql can compare and merge two branches, no diff shows a row that a SELECT on that branch would hide, and the recorded answers match.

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

## M15-S7 Try to get around row security

- **Kind:** Build
- **Category:** Tests
- **Stage:** 4
- **Runs after:** M15-S6

### Files

- Add: `docs/row-security.md`
- Add: `crates/sql/tests/it_rls_attacks.rs`
- Add: `crates/sql/tests/prop_rls_copy.rs`
- Add: `crates/sql/tests/it_rls_branches.rs`
- Add: `crates/server/tests/it_rls_wire.rs`

### How

1. Think like a tenant who wants the neighbour's rows, and write each idea down as a test.
2. Generate random statements, and compare each answer with the same statement on a copy that holds only the visible rows.
3. Do the same through a real connection, with prepared statements, cursors and `COPY`.
4. Plant holes on purpose and see that the tests find them.
5. Write down plainly what row security does not hide.

### Why

The code was written by someone who wanted it to work. Holes are found by someone who wants it to fail.

### Impact

The feature row "Row-level security" has a proof that runs in every build, and users can read its limits. M17 relies on it. Red tier: read `docs/row-security.md` and the list of attacks, and ask yourself what is missing.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S7 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A4, B9 to B12, B14 and C6; DATABASE_SPEC.md 5, row "Row-level security" (done when: "Cannot be bypassed through views or indexes"); docs/decisions/M15-S2.md, M15-S3.md, M15-S6.md and M15-S9.md; crates/sql/src/rls/, mergefn.rs, opt/explain.rs, syscat/; crates/sql/tests/support/queries.rs and support/rls.rs; crates/server/tests/it_session.rs (its small client); PostgreSQL 18 documentation, chapter 5.9.

Goal: Try to read, change or learn about rows that a policy hides. This slice is tests and one document; it changes no product code.

Files:
  - Add docs/row-security.md, crates/sql/tests/it_rls_attacks.rs, crates/sql/tests/prop_rls_copy.rs, crates/sql/tests/it_rls_branches.rs, crates/server/tests/it_rls_wire.rs

Build:
1. The scene, in it_rls_attacks.rs: tenants anna and ben, a table doc (id, tenant, body, score, owner_note) with an index on each column, a unique one on body, a child table, a parent table, a sequence, a policy tenant = current_user, and a second table whose policy asks a membership table. Each of ben's values holds the marker text ZQX7 or a number found nowhere else. After every attack as anna: no output, column name, notice, error text, detail or hint holds a marker, and ben's rows are as before.
2. Attacks on reading, at least 60: division, casts, overflow, LIKE with a bad escape, regular expressions and JSON functions in WHERE, ON, HAVING, ORDER BY, CASE, FILTER, GROUP BY, window frames and LIMIT; the same through views, nested views, CTEs with and without MATERIALIZED, LATERAL, set operations, EXISTS, NOT IN and scalar subqueries; IS NOT DISTINCT FROM; whole-row values; every index alone (enable_seqscan off), index-only reads, MIN and MAX, index joins from a table that anna fills; count(*) without columns; FOR UPDATE with SKIP LOCKED and NOWAIT; random(), and plans with rules switched off one by one.
3. Attacks on writing: INSERT, UPDATE and COPY for ben; moving a row to ben and back; each ON CONFLICT form on ben's keys; RETURNING OLD and NEW; UPDATE FROM and DELETE USING; cascades from a parent anna owns; TRUNCATE without the right; SET ROLE to a role she is not in; ALTER, DROP and CREATE POLICY; DISABLE ROW LEVEL SECURITY; a view, an index and a foreign key of her own over doc.
4. Attacks on the side: EXPLAIN, EXPLAIN ANALYZE, FORMAT JSON; pg_stats, pg_stat_user_tables, pg_policies, pg_class, information_schema, pg_stat_activity, sys tables, pg_locks, pg_cursors, pg_prepared_statements; run_changes; SET row_security = off; lowering work_mem so that everything spills.
5. it_rls_branches.rs: branch_diff in both directions with each filter; tokens and conflict rows of branch_merge; a branch made before ENABLE ROW LEVEL SECURITY (it does show ben's rows there: assert it and document it); a policy dropped on a branch, then merged and fast-forwarded: the target keeps its own, or takes the change only as docs/branch-merge.md says; a reader with SET branch.
6. it_rls_wire.rs, through a real connection: a prepared statement used before and after SET ROLE, after GRANT of a membership and after ALTER POLICY; a pool that goes from anna to ben with DISCARD ALL and without; a cursor opened as one role and read as another; a pipeline that changes role in the middle; binary results; COPY both ways; a cancelled statement; error fields D, H, s, t, c, n.
7. prop_rls_copy.rs: random tables, random policies (permissive, restrictive, by command, by role, with subqueries), random statements from support/queries.rs plus INSERT, UPDATE, DELETE and ON CONFLICT. Run each as the restricted role on the protected table, and as superuser on a copy that holds only the rows the policy shows; for the policy use a slow second version in the test. Equal rows, equal counts, equal SQLSTATE, and afterwards the visible rows are equal and the hidden ones untouched. 42501 from a check, and 23505 or 23503 caused by a hidden row, are worked out by the test and expected.
8. Planted holes, each on a scratch copy of the function under cfg(test) or by a hand-built plan, never left in the product: the barrier dropped; the policy placed behind the user's term; the guard of an index join ignored; checks run after the unique check; one permissive policy joined by AND. The tests above must find every one. Write in M15-S7.md which test found which hole.
9. docs/row-security.md, for users: how policies combine, with an example for tenants that uses current_setting and one that uses roles; who bypasses them; views and security_invoker; branches made earlier; prepared statements and pools; speed advice (put the tenant first in the key). Then "What it does not hide": that a unique value or a referenced key exists (23505, 23503, ON CONFLICT DO NOTHING); how long a statement takes; the size of tables in pg_class and pg_relation_size; gaps in sequences; names of tables, columns and policies; anything from an owner, a superuser, a backup or the files. State each as a fact with a test beside it where one is possible, and give no advice that is not tested.
10. If an attack works, that is the result: keep the failing test, mark it #[ignore = "open hole, see M15-S7.md"], describe it with the file at fault, stop and report it first in your answer. Do not repair product code here.

Tests to write:
- everything in 1 to 8. prop_rls_copy.rs runs 200 statements per seed.

Check: `cargo xtask check sql server`

Do not build: repairs, timing defences, policies for system tables, a comparison with other databases.

Done when: every planted hole is found, no attack works or each one that does is reported, and every sentence under "What it does not hide" is true today.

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

## M15-S8 Merge against a model

- **Kind:** Build
- **Category:** Tests
- **Stage:** 4
- **Runs after:** M15-S6

### Files

- Add: `crates/sql/tests/support/merge_model.rs`
- Add: `crates/sql/tests/model_merge.rs`
- Add: `crates/sql/tests/crash_merge.rs`
- Add: `crates/sql/tests/mem_merge.rs`

### How

1. Write a second, very simple merge that keeps a full copy of the data for every branch.
2. Make random changes on several branches, merge them, and compare with the simple version.
3. Cut the power at random moments of a merge and look at what is left.
4. Merge a change that is far larger than memory.
5. Break the rules on purpose and see that the model notices.

### Why

A merge that loses one row in ten thousand looks perfect in every example. Only a large number of random histories, judged by something that shares no code with it, can show that it does not.

### Impact

"Merge conflicts are reported, never guessed" has a proof that runs in every build and at length every night. M17 relies on it. Amber tier: tests only, but read what the model takes for granted.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M15-S8 of docs/development-plan/M15-row-security-merge.md.

Read first: docs/development-plan/00-contracts.md A3 to A5, B2, B7, B10, B14 and C6; DATABASE_SPEC.md 5 (Agents: "Merge conflicts are reported, never guessed") and 10; docs/branch-merge.md; docs/decisions/M15-S4.md, M15-S5.md and M15-S6.md; crates/sql/src/mergefn.rs and merge/ (interfaces only: the model must not copy their logic); crates/sql/tests/model_txn.rs, crash_txn.rs and mem_txn.rs as patterns; crates/testkit/src/seeds.rs and alloc.rs.

Goal: Judge the merge with a model that shares no idea with it, under random histories, crashes and little memory. This slice is tests only.

Files:
  - Add crates/sql/tests/support/merge_model.rs, crates/sql/tests/model_merge.rs, crates/sql/tests/crash_merge.rs, crates/sql/tests/mem_merge.rs

Build:
1. merge_model.rs. Each branch is a full copy: BTreeMap per table from key to row, plus the set of all changes it contains, each change being (number, table, key, new row or delete), numbered over the whole run. A fork copies both. A merge joins the sets. The model's base of two branches is the intersection of their sets. When the change sets have been merged before in a way for which docs/branch-merge.md allows a refusal, the model accepts "refused" or the right answer, never another one.
2. The rule for one row, written in the model as a list of questions about sets and not as a comparison of three values: did the source change this key outside the base, did the target, are the results equal? A row whose value went back to the base's value counts as unchanged. Unique, foreign key and check rules are tested by looking at every row of the result.
3. Four tables: an int key with two columns and a unique one; a composite key; a child with a foreign key ON DELETE CASCADE, that also refers to itself; a table without a primary key (rows are told apart by a unique text). Few different keys and values, so that conflicts are common. Print the shares of merged, conflict and refused per run; each must be at least 10% over the default seeds.
4. Steps: INSERT, UPDATE, DELETE, TRUNCATE, on up to 6 branches and MAIN, single and in blocks; create and drop of branches, also from branches; merge in every direction, without choices, with random choices, with stale choices; fast-forward; ADD COLUMN on one side or on both; CREATE INDEX and ADD CHECK on one side; flush, compact_all, clean_up, reopen.
5. After every merge: the list of conflicts equals the model's (table, key, reason, images); when there is one, the target is byte for byte as before; when there is none, every table equals the model, every index equals its table, no constraint is broken, and the source has not changed. branch_diff before the merge names the same rows.

Tests to write:
- model_merge.rs (model), 200 seeds of 60 steps: as above, through Session and SQL only.
- model_merge.rs: in a third of the runs other sessions as Sim tasks write to the target and read from it while the merge runs. No change of theirs is lost, readers never wait, and the merge ends or reports 40001 or 55P03.
- model_merge.rs: planted faults, each on a hand-made input to merge::threeway::decide or the model, never left in the product: a conflict taken as theirs; the fork used as base after an earlier merge; cascades allowed to run. Each must be found within the default seeds.
- crash_merge.rs, suite "merge": merges of 1 to 20,000 rows, small and through the bulk path, beside commits on other branches; power cut after a random number of disk calls, up to 4 times in a row; also sync_error_rate and disk_full_at. After reopening the target has the whole merge or nothing; the note in table 66 is there exactly when the rows are; an acknowledged merge is there; a repeated call after a lost answer says that the branches were merged before when it had worked, and merges when it had not; sequences never go back.
- mem_merge.rs (memory): 1 million rows of 100 bytes on MAIN, 300,000 changed on a branch, two indexes, a foreign key, memory.total_bytes = 64 MB: the merge ends, the heap stays inside what is reserved plus 8 MB, tmp/ is empty after. 200,000 conflicts under the same limit are all returned. If it takes over 60 seconds, mark it slow.
- mem_merge.rs: BudgetLine::Query is back at its start after a merge, a refused one, a cancelled one and an error.
- A failure prints the seed, the steps cut down to the shortest list that still fails, and both results.

Check: `cargo xtask check sql --sim merge`, then `cargo xtask sim merge --seeds 5000` and `cargo xtask mem64 mem_merge`

Do not build: repairs in product code. If the model finds a fault, keep the seed as a failing test, stop, and name the file and the slice. If you find that the model is wrong, say why before you change it.

Done when: 200 model seeds and 5,000 crash seeds pass, every planted fault is found, and the merge of 300,000 rows ends inside 64 MB.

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

After every slice has merged, the owner does these by hand, from the repository root. Start a server as in M12-S9 with this `~/try15/data/config.toml`: `[experimental]`, then `server = true`, `branches = true`, `row_security = true`, `branch_merge = true` on lines of their own. Window P is psql as `postgres`.

- **All tests:** `cargo xtask check base engine sql server --sim merge,catalog,txn --fuzz merge_choices,catalog_row`. The last line is `CHECK PASSED`. Then leave `cargo xtask sim merge --seeds 20000` running. No failure.
- **Two tenants:** in P: `CREATE TABLE doc (id int PRIMARY KEY, tenant text NOT NULL, body text, score int); INSERT INTO doc VALUES (1, 'anna', 'tea', 5), (2, 'ben', 'secret', 0), (3, 'anna', 'milk', 2); CREATE ROLE anna LOGIN PASSWORD 'anna-pass-1'; CREATE ROLE ben LOGIN PASSWORD 'ben-pass-1'; GRANT SELECT, INSERT, UPDATE, DELETE ON doc TO anna, ben; ALTER TABLE doc ENABLE ROW LEVEL SECURITY; CREATE POLICY own ON doc USING (tenant = current_user);`. Open windows A as `anna` and B as `ben`. `SELECT * FROM doc;` shows rows 1 and 3 in A and row 2 in B. `\d doc` lists the policy.
- **Try to peek and to plant:** in A, `SELECT id FROM doc WHERE 10 / score > 0;` gives two rows. The same in P fails with `division by zero`, so the hidden row would have given itself away. In A, `UPDATE doc SET body = 'x' WHERE id = 2;` says `UPDATE 0`, `INSERT INTO doc VALUES (4, 'ben', 'x', 1);` and `UPDATE doc SET tenant = 'ben' WHERE id = 1;` say `new row violates row-level security policy for table "doc"`. `EXPLAIN ANALYZE SELECT * FROM doc;` shows no estimate and no count of hidden rows.
- **Through a view:** in P, `CREATE VIEW all_doc AS SELECT * FROM doc; GRANT SELECT ON all_doc TO anna;`. A notice warns that this view shows all rows, and in A it does, as in PostgreSQL. Then `ALTER VIEW all_doc SET (security_invoker = true);`, and A sees two rows again.
- **Merge without a conflict:** in P, `SELECT branch_create('trial', 'main');`. In a window on `postgres@trial`: `UPDATE doc SET body = 'green tea' WHERE id = 1;` and close it. In P: `UPDATE doc SET body = 'oat milk' WHERE id = 3;`, then `SELECT * FROM branch_diff('main', 'trial');` shows only row 1. `SELECT * FROM branch_merge('main', 'trial');` says `merged` with 1 change, and `doc` holds both new texts. The same call again is refused, because the branches were merged before.
- **Merge with a conflict:** make a branch `trial2` and change row 1 there and, differently, on main. `branch_merge` returns one row with status `conflict` and all three versions, and main is unchanged. Call it again with `'[{"token": "<the token>", "take": "theirs"}]'` as third argument: `merged`, and the text of the branch is there. Do it once more with a new branch, but change row 1 on main between the two calls: the old token is refused.
- **Pull the plug:** `CREATE TABLE big (id int PRIMARY KEY, n int); INSERT INTO big SELECT g, 0 FROM generate_series(1, 500000) g;`, make a branch, `UPDATE big SET n = 1;` there, change one row of `doc` on main, start the merge and `pkill -9 offshootdb` while it runs. Start the server again. `SELECT n, count(*) FROM big GROUP BY n;` shows one line, not two.
- **Off means off:** set `row_security = false` in `config.toml` and start the server. It must refuse and name `experimental.row_security`. It must not open with the policies ignored.
- **Break it on purpose:** on a scratch branch, take the call of `rls::apply::protect` out of `crates/sql/src/session/mod.rs`. Every statement on `doc` must now fail for anna with an internal error, and none may show ben's row. Put it back, and let `decide` in `crates/sql/src/merge/threeway.rs` take the source's row when both sides changed. `cargo xtask check sql --sim merge` must end with `CHECK FAILED` and a seed. If either is not caught, stop: do not start M17. Throw the branch away.
