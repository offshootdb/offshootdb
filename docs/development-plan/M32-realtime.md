# M32 · Plan for realtime apps and live branches

**Goal:** Decide on paper how a browser or a phone follows a query and is told of every change, how people watch an agent work on a branch while it happens, and how a merge reaches the viewers of `main` as one single update. Then cut the work into slices that can be built.<br>
**Phase:** 6, sync, object storage, graph, natural language<br>
**Depends on:** M23 (change feed and views signed)<br>
**Spec:** no row of its own. The owner added this feature on 24 December 2026 (contracts B25). It builds on section 5 (rows "Change feed", "Self-updating views", "Instant branches", "Keep or discard a branch", "Audit trail", "Row-level security"), sections 4, 6.4, 6.6, 8 and 9 (milestone 6: "Write a separate plan for each before starting")<br>
**Switches:** none here. The plan proposes `experimental.live_branches`. The gateway is a program of its own that nobody has to install<br>
**Reserved ids:** none here. The table below reserves a block for M33<br>
**Goes live when:** never by itself, because these are documents. The features go live through M33 and M34, the milestone files written here.

This is the last milestone of the plan, and it moves no other. These slices write no code. `DATABASE_SPEC.md` may still name an earlier milestone as the current one while you run them. That is fine: a plan may be ready early. No slice of M33 starts before M27 and M28 are merged, no slice of M34 before M33 is merged, and none of them before the owner has set the "Current milestone" line to 6.

The slices that correct later plans after a gate (M17-S7, M20-S5 and M22-S4) do not list this file. So M32-S1 and M32-S2 first read what those slices decided, and use the names that the code has by then.

The rules for the four files written here stand at the top of `M23-change-feed-views.md`, under "How a build plan is written". They hold for M32-S1 and M32-S2 as well.

| Written by | Design document | Milestone file | Switch | Contracts section | Ids |
|---|---|---|---|---|---|
| M32-S1 | `docs/plans/live-branches.md` | `M33-live-branches.md` | `experimental.live_branches` | B31 | log records 128 to 131, manifest edits 132 to 135, engine tables 130 to 139, error codes 3300 to 3399 |
| M32-S2 | `docs/plans/realtime-gateway.md` | `M34-realtime-gateway.md` | none, it is a separate program | B32 | none |

**What an app must be able to do.** Firebase gives an app the current result of a query, then every change, limited to what this user may see, also after a lost connection. That is the floor. Three promises go beyond it, and no design here may trade one of them away.

1. **Subscribe to a branch.** An app names a branch as easily as `main`. It gets the full contents of the branch as of one sequence number, rows inherited from the parent included, and then each commit on it.
2. **Watch an agent live.** Every commit of an agent reaches the people who watch its branch while the agent goes on working, with the actor and the run that the commit names. Work inside an open transaction stays invisible, as in any database, so an agent that wants to be watched commits after each step.
3. **A landing is one update.** A branch lands when it is merged or fast-forwarded. However many commits it had and however large it is, the viewers of `main` see one update: all of it or nothing, in every list and total on the screen at once, with the name of the branch it came from. They never see a part.

**What the feed must give.** Reading M07 to M23 for these promises on 24 December 2026 showed nine places where the change feed, as M23-S1 describes it, is not enough. **Read this list before you sign the feed in M23-S2.** What the signed feed leaves out becomes part of M33. Point 1 is different: it breaks fast-forward for everyone who uses the feed, with or without this milestone, so settle it in M23-S2.

