# M12 · Transactions, server and sign-in

**Goal:** Turn the SQL library into a database server. Real transactions at all three isolation levels, row locks, roles and grants, the PostgreSQL wire protocol, TLS and password sign-in, and one program that serves them. At the end psql, psycopg, node-postgres and JDBC connect and work.<br>
**Phase:** 3, SQL<br>
**Depends on:** M11<br>
**Spec:** sections 5 (rows "Transactions" and "PostgreSQL wire protocol"), 9 (3c), 10 and 13 (concurrent writers); contracts B9 to B11<br>
**Switches:** `experimental.server`, `experimental.serializable`<br>
**Reserved ids:** engine tables 60 to 64 (60 to 63 used), log records and manifest edits 88 to 95 (none used), error codes 1200 to 1299<br>
**Goes live when:** Gate 3 is approved. Until then the server starts only with `experimental.server` on, and `SERIALIZABLE` works only with `experimental.serializable` on.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M12-S1 | Scaffold: transactions, roles, server, program | Build | 1 | none |
| M12-S2 | Read committed and repeatable read | Build | 2 | M12-S1 |
| M12-S3 | Serializable | Build | 2 | M12-S1 |
| M12-S4 | Row locks | Build | 2 | M12-S1 |
| M12-S5 | Protocol messages | Build | 2 | M12-S1 |
| M12-S6 | TLS, SCRAM, roles and grants | Build | 2 | M12-S1 |
| M12-S7 | Connections, workers and limits | Build | 2 | M12-S1 |
| M12-S10 | Locks, privileges and portals in the session | Build | 3 | M12-S2, M12-S3, M12-S4, M12-S6 |
| M12-S8 | Prepared statements, COPY and branches on a connection | Build | 4 | M12-S5, M12-S6, M12-S7, M12-S10 |
| M12-S9 | Connect with the real clients by hand | Owner | 5 | M12-S8 |

## M12-S1 Scaffold: transactions, roles, server, program

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Change: `crates/testkit/src/lib.rs`
- Add: `crates/base/src/settings/txn.rs`
- Add: `crates/base/src/settings/server.rs`
- Add: `crates/testkit/src/history.rs`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/commit/mod.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/stages.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Add: `crates/engine/src/commit/serial.rs`
- Change: `crates/sql/src/lib.rs`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/sqlstate.rs`
- Change: `crates/sql/src/session/mod.rs`
- Change: `crates/sql/src/parse/ast.rs`
- Change: `crates/sql/src/parse/convert.rs`
- Change: `crates/sql/src/parse/print.rs`
- Change: `crates/sql/src/plan/logical.rs`
- Change: `crates/sql/src/plan/physical.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Change: `crates/sql/src/exec/mod.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/txn/mod.rs`
- Change: `crates/sql/src/txn/view.rs`
- Add: `crates/sql/src/session/portal.rs`
- Add: `crates/sql/src/session/copy.rs`
- Add: `crates/sql/src/exec/lockrows.rs`
- Add: `crates/sql/src/branchfn.rs`
- Add: `crates/sql/src/txn/isolation.rs`
- Add: `crates/sql/src/txn/statement.rs`
- Add: `crates/sql/src/txn/writeset.rs`
- Add: `crates/sql/src/txn/savepoint.rs`
- Add: `crates/sql/src/txn/readset.rs`
- Add: `crates/sql/src/txn/locks.rs`
- Add: `crates/sql/src/txn/deadlock.rs`
- Add: `crates/sql/src/role/mod.rs`
- Add: `crates/sql/src/role/store.rs`
- Add: `crates/sql/src/role/grant.rs`
- Add: `crates/sql/src/role/check.rs`
- Add: `crates/server/Cargo.toml`
- Add: `crates/server/src/lib.rs`
- Add: `crates/server/src/service.rs`
- Add: `crates/server/src/pgservice.rs`
- Add: `crates/server/src/proto/mod.rs`
- Add: `crates/server/src/proto/front.rs`
- Add: `crates/server/src/proto/back.rs`
- Add: `crates/server/src/proto/copy.rs`
- Add: `crates/server/src/proto/machine.rs`
- Add: `crates/server/src/tls.rs`
- Add: `crates/server/src/scram.rs`
- Add: `crates/server/src/listen.rs`
- Add: `crates/server/src/conn.rs`
- Add: `crates/server/src/workers.rs`
- Add: `crates/server/src/cancel.rs`
- Add: `crates/server/src/limits.rs`
- Add: `crates/server/src/fuzz.rs`
- Add: `crates/server/tests/fuzz_quick.rs`
- Add: `crates/cli/Cargo.toml`
- Add: `crates/cli/src/main.rs`
- Add: `crates/cli/src/serve.rs`
- Add: `crates/cli/src/logging.rs`
- Change: `docs/catalog.md`
- Change: `crates/sql/tests/support/mod.rs`
- Add: `fuzz/fuzz_targets/proto_startup.rs`
- Add: `fuzz/fuzz_targets/proto_front.rs`
- Add: `fuzz/fuzz_targets/proto_machine.rs`
- Add: `fuzz/fuzz_targets/copy_rows.rs`
- Add: `fuzz/fuzz_targets/scram_message.rs`

### How

1. Create the server and program crates with every module and its final signatures.
2. Give `ReadView`, the thin layer under every operator since M10, a second form for transactions, so a transaction can later see its own changes everywhere at once.
3. Move the present autocommit loop into the transaction folder without changing it.
4. Add settings, switches, tables, missing syntax tree nodes and fuzz targets.
5. Every new function returns `NotSupported` with the slice that builds it.

### Why

Six slices build next at the same time, in three crates. They can only do that when the types between them exist and no shared file is left to change.

### Impact

M12-S2 to M12-S7 can start together. SQL behaves exactly as before. Red tier: it adds four tables whose columns stay on disk, a stage to the commit path, and a second form of `ReadView`, through which every operator reads. Read those three.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S1 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A1 to A6, B2, B5, B9 to B11, B21 to B23 and C2; docs/catalog.md; crates/sql/src/session/, database.rs, exec/, parse/ast.rs, plan/ and catalog/lookup.rs; crates/engine/src/commit/ and bulk.rs; crates/engine/Cargo.toml and tests/fuzz_quick.rs as patterns.

Goal: Create the server and cli crates and every M12 module with final signatures, and put the seams into the SQL crate, so that six slices can work side by side. SQL behaves as before.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs, crates/testkit/src/lib.rs
  - Add crates/base/src/settings/txn.rs, crates/base/src/settings/server.rs, crates/testkit/src/history.rs
  - Change crates/engine/src/lib.rs, crates/engine/src/bulk.rs, crates/engine/src/commit/mod.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/stages.rs, crates/engine/src/commit/conflict.rs
  - Add crates/engine/src/commit/serial.rs
  - Change crates/sql/src/lib.rs, crates/sql/src/database.rs, crates/sql/src/sqlstate.rs, crates/sql/src/session/mod.rs, crates/sql/src/parse/ast.rs, crates/sql/src/parse/convert.rs, crates/sql/src/parse/print.rs, crates/sql/src/plan/logical.rs, crates/sql/src/plan/physical.rs, crates/sql/src/plan/lower.rs
  - Change crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs, crates/sql/src/txn/mod.rs, crates/sql/src/txn/view.rs
  - Add crates/sql/src/session/portal.rs, crates/sql/src/session/copy.rs, crates/sql/src/exec/lockrows.rs, crates/sql/src/branchfn.rs, crates/sql/src/txn/isolation.rs, crates/sql/src/txn/statement.rs, crates/sql/src/txn/writeset.rs, crates/sql/src/txn/savepoint.rs, crates/sql/src/txn/readset.rs, crates/sql/src/txn/locks.rs, crates/sql/src/txn/deadlock.rs
  - Add crates/sql/src/role/mod.rs, crates/sql/src/role/store.rs, crates/sql/src/role/grant.rs, crates/sql/src/role/check.rs
  - Add crates/server/Cargo.toml, crates/server/src/lib.rs, crates/server/src/service.rs, crates/server/src/pgservice.rs, crates/server/src/proto/mod.rs, crates/server/src/proto/front.rs, crates/server/src/proto/back.rs, crates/server/src/proto/copy.rs, crates/server/src/proto/machine.rs, crates/server/src/tls.rs, crates/server/src/scram.rs, crates/server/src/listen.rs, crates/server/src/conn.rs, crates/server/src/workers.rs, crates/server/src/cancel.rs, crates/server/src/limits.rs, crates/server/src/fuzz.rs, crates/server/tests/fuzz_quick.rs
  - Change docs/catalog.md, crates/sql/tests/support/mod.rs
  - Add crates/cli/Cargo.toml, crates/cli/src/main.rs, crates/cli/src/serve.rs, crates/cli/src/logging.rs
  - Add fuzz/fuzz_targets/proto_startup.rs, fuzz/fuzz_targets/proto_front.rs, fuzz/fuzz_targets/proto_machine.rs, fuzz/fuzz_targets/copy_rows.rs, fuzz/fuzz_targets/scram_message.rs

