# M13 · System tables and ORMs

**Goal:** Make the tools people already use work without changes. The system tables of PostgreSQL 18 answer their questions, `ALTER TABLE` in every form they send is safe and transactional, and SQLAlchemy, Alembic, Django, Prisma and Drizzle run their migrations up and down. SQL also reaches two features of the storage engine: a key per tenant, and the list of what one run changed.<br>
**Phase:** 3, SQL<br>
**Depends on:** M12<br>
**Spec:** section 5 (rows "ORM support", "Audit trail" and "Per-tenant deletion"), section 9 (3d) and section 10; contracts B8 to B12<br>
**Switches:** none of its own. Clients reach it through `experimental.server` (M12). M13-S10 needs `experimental.encryption` and `experimental.audit` (M08) and refuses by name when they are off<br>
**Reserved ids:** engine tables 40 to 49 (40 to 43 used), error codes 1300 to 1399<br>
**Goes live when:** the server does, after Gate 3. `compat.capture`, a developer aid, stays off by default for good.

This file has two slices more than its brief. Arrays, enums and JSON fill M13-S5 alone, so `RETURNING`, `ON CONFLICT`, deferred foreign keys, cursors and advisory locks are M13-S9. M13-S10 gives SQL the tenant keys and the run history that M08 built in the engine. Several slices record answers of a real PostgreSQL 18. The top of `M10-sql-core.md` says how to install it in the Linux machine; the prompts call its folder `PG18_BIN`. The suites of M13-S6 and M13-S7 also need Python 3.12 or later and Node 22 or later in that machine.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M13-S1 | Scaffold: system tables, schema changes, new types | Build | 1 | none |
| M13-S2 | pg_catalog | Build | 2 | M13-S1 |
| M13-S3 | information_schema and catalog functions | Build | 2 | M13-S1 |
| M13-S4 | ALTER TABLE and online schema change | Build | 2 | M13-S1 |
| M13-S5 | Arrays, enums and JSON operators | Build | 2 | M13-S1 |
| M13-S9 | RETURNING, ON CONFLICT, deferred foreign keys, cursors and advisory locks | Build | 2 | M13-S1 |
| M13-S6 | SQLAlchemy, Alembic and Django suites | Build | 3 | M13-S2, M13-S3, M13-S4, M13-S5, M13-S9 |
| M13-S7 | Prisma, Drizzle and other Node suites | Build | 3 | M13-S2, M13-S3, M13-S4, M13-S5, M13-S9 |
| M13-S10 | Tenants and run history from SQL | Build | 3 | M13-S2, M13-S4, M13-S5, M13-S9 |
| M13-S8 | Run a real application | Owner | 4 | M13-S6, M13-S7, M13-S10 |

## M13-S1 Scaffold: system tables, schema changes, new types

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `.github/workflows/nightly.yml`
- Change: `docs/catalog.md`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Add: `crates/base/src/settings/compat.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/sqlstate.rs`
- Change: `crates/sql/src/fuzz.rs`
- Change: `crates/sql/src/catalog/info.rs`
- Change: `crates/sql/src/catalog/tables.rs`
- Change: `crates/sql/src/catalog/bootstrap.rs`
- Change: `crates/sql/src/catalog/lookup.rs`
- Change: `crates/sql/src/catalog/ddl.rs`
- Change: `crates/sql/src/types/mod.rs`
- Change: `crates/sql/src/types/pgtype.rs`
- Change: `crates/sql/src/types/text_io.rs`
- Change: `crates/sql/src/types/binary_io.rs`
- Change: `crates/sql/src/expr/mod.rs`
- Change: `crates/sql/src/expr/tree.rs`
- Change: `crates/sql/src/expr/eval.rs`
- Change: `crates/sql/src/expr/func.rs`
- Change: `crates/sql/src/parse/mod.rs`
- Change: `crates/sql/src/parse/ast.rs`
- Change: `crates/sql/src/parse/convert.rs`
- Change: `crates/sql/src/parse/print.rs`
- Change: `crates/sql/src/bind/mod.rs`
- Change: `crates/sql/src/bind/scope.rs`
- Change: `crates/sql/src/bind/expr.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/bind/dml.rs`
- Change: `crates/sql/src/bind/ddl.rs`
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
- Change: `crates/sql/src/constraint/mod.rs`
- Change: `crates/sql/src/txn/mod.rs`
- Change: `crates/sql/src/txn/isolation.rs`
- Change: `crates/sql/src/txn/locks.rs`
- Change: `crates/sql/src/txn/deadlock.rs`
- Change: `crates/sql/src/session/mod.rs`
- Add: `crates/sql/src/syscat/mod.rs`
- Add: `crates/sql/src/syscat/defs.rs`
- Add: `crates/sql/src/syscat/scan.rs`
- Add: `crates/sql/src/syscat/oid.rs`
- Add: `crates/sql/src/syscat/path.rs`
- Add: `crates/sql/src/syscat/class.rs`
- Add: `crates/sql/src/syscat/types.rs`
- Add: `crates/sql/src/syscat/constraints.rs`
- Add: `crates/sql/src/syscat/roles.rs`
- Add: `crates/sql/src/syscat/stats.rs`
- Add: `crates/sql/src/syscat/info_schema.rs`
- Add: `crates/sql/src/syscat/functions.rs`
- Add: `crates/sql/src/syscat/deparse.rs`
- Add: `crates/sql/src/syscat/capture.rs`
- Add: `crates/sql/src/ddl/mod.rs`
- Add: `crates/sql/src/ddl/alter.rs`
- Add: `crates/sql/src/ddl/rewrite.rs`
- Add: `crates/sql/src/ddl/online.rs`
- Add: `crates/sql/src/ddl/truncate.rs`
- Add: `crates/sql/src/ddl/comment.rs`
- Add: `crates/sql/src/domain/mod.rs`
- Add: `crates/sql/src/domain/table.rs`
- Add: `crates/sql/src/domain/func.rs`
- Add: `crates/sql/src/domain/runs.rs`
- Add: `crates/sql/src/types/array.rs`
- Add: `crates/sql/src/types/enumtype.rs`
- Add: `crates/sql/src/types/range_stub.rs`
- Add: `crates/sql/src/expr/array.rs`
- Add: `crates/sql/src/expr/func/jsonfn.rs`
- Add: `crates/sql/src/expr/func/arrayfn.rs`
- Add: `crates/sql/src/expr/func/misc.rs`
- Add: `crates/sql/src/expr/func/regexfn.rs`
- Add: `crates/sql/src/parse/cursor_stmt.rs`
- Add: `crates/sql/src/bind/alter.rs`
- Add: `crates/sql/src/bind/typed.rs`
- Add: `crates/sql/src/bind/upsert.rs`
- Add: `crates/sql/src/exec/funcscan.rs`
- Add: `crates/sql/src/exec/upsert.rs`
- Add: `crates/sql/src/constraint/deferred.rs`
- Add: `crates/sql/src/txn/advisory.rs`
- Add: `crates/sql/src/session/cursor.rs`
- Change: `crates/sql/tests/fuzz_quick.rs`
- Change: `crates/sql/tests/it_slt.rs`
- Change: `crates/sql/tests/it_bind_errors.rs`
- Add: `crates/sql/tests/it_virtual.rs`
- Add: `crates/sql/tests/it_catalog_m13.rs`
- Add: `crates/sql/tests/golden_catalog_m13.rs`
- Add: `crates/sql/golden/v1/catalog-m13.rows`
- Add: `crates/sql/golden/v1/arrays.bin`
- Add: `fuzz/fuzz_targets/array_text.rs`
- Add: `fuzz/fuzz_targets/array_binary.rs`
- Add: `fuzz/fuzz_targets/json_ops.rs`
- Change: `compat/pgdiff/src/main.rs`
- Change: `compat/pgdiff/src/compare.rs`
- Add: `compat/lib.sh`
- Add: `compat/capture.sh`
- Add: `compat/gaps.py`
- Add: `compat/known-gaps.md`
- Add: `compat/probes/schema.sql`
- Add: `compat/sqlalchemy/run.sh`
- Add: `compat/sqlalchemy/gaps.toml`
- Add: `compat/django/run.sh`
- Add: `compat/django/gaps.toml`
- Add: `compat/prisma/run.sh`
- Add: `compat/prisma/gaps.toml`
- Add: `compat/drizzle/run.sh`
- Add: `compat/drizzle/gaps.toml`

### How

1. Add every module with its final signatures, and new plan steps, syntax and catalog tables for them.
2. Finish the parts that several slices share: virtual tables, object numbers, the stored form of arrays and enums, session locks.
3. Write the scripts that start a server or a real PostgreSQL, record what a tool asks, and judge a list of known gaps.
4. Every other function returns `NotSupported` with the slice that builds it.

### Why

Five slices build next at the same time and all of them meet in the parser, the planner and the catalog. Those meeting points have to be settled once.

### Impact