1. **A viewer must not block a fast-forward.** Each confirmation of a subscription is a commit (M23-S1, point 6). A fast-forward is refused when the target has any newer commit, the engine's own included (M07-S9, points 3 and 8). If confirmations for `main` are written on `main`, no branch can be fast-forwarded while anybody follows `main`. Positions must lie where they never count as a move of a branch.
2. **One subscription must cover many branches,** those created later included. As planned it covers one, and only subscribed tables get the extra row that says what kind of change it was. A viewer who opens a branch late would miss that for the earlier commits, and a gateway would need one connection for each branch.
3. **Nothing of the feed may travel with a branch.** A fast-forward copies every registered table, the engine's own included (M07-S9, point 4). Subscriptions and marks must not reach the target that way, and a new branch must not inherit those of its parent.
4. **The end of a commit must be marked.** A commit may come in parts and a read has a row limit. Without a mark a reader cannot know that it holds the whole landing.
5. **A commit must say who made it and what it is.** Actor and run lie in engine tables 17 and 18, and a landing leaves only a branch id and a sequence number in table 66. The feed leaves engine tables out.
6. **A new or dropped branch must be an event.** Neither is a commit. The log notes them only while the backup archive is on.
7. **A deleted row needs its old values** on every table with row security, or nobody can decide who may hear of the deletion.
8. **"Read again" must be a message.** A rewritten table, a truncated one, a log that is gone, and a right that was taken away change what a viewer should hold without a single changed row.
9. **Waiting needs its own ticket.** A connection that waits without a worker holds a `LockTicket` (contracts B9), which only the lock table can fire, and which ends in a lock timeout.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M32-S1 | Plan live branches and landings | Build | 1 | none |
| M32-S2 | Plan the realtime gateway and the client library | Build | 2 | M32-S1 |
| M32-S3 | Sign the plan for realtime apps and live branches | Owner | 3 | M32-S1, M32-S2 |

