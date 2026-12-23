# M10 · SQL core

**Goal:** Turn the storage engine into a database that understands PostgreSQL's SQL: parser, types, a catalog that branches with the data, expressions, a planner that makes simple plans, and the basic operators. At the end a program can create tables, change rows and query them, and the answers are compared with a real PostgreSQL 18.<br>
**Phase:** 3, SQL<br>
**Depends on:** M09 (Gate 2 approved)<br>
**Spec:** section 5 (row "PostgreSQL dialect"), sections 6.8, 8, 9 (3a) and 10<br>
**Switches:** none. The condition that each write sets on its table's catalog row is the product's own, so SQL works the same with `experimental.safe_retries` (M08) on or off (contracts B8)<br>
**Reserved ids:** engine tables 20 to 39 (20 to 26 used), error codes 1000 to 1099 of the block 1000 to 1199 that it shares with M11. No log records, manifest edits, block kinds or encodings<br>
**Goes live when:** it is merged and the milestone check below has passed. There is no server yet, so only programs that link the crate and the example shell can use it. Users reach it with M12, after Gate 3.

Several slices compare with a real PostgreSQL 18. Before M10-S1, install it once in the Linux machine from M01-S1, together with the tools the second parser needs: `limactl shell dev bash -lc 'sudo apt-get install -y postgresql-common clang libclang-dev && sudo /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y && sudo apt-get install -y postgresql-18 && sudo systemctl disable --now postgresql'`. The programs are then in `/usr/lib/postgresql/18/bin`, which the prompts call `PG18_BIN`.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M10-S1 | Compare the two parsers | Build | 1 | none |
| M10-S2 | Choose the SQL parser | Owner | 2 | M10-S1 |
| M10-S3 | Scaffold: sql crate | Build | 3 | M10-S2 |
| M10-S4 | Parser wrapper and our syntax tree | Build | 4 | M10-S3 |
| M10-S5 | Types, text and binary formats, casts | Build | 4 | M10-S3 |
| M10-S11 | Exact numbers, dates and intervals | Build | 4 | M10-S3 |
| M10-S6 | Catalog stored in branchable tables | Build | 4 | M10-S3 |
| M10-S7 | Expressions and functions on batches | Build | 4 | M10-S3 |
| M10-S8 | Binder and logical plans | Build | 5 | M10-S4, M10-S5, M10-S11, M10-S6, M10-S7 |
| M10-S9 | Basic operators | Build | 5 | M10-S5, M10-S11, M10-S6, M10-S7 |
| M10-S10 | Sessions and comparison with PostgreSQL | Build | 6 | M10-S8, M10-S9 |

## M10-S1 Compare the two parsers

- **Kind:** Build
- **Category:** Study and measurement
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `lab/parser-compare/Cargo.toml`
- Add: `lab/parser-compare/Cargo.lock`
- Add: `lab/parser-compare/.gitignore`
- Add: `lab/parser-compare/README.md`
- Add: `lab/parser-compare/fetch.sh`
- Add: `lab/parser-compare/run.sh`
- Add: `lab/parser-compare/count_malloc.c`
- Add: `lab/parser-compare/src/main.rs`
- Add: `lab/parser-compare/src/corpus.rs`
- Add: `lab/parser-compare/src/reference.rs`
- Add: `lab/parser-compare/src/with_sqlparser.rs`
- Add: `lab/parser-compare/src/with_pg_query.rs`
- Add: `lab/parser-compare/src/measure.rs`
- Add: `lab/parser-compare/src/hostile.rs`
- Add: `lab/parser-compare/samples/orm.sql`
- Add: `lab/parser-compare/samples/precedence.sql`
- Add: `lab/parser-compare/results.json`
- Add: `docs/parser-choice.md`

### How

1. Write a small throwaway program outside the product that feeds the same statements to `sqlparser` and `pg_query`.
2. Take the statements from PostgreSQL 18's own regression tests and from samples in the style of ORMs.
3. Let a real PostgreSQL 18 say which statements are valid, so neither parser judges itself.
4. Measure coverage, wrong grouping, error positions, memory, time, size, build needs and behaviour on hostile input.
5. Write down the results and one recommendation. The owner decides in M10-S2.

### Why

The parser decides which SQL we can ever accept, and replacing it later touches everything above it. A wrong tree that looks right would give wrong answers without an error.

### Impact

You can choose with numbers instead of reputation. It unblocks M10-S2. Amber tier: nothing here ships, but read `docs/parser-choice.md`, because your decision rests on it.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S1 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A1, B9, B11 and B23; DATABASE_SPEC.md 7, 8 and 8.1; lab/README.md; docs/decisions/M01-S1.md (the Linux machine).

Goal: Compare the crates sqlparser 0.64 and pg_query 18.1 on the same statements, with a real PostgreSQL 18 as the judge, and recommend one. This is a throwaway study. No product crate uses any of it.

Files:
  - Add lab/parser-compare/Cargo.toml, lab/parser-compare/Cargo.lock, lab/parser-compare/.gitignore, lab/parser-compare/README.md, lab/parser-compare/fetch.sh, lab/parser-compare/run.sh, lab/parser-compare/count_malloc.c
  - Add lab/parser-compare/src/main.rs, lab/parser-compare/src/corpus.rs, lab/parser-compare/src/reference.rs, lab/parser-compare/src/with_sqlparser.rs, lab/parser-compare/src/with_pg_query.rs, lab/parser-compare/src/measure.rs, lab/parser-compare/src/hostile.rs
  - Add lab/parser-compare/samples/orm.sql, lab/parser-compare/samples/precedence.sql, lab/parser-compare/results.json
  - Add docs/parser-choice.md