M13-S2 to M13-S5 and M13-S9 can start together. Red tier: it adds four catalog tables and the bytes of an array, which stay on disk for good. Read `docs/catalog.md` and `types/array.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S1 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2 to A6, B0, B1, B8 to B12, B21, B23 and C2; docs/catalog.md; docs/decisions/M10-S2.md, M12-S10.md; all of crates/sql/src/; compat/drivers/run.sh; compat/pgdiff/README.md.

Goal: Add every module of this milestone with final signatures, and finish what the parallel slices share.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock, .github/workflows/nightly.yml, docs/catalog.md, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/engine/src/engine.rs, crates/sql/Cargo.toml, crates/sql/src/lib.rs, crates/sql/src/sqlstate.rs, crates/sql/src/fuzz.rs
  - Change crates/sql/src/catalog/info.rs, crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/bootstrap.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/types/mod.rs, crates/sql/src/types/pgtype.rs, crates/sql/src/types/text_io.rs, crates/sql/src/types/binary_io.rs, crates/sql/src/expr/mod.rs, crates/sql/src/expr/tree.rs, crates/sql/src/expr/eval.rs, crates/sql/src/expr/func.rs
  - Change crates/sql/src/parse/mod.rs, crates/sql/src/parse/ast.rs, crates/sql/src/parse/convert.rs, crates/sql/src/parse/print.rs, crates/sql/src/bind/mod.rs, crates/sql/src/bind/scope.rs, crates/sql/src/bind/expr.rs, crates/sql/src/bind/select.rs, crates/sql/src/bind/dml.rs, crates/sql/src/bind/ddl.rs, crates/sql/src/plan/logical.rs, crates/sql/src/plan/physical.rs, crates/sql/src/plan/lower.rs
  - Change crates/sql/src/opt/rules.rs, crates/sql/src/opt/decorrelate.rs, crates/sql/src/opt/estimate.rs, crates/sql/src/opt/cost.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/explain.rs, crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs, crates/sql/src/constraint/mod.rs, crates/sql/src/txn/mod.rs, crates/sql/src/txn/isolation.rs, crates/sql/src/txn/locks.rs, crates/sql/src/txn/deadlock.rs, crates/sql/src/session/mod.rs
  - Add crates/base/src/settings/compat.rs, crates/sql/src/syscat/mod.rs, crates/sql/src/syscat/defs.rs, crates/sql/src/syscat/scan.rs, crates/sql/src/syscat/oid.rs, crates/sql/src/syscat/path.rs, crates/sql/src/syscat/class.rs, crates/sql/src/syscat/types.rs, crates/sql/src/syscat/constraints.rs, crates/sql/src/syscat/roles.rs, crates/sql/src/syscat/stats.rs, crates/sql/src/syscat/info_schema.rs, crates/sql/src/syscat/functions.rs, crates/sql/src/syscat/deparse.rs, crates/sql/src/syscat/capture.rs
  - Add crates/sql/src/ddl/mod.rs, crates/sql/src/ddl/alter.rs, crates/sql/src/ddl/rewrite.rs, crates/sql/src/ddl/online.rs, crates/sql/src/ddl/truncate.rs, crates/sql/src/ddl/comment.rs, crates/sql/src/domain/mod.rs, crates/sql/src/domain/table.rs, crates/sql/src/domain/func.rs, crates/sql/src/domain/runs.rs, crates/sql/src/types/array.rs, crates/sql/src/types/enumtype.rs, crates/sql/src/types/range_stub.rs, crates/sql/src/expr/array.rs, crates/sql/src/expr/func/jsonfn.rs, crates/sql/src/expr/func/arrayfn.rs, crates/sql/src/expr/func/misc.rs, crates/sql/src/expr/func/regexfn.rs
  - Add crates/sql/src/parse/cursor_stmt.rs, crates/sql/src/bind/alter.rs, crates/sql/src/bind/typed.rs, crates/sql/src/bind/upsert.rs, crates/sql/src/exec/funcscan.rs, crates/sql/src/exec/upsert.rs, crates/sql/src/constraint/deferred.rs, crates/sql/src/txn/advisory.rs, crates/sql/src/session/cursor.rs
  - Change crates/sql/tests/fuzz_quick.rs, crates/sql/tests/it_slt.rs, crates/sql/tests/it_bind_errors.rs, compat/pgdiff/src/main.rs, compat/pgdiff/src/compare.rs
  - Add crates/sql/tests/it_virtual.rs, crates/sql/tests/it_catalog_m13.rs, crates/sql/tests/golden_catalog_m13.rs, crates/sql/golden/v1/catalog-m13.rows, crates/sql/golden/v1/arrays.bin, fuzz/fuzz_targets/array_text.rs, fuzz/fuzz_targets/array_binary.rs, fuzz/fuzz_targets/json_ops.rs
  - Add compat/lib.sh, compat/capture.sh, compat/gaps.py, compat/known-gaps.md, compat/probes/schema.sql, compat/sqlalchemy/run.sh, compat/sqlalchemy/gaps.toml, compat/django/run.sh, compat/django/gaps.toml, compat/prisma/run.sh, compat/prisma/gaps.toml, compat/drizzle/run.sh, compat/drizzle/gaps.toml

Build:
1. Add the regex crate only if M10-S2 approved it. Settings: compat.capture (false), compat.capture_statements (500; 10 to 10,000). Codes: Corrupt "array value" 1300, "enum value" 1301. engine.rs: last_column_id(TableId), the highest of any version and branch; domain_id(name) -> Result<DomainId> (else KeyDestroyed or NotFound "domain").
2. Catalog, complete, in docs/catalog.md (keys before the semicolon): 40 types: id; schema, name, owner. 41 type_names: schema, name; type. 42 enum_labels: type, number I64; label. 43 comments: class I64, object I64, sub I16; text. CatalogWriter gains put_relation(&Relation) (makes rows 22 to 25 match), add_type, drop_type, set_comment. Dropping an object drops its comment. Table 50 keeps operator classes, 62 gains kind f (functions). Relation gains domain_column (attnum, in options of table 22); CatalogWriter puts it into each TableSchema and passes every table, index and foreign key it writes to domain::table::check, idle without one.
3. array.rs, stored form 1, complete, in ColumnType::Bytes: version u8 = 1, flags u8 (bit 0: has nulls), dimensions u8 (0 to 6), element width u8 (0 = variable), per dimension length u32 and lower bound i32, a bitmap (1 = present) when flagged, then elements little-endian (null as zeros), or u32 ends and the bytes. encode, decode (every count checked first) and sort_key(value, element type, out): byte order equals PostgreSQL's array order.
4. pgtype.rs: the array type of every type, int2vector, oidvector, and regclass, regtype, regproc, regnamespace, regrole (all I64). Each type has the names and oids of its input, output, receive and send functions; regproc knows them (JDBC looks for array_in). An enum takes an even oid from next_object, its array the next odd one. text_io.rs and binary_io.rs hand these types to their modules with a &CatCx.
5. defs.rs and scan.rs, complete: VirtualDef { schema, name, oid, columns, open }; open(&CatCx, &Hint) -> Box<dyn VirtualRows>, whose next adds at most 1,024 rows. Hint: terms column = value and column IN (values); it may be ignored. One registry by schema and name, sys (M16) included. Writing to one is 42501. CatCx { view, catalog, path, who, database, branch } is in EvalCtx too. func.rs lists the tables of the new function files, advisory.rs, domain/func.rs and domain/runs.rs included; one that returns rows has open, like a VirtualDef.
6. oid.rs, complete, both directions: catalog ids are the oids, unique only inside one system table. Without an id are the primary key's index (table id + 1,400,000,000; next_object stays below that, else 54000), its constraint and a view's rule (id of the table or view), and a column default (2,147,483,648 + 2,048 * (table id - 16,384) + attnum, or 0 past the range).
7. Plans: VirtualScan, FunctionScan { input, calls, ordinality, outer }, ProjectSet; Insert, Update and Delete gain returning, Insert on_conflict; DdlPlan and Command gain the new statements. Rules leave the new nodes in place; filters go down to VirtualScan. Each has an estimate, cost and PostgreSQL's EXPLAIN name.
8. Trees, parser and print.rs: Expr kinds Array, ArrayQuery, Subscript, AnyAll; where missing, ARRAY, subscripts, ANY and ALL over arrays, functions in FROM, WITH ORDINALITY, ROWS FROM, OPERATOR(schema.op), COLLATE "C" and "default", DEFERRABLE, SET CONSTRAINTS, cursors, UNLISTEN, OLD and NEW in RETURNING, WITH (name = value) of CREATE TABLE, GRANT EXECUTE ON FUNCTION. The binder routes to alter.rs, typed.rs, upsert.rs and domain/table.rs.
9. locks.rs, deadlock.rs, complete: Target::Advisory { branch, class, key }, and an owner per session beside that per transaction. The two never conflict, and the deadlock search sees them as one.
10. Hooks, idle without work: COMMIT calls deferred::check_all, the end of a session advisory::release_session, each statement capture::note.
11. compat. lib.sh: start_ours, start_postgres (PG18_BIN), stop_all; free port, temporary folder, no leftovers. capture.sh <out.sql> -- <command>: runs it against PostgreSQL and writes every logged statement, parameters as literals. gaps.py (contracts B12): check compares JUnit files with a gaps.toml, table prints the Markdown of known-gaps.md (now an introduction only). Suite scripts exit 2 and name their slice. nightly.yml gets one job per suite.
12. compare.rs, record and it_slt.rs replace oids from 16,384 up, which differ from PostgreSQL's, by o1, o2 in order of appearance.

Tests to write:
- it_virtual.rs: joins, hints, LIMIT and cancel on a virtual table; 1 million rows in bounded memory.
- it_catalog_m13.rs: put_relation for every kind; an old folder gains the tables once. golden_catalog_m13.rs (golden): rows, and arrays.bin with every element type.
- unit: array bytes round-trip, each cut is an error, sort_key order; oid.rs both ways; a circle of session lock and transaction lock; gaps.py with a new failure, a passing entry, a changed text.
- it_bind_errors.rs: remove only the cases this milestone builds, listed in M13-S1.md with their slices.

Check: `cargo xtask check base engine sql --sim catalog,txn --fuzz array_text,array_binary,json_ops,sql_parse,catalog_row`

Do not build: any other body. Name the slice in each stub.

Done when: the check and all earlier SQL tests pass, and neither stage 2 nor M13-S10 needs a shared file.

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

## M13-S2 pg_catalog

- **Kind:** Build
- **Category:** System tables
- **Stage:** 2
- **Runs after:** M13-S1

### Files

- Change: `crates/sql/src/syscat/class.rs`
- Change: `crates/sql/src/syscat/types.rs`
- Change: `crates/sql/src/syscat/constraints.rs`
- Change: `crates/sql/src/syscat/roles.rs`
- Change: `crates/sql/src/syscat/stats.rs`
- Change: `crates/sql/src/ddl/comment.rs`
- Add: `crates/sql/tests/it_syscat.rs`
- Add: `crates/sql/tests/it_syscat_visibility.rs`
- Add: `crates/sql/tests/mem_syscat.rs`
- Add: `crates/sql/tests/fixtures/pg18-catalog-columns.tsv`
- Add: `crates/sql/tests/fixtures/pg18-catalog-builtin.tsv`
- Add: `compat/probes/requirements.txt`
- Add: `compat/probes/python.py`
- Add: `compat/probes/psql.txt`
- Add: `compat/pgdiff/scripts/m13-catalog.sql`
- Add: `compat/probes/python.sql`
- Add: `crates/sql/tests/slt/m13-catalog.slt`

### How

1. Record from a real PostgreSQL 18 which columns each system table has, and what SQLAlchemy, Django and psql ask for.
2. Produce the rows from our own catalog at the moment they are read. Nothing is stored twice.
3. Refuse a system table that we do not fill, by name, instead of showing it empty.
4. Add `COMMENT ON`, whose texts these tables show.
5. Compare with PostgreSQL's rows for the same schema.

### Why

Every ORM and every tool begins by reading these tables. One wrong flag, and a migration tool drops or creates the wrong thing.

### Impact

Tools can see tables, columns, keys, indexes, types, roles and comments. It unblocks M13-S6 and M13-S7. Amber tier: it only reads, but check the rules on who may see what.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S2 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B2, B9, B11 and B12; docs/catalog.md; docs/decisions/M13-S1.md; crates/sql/src/syscat/ (defs.rs, scan.rs and oid.rs are complete), catalog/info.rs, catalog/lookup.rs, role/check.rs, role/store.rs, opt/stats.rs, txn/locks.rs, session/settings.rs, expr/func.rs; compat/capture.sh, compat/probes/schema.sql; PostgreSQL 18 documentation, chapter 53 "System Catalogs" and 54 "System Views".

Goal: Fill PostgreSQL 18's system tables from our catalog, for the snapshot, branch, transaction and role of the statement that reads them.

Files:
  - Change crates/sql/src/syscat/class.rs, crates/sql/src/syscat/types.rs, crates/sql/src/syscat/constraints.rs, crates/sql/src/syscat/roles.rs, crates/sql/src/syscat/stats.rs, crates/sql/src/ddl/comment.rs
  - Add crates/sql/tests/it_syscat.rs, crates/sql/tests/it_syscat_visibility.rs, crates/sql/tests/mem_syscat.rs, crates/sql/tests/fixtures/pg18-catalog-columns.tsv, crates/sql/tests/fixtures/pg18-catalog-builtin.tsv
  - Add compat/probes/requirements.txt, compat/probes/python.py, compat/probes/psql.txt, compat/probes/python.sql, compat/pgdiff/scripts/m13-catalog.sql, crates/sql/tests/slt/m13-catalog.slt

Build:
1. Record first, from PostgreSQL 18 (PG18_BIN); if none is at hand, stop and ask. pg18-catalog-columns.tsv: relation, its oid, attnum, column, type, for all of pg_catalog. pg18-catalog-builtin.tsv: oid and names of the built-in types, functions, operator classes and collations that we have. python.py builds probes/schema.sql, then calls every Inspector method of SQLAlchemy 2 (get_multi_* included) and every introspection method of Django, versions pinned with hashes. psql.txt holds \d, \d name, \d+ name, \dt, \di, \ds, \dv, \dn, \du, \dT, \df, \l. capture.sh turns both into python.sql. Read it: it shows which columns matter. It needs M13-S3 and M13-S5 to run, so M13-S6 tests with it, not you.
2. Each table has all columns of the fixture, same order, names and types. Types we lack (pg_node_tree, aclitem[], xid, pg_lsn, anyarray) are text; list them in one place. A name that PostgreSQL has and we do not fill is 0A000 `pg_catalog.pg_statistic is not supported`, never an empty table. Empty, because we have nothing of the kind, are pg_trigger, pg_inherits, pg_partitioned_table, pg_extension, pg_range, pg_foreign_table, pg_statistic_ext, pg_publication, pg_publication_rel and pg_publication_namespace, which psql reads for every \d. Give the reason in each doc comment.
3. class.rs: pg_class (kinds r, v, i, S; also the system relations themselves with PostgreSQL's oids; relam 2 or 403; reltuples and relpages from statistics, -1 when unknown; relhasindex; relchecks; relhastriggers true on both sides of a foreign key, because psql shows foreign keys only then; relpersistence p; reloptions {domain_column=a} from Relation.domain_column, else null; relrowsecurity false until M15), pg_namespace, pg_attribute (dropped columns as PostgreSQL shows them; attidentity; attnotnull; atthasdef; attcollation 100 for text types; rows for index columns; hidden keys never), pg_attrdef, pg_index (indkey with 0 for expressions, indoption 3 for DESC, indisprimary, indisvalid false while building, indnullsnotdistinct), pg_am (heap, btree), pg_opclass, pg_sequence, pg_rewrite (one _RETURN rule per view), and the views pg_tables, pg_indexes, pg_views, pg_matviews, pg_sequences, pg_tablespace. A primary key has no index table here, so make its pg_class, pg_index and pg_attribute rows from Relation.key and oid.rs. Columns of type pg_node_tree (adbin, indexprs, indpred, conbin) hold the stored SQL text, several joined by a comma; pg_get_expr (M13-S3) turns it into PostgreSQL's words. indexdef and definition in the views call M13-S3's functions, so leave them out of your script.
4. types.rs: pg_type (built-in types and their arrays as in the fixture, typinput and the like from pgtype.rs; enums as typtype e, category E, and their arrays), pg_enum (enumsortorder 1, 2, 3 by rank), pg_collation (default, C), pg_proc from our function table and the input and output functions of types, pg_language.
5. constraints.rs: pg_constraint with kinds p, u, f, c and n (PostgreSQL 18 stores NOT NULL here), conkey, confkey, actions, condeferrable, condeferred, convalidated, conindid; pg_depend for sequences owned by columns (a for serial, i for identity), indexes of constraints and view columns; pg_description, pg_shdescription; pg_policy and pg_policies, empty until M15.
6. roles.rs: pg_roles, pg_authid (superusers only, else 42501), pg_user, pg_group, pg_auth_members, pg_database. A branch is shown as a database: main under server.database, others as name@branch, oid 100,000 plus the branch id; datcollate C.UTF-8, provider b, encoding 6. rolpassword shows ********.
7. stats.rs: pg_stats (only columns the role may SELECT; M15 will hide those of protected tables), pg_stat_user_tables, pg_stat_activity (the caller's own session only; M16 adds the list of sessions), pg_locks (row, table and advisory locks), pg_settings, pg_prepared_statements, pg_cursors. Counters we do not keep are null, not 0, and the doc comment lists them.
8. comment.rs: COMMENT ON TABLE, VIEW, COLUMN, INDEX, SEQUENCE, CONSTRAINT, SCHEMA, TYPE, DATABASE, by the owner only; NULL or '' removes it. Other kinds 0A000. It is an ordinary catalog change in the transaction.
9. Read through CatCx.view, so DDL of the running transaction is visible and a rollback hides it. Use Hint for oid, relname, relnamespace, attrelid, indrelid and conrelid: with a hint read only those relations. Without one walk table 22 in key order, one relation at a time. Never collect the whole catalog in memory.
10. A damaged catalog row gives Corrupt "catalog". It is never skipped.

Tests to write:
- it_syscat.rs: every built relation against pg18-catalog-columns.tsv; each table of 3 to 7 with a case for every kind of object; a name of the fixture that is not built is 0A000, an invented one 42P01; INSERT into pg_class is 42501.
- m13-catalog.sql: 150 statements over probes/schema.sql that join these tables by name and need no function of M13-S3. Record the .slt from PostgreSQL. Leave out sizes and transaction ids.
- it_syscat_visibility.rs: inside a block after CREATE, ALTER and ROLLBACK TO; on a branch; an old snapshot; a role without rights sees names (as in PostgreSQL) but no statistics and no other session's query text.
- mem_syscat.rs (memory): 5,000 tables of 20 columns with 2 indexes: a join of pg_class, pg_attribute and pg_index stays inside work_mem plus 2 MB, and the same join for one oid reads fewer than 50 catalog rows (count them).

Check: `cargo xtask check sql --sim catalog`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: information_schema and functions (M13-S3), policies (M15), sys views (M16), new catalog tables.

Done when: for the probe schema every compared row equals PostgreSQL's, and no table shows an empty result where PostgreSQL would have rows, unless it is listed as such.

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

## M13-S3 information_schema and catalog functions

- **Kind:** Build
- **Category:** System tables
- **Stage:** 2
- **Runs after:** M13-S1

### Files

- Change: `crates/sql/src/syscat/info_schema.rs`
- Change: `crates/sql/src/syscat/functions.rs`
- Change: `crates/sql/src/syscat/deparse.rs`
- Change: `crates/sql/src/syscat/path.rs`
- Change: `crates/sql/src/syscat/capture.rs`
- Change: `crates/sql/src/expr/func/misc.rs`
- Change: `crates/sql/src/expr/func/regexfn.rs`
- Add: `crates/sql/tests/it_info_schema.rs`
- Add: `crates/sql/tests/it_catalog_functions.rs`
- Add: `crates/sql/tests/it_deparse.rs`
- Add: `crates/sql/tests/it_search_path.rs`
- Add: `crates/sql/tests/it_regex.rs`
- Add: `crates/sql/tests/it_capture.rs`
- Add: `crates/sql/tests/fixtures/pg18-deparse.cases`
- Add: `crates/sql/tests/fixtures/pg18-deparse.tsv`
- Add: `compat/probes/node.sh`
- Add: `compat/pgdiff/scripts/m13-functions.sql`
- Add: `compat/pgdiff/scripts/m13-info-schema.sql`
- Add: `compat/probes/node.sql`
- Add: `crates/sql/tests/slt/m13-functions.slt`
- Add: `crates/sql/tests/slt/m13-info-schema.slt`

### How

1. Follow PostgreSQL's search path, so a name without a schema means the same table as there.
2. Print types, defaults, checks, keys and indexes in PostgreSQL's own words. Tools read these texts back.
3. Build the views of `information_schema` from our catalog, showing each role only what it may see.
4. Add the `~` operators that psql uses.
5. Record on request what a tool asks, without the values in it.

### Why

ORMs compare these texts with what they expect. A pair of missing brackets in a check makes a tool plan the same migration again and again.

### Impact

`format_type`, `pg_get_constraintdef`, `regclass`, `search_path` and `information_schema` answer as in PostgreSQL. It unblocks M13-S6 and M13-S7. Amber tier: a wrong search path could send a statement to the wrong table, so read `path.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S3 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B9, B11 and B12; docs/catalog.md; docs/decisions/M10-S2.md (regular expressions) and M13-S1.md; crates/sql/src/syscat/, catalog/info.rs, catalog/lookup.rs, bind/ (how stored SQL text is bound), parse/print.rs, expr/func.rs, expr/func/stringfn.rs as a pattern, role/check.rs; compat/capture.sh; PostgreSQL 18 documentation, chapters 9.27 "System Information Functions", 5.10.3 "The Schema Search Path" and 35 "The Information Schema".