## M32-S1 Plan live branches and landings

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/plans/live-branches.md`
- Add: `docs/development-plan/M33-live-branches.md`
- Change: `docs/development-plan/README.md`

### How

1. Compare the signed feed with the nine points above, and say who closes each gap that is left.
2. Follow one branch from its creation to its landing, and write down what a viewer of the branch and a viewer of `main` see after each commit.
3. Decide how a landing of any size becomes one update that carries its origin, for tables and for self-updating views together.
4. Decide who may watch a branch, when its owner can weaken the rules on it.
5. Cut the work into slices, with a test that compares every viewer with a model.

### Why

Branches are what this database has and Firebase has not. Yet a branch is made for the one who works on it. Nothing planned so far tells others that it exists, what happens on it or that it has landed, and some of its rules get in the way of an audience.

### Impact

The server's part of all three promises is fixed before a gateway is designed on top. M33 can be built from its own file. It unblocks M32-S2. Amber tier: documents only, but they decide who sees a branch, and the owner reads them for the signature.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M32-S1 of docs/development-plan/M32-realtime.md.

Read first: docs/development-plan/M32-realtime.md, all before its slice map; docs/development-plan/M23-change-feed-views.md, the rules before its slice map; docs/plans/change-feed.md, docs/plans/live-views.md, docs/development-plan/M27-change-feed.md, docs/development-plan/M28-live-views.md and docs/decisions/M23-S2.md; docs/decisions/M17-S7.md, M20-S5.md and M22-S4.md as far as they exist; DATABASE_SPEC.md 4, 5 (Agents, Sync), 6.4 and 6.6; docs/development-plan/00-contracts.md B2, B5 to B10, B14 and B21 to B25; docs/branch-merge.md, docs/row-security.md; crates/engine/src/branch/ and commit/audit.rs; crates/sql/src/branchfn.rs, mergefn.rs, merge/, rls/ and sysviews/branches.rs; crates/server/src/service.rs and conn.rs.

The spec has no row for this feature (see contracts B25) and may name an earlier milestone. Neither is a conflict.

Goal: Design how people watch a branch live and how a landing (merge or fast-forward) reaches the target's viewers as one update. Cut it into slices. Documents only.

Files:
  - Add docs/plans/live-branches.md, docs/development-plan/M33-live-branches.md
  - Change docs/development-plan/README.md

Build:
docs/plans/live-branches.md:
1. The promise. What a viewer holds for seq s equals the query on Engine::snapshot_at(branch, s) under the viewer's rights. s never goes back. No state between two commits is shown. Seqs count over all branches, so a gap is no lost change.
2. The feed. For each of the nine points: the signed document gives it (quote it), a slice of M33 adds it, or, while M27 is not started, the owner runs M23-S1 again. Show point 1 with seqs: a fork at 200, a viewer of main who confirms at 205, a fast-forward at 230.
3. Opening a branch. Contents and position come from one REPEATABLE READ transaction on the branch, inherited rows included. Large contents come in pages; say what a timeout does. A viewer holds no lock, so no merge, fast-forward or drop fails with 55006 because of one. A branch never gets later commits of its parent: show how far the parent has moved.
4. Two ways to look. Contents: every row of the branch. Changes: only rows that differ from the fork, from Snapshot::at_ancestor and changes_from, kept up with each commit; a row set back leaves the list. Say what happens after another branch was merged in.
5. Live means after each commit, never before. Any session may set commit.actor: call it a claim, and compare storing the session's role beside it.
6. A landing is one commit, one seq, one update. A reader hands nothing on before the end mark. Above a limit of rows the update says "read again at s", and the viewer swaps once. A viewer whose query it does not touch hears nothing. Nor does anybody hear of a merge with conflicts until the resolved call lands.
7. The label: merge or fast-forward, id and name of the source (a drop frees the name), its seq, actor, run, number of changes. Default: a row in table 130 in the landing's own commit on the target. A fast-forward copies engine tables: say what keeps old labels from being announced again. Engine::fast_forward has no actor: take the session's. branch_merge and branch_fast_forward return the seq.
8. Views. A fast-forward carries view rows; after a merge the view follows in its own commit, so table and total would change one after the other. Default: queries shown together form a group, which moves to s only when each of its views covers s; the wait is visible.
9. Viewers of the source hear "landed", with target and seq, and can go on with the target from there. After a drop comes one last message. A new branch of the same name is never attached silently. A branch lands once, so the agent's next round is a new branch: by default a viewer may follow a pattern such as agent/42/*, which new branches join.
10. The live list of branches: created, last commit with actor and run, landed, dropped, from events, not by asking again. Give its memory for 10,000 branches.
11. Rights. No right on a branch exists. Grants and policies live per branch, a table's owner can drop a policy there, and a branch older than a policy shows every row. Default: a viewer sees a row only if the rules of the branch and those of its target now both allow it, on branches that a new grant opens. Give the statement.
12. Many viewers. rls/check.rs visible() takes one role. Add a form for a list of identities (role, and settings that policies read) that tests old and new image once for each. The rows are those of the commit, the rules those of now. When a policy, grant, membership or a table that a policy reads changes, the identities concerned read again.
13. Cost at 64 MB: none without viewers; 1,000 viewers of one branch; one viewer on each of 1,000 branches.
14. At least 15 failure points on both sides, each with what the viewer sees next.

docs/development-plan/M33-live-branches.md, depending on M27 and M28, about eight slices: scaffold; what the feed still lacks; opening and position; labels; events and list; rights and identities; groups with views; a model and crash suite "landing" with an Owner slice in two terminals. The proof: random agents, viewers, merges with and without conflicts, fast-forwards, drops, crashes. Each viewer sees only the model's states, each landing as one. It must catch four planted faults: a landing in two parts, a commit of a branch shown on main, a viewer who blocks a fast-forward, a row that main hides shown through a branch.

Check: `python3 docs/development-plan/tools/check_plan.py --expand M33`, then `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, the gateway or its library (M32-S2), changes to M23's plans, the contracts or a signed document. Report what they lack.

Done when: all nine points have an answer, and no failure point shows a viewer a part of a commit.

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

## M32-S2 Plan the realtime gateway and the client library

- **Kind:** Build
- **Category:** Design document
- **Stage:** 2
- **Runs after:** M32-S1

### Files

- Add: `docs/plans/realtime-gateway.md`
- Add: `docs/development-plan/M34-realtime-gateway.md`
- Change: `docs/development-plan/README.md`

### How