Build:
1. Its own workspace (a [workspace] table in its Cargo.toml), with sqlparser, pg_query, postgres and serde_json. Pin exact versions and record them.
2. fetch.sh: download the source archive of the newest PostgreSQL 18.x from ftp.postgresql.org into work/ (ignored by git), compare it with the .sha256 file beside it, unpack only src/test/regress/sql and COPYRIGHT. The files keep the PostgreSQL licence and are never committed. PG18_BIN must point to the server programs; without it print how to install them and exit 2.
3. corpus.rs: our own splitter, so that no parser splits for itself. It knows quotes, E'' strings, dollar quotes, nested comments, parentheses, BEGIN ATOMIC bodies, psql lines that start with a backslash, \gset and \gexec at the end of a statement, and data after COPY ... FROM stdin. Statements with psql variables (:name) are skipped and counted.
4. samples/orm.sql: at least 120 statements in the shape SQLAlchemy, Alembic, Django, Prisma and Drizzle send, each with a comment naming the tool. Say in the README that they are written by hand and not captured.
5. reference.rs: start a temporary cluster in work/ on a Unix socket with TCP off, and stop it also after an error. Send each statement as a Parse message (Client::prepare), which never runs it. The judge refuses a statement when the error's file field is gram.y, scan.l or parser.c. Any other error, such as a missing table, means that the syntax is valid.
6. Coverage, by statement class (SELECT, INSERT, UPDATE, DELETE, MERGE, tables, indexes, views, policies, roles and grants, COPY, SET, transactions, EXPLAIN, the rest): valid and accepted, valid but refused, invalid but accepted. List every item of the last two groups in results.json.
7. Meaning: samples/precedence.sql holds at least 80 expressions where precedence matters, such as -2 ^ 2, NOT a = b, a = b IS NULL, a || b LIKE c, x BETWEEN 1 AND 2 AND y, -a::int, a AT TIME ZONE 'UTC' = b. The judge is pg_get_viewdef of a view over the expression, which prints every parenthesis. Print each parser's tree in the same form and compare.
8. Positions: how often the reported error position equals PostgreSQL's P field, and which kinds of tree node carry a position at all. We need one for every name, function call, operator and literal.
9. Memory: count_malloc.c is a preload library for Linux that tracks current and peak bytes of malloc, calloc, realloc and posix_memalign, so C and Rust are counted alike. Report peak bytes per input byte (p50, p99, highest), what stays allocated after the tree is dropped, and the peak for a 1 MB INSERT of 10,000 rows and an IN list of 20,000 numbers.
10. Time per statement (p50, p99), growth of a stripped release binary over an empty program, clean build time, tools needed. Try targets x86_64 and aarch64 Linux, musl, and macOS arm64, and record what each needed or why it failed.
11. hostile.rs: 10,000 open parentheses, NOT, unary minus, CASE and subqueries; an OR chain of 100,000 terms; a chain of 10,000 additions; unclosed quotes and comments; a zero byte. Each runs in a child process on a thread with 512 KB of stack (our server's size) and again with 8 MB: result, error, killed by a signal, time and peak memory, dropping the tree included.
12. `show "<sql>"` prints the judge's verdict, both verdicts and both trees in the form of point 7. The owner uses it.
13. docs/parser-choice.md. First line: "Status: recommendation, not decided". Then method, one table per point, the constructs milestones M10 to M19 need and which parser carries them, licences (also of the C code inside pg_query), what C code inside the server process means for safety, how each follows new PostgreSQL versions, one recommendation with its reasons, what would change it, and the largest peak bytes per input byte, which M10-S4 needs.

Tests to write:
- unit in corpus.rs: each rule of the splitter, on text you write yourself.
- unit in reference.rs, ignored with "needs PostgreSQL 18": SELECT 1 is valid, SELEC 1 is not, SELECT * FROM missing is valid.
- unit in measure.rs: a planted allocation of 10 MB shows up in the peak.

Check: `cargo test --manifest-path lab/parser-compare/Cargo.toml`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash lab/parser-compare/run.sh`

Do not build: anything in crates/, a third parser, patches for either library.

Done when: run.sh repeats all numbers from an empty work/ folder, every number in the document is in results.json, and each invalid but accepted statement is listed by name.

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

## M10-S2 Choose the SQL parser

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M10-S1

### Files

- Change: `docs/parser-choice.md`
- Add: `docs/decisions/M10-S2.md`

### How

1. Read the comparison and try both parsers on statements of your own.
2. Choose one.
3. Decide two smaller libraries the SQL layer needs: time zone data and regular expressions.
4. Fix two limits on what a client may send.
5. Paste the prompt with your answers.

### Why

The spec leaves this choice to you. It weighs exact PostgreSQL grammar against C code inside the server, and no measurement settles that alone.

### Impact

M10-S3 can add the parser, and the rest of the plan stops being conditional. Amber tier: a dependency that will be expensive to replace.

### Owner checklist

- [ ] Read `docs/parser-choice.md` to the end. Good result: you can say in one sentence why it recommends what it does.
- [ ] Try five statements you care about, for example from an application of yours: `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin cargo run --manifest-path lab/parser-compare/Cargo.toml -- show "SELECT ..."`. Good result: both parsers agree with PostgreSQL, or you see where one does not.
- [ ] Look at the list "invalid but accepted" and at the expressions with wrong grouping. These are the dangerous ones: a wrong answer without an error. For the parser you choose, the second list must be empty, or the document must say how the wrapper corrects each case.
- [ ] Look at the hostile input table. A parser that is killed by a signal needs a guard in front of it. The document must say that the guard of M10-S4 (size and nesting limits before the library is called) covers each case.
- [ ] Weigh the two. `pg_query` is PostgreSQL's own grammar, so coverage and grouping are right by construction; it brings C code and a C compiler into the build, and a memory error in it would hit the whole server. `sqlparser` is Rust only and small; its grammar is written by hand and differs from PostgreSQL in places. If nothing in the results speaks against it, follow the recommendation.
- [ ] Decide time zone data. Clients name zones such as `Europe/Berlin`, and the JDBC driver does so on every connection. Default: yes to `jiff-tzdb`, a crate that holds only the public domain IANA data, licensed MIT or Unlicense. Look at its page on crates.io for the current licence and size first. Without it only UTC and fixed offsets work.
- [ ] Decide regular expressions. The `~` operator needs a library, and psql's `\d` uses it. Default: yes to the `regex` crate (MIT or Apache-2.0), added by M13. Until then `~` is refused with a clear error.
- [ ] Decide the longest statement at 64 MB of memory. Default: 1 MB. A tree takes many times the size of its text.
- [ ] Decide the deepest nesting of an expression. Default: 200 levels. Long chains of AND and OR do not count as nesting.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S2 of docs/development-plan/M10-sql-core.md.

Read first: docs/parser-choice.md; docs/decisions/README.md; docs/development-plan/00-contracts.md A10, B9 and B23; DATABASE_SPEC.md 8.

Goal: Record the owner's choice of the SQL parser and of two small libraries. This slice is documents only. You record; you do not judge or improve the choice.

Results from the owner (fill in before pasting):
- Date: ____
- GitHub login: ____
- Parser chosen (sqlparser or pg_query): ____
- Exact version: ____
- Reason in one or two sentences: ____
- Own statements tried, and what was seen: ____
- Wrong grouping in the chosen parser (none, or how the wrapper corrects it): ____
- Time zone data through jiff-tzdb (yes or no), with the version, licence and size you read: ____
- Regular expressions through the regex crate, added by M13 (yes or no): ____
- Longest statement at 64 MB of memory: ____
- Deepest nesting: ____
- Anything that must change in docs/parser-choice.md, or "none": ____

Files:
  - Change docs/parser-choice.md
  - Add docs/decisions/M10-S2.md

Build:
1. If any blank above is empty, stop and ask for it. Never fill one in yourself, and never guess what the owner meant.
2. If the parser chosen is not one of the two that were compared, stop: contracts B23 allows only these, and M10-S1 has no numbers for another.
3. If the results in docs/parser-choice.md show wrong grouping for the chosen parser and the owner's answer does not say how it is corrected, stop and show the list.
4. docs/parser-choice.md: apply the listed changes word for word, then set the first line to "Status: <parser> <version> chosen by <login> on <date>". Leave the measured numbers and the recommendation as they are, also when the owner chose the other one.
5. docs/decisions/M10-S2.md, in the format of docs/decisions/README.md: each decision with the owner's reason, what was rejected, who decided and when. For the parser add its licence, the tools it needs to build, and the largest peak of bytes per input byte from the document. For each library add purpose, licence and size.
6. In the same file, list what M10-S3 must take over: the parser and version, jiff-tzdb yes or no, sql.max_statement_bytes, sql.max_depth. If the answer on time zone data is no, write that named zones are refused with SQLSTATE 22023 and that the JDBC driver will not connect without a fixed offset.

Check: none (documents only)

Do not build: code, a Cargo.toml entry, a change to the contracts, or an answer to a question the owner left open.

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

## M10-S3 Scaffold: sql crate

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 3
- **Runs after:** M10-S2

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `.github/workflows/ci.yml`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Add: `crates/base/src/settings/sql.rs`
- Change: `crates/engine/src/engine.rs`
- Add: `crates/sql/Cargo.toml`
- Add: `crates/sql/src/lib.rs`
- Add: `crates/sql/src/database.rs`
- Add: `crates/sql/src/sqlstate.rs`
- Add: `crates/sql/src/fuzz.rs`
- Add: `crates/sql/src/parse/mod.rs`
- Add: `crates/sql/src/parse/ast.rs`
- Add: `crates/sql/src/parse/limits.rs`
- Add: `crates/sql/src/parse/convert.rs`
- Add: `crates/sql/src/parse/print.rs`
- Add: `crates/sql/src/parse/error_pos.rs`
- Add: `crates/sql/src/types/mod.rs`
- Add: `crates/sql/src/types/pgtype.rs`
- Add: `crates/sql/src/types/text_io.rs`
- Add: `crates/sql/src/types/binary_io.rs`
- Add: `crates/sql/src/types/cast.rs`
- Add: `crates/sql/src/types/numeric.rs`
- Add: `crates/sql/src/types/datetime.rs`
- Add: `crates/sql/src/types/timezone.rs`
- Add: `crates/sql/src/types/json.rs`
- Add: `crates/sql/src/catalog/mod.rs`
- Add: `crates/sql/src/catalog/info.rs`
- Add: `crates/sql/src/catalog/tables.rs`
- Add: `crates/sql/src/catalog/bootstrap.rs`
- Add: `crates/sql/src/catalog/lookup.rs`
- Add: `crates/sql/src/catalog/cache.rs`
- Add: `crates/sql/src/catalog/ddl.rs`
- Add: `crates/sql/src/catalog/reclaim.rs`
- Add: `crates/sql/src/expr/mod.rs`
- Add: `crates/sql/src/expr/tree.rs`
- Add: `crates/sql/src/expr/eval.rs`
- Add: `crates/sql/src/expr/ops.rs`
- Add: `crates/sql/src/expr/compare.rs`
- Add: `crates/sql/src/expr/agg.rs`
- Add: `crates/sql/src/expr/func.rs`
- Add: `crates/sql/src/expr/func/mathfn.rs`
- Add: `crates/sql/src/expr/func/stringfn.rs`
- Add: `crates/sql/src/expr/func/timefn.rs`
- Add: `crates/sql/src/bind/mod.rs`
- Add: `crates/sql/src/bind/scope.rs`
- Add: `crates/sql/src/bind/coerce.rs`
- Add: `crates/sql/src/bind/expr.rs`
- Add: `crates/sql/src/bind/select.rs`
- Add: `crates/sql/src/bind/dml.rs`
- Add: `crates/sql/src/bind/ddl.rs`
- Add: `crates/sql/src/plan/mod.rs`
- Add: `crates/sql/src/plan/logical.rs`
- Add: `crates/sql/src/plan/physical.rs`
- Add: `crates/sql/src/plan/lower.rs`
- Add: `crates/sql/src/exec/mod.rs`
- Add: `crates/sql/src/exec/build.rs`
- Add: `crates/sql/src/exec/scan.rs`
- Add: `crates/sql/src/exec/filter.rs`
- Add: `crates/sql/src/exec/project.rs`
- Add: `crates/sql/src/exec/limit.rs`
- Add: `crates/sql/src/exec/sort.rs`
- Add: `crates/sql/src/exec/agg.rs`
- Add: `crates/sql/src/exec/nestloop.rs`
- Add: `crates/sql/src/exec/values.rs`
- Add: `crates/sql/src/exec/dml.rs`
- Add: `crates/sql/src/session/mod.rs`
- Add: `crates/sql/src/session/auth.rs`
- Add: `crates/sql/src/session/result.rs`
- Add: `crates/sql/src/session/settings.rs`
- Add: `crates/sql/src/txn/mod.rs`
- Add: `crates/sql/src/txn/view.rs`
- Add: `crates/sql/tests/support/mod.rs`
- Add: `crates/sql/tests/fuzz_quick.rs`
- Add: `crates/sql/tests/it_view_plain.rs`
- Add: `crates/sql/benches/sql_parse.rs`
- Add: `crates/sql/benches/expr_eval.rs`
- Add: `crates/sql/benches/exec_basic.rs`
- Add: `crates/sql/benches/sql_point.rs`
- Add: `fuzz/fuzz_targets/sql_parse.rs`
- Add: `fuzz/fuzz_targets/type_text.rs`
- Add: `fuzz/fuzz_targets/type_binary.rs`
- Add: `fuzz/fuzz_targets/catalog_row.rs`
- Add: `compat/pgdiff/pg18.sh`
- Add: `compat/pgdiff/record.sh`

### How

1. Create the crate with every module, the chosen parser and the final signatures.
2. Finish the shared types: PostgreSQL types, expression tree, physical plan, table description, error codes, and the view of a snapshot that every read goes through.
3. Add settings, fuzz targets, empty benchmarks and a test helper.
4. Write two scripts that start a real PostgreSQL 18 and record its answers in a file.
5. Every other function returns `NotSupported` with the slice that builds it.

### Why

Five slices build next at the same time, and two more after them. They can only do so when the types that pass between them exist first.

### Impact

M10-S4 to M10-S7 and M10-S11 can start together and merge without conflicts. Amber tier: no new bytes reach a disk, but every SQL slice up to M19 builds on these types, so read `expr/tree.rs`, `plan/physical.rs` and `exec/mod.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S3 of docs/development-plan/M10-sql-core.md.

Read first: docs/decisions/M10-S2.md; docs/development-plan/00-contracts.md A1 to A6, B0, B1, B5, B9, B11, B21, B23 and C2; crates/base/src/types.rs, batch.rs, numeric.rs, error.rs and settings/; crates/engine/src/lib.rs, engine.rs, snapshot.rs and scan.rs; crates/engine/Cargo.toml and crates/engine/tests/fuzz_quick.rs as patterns.

Goal: Create the sql crate with final signatures, and finish the shared types that seven later slices build on.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock, .github/workflows/ci.yml, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/engine/src/engine.rs
  - Add crates/base/src/settings/sql.rs, crates/sql/Cargo.toml, crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/sqlstate.rs, crates/sql/src/fuzz.rs
  - Add crates/sql/src/parse/mod.rs, crates/sql/src/parse/ast.rs, crates/sql/src/parse/limits.rs, crates/sql/src/parse/convert.rs, crates/sql/src/parse/print.rs, crates/sql/src/parse/error_pos.rs
  - Add crates/sql/src/types/mod.rs, crates/sql/src/types/pgtype.rs, crates/sql/src/types/text_io.rs, crates/sql/src/types/binary_io.rs, crates/sql/src/types/cast.rs, crates/sql/src/types/numeric.rs, crates/sql/src/types/datetime.rs, crates/sql/src/types/timezone.rs, crates/sql/src/types/json.rs
  - Add crates/sql/src/catalog/mod.rs, crates/sql/src/catalog/info.rs, crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/bootstrap.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/cache.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/catalog/reclaim.rs
  - Add crates/sql/src/expr/mod.rs, crates/sql/src/expr/tree.rs, crates/sql/src/expr/eval.rs, crates/sql/src/expr/ops.rs, crates/sql/src/expr/compare.rs, crates/sql/src/expr/agg.rs, crates/sql/src/expr/func.rs, crates/sql/src/expr/func/mathfn.rs, crates/sql/src/expr/func/stringfn.rs, crates/sql/src/expr/func/timefn.rs
  - Add crates/sql/src/bind/mod.rs, crates/sql/src/bind/scope.rs, crates/sql/src/bind/coerce.rs, crates/sql/src/bind/expr.rs, crates/sql/src/bind/select.rs, crates/sql/src/bind/dml.rs, crates/sql/src/bind/ddl.rs
  - Add crates/sql/src/plan/mod.rs, crates/sql/src/plan/logical.rs, crates/sql/src/plan/physical.rs, crates/sql/src/plan/lower.rs
  - Add crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs, crates/sql/src/exec/scan.rs, crates/sql/src/exec/filter.rs, crates/sql/src/exec/project.rs, crates/sql/src/exec/limit.rs, crates/sql/src/exec/sort.rs, crates/sql/src/exec/agg.rs, crates/sql/src/exec/nestloop.rs, crates/sql/src/exec/values.rs, crates/sql/src/exec/dml.rs
  - Add crates/sql/src/session/mod.rs, crates/sql/src/session/auth.rs, crates/sql/src/session/result.rs, crates/sql/src/session/settings.rs, crates/sql/src/txn/mod.rs, crates/sql/src/txn/view.rs
  - Add crates/sql/tests/support/mod.rs, crates/sql/tests/fuzz_quick.rs, crates/sql/tests/it_view_plain.rs, crates/sql/benches/sql_parse.rs, crates/sql/benches/expr_eval.rs, crates/sql/benches/exec_basic.rs, crates/sql/benches/sql_point.rs
  - Add fuzz/fuzz_targets/sql_parse.rs, fuzz/fuzz_targets/type_text.rs, fuzz/fuzz_targets/type_binary.rs, fuzz/fuzz_targets/catalog_row.rs, compat/pgdiff/pg18.sh, compat/pgdiff/record.sh

Build:
1. Crate sql: base, env, engine, tracing, the parser of M10-S2.md at its exact version, jiff-tzdb if approved. Only parse/convert.rs and parse/error_pos.rs may name the parser. Tests: testkit, proptest, criterion, sqllogictest, env with sim. Feature fuzzing, forbid(unsafe_code), the lints of A2, a [package.metadata.check] table, empty bench groups. If cargo-deny refuses a licence, stop. Change ci.yml only for a tool the parser needs.
2. Settings: sql.max_statement_bytes (1 MB; 1 KB to 1 GB), sql.max_depth (200; 16 to 1,000), sql.catalog_cache_bytes (1 MB; 64 KB to 1 GB). Signed values win.
3. engine.rs: add what is missing of last_table_id() (highest registered on any branch), latest_schema(TableId) -> Option<Arc<TableSchema>>, budget() -> Arc<Budget>. error.rs: Corrupt "catalog" 1000.
4. Complete these, with unit tests:
   - sqlstate.rs: a constant per SQLSTATE; build(state, message) with at(pos), hint, detail, schema, table, column, constraint (names only); to_sql(&Error): Conflict 40001, OverBudget 53200, DiskFull 53100, Cancelled and Timeout 57014, ShuttingDown 57P01, NotSupported 0A000, InvalidArgument 22023, KeyDestroyed KD001 (our own class), ReadOnly, Io and SyncFailed 58030, Corrupt and VersionTooNew XX001, the rest XX000. Texts follow PostgreSQL's but quote only names, never values (A2).
   - pgtype.rs: PgType { oid, typmod } with PostgreSQL's oids and typmod packing. TYPES: bool, "char", name, int2, int4, int8, oid, float4, float8, numeric, text, varchar, bpchar, bytea, uuid, json, jsonb, date, time, timestamp, timestamptz, interval, unknown, void, record, each with aliases, category, preferred flag, length and array oid. by_name, format_type, phys(PgType) -> Result<ColumnType>: numeric(p,s) with p <= 38 and 0 <= s <= p is Decimal, any other numeric Numeric; oid I64; json and jsonb Json; the other names Text.
   - tree.rs: Expr { kind, ty: PgType, phys: ColumnType, pos: u32 }. Kinds: Const, Param(u16), Column(ColRef) (a query-wide id in logical plans, the input position in physical ones), Outer { depth, column }, Call { func: FuncId, args }, Cast, And(Vec), Or(Vec), Not, IsNull, IsBool, IsDistinct, Case, Coalesce, NullIf, Greatest, Least, InList, Row, Subquery { kind, plan: Box<LogicalPlan>, test }. AggCall { func, args, distinct, order_by, filter }, WindowCall, SortKey { expr, desc, nulls_first }. Walk and map helpers use a loop, not recursion.
   - info.rs: Relation { id, schema, name, kind, storage: TableId, version, owner, columns: Vec<ColumnInfo>, key, key_name, hidden_key, view }, ColumnInfo { attnum: i16, id: ColumnId, name, ty, not_null, default: Option<String>, dropped }, NewTable, NewView, DdlPlan.
   - physical.rs: PhysicalPlan { op, columns: Vec<OutputColumn>, place: Place }. Ops: Scan { table: Arc<Relation>, columns, bounds: KeyBounds { points (whole keys to look up), eq, low, high }, filter }, Values, Filter, Project, Limit, Sort { keys, top }, Aggregate, NestedLoop { kind, on }, Insert (input: the visible columns in order), Update (input: old key, then the whole new row), Delete (input: key).
   - txn/view.rs: ReadView, a thin wrapper made from a Snapshot, with all its methods (B5) and base() for the Snapshot itself. scan returns ViewScan, which has Scan's next_batch. Code of this crate reads only through it, because M12 will show a transaction its own writes there.
   - exec/mod.rs: Operator and ExecCtx as B9. Operators take their own reservations from memory; budget stays the statement's base. WriteSink { put, delete }. EvalCtx { params, now_micros, style: TextStyle, rng, scratch }. Scratch::charge(bytes) reserves memory for growing results, reset() frees it per batch. CancelHandle. SpillDir is NotSupported until M11.
   - auth.rs: RoleId(u32), SessionAuth. result.rs: OutputColumn { name, ty }, RowSink { begin, batch }, QueryResult, CommandTag, Notice.
5. Stubs with final signatures: parse(sql, &ParseLimits) -> Result<Vec<Stmt>>; parse_text, write_text(ty, value, &TextStyle), read_binary, write_binary, cast_column, find_cast; TimeZone; CatalogSource { get, scan } for ReadView, Catalog, CatalogWriter; eval, filter, eval_const; FuncDef { name, args, ret, kind, strict, volatility, leakproof, eval }, TABLES, candidates; trait AggState { grow, update, merge, save, finish, heap_bytes }; group_key, sort_key, hash_bytes; bind; lower; build; Database and Session as B9.
6. fuzz.rs, complete: sql_parse (what parses must print and parse to the same tree), type_text and type_binary (read, write, read gives the same bits), catalog_row.
7. pg18.sh start|stop <dir>: a cluster from PG18_BIN with UTF8, builtin provider, locale C.UTF-8, time zone UTC, Unix socket only; start prints the psql command. record.sh <cases> <out.tsv>: `T name template` (PostgreSQL format() syntax) and `C name arg...` lines become expressions; a plpgsql function catches errors; each output line holds the case, type, text from the output function, SQLSTATE and message.
8. tests/support: an engine on Sim, a table from a Relation, batches from literals.

Tests to write:
- unit: every oid and alias is unique; phys at precision 38 and 39; every engine error maps to a SQLSTATE; settings refuse values out of range.
- it_view_plain.rs (integration): get, get_many and scan, in both orders, equal the same calls on Snapshot.
- fuzz_quick.rs: one test per target.

Check: `cargo xtask check base engine sql --fuzz sql_parse,type_text,type_binary,catalog_row`

Do not build: any stub's body.

Done when: the check passes, and M10-S4 to M10-S9 and M10-S11 need no change to a mod.rs, lib.rs or Cargo.toml.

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

## M10-S4 Parser wrapper and our syntax tree

- **Kind:** Build
- **Category:** SQL front end
- **Stage:** 4
- **Runs after:** M10-S3

### Files

- Change: `crates/sql/src/parse/ast.rs`
- Change: `crates/sql/src/parse/limits.rs`
- Change: `crates/sql/src/parse/convert.rs`
- Change: `crates/sql/src/parse/print.rs`
- Change: `crates/sql/src/parse/error_pos.rs`
- Change: `crates/base/src/settings/sql.rs`
- Change: `crates/sql/benches/sql_parse.rs`
- Add: `crates/sql/tests/it_parse.rs`
- Add: `crates/sql/tests/prop_parse.rs`
- Add: `crates/sql/tests/it_parse_limits.rs`
- Add: `crates/sql/tests/parse/`
- Add: `fuzz/corpus/sql_parse/`

### How

1. Define our own syntax tree for all statements that later milestones need.
2. Guard the library with a quick scan for size and nesting before it sees the text.
3. Convert its tree into ours, field by field. A field we do not know is an error with its position, never skipped.
4. Print our tree back to SQL. Views and defaults are stored that way.
5. Turn error positions into PostgreSQL's: a count of characters from the start of the text.

### Why

A clause that is silently dropped gives a wrong answer that looks right. Our own tree also keeps the library replaceable.

### Impact

Any statement becomes our tree or a clear error. It unblocks M10-S8. Amber tier: read how unknown fields are refused.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S4 of docs/development-plan/M10-sql-core.md.

Read first: docs/decisions/M10-S2.md and docs/parser-choice.md (hostile input, wrong grouping, memory); docs/development-plan/00-contracts.md A2, A4, B9 and B11; crates/sql/src/parse/, sqlstate.rs and fuzz.rs (from M10-S3); PostgreSQL 18 documentation, chapter 4.1 "Lexical Structure".

Goal: Turn SQL text into our own syntax tree with the library chosen in M10-S2. Whatever we do not understand is refused with SQLSTATE 0A000 and a position. Nothing is dropped.

Files:
  - Change crates/sql/src/parse/ast.rs, crates/sql/src/parse/limits.rs, crates/sql/src/parse/convert.rs, crates/sql/src/parse/print.rs, crates/sql/src/parse/error_pos.rs, crates/base/src/settings/sql.rs, crates/sql/benches/sql_parse.rs
  - Add crates/sql/tests/it_parse.rs, crates/sql/tests/prop_parse.rs, crates/sql/tests/it_parse_limits.rs, crates/sql/tests/parse/
  - Add fuzz/corpus/sql_parse/

Build:
1. ast.rs: Stmt { kind, start, end } with byte offsets into the text; every expression, name, type and literal carries pos. Kinds: Select (WITH, set operations, VALUES, joins with ON, USING and NATURAL, LATERAL, GROUP BY with grouping sets, HAVING, WINDOW, DISTINCT ON, ORDER BY, LIMIT, OFFSET, FETCH WITH TIES, FOR UPDATE and FOR SHARE), Insert (ON CONFLICT, RETURNING, OVERRIDING), Update, Delete, CreateTable, AlterTable, CREATE TABLE AS, CreateIndex, CreateView, CreateSchema, sequences, CreateType (enum) and AlterType, CreateExtension, policies, roles, Grant, Revoke, Drop, Truncate, Comment, Copy, Set, Show, Reset, Explain, Analyze, Vacuum, transactions and savepoints, Prepare, Execute, Deallocate, and DECLARE, FETCH and CLOSE. MERGE, functions, triggers, partitions, inheritance, LISTEN and everything else are 0A000 here. The binder decides later what runs.
2. Values: an integer literal is int4, else int8, else numeric; a minus directly before a number is folded into it, so -2147483648 is int4. Strings stay untyped. E'', U&'', dollar quotes and parameters $1 to $65535. B'' and X'' are 0A000 until M18. Unquoted names are folded to lower case (ASCII letters only). Names over 63 bytes are cut at a character border, with a notice (42622).
3. AND and OR chains become one node with a list, and are converted with a loop. Grouping follows PostgreSQL's table of operator precedence; correct every case that docs/parser-choice.md lists.
4. convert.rs: take the library's structs apart by naming every field, never with "..", so that a new field in an update stops the build. A field that is not at its default and has no place in our tree is 0A000 "<clause> is not supported" with its position. No match arm may ignore a node without an error.
5. limits.rs, run before the library is called: text longer than sql.max_statement_bytes is 54000 with a hint that names the setting; a zero byte is 22021. Then one pass over the text that knows quotes, dollar quotes and comments and counts nesting: brackets, CASE, and runs of NOT, unary signs and binary operators other than AND and OR at one level. Above sql.max_depth it is 54001 "stack depth limit exceeded". The converter checks the depth of the finished tree again.
6. Memory: reserve text length times the largest bytes per input byte of docs/parser-choice.md, rounded up, from BudgetLine::Query before parsing, and hold it as long as the library's tree lives. A refusal is 53200.
7. error_pos.rs: syntax errors read as in PostgreSQL: 42601, `syntax error at or near "FORM"` or `syntax error at end of input`. A position is the number of characters, not bytes, from the start of the whole text, counted from 1.
8. print.rs: SQL text for every statement and expression. Put parentheses around every operator, quote each name that is not plain lower case or is a reserved word, and write strings so that they read the same whatever standard_conforming_strings says. The result parses to the same tree apart from positions.
9. If a statement at the full depth does not fit into 512 KB of stack in a release build, lower the default of sql.max_depth in settings/sql.rs and record the measured use. Change nothing else there.

Tests to write:
- it_parse.rs: files in tests/parse/, each with statements and the printed tree you worked out from the documentation, at least 200 statements over all kinds; 80 grouping cases; 60 statements that must be 0A000, with the position of the clause; 40 syntax errors with text and position, some behind multi-byte characters.
- it_parse.rs: several statements in one text, empty statements, comments only, a missing last semicolon.
- prop_parse.rs (property): a generator of random trees; print then parse gives the same tree.
- it_parse_limits.rs: nesting at the limit works and one more is 54001, for each kind of nesting; 100,000 terms joined by OR parse; 1 MB plus one byte is 54000. Run parse, convert, print and drop on a thread of 512 KB in release builds and 4 MB in debug builds.
- fuzz corpus: every statement of tests/parse/ as its own file.

Check: `cargo xtask check base sql --fuzz sql_parse`, then `cargo test -p sql --release --test it_parse_limits`

Hot path: `cargo xtask bench sql_parse` (a point SELECT, an INSERT of 100 rows, a join of 6 tables). Save the first numbers with --save before.

Do not build: name lookup, types of expressions, any execution, a plan cache.

Done when: every field of the library is converted or refused, no input crashes or overflows the stack, and printing and parsing agree on all random trees.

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

## M10-S5 Types, text and binary formats, casts

- **Kind:** Build
- **Category:** SQL types
- **Stage:** 4
- **Runs after:** M10-S3

### Files

- Change: `crates/sql/src/types/text_io.rs`
- Change: `crates/sql/src/types/binary_io.rs`
- Change: `crates/sql/src/types/cast.rs`
- Change: `crates/sql/src/types/json.rs`
- Add: `crates/sql/tests/it_types_pg.rs`
- Add: `crates/sql/tests/prop_types.rs`
- Add: `crates/sql/tests/fixtures/pg18-types.cases`
- Add: `crates/sql/tests/fixtures/pg18-types.tsv`
- Add: `crates/sql/tests/fixtures/pg18-casts.tsv`
- Add: `fuzz/corpus/type_text/`
- Add: `fuzz/corpus/type_binary/`

### How

1. Read and write every type as text, exactly as PostgreSQL prints it.
2. Read and write the binary form that drivers use.
3. Build the table of casts, with who may use each: always, on assignment, or only when written out.
4. Check JSON, keep `json` as typed and bring `jsonb` into one fixed form.
5. Record a real PostgreSQL's answers in a file and compare with them in every test run.

### Why

Drivers parse this text. A float with one digit less, or a cast that is allowed where PostgreSQL refuses it, breaks applications in ways nobody notices at once.

### Impact

Values enter and leave the database in PostgreSQL's forms. It unblocks M10-S8 and M10-S9, and M12 sends these bytes over the wire. Red tier: the fixed forms of `jsonb` and `char(n)` are what gets stored.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S5 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B1 and B9; crates/sql/src/types/ and sqlstate.rs (from M10-S3; pgtype.rs is complete); crates/base/src/numeric.rs, types.rs and batch.rs; compat/pgdiff/record.sh and pg18.sh; PostgreSQL 18 documentation, chapter 8 "Data Types" and the page of pg_cast.

Goal: Read and write every type in PostgreSQL's text and binary form, and cast between types with PostgreSQL's rules and error codes.

Files:
  - Change crates/sql/src/types/text_io.rs, crates/sql/src/types/binary_io.rs, crates/sql/src/types/cast.rs, crates/sql/src/types/json.rs
  - Add crates/sql/tests/it_types_pg.rs, crates/sql/tests/prop_types.rs, crates/sql/tests/fixtures/pg18-types.cases, crates/sql/tests/fixtures/pg18-types.tsv, crates/sql/tests/fixtures/pg18-casts.tsv
  - Add fuzz/corpus/type_text/, fuzz/corpus/type_binary/

numeric, date, time, timestamp and interval are built in numeric.rs and datetime.rs by M10-S11 at the same time. Call their signatures; test only the other types here.

Build:
1. Text, each type as PostgreSQL's input and output functions:
   - bool: t, true, y, yes, on, 1 and their opposites, any case, unique prefixes; output t or f. The cast to text gives true or false.
   - int2, int4, int8, oid: spaces around, sign, 0x, 0o, 0b, single underscores between digits. Bad text is 22P02, out of range 22003.
   - float4, float8: the shortest digits that read back to the same value; exponent form when the exponent is below -4 or at least 15 (float8) or 6 (float4), with at least two exponent digits, such as 1e-05 and 1e+15; NaN, Infinity, -Infinity, -0. PostgreSQL never prints digits that lie exactly half-way between two floats, Rust's formatter may: test for it and use more digits then. extra_float_digits of 0 or less gives 15 (or 6) plus that many digits. Overflow and underflow on input are 22003.
   - varchar(n), char(n): on assignment, longer text is 22001 unless only spaces are cut; an explicit cast cuts without an error. n counts characters. char(n) is stored padded with spaces and loses them in a cast to text.
   - "char": one byte. name: cut at 63 bytes. text: a zero byte is 22021.
   - bytea: input in hex and escape form, output in hex, or escape when bytea_output says so. uuid: input with braces, without hyphens and in capitals; output in lower case.
2. json.rs: one parser for both types, without recursion or with a limit of 1,000 levels (54001). json keeps its text exactly. jsonb is stored in one fixed form: keys unique (the last wins), sorted by byte length and then bytes, one space after colons and commas, numbers written as numeric prints them (1e2 becomes 100, 1.10 stays), strings with the shortest escapes. A \u0000 in jsonb is 22P05; half a surrogate pair is 22P02. jsonb_key(text, out) gives equal bytes for equal values, so 1.0 and 1.00 are equal.
3. binary_io.rs: PostgreSQL's send and receive forms, big-endian: integers, float bits, bool as one byte, date in days, time and timestamps in microseconds from 2000-01-01, interval as i64 micros, i32 days, i32 months, numeric as four i16 (digit count, weight, sign, scale) and base 10,000 digits, uuid as 16 bytes, jsonb as a version byte 1 and the text. A wrong length or value is 22P03. Check a count against the bytes that are left before allocating.
4. cast.rs: a table CASTS { from, to, context: Implicit, Assignment or Explicit, how } equal to pg_cast for our types. In addition every type casts to text on assignment through its output, and from text explicitly through its input. No path is 42846. float to integer rounds half to even, numeric to integer half away from zero; both check the range (22003), and NaN to integer is an error. float8 to numeric keeps 15 significant digits, float4 6.
5. cast_column(column, from, to, explicit, selection, style) works on whole vectors, touches only selected rows, keeps nulls, and applies the typmod. A Decimal and a Numeric with equal values give equal results.
6. An error text never holds the value (contracts A2). It keeps PostgreSQL's words up to the colon: `invalid input syntax for type integer`. The caller adds the position.
7. Fixtures: write pg18-types.cases with at least 600 cases: every type, edge values, every pair of casts, bad input. Record it with compat/pgdiff/record.sh. Record pg18-casts.tsv from a query on pg_cast. If no PostgreSQL 18 is at hand, stop and ask for one. Never write a .tsv by hand or with our own code.

Tests to write:
- it_types_pg.rs: every line of both .tsv files gives the same type, text and SQLSTATE; messages are equal up to the first colon that comes before a quoted value.
- prop_types.rs (property): text and binary round trips are bit exact for every type, 1,000,000 random float bit patterns (each compared with parsing its text back), jsonb form is stable when read again, cast_column equals a cast value by value, unselected rows never raise an error.
- unit: every length from 0 to 40 for each fixed binary type.
- fuzz corpus from the fixture inputs.

Check: `cargo xtask check sql --fuzz type_text,type_binary`. The fixtures are recorded with `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/record.sh crates/sql/tests/fixtures/pg18-types.cases crates/sql/tests/fixtures/pg18-types.tsv`

Do not build: arithmetic, numeric and date parsing (M10-S11), JSON operators, arrays and enums (M13), bit strings and vectors (M18).

Done when: every recorded answer is matched, or the difference is in M10-S5.md with its reason and the owner knows of it.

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

## M10-S11 Exact numbers, dates and intervals

- **Kind:** Build
- **Category:** SQL types
- **Stage:** 4
- **Runs after:** M10-S3

### Files

- Change: `crates/sql/src/types/numeric.rs`
- Change: `crates/sql/src/types/datetime.rs`
- Change: `crates/sql/src/types/timezone.rs`
- Add: `crates/sql/tests/it_numbers_dates_pg.rs`
- Add: `crates/sql/tests/prop_numeric.rs`
- Add: `crates/sql/tests/prop_datetime.rs`
- Add: `crates/sql/tests/fixtures/pg18-numbers-dates.cases`
- Add: `crates/sql/tests/fixtures/pg18-numbers-dates.tsv`

### How

1. Calculate with exact numbers of any length, with PostgreSQL's rules for how many decimals a result shows.
2. Use plain 128-bit integers when a number fits, for speed.
3. Read and print dates, times and intervals in the ISO style.
4. Do calendar arithmetic: months of different lengths, time zones, daylight saving time.
5. Compare every rule with recorded answers from a real PostgreSQL.

### Why

Money and dates are where small differences hurt most. One decimal too few in a division, or one hour lost at a clock change, is a wrong answer that nobody sees at first.

### Impact

`numeric`, dates and intervals behave as in PostgreSQL. It unblocks M10-S8 and M10-S9. Red tier: it fixes how NaN is stored in a fixed-precision column, and results must be exact.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S11 of docs/development-plan/M10-sql-core.md.

Read first: docs/decisions/M10-S2.md (time zone data); docs/development-plan/00-contracts.md A2, A4 and B1; crates/base/src/numeric.rs and types.rs; crates/sql/src/types/ and sqlstate.rs (from M10-S3); compat/pgdiff/record.sh; PostgreSQL 18 documentation, chapters 8.1.2, 8.5 and 9.9, and appendix B "Date/Time Support".

Goal: Exact numeric arithmetic, and dates, times, time zones and intervals, with PostgreSQL's results, printed digits and error codes.

Files:
  - Change crates/sql/src/types/numeric.rs, crates/sql/src/types/datetime.rs, crates/sql/src/types/timezone.rs
  - Add crates/sql/tests/it_numbers_dates_pg.rs, crates/sql/tests/prop_numeric.rs, crates/sql/tests/prop_datetime.rs, crates/sql/tests/fixtures/pg18-numbers-dates.cases, crates/sql/tests/fixtures/pg18-numbers-dates.tsv

Build:
In numeric.rs:
1. Num: sign, weight, scale and base 10,000 digits, over base::numeric's bytes; from and to Decimal (i128 with a scale), i64 and f64. At most 131,072 digits before the point and 16,383 after; more is 22003 "value overflows numeric format".
2. Text: spaces around, sign, underscores, exponent, 0x, 0o and 0b integers, NaN, Infinity, inf. Bad text is 22P02. Output shows exactly `scale` decimals.
3. Result scale: add and subtract the larger one; multiply the sum, at most 16,383; divide by PostgreSQL's rule: q = weight1 - weight2, less one when the first digit of the dividend is not above that of the divisor; scale = 16 - 4 * q, at least both input scales, at least 0, at most 1,000. Here weight and first digit are those of the first non-zero base 10,000 digit. Rounding is half away from zero. The remainder has the sign of the dividend. Division by zero is 22012.
4. NaN equals itself and is above everything. Infinity minus infinity, and zero times infinity, are NaN; a finite number over infinity is 0.
5. round and trunc to a scale (negative ones too), ceil, floor, abs, sign, sqrt (scale 15 - 2 * w for an argument of base 10,000 weight w >= 0, so sqrt(2) shows 15 decimals; at least the argument's scale, 0 to 1,000; the recorded cases settle numbers below 1). exp, ln, log and power on numeric are 0A000.
6. apply_typmod: round to the scale, then 22003 "numeric field overflow" when too large. A NaN in a Decimal column is stored as i128::MAX, which is above every value of 38 digits, so order and statistics stay right. Export it as DECIMAL_NAN and say in the doc comment that it is on disk. Infinity does not fit a column with a precision (22003).
7. Decimal fast path: add, subtract, multiply and compare in i128 with checked steps. An overflow falls back to Num and never wraps.

In datetime.rs and timezone.rs:
8. Range of dates 4713-11-24 BC to 5874897-12-31, of timestamps to 294276-12-31; infinity and -infinity as B1. Out of range is 22008, text we cannot read 22007.
9. Input: ISO 8601 with a space or T, 1 to 6 fraction digits (more are rounded), Z and offsets of hours, minutes and seconds, zone names, BC, month names (Jan 2 2024, 2 January 2024), 01/02/2024 as month first, 20240102, epoch, now, today, tomorrow, yesterday, 24:00:00, second 60. List the accepted forms in the module's doc comment; everything else is 22007.
10. Output: ISO style only, fraction without trailing zeros, offset +00, +05:30 or +00:19:32, years of at least four digits, " BC" at the end.
11. Interval: verbose units with any mix of signs, "1-2", "3 04:05:06", ISO P1Y2M3DT4H5M6S, "ago", infinity. Output in the postgres style: `1 year 2 mons -3 days +04:05:06.7`. Fractions move down as in PostgreSQL: a month is 30 days and a day 24 hours.
12. Arithmetic: date plus integer; date minus date gives an integer; timestamp minus timestamp gives days and time; adding an interval adds months first, cut to the last day of the month, then days, then microseconds. For timestamptz months and days count in the session's zone. Interval times and divided by float8, age, justify_days, justify_hours, justify_interval, date_trunc, extract (numeric result; seconds and epoch with 6 decimals), make_date, make_timestamp, make_interval. Rounding to typmod p is half away from zero.
13. TimeZone::named: zone names in any case from the TZif data of jiff-tzdb, read by our own parser, including the rule text at the end for years after the table. "UTC", and plain hours such as '+5' or -3.5, count as east of Greenwich. An unknown name is 22023. If the owner refused the data, only UTC and offsets work. For a local time that does not exist use the offset from before the jump. For one that occurs twice use the offset from after the change.
14. Abbreviations: UTC, GMT, Z, the eight of the United States, and those of the session's own zone, which win.
15. Fixture: at least 900 cases, recorded with record.sh: scales of 200 divisions, both edges of every range, 40 clock changes in 8 zones (one with 30 minutes, one south of the equator, one after 2037), every interval form, leap days. If no PostgreSQL 18 is at hand, stop and ask. Never write the .tsv by hand.

Tests to write:
- it_numbers_dates_pg.rs: every recorded line gives the same text and SQLSTATE.
- prop_numeric.rs (property): against a slow reference in the test that works on decimal strings: add, subtract, multiply, divide with remainder; text round trip; the Decimal path equals the Num path, also at the edge of i128.
- prop_datetime.rs (property): days to calendar and back over the whole range; text round trips; local to UTC to local in every zone outside clock changes; the parser never panics on random text.

Check: `cargo xtask check sql --fuzz type_text,type_binary`

Do not build: casts between types (M10-S5), the SQL function table (M10-S7), to_char and to_date, other date styles, time with time zone (0A000).

Done when: all recorded answers match, and every difference that stays is in M10-S11.md with its reason.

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

## M10-S6 Catalog stored in branchable tables

- **Kind:** Build
- **Category:** SQL catalog
- **Stage:** 4
- **Runs after:** M10-S3

### Files

- Change: `crates/sql/src/catalog/tables.rs`
- Change: `crates/sql/src/catalog/bootstrap.rs`
- Change: `crates/sql/src/catalog/lookup.rs`
- Change: `crates/sql/src/catalog/cache.rs`
- Change: `crates/sql/src/catalog/ddl.rs`
- Change: `crates/sql/src/catalog/reclaim.rs`
- Add: `docs/catalog.md`
- Add: `crates/sql/tests/model_catalog.rs`
- Add: `crates/sql/tests/it_catalog.rs`
- Add: `crates/sql/tests/crash_catalog.rs`
- Add: `crates/sql/tests/golden_catalog.rs`
- Add: `crates/sql/golden/v1/catalog.rows`
- Add: `fuzz/corpus/catalog_row/`

### How

1. Keep tables, columns, schemas and views as rows in ordinary engine tables with reserved ids.
2. Write each schema change as one commit that also changes a stamp row, so two changes at once cannot both win.
3. Cache what was read under that stamp. Branches that have the same stamp share the cache.
4. Give out table ids that are unique over all branches.
5. Free the rows of dropped tables in the background with the engine's one-step drop. It works while branches live and never gets in the way of a fast-forward.

### Why

A schema that lives beside the data in the same branch is what makes a schema change on a branch safe to try and safe to throw away.

### Impact

Tables can be created, found and dropped on any branch, and a crash leaves the whole change or none of it. It unblocks M10-S8 and M10-S9. Red tier: stored rows, and code that deletes data. Read `docs/catalog.md` and `reclaim.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S6 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B0, B1, B5, B7, B8, B9, B21 and C1; crates/engine/src/engine.rs, snapshot.rs, scan.rs and state.rs (the rules of Schemas); crates/sql/src/catalog/, types/pgtype.rs and sqlstate.rs (from M10-S3); crates/testkit/src/model.rs and seeds.rs.

Goal: Store the SQL catalog in engine tables 20 to 26, in the branch of the data. A schema change is one commit, local to its branch.

Files:
  - Change crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/bootstrap.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/cache.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/catalog/reclaim.rs
  - Add docs/catalog.md, crates/sql/tests/model_catalog.rs, crates/sql/tests/it_catalog.rs, crates/sql/tests/crash_catalog.rs, crates/sql/tests/golden_catalog.rs, crates/sql/golden/v1/catalog.rows
  - Add fuzz/corpus/catalog_row/

Build:
1. tables.rs, version 1, ids as I64, key columns before the semicolon:
   20 state: id (always 1); format I32 = 1, stamp Uuid, next_object I64
   21 schemas: id; name, owner
   22 relations: id; schema, name, kind (r table, v view), storage (engine table id, 0 for a view), version I32, owner, key_attnums Text, key_name, hidden_key Bool, view_sql, view_path, options Json
   23 names: schema, name; relation id
   24 columns: relation, attnum I16; column_id, name, type_oid, typmod I32, not_null, default_sql, dropped
   25 depends: ref_id, ref_attnum, dependent_id; kind (n stops a drop, a goes along with it)
   26 reclaim: storage; branch
   docs/catalog.md describes them and the rules below.
2. Rows read back are untrusted: a wrong type or an unknown kind or type oid is Corrupt { what: "catalog" }. A format above 1 is VersionTooNew.
3. bootstrap.rs, run by Database::open on MAIN: without a state row, register the seven tables (repeating it is harmless) and write in one commit the state row and the schemas pg_catalog (11), public (2200) and information_schema (13000), owner 10. Other catalog rows without a state row are Corrupt.
4. Stamp: every commit that writes tables 20 to 25 also writes the state row with 16 new random bytes from env.rng. Only CatalogWriter builds such rows, and finish() always adds it. Two schema changes at once on one branch thus write one key, and the second gets Conflict.
5. Storage ids are global, because register_schema is: take max(1,000, last_table_id() + 1), register version 1 (key_desc empty: primary keys ascend), and on AlreadyExists try the next, at most 100 times. A table's relation id is 15,384 plus its first storage id: unique over all branches, and from 16,384 up as PostgreSQL's user ids. Views and schemas take next_object, from 1,000,000,000 up; two branches may give out the same one, which M15 has to report.
6. A table without a primary key gets a hidden one: ColumnId 0, type Uuid, no entry in table 24. A key type must pass ColumnType::can_be_key, else 42804.
7. lookup.rs: Catalog::open(source: &dyn CatalogSource, cache) reads the state row, one get per snapshot. relation(schema, name, path) without a schema searches pg_catalog and then the path. relation_by_id, schema_by_name, dependents(id). pg_catalog and information_schema are empty until M13.
8. cache.rs: from (stamp, relation) to Arc<Relation>, misses included; above sql.catalog_cache_bytes, held in a BudgetLine::Query reservation, the least recently used go. If the budget refuses, serve the relation uncached. The key is the stamp, not the branch, so 10,000 branches with one schema share one copy. Hold no lock during an engine read.
9. ddl.rs: CatalogWriter::new(catalog, engine) with create_schema, drop_schema, create_table(NewTable), create_view, replace_view, drop_relation(id, cascade), truncate(id); finish() -> Vec<WriteOp>. Codes: 42P07 relation exists, 42P06 schema exists, 42939 for a schema name starting with pg_, 42701 column twice, 54011 over 1,600 columns with the hidden key counted, 2BP01 when others depend on it without CASCADE (detail lists at most 100 names).
10. truncate gives the table a new storage id with the same schema. drop and truncate queue the old storage id in table 26 with this branch's id, also for a table inherited from an ancestor.
11. Rule for later milestones, in docs/catalog.md: any change to a table, an index or constraint included, writes its row in 22 again, because writers check that this row did not change.
12. reclaim.rs: step(engine, branch) takes one entry of 26, checks that no row of 22 names its storage id, else Corrupt, and, if the branch still sees a row there, calls Engine::drop_table_rows(branch, storage) (B5, B7). That is no commit, so it runs on the parent of a live branch too, and a later fast-forward still works. An entry with a lower branch id was inherited: skip it. One with a higher id came with a fast-forward: do it here. On MAIN finish() also deletes entries already done, so tidying up needs no commit of its own; elsewhere they stay, because a fast-forward must carry them.

Tests to write:
- model_catalog.rs (model): random changes, lookups and forks on up to 6 branches (experimental.branches on), cache of 64 KB, against a plain model per branch.
- it_catalog.rs: two sessions create the same table at once and one gets Conflict; a table created on a branch is absent on MAIN and on its siblings; two branches create tables at the same time with different storage ids; an old snapshot still sees a dropped table and its rows after reclaim; a drop and a later schema change on a child leave MAIN's rows until the child is fast-forwarded, then they go; a drop on MAIN, reclaimed while a child lives, leaves the child its rows; a branch made between drop and reclaim still fast-forwards.
- crash_catalog.rs, suite "catalog": crashes in bootstrap, create, drop, truncate and reclaim. After reopening each change is whole or absent, and no row of a live table is missing.
- golden_catalog.rs (golden): catalog.rows, a text dump of all catalog rows after a fixed list of changes, is read.
- unit: each error code; a row with one changed field is Corrupt or valid.

Check: `cargo xtask check sql --sim catalog --fuzz catalog_row`

Do not build: indexes, constraints, sequences and statistics (tables 50 to 59, M11), ALTER TABLE, enums and comments (M13), roles (M12), the session that commits these rows (M10-S10).

Done when: the model agrees on all branches, no crash leaves half a change, and reclaim never touches a table that is still named.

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

## M10-S7 Expressions and functions on batches

- **Kind:** Build
- **Category:** SQL execution
- **Stage:** 4
- **Runs after:** M10-S3

### Files

- Change: `crates/sql/src/expr/eval.rs`
- Change: `crates/sql/src/expr/ops.rs`
- Change: `crates/sql/src/expr/compare.rs`
- Change: `crates/sql/src/expr/agg.rs`
- Change: `crates/sql/src/expr/func.rs`
- Change: `crates/sql/src/expr/func/mathfn.rs`
- Change: `crates/sql/src/expr/func/stringfn.rs`
- Change: `crates/sql/src/expr/func/timefn.rs`
- Change: `crates/sql/benches/expr_eval.rs`
- Add: `crates/sql/tests/prop_expr.rs`
- Add: `crates/sql/tests/it_functions.rs`
- Add: `crates/sql/tests/prop_agg.rs`
- Add: `crates/sql/tests/fixtures/pg18-functions.cases`
- Add: `crates/sql/tests/fixtures/pg18-functions.tsv`

### How

1. Evaluate an expression for a whole batch of rows at once, only for the rows that are selected.
2. Follow three-valued logic and PostgreSQL's order for `CASE`, `AND` and `OR`.
3. Keep one table of functions and operators with their types, whether they can change their answer, and whether they can leak.
4. Give every aggregate a state that can be saved and merged, so M11 can spill it.
5. Provide the one key for grouping and the one key for sorting that all operators use.

### Why

Every filter, join and total goes through this code. It must be fast, and it must fail exactly where PostgreSQL fails: an overflow that wraps is a wrong answer.

### Impact

Any bound expression can run on a batch. It unblocks M10-S8 and M10-S9. Amber tier: no bytes on disk, but the leakproof flags later guard row security, so read that list.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S7 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B1, B2, B9 and B14; DATABASE_SPEC.md 6.8; crates/sql/src/expr/, exec/mod.rs (EvalCtx), types/ and sqlstate.rs (from M10-S3; tree.rs is complete); crates/base/src/batch.rs and keyenc.rs; PostgreSQL 18 documentation, chapters 4.2.14 "Expression Evaluation Rules" and 9 "Functions and Operators".

Goal: Evaluate bound expressions and aggregates on batches, with PostgreSQL's results, null rules and error codes.

Files:
  - Change crates/sql/src/expr/eval.rs, crates/sql/src/expr/ops.rs, crates/sql/src/expr/compare.rs, crates/sql/src/expr/agg.rs, crates/sql/src/expr/func.rs, crates/sql/src/expr/func/mathfn.rs, crates/sql/src/expr/func/stringfn.rs, crates/sql/src/expr/func/timefn.rs, crates/sql/benches/expr_eval.rs
  - Add crates/sql/tests/prop_expr.rs, crates/sql/tests/it_functions.rs, crates/sql/tests/prop_agg.rs, crates/sql/tests/fixtures/pg18-functions.cases, crates/sql/tests/fixtures/pg18-functions.tsv

M10-S5 (casts, json) and M10-S11 (numeric, dates) are built at the same time. Call their signatures. Mark tests that need them #[ignore = "after M10-S5 and M10-S11"]; M10-S10 turns them on.

Build:
1. eval(expr, input, cx) returns a vector as long as the batch. Only selected rows are computed; the others are null and can never raise an error. filter(expr, input, cx) returns the rows that are true, not null. eval_const needs no input. Dispatch once per batch, then run a typed loop.
2. AND: evaluate the terms from left to right, each only for rows not yet false. OR the same for true. CASE: each condition only for rows without a match so far, each result only for its rows. COALESCE and IN stop early too. So CASE WHEN b <> 0 THEN a / b END never divides by zero. Strict functions give null for a null argument without being called.
3. ops.rs, operators by symbol and argument types: + - * / % ^ @ & | # ~ << >> on numbers; = <> < <= > >= on every pair of types PostgreSQL has, int2 with int8, float4 with float8 and date with timestamp included; || ; LIKE and ILIKE; date and interval arithmetic. Integer results out of range are 22003 ("integer out of range"), the smallest value divided by -1 too, while its remainder is 0. Division by zero is 22012, for floats also. A float result that becomes infinite from finite inputs, or zero from finite non-zero ones in * and /, is 22003. NaN equals NaN and is the largest.
4. compare.rs: text by bytes; char(n) without trailing spaces; intervals by 30-day months; rows column by column with SQL null rules; IS DISTINCT FROM. group_key(columns, row, out): equal values give equal bytes, across Decimal and Numeric, -0 and 0, and jsonb through json::jsonb_key; json is 42883. sort_key(columns, desc, nulls_first, row, out): byte order equals SQL order. Neither has the 2,704 byte limit of encode_key. hash_bytes(bytes, seed): XXH64, seeded per statement from EvalCtx.rng, so that no client can prepare collisions.
5. func.rs: TABLES lists one static table per file, so that later milestones add a line and a file. result_type(func, args) fixes ty and phys: + - * on Decimal stay Decimal while the precision fits 38 digits, everything else numeric is Numeric. candidates(name) serves the binder. Volatility as in pg_proc. leakproof is true only when neither an error nor its text can depend on an argument; start from PostgreSQL's proleakproof and record the list. A PostgreSQL function that we lack is 0A000, from a list of names; only unknown names are 42883.
6. mathfn: abs, ceil, ceiling, floor, round, trunc, sign, mod, div, power, sqrt, cbrt, exp, ln, log, log10, pi, degrees, radians, sin, cos, tan, asin, acos, atan, atan2, gcd, lcm, random, setseed. round(float8) goes half to even, round(numeric) half away from zero.
7. stringfn: length, char_length, octet_length, lower, upper, initcap, substring, substr, position, strpos, overlay, trim, btrim, ltrim, rtrim, left, right, lpad, rpad, repeat, replace, reverse, split_part, concat, concat_ws, starts_with, translate, ascii, chr, to_hex, encode, decode, quote_ident, quote_literal, quote_nullable, format, pg_typeof, gen_random_uuid, uuidv7. Positions count characters. Case changes go character by character; a character whose change would give several stays as it is. LIKE runs without backtracking over earlier wildcards; a trailing escape is 22025. Regular expressions and SIMILAR TO are 0A000.
8. timefn: now, current_date and their relatives use EvalCtx.now_micros, fixed for the statement; clock_timestamp does not. The rest calls datetime.rs.
9. A function whose result can grow works out the size first and calls cx.scratch.charge. A single value over 256 MB is 54000.
10. agg.rs: count, sum, avg, min, max, bool_and, bool_or, every, string_agg, stddev, stddev_samp, stddev_pop, variance, var_samp, var_pop. Result types: sum of int2 and int4 is int8, of int8 and numeric numeric, of floats and intervals the same type; avg of integers and numeric is numeric, of floats float8. Without rows count is 0, the others null. One AggState holds many groups. merge(save(x)) equals x for exact types. DISTINCT and ORDER BY inside a call are the operator's job; FILTER arrives as a selection.

Tests to write:
- prop_expr.rs (property): random trees over random batches equal a slow evaluator in the test that works row by row; the same with random selections; a planted division by zero in an unselected row or an untaken branch never fires.
- prop_expr.rs: group_key and sort_key against a separate comparison function, for every type and both directions.
- prop_agg.rs (property): one state, or many merged through save, give the same result; group order does not matter.
- it_functions.rs: at least 700 cases recorded from PostgreSQL 18 with compat/pgdiff/record.sh. If none is at hand, stop.

Check: `cargo xtask check sql`

Hot path: `cargo xtask bench expr_eval` (a + b on int8, a comparison with a constant, sum of numeric(15,2), LIKE '%x%'). Save the first numbers with --save before.

Do not build: name resolution and choice of overloads (M10-S8), set-returning functions, JSON, array and session functions (M13), window functions (M11).

Done when: the row by row evaluator agrees on all seeds, and every operator has a test for null, overflow and its largest input.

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

## M10-S8 Binder and logical plans

- **Kind:** Build
- **Category:** SQL planning
- **Stage:** 5
- **Runs after:** M10-S4, M10-S5, M10-S11, M10-S6, M10-S7

### Files

- Change: `crates/sql/src/bind/scope.rs`
- Change: `crates/sql/src/bind/coerce.rs`
- Change: `crates/sql/src/bind/expr.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/bind/dml.rs`
- Change: `crates/sql/src/bind/ddl.rs`
- Change: `crates/sql/src/plan/logical.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Add: `crates/sql/tests/it_bind.rs`
- Add: `crates/sql/tests/it_bind_errors.rs`
- Add: `crates/sql/tests/it_plans.rs`
- Add: `crates/sql/tests/plans/`

### How

1. Give every name in a statement one meaning: which table, which column, which function.
2. Work out types and add casts by PostgreSQL's published rules.
3. Write the result as a logical plan that says what to compute, not how.
4. Bind everything a `SELECT` can hold now, also parts that M11 will run.
5. Turn the parts that run today into a physical plan, with key lookups for primary keys.

### Why

Most surprises between two SQL databases come from this step: which overload was chosen, which column a name meant. Following the published rules exactly is cheaper than fixing each surprise later.

### Impact

A parsed statement becomes a typed plan or PostgreSQL's own error code. It unblocks M10-S10, and M11's optimizer works on these plans. Amber tier: no bytes and no deletes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S8 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A2, B1, B9 and B14; docs/catalog.md; crates/sql/src/parse/ast.rs and print.rs, catalog/info.rs and lookup.rs, expr/tree.rs, func.rs and ops.rs, types/cast.rs, plan/physical.rs; PostgreSQL 18 documentation, chapter 10 "Type Conversion" and the page of SELECT.

Goal: Give every name one meaning and every expression a type, by PostgreSQL's rules, and produce a logical plan. Lower the plans that M10 can run.

Files:
  - Change crates/sql/src/bind/scope.rs, crates/sql/src/bind/coerce.rs, crates/sql/src/bind/expr.rs, crates/sql/src/bind/select.rs, crates/sql/src/bind/dml.rs, crates/sql/src/bind/ddl.rs, crates/sql/src/plan/logical.rs, crates/sql/src/plan/lower.rs
  - Add crates/sql/tests/it_bind.rs, crates/sql/tests/it_bind_errors.rs, crates/sql/tests/it_plans.rs, crates/sql/tests/plans/

M10-S9 builds the operators at the same time from plan/physical.rs. Do not change that file.

Build:
1. logical.rs: LogicalPlan with Scan, Values, Filter, Project, Join { kind, on, lateral }, Aggregate { groups, sets, calls }, Window, Distinct, Sort, Limit { with_ties }, SetOp { op, all }, With { name, recursive, plan }, CteRef, Insert, Update, Delete, Empty. Every column has a query-wide id, never reused, so M11 can move nodes without renumbering. Plan is Query, Write, Ddl(DdlPlan) or Command (SET, SHOW, RESET). Display prints one node per line, with stable numbering.
2. scope.rs: tables and aliases in order. USING and NATURAL merge columns. LATERAL and subqueries look outwards and give Outer { depth }. Codes: 42P01 relation or missing FROM entry, 42703 column, 42702 ambiguous, 42712 alias twice. Hidden keys are never found and never part of a star.
3. coerce.rs, the steps of chapter 10 in order: an exact match wins; one unknown argument first takes the other's type; drop candidates that need casts that are not implicit; most exact matches; preferred types; then the category of unknown literals, text first. 42883 for none, 42725 for several, each with PostgreSQL's hint. Common type of CASE, UNION, VALUES, IN and COALESCE as in 10.5, else 42804. Constants are cast at once, with the literal's position in the error.
4. Parameters take the type of their first use; two different types are 42P08. An output column that is still unknown becomes text. A parameter that nothing gave a type, as in $1 IS NULL, is 42P18. Return the types for Prepared.
5. select.rs: names of output columns as PostgreSQL makes them (column, function, type of a cast, case, ?column?). A bare name in ORDER BY is an output name first, in GROUP BY an input column first; a plain number is a position in both. Aggregates in WHERE, nested ones, and columns that are not grouped are 42803; a grouped primary key frees the other columns of its table. DISTINCT ON must agree with ORDER BY (42P10). SELECT DISTINCT with an ORDER BY expression outside the list is 42P10. LIMIT and OFFSET are int8. Bind subqueries, CTEs, set operations and windows in full. Functions that return sets, FOR UPDATE and FOR SHARE are 0A000.
6. dml.rs: missing columns take their default or null, DEFAULT works in each place, values get assignment casts (42804 with hint). More values than columns is 42601. A column set twice is 42601. UPDATE ... FROM and DELETE ... USING join. RETURNING and ON CONFLICT are 0A000 until M13. Writing to a view is 0A000.
7. ddl.rs: CREATE and DROP SCHEMA, CREATE TABLE (types, NOT NULL, DEFAULT, one PRIMARY KEY, IF NOT EXISTS with a notice), DROP TABLE and VIEW with IF EXISTS and CASCADE, TRUNCATE, CREATE OR REPLACE VIEW. A default may not name columns or hold a subquery. UNIQUE, CHECK, foreign keys, identity and CREATE INDEX are 0A000 naming M11. TEMP, UNLOGGED, tablespaces and storage parameters are 0A000, never ignored. The wrong kind of object is 42809.
8. Views: at creation bind the query, expand stars, write full schema names, and store print()'s text, so a column added later does not appear. On use, parse and bind the stored text on its own, without the caller's search path. Views in views stop at 32 levels (54001).
9. lower.rs: only the columns that are needed. A WHERE part moves down to the Scan of its one table, or into the `on` of an inner join, only through inner joins and the kept side of an outer join, never into the side that can be filled with nulls, and never with a volatile function. Distinct becomes Aggregate, RIGHT JOIN a turned LEFT JOIN, Sort under Limit gets `top`. Equality on leading key columns, then one range, becomes KeyBounds; the whole key, or IN on a key of one column, becomes points. The other side may hold no column and must cast to the key's type without loss; never for char(n). The filter stays in place as well. Subqueries in expressions, LATERAL, With, SetOp, Window, grouping sets and WITH TIES are 0A000 "<part> is not supported yet".
10. Recursion follows sql.max_depth. Errors carry the position of the name or operator.

Tests to write:
- it_plans.rs: files in tests/plans/ with a statement and its expected logical and physical plan, worked out by hand, at least 120: joins, views, CTEs, windows, parameters, key bounds.
- it_bind.rs: 150 calls with the overload and result type that PostgreSQL chooses; pg_typeof and output names, noted from a real PostgreSQL 18.
- it_bind_errors.rs: every code above with its message and position, at least two cases each.
- unit in coerce.rs: each step of chapter 10 decides at least one case.

Check: `cargo xtask check sql`

Do not build: operators (M10-S9), rewriting, statistics, EXPLAIN and running subqueries (M11), privileges (M12), row security (M15).

Done when: every clause of our syntax tree is bound or refused with a position, and the overload cases match PostgreSQL.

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

## M10-S9 Basic operators

- **Kind:** Build
- **Category:** SQL execution
- **Stage:** 5
- **Runs after:** M10-S5, M10-S11, M10-S6, M10-S7

### Files

- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/exec/scan.rs`
- Change: `crates/sql/src/exec/filter.rs`
- Change: `crates/sql/src/exec/project.rs`
- Change: `crates/sql/src/exec/limit.rs`
- Change: `crates/sql/src/exec/sort.rs`
- Change: `crates/sql/src/exec/agg.rs`
- Change: `crates/sql/src/exec/nestloop.rs`
- Change: `crates/sql/src/exec/values.rs`
- Change: `crates/sql/src/exec/dml.rs`
- Change: `crates/sql/benches/exec_basic.rs`
- Add: `crates/sql/tests/it_exec.rs`
- Add: `crates/sql/tests/prop_exec.rs`
- Add: `crates/sql/tests/it_exec_dml.rs`
- Add: `crates/sql/tests/mem_exec.rs`

### How

1. Turn a physical plan into a tree of operators that hand batches to each other.
2. Read only the columns that are needed, and look up single rows by key.
3. Sort, group and join in memory, with every byte reserved. When memory runs out the query fails cleanly until M11 teaches it to spill.
4. Turn inserts, updates and deletes into write operations, and refuse a key that exists.
5. Check for cancellation in every loop.

### Why

This is the part that touches rows. An insert that overwrites a row instead of refusing it would lose data without a word.

### Impact

Physical plans run. It unblocks M10-S10, and M11 adds operators beside these. Red tier: `dml.rs` decides what is written, so read its key checks.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S9 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A2, A4, B1, B2, B5 and B9; docs/catalog.md; crates/sql/src/exec/, plan/physical.rs, expr/, catalog/info.rs and sqlstate.rs; crates/engine/src/snapshot.rs and scan.rs; crates/sql/tests/support/mod.rs; crates/testkit/src/alloc.rs.

Goal: Run physical plans: scan, values, filter, project, limit, sort, aggregate, nested loop join, insert, update and delete, with every growing structure inside the budget.

Files:
  - Change crates/sql/src/exec/build.rs, crates/sql/src/exec/scan.rs, crates/sql/src/exec/filter.rs, crates/sql/src/exec/project.rs, crates/sql/src/exec/limit.rs, crates/sql/src/exec/sort.rs, crates/sql/src/exec/agg.rs, crates/sql/src/exec/nestloop.rs, crates/sql/src/exec/values.rs, crates/sql/src/exec/dml.rs, crates/sql/benches/exec_basic.rs
  - Add crates/sql/tests/it_exec.rs, crates/sql/tests/prop_exec.rs, crates/sql/tests/it_exec_dml.rs, crates/sql/tests/mem_exec.rs

The binder (M10-S8) is built at the same time. Build your plans by hand in tests. Do not change plan/physical.rs.

Build:
1. Contract of every operator, written in exec/build.rs: open, next until None (then always None), close. close may come at any time, also after an error, and gives back all memory. A batch may carry a selection, and every operator respects it. next checks cx.cancel once per batch, and inner loops after every 1,024 steps. No batch is empty. open may follow close.
2. build(plan) -> Box<dyn Operator>. A plan over 200 levels is 54001. Place::Gpu is NotSupported.
3. scan.rs: evaluate KeyBounds once in open. A null bound gives no rows. Points go to get or get_many of cx.snapshot (a ReadView), each key once. Otherwise its scan, with a range over the leading key columns and ScanOrder::Forward (M11-S9 adds Backward). Ask for the needed columns plus those of the filter. Terms "column, comparison, constant" also go down as a ScanFilter, for integers, bool, date, timestamps, uuid, text and Decimal with a constant of the column's own type. It is a hint, so the filter always runs again.
4. filter.rs narrows the selection without copying. When fewer than one row in eight is left, copy the rows together. project.rs moves plain columns and evaluates the rest. values.rs evaluates its rows in batches of 1,024.
5. limit.rs: null means no limit. Negative is 2201W, for OFFSET 2201X. It stops asking its input as soon as it has enough.
6. sort.rs: keep the input batches and one sort_key per row, sort by key bytes, equal keys in arrival order. With `top` of up to 10,000 keep only that many rows in a heap.
7. agg.rs: a map from group_key to a group number, and the first seen values of the group columns for output. Groups come out in order of arrival. Without GROUP BY there is exactly one group, also for no input. DISTINCT inside a call keeps a set per group; ORDER BY inside a call sorts that group's arguments first; FILTER is a selection.
8. nestloop.rs: inner, left, full, semi and anti. Read the right side into memory once, then test each left batch against it in steps. An `on` that is null counts as no match. Full joins mark the right rows that matched and return the others at the end.
9. Memory: each of sort, aggregate, join and the dml key set takes its own reservation from cx.memory on BudgetLine::Query and grows it before it allocates. OverBudget becomes 53200 "out of memory" with a hint that names memory.total_bytes. Nothing spills yet.
10. dml.rs, Insert: make hidden keys as 16 bytes: 8 of statement time in microseconds, 5 random ones drawn once per statement, 3 of a counter, then a new random part after 16,777,216 rows. Check NOT NULL: 23502 `null value in column "a" of relation "t" violates not-null constraint`. For a real primary key, look up every batch of new keys with get_many, and keep the keys of this statement in a set. A hit in either is 23505 `duplicate key value violates unique constraint "t_pkey"` with the detail `Key (id) already exists.` The detail names columns and never values (contracts A2). SqlError also gets the names of schema and table, and of the column (23502) or constraint (23505).
11. Update: a target row that arrives twice, through a join, is changed once. When the key changes, delete the old and put the new. Check new keys against the snapshot and against this statement, after leaving out the keys the statement removes. So UPDATE t SET id = id + 1 works here, where PostgreSQL may refuse it: record that. Delete: each key once.
12. Writes go to cx.writes only. The operator returns one batch with the count. Every table written gets the relation's storage id and version. Reads use the snapshot only, so a statement never sees its own changes.

Tests to write:
- it_exec.rs: every operator with 0, 1, 1,023, 1,024, 1,025 and 10,000 rows, with and without selections; every join kind with nulls and without matches; reopening after close; an error in the middle.
- prop_exec.rs (property): random small tables and plans against a simple evaluator in the test that works on lists of rows; same rows, and the same order after Sort.
- it_exec_dml.rs: a duplicate key in the table and inside one statement; NOT NULL; the names in both errors; swapping two keys in one UPDATE; a join that hits a target twice; the key maker alone, over the change of its random part at 16,777,216 rows, never repeats a key.
- mem_exec.rs (memory): sort, group and join 200,000 rows with a small budget: 53200, and the Query line is back at its start. At any time the heap stays below the reservation plus 512 KB.
- it_exec.rs: cancel from another task stops a join of 100,000 by 100,000 rows within 100 ms.

Check: `cargo xtask check sql`

Hot path: `cargo xtask bench exec_basic` (scan with filter over 1 million rows, group by 1,000 keys, one key lookup). Save the first numbers with --save before.

Do not build: spilling, hash and merge joins, set operations, windows and subqueries (M11), commits and retries (M10-S10), RETURNING (M13).

Done when: the list evaluator agrees on all seeds, no insert replaces an existing row, and every error path gives its memory back.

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

## M10-S10 Sessions and comparison with PostgreSQL

- **Kind:** Build
- **Category:** Wiring and tests
- **Stage:** 6
- **Runs after:** M10-S8, M10-S9

### Files

- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/session/mod.rs`
- Change: `crates/sql/src/session/settings.rs`
- Change: `crates/sql/benches/sql_point.rs`
- Change: `crates/sql/tests/it_functions.rs`
- Change: `crates/sql/tests/prop_expr.rs`
- Change: `crates/sql/tests/prop_agg.rs`
- Change: `.github/workflows/nightly.yml`
- Add: `crates/sql/examples/shell.rs`
- Add: `crates/sql/tests/it_session.rs`
- Add: `crates/sql/tests/it_slt.rs`
- Add: `crates/sql/tests/crash_sql.rs`
- Add: `crates/sql/tests/slt/`
- Add: `compat/pgdiff/Cargo.toml`
- Add: `compat/pgdiff/Cargo.lock`
- Add: `compat/pgdiff/README.md`
- Add: `compat/pgdiff/run.sh`
- Add: `compat/pgdiff/differences.md`
- Add: `compat/pgdiff/src/main.rs`
- Add: `compat/pgdiff/src/ours.rs`
- Add: `compat/pgdiff/src/theirs.rs`
- Add: `compat/pgdiff/src/compare.rs`
- Add: `compat/pgdiff/src/generate.rs`
- Add: `compat/pgdiff/src/shrink.rs`
- Add: `compat/pgdiff/scripts/`

### How

1. Join parser, catalog, binder and operators into a session that runs SQL text.
2. Commit each statement on its own, and run it again when another writer was faster.
3. Build a tool that sends the same script to us and to a real PostgreSQL 18 and compares rows, types and error codes.
4. Add a generator of random queries, and cut a difference down to the shortest query that shows it.
5. Save PostgreSQL's answers as test files, so CI can check them without a PostgreSQL.

### Why

Each part was tested alone. Only the whole, set against the real thing, shows whether we give PostgreSQL's answers.

### Impact

SQL works from text to stored rows, on any branch, and every later SQL slice has a tool that finds wrong answers. It completes M10 and unblocks M11. Red tier: it decides what gets committed and when a statement runs again.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M10-S10 of docs/development-plan/M10-sql-core.md.

Read first: docs/development-plan/00-contracts.md A2 to A5, B5, B7 to B10, B12 and B22; docs/catalog.md; all of crates/sql/src/; compat/pgdiff/pg18.sh; crates/testkit/src/seeds.rs; the M10 files in docs/decisions/; .github/workflows/nightly.yml.

Goal: Make Database and Session run SQL, one commit per statement, and compare every answer with a real PostgreSQL 18.

Files:
  - Change crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/session/mod.rs, crates/sql/src/session/settings.rs, crates/sql/benches/sql_point.rs, crates/sql/tests/it_functions.rs, crates/sql/tests/prop_expr.rs, crates/sql/tests/prop_agg.rs, .github/workflows/nightly.yml
  - Add crates/sql/examples/shell.rs, crates/sql/tests/it_session.rs, crates/sql/tests/it_slt.rs, crates/sql/tests/crash_sql.rs, crates/sql/tests/slt/
  - Add compat/pgdiff/Cargo.toml, compat/pgdiff/Cargo.lock, compat/pgdiff/README.md, compat/pgdiff/run.sh, compat/pgdiff/differences.md, compat/pgdiff/scripts/
  - Add compat/pgdiff/src/main.rs, compat/pgdiff/src/ours.rs, compat/pgdiff/src/theirs.rs, compat/pgdiff/src/compare.rs, compat/pgdiff/src/generate.rs, compat/pgdiff/src/shrink.rs

Build:
1. Database::open: open the engine, run bootstrap, start one Task for reclaim::step: it looks at every branch once after the start, later only at branches given to wake_reclaim(branch), which a commit that drops something calls. engine() gives the engine; close() stops the task.
2. Session: SessionAuth, a branch (MAIN; use_branch(BranchId) changes it), settings, notices, a cancel handle. execute keeps its rows under a Query reservation (53200 when refused). Prepared holds the tree, parameter types, columns, plan and the catalog stamp.
3. One statement: snapshot, as a ReadView; Catalog::open; bind; lower; build; run into the sink; commit. DROP, CREATE and TRUNCATE take the rows of CatalogWriter::finish. Parse the whole text before running anything, so a syntax error in the last statement runs none.
4. Commit: CommitRequest with snapshot = the statement's seq, schema_versions for every table written, and the condition RowUnchangedSince on the relations row (table 22) of each, so that a table changed or dropped meanwhile stops the commit. This condition is the product's own, so it works with experimental.safe_retries off (contracts B8). On Conflict run the statement again on a new snapshot, at most 10 times (B10), then 40001. Only a statement that sent no row to the sink may run again. A write set over buffer.max_commit_bytes is 54000 with a hint; larger ones come with M12.
5. BEGIN, COMMIT, ROLLBACK and savepoints are 0A000 until M12. PostgreSQL runs a text of several statements as one transaction. Until M12 a text with more than one statement that writes is 0A000 too, never half applied.
6. run with a Prepared: when the stamp differs, bind again; if the result columns changed, 0A000 "cached plan must not change result type". Check the count and types of the arguments.
7. settings.rs: SET, SHOW, RESET and SHOW ALL for TimeZone, DateStyle (ISO only), IntervalStyle (postgres only), extra_float_digits, bytea_output, search_path, application_name, client_encoding (UTF8 only), standard_conforming_strings (on only). A known name with a value we lack is 0A000, a bad value 22023, an unknown name 42704. Names with a dot are kept as text. SET LOCAL is 0A000.
8. shell.rs: `shell <dir>` reads from the terminal or a pipe, runs each statement on its own as psql does, and prints tables like psql, errors with SQLSTATE and a caret line. \branch <name> creates a branch from the current one and moves to it, \use <name> moves, \d lists tables, \q leaves.
9. compat/pgdiff: its own workspace with postgres, sqllogictest and our crates by path. `run <scripts>`, `random --seed S --count N`, `record <script> <out.slt>`. Each run starts empty on both sides, with sessions in UTC. Compare per statement: column names, type oids, typmods where the client library shows them, row count, every value as text, SQLSTATE; error positions are counted and reported. Rows are compared without order but with duplicates; under ORDER BY in order, ties without order. Known differences are named rules in differences.md with a reason; a wrong answer is never one.
10. generate.rs: 1 to 4 tables of 0 to 30 rows, few distinct values, nulls, edge values, keys of one or two columns; random SELECT with joins, GROUP BY, HAVING, DISTINCT, ORDER BY, LIMIT, CASE and casts; random changes followed by a full read. Leave out sums of floats and random functions. Errors that depend on evaluation order (22003, 22012 in filters) are counted apart when only one side fails. shrink.rs removes rows, columns and clauses while the difference stays, then prints a script.
11. scripts/: at least 600 statements by topic (types, expressions, select, joins, aggregates, dml, ddl, names, errors, views). record makes the files in tests/slt/ from PostgreSQL's answers. Never write an .slt from ours. run.sh starts PostgreSQL, runs all scripts and 2,000 random cases, and exits 1 on any difference.
12. nightly.yml: a job that installs PostgreSQL 18 from the project's apt repository and runs run.sh with 50,000 cases from a new seed.

Tests to write:
- it_slt.rs: every file in tests/slt/ through the sqllogictest crate, with exact values and SQLSTATEs.
- it_session.rs: 8 sessions raise one counter 1,000 times each, repeating on 40001, and the sum is right; an insert against a DROP of its table fails or commits before it, also with experimental.safe_retries off; a table made on a branch is unknown on MAIN; a plan survives CREATE TABLE elsewhere and is bound again after a change of its table; after each statement, failed ones too, the Query line returns to its start.
- crash_sql.rs, suite "sql": random statements with crashes; acknowledged ones are there whole, others whole or absent.
- it_functions.rs, prop_expr.rs, prop_agg.rs: remove the marks "after M10-S5 and M10-S11". Nothing else there changes.

Check: `cargo xtask check sql --sim sql,catalog --fuzz sql_parse,type_text`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Hot path: `cargo xtask bench sql_point` (one row by primary key, with and without prepare; one-row insert). Report how much of it is the catalog's stamp read.

Do not build: transactions, a server or roles (M12), system tables (M13), the public sqllogictest corpus (M17). If a difference comes from an earlier slice's file, add the failing case, then stop and name the file.

Done when: the check passes, run.sh finds no difference that differences.md does not name, and every .slt answer came from PostgreSQL.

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

After every slice has merged, the owner does these by hand, from the repository root. The program `shell` is in `crates/sql/examples/shell.rs`.

- **All tests:** `cargo xtask check base engine sql --sim sql,catalog --fuzz sql_parse,type_text,type_binary,catalog_row`. The last line is `CHECK PASSED`. Read the list of skipped tests above it.
- **Try it yourself:** `cargo run -p sql --example shell -- /tmp/sqltest`. Enter `CREATE TABLE t (id int PRIMARY KEY, name text, price numeric(10,2));`, `INSERT INTO t VALUES (1, 'tea', 2.5), (2, NULL, 10);`, `SELECT name, price / 3 FROM t ORDER BY id;`, then `INSERT INTO t VALUES (1, 'again', 0);`. The query prints `0.83333333333333333333` and `3.3333333333333333`. The last insert is refused with 23505, and `SELECT * FROM t;` still shows `tea`.
- **The same in PostgreSQL:** start one with `limactl shell --workdir "$PWD" dev env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/pg18.sh start /tmp/pg18`, run the `psql` command it prints inside `limactl shell dev`, and enter the same four statements. Values, number of decimals and error code are equal. Stop it with `stop`.
- **A branch of the schema:** in the shell enter `\branch try`, `CREATE TABLE only_here (a int);`, `INSERT INTO only_here VALUES (1);`, `DROP TABLE t;`. `\d` lists only `only_here`. Then `\use main` and `\d`: `t` is there with both rows, and `SELECT * FROM only_here;` is refused with 42P01.
- **Refused, not ignored:** `SELECT * FROM t FOR UPDATE;`, `CREATE TABLE u (a int UNIQUE);`, `BEGIN;` and `SELECT 'a' ~ 'b';` are each refused with 0A000 and a text that names the part. None may look as if it had worked.
- **Kill it:** with a few thousand rows in a table, start a loop of single inserts through a pipe into the shell, stop it with `kill -9`, and open the folder again. Every insert that was answered is there, `\d` works, and no table is half created.
- **Compare with PostgreSQL at length:** `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`. It ends without a difference. Read `compat/pgdiff/differences.md`: each entry must be a difference you can accept, and none may be a wrong answer.
- **Break it on purpose:** on a scratch branch, change the `+` of the scale rule for numeric multiplication in `crates/sql/src/types/numeric.rs` to take the larger scale, and run the comparison again. It must report a difference and print a short script that shows it. Then put it back, remove the call of `get_many` in the insert check of `crates/sql/src/exec/dml.rs`, and run `cargo xtask check sql`. It must end with `CHECK FAILED`. If either is not caught, stop: the tests are too weak for M11. Throw the branch away.