Goal: The information_schema views, the catalog functions with PostgreSQL's exact texts, name lookup by search path, and the pattern operators.

Files:
  - Change crates/sql/src/syscat/info_schema.rs, crates/sql/src/syscat/functions.rs, crates/sql/src/syscat/deparse.rs, crates/sql/src/syscat/path.rs, crates/sql/src/syscat/capture.rs, crates/sql/src/expr/func/misc.rs, crates/sql/src/expr/func/regexfn.rs
  - Add crates/sql/tests/it_info_schema.rs, crates/sql/tests/it_catalog_functions.rs, crates/sql/tests/it_deparse.rs, crates/sql/tests/it_search_path.rs, crates/sql/tests/it_regex.rs, crates/sql/tests/it_capture.rs, crates/sql/tests/fixtures/pg18-deparse.cases, crates/sql/tests/fixtures/pg18-deparse.tsv
  - Add compat/probes/node.sh, compat/probes/node.sql, compat/pgdiff/scripts/m13-functions.sql, compat/pgdiff/scripts/m13-info-schema.sql, crates/sql/tests/slt/m13-functions.slt, crates/sql/tests/slt/m13-info-schema.slt

Build:
1. Record first: node.sh runs `prisma db pull`, `prisma migrate deploy` and `drizzle-kit pull` at pinned versions over probes/schema.sql, through capture.sh, into node.sql. Read it: it shows what matters. M13-S7 tests with it, not you. If no PostgreSQL 18 is at hand, stop and ask.
2. path.rs: search_path as a list of names, quoted or not; default "$user", public. pg_catalog is searched first unless the list names it. Missing schemas are left out without an error. CREATE goes to the first that exists, else 3F000 "no schema has been selected to create in". current_schema(), current_schemas(bool). Prepared plans bind again when the path changes. Views keep their own names (M10-S8).
3. reg types: 'a.b'::regclass follows the path and folds case like SQL; digits are an oid; "-" is 0. Missing is 42P01, for regtype 42704, for regproc 42883. Output is qualified only when the path does not find it, and quoted when needed; an unknown oid prints as digits. to_regclass and its relatives give null instead. nextval, currval and setval take a regclass.
4. deparse.rs prints bound expressions as PostgreSQL's pg_get_expr does: 'x'::character varying, nextval('t_id_seq'::regclass), CURRENT_TIMESTAMP, (age >= 0), (a = ANY (ARRAY[1, 2])), casts that were implicit where PostgreSQL shows them. A node it does not know is 0A000, never a guess. Built on it: pg_get_expr(text, oid), where the text is the stored SQL that pg_attrdef.adbin, pg_index.indexprs, pg_index.indpred and pg_constraint.conbin hold; pg_get_constraintdef (CHECK ((age >= 0)); with pretty CHECK (age >= 0); FOREIGN KEY (a) REFERENCES p(id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED; NOT NULL a; NOT VALID), pg_get_indexdef in the forms with 1 and 3 arguments, pg_get_viewdef, pg_get_serial_sequence, pg_get_userbyid, pg_get_function_result and pg_get_function_arguments for our functions.
5. functions.rs: format_type (null typmod, arrays, enums, ??? for unknown oids), pg_table_is_visible, pg_type_is_visible, pg_function_is_visible, obj_description, col_description, shobj_description, has_table_privilege, has_column_privilege, has_schema_privilege, has_sequence_privilege, has_database_privilege, pg_has_role (each with 2 and 3 arguments, names or oids), pg_relation_size, pg_table_size, pg_indexes_size, pg_total_relation_size (from the storage statistics; say in the doc comment that it is an estimate), pg_size_pretty.
6. misc.rs: version() is "PostgreSQL " plus server.reported_version plus " (compatible server)", never the product name; current_database() equals the datname of the current branch (name@branch), current_catalog, current_user, current_role, session_user, user, pg_backend_pid, current_setting (with missing_ok), set_config (also local), pg_encoding_to_char, pg_is_in_recovery, pg_postmaster_start_time, pg_my_temp_schema, inet_server_port, txid_current as 0A000.
7. regexfn.rs, with the regex crate: ~ ~* !~ !~* and regexp_like. Rewrite what differs: \m \M \y \Y \A \Z, leading (?i), ***=; the dot matches a newline. Back references and look-around are 0A000, a bad pattern 2201B. Limit a compiled pattern to 1 MB, keep one per call site while it repeats. PostgreSQL returns the longest match and this crate the first, so every function that returns the matched part (regexp_replace, regexp_match, substring FROM pattern) stays 0A000: a wrong text would be worse. If the owner refused the crate, all of it is 0A000.
8. info_schema.rs: schemata, tables, columns, views, table_constraints, key_column_usage, referential_constraints, constraint_column_usage, constraint_table_usage, check_constraints, sequences, user_defined_types, element_types, table_privileges, role_table_grants, column_privileges, enabled_roles, applicable_roles, character_sets, collations, information_schema_catalog_name; routines, parameters, triggers and domains, empty for the reason that we have none. Each view shows a row only to the roles that its page in the documentation names: for some the owner, for others anyone with a privilege on the object. Types on the wire are name, varchar and int4. Lengths, precisions, udt_name, is_identity and column_default follow PostgreSQL to the letter. The remaining views are 0A000.
9. capture.rs: while the server setting compat.capture is on, keep the last compat.capture_statements different statements with every literal replaced by $n, a count and the last SQLSTATE, under a budget reservation. Superusers read them as sys.captured_statements. Passwords never enter it.

Tests to write:
- it_deparse.rs: at least 250 defaults, checks, index expressions and predicates; .cases recorded from PostgreSQL into the .tsv, never written by hand.
- m13-functions.sql, m13-info-schema.sql: 200 statements in all over probes/schema.sql; record both .slt files.
- it_search_path.rs: two schemas with one table name; "$user"; SET LOCAL; a prepared statement after a change of the path; a view that keeps its table.
- it_info_schema.rs: the same view as owner, as a granted role and as a stranger.
- it_regex.rs: 100 pattern cases from PostgreSQL; (a+)+$ on 1 MB ends quickly.
- it_capture.rs: no literal of the statement is in the captured text; the limits hold; off means no work.
- it_catalog_functions.rs: null arguments, unknown oids, objects made in the same transaction.

Check: `cargo xtask check sql`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: pg_catalog's tables (M13-S2), json and array functions (M13-S5), advisory locks (M13-S9), full regular expression functions.

Done when: every recorded text matches PostgreSQL's byte for byte, and no function invents an answer for an object it does not know.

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

## M13-S4 ALTER TABLE and online schema change

- **Kind:** Build
- **Category:** Schema changes
- **Stage:** 2
- **Runs after:** M13-S1

### Files