1. Decide where the gateway and the client library live, under which licence, and which rules of the engine bind them.
2. Say how a token becomes a database identity, and what a browser may ask for without ever sending SQL.
3. Follow one update from the feed to the screen, for a small commit, a large landing and a slow phone.
4. Decide what the library does without a connection, and how a queued write is sent once and never over somebody's newer change.
5. Show branches in the library: open one, list them, watch one, follow it home.
6. Collect the attacks, and cut the work into slices.

### Why

The database speaks to a hundred programs that hold a password. A browser is a stranger with a token, and there are thousands of them. Something in between has to know who is who, share the work and speak the language of the web, without becoming a second place that decides who may see what.

### Impact

The owner can judge the new program, its libraries and its risks before any of it exists. M34 can be built from its own file. It unblocks M32-S3. Amber tier: documents only, and the owner reads them for the signature.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M32-S2 of docs/development-plan/M32-realtime.md.

Read first: docs/development-plan/M32-realtime.md, all before its slice map; docs/plans/live-branches.md and docs/development-plan/M33-live-branches.md; docs/development-plan/M23-change-feed-views.md, the rules before its slice map; docs/plans/change-feed.md; docs/plans/natural-language.md if it exists; DATABASE_SPEC.md 4, 8, 8.1 and 8.2; docs/development-plan/00-contracts.md A1 to A5, A9, B1, B8 to B12, B14 and B23; docs/row-security.md; crates/sql/src/session/settings.rs, txn/statement.rs and rls/policy.rs; crates/server/src/limits.rs; compat/lib.sh; xtask/src/check.rs, name.rs and sim.rs; .github/workflows/ci.yml; RFC 6455, RFC 7519 and RFC 8725.

The spec has no row for this feature (see contracts B25) and may name an earlier milestone. Neither is a conflict.

Goal: Design the program between database and browsers, and the library that apps use. Cut both into slices. Documents only.

Files:
  - Add docs/plans/realtime-gateway.md, docs/development-plan/M34-realtime-gateway.md
  - Change docs/development-plan/README.md

Build:
docs/plans/realtime-gateway.md:
1. Place. Compare a part of crates/server, a program of its own, clients/ and enterprise/. Default: gateway/, Rust, with its own workspace, Cargo.lock and deny.toml, so its libraries never enter the product; and clients/js/, TypeScript, Apache 2.0. Spec 8.1 has no row for a gateway: ask the owner for its licence. Engine rules that bind it: clock and randomness behind traits, a limit on memory; tokio is allowed.
2. Towards the database: one connection for the feed over all branches, a small pool for first contents (SET branch). Its role is no superuser, owns no table, and may SET ROLE only to listed roles without inheriting from them. No text of a client becomes SQL. Each transaction sets role and settings locally; show that none stays for the next user.
3. Who the user is: a signed token of the app's identity provider. Algorithms, issuer, audience and keys come from the gateway's file, never the token. Claims become a role and dotted settings. When a token ends, listeners stop until a new one comes. No passwords, no sign-up.
4. What a client may ask: branch, table or view, columns, filters, order and limit as data, never SQL. A table must be listed, and must have row security or be marked public. Joins and totals come through self-updating views.
5. Live results: contents at s, then rows that enter, change and leave; a limited list that loses a row reads again. Find listeners by branch, table and constant, not by trying each. Equal queries of equal identities share one. The database decides who sees a row; the gateway asks.
6. One update for each seq: the library calls each listener once, after the whole commit. A landing carries its label. Above a limit (default 1,000 rows for a listener) the client reads again at s, builds the new state aside and swaps once. Groups as in live-branches.md.
7. Branches in the library: open one by name, list them live by pattern, contents or changes, the events landed and dropped, and follow, which moves a view to the target in one step. The app's backend does the landing: a fast-forward needs a superuser, and active row security refuses a merge. Show an app of 30 lines: a person watches an agent, then sees the landing on main.
8. Protocol: WebSocket and JSON; version and token in the first message, never in the address; allowed origins; heartbeat; resume from database identity and seq, or read again when the feed no longer has it. No product name in any message, header or subprotocol.
9. Slow and many clients: a limit for each queue (default 1 MB), beyond it waiting updates become one newer state; no client delays another. After a restart clients return spread over time and share first reads.
10. Writes: insert, update and delete by primary key, several in one transaction, under row security. Shown at once as pending, confirmed when the feed brings their seq. SQL gives neither the seq of a commit nor a condition "unchanged since seq": propose both. commit.idempotency_key makes a repeat safe, 40002 means done. A write older than retries.keep_hours goes back to the app. A newer row is never overwritten silently. An app may switch writes off.
11. Offline: rows and queue in the browser's store, off by default, apart for each user, wiped at sign-out. After a lost right or a destroyed tenant the library deletes the rows. A device that never returns keeps its copy: say so.
12. At least 15 attacks, each with defence and test, among them: an unsigned token, another tenant's filter, a foreign origin, a million listeners, an identity left on a pooled connection, a branch without its policies.
13. CI: `cargo xtask check --all` sees neither folder. List a job for format, lints, tests, licences, lock files, and the product's name in .ts and package.json.
14. Formulas for work and memory of a client and a listener; a benchmark slice measures them. New libraries with purpose, licence, size.