Build:
1. Crates. server: base, env, engine, sql, tracing, zeroize, aws-lc-rs, tokio (rt, net, time, sync, io-util, signal), rustls (std, tls12, aws_lc_rs, no default features). cli: base, env, engine, sql, server, tracing, clap (derive). A unit test compares branding::BINARY_NAME with env!("CARGO_BIN_NAME"). Both forbid unsafe code and have the lints of A2 and a [package.metadata.check] table (mem64: mem_connections).
2. Settings (default; range). txn: write_set_bytes (4 MB; 64 KB to 16 GB), read_set_bytes (1 MB), recent_writes_bytes (2 MB), lock_bytes (2 MB), max_row_locks (10,000 per table and transaction). server: listen (127.0.0.1), port (5432), database (postgres), workers (0 to 256; 0 = cores, but 4 to 8), max_connections (100; 1 to 10,000), reserved_connections (3), allow_insecure (false), tls_cert, tls_key (empty), max_message_bytes (16 MB; 64 KB to 1 GB), sign_in_timeout_millis (15,000), shutdown_grace_millis (10,000), scram_iterations (4,096; to 1,000,000), reported_version ("18.0"). Set the built flag of both switches. error.rs: Conflict "read changed" 1200, "lock wait" 1201.
3. Engine. serial.rs: ReadSet { tables: BTreeMap<TableId, TableReads>, checked_to: Seq }, TableReads { points, ranges } (sorted encode_key bytes; a range excludes its high end; an empty one means the end of the table), SerialStage, SerialGuard { precheck(&mut ReadSet) }, Engine::serial_snapshot(branch) -> Result<(Snapshot, SerialGuard)>. path.rs: reads calls settings.require(Feature::Serializable) instead of refusing; the stage follows conflict.rs. WriteBatch gains bases: Vec<(u32, Seq)>: from this op on conflicts count from this seq (empty: req.snapshot). BulkWriter gains write_based(op, base). conflict.rs gains Engine::changed_since(branch, table, key, seq) -> Result<bool>. Bases that are not empty are NotSupported("M12-S2").
4. SQL seam. ReadView (txn/view.rs, M10-S3) gains a second form: a Snapshot, a WriteSet with the CommandId that may see it, and an optional ReadRecorder. Its reads are NotSupported("M12-S2"). The signatures and the plain form stay, so no caller changes. ExecCtx gains txn: Arc<TxnCx> { id: TxnId, level: Level, locks: Arc<LockTable>, reruns_left: u32, wait: Mutex<Option<LockTicket>> }. Move the statement loop of session/mod.rs into txn/statement.rs unchanged. CancelHandle gains arm(deadline: Option<Mono>), a CancelReason and check(clock).
5. Syntax: add to ast.rs, convert.rs and print.rs what is missing of SET TRANSACTION, SET SESSION CHARACTERISTICS, AND CHAIN, SET ROLE, FOR NO KEY UPDATE, FOR KEY SHARE, NOWAIT, SKIP LOCKED, role options, GRANT and REVOKE, COPY options, DEALLOCATE ALL, DISCARD ALL. Debug, print.rs and errors show a password as <hidden>. Before the binder, session/mod.rs hands these to isolation::control, role::grant::execute and session::copy. Plans get LockRows { tables, strength, on_busy, want }, and a logical Scan gets check: ScanCheck { Caller, Owner(RoleId), Target }.
6. SQL signatures: WriteSet (a WriteSink) { newest, range, begin_command, mark, rollback_to, commit }; CommandId(u32); Savepoints; ReadRecorder { point, range, finish }; LockTable { acquire(owner, Target, LockMode, OnBusy) -> Result<Acquire>, mark, release_to, release_all }, Target { Row { branch, table, key }, Table { branch, table }, Branch }, LockMode { KeyShare, Share, NoKeyUpdate, Update, IntentShare, Intent, AllShare, Whole }, OnBusy { Wait, NoWait, Skip }, Acquire { Granted, Skipped, Wait(LockTicket) }, LockTicket { poll, on_ready, block }; Portal, Fetched { Rows(Batch), Done(CommandTag), Wait(LockTicket) }, Session::{bind_portal, fetch, sync, status}; TxnStatus { Idle, InBlock, Failed }; CopyIn; RoleStore, trait PasswordHash { make(&self, password: &str) -> Result<Box<str>> }; Need { object, privileges, as_role }, needs_of(&Plan) -> Result<Vec<Need>>, check(view, who, needs).
7. role/store.rs, schemas complete, described in docs/catalog.md and registered by Database::open. Keys before the semicolon: 60 name; id and the fields of pg_authid. 61 role, member; grantor, admin, inherit, set. 62 kind, object, grantee (0 is PUBLIC), grantor; privileges and grantable as bit sets. 63 name; value Bytes. Only 62 is used on branches other than MAIN.
8. Server signatures. service.rs, complete: trait Service: Send { fn turn(&mut self, turn: &mut Turn<'_>) -> Next; fn urgent(&self) -> bool }, Turn { input: InBuf, output: OutBuf, event, timers, peer }, Event { Bytes, Drained, LockReady, TimedOut, ShuttingDown }, Next { Read, Drain, Wait { ticket, until }, Discard(u64), StartTls, Close }, trait ServiceFactory. front.rs: frame_len(buf, startup, limit) complete. tls.rs: TlsLink { feed, read_plain, write_plain, take_wire }. fuzz.rs complete over the stubs.

Tests to write:
- unit: setting ranges; frame_len with a cut, zero, negative and too large length; an older folder gains tables 60 to 63 once; each statement of 5 prints and parses to the same tree, and no output holds its password.
- All earlier tests pass, it_view_plain.rs of M10 unchanged. Where one builds an ExecCtx by hand you may change that construction only; list those files in M12-S1.md.

Check: `cargo xtask check base engine sql testkit server cli --fuzz proto_startup,proto_front,proto_machine,copy_rows,scram_message,sql_parse`

Do not build: any stub's body.

Done when: the check passes, and M12-S2 to M12-S7 need no change to a mod.rs, lib.rs or Cargo.toml.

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

## M12-S2 Read committed and repeatable read

- **Kind:** Build
- **Category:** Transactions
- **Stage:** 2
- **Runs after:** M12-S1

### Files

- Change: `crates/sql/src/txn/isolation.rs`
- Change: `crates/sql/src/txn/statement.rs`
- Change: `crates/sql/src/txn/view.rs`
- Change: `crates/sql/src/txn/writeset.rs`
- Change: `crates/sql/src/txn/savepoint.rs`
- Change: `crates/sql/src/exec/changes.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Change: `crates/engine/src/bulk.rs`
- Add: `crates/sql/tests/it_txn_rules.rs`
- Add: `crates/sql/tests/it_anomalies.rs`
- Add: `crates/sql/tests/model_txn.rs`
- Add: `crates/sql/tests/crash_txn.rs`
- Add: `crates/sql/tests/mem_txn.rs`

### How

1. Keep every change of a transaction in a private sorted set, spilled to disk when it grows.
2. Lay that set over the snapshot, so each read shows the transaction its own earlier changes.
3. Number the statements, so a statement never sees its own writes and a savepoint is just a number to go back to.
4. Commit all of it at once. First commit wins, row by row.
5. When a single statement loses a race at `READ COMMITTED`, run it again on a newer snapshot.

### Why

Without this every statement stands alone. An application cannot move money from one account to another safely.

### Impact

`BEGIN`, `COMMIT`, `ROLLBACK` and savepoints work, also for changes larger than memory. It unblocks M12-S10. Red tier: isolation, and it changes the engine's conflict check.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S2 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A2 to A4, B5, B9, B10; docs/catalog.md; crates/sql/src/txn/, session/mod.rs, exec/, constraint/gate.rs, catalog/ddl.rs; crates/engine/src/commit/, bulk.rs; the anomalies of github.com/ept/hermitage; PostgreSQL 18's documentation on transaction isolation.

Goal: Real transactions at READ COMMITTED and REPEATABLE READ, with savepoints, and with changes larger than memory.

Files:
  - Change crates/sql/src/txn/isolation.rs, crates/sql/src/txn/statement.rs, crates/sql/src/txn/view.rs, crates/sql/src/txn/writeset.rs, crates/sql/src/txn/savepoint.rs, crates/sql/src/exec/changes.rs
  - Change crates/engine/src/commit/conflict.rs, crates/engine/src/bulk.rs
  - Add crates/sql/tests/it_txn_rules.rs, crates/sql/tests/it_anomalies.rs, crates/sql/tests/model_txn.rs, crates/sql/tests/crash_txn.rs, crates/sql/tests/mem_txn.rs

Build:
1. isolation.rs, control(): every transaction and savepoint statement of ast.rs. READ UNCOMMITTED runs as READ COMMITTED. BEGIN inside a block is warning 25001; COMMIT or ROLLBACK outside one warning 25P01. SET TRANSACTION ISOLATION LEVEL after the first query is 25001. After an error all but COMMIT, ROLLBACK and ROLLBACK TO is 25P02, and COMMIT rolls back with the tag ROLLBACK. Savepoints outside a block are 25P01, an unknown name 3B001. A write in a READ ONLY transaction is 25006. PREPARE TRANSACTION is 0A000. SERIALIZABLE calls settings.require(Feature::Serializable); never run it at a lower level.
2. Snapshots: one per statement at READ COMMITTED. Above it one at the first statement that reads or writes, not at BEGIN; for SERIALIZABLE from Engine::serial_snapshot.
3. writeset.rs, the WriteSink of every statement: a BTreeMap from (table, encode_key bytes) to versions, each with CommandId, put or delete, schema version and base. A statement sees versions of earlier commands only, so INSERT INTO t SELECT * FROM t ends. Rows of CatalogWriter::finish go the same way; their new stamp keeps the catalog cache right. base is the statement's snapshot seq; a second write to a key keeps the base of the first one still alive, because its value may come from it.
4. Memory: count keys and values on a BudgetLine::Query reservation. Over txn.write_set_bytes, or on OverBudget, write all entries as one sorted run through SpillFile (exec/spill.rs), keep the first key of every 64 KB in memory, and merge above 8 runs. The newest visible command wins across memory and runs. changes.rs, where M11 stops with 54000 when full, uses the same runs.
5. savepoint.rs: a stack of name and Mark. A savepoint starts a new command number. ROLLBACK TO removes all versions from that number on: in memory through a journal of keys, in runs by remembering the dead range of numbers, which readers skip. It keeps the savepoint; RELEASE keeps the writes; equal names shadow.
6. view.rs: get and get_many ask the write set first. scan returns the engine's Scan untouched when the set holds nothing for the table. Otherwise it asks for the key columns too, merges by encoded key (an own version replaces the row, an own delete hides it) and drops the extra columns. A ReadRecorder, when present, is told each key asked for, found or not, and the range each scan really walked: up to the last row returned when it stopped early.
7. statement.rs: every statement gets a command number and a Mark. Conflict at READ COMMITTED: go back to the Mark and run again on a new snapshot, at most sql.statement_retries times, then 40001. Outside a block, statement and commit repeat together. Hold result rows in a RowStore until no rerun can follow; a plain SELECT streams. Several statements in one execute() call are one implicit block; M10's refusal of them goes.
8. Conditions, all the product's own (B8), so no switch gates them (from WriteSink::condition, and M10's RowUnchangedSince on the table 22 row of every table written, at the seq of the first statement that wrote it) are kept with their command and sent with the commit. Leave out those on keys this transaction writes: conditions look at the state before the commit, and the conflict check covers own keys. So parent and child may be inserted together. Over 1,000 is 54000. Commit through gate::commit with the foreign keys of all statements.
9. Commit: nothing written sends nothing. After one that dropped a table call Database::wake_reclaim. Take the last live version per key, in key order. Map rows of an older schema version by ColumnId, with ColumnDef.missing for new columns. With nothing spilled and bytes + 48 per row under half of buffer.max_commit_bytes use Engine::commit_async with WriteBatch.bases, else Engine::bulk with write_based. conflict.rs compares each key with its own base. bulk.rs takes the lowest base as its snapshot and keeps keys with a higher one in a map of at most 1 MB, asked before a conflict is reported; past that they count as the lowest, which can only refuse more. changed_since shares the search.
10. Errors: Conflict is 40001 "could not serialize access due to concurrent update". An error from commit_async means not committed. One from ticket.wait(), or SyncFailed, Io or DiskFull from the bulk commit, is 08007 "the outcome of this commit is unknown until the database is reopened". A commit that was sent is not cancelled.

Tests to write:
- it_txn_rules.rs: every rule of 1 with its SQLSTATE; shadowed and released savepoints; CREATE TABLE in a block, rolled back; parent and child in one block.
- it_anomalies.rs: each Hermitage case, both levels, sessions on one thread. READ COMMITTED never shows G0, G1a, G1b, G1c, OTV; REPEATABLE READ also never PMP, P4, G-single. A second writer may get 40001; M12-S10 makes it wait.
- it_anomalies.rs: another session changes a key just before the second statement writes it: no false conflict, small and bulk.
- model_txn.rs (model): 4 sessions, random statements and savepoints, write_set_bytes of 64 KB, against sorted maps.
- crash_txn.rs, suite "txn": transfers over two tables, small and bulk, power cuts. The sum never changes.
- mem_txn.rs (memory): 200 MB inserted in one transaction, then all updated by one statement, under 24 MB of heap.

Check: `cargo xtask check engine sql --sim txn`

Do not build: locks (M12-S4, M12-S10), the serial check (M12-S3).

Done when: the model agrees on all seeds, no crash splits a transaction, and no anomaly appears that its level forbids.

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

## M12-S3 Serializable

- **Kind:** Build
- **Category:** Transactions
- **Stage:** 2
- **Runs after:** M12-S1

### Files

- Change: `crates/engine/src/commit/serial.rs`
- Change: `crates/sql/src/txn/readset.rs`
- Change: `crates/testkit/src/history.rs`
- Add: `crates/engine/tests/model_serial.rs`
- Add: `crates/engine/tests/it_histories.rs`
- Add: `crates/sql/tests/prop_readset.rs`
- Add: `crates/testkit/tests/it_history.rs`

### How

1. Note every key and key range a serializable transaction reads, also when nothing was found there.
2. Keep a short list in memory of what recent commits wrote.
3. At commit, compare the two. If anything it read has changed since, the transaction fails and may try again.
4. When memory runs short, make the notes coarser. That fails more transactions, and never lets a wrong one through.
5. Judge the result with a separate checker that looks for cycles in random histories.

### Why

At lower levels two transactions can each check a rule, both see it hold, and break it together. Serializable is the level that promises this cannot happen.

### Impact

With `experimental.serializable` on, any set of transactions gives a result some one-by-one order would give. The checker is used again in M12-S10 and M17-S3. Red tier: isolation.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S3 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A3, A4, B2, B5, B7, B10 and B22; crates/engine/src/commit/ (path.rs, stages.rs, conflict.rs, serial.rs); crates/engine/src/branch/fast_forward.rs; crates/sql/src/txn/readset.rs and view.rs; crates/testkit/src/history.rs, seeds.rs; crates/base/src/keyenc.rs. Papers, for ideas only: Kung and Robinson, "On Optimistic Methods for Concurrency Control"; Adya, "Weak Consistency"; Kingsbury and Alvaro, "Elle".

Goal: Make SERIALIZABLE true. A transaction commits only if nothing it read was changed by a commit after its snapshot. Then commit order is a serial order, and a transaction that wrote nothing stands at its snapshot and never fails. False aborts are allowed. A missed conflict never is.

Files:
  - Change crates/engine/src/commit/serial.rs, crates/sql/src/txn/readset.rs, crates/testkit/src/history.rs
  - Add crates/engine/tests/model_serial.rs, crates/engine/tests/it_histories.rs, crates/sql/tests/prop_readset.rs, crates/testkit/tests/it_history.rs

Build:
1. readset.rs, ReadRecorder: per table, points and ranges of encode_key bytes under a BudgetLine::Query reservation. point() is called for keys found or not. range() takes KeyRange bounds, where a partial bound covers every key that starts with it. finish() sorts, joins ranges that touch, and drops points inside ranges.
2. Over txn.read_set_bytes, or on OverBudget: in the table with the most entries, join each entry with its neighbour into one range that covers both and the gap between them, so the count halves. Repeat until it fits; the last step is the whole table. Nothing is ever dropped.
3. serial.rs, RecentWrites, one per branch, behind its own mutex: a queue ordered by seq of what each commit wrote: per table the sorted keys, one range from lowest to highest key when there are over 1,000, or the whole table for a bulk commit (ctx.bulk). It holds a reservation up to txn.recent_writes_bytes. Over that, drop the oldest entries and set floor to the highest seq dropped.
4. Engine::serial_snapshot(branch): under the commit mutex count this reader and, when recording was off, switch it on and set floor to the last assigned seq. Leave the mutex, wait until floor is visible, then take the snapshot and register its seq. This order matters: a commit that passed the stages before recording began, and is not visible yet, would otherwise be missed. Dropping the SerialGuard removes the seq. Entries at or below the oldest registered seq are freed. Recording ends one second after the last guard; with none alive a commit pays one atomic load.
5. SerialStage::check, after conflict.rs and under the commit mutex. First, if req.reads is Some: reads without snapshot is InvalidArgument; floor above the snapshot's seq is a conflict; then test every entry with seq above max(snapshot, checked_to) by bisection in the read set. A hit is Conflict { why: "read changed" }. Second, while recording is on, store the keys of this commit, whatever its isolation level, ctx.extra included, under the seq it will get (last + 1). A commit can be turned back after this and run again, so an entry with an equal seq replaces the old one. What is left over costs at most a false abort.
6. SerialGuard::precheck does the same test without the commit mutex, in steps of 1,000 entries, and sets checked_to, so little is left to do inside the mutex.
7. fast_forward reaches the target as an ordinary or a bulk commit, so it is stored like any other. Prove that with a test. The queue of a branch without readers is freed.
8. After a restart no transaction is alive, so nothing needs to be stored on disk.
9. history.rs, complete and independent of the engine: TxnRecord { id, session, began, ended, outcome: Committed(u64) | Aborted | Unknown, ops }, Op { Read { key, value }, ReadRange { low, high, seen }, Write { key, value } }, every written value unique. check(history, level) builds edges: ww in order of commit seq, wr from the value read, rw from what a read or a range did not see yet, plus session order, and real time (one was acknowledged before the other began). Serializable: no cycle. RepeatableRead: every cycle has two rw edges in a row. ReadCommitted: no cycle of ww and wr alone. At all levels: no read of an aborted or of a later overwritten value of one transaction. A violation prints the shortest cycle with its operations. An Unknown commit whose value was read counts as committed.

Tests to write:
- it_history.rs: a hand-made history for each of G0, G1a, G1b, G1c, OTV, PMP, P4, G-single, G2-item and G2 is refused at exactly the levels that forbid it. Correct histories pass. 500 transactions are checked in under a second.
- prop_readset.rs (property): after any number of widenings every key and range recorded is still covered; the reservation never passes the limit; empty ranges, keys of MAX_KEY_BYTES.
- model_serial.rs (model, Sim): random commits and read sets, tiny limits included, against a model that keeps all writes. The stage may refuse more than the model, never less. Commits of 4 MB and more through bulk, and fast_forward, are part of it.
- it_histories.rs (Sim, 1 to 8 tasks, 200 seeds): random reads, ranges and writes through the engine's own calls; the checker accepts all. Some start while recording goes from off to on. With the switch off, reads is NotSupported.
- it_histories.rs: with ranges left out of the read set on purpose, the checker finds a phantom within the default seeds.

Check: `cargo xtask check testkit engine sql`

Hot path: `cargo xtask bench engine_commit` (1 and 16 writers) before and after, with the switch off, and on without a serializable reader.

Do not build: BEGIN ISOLATION LEVEL and the calls that record reads (M12-S2), SQL-level histories and reads of the catalog (M12-S10).

Done when: the model never sees a missed conflict, the checker refuses all ten planted anomalies, and M12-S3.md holds the argument of the goal in full, with step 4's race.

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

## M12-S4 Row locks

- **Kind:** Build
- **Category:** Transactions
- **Stage:** 2
- **Runs after:** M12-S1

### Files

- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Change: `crates/sql/src/exec/lockrows.rs`
- Change: `crates/sql/src/txn/locks.rs`
- Change: `crates/sql/src/txn/deadlock.rs`
- Add: `crates/sql/tests/model_locks.rs`
- Add: `crates/sql/tests/it_locks.rs`
- Add: `crates/sql/tests/it_lock_queue.rs`

### How

1. Keep one table in memory that says who holds which row, in which strength, and who waits.
2. Serve waiters in order, so nobody is passed over for ever.
3. Hand out a ticket for a wait instead of blocking a thread, so a waiting session costs no worker.
4. Look for a circle of waiters whenever a wait begins, and end the one that closed it.
5. Add the step that locks the rows a `SELECT ... FOR UPDATE` returns.

### Why

Job queues, seat bookings and counters rely on `FOR UPDATE` and `SKIP LOCKED`. Without locks they would do work twice or fail again and again.

### Impact

Transactions can wait for each other in a fair order, without threads and without endless waits. It unblocks M12-S10. Red tier: a lock granted twice breaks isolation.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S4 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A3, A4, B2, B9 and B10; crates/sql/src/txn/, exec/lockrows.rs, bind/select.rs, plan/, exec/limit.rs; crates/base/src/sync.rs; crates/env/src/lib.rs; PostgreSQL 18's documentation on explicit locking, section on row-level locks.

Goal: Build the in-memory lock table with fair waiting and deadlock detection, and the operator behind SELECT ... FOR UPDATE. Locks are never written to disk.

Files:
  - Change crates/sql/src/bind/select.rs, crates/sql/src/plan/lower.rs, crates/sql/src/exec/lockrows.rs, crates/sql/src/txn/locks.rs, crates/sql/src/txn/deadlock.rs
  - Add crates/sql/tests/model_locks.rs, crates/sql/tests/it_locks.rs, crates/sql/tests/it_lock_queue.rs

Build:
1. Row modes and what each conflicts with: KeyShare: Update. Share: NoKeyUpdate, Update. NoKeyUpdate: Share, NoKeyUpdate, Update. Update: all four. Tables and branches: IntentShare: Whole. Intent: AllShare, Whole. AllShare: Intent, Whole. Whole: all four. KeyShare and Share on a row first take IntentShare on its table and branch, the other two Intent; remember that per owner.
2. LockTable: 16 shards by hash of the target, each a mutex and a map from the full target (never only its hash) to LockHead { granted: [(owner, mode)], queue }. Each owner has a list of what it got, in order, with the mode it held before.
3. acquire: held in the same or a stronger mode is Granted. A new request is granted when it conflicts with no holder and with nobody in the queue. An owner that already holds the target only looks at the other holders, and waits at the front of the queue, before owners that hold nothing. OnBusy::Skip gives Skipped. NoWait gives 55P03 'could not obtain lock on row in relation "<table>"'. Wait puts the owner in the queue and returns a LockTicket; one ticket per owner at a time. Skip and NoWait hold for rows, and NoWait also for Target::Branch, where the refusal is 55006; table locks always wait, as in PostgreSQL.
4. release_all(owner) and release_to(owner, mark), used by ROLLBACK TO, restore the earlier mode or remove the lock, then grant from the front of each queue while requests fit. The lock belongs to the waiter from that moment. Run on_ready callbacks after every shard mutex is released.
5. LockTicket: poll() -> Waiting, Granted or the error; on_ready(callback) runs it at once when already granted; block(env, until, cancel) uses env.tasks.wait_until and never holds a mutex. Past until it is 55P03 "canceling statement due to lock timeout"; a cancel gives the handle's reason. Dropping a waiting ticket leaves the queue and lets the next ones move up.
6. deadlock.rs: when a wait begins, take all shard mutexes in order and search from the new waiter: an owner waits for every conflicting holder of its target and every conflicting request ahead of it. All new edges touch the new waiter, so one search from there finds every new circle. If it returns to itself, take it out of the queue and return 40P01 "deadlock detected". No timer, so tests are exact.
7. Budget: heads, keys and list entries count on one BudgetLine::Query reservation up to txn.lock_bytes. Past txn.max_row_locks rows of one table, or when the reservation is full, ask for the whole table instead, AllShare for KeyShare and Share, Whole for the rest, and then drop the owner's row locks there. When even that does not fit, or with Skip and NoWait, it is 53200 with a hint naming the setting. A lock is never silently left out.
8. try_insert(owner, target): the same as Update on a new key, except that past the limit it takes nothing. A new row cannot be locked by others, and the commit check still finds two equal keys.
9. bind/select.rs: FOR UPDATE, NO KEY UPDATE, SHARE, KEY SHARE, with OF, NOWAIT and SKIP LOCKED. With DISTINCT, GROUP BY, HAVING, aggregates, windows or set operations it is 0A000 "FOR UPDATE is not allowed with ...", as in PostgreSQL. An unknown name in OF is 42P01. Through a view it locks the base rows. The strongest clause wins per table.
10. lockrows.rs sits below LIMIT and above the filter and sort. It pulls the primary keys of the tables to lock. LIMIT gives it the number of rows wanted (limit plus offset), and it stops there, so LIMIT 1 locks one row. For each row: acquire. Wait: put the ticket into cx.txn.wait and return Conflict { why: "lock wait" }. Granted: when Engine::changed_since(key, snapshot seq) is true return Conflict { why: "row changed" } and keep the lock; the statement runs again. With SKIP LOCKED, once TxnCx says the reruns are used up, give this lock back and skip the row. At levels above READ COMMITTED a changed row is 40001 at once.

Tests to write:
- model_locks.rs (model, Sim): up to 12 owners, 6 targets, all modes, upgrades, marks and dropped tickets, against a plain model with one list. Never two conflicting holders; every waiter is granted, cancelled or a victim in the end; then the table is empty and the reservation 0.
- it_locks.rs: both conflict tables, all pairs; two Share holders that both upgrade: exactly one gets 40P01; a circle of three; a stream of Share requests does not starve one Update; lock timeout and cancel while waiting; an owner past max_row_locks waits for a foreign row lock before it gets the table.
- it_lock_queue.rs: 8 tasks take jobs from an engine table with Skip, mark them done, commit and release; some give up half way. Every job is done exactly once.
- unit: each refusal of 9; LIMIT 1 on 1,000 rows leaves one row lock.

Check: `cargo xtask check sql`

Do not build: LOCK TABLE (0A000), advisory locks (M13), locks of UPDATE, DELETE and DDL, the rerun loop (M12-S10).

Done when: the model agrees on all seeds, no test needs a real thread per waiter, and no wait can last for ever without being a circle that is found.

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

## M12-S5 Protocol messages

- **Kind:** Build
- **Category:** Wire protocol
- **Stage:** 2
- **Runs after:** M12-S1

### Files

- Change: `crates/server/src/proto/front.rs`
- Change: `crates/server/src/proto/back.rs`
- Change: `crates/server/src/proto/copy.rs`
- Change: `crates/server/src/proto/machine.rs`
- Add: `crates/server/tests/prop_proto.rs`
- Add: `crates/server/tests/it_machine.rs`
- Add: `crates/server/tests/prop_copy.rs`
- Add: `fuzz/corpus/proto_startup/`
- Add: `fuzz/corpus/proto_front/`
- Add: `fuzz/corpus/proto_machine/`
- Add: `fuzz/corpus/copy_rows/`

### How

1. Read and write each message of PostgreSQL's protocol as plain bytes, without any network code.
2. Check every length before believing it.
3. Keep the order rules in one small state machine that can be tested on its own.
4. Read and write the row formats of `COPY`: text, CSV and binary.
5. Fuzz all of it. This is the first code a stranger's bytes reach.

### Why

Drivers depend on the exact bytes and the exact order. The same code is also the door an attacker knocks on first.

### Impact

The server can speak protocol 3.0 and 3.2. It unblocks M12-S8. Amber tier: no data is at risk, but these parsers run before sign-in, so skim the length checks and the machine's table.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S5 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A2, A4 and B11; crates/server/src/proto/, service.rs and fuzz.rs (from M12-S1); crates/base/src/error.rs (SqlError); PostgreSQL 18's documentation: chapter "Frontend/Backend Protocol" (message flow, message formats) and the page on COPY. Work from the documentation, never from PostgreSQL's source.

Goal: Read and write every message, and enforce their order, as pure code on byte slices: no sockets, no SQL, no clock.

Files:
  - Change crates/server/src/proto/front.rs, crates/server/src/proto/back.rs, crates/server/src/proto/copy.rs, crates/server/src/proto/machine.rs
  - Add crates/server/tests/prop_proto.rs, crates/server/tests/it_machine.rs, crates/server/tests/prop_copy.rs
  - Add fuzz/corpus/proto_startup/, fuzz/corpus/proto_front/, fuzz/corpus/proto_machine/, fuzz/corpus/copy_rows/

Build:
1. front.rs, startup phase: at most 10,000 bytes. Codes 80877103 (TLS), 80877104 (GSS, always answered N), 80877102 (cancel: process id i32, key of 4 to 256 bytes), major 3 (parameters as pairs of strings, "user" required), any other major 0A000. A minor above 2, or parameters that start with _pq_., is answered with NegotiateProtocolVersion: 196610 (3.2; libpq expects major and minor in one number) and the list of names not known; then go on.
2. front.rs, messages: Q, P, B, D, E, C, H, S, X, F, p, d, c, f. Limits: 10,000 bytes for D, E, C, H, S, X, c and f; 65,535 for p; server.max_message_bytes for the rest. Every count is checked against the bytes left (a count of 65,535 parameters needs at least 4 bytes each) before anything is allocated. Parameters of Bind stay ranges into the frame. Strings end in one zero byte and must be UTF-8, or 22021. An unknown tag, a length under 4, bytes left over or a cut field is 08P01.
3. A message over its limit: machine says Discard(n), so its bytes are thrown away as they come and never stored. The client gets 54000 and the connection lives. Over 1 GB it is closed.
4. back.rs writes into OutBuf: R (0, 10, 11, 12), S, K, Z, T, D, C, I, E, N, 1, 2, 3, n, s, t, G, H, d, c, v. begin(tag) and end() patch the length, and end() is an error over i32. DataRow takes a closure per field, writes -1 for null, and writes values straight into the buffer. ErrorResponse: S, V, C, M, then D, H, P and SqlError's schema, table, column and constraint names as s, t, c, n, each only when present; P counts characters from 1. A zero byte inside a text is cut out. The key in K has 32 bytes from minor 2 on, else 4.
5. machine.rs, no I/O: state and Machine::accept(front) -> Action. States: Startup, SignIn, Ready, Extended, SkipToSync, CopyIn, CopyOut, Closed. Rules: TLS and GSS may each be asked for once, before the startup packet; only p is allowed in SignIn; an error after P, B, D, E, C or H throws everything away until S, and only S gives ReadyForQuery; an error in Q ends that Q; in CopyIn only d, c, f, H and S are allowed (H and S are ignored there), anything else ends the copy with 08P01; f gives 57014; X closes in any state; F is 0A000. Machine::failed() and Machine::done() report how an action went. A table in the module comment lists state, message, action and next state, and the code follows it line by line.
6. copy.rs, reading: RowReader::new(options).push(bytes) and next() -> Result<Option<Row>>, a Row being fields of Option<&[u8]>. It works for any cut of the input, holds at most one row plus one chunk, and refuses a row over server.max_message_bytes with 54000.
   - text: tab, \N, the escapes \b \f \n \r \t \v \\, \123 and \x41, end mark \. on its own line.
   - csv: DELIMITER, NULL, QUOTE, ESCAPE, HEADER (true, false, match), FORCE_QUOTE, FORCE_NOT_NULL, FORCE_NULL. A quoted value equal to the null text is not null. Line ends inside quotes belong to the value. \. is ordinary data, as in PostgreSQL 18.
   - binary: the 11-byte signature, flags (bit 16 set is 0A000, other critical bits 22P04), header extension skipped by its length, field count per row, -1 as trailer.
   LF, CRLF or CR, but one kind per input. Too few or too many fields, an open quote at the end, or a missing trailer is 22P04 with the line number, never the content.
7. copy.rs, writing: the same three formats. Option errors (delimiter of more than one byte, equal to a quote, or a line end) are 22023 or 0A000, as in PostgreSQL.

Tests to write:
- prop_proto.rs (property): random messages written by a small encoder in the test, cut at every position: the same messages come out, and a cut one is never accepted. Any changed length gives an error or Discard. Heap growth while parsing stays under the input size plus 4 KB (testkit::alloc).
- prop_proto.rs, by hand from the documentation: the bytes of a startup packet, a Parse, a Bind with mixed formats, an ErrorResponse with all its fields and one with only the required ones, and a RowDescription.
- it_machine.rs: every line of the table; an error in the middle of a pipeline of 10 statements gives one error and one ReadyForQuery per Sync; Sync during COPY; minor 9999 with an unknown _pq_. name is negotiated to 3.2.
- prop_copy.rs (property): any table of fields, with nulls, quotes, delimiters, backslashes, empty text and line ends, survives writing and reading in each format, whatever the cuts.
- The five fuzz targets keep their first inputs in the corpus folders, scram_message excepted.

Check: `cargo xtask check server --fuzz proto_startup,proto_front,proto_machine,copy_rows`

Do not build: sockets, TLS (M12-S6, M12-S7), conversion between fields and SQL types, or anything that runs a statement (M12-S8).

Done when: 20,000 inputs per target give no panic, nothing is allocated from a length that was not checked, and each row of the machine's table has a test.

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

## M12-S6 TLS, SCRAM, roles and grants

- **Kind:** Build
- **Category:** Security
- **Stage:** 2
- **Runs after:** M12-S1

### Files

- Change: `crates/server/src/tls.rs`
- Change: `crates/server/src/scram.rs`
- Change: `crates/sql/src/role/store.rs`
- Change: `crates/sql/src/role/grant.rs`
- Change: `crates/sql/src/role/check.rs`
- Add: `crates/server/tests/it_tls.rs`
- Add: `crates/server/tests/it_scram.rs`
- Add: `crates/sql/tests/it_roles.rs`
- Add: `crates/sql/tests/prop_grants.rs`
- Add: `crates/sql/tests/golden_roles.rs`
- Add: `crates/sql/golden/v1/roles.rows`
- Add: `fuzz/corpus/scram_message/`

### How

1. Encrypt connections with `rustls`, working on byte buffers so no extra crate is needed.
2. Check passwords with SCRAM: the server stores a value it can check, never the password.
3. Treat an unknown user exactly like a wrong password.
4. Keep roles and passwords on `main` only, so removing a user there removes the user everywhere.
5. Refuse everything that no grant allows.

### Why

A database that listens on a network is attacked within hours. Who may enter and who may read what has to be right before the first real byte is stored.

### Impact

Users, passwords, roles and grants exist and can be checked. It unblocks M12-S10 and M12-S8. Red tier: sign-in and access. Read it line by line, and have an outside expert look before a public release.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S6 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A2, B8, B9, B11, B21, B23 and C5; DATABASE_SPEC.md 4 and 8; crates/server/src/tls.rs, scram.rs; crates/sql/src/role/, parse/ast.rs, session/auth.rs, txn/view.rs and catalog/info.rs. RFC 5802 (grammar and errors; its example uses SHA-1 and cannot run here), RFC 7677 (SHA-256 example), RFC 5929 (tls-server-end-point); PostgreSQL 18's documentation on roles, GRANT and SASL.

Goal: Build encrypted connections, password sign-in, roles and privilege checks. Everything not granted is refused.

Files:
  - Change crates/server/src/tls.rs, crates/server/src/scram.rs, crates/sql/src/role/store.rs, crates/sql/src/role/grant.rs, crates/sql/src/role/check.rs
  - Add crates/server/tests/it_tls.rs, crates/server/tests/it_scram.rs, crates/sql/tests/it_roles.rs, crates/sql/tests/prop_grants.rs, crates/sql/tests/golden_roles.rs, crates/sql/golden/v1/roles.rows
  - Add fuzz/corpus/scram_message/

Build:
1. tls.rs: TlsConfig::from_pem(cert, key) takes bytes and parses them with rustls::pki_types' PEM reader. TLS 1.2 and 1.3, provider aws_lc_rs, no client certificates, ALPN "postgresql". TlsLink drives rustls::ServerConnection on buffers. Plain input is bounded to 64 KB before the caller must take it. A TLS error ends the connection after its alert.
2. Channel binding data: the hash of the first certificate, with the hash of its signature algorithm (SHA-256 in place of MD5 and SHA-1), found with a small bounds-checked DER walk. For algorithms without one (Ed25519, RSA-PSS) SCRAM-SHA-256-PLUS is not offered.
3. scram.rs, SCRAM server as a state machine: first(bytes), final(bytes). Hash, HMAC, PBKDF2 and comparison come from aws-lc-rs; base64 is a small strict function here. The user name in the message is ignored, as in PostgreSQL; the startup packet's counts. Server nonce: 18 bytes from env.rng. PLUS is offered only over TLS. Flag y while PLUS was offered is refused as a downgrade (28000). The c= value must equal header plus binding data, the nonce must match whole, reserved m= is refused. Messages over 4 KB are refused.
4. Same path for all: an unknown user, a role without password and an expired one get a salt of HMAC(secret, user name) and server.scram_iterations, run every step with a dummy key, and end in the same 28P01 'password authentication failed for user "<name>"'. The secret is 32 random bytes in table 63, so salts stay stable. Compare in constant time. "Not permitted to log in" (28000) is said only after the right password.
5. Stored form: SCRAM-SHA-256$<iterations>:<salt>$<StoredKey>:<ServerKey>, as PostgreSQL writes it; a string of that form in PASSWORD is stored as given. scram.rs implements PasswordHash for plain ones. A plain password that is empty or not ASCII is refused with a hint to use psql's \password, because clients normalise such text and we do not. md5 is refused. Copies of a plain password in server code live in Zeroizing buffers. No error, Debug text or log line shows one.
6. store.rs: RoleStore over tables 60, 61 and 63, always read from and written to MAIN, whatever branch the session uses, and cached by the seq of its last change. Changing a role from another branch is 0A000 with a hint. Role ids start at 16,384 and are never used again; the next one is in table 63. The first open creates superuser postgres with id 10, the owner M10 gave the built-in schemas, and without a password, so nobody can sign in as it yet.
7. grant.rs: CREATE, ALTER, DROP ROLE and USER (SUPERUSER, BYPASSRLS, LOGIN, CREATEROLE, CREATEDB, INHERIT, CONNECTION LIMIT, VALID UNTIL, PASSWORD, RENAME), GRANT and REVOKE of roles (ADMIN, INHERIT, SET options) and of privileges: tables (SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES), sequences (USAGE, SELECT, UPDATE), schemas (USAGE, CREATE), the database (CONNECT, CREATE), PUBLIC, ALL, ALL TABLES IN SCHEMA, WITH GRANT OPTION, CASCADE. Privileges are stored per branch in table 62. Only a superuser makes superusers or grants BYPASSRLS; CREATEROLE changes only roles it has ADMIN on. A circle of members is 0LP01, a duplicate 42710, unknown 42704, DROP ROLE with things it owns or was granted on main 2BP01. The last superuser with a password stays. Column grants, ALTER DEFAULT PRIVILEGES and other forms are 0A000.
8. check.rs, needs_of(plan), on the bound plan before any rewriting: SELECT for each Scan (Caller: checked as the caller; Owner: as the owner of the view it stands in; Target: none, the statement reads no column of its target), INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, USAGE and UPDATE on sequences, CREATE on the schema, ownership for ALTER, DROP, CREATE INDEX and ANALYZE. Match every Plan and DdlPlan variant by name, without a catch-all arm, so a new statement does not compile until someone decides.
   check(view, who, needs): superusers pass. Otherwise each Need passes through ownership, a grant to the role, to a role it inherits from, or to PUBLIC. Missing is 42501 "permission denied for table <name>", or "must be owner of table <name>". PUBLIC has USAGE on schema public and CONNECT, nothing else.

Tests to write:
- it_scram.rs: the RFC 7677 exchange (user, pencil, nonce rOprNGfwEbeRWgbNEkqO) gives v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4=; wrong proof, changed nonce, changed c=, downgrade, an old proof again; an unknown user gets messages of the same shape and count, and the same salt after a reopen.
- it_tls.rs: a rustls client in the test, both versions, equal binding data on both sides for an ECDSA and an RSA certificate, a cut handshake, garbage first bytes.
- it_roles.rs: every statement and refusal of 7; a role dropped on main is gone on a branch; no error, Debug text or trace event holds a password.
- prop_grants.rs (property): random roles, memberships, grants and revokes against a simple model: check agrees on each question.
- golden_roles.rs (golden): roles.rows holds rows of tables 60 to 63 as text.

Check: `cargo xtask check sql server --fuzz scram_message`

Do not build: row security (M15), the calls of check and SET ROLE (M12-S10), sockets (M12-S7), other sign-in methods.

Done when: the RFC example matches, the model agrees, and nothing a client can see tells an unknown user from a wrong password.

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

## M12-S7 Connections, workers and limits

- **Kind:** Build
- **Category:** Server code
- **Stage:** 2
- **Runs after:** M12-S1

### Files

- Change: `crates/server/src/listen.rs`
- Change: `crates/server/src/conn.rs`
- Change: `crates/server/src/workers.rs`
- Change: `crates/server/src/cancel.rs`
- Change: `crates/server/src/limits.rs`
- Add: `crates/server/tests/it_connections.rs`
- Add: `crates/server/tests/it_workers.rs`
- Add: `crates/server/tests/mem_connections.rs`

### How

1. One thread moves bytes for all connections. A few worker threads do the work.
2. A connection borrows a worker only while there is something to compute, never while it waits for a client or a lock.
3. Give every connection a place and a memory reservation before it may do anything, and refuse the rest politely.
4. End what takes too long, and contain a crash in one session to that session.
5. Test it with a small echo service, so it needs neither SQL nor the real protocol.

### Why

PostgreSQL gives each connection its own process. In 64 MB that is impossible, so slow clients and idle ones must cost almost nothing.

### Impact

Many connections share few threads, and no client can block the others. It unblocks M12-S8. Amber tier: no data is at risk, but read the panic and shutdown paths.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S7 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A3, A4, B2 and B11; DATABASE_SPEC.md 4 and 6.1; crates/server/src/ (all, above all service.rs and frame_len in proto/front.rs); crates/base/src/settings/server.rs; crates/env/src/lib.rs; crates/testkit/src/alloc.rs.

Goal: Move the bytes of all connections on one tokio thread, and run their work on a fixed set of workers through the Service trait. A slow, idle, broken or hostile client costs little and blocks nobody.

Files:
  - Change crates/server/src/listen.rs, crates/server/src/conn.rs, crates/server/src/workers.rs, crates/server/src/cancel.rs, crates/server/src/limits.rs
  - Add crates/server/tests/it_connections.rs, crates/server/tests/it_workers.rs, crates/server/tests/mem_connections.rs

Build:
1. listen.rs: serve(env, options, tls, factory) runs a current-thread tokio runtime on the calling thread. Resolve server.listen. If any address is not a loopback one and there is no TLS, refuse to start unless server.allow_insecure is true; name the setting. With TLS, a client from another machine that does not ask for TLS gets 28000 "this server accepts only encrypted connections from other machines", unless allow_insecure. TCP_NODELAY on every socket, keepalive on the listener. When accept fails for lack of file handles, wait 100 ms, log once in 10 seconds.
2. limits.rs, slots: at most server.max_connections, each with a 16 KB reservation from BudgetLine::Connections. Without one the client is still read up to its startup packet, so that it shows the message, and gets 53300 "sorry, too many clients already". At most 32 connections wait in that state, 2 seconds each; beyond that close at once. The last server.reserved_connections slots are only for superusers; the service asks limits after sign-in.
3. limits.rs, sign-in: sign_in_timeout_millis from accept to the end of sign-in, then close. After 5 failures from one address within a minute each further answer waits 1 second, on a timer, not on a worker. Remember at most 1,024 addresses.
4. conn.rs, one task per connection. Idle: await readable() with no buffer held; then borrow a 16 KB buffer from a shared pool, read, pass bytes through TlsLink when present, and add them to the input. Start a turn when frame_len says that a whole message is there, or that one is over its limit. Input over 64 KB takes a further reservation and grows with what has arrived, never to the length a header claims.
5. After a turn: Read waits for the next message. Discard(n) throws n bytes away as they come. Drain writes the output until less than 16 KB is left, then starts the next turn; the service stops filling at 64 KB. Wait { ticket, until } parks the connection: ticket.on_ready wakes it through a tokio channel, or the time runs out, or the client goes away. StartTls: bytes that arrived behind the TLS request in plain text are an attack; close with 08P01. Close flushes for at most 2 seconds.
6. First byte 0x16 instead of a startup packet is direct TLS; accept it only with ALPN "postgresql".
7. While a turn runs, keep watching the socket. End of stream cancels the statement through its CancelHandle. Other bytes wait in the kernel.
8. workers.rs: server.workers tasks started with env.tasks.spawn (0, the default, means the number of cores, at least 4 and at most 8; contracts B11). A turn moves the Box<dyn Service> to a worker and back. Two queues: turns of a service whose urgent() is true (sign-in, sessions that hold locks) go first, and with two workers or more one takes nothing else, so long queries cannot keep a transaction from ending. No worker ever waits for a client or a row lock.
9. A panic in a turn is caught with catch_unwind. The service is dropped, which rolls back and frees its locks; the client gets FATAL XX000 "internal error"; only the log gets the panic text. A poisoned mutex that is shared is never cleared; the calls that meet it return an error.
10. cancel.rs: each connection gets a process id (an i32 above 0, not in use) and a key of 32 random bytes, of which protocol 3.0 clients get 4. A cancel request with a matching pair, compared in constant time, sets CancelReason::User. It never gets an answer. After 10 wrong ones in a minute one address is ignored.
11. Timers from Turn.timers: idle session (57P05), idle in transaction (25P03), both FATAL. statement_timeout is a deadline inside CancelHandle and needs no timer here.
12. Shutdown on SIGTERM, SIGINT or ServerHandle::stop(): stop accepting; idle connections get 57P01 and close; running turns have shutdown_grace_millis, then are cancelled; then return. A second signal ends the process at once.
13. Metrics: server_connections_count, server_turn_micros, server_queue_micros, server_refused_total, server_panics_total.

Tests to write:
- All use an echo Service that can also sleep on a timer, fill output, panic and wait on a ticket.
- it_connections.rs: refusal of 0.0.0.0 without TLS; slot limit and its message; reserved slots; a client that sends one byte per 10 ms; one that never reads while 1 GB of output waits (memory stays flat, others go on); a header that claims 1 GB; half a startup packet; plain bytes behind the TLS request; idle timeouts; 1,000 connects and disconnects leave no slot, buffer or task behind.
- it_workers.rs: with 2 workers, 50 connections waiting on tickets do not stop the one that grants them; a panic ends one connection only, and the next connection works; cancel hits only the right one; shutdown in each state.
- mem_connections.rs (memory): 1,000 idle connections without TLS, each after one turn, add less than 8 MB of heap, and all of it comes back.

Check: `cargo xtask check server`

Do not build: message meaning (M12-S5), sign-in itself (M12-S6), SQL (M12-S8), unix sockets, connection pooling.

Done when: no test finds a way for one client to hold a worker while it waits, and every reservation is back to 0 at the end of each test.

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

## M12-S10 Locks, privileges and portals in the session

- **Kind:** Build
- **Category:** Transactions
- **Stage:** 3
- **Runs after:** M12-S2, M12-S3, M12-S4, M12-S6

### Files

- Change: `crates/sql/src/txn/statement.rs`
- Change: `crates/sql/src/txn/isolation.rs`
- Change: `crates/sql/src/txn/writeset.rs`
- Change: `crates/sql/src/exec/dml.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/bind/dml.rs`
- Change: `crates/sql/src/index/build.rs`
- Change: `crates/sql/src/constraint/unique.rs`
- Change: `crates/sql/src/constraint/foreign.rs`
- Change: `crates/sql/src/constraint/gate.rs`
- Change: `crates/sql/src/constraint/alter.rs`
- Change: `crates/sql/src/constraint/sequence.rs`
- Change: `crates/sql/src/session/mod.rs`
- Change: `crates/sql/src/session/settings.rs`
- Change: `crates/sql/src/session/portal.rs`
- Change: `crates/sql/src/database.rs`
- Add: `crates/sql/tests/it_isolation.rs`
- Add: `crates/sql/tests/it_job_queue.rs`
- Add: `crates/sql/tests/it_ddl_locks.rs`
- Add: `crates/sql/tests/it_privileges.rs`
- Add: `crates/sql/tests/it_portals.rs`
- Add: `crates/sql/tests/it_sql_histories.rs`

### How

1. Let `UPDATE` and `DELETE` lock the rows they change, so a second writer waits instead of failing at commit.
2. Let a schema change wait for transactions that are writing to the table, and the other way round.
3. Check the privileges of a statement every time it runs.
4. Turn a running query into a portal: something that hands out a batch at a time and can be put aside.
5. Run the full list of anomalies and random histories through SQL.

### Why

Four parts were built apart. Only together do they behave as people expect from PostgreSQL, where ordinary transactions wait and do not fail.

### Impact

A session behaves like a PostgreSQL session at every level, without a server around it. It unblocks M12-S8. Red tier: isolation and access.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S10 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md B5, B8 to B11 and C6; docs/catalog.md; docs/decisions/ of M12-S2, S3, S4 and S6; crates/sql/src/ (txn/, role/, session/, index/, constraint/, exec/); crates/testkit/src/history.rs; PostgreSQL 18's chapter on concurrency control.

Goal: Join write sets, locks, the serial check and roles inside Session, so that it behaves as PostgreSQL's does. The commit check stays the last word on every conflict; locks only make losers wait early instead of failing late (B10).

Files:
  - Change crates/sql/src/txn/statement.rs, crates/sql/src/txn/isolation.rs, crates/sql/src/txn/writeset.rs, crates/sql/src/exec/dml.rs, crates/sql/src/bind/select.rs, crates/sql/src/bind/dml.rs, crates/sql/src/index/build.rs
  - Change crates/sql/src/constraint/unique.rs, crates/sql/src/constraint/foreign.rs, crates/sql/src/constraint/gate.rs, crates/sql/src/constraint/alter.rs, crates/sql/src/constraint/sequence.rs
  - Change crates/sql/src/session/mod.rs, crates/sql/src/session/settings.rs, crates/sql/src/session/portal.rs, crates/sql/src/database.rs
  - Add crates/sql/tests/it_isolation.rs, crates/sql/tests/it_job_queue.rs, crates/sql/tests/it_ddl_locks.rs, crates/sql/tests/it_privileges.rs, crates/sql/tests/it_portals.rs, crates/sql/tests/it_sql_histories.rs

Build:
1. Waiting. When a run ends with Conflict "lock wait", statement.rs goes back to its Mark, keeps its locks and returns Fetched::Wait with the ticket. After the grant the statement runs again: at READ COMMITTED on a new snapshot, above it on the old one. Waits are not counted as reruns. execute() and run() loop with ticket.block; only fetch hands the ticket out.
2. UPDATE takes NoKeyUpdate on each row, or Update when a column of the primary key or a unique index changes, plus the new keys through try_insert. DELETE takes Update. INSERT calls try_insert for its primary key (not a hidden one) and each unique index key; the target is the index's own table. After each grant ask Engine::changed_since(key, snapshot seq): if so, run again, or 40001 above READ COMMITTED. So of two inserts of one key the second waits, then gets 23505, or succeeds when the first rolled back.
3. Foreign keys: locks replace M11's gate and its RowExists conditions. A child takes KeyShare on each parent row (found through the unique index when the key refers to one), then looks it up again on a new snapshot with its own writes on top: missing is 23503, or 40001 above READ COMMITTED when its own snapshot still shows it. A parent's DELETE or key change holds Update, then looks for children the same way; an unseen one makes it run again, or is 40001.
4. Tables. A writing statement looks up its tables, takes Intent on the branch and on them, then its snapshot, and binds; if the catalog's stamp moved in between, start over; above READ COMMITTED a table changed after the snapshot is 40001. DDL takes Whole on the catalog (table 20), so two schema changes queue, and on every table whose row in 22 it writes, to the end of the transaction. Outside a block CREATE INDEX and ADD CONSTRAINT take it only for each of their commits that writes that row, so open writers finish instead of failing. Inside a block they build and check through the ReadView, into the write set, and are valid at once. CONCURRENTLY inside a block is 25001. Plain SELECT takes no lock.
5. nextval on a sequence made in this transaction writes table 53 through the write set, because a rollback frees its id for another sequence.
6. Locks end when the commit is visible, at rollback, or when the Session is dropped. ROLLBACK TO calls release_to.
7. Serializable: for each table and index used, also record the point of its row in 22, because the cache hides that read. Call precheck, then commit with reads. "read changed" is 40001 "could not serialize access due to read/write dependencies among transactions", hint "The transaction might succeed if retried."
8. Privileges: the binder sets ScanCheck (Owner inside a view, Target when no column of the target is named). Call check with needs_of at every execution, before the first row, so REVOKE reaches prepared statements. EXPLAIN needs what its statement needs. Add SET ROLE and RESET ROLE.
9. portal.rs: bind_portal keeps plan and arguments; the first fetch takes the snapshot; each fetch(max_rows) returns at most one Batch, then Done. Portals end with their transaction; sync() ends an implicit one. Build execute and run on portals.
10. Settings: SET LOCAL, and undo of SET at rollback; statement_timeout (57014), transaction_timeout (25P04), lock_timeout (55P03), both idle timeouts; transaction_isolation and transaction_read_only with their default_ forms; DEALLOCATE, DISCARD ALL.
11. commit.actor and commit.run fill CommitRequest.actor. commit.idempotency_key (a uuid) counts for one commit (BulkWriter::tag for large ones). When table 15 already holds it for this branch as it is set, or the commit finds it used for other writes: 40002 "a commit with this idempotency key has already taken effect". So nobody does the work twice after a lost answer. With their switch off: NotSupported.

Tests to write:
- it_isolation.rs: every Hermitage case at all three levels with PostgreSQL's outcome: who waits, who gets 40001, what each SELECT shows. Two sessions add 1 to a row 1,000 times each at READ COMMITTED: no error.
- it_job_queue.rs: SELECT ... FOR UPDATE SKIP LOCKED LIMIT 1, UPDATE, COMMIT; 8 workers, 2,000 jobs, some rollbacks: each done once, no error.
- it_ddl_locks.rs: CREATE INDEX, ADD CONSTRAINT and DROP TABLE beside open writers, in and outside blocks, and rolled back; the index equals a full scan; no writer fails because an index became valid.
- it_privileges.rs: each statement kind without and with the grant; views; REVOKE between two runs of a Prepared.
- it_portals.rs: 10 portals at once, 1 row at a time; cancel; timeouts; an idempotency key twice, also across a crash.
- it_sql_histories.rs: random SQL transactions at each level as Sim tasks through testkit::history, 200 seeds. M11's model_constraints.rs passes with locks instead of the gate.

Check: `cargo xtask check sql --sim txn,index,sequence`

Hot path: `cargo xtask bench sql_point`, before and after.

Do not build: the wire side (M12-S8), row security (M15), RETURNING, advisory locks, DECLARE CURSOR, current_user (M13).

Done when: it_isolation.rs matches PostgreSQL 18's documentation in all cases, and no statement runs unchecked.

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

## M12-S8 Prepared statements, COPY and branches on a connection

- **Kind:** Build
- **Category:** Wiring
- **Stage:** 4
- **Runs after:** M12-S5, M12-S6, M12-S7, M12-S10

### Files

- Change: `crates/server/src/pgservice.rs`
- Change: `crates/server/src/lib.rs`
- Change: `crates/sql/src/session/copy.rs`
- Change: `crates/sql/src/session/settings.rs`
- Change: `crates/sql/src/branchfn.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/cli/src/main.rs`
- Change: `crates/cli/src/serve.rs`
- Change: `crates/cli/src/logging.rs`
- Change: `.github/workflows/nightly.yml`
- Add: `crates/server/tests/it_session.rs`
- Add: `crates/server/tests/it_copy.rs`
- Add: `crates/server/tests/it_branches.rs`
- Add: `crates/cli/tests/it_serve.rs`
- Add: `compat/drivers/README.md`
- Add: `compat/drivers/run.sh`
- Add: `compat/drivers/psql/basic.sql`
- Add: `compat/drivers/psql/basic.out`
- Add: `compat/drivers/python/requirements.txt`
- Add: `compat/drivers/python/check.py`
- Add: `compat/drivers/node/package.json`
- Add: `compat/drivers/node/package-lock.json`
- Add: `compat/drivers/node/check.mjs`
- Add: `compat/drivers/java/fetch.sh`
- Add: `compat/drivers/java/Check.java`

### How

1. Write the service that joins protocol, sign-in and session for one connection.
2. Support named and unnamed prepared statements, binary values and results in portions.
3. Load and unload tables with `COPY`.
4. Choose a branch with `mydb@feature` or `SET branch`, and add the branch functions.
5. Build the `serve` command, then drive the server with four real clients.

### Why

People do not use a database through a Rust library. They use psql and the driver of their language, and these must work without a special case.

### Impact

`offshootdb serve` runs a database that psql, psycopg, node-postgres and JDBC can use. It unblocks M12-S9 and M13 to M16. Red tier: it is the path every sign-in and every answer takes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S8 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A6, B7, B9 to B12, B22 and C6; DATABASE_SPEC.md 8.2; crates/server/src/ (all); crates/sql/src/session/, branchfn.rs, types/text_io.rs, types/binary_io.rs; crates/base/src/branding.rs; crates/env/src/settings_file.rs; .github/workflows/nightly.yml; PostgreSQL 18's documentation: "Message Flow", COPY, and libpq's connection parameters.

Goal: Join protocol, sign-in and session into a server that psql, psycopg 3, node-postgres and JDBC use without special cases, and give it its command.

Files:
  - Change crates/server/src/pgservice.rs, crates/server/src/lib.rs, crates/sql/src/session/copy.rs, crates/sql/src/session/settings.rs, crates/sql/src/branchfn.rs, crates/sql/src/bind/select.rs
  - Change crates/cli/src/main.rs, crates/cli/src/serve.rs, crates/cli/src/logging.rs, .github/workflows/nightly.yml
  - Add crates/server/tests/it_session.rs, crates/server/tests/it_copy.rs, crates/server/tests/it_branches.rs, crates/cli/tests/it_serve.rs
  - Add compat/drivers/README.md, compat/drivers/run.sh, compat/drivers/psql/basic.sql, compat/drivers/psql/basic.out, compat/drivers/python/requirements.txt, compat/drivers/python/check.py, compat/drivers/node/package.json, compat/drivers/node/package-lock.json, compat/drivers/node/check.mjs, compat/drivers/java/fetch.sh, compat/drivers/java/Check.java

Build:
1. pgservice.rs implements Service. Start: TLS, startup packet, SASL, then in this order: LOGIN, connection limits, database name, CONNECT, branch. Then AuthenticationOk, ParameterStatus (server_version from server.reported_version, server_encoding, client_encoding, DateStyle, IntervalStyle, TimeZone, integer_datetimes, standard_conforming_strings, is_superuser, session_authorization, application_name, default_transaction_read_only, in_hot_standby, branch), BackendKeyData, ReadyForQuery. Startup parameters and "options" (-c name=value) are settings; a wrong one is FATAL 22023 or 42704. client_encoding other than UTF8 is 0A000. A changed reported setting sends ParameterStatus again. The product name appears in none of these.
2. Simple query: one CommandComplete, or EmptyQueryResponse, per statement, all values as text; the first error ends the message.
3. Extended query: Parse (oid 0 or 705 means unknown; more than one statement 42601), Bind, Describe, Execute, Close, Flush, Sync. Unnamed ones are replaced; a used name is 42P05 for statements and 42P03 for portals; unknown is 26000 and 34000. Format codes: none, one for all, or one each, else 08P01. A bad binary value is 22P03. Plans are made again when catalog, role or branch changed; if the result's columns differ, 0A000 "cached plan must not change result type". Statements and portals count on BudgetLine::Connections, 53200 when it is full.
4. Execute with a row limit ends in PortalSuspended and goes on at the next Execute. Fill OutBuf to 64 KB, then return Next::Drain; Fetched::Wait becomes Next::Wait. urgent() is true before sign-in ends and while the session holds locks.
5. When a writing Execute ends outside a block, hold its CommandComplete until the next message. If that is Sync, commit first, with reruns, and only then answer, so the client never sees "UPDATE 1" followed by a failed commit. Anything else releases it.
6. COPY t [(columns)] or COPY (query), FROM STDIN and TO STDOUT, through proto/copy.rs. CopyIn takes rows in batches of 1,024 and runs them through the INSERT path: defaults, checks, indexes, privileges. Errors name table, line and column, never the value. ON_ERROR ignore, WHERE, files and PROGRAM are 0A000. One COPY is one statement: all rows or none. The worker is free while the client is slow.
7. Branches. "db@branch" is split at the last @; without it the branch is main. The name before it must equal server.database, else 3D000, as is an unknown branch. SET branch works only outside a block (25001) and gives 3D000 for a missing one; the session then replans. branch_create(name, from), branch_drop(name) and branch_fast_forward(target, source) are allowed only as the single call of a SELECT outside a block, else 25001. Create and drop need CREATEDB, fast-forward a superuser. Drop and fast-forward take Whole on the branch without waiting, or 55006. A fast-forward then calls Database::wake_reclaim(target), so that tables dropped on the source are freed there too. branch_list() is also a table in FROM. With experimental.branches off all of it is NotSupported and names the switch. A session whose branch was dropped gets 3D000.
8. serve.rs: serve --data-dir, --config key=value (repeatable), --init-password-file, --print-settings. It needs experimental.server. A new folder needs the password file ("-" is standard input), used for role postgres and only while it has no password; without one, stop and explain. Never make up or print a password. Refuse a key file that others can read. SIGHUP reads the certificate again. Print one line when ready, with address and port (port 0 picks a free one). Exit codes: 0 after a clean stop, 1 on errors, 2 on wrong use. logging.rs: a small tracing Subscriber that writes time, level and message to standard error; no new crate.
9. compat/drivers: run.sh starts the server on a free port with TLS in a temporary folder, runs each client and exits non-zero on any failure. Versions and checksums are pinned, the newest of the day. Each client checks: sign-in with verify-full and channel binding, wrong password, all types both ways, null, a prepared statement run 10 times, rows in portions, a transaction with savepoint, a duplicate key with its SQLSTATE and its schema, table and constraint names, cancel, COPY where the driver has it, a branch. nightly.yml gets a job for it on Linux.

Tests to write:
- it_session.rs, with a small client in the test: pipelines, errors in each step, limits on names, 100,000 rows with a limit of 7, cancel, COMMIT lost to a conflict, a client that leaves inside a transaction (its locks are free at once), a panic.
- it_copy.rs: 1 million rows in and out in each format, equal after; an error in the last line leaves nothing; CopyFail; a disconnect in the middle.
- it_branches.rs: a table changed on a branch and unseen on main, by name, by SET, and in a pool that switches; every refusal.
- it_serve.rs: start, wrong flags, second server on one folder, SIGTERM during a query, kill -9 and restart.

Check: `cargo xtask check sql server cli --fuzz proto_machine,copy_rows && compat/drivers/run.sh`

Do not build: system tables (M13), so \d fails with a plain error; SQL cursors, LISTEN, replication.

Done when: all four clients pass unmodified, with TLS, and the server holds no lock, slot or snapshot after each of them has left.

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

## M12-S9 Connect with the real clients by hand

- **Kind:** Owner
- **Category:** Hands-on check
- **Stage:** 5
- **Runs after:** M12-S8

### Files

- Add: `docs/decisions/M12-S9.md`

### How

1. Start your own server and sign in with psql.
2. Try what must be refused: a wrong password, an open network address without encryption, a user without rights.
3. Watch two windows change the same row at each isolation level.
4. Kill the server in the middle of a transaction and look at what is left.
5. Paste the prompt with what you saw.

### Why

Automatic tests check what their author thought of. An hour with real tools shows whether it feels like a database you would trust.

### Impact

You have seen sign-in, waiting, conflicts, a crash and a branch with your own eyes. M13 to M16 can rely on the server. Green tier: it records results and changes no code.

### Owner checklist

- [ ] Build it: `cargo build --release -p cli`. Have psql ready: `brew install libpq`, then `export PATH="/opt/homebrew/opt/libpq/bin:$PWD/target/release:$PATH"` in every window you open from the repository root.
- [ ] Prepare a folder: `mkdir -p ~/try/data && printf '[experimental]\nserver = true\nserializable = true\nbranches = true\nsafe_retries = true\n' > ~/try/data/config.toml && printf 'first-pass-1' > ~/try/pw && chmod 600 ~/try/pw`.
- [ ] Start the server in window S: `offshootdb serve --data-dir ~/try/data --init-password-file ~/try/pw`. Good result: one line that says it is ready on 127.0.0.1 port 5432. If the port is taken, add `--config server.port=5433` and use that port below.
- [ ] Sign in, in window A: `psql "host=127.0.0.1 user=postgres dbname=postgres"`, password `first-pass-1`. Good result: the prompt `postgres=#`. Type `CREATE TABLE acc (id int PRIMARY KEY, n int);` then `INSERT INTO acc VALUES (1, 10), (2, 20);` then `SELECT * FROM acc;`. You see two rows. Now `\d acc`: it must fail with an ordinary error, because system tables come with M13, and the SELECT must still work after it.
- [ ] Wrong password: `PGPASSWORD=wrong psql "host=127.0.0.1 user=postgres dbname=postgres"`, then the same with `user=nobody`. Both must say `password authentication failed for user` with the name you typed, and take about the same time.
- [ ] A user without rights: in A, `CREATE ROLE reader LOGIN PASSWORD 'read-only-1';`. In a new window sign in as `reader` and type `SELECT * FROM acc;`. Good result: `permission denied for table acc`. In A, `GRANT SELECT ON acc TO reader;`. Now the SELECT works for the reader, and `DELETE FROM acc;` is refused.
- [ ] No encryption on the network: stop the server with Ctrl-C and start it with `--config server.listen=0.0.0.0`. It must refuse to start and name `server.allow_insecure`.
- [ ] With encryption: `cd ~/try && openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -keyout key.pem -out cert.pem && chmod 600 key.pem`. Start with `--config server.tls_cert=$HOME/try/cert.pem --config server.tls_key=$HOME/try/key.pem`. Connect: `psql "host=localhost user=postgres dbname=postgres sslmode=verify-full sslrootcert=$HOME/try/cert.pem channel_binding=require"`. psql must print a line that begins with `SSL connection`. Leave this server running.
- [ ] Two windows, read committed. Open A and B, both as postgres. A: `BEGIN; UPDATE acc SET n = n + 1 WHERE id = 1;`. B: `UPDATE acc SET n = n + 1 WHERE id = 1;`. B must hang. A: `COMMIT;`. B finishes at once. `SELECT n FROM acc WHERE id = 1;` shows 12, so neither change was lost.
- [ ] Two windows, repeatable read. A: `BEGIN ISOLATION LEVEL REPEATABLE READ; SELECT n FROM acc WHERE id = 2;` shows 20. B: `UPDATE acc SET n = 99 WHERE id = 2;`. A: the same SELECT again still shows 20. A: `UPDATE acc SET n = 0 WHERE id = 2;` must fail with `could not serialize access due to concurrent update`. A: `ROLLBACK;` and the SELECT shows 99.
- [ ] Two windows, serializable. In both: `BEGIN ISOLATION LEVEL SERIALIZABLE; SELECT sum(n) FROM acc;`. A: `INSERT INTO acc VALUES (3, 1); COMMIT;` works. B: `INSERT INTO acc VALUES (4, 1); COMMIT;` must fail with `could not serialize access due to read/write dependencies among transactions`. Do the same steps with `REPEATABLE READ` and ids 5 and 6: both succeed. That difference is what serializable is for.
- [ ] Deadlock: A: `BEGIN; UPDATE acc SET n = 1 WHERE id = 1;`. B: `BEGIN; UPDATE acc SET n = 1 WHERE id = 2;`. A: `UPDATE acc SET n = 2 WHERE id = 2;` hangs. B: `UPDATE acc SET n = 2 WHERE id = 1;` must say `deadlock detected` at once, and A goes on. `ROLLBACK;` in both.
- [ ] Load and cancel: `seq 1 5000 > ~/try/n.txt`. In A: `CREATE TABLE num (i int);`, then `\copy num from '~/try/n.txt'` (if psql does not find the file, write the full path). It must say `COPY 5000`. Then `SELECT count(*) FROM num a, num b, num c;` and press Ctrl-C after a few seconds: `canceling statement due to user request`, and the next statement works.
- [ ] A branch: `SELECT branch_create('trial', 'main');`, then in a new window the same connection string with `dbname=postgres@trial`. There: `DROP TABLE num; UPDATE acc SET n = -1;`. In A nothing has changed. Clean up from A, after closing the other window: `SELECT branch_drop('trial');`.
- [ ] Kill it in a transaction: A: `BEGIN; UPDATE acc SET n = 777;` and do not commit. B: `INSERT INTO acc VALUES (100, 100);`, which says `INSERT 0 1`. In another window `pkill -9 offshootdb`. Start the server again, reconnect and type `SELECT * FROM acc;`. No 777 anywhere, and row 100 is there.
- [ ] The drivers: run `compat/drivers/run.sh`. The last line must say that all four passed. Then open `compat/drivers/python/check.py`, change one expected value, and run it again. It must fail. Undo the change.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M12-S9 of docs/development-plan/M12-transactions-server.md.

Read first: docs/development-plan/00-contracts.md A10, B10, B11 and C4; docs/development-plan/M12-transactions-server.md, the owner checklist of M12-S9 and the milestone check; docs/decisions/README.md.

Goal: Record what the owner saw when using the server by hand. This slice is documents only. You record; you do not repair or judge.

Results from the owner (fill in before pasting):
- Date: ____
- GitHub login: ____
- Commit tested (git rev-parse --short HEAD): ____
- Machine and system: ____
- psql version: ____
- Signed in, created a table, read it back (yes or no): ____
- \d failed with a plain error and the session went on (yes or no): ____
- Wrong password and unknown user gave the same kind of message (yes or no): ____
- Reader was refused, then allowed after GRANT, DELETE still refused (yes or no): ____
- 0.0.0.0 without encryption refused to start (yes or no): ____
- Encrypted connection with verify-full and channel binding worked (yes or no): ____
- Read committed: B waited, final value: ____
- Repeatable read: message seen in A: ____
- Serializable: message seen in B, and both succeeded at repeatable read (yes or no): ____
- Deadlock: which window got the message: ____
- COPY count, and Ctrl-C message: ____
- Branch: main unchanged (yes or no): ____
- After kill -9: no 777, row 100 present (yes or no): ____
- Drivers: result line, and it failed after the planted change (yes or no): ____
- Should UPDATE and DELETE wait for each other as in PostgreSQL (the default), or fail fast: ____
- Anything odd, slow or unclear, or "none": ____
- Decision (accept M12, or send back with slice ids): ____

Files:
  - Add docs/decisions/M12-S9.md

Steps:
1. If any blank above is empty, stop and ask for it. Never fill one in, and never guess what the owner meant.
2. Write docs/decisions/M12-S9.md in the format of docs/decisions/README.md: a table with each check, the result expected by the checklist and the result given, in the owner's words. Then the decision, who decided and when.
3. Mark each result that differs from the checklist as "differs". For each, name the slice that owns the behaviour (M12-S2 to M12-S8 or M12-S10) and the exact step to repeat it. Do not explain it away and do not call it expected.
4. If a check of sign-in, isolation or the kill differs, write "M12 is not accepted" at the top, whatever the other lines say, and list what has to be repeated after the repair. M13 to M16 may still be planned but not merged.
5. If the owner wants writers to fail fast instead of waiting, note it as an open change for M12-S10. Change no code here.
6. Copy the remarks about anything odd as they are, one per line.

Check: none (documents only)

Do not build: code, tests, new settings, or changes to other documents.

Done when: every blank appears in the file with the owner's words, and each difference has a slice and steps to repeat it.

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

After every slice has merged, the owner does these by hand, from the repository root. M12-S9 already covered the clients.

- **All tests:** `cargo xtask check base engine sql testkit server cli --sim txn --fuzz proto_startup,proto_front,proto_machine,copy_rows,scram_message`. The last line is `CHECK PASSED`. Read the list of skipped tests above it.
- **More crashes:** `cargo xtask sim txn --seeds 20000`, left running while you do something else. No failure.
- **An hour of hostile bytes:** `cargo xtask fuzz proto_front --secs 1800`, then the same with `proto_startup`. No crash file is written.
- **Small memory:** `cargo xtask mem64 mem_connections` on Linux or through the Linux machine. It passes, and the printed peak is below 64 MB.
- **Off means off:** start the server with an empty data folder and no `config.toml`. It must refuse and name `experimental.server`. Then turn on only the server, sign in and type `BEGIN ISOLATION LEVEL SERIALIZABLE;`. It must refuse and name `experimental.serializable`, not run at a lower level.
- **Break isolation on purpose:** on a scratch branch, make `ReadRecorder::range` in `crates/sql/src/txn/readset.rs` do nothing, then run `cargo xtask check sql`. It must end with `CHECK FAILED`, with a cycle printed by the history checker. If it passes, the checker is too weak: stop. Throw the branch away.
- **Break sign-in on purpose:** on a scratch branch, make the unknown user path in `crates/server/src/scram.rs` return its error one message earlier, then run `cargo xtask check server`. It must fail. Throw the branch away.
- **No password in the log:** start the server with its output in a file, `offshootdb serve --data-dir ~/try/data 2> ~/try/log.txt`, change a password in psql with `ALTER ROLE reader PASSWORD 'find-me-123';`, make a typing mistake in a second such statement, and run `grep -c find-me ~/try/log.txt`. It prints 0.