- Change: `crates/sql/src/ddl/alter.rs`
- Change: `crates/sql/src/ddl/rewrite.rs`
- Change: `crates/sql/src/ddl/online.rs`
- Change: `crates/sql/src/ddl/truncate.rs`
- Change: `crates/sql/src/bind/alter.rs`
- Change: `crates/sql/src/constraint/alter.rs`
- Change: `crates/sql/src/txn/view.rs`
- Add: `crates/sql/tests/it_alter.rs`
- Add: `crates/sql/tests/it_alter_txn.rs`
- Add: `crates/sql/tests/it_alter_writers.rs`
- Add: `crates/sql/tests/it_alter_branches.rs`
- Add: `crates/sql/tests/model_alter.rs`
- Add: `crates/sql/tests/crash_alter.rs`
- Add: `crates/sql/tests/mem_alter.rs`
- Add: `compat/pgdiff/scripts/m13-alter.sql`
- Add: `crates/sql/tests/slt/m13-alter.slt`

### How

1. Sort each change into one of three kinds: a note in the catalog, a check of all rows, or a new copy of the table.
2. Give a new column its default without touching old rows.
3. When a type changes, write a new copy of the table and its indexes, and switch to it in the same commit.
4. Let readers go on during all of this. Writers wait only where they must.
5. Crash at every step and prove that the table is wholly old or wholly new.

### Why

Migrations are when applications lose data. A schema change that is half done after a crash cannot be repaired by the tool that sent it.

### Impact

Every form of `ALTER TABLE` that the ORMs send works, inside a transaction and on a branch. It unblocks M13-S6 and M13-S7. Red tier: it rewrites tables and drops data. Read `rewrite.rs` and the crash suite.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S4 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B1, B5, B7, B9, B10, C1 and C6; docs/catalog.md; docs/decisions/M11-S7.md, M11-S8.md, M12-S2.md, M12-S10.md and M13-S1.md; crates/sql/src/ddl/, constraint/, index/build.rs, index/maintain.rs, catalog/ddl.rs, catalog/reclaim.rs, txn/ (writeset.rs, view.rs, locks.rs), types/cast.rs; crates/engine/src/bulk.rs and state.rs (rules of Schemas); PostgreSQL 18 documentation, the page of ALTER TABLE with its notes.

Goal: Run every ALTER TABLE that Alembic, Django, Prisma and Drizzle send, with PostgreSQL's results and codes, atomically, and without blocking readers.

Files:
  - Change crates/sql/src/ddl/alter.rs, crates/sql/src/ddl/rewrite.rs, crates/sql/src/ddl/online.rs, crates/sql/src/ddl/truncate.rs, crates/sql/src/bind/alter.rs, crates/sql/src/constraint/alter.rs, crates/sql/src/txn/view.rs
  - Add crates/sql/tests/it_alter.rs, crates/sql/tests/it_alter_txn.rs, crates/sql/tests/it_alter_writers.rs, crates/sql/tests/it_alter_branches.rs, crates/sql/tests/model_alter.rs, crates/sql/tests/crash_alter.rs, crates/sql/tests/mem_alter.rs
  - Add compat/pgdiff/scripts/m13-alter.sql, crates/sql/tests/slt/m13-alter.slt

Build:
1. bind/alter.rs: ALTER TABLE [IF EXISTS] with any number of actions, run in PostgreSQL's order: drops, type changes, new columns, column settings, constraints. ADD and DROP COLUMN (IF [NOT] EXISTS, CASCADE), TYPE [USING], SET and DROP DEFAULT, SET and DROP NOT NULL, ADD, SET and DROP IDENTITY, ADD, DROP, VALIDATE and RENAME CONSTRAINT, ADD PRIMARY KEY, UNIQUE USING INDEX, RENAME [COLUMN], SET SCHEMA, OWNER TO. Also RENAME, SET SCHEMA and OWNER TO of indexes, sequences, views and schemas. Generated columns, triggers, storage parameters and the rest are 0A000 with position. Only the owner may (42501).
2. Codes: 42701 column exists, 42703 and 42704 missing, 42P07 and 42710 name taken, 42P16 second primary key, 2BP01 others depend on it, 42804 `column "a" cannot be cast automatically to type integer` with the USING hint, 0A000 `cannot alter type of a column used by a view or rule`, 54011 over 1,600 columns with dropped ones counted.
3. New schema version: columns by ColumnId; a new column takes Engine::last_column_id + 1, because branches share the table's ids; version = latest + 1, on AlreadyExists take the next, at most 100 times. register_schema is durable before the commit that uses it. A version left over by a rollback is harmless. The catalog changes through CatalogWriter::put_relation.
4. Catalog only, no scan: ADD COLUMN that is nullable or has a default without volatile functions (evaluate it once, now() too, and store it as ColumnDef.missing, which never changes later), DROP COLUMN (its indexes and constraints go too; what others use needs CASCADE; key columns take path 6), DROP NOT NULL, defaults, names, owner, a longer varchar or varchar to text, where ColumnType stays equal.
5. With a scan: SET NOT NULL (23502 `column "a" of relation "t" contains null values`; skipped when a valid check proves it), ADD CHECK, FOREIGN KEY, UNIQUE. Outside a block online.rs works as constraint/alter.rs does: store it as not valid, let writers go on, scan, confirm in a second commit. Inside a block hold Whole and do all in the transaction.
6. rewrite.rs, for other type changes, ADD COLUMN with a volatile default or identity, ADD and DROP PRIMARY KEY: hold Whole on the table: earlier writers have ended, later ones wait. Read all rows, convert, and write them under a new storage id with fresh ColumnIds, the same relation id and attnums, a hidden key kept or made as needed, and new storage for every index in the same pass (maintain::entries). Outside a block write into one Engine::bulk with refuse_duplicates, catalog rows included; inside a block into the write set. The old storages go into 26 and are freed by drop_table_rows, as with truncate. Checks and foreign keys on a changed column are tested again, its default is cast (else 42804), its statistics go. A doubled key is 23505. An encryption domain column keeps its role; dropping or changing it is 0A000. Without free space for the table's stored bytes plus log.min_free_bytes stop first with 53100.
7. Renames: the text of checks, defaults, index expressions and predicates of the table is parsed, each reference to the old name replaced, and printed again. If a view uses a renamed column or table: 0A000 with the hint to drop and create the view again.
8. txn/view.rs: rows this transaction wrote under an older version appear with the new columns, mapped as commit maps them.
9. truncate.rs: TRUNCATE of several tables, RESTART IDENTITY (as ALTER SEQUENCE RESTART, in the same commit), CASCADE. A table that others reference is 0A000 "cannot truncate a table referenced in a foreign key constraint" unless they are in the list.
10. Waiting for Whole obeys lock_timeout (55P03), statement_timeout and cancel, and every long loop checks cancel. New writers queue behind a waiting ALTER.
11. A prepared statement binds again after a change; other result columns are 0A000 "cached plan must not change result type".

Tests to write:
- m13-alter.sql: 250 statements, each form on empty and filled tables; record the .slt from PostgreSQL 18. If none is at hand, stop and ask.
- it_alter_txn.rs: INSERT, ALTER, INSERT, SELECT, ROLLBACK TO, COMMIT in one block for paths 4 to 6; ALTER twice in one block.
- it_alter_writers.rs (Sim tasks): 6 writers and 2 readers beside each path; no row is lost, readers never wait.
- it_alter_branches.rs: two branches add different columns to one table at once and ids never clash; parent and child keep rows and schema when the other rewrites and frees its old copy.
- model_alter.rs (model), 200 seeds: random ALTER, DML, savepoints and branches against a plain model of rows.
- crash_alter.rs, suite "alter": power cut at any disk call. Table, indexes and catalog rows are all old or all new; the old copy is reclaimed later.
- mem_alter.rs (memory): change int4 to int8 in 2 million rows with 64 MB, inside and outside a block; the heap stays in budget.
- it_alter.rs: every code of 2; a cast error in the last row changes nothing; full disk; cancel.

Check: `cargo xtask check sql --sim alter,catalog`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: enum changes (M13-S5), deferrable constraints (M13-S9), type changes beside writers, LOCK TABLE.

Done when: no seed shows a half-changed table or a lost row, and every recorded answer matches. A justified difference stays out of the script and goes into M13-S4.md.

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

## M13-S5 Arrays, enums and JSON operators

- **Kind:** Build
- **Category:** SQL types
- **Stage:** 2
- **Runs after:** M13-S1

### Files

- Change: `crates/sql/src/types/array.rs`
- Change: `crates/sql/src/types/enumtype.rs`
- Change: `crates/sql/src/types/range_stub.rs`
- Change: `crates/sql/src/bind/typed.rs`
- Change: `crates/sql/src/expr/array.rs`
- Change: `crates/sql/src/expr/agg.rs`
- Change: `crates/sql/src/expr/func/arrayfn.rs`
- Change: `crates/sql/src/expr/func/jsonfn.rs`
- Change: `crates/sql/src/exec/funcscan.rs`
- Add: `crates/sql/tests/it_arrays.rs`
- Add: `crates/sql/tests/it_enums.rs`
- Add: `crates/sql/tests/it_json.rs`
- Add: `crates/sql/tests/it_funcscan.rs`
- Add: `crates/sql/tests/prop_arrays.rs`
- Add: `crates/sql/tests/mem_arrays.rs`
- Add: `crates/sql/tests/fixtures/pg18-arrays-json.cases`
- Add: `crates/sql/tests/fixtures/pg18-arrays-json.tsv`
- Add: `compat/pgdiff/scripts/m13-arrays-json.sql`
- Add: `crates/sql/tests/slt/m13-arrays-json.slt`
- Add: `fuzz/corpus/array_text/`
- Add: `fuzz/corpus/array_binary/`
- Add: `fuzz/corpus/json_ops/`

### How

1. Read, write, compare and index into arrays, in PostgreSQL's text and binary forms.
2. Let functions return rows, in `FROM` and in the select list, one batch at a time.
3. Create enum types whose stored number already sorts in the declared order.
4. Add the JSON operators and functions that ORMs send.
5. Compare each answer with a real PostgreSQL 18.

### Why

ORMs use arrays to ask about many ids at once, enums for choices and JSON for loose data. Their own look at the system tables uses arrays in nearly every query.

### Impact

`= ANY($1)`, `unnest`, `CREATE TYPE ... AS ENUM` and `data->>'key'` work. It unblocks M13-S6 and M13-S7. Red tier: enum numbers and array bytes are stored in tables.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S5 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B1, B2 and B9; docs/catalog.md, sections on types and array bytes (from M13-S1); docs/decisions/M13-S1.md; crates/sql/src/types/ (array.rs holds the stored form, complete), types/json.rs, bind/typed.rs, bind/coerce.rs, expr/tree.rs, expr/agg.rs, expr/func.rs, exec/funcscan.rs; compat/pgdiff/README.md and record.sh; PostgreSQL 18 documentation, chapters 8.7, 8.14, 8.15, 9.16, 9.19, 9.21 and 9.26.

Goal: Arrays, enum types, JSON operators and functions that return rows, with PostgreSQL's results, formats and error codes.

Files:
  - Change crates/sql/src/types/array.rs, crates/sql/src/types/enumtype.rs, crates/sql/src/types/range_stub.rs, crates/sql/src/bind/typed.rs, crates/sql/src/expr/array.rs, crates/sql/src/expr/agg.rs, crates/sql/src/expr/func/arrayfn.rs, crates/sql/src/expr/func/jsonfn.rs, crates/sql/src/exec/funcscan.rs
  - Add crates/sql/tests/it_arrays.rs, crates/sql/tests/it_enums.rs, crates/sql/tests/it_json.rs, crates/sql/tests/it_funcscan.rs, crates/sql/tests/prop_arrays.rs, crates/sql/tests/mem_arrays.rs
  - Add crates/sql/tests/fixtures/pg18-arrays-json.cases, crates/sql/tests/fixtures/pg18-arrays-json.tsv, compat/pgdiff/scripts/m13-arrays-json.sql, crates/sql/tests/slt/m13-arrays-json.slt
  - Add fuzz/corpus/array_text/, fuzz/corpus/array_binary/, fuzz/corpus/json_ops/