docs/development-plan/M34-realtime-gateway.md, depending on M33, about nine slices: scaffold of both folders with CI; tokens and identity; feed reader and fan-out; queries and live results; socket and protocol; writes; the library with branches; offline store; model, attack and load tests; an Owner slice with an example app in two browsers. The proof: scripted clients drop, sleep and return while database and gateway are killed at random. Each client's state equals its query at its seq under its identity. It must catch four planted faults: a landing in two parts, an update lost at a reconnect, a row kept after the right was taken, a write sent twice.

Check: `python3 docs/development-plan/tools/check_plan.py --expand M34`, then `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, an account, a package, licence text, changes to docs/plans/live-branches.md (report them), the contracts or the spec.

Done when: each attack names its defence, the three promises hold in the library's own words, and the document says in one table what a browser may send.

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

## M32-S3 Sign the plan for realtime apps and live branches

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 3
- **Runs after:** M32-S1, M32-S2

### Files

- Change: `docs/plans/live-branches.md`
- Change: `docs/plans/realtime-gateway.md`
- Change: `docs/development-plan/00-contracts.md`
- Change: `docs/development-plan/README.md`
- Add: `docs/decisions/M32-S3.md`

### How

1. Walk through nine short stories with the two documents and a pencil. The first four are the promises.
2. Answer the questions that the documents leave to you.
3. Read the first and the hardest prompt of each new milestone file.
4. Paste the prompt with your answers. It records the signature and copies the new lines into the contracts.

### Why

Apps are written against a library, and people trust what a screen shows them. What a branch viewer may see and what counts as one update cannot change after the first app.

### Impact

The ids, names and rules of M33 and M34 stand in the contracts, and both can be built when their turn comes. Red tier: it changes the contracts, fixes new bytes on disk, touches rights and approves dependencies.

### Owner checklist

- [ ] Story 1, watch an agent. A branch `agent/42/1` forks at 200, where a price is 10. The agent commits 12 at 205. You open the branch, and the agent commits 15 at 207. Good result: you see 12 first and then 15, with the agent's name and run. A viewer of `main` sees 10 the whole time.
- [ ] Story 2, one update. The agent changed three orders, added two and deleted one, in four commits from 210 to 213. The branch is merged at 230. Good result: a viewer of `main` gets exactly one update with all six changes and the name `agent/42/1`. If you find a moment that shows only some of them, send it back.
- [ ] Story 3, a landing of two million rows. Good result: the screen of a `main` viewer keeps the old state, then shows the new one. Neither the gateway nor the browser has to hold two million rows at once.
- [ ] Story 4, somebody is always watching. A dashboard follows `main` all day. A branch from the morning is fast-forwarded in the evening, and no person wrote to `main` in between. Good result: it works. If the dashboard's confirmations stop it, send it back.
- [ ] Story 5, a table and its total. One screen shows orders and a sum from a self-updating view, and a merge arrives. Good result: list and sum change together, or the screen says that it waits.
- [ ] Story 6, hidden rows. A policy on `main` hides Ben's rows from Anna. The agent drops this policy on its branch, and Anna opens the branch. Good result: she does not see Ben's rows there either.
- [ ] Story 7, a lost right. Anna is removed from a team while the page is open. No order changes. Good result: the team's orders vanish from her screen and from the store in her browser.
- [ ] Story 8, a conflict. `main` changed the same order as the agent. Good result: the merge reports it and viewers of `main` hear nothing. After you choose, they get one update.
- [ ] Story 9, two days in a tunnel. A phone queued a change and comes back after two days, while retry keys live for one. Good result: the app is asked. The change is neither sent twice nor written over a newer one.
- [ ] Decide who may watch a branch. Default: nobody without a grant, and never more than the rules of the target allow.
- [ ] Decide on the gateway's place and licence. Default: its own folder `gateway/`. Spec 8.1 has no row for it, so add one there yourself before M34 starts. Decide also whether it is free: "single sign-on" is on the list of possibly paid features, and a check of tokens comes close to it.
- [ ] Decide whether browsers may write in version 1, or only read while your own backend writes. Default: they may, under row security, and each app can switch it off.
- [ ] Decide on the offline store. Default: built, but off until an app turns it on.
- [ ] Look at the new libraries: purpose, licence, size. They go into the lock files of `gateway/` and `clients/js/`, never into the product's.
- [ ] Read the first prompt and the hardest one in `M33-live-branches.md` and in `M34-realtime-gateway.md`. Search the repository for five names from them. Each must exist, or an earlier slice must add it.
- [ ] Compare the ids under "Additions to the contracts" with contracts B21. No number may stand there twice.
- [ ] If anything is unclear, write down your answers so far, paste the prompt with "not signed", and run M32-S1 or M32-S2 again.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M32-S3 of docs/development-plan/M32-realtime.md.

Read first: docs/plans/live-branches.md and docs/plans/realtime-gateway.md, above all their last three parts; docs/development-plan/M32-realtime.md, all before its slice map; docs/development-plan/00-contracts.md A1, A10, B9, B21 to B25 and C1; DATABASE_SPEC.md 8.1; the slice maps of docs/development-plan/M33-live-branches.md and docs/development-plan/M34-realtime-gateway.md; docs/decisions/README.md.

Results from the owner (fill in before pasting):
- Date and GitHub login: ____
- Story 1, watch an agent, agrees with the document (yes or no): ____
- Story 2, number of updates that a viewer of main gets for the merge: ____
- Story 3, landing of two million rows, agrees (yes or no): ____
- Story 4, fast-forward while somebody follows main, works (yes or no): ____
- Story 5, table and total together, agrees (yes or no): ____
- Story 6, hidden rows on a branch, agrees (yes or no): ____
- Story 7, lost right, agrees (yes or no): ____
- Story 8, conflict, agrees (yes or no): ____
- Story 9, two days offline, agrees (yes or no): ____
- Who may watch a branch: ____
- Place and licence of the gateway, free or paid, and is the row in spec 8.1 (yes or no): ____
- Writes from browsers in version 1 (yes or no): ____
- Offline store (off by default, on by default, or left out): ____
- New dependencies approved, each with licence, or "none": ____
- Answers to the other questions under "Decisions for the owner", live branches: ____
- Answers to the other questions under "Decisions for the owner", gateway: ____
- Names searched in the repository, and which were missing: ____
- Exact text changes, or "none": ____
- Decision for live branches (signed or not signed): ____
- Decision for the gateway (signed or not signed): ____

Goal: Record the owner's decision on both plans, and put the signed names, ids and dependencies into the contracts. You record; you do not judge or improve a design.

If a blank is empty, stop and ask for it. Never fill one in, and never guess what the owner meant.

Files:
  - Change docs/plans/live-branches.md, docs/plans/realtime-gateway.md
  - Change docs/development-plan/00-contracts.md, docs/development-plan/README.md
  - Add docs/decisions/M32-S3.md

Write:
1. docs/decisions/M32-S3.md first, in the format of docs/decisions/README.md: every blank in the owner's words, who decided and when, what was rejected, and for each approved dependency its purpose, licence and size as docs/plans/realtime-gateway.md gives them.
2. A plan is not signed when the owner says so, when a story has a "no", when story 2 is not exactly 1, or when an answer differs from the document's recommendation in a way that changes a slice. Then leave its status line and the contracts as they are, and say that M32-S1 (live branches) or M32-S2 (gateway) has to run again with this decision file. Live branches can be signed without the gateway, never the other way round.
3. For a signed plan apply the listed text changes word for word. If one contradicts another part of the document or the contracts, stop and show both places. Then set its first line to "Status: signed by <login> on <date>, version 1".
4. docs/development-plan/00-contracts.md: copy the lines of "Additions to the contracts" as they stand. The rows of the new folders go into A1, ids into the row of M33 in B21, the switch into B22, approved dependencies into B23 with the note that they never enter the product's Cargo.lock, waits into B24. B31 (live branches) and B32 (gateway) stand after B30, in the order of the numbers, before Part C. Before that compare every number with the tables: if one is taken, stop and name both users of it. If a plan needs a changed line, such as the waiting ticket in B9, show the old and the new line and wait for the owner's yes.
5. docs/development-plan/README.md: in the feature table, the rows "Live branches" and "Realtime for apps" get the slices from "Where it is built and proven". Change no other row.
6. Leave DATABASE_SPEC.md alone. Say at the end that no slice of M33 or M34 starts before its "Current milestone" line names milestone 6, and whether spec 8.1 still lacks a row for the gateway.

Check: `python3 docs/development-plan/tools/check_plan.py`, which must end with PLAN CHECK PASSED (documents only otherwise)

Do not build: code, a new design, licence text, changes to the slices of M33 or M34, an answer to a question that the owner left open. List such questions at the end.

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

- **The plan is sound:** `python3 docs/development-plan/tools/check_plan.py` ends with `PLAN CHECK PASSED`, and the table in `docs/development-plan/README.md` lists M33 and M34.
- **The check really looks:** in `docs/development-plan/M33-live-branches.md` delete the line `Done when:` from one prompt and run the check again. Expect `PLAN CHECK FAILED` with the name of that slice. Undo it with `git checkout docs/development-plan/M33-live-branches.md`.
- **All nine points are closed:** take the list "What the feed must give" above and find each point in `docs/plans/live-branches.md`. Each names the signed line that gives it or the slice of M33 that adds it.
- **Break a promise with a pencil:** take three rows from the table of failure points in `docs/plans/live-branches.md`, and for each look for an order of events in which a viewer of `main` sees a part of a landing. Expect to fail. If you succeed, the plan is not signed any more: run M32-S1 again with what you found.
- **Try the rule of story 4 on a running server:** fork a branch, commit on it, create a subscription on `main` and confirm it a few times. Then call `branch_fast_forward`. It must succeed. If it says that the target moved, stop and report it as a fault of M27. Before M27 is built, leave this out and do it then.
- **The engine stays free of the web:** in the slice list of M34 no file lies under `crates/`, except where `docs/plans/realtime-gateway.md` names it and says why.
- **Nothing but documents changed:** `git log --name-only --format= --grep '^M32-'` lists paths under `docs/` only.
- **Nothing was left open:** `grep -n -i -E "tbd|to be decided|\?\?\?" docs/plans/live-branches.md docs/plans/realtime-gateway.md docs/development-plan/M33-live-branches.md docs/development-plan/M34-realtime-gateway.md` prints nothing.
- **The name stays off the wire:** `grep -n -i offshoot docs/plans/live-branches.md docs/plans/realtime-gateway.md` finds it at most in running text, never in the name of a message, header, subprotocol, table or package.