Build:
1. array.rs, text: {1,NULL,"a b"}, nested braces, bounds such as [0:1]={5,6}. On output quote an element that is empty, equals NULL in any case, or holds a brace, comma, quote, backslash or space; print bounds only when one is not 1. int2vector and oidvector print "1 2" and start at 0. Bad text or uneven rows are 22P02; over 6 dimensions or 134,217,727 elements 54000.
2. array.rs, binary: dimensions, null flag, element oid (i32 each), then length and lower bound per dimension, then length and bytes per element, -1 for null. A wrong element oid is 42804, any other fault 22P03. Check counts against the bytes left before allocating.
3. bind/typed.rs and expr/array.rs: ARRAY[...] takes its type by the rules of UNION (empty without a cast: 42P18), ARRAY(subquery) gives {} for no rows, a[i] and a[i:j] (null outside the bounds), casts element by element, op ANY and op ALL over arrays with three-valued logic. x = ANY(array) with a constant or parameter becomes the same plan as x IN (...), so it uses keys and indexes. A parameter compared through ANY gets the array type of the other side. Assigning to one element in UPDATE is 0A000.
4. Compare arrays by array::sort_key: elements in order, null last, then count, dimensions and bounds. Grouping, DISTINCT, ORDER BY and = use it. An array column in a key or a btree index is 0A000.
5. arrayfn.rs: array_length, array_ndims, array_dims, array_lower, array_upper, cardinality, array_append, array_prepend, array_cat, ||, array_remove, array_replace, array_position, array_positions, array_to_string, string_to_array, array_fill, trim_array, @>, <@, &&. agg.rs: array_agg, json_agg, jsonb_agg, json_object_agg, jsonb_object_agg (no rows give null). The operator does ORDER BY, DISTINCT and FILTER already. States grow on its reservation; OverBudget is 53200.
6. funcscan.rs. FunctionScan runs functions in FROM: arguments may use tables to their left, WITH ORDINALITY adds an int8, several functions in one unnest or ROWS FROM run side by side, short ones padded with null. ProjectSet does the same for the select list. Both make at most 1,024 rows per call and never hold a whole result. Functions: unnest, generate_series (int4, int8, numeric, timestamp, timestamptz; step 0 is 22023), generate_subscripts, string_to_table, json_array_elements, json_array_elements_text, json_each, json_each_text, json_object_keys and their jsonb twins.
7. enumtype.rs: CREATE TYPE ... AS ENUM, ALTER TYPE ADD VALUE [IF NOT EXISTS] [BEFORE | AFTER], RENAME VALUE, RENAME TO, DROP TYPE [CASCADE]. A label's stored I64 is its place times 2^32. A new value takes the middle between its neighbours, or goes 2^32 past the first or last; when no number is left it is 54000 with a hint to make a new type. Numbers never change, so keys and indexes hold. CREATE needs CREATE on the schema, the others the owner. Labels over 63 bytes are 42602, a double label or type name 42710, DROP with columns left 2BP01. Unknown label on input: 22P02 `invalid input value for enum mood`. A stored number without a label is Corrupt. Text and binary form are the label. Functions enum_range, enum_first, enum_last.
8. jsonfn.rs, for json and jsonb: -> ->> #> #>> (negative index from the end; no match is null; json keeps its spelling), and for jsonb @> <@ ? ?| ?& || - #- with PostgreSQL's containment rules ('["a"]' @> '"a"' is true at the top level only). to_json, to_jsonb, row_to_json, json_build_object, json_build_array, json_object, jsonb_set, jsonb_insert, jsonb_strip_nulls, jsonb_pretty, the typeof, array_length and extract_path functions and their twins. A whole row t inside row_to_json, to_jsonb or json_agg becomes an object of its columns. jsonb sorts Object > Array > Boolean > Number > String > null. jsonpath (@?, @@, jsonb_path_*), JSON_TABLE and subscripts on jsonb are 0A000. Depth limit 1,000 as in types/json.rs.
9. range_stub.rs: a table of PostgreSQL's type names that we lack (ranges, inet, cidr, macaddr, money, xml, point and the like). Using one is 0A000 `type "inet" is not supported`; other unknown names stay 42704.
10. A value over 256 MB is 54000. Growing results call scratch.charge first. Errors never quote a value.

Tests to write:
- it_arrays.rs, it_json.rs: every line of the fixture, at least 700 cases, recorded with record.sh. If no PostgreSQL 18 is at hand, stop and ask. Never write a .tsv or .slt by hand.
- m13-arrays-json.sql: queries as ORMs send them: unnest WITH ORDINALITY, array_agg(x ORDER BY y), = ANY with a prepared parameter, json_build_object inside LEFT JOIN LATERAL.
- it_enums.rs: 32 values added in one gap work, the next is 54000; ORDER BY and a range on an indexed enum follow the declared order after ADD VALUE BEFORE; a type of a branch is unknown on main; ADD VALUE rolled back.
- it_funcscan.rs: 0 rows, uneven functions, LIMIT over generate_series(1, 10^12) ends at once, cancel.
- prop_arrays.rs (property): text and binary round trips for each element type and up to 6 dimensions; sort_key against an element by element comparison.
- mem_arrays.rs (memory): unnest of 1 million elements, array_agg over a small budget: bounded, or 53200 with nothing still reserved.

Check: `cargo xtask check sql --fuzz array_text,array_binary,json_ops`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: GIN indexes on arrays and JSON (no milestone builds them yet), ranges, domains, composite types, functions of the catalog (M13-S3), LATERAL subqueries themselves (M11).

Done when: every recorded answer matches, and no value grows without a reservation. A justified difference stays out of the script and goes into M13-S5.md.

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

## M13-S9 RETURNING, ON CONFLICT, deferred foreign keys, cursors and advisory locks

- **Kind:** Build
- **Category:** SQL execution
- **Stage:** 2
- **Runs after:** M13-S1

### Files

- Change: `crates/sql/src/bind/upsert.rs`
- Change: `crates/sql/src/bind/constraint.rs`
- Change: `crates/sql/src/exec/upsert.rs`
- Change: `crates/sql/src/exec/dml.rs`
- Change: `crates/sql/src/constraint/deferred.rs`
- Change: `crates/sql/src/constraint/foreign.rs`
- Change: `crates/sql/src/txn/advisory.rs`
- Change: `crates/sql/src/txn/isolation.rs`
- Change: `crates/sql/src/parse/cursor_stmt.rs`
- Change: `crates/sql/src/session/cursor.rs`
- Change: `crates/sql/src/session/portal.rs`
- Add: `crates/sql/tests/it_returning.rs`
- Add: `crates/sql/tests/it_upsert.rs`
- Add: `crates/sql/tests/it_deferred.rs`
- Add: `crates/sql/tests/it_cursors.rs`
- Add: `crates/sql/tests/it_advisory.rs`
- Add: `crates/sql/tests/model_upsert.rs`
- Add: `crates/server/tests/it_cursors_wire.rs`
- Add: `compat/pgdiff/scripts/m13-writes.sql`
- Add: `crates/sql/tests/slt/m13-writes.slt`

### How

1. Let `INSERT`, `UPDATE` and `DELETE` return the rows they changed.
2. Turn an insert that meets an existing row into an update or into nothing, also when two sessions race.
3. Check foreign keys at `COMMIT` when they are declared that way.
4. Hand out a query's rows in portions through a named cursor, also after the transaction ended.
5. Add locks on plain numbers, which migration tools use to keep out a second run.

### Why

The ORMs read their new keys through `RETURNING`. Django makes each foreign key deferred and reads long results through cursors, and Prisma starts each migration with an advisory lock. Without these none of them gets past its first command.

### Impact

ORMs can save objects, merge rows, load data in any order and protect a migration run. It unblocks M13-S6 and M13-S7. Red tier: it decides which rows are written and moves an integrity check to `COMMIT`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S9 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B5, B9 to B11 and C6; docs/decisions/M11-S8.md, M12-S2.md, M12-S4.md, M12-S10.md and M13-S1.md; crates/sql/src/exec/dml.rs, exec/changes.rs, exec/spill.rs (RowStore), constraint/, index/lookup.rs, txn/, session/portal.rs, bind/dml.rs; crates/server/src/pgservice.rs; PostgreSQL 18 documentation, the pages of INSERT, SET CONSTRAINTS and DECLARE, and chapters 6.4 and 13.3.5.

Goal: RETURNING, ON CONFLICT, foreign keys checked at COMMIT, cursors and advisory locks, as PostgreSQL has them, also under concurrent use.

Files:
  - Change crates/sql/src/bind/upsert.rs, crates/sql/src/bind/constraint.rs, crates/sql/src/exec/upsert.rs, crates/sql/src/exec/dml.rs, crates/sql/src/constraint/deferred.rs, crates/sql/src/constraint/foreign.rs, crates/sql/src/txn/advisory.rs, crates/sql/src/txn/isolation.rs, crates/sql/src/parse/cursor_stmt.rs, crates/sql/src/session/cursor.rs, crates/sql/src/session/portal.rs
  - Add crates/sql/tests/it_returning.rs, crates/sql/tests/it_upsert.rs, crates/sql/tests/it_deferred.rs, crates/sql/tests/it_cursors.rs, crates/sql/tests/it_advisory.rs, crates/sql/tests/model_upsert.rs, crates/server/tests/it_cursors_wire.rs
  - Add compat/pgdiff/scripts/m13-writes.sql, crates/sql/tests/slt/m13-writes.slt

Build:
1. RETURNING: any expression over the target table, and over FROM or USING tables; * means the target's visible columns, then those of the others. It sees the row as stored, DELETE the old one. OLD and NEW as in PostgreSQL 18 (OLD is null for a fresh insert). It needs SELECT on the columns it reads. Rows go out only when no rerun can follow (M12-S2). INSERT ... SELECT ... ORDER BY draws sequence numbers and returns rows in that order: SQLAlchemy matches keys to objects by it.
2. ON CONFLICT, binding. The target (columns or expressions, WHERE for partial indexes) must match a valid unique index or the primary key as a set, else 42P10 "there is no unique or exclusion constraint matching the ON CONFLICT specification". ON CONSTRAINT name: 42704 when missing. DO UPDATE without a target is 42601. DO NOTHING without one watches every unique index. In SET and WHERE the table and excluded are visible. Needs INSERT, UPDATE, and SELECT for what is read.
3. ON CONFLICT, running, per batch: fill defaults (numbers drawn stay used), NOT NULL and CHECK first, then look up the watched keys with get_many. For each call try_insert, or acquire Update on the row that exists; a wait runs the statement again (M12-S10). Free key: insert. Taken, DO NOTHING: skip, no row returned. Taken, DO UPDATE: evaluate WHERE and SET on the row that exists, then go through the normal update path with indexes and foreign keys. A row this statement already inserted or updated is 21000 "ON CONFLICT DO UPDATE command cannot affect row a second time"; with DO NOTHING it is skipped. A row committed after the snapshot: rerun at READ COMMITTED, 40001 above. Other unique indexes still give 23505. The count is inserted plus updated.
4. Deferred checks. bind/constraint.rs accepts DEFERRABLE and INITIALLY DEFERRED for foreign keys, in CREATE and ALTER TABLE; for unique and primary keys it stays 0A000. Keep no list of rows: when a check is due, walk the transaction's write set. For each new or changed child key take KeyShare on the parent and look for it in the newest committed state with the transaction's own writes on top; for each removed parent key look for children in the same way. Only NO ACTION waits; the other actions run at once. Due means COMMIT, or SET CONSTRAINTS { ALL | names } IMMEDIATE. A fault is 23503, and COMMIT then rolls back. COMMIT may wait for a lock: return its ticket like a statement. SET CONSTRAINTS outside a block is warning 25P01, an unknown name 42704, a constraint that is not deferrable 42809.
5. Cursors: DECLARE name [NO SCROLL] CURSOR [WITH HOLD] FOR query, with parameters; FETCH and MOVE with NEXT, a count, ALL, FORWARD; CLOSE name or ALL. They share a map with wire portals: psycopg describes a cursor as a portal. Name in use 42P03, unknown 34000, without HOLD outside a block 25P01. SCROLL, BINARY, WHERE CURRENT OF and backward moves are 0A000, or 55000 "cursor can only scan forward" at FETCH. WITH HOLD: at COMMIT the remaining rows go into a RowStore, then the snapshot is released; an error there fails the COMMIT; a rollback removes the cursor. temp_file_limit applies. DISCARD ALL closes all.
6. Advisory locks: pg_advisory_lock, pg_try_advisory_lock, pg_advisory_unlock, pg_advisory_unlock_all, pg_advisory_xact_lock, pg_try_advisory_xact_lock and the _shared forms, each for one bigint or two ints (two key spaces), separate per branch. Session locks are counted and survive ROLLBACK; transaction locks end with it, and at ROLLBACK TO. Unlocking what is not held returns false with a warning (01000). A statement that waited runs again from its start: first set the session's counts back to its Mark, at its end release what it did not ask for again. lock_timeout 55P03, deadlock 40P01, a full lock table 53200. They end with the connection.
7. UNLISTEN * is accepted (asyncpg sends it, and nobody can listen). LISTEN and NOTIFY stay 0A000.

Tests to write:
- m13-writes.sql: 200 statements on items 1 to 5. Record the .slt from PostgreSQL 18; if none is at hand, stop and ask.
- it_returning.rs: 100,000 rows with a small budget; a rerun returns each row once; no SELECT privilege.
- it_upsert.rs: two sessions, one key, all levels; partial and expression indexes; each code.
- model_upsert.rs (model), 200 seeds: 6 Sim tasks raise counters by upsert and delete at random. No upsert lost, no 23505, no duplicate.
- it_deferred.rs: child before parent, two tables that need each other, a parent deleted and inserted again, SET CONSTRAINTS both ways, savepoints; another session deletes the parent just before COMMIT: never an orphan.
- it_cursors.rs: HOLD over COMMIT, later changes unseen; 1 million rows in 1 MB. it_cursors_wire.rs: DECLARE, Describe portal, FETCH with binary results.
- it_advisory.rs: 40 sessions wait for one lock with 4 workers and all finish; a killed client frees it; counts after a wait; a circle of one advisory and one row lock.

Check: `cargo xtask check sql server --sim txn`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Do not build: MERGE, INSERT inside WITH, deferrable unique keys, triggers, row security on these paths (M15).

Done when: the model loses no upsert, no orphan survives a COMMIT, and every recorded answer matches. A justified difference stays out of the script and goes into M13-S9.md.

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

## M13-S6 SQLAlchemy, Alembic and Django suites

- **Kind:** Build
- **Category:** Compatibility tests
- **Stage:** 3
- **Runs after:** M13-S2, M13-S3, M13-S4, M13-S5, M13-S9

### Files

- Change: `compat/sqlalchemy/run.sh`
- Change: `compat/django/run.sh`
- Change: `compat/sqlalchemy/gaps.toml`
- Change: `compat/django/gaps.toml`
- Add: `compat/sqlalchemy/README.md`
- Add: `compat/sqlalchemy/requirements.txt`
- Add: `compat/sqlalchemy/fetch.sh`
- Add: `compat/sqlalchemy/upstream.txt`
- Add: `compat/sqlalchemy/app/`
- Add: `compat/django/README.md`
- Add: `compat/django/requirements.txt`
- Add: `compat/django/fetch.sh`
- Add: `compat/django/upstream.txt`
- Add: `compat/django/app/`
- Add: `compat/pgdiff/scripts/m13-tools-python.sql`
- Add: `crates/sql/tests/slt/m13-tools-python.slt`
- Change: `crates/sql/src/syscat/class.rs`
- Change: `crates/sql/src/syscat/constraints.rs`
- Change: `crates/sql/src/syscat/functions.rs`
- Change: `crates/sql/src/syscat/deparse.rs`
- Change: `crates/sql/src/ddl/alter.rs`
- Change: `crates/sql/src/ddl/rewrite.rs`
- Change: `crates/sql/src/constraint/deferred.rs`
- Change: `crates/sql/src/session/cursor.rs`

### How

1. Write one small application per ORM, with migrations that touch every kind of schema change.
2. Run the migrations up, down and up again, on us and on a real PostgreSQL 18, and compare what the tool then sees.
3. Run the projects' own PostgreSQL tests against us, from a pinned and checked download.
4. Put each missing feature in a list with its error text. A test that fails for another reason fails the suite.
5. Kill the server in the middle of a migration and look at what is left.

### Why

Our own tests check what we thought of. These projects have years of tests that say what a PostgreSQL database must do for them.

### Impact

SQLAlchemy, Alembic and Django run their migrations unmodified, every night. It unblocks M13-S8. Amber tier: no new bytes on disk, but read the gap lists. A wrong answer may never stand there.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S6 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, A9, B7, B10 and B12; DATABASE_SPEC.md 5, row "ORM support", and 8; compat/lib.sh, compat/gaps.py, compat/probes/ (from M13-S1 and M13-S2); compat/drivers/run.sh as a pattern; compat/pgdiff/README.md; docs/decisions/M13-S2.md to M13-S5.md and M13-S9.md; the documentation of the pinned versions of SQLAlchemy, Alembic and Django.

Goal: Prove that SQLAlchemy with Alembic, and Django, run migrations and everyday queries on us as they do on PostgreSQL 18, and keep proving it every night.

Files:
  - Change compat/sqlalchemy/run.sh, compat/django/run.sh, compat/sqlalchemy/gaps.toml, compat/django/gaps.toml
  - Add compat/sqlalchemy/README.md, compat/sqlalchemy/requirements.txt, compat/sqlalchemy/fetch.sh, compat/sqlalchemy/upstream.txt, compat/sqlalchemy/app/
  - Add compat/django/README.md, compat/django/requirements.txt, compat/django/fetch.sh, compat/django/upstream.txt, compat/django/app/
  - Add compat/pgdiff/scripts/m13-tools-python.sql, crates/sql/tests/slt/m13-tools-python.slt
  - Change, only to repair what a suite shows: crates/sql/src/syscat/class.rs, crates/sql/src/syscat/constraints.rs, crates/sql/src/syscat/functions.rs, crates/sql/src/syscat/deparse.rs, crates/sql/src/ddl/alter.rs, crates/sql/src/ddl/rewrite.rs, crates/sql/src/constraint/deferred.rs, crates/sql/src/session/cursor.rs

Build:
1. Pins: the newest stable SQLAlchemy 2, Alembic, Django, psycopg 3, asyncpg and pytest of the day, with hashes in requirements.txt (pip install --require-hashes). fetch.sh downloads the source archives of the three projects from PyPI or their release page into target/compat/, checks a SHA-256 written in the script, and stops on a mismatch. Licences: SQLAlchemy, Alembic MIT; Django BSD-3-Clause. Check them in the archives and note them in README.md. Nothing downloaded is committed.
2. run.sh: `run.sh [--target ours|postgres] [--only app|upstream]`. It uses compat/lib.sh to start our server, or PostgreSQL 18 from PG18_BIN, on a free port in a temporary folder, with branches on. Every suite must pass on postgres first; a test that fails there is left out of upstream.txt with a comment. Results are JUnit files; compat/gaps.py judges them. Exit 0 only when nothing unexpected happened.
3. gaps.toml entry: test id, SQLSTATE, start of the error text, reason. gaps.py fails on a failure without entry, on an entry whose test passes, and on a failure with another SQLSTATE or text. An entry needs SQLSTATE 0A000. A wrong result, a hang, XX000 or a lost connection can never be an entry: repair it or stop.
4. sqlalchemy/app: models with every column type we have, serial and identity keys, a composite key, enum, array, jsonb, unique, check and partial indexes, an expression index, foreign keys with each action, comments, a second schema. At least 12 Alembic revisions: add, drop and rename columns and tables, change types with and without USING, change nullable and defaults, rename constraints, add an enum value, move data with SQL in the same revision. Steps: upgrade one by one, `alembic check` finds nothing to do, downgrade to base, upgrade to head, then write what Inspector returns (get_multi_* for all kinds) as sorted JSON. The JSON of ours and of PostgreSQL 18 must be equal.
5. Error fields: a duplicate key, a missing parent, a failed CHECK and a null in a NOT NULL column give the same schema, table, column and constraint names (psycopg's diag, asyncpg's attributes) as PostgreSQL 18. Everyday use, with psycopg and with asyncpg: insert of 5,000 objects (insertmanyvalues; the returned keys belong to the right objects), on_conflict_do_update, streaming with yield_per, savepoints, with_for_update(skip_locked=True), JSON and array filters, a pool of 10 connections that is reset between uses. asyncpg looks up enum types with WITH RECURSIVE, which we do not run before M30 (planned in M25): that is a gap entry.
6. django/app: models with AutoField, BigAutoField, UUID, DecimalField, PositiveIntegerField, JSONField, ArrayField, db_index on CharField (it makes varchar_pattern_ops indexes), UniqueConstraint with condition, CheckConstraint, ManyToMany, db_comment. At least 10 migrations, one with RunPython between two schema changes, one with atomic = False and AddIndexConcurrently. Steps: migrate, `makemigrations --check`, `sqlmigrate` for all, migrate to zero, migrate again, inspectdb equal to that of PostgreSQL 18, loaddata with forward references (deferred foreign keys), iterator() over 50,000 rows (server-side cursor), bulk_create with update_conflicts, select_for_update.
7. Upstream tests, listed in upstream.txt with the reason for each choice: SQLAlchemy test/dialect/test_suite.py and test/dialect/postgresql/; Alembic tests/test_postgresql.py and its autogenerate tests; Django schema, migrations, introspection, inspectdb, constraints, backends, transactions, bulk_create, select_for_update, aggregation, expressions, model_fields, get_or_create. Django and SQLAlchemy want databases of their own. We have one database, so use branches made before the run (postgres@test1, postgres@test2) with --keepdb; if a tool insists on CREATE DATABASE, note it as a gap.
8. Kill test: 20 times, kill -9 the server at a random moment of a migration run, start it, look at the version table and the reflected schema: they must belong to the same revision. Then the run continues to the end.
9. Branch test: migrate postgres@next, see main unchanged through the ORM, then branch_fast_forward('main', 'next') and see the new schema there.
10. Repair: m13-tools-python.sql starts as a copy of compat/probes/python.sql, the statements the tools and psql send. For each product fault first add the smallest SQL to it, record the .slt from PostgreSQL, then fix it in the files above. If the cause lies in another file, stop and name file and statement. Do not work around it in the application.

Tests to write:
- The suites themselves, m13-tools-python.slt, and crates/sql/tests/regress_m13_s6.rs for faults that SQL text cannot show.
- gaps.toml planted check, run once and described in README.md: a removed entry and a changed error text both make run.sh fail.

Check: `cargo xtask check sql && compat/sqlalchemy/run.sh && compat/django/run.sh`, and both once with --target postgres (PG18_BIN set, in the Linux machine).

Do not build: CREATE DATABASE, ranges, extensions, a patched ORM or a dialect of our own.

Done when: all steps pass on both targets, the JSON files are equal, and each gap has SQLSTATE 0A000 and a reason. Report the number of upstream tests passed, skipped and in the gap list, as counted by gaps.py.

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

## M13-S7 Prisma, Drizzle and other Node suites

- **Kind:** Build
- **Category:** Compatibility tests
- **Stage:** 3
- **Runs after:** M13-S2, M13-S3, M13-S4, M13-S5, M13-S9

### Files

- Change: `compat/prisma/run.sh`
- Change: `compat/drizzle/run.sh`
- Change: `compat/prisma/gaps.toml`
- Change: `compat/drizzle/gaps.toml`
- Add: `compat/prisma/README.md`
- Add: `compat/prisma/package.json`
- Add: `compat/prisma/package-lock.json`
- Add: `compat/prisma/app/`
- Add: `compat/drizzle/README.md`
- Add: `compat/drizzle/package.json`
- Add: `compat/drizzle/package-lock.json`
- Add: `compat/drizzle/app/`
- Add: `compat/nodeorms/README.md`
- Add: `compat/nodeorms/run.sh`
- Add: `compat/nodeorms/gaps.toml`
- Add: `compat/nodeorms/package.json`
- Add: `compat/nodeorms/package-lock.json`
- Add: `compat/nodeorms/app/`
- Add: `compat/pgdiff/scripts/m13-tools-node.sql`
- Add: `crates/sql/tests/slt/m13-tools-node.slt`
- Change: `crates/sql/src/syscat/info_schema.rs`
- Change: `crates/sql/src/syscat/types.rs`
- Change: `crates/sql/src/syscat/roles.rs`
- Change: `crates/sql/src/expr/func/jsonfn.rs`
- Change: `crates/sql/src/expr/func/arrayfn.rs`
- Change: `crates/sql/src/exec/funcscan.rs`
- Change: `crates/sql/src/exec/upsert.rs`
- Change: `crates/sql/src/bind/upsert.rs`
- Change: `crates/sql/src/txn/advisory.rs`

### How

1. Write one small application per tool, with the same tables and a chain of migrations.
2. Run each tool's own commands: create, apply, compare, read back, reset.
3. Use a branch as the empty second database that Prisma wants for its checks.
4. Compare what each tool reads back with what it reads from a real PostgreSQL 18.
5. Do a shorter round for TypeORM, Sequelize and Knex.

### Why

Many new web applications start with one of these tools. They look at a database in other ways than the Python tools do, so passing one side says little about the other.

### Impact

The Node half of the ORM row in the spec is proven every night. It unblocks M13-S8. Amber tier: tests and small repairs. Read the gap lists.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S7 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, A9, B7, B10 and B12; DATABASE_SPEC.md 5, row "ORM support", and 8; compat/lib.sh, compat/gaps.py, compat/probes/ (from M13-S1 and M13-S3); compat/drivers/run.sh and compat/drivers/node/ as patterns; compat/pgdiff/README.md; docs/decisions/M13-S2.md to M13-S5.md and M13-S9.md; the documentation and `--help` of the pinned versions of prisma and drizzle-kit, because their commands and configuration files change between major versions.

Goal: Prove that Prisma and Drizzle, and in a shorter round TypeORM, Sequelize and Knex, run migrations and everyday queries on us as on PostgreSQL 18, every night.

Files:
  - Change compat/prisma/run.sh, compat/drizzle/run.sh, compat/prisma/gaps.toml, compat/drizzle/gaps.toml
  - Add compat/prisma/README.md, compat/prisma/package.json, compat/prisma/package-lock.json, compat/prisma/app/
  - Add compat/drizzle/README.md, compat/drizzle/package.json, compat/drizzle/package-lock.json, compat/drizzle/app/
  - Add compat/nodeorms/README.md, compat/nodeorms/run.sh, compat/nodeorms/gaps.toml, compat/nodeorms/package.json, compat/nodeorms/package-lock.json, compat/nodeorms/app/
  - Add compat/pgdiff/scripts/m13-tools-node.sql, crates/sql/tests/slt/m13-tools-node.slt
  - Change, only to repair what a suite shows: crates/sql/src/syscat/info_schema.rs, crates/sql/src/syscat/types.rs, crates/sql/src/syscat/roles.rs, crates/sql/src/expr/func/jsonfn.rs, crates/sql/src/expr/func/arrayfn.rs, crates/sql/src/exec/funcscan.rs, crates/sql/src/exec/upsert.rs, crates/sql/src/bind/upsert.rs, crates/sql/src/txn/advisory.rs

Build:
1. Pins: the newest stable release of the day of prisma, @prisma/client and its pg adapter, drizzle-orm, drizzle-kit, pg, postgres, typeorm, sequelize, knex, in lock files; install only with `npm ci`. Prisma's install downloads its schema engine; keep it in the npm cache of the job and note version and checksum in README.md. Turn off telemetry with the variables each tool documents. Licences: Prisma and Drizzle Apache-2.0, the other three MIT; check them in node_modules and note them. node_modules is never committed.
2. run.sh as in the other suites: `run.sh [--target ours|postgres]`, compat/lib.sh for the server, node's own test runner with JUnit output, compat/gaps.py as judge. Everything must pass on postgres first. A gap needs SQLSTATE 0A000 and a reason; a wrong result, a hang, XX000 or a lost connection is never a gap.
3. The application, the same tables in every tool: users, posts, tags with a join table, an enum, a text array, jsonb, numeric(12,2), timestamptz with default now(), uuid with default gen_random_uuid(), a composite unique key, a foreign key with ON DELETE CASCADE and one with SET NULL, an index on two columns with one descending, a second schema.
4. prisma/app: at least 8 migrations made by the pinned tool. Steps: `migrate deploy`; `migrate status` clean; `migrate diff` between database and schema file gives exit code 0 with --exit-code; `db pull` equals the pull from PostgreSQL 18; `db push` of a changed schema; `migrate reset --force` (DROP SCHEMA ... CASCADE); `migrate deploy` twice at the same moment: the advisory lock lets one wait and both end well; a migration that fails half-way leaves nothing of itself and `migrate resolve` works.
5. The shadow database: create a branch `shadow` from an empty main and set the shadow URL to the database name postgres%40shadow. `migrate dev` needs a terminal, so run it under `script`. It must detect a hand-edited database. Leaving the shadow URL out ends in Prisma's error about CREATE DATABASE: that is a gap entry with the hint to use a branch.
6. Prisma client: nested create, connectOrCreate, upsert, createManyAndReturn, updateMany, include and select over three levels, filters on JSON and lists, cursor paging, groupBy, interactive transactions with a conflict that is retried (P2034), $queryRaw with arrays, 50 queries at once. Errors P2002, P2003 and P2011 carry the same meta as on PostgreSQL 18, and an error of pg the same schema, table, column and constraint.
7. drizzle/app: `drizzle-kit generate`, `migrate` (it makes the schema drizzle), `push` twice (the second finds nothing to do), `pull` equal to the pull from PostgreSQL 18, `check`. Relational queries with `with` over three levels (json_build_array and json_agg inside LEFT JOIN LATERAL), insert with returning, onConflictDoUpdate, transactions with savepoints, prepared statements, both with pg and with postgres.
8. nodeorms/app: TypeORM migrations up, down and `schema:log` empty after synchronize; Sequelize sync, sync({ alter: true }) twice, findOrCreate, upsert; Knex migrate:latest, rollback --all, latest again with two processes at once. CREATE EXTENSION is a gap: configure the tools to use gen_random_uuid().
9. Kill test for prisma and drizzle: 20 times, kill -9 the server at a random moment of a deploy, start it again; the migration table and the schema belong together, and the next deploy ends well or names the failed migration.
10. Repair: m13-tools-node.sql starts as a copy of compat/probes/node.sql, the statements the tools send. For each product fault first add the smallest SQL to it, record the .slt from PostgreSQL, then fix it in the files above. If the cause lies in another file, stop and name file and statement. Never patch a tool in node_modules.

Tests to write:
- The suites themselves, m13-tools-node.slt, and crates/sql/tests/regress_m13_s7.rs for faults that SQL text cannot show.
- Once, described in README.md: a removed gap entry and a changed error text both make run.sh fail.

Check: `cargo xtask check sql && compat/prisma/run.sh && compat/drizzle/run.sh && compat/nodeorms/run.sh`, and each once with --target postgres (PG18_BIN set, in the Linux machine).

Do not build: CREATE DATABASE, extensions, PL/pgSQL (DO blocks are a gap), a fork or plug-in of a tool.

Done when: all steps pass on both targets, what the tools pull is equal on both, and each gap has SQLSTATE 0A000 and a reason. Report the counts that gaps.py prints.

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

## M13-S10 Tenants and run history from SQL

- **Kind:** Build
- **Category:** Privacy and audit
- **Stage:** 3
- **Runs after:** M13-S2, M13-S4, M13-S5, M13-S9

### Files

- Change: `crates/sql/src/domain/table.rs`
- Change: `crates/sql/src/domain/func.rs`
- Change: `crates/sql/src/domain/runs.rs`
- Change: `crates/sql/src/sqlstate.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/role/grant.rs`
- Change: `crates/sql/src/role/check.rs`
- Change: `crates/sql/src/constraint/check.rs`
- Change: `crates/sql/src/session/portal.rs`
- Change: `crates/sql/src/txn/statement.rs`
- Change: `crates/sql/src/exec/scan.rs`
- Change: `crates/sql/src/exec/indexjoin.rs`
- Change: `crates/sql/src/index/lookup.rs`
- Add: `crates/sql/tests/it_tenants.rs`
- Add: `crates/sql/tests/it_domain_functions.rs`
- Add: `crates/sql/tests/it_domain_race.rs`
- Add: `crates/sql/tests/it_run_changes.rs`
- Add: `crates/sql/tests/leak_tenants.rs`

### How

1. Let `CREATE TABLE` name the column that says which tenant a row belongs to, and refuse every index and foreign key that would mix tenants.
2. Make and destroy a tenant's key with two functions that only a trusted role may call. Never make a tenant by accident.
3. When a key goes, stop every statement that still works on older data, so that nobody is shown half a tenant.
4. A question about one destroyed tenant is an error. A question about all tenants leaves its rows out.
5. List what one run changed, but only in tables the caller may read.

### Why

The engine can do both since M08, but an application speaks only SQL. "Delete this customer for good" and "what did this agent change" are questions it must be able to ask itself.

### Impact

Per-tenant deletion and the audit trail work through any PostgreSQL driver. It unblocks M13-S8. Red tier: it deletes data for good and decides who sees which change. Read `domain/func.rs` and the rights in `domain/runs.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S10 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A2, B5, B7 to B11 and C6; docs/encryption.md, sections on domains, destruction and limits; docs/catalog.md; docs/decisions/M12-S6.md, M12-S8.md, M12-S10.md and M13-S1.md; crates/sql/src/domain/ (from M13-S1), branchfn.rs and the files below; crates/engine/src/crypt/domain.rs and commit/audit.rs.

Goal: Let SQL give each tenant of a table its own key, destroy that key, and list what one run changed.

Files:
  - Change crates/sql/src/domain/table.rs, crates/sql/src/domain/func.rs, crates/sql/src/domain/runs.rs, crates/sql/src/sqlstate.rs, crates/sql/src/database.rs, crates/sql/src/bind/select.rs, crates/sql/src/role/grant.rs, crates/sql/src/role/check.rs
  - Change crates/sql/src/constraint/check.rs, crates/sql/src/session/portal.rs, crates/sql/src/txn/statement.rs, crates/sql/src/exec/scan.rs, crates/sql/src/exec/indexjoin.rs, crates/sql/src/index/lookup.rs
  - Add crates/sql/tests/it_tenants.rs, crates/sql/tests/it_domain_functions.rs, crates/sql/tests/it_domain_race.rs, crates/sql/tests/it_run_changes.rs, crates/sql/tests/leak_tenants.rs

Build:
1. table.rs, CREATE TABLE ... WITH (domain_column = a), checked in this order: experimental.encryption off is NotSupported naming it; an unencrypted database (Engine::domains() tells) 55000, hint: encryption is chosen when a database is created; no such column 42703; not text, varchar, uuid, int4 or int8 42804; not the first primary key column 42P16. Other parameters, and ALTER TABLE SET and RESET, stay 0A000: the choice is final.
2. table.rs, check(): the primary key must go on starting with the column, a unique index must contain it, and a foreign key to such a table must pair its domain column with the child's own, of one type. An ordinary table would keep tenant keys in the open and dangle after a destruction. A foreign key to an ordinary table is fine. Refusals are 0A000, for a foreign key `foreign key "c" would cross encryption domains`.
3. Writes never create a domain: a mistyped tenant id would get its own key and pages. constraint/check.rs asks Engine::domain_id once per value in a batch, after NOT NULL, for every kind of write. Unknown: KD002 `new row for table "t" names a domain that does not exist`, hint `Create it first: SELECT domain_create(...)`. Destroyed: KD001 `the key of this domain was destroyed`. SqlError names schema, table and column; no message holds the tenant's name (A2).
4. A scan whose bounds fix the column to one constant or parameter of a destroyed domain is KD001. Anything wider (ranges, several values, joins) leaves its rows out. The join method must not change an answer: when get_many returns KeyDestroyed, scan.rs (IN), indexjoin.rs and lookup.rs ask each domain of the group alone and count a destroyed one as no match.
5. func.rs, on the path of the branch functions: domain_create(name) returns the id, domain_destroy(name, name_again) true. Both only as the single call of a SELECT outside a block, else 25001: no rollback undoes them. They act on all branches. domain_list(): id, name, created_at, destroyed_at, without domain 1; a destroyed one has no name. Codes: 42710 name in use, KD001 name destroyed, KD002 unknown, 22023 refused name; switch and unencrypted database as in 1.
6. Rights: superusers, and roles with EXECUTE on the function. grant.rs: GRANT and REVOKE EXECUTE ON FUNCTION for these three only, by a superuser (42501), on main, never to PUBLIC, else 0A000; table 62, kind f. check.rs always reads them from MAIN. Missing: 42501.
7. domain_destroy. Different names: 22023 "the names differ, nothing was destroyed". Already destroyed: call Engine::destroy_domain again to finish a half-done one, and give a notice. It cancels statements on older snapshots instead of waiting: one forgotten transaction must not hold up a deletion. Database keeps a counter, raised before and after Engine::destroy_domain, also after an error. A statement that reads a table with a domain column waits while it is odd (wait_until) and keeps its value with the snapshot. Portal::fetch compares before anything goes out, held cursors included. Changed: run again if no row went out (READ COMMITTED), else 40001 `could not serialize access because a domain was destroyed`. Once begun it ignores cancel. A notice says that older copies of keys/keyring still open older files.
8. runs.rs, run_changes(run): seq, changed_at, actor, table_name, operation, key jsonb. experimental.audit off: NotSupported naming it; empty name 22023. Stream Engine::changes_by_run of the session's branch (ORDER BY seq gives commit order). First walk table 22 once for storage to relation. A table's row: name, put (INSERT or UPDATE) or delete, and the key as an object (decode_key with latest_schema), null when hidden. Table 22: operation "schema" and the relation's name. Leave out indexes and other engine tables. Engine rows without a table (audit.list_changes off, destroyed domain) come with nulls for everybody: a gap must show.
9. Rights there: only tables the caller may SELECT now. A storage without relation (dropped or rewritten) shows to superusers only, table_name null. One notice says that rows may be missing whenever a table exists that the caller may not read, touched by the run or not. Tables under row security are left out by M15, in rls/apply.rs.

Tests to write:
- it_tenants.rs (encrypted engine on Sim): every refusal of 1 to 4 with code and names; pg_class.reloptions; rename, rewrite, TRUNCATE and a child branch keep the domain; hash join, index join and IN agree over a destroyed tenant; pg_stats shows no value of these tables.
- it_domain_functions.rs: no right, EXECUTE, REVOKE, in a block, on a branch, destroyed twice, a provider that fails half way and then works, a restart.
- it_domain_race.rs (Sim tasks, 200 seeds): readers at every level, held cursors and writers while domains come and go. Each finished result holds all rows of a tenant or none, no write to a destroyed one succeeds, nobody waits for ever.
- it_run_changes.rs: 3 runs, 4 tables, two roles; no index appears; dropped, rewritten and destroyed; a bulk commit; DDL; after a fast-forward.
- leak_tenants.rs: marker rows and names pass an index, ANALYZE, a spilled sort, failing statements and run_changes: no file, error, notice or log line holds one. Without encryption the same search must find them.

Check: `cargo xtask check sql --sim catalog,txn`

Hot path: `cargo xtask bench sql_point`, before and after.

Do not build: key rotation from SQL, tenant keys for existing tables, customer-held keys, row security (M15), clean-up of audit rows.

Done when: no seed shows half a tenant, and nobody sees a change without the right to its table.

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

## M13-S8 Run a real application

- **Kind:** Owner
- **Category:** Hands-on check
- **Stage:** 4
- **Runs after:** M13-S6, M13-S7, M13-S10

### Files

- Add: `docs/decisions/M13-S8.md`
- Add: `compat/applications/gaps.toml`
- Change: `compat/known-gaps.md`

### How

1. Read the list of known gaps that the suites left.
2. Take one real application per ORM and point it at your own server instead of PostgreSQL.
3. Run its migrations, use it for a while, and restart the server in between.
4. Do one migration on a branch first, look at the result, then move main to it.
5. Paste the prompt with what you saw.

### Why

The suites hold small applications that we wrote. A program that somebody else wrote for PostgreSQL asks for things nobody here thought of.

### Impact

You know which applications run, which do not, and why. It completes M13, and M17 can count the ORM row as shown by hand. Green tier: it records results and changes no code.

### Owner checklist

- [ ] Print the gaps: `python3 compat/gaps.py table compat/*/gaps.toml`. Good result: each line has a feature you can name, an error with SQLSTATE 0A000 and a reason. If a line describes a wrong answer instead of a refusal, stop here and send it back to M13-S6 or M13-S7.
- [ ] Start a server with a new folder, as in M12-S9: `mkdir -p ~/try13/data && printf '[experimental]\nserver = true\nbranches = true\n' > ~/try13/data/config.toml && printf 'first-pass-1' > ~/try13/pw && chmod 600 ~/try13/pw`, then `cargo build --release -p cli && target/release/offshootdb serve --data-dir ~/try13/data --init-password-file ~/try13/pw`. The address for every application below is `postgresql://postgres:first-pass-1@127.0.0.1:5432/postgres`.
- [ ] psql feels right: `\d`, `\dt`, `\l`, then `CREATE TABLE note (id serial PRIMARY KEY, body text NOT NULL, tag text UNIQUE);` and `\d note`. You see three columns, the default `nextval('note_id_seq'::regclass)` and two indexes. `DROP TABLE note;`.
- [ ] Choose one application per ORM, best one of your own. Otherwise, for example: SQLAlchemy with Alembic, `fastapi/full-stack-fastapi-template`; Django, `healthchecks/healthchecks`; Prisma, `umami-software/umami`; Drizzle, `nextjs/saas-starter`. Check on the project's page that it still uses that ORM with PostgreSQL, and read its licence. Clone them outside this repository. Never copy their code into it.
- [ ] For each: write down the commit, put the address above into its settings, and run its own migration command (`alembic upgrade head`, `python manage.py migrate`, `npx prisma migrate deploy`, `npx drizzle-kit migrate`). Good result: it ends without an error. Then `\dt` in psql shows its tables. Use a new server folder or `DROP SCHEMA public CASCADE; CREATE SCHEMA public;` between two applications.
- [ ] Use each for fifteen minutes in the browser: register, sign in, create, change, search, delete. Note every error page, and copy the SQL error with its five-character code from the application's log.
- [ ] Run the migration command a second time. Good result: it says that there is nothing to do.
- [ ] Pull the plug: while you click, `pkill -9 offshootdb`, start the server again, reload the page. Everything the application had confirmed is there.
- [ ] Look for a difference that nobody reports: for one application run the same steps on a real PostgreSQL 18 and compare two or three lists in the browser: same order, same dates, same totals.
- [ ] On a branch: `SELECT branch_create('next', 'main');` in psql. Point one application at `.../postgres%40next`, change a model, make a migration with the tool and run it there. In psql on main, `\d <table>` shows the old columns. If the result is good, close the application and run `SELECT branch_fast_forward('main', 'next');`. It is refused if main changed in the meantime, so leave main alone during this step. Now main has the new column and your data.
- [ ] See what a tool asks: restart the server with `--config compat.capture=true` added, reload a page that failed or was slow, and read `SELECT * FROM sys.captured_statements;` in psql. No value you typed may appear in it. Restart without it.
- [ ] Decide for each gap you met: leave it, or have it built. The most likely ones are `CREATE EXTENSION` for `uuid-ossp`, `citext` or `pg_trgm`, `CREATE DATABASE`, generated columns, functions and triggers in PL/pgSQL, `WITH RECURSIVE`, and `regexp_replace`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M13-S8 of docs/development-plan/M13-system-tables-orms.md.

Read first: docs/development-plan/00-contracts.md A10, B12 and C4; the owner checklist of M13-S8 in docs/development-plan/M13-system-tables-orms.md; compat/gaps.py, compat/known-gaps.md and the five files compat/sqlalchemy/gaps.toml, compat/django/gaps.toml, compat/prisma/gaps.toml, compat/drizzle/gaps.toml and compat/nodeorms/gaps.toml; docs/decisions/README.md.

Goal: Record how real applications behaved, and bring the list of known gaps into one document. This slice is documents only. You record; you do not repair or judge.

Results from the owner (fill in before pasting):
- Date: ____
- GitHub login: ____
- Commit tested (git rev-parse --short HEAD): ____
- SQLAlchemy application: name, commit, licence, migrations passed (yes or no), used for how long, errors with SQLSTATE: ____
- Django application: the same: ____
- Prisma application: the same: ____
- Drizzle application: the same: ____
- Second migration run found nothing to do, per application (yes or no): ____
- After kill -9 everything confirmed was there (yes or no): ____
- Comparison with PostgreSQL 18: application, lists compared, differences or "none": ____
- psql: \d, \dt, \l and \d note looked right (yes or no, and what was odd): ____
- Branch: main unchanged before, changed after the fast-forward (yes or no): ____
- Captured statements held no typed value (yes or no): ____
- Gaps to have built, in order of importance, or "none": ____
- Anything odd, slow or unclear, or "none": ____
- Decision (accept M13, or send back with slice ids): ____

Files:
  - Add docs/decisions/M13-S8.md, compat/applications/gaps.toml
  - Change compat/known-gaps.md

Steps:
1. If any blank above is empty, stop and ask for it. Never fill one in, and never guess what the owner meant. "Not tried" is an answer; write it down as such.
2. compat/applications/gaps.toml: one entry, in the form of the other files (contracts B12), for each gap that only the owner's applications showed: test is the application and what was done, sqlstate and text as given, reason is the missing feature. Then replace the table in compat/known-gaps.md with the output of `python3 compat/gaps.py table` over all six gaps.toml files. Nothing is typed into that table by hand. Keep the introduction.
3. If a line of a gaps.toml, or something the owner reports, is a wrong answer, a hang, XX000 or a lost connection, it does not belong in this list (contracts B12). Put it in the decision file under "Faults" with the steps to repeat it and the slice that owns the behaviour (M13-S2 to M13-S7, M13-S9 or M13-S10, or an earlier slice), and write "M13 is not accepted" at the top.
4. docs/decisions/M13-S8.md in the format of docs/decisions/README.md: a table with one row per application, the results of the other checks in the owner's words, the decision, who decided and when.
5. List the gaps the owner wants built, each with one sentence on what an application does without it. Do not plan or start them: they need slices of their own.
6. No address, password or data of the owner's applications goes into any file.

Check: none (documents only)

Do not build: code, tests, a change to a suite's gaps.toml, or a repair of any fault.

Done when: every blank appears in the decision file with the owner's words, and each known gap has an SQLSTATE, an error text and a reason.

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

After every slice has merged, the owner does these by hand, from the repository root. Start the server and psql as in M13-S8.

- **All tests:** `cargo xtask check base engine sql server --sim alter,catalog,txn --fuzz array_text,array_binary,json_ops,catalog_row`. The last line is `CHECK PASSED`. Read the list of skipped tests above it.
- **More crashes during schema changes:** `cargo xtask sim alter --seeds 10000`, left running while you do something else. No failure.
- **The suites, on both targets:** for each of `sqlalchemy`, `django`, `prisma`, `drizzle` and `nodeorms`, run `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/sqlalchemy/run.sh --target postgres`, then the same without `--target postgres`. Each ends with its counts and exit code 0.
- **A type change beside a reader:** make a table with a million rows (`CREATE TABLE big (id int PRIMARY KEY, n int); INSERT INTO big SELECT g, g FROM generate_series(1, 1000000) g;`). In window A run `ALTER TABLE big ALTER COLUMN n TYPE bigint;`. While it runs, `SELECT count(*) FROM big;` in window B answers at once, and an `INSERT` in window C waits and then works. Afterwards `\d big` shows `bigint`.
- **Kill it halfway:** start the same change back to `int`, and `pkill -9 offshootdb` while it runs. Start the server again. `\d big` shows `bigint`, the count is right, and `~/try13/data/tmp` is empty: the unfinished copy is gone.
- **Adding a column costs nothing:** note the size of the data folder with `du -sh`, run `ALTER TABLE big ADD COLUMN note text NOT NULL DEFAULT 'none';`. It returns at once, the folder has grown by kilobytes only, and `SELECT note FROM big WHERE id = 7;` says `none`.
- **A tenant, gone for good:** the key stays outside the data folder: `mkdir -p ~/try13/tenants && openssl rand -hex 32 > ~/try13/master.key && chmod 600 ~/try13/master.key && printf '[experimental]\nserver = true\nencryption = true\naudit = true\n\n[encryption]\nenabled = true\nmaster_key_source = "file:%s/try13/master.key"\n' "$HOME" > ~/try13/tenants/config.toml`. Start the server on `~/try13/tenants`. In psql, one statement at a time: `\set VERBOSITY verbose`, `CREATE TABLE doc (tenant text, id int, body text, PRIMARY KEY (tenant, id)) WITH (domain_column = tenant);`, `INSERT INTO doc VALUES ('alice', 1, 'a');`. The insert is refused with KD002 and names `domain_create`. Then `SELECT domain_create('alice');`, `SELECT domain_create('bob');`, `SET commit.actor = 'me';`, `SET commit.run = 'load-1';`, `INSERT INTO doc VALUES ('alice', 1, 'a'), ('bob', 1, 'b');` and `SELECT table_name, operation, key FROM run_changes('load-1');`: two rows. `SELECT domain_destroy('alice', 'alise');` is refused, and alice is still there. `SELECT domain_destroy('alice', 'alice');` works. Now `SELECT * FROM doc WHERE tenant = 'alice';` is KD001, `SELECT count(*) FROM doc;` says 1, and `run_changes` shows bob's row and one row with an empty table and key. Restart the server: the last three answers are the same.
- **Refused, not ignored:** `CREATE EXTENSION citext;`, `CREATE TABLE g (a int, b int GENERATED ALWAYS AS (a * 2) STORED);`, `SELECT regexp_replace('ab', 'a', 'b');` and `SELECT * FROM pg_statistic;` are each refused with 0A000 and a text that names the part.
- **Break it on purpose:** on a scratch branch, let `rewrite.rs` in `crates/sql/src/ddl/` commit the catalog rows before the copied rows, and run `cargo xtask sim alter --seeds 200`. It must fail and print a seed. Put it back, let `pg_get_constraintdef` in `crates/sql/src/syscat/functions.rs` print one pair of brackets less, and run `cargo xtask check sql` and `compat/sqlalchemy/run.sh`. At least one must fail. If either is not caught, the tests are too weak: stop. Throw the branch away.
