# M08 · Encryption, safe retries and audit

**Goal:** Give each tenant its own key, so that destroying one key deletes that tenant everywhere at once. Let a client repeat a commit without a second effect, let it attach conditions to a commit, and record which actor and run made every change.<br>
**Phase:** 2, storage engine<br>
**Depends on:** M06<br>
**Spec:** sections 4 (rule 7), 5 (Safe retries, Audit trail, Per-tenant deletion), 6.6 and 9 (2d)<br>
**Switches:** `experimental.encryption`, `experimental.safe_retries`, `experimental.audit`<br>
**Reserved ids:** block kinds 48 to 55 (48 and 49 used), log record types 56 to 63 (none used), manifest edits 64 to 71 (64 to 67 used), engine tables 15 to 19 (15, 17 and 18 used), error codes 800 to 899<br>
**Goes live when:** Gate 2 is approved (contracts B22). Until then all three switches stay off, and no real data is stored with encryption on before an outside cryptographer has read `docs/encryption.md`.

M08 runs beside M07. Both add lines to `engine.rs`, `state.rs` and the manifest edits. Keep both lines when you merge, with one exception: both add `View::has_live_children` to `state.rs`, and only M07's version stays. M08-S9 is listed before M08-S8 because it runs first.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M08-S1 | Write docs/encryption.md | Build | 1 | none |
| M08-S2 | Sign the encryption design | Owner | 2 | M08-S1 |
| M08-S3 | Scaffold: crypt modules, commit hooks, tables | Build | 3 | M08-S2 |
| M08-S4 | Keys: create, wrap, rotate, destroy | Build | 4 | M08-S3 |
| M08-S5 | Seal blocks, pages, log records and spill files | Build | 4 | M08-S3 |
| M08-S6 | Idempotency keys and conditional writes | Build | 4 | M08-S3 |
| M08-S7 | Actor and run on every commit | Build | 4 | M08-S3 |
| M08-S9 | Encrypt segments, commits and compaction | Build | 5 | M08-S4, M08-S5 |
| M08-S8 | Hunt for leaks and prove deletion | Build | 6 | M08-S6, M08-S7, M08-S9 |

## M08-S1 Write docs/encryption.md

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/encryption.md`

### How

1. Say who the encryption protects against, and who it does not.
2. Fix the chain of keys: a master key outside the folder, one small sealed key file, one key per tenant, one key per file.
3. Argue in writing that no nonce is ever used twice under one key, also after crashes and copies.
4. Go through every place where readable data could reach a file, and say what seals it.
5. Fix the steps that destroy a key, and say honestly what they cannot promise.

### Why

Encryption fails quietly. A repeated nonce or one forgotten file breaks it while every test stays green, so the argument has to be on paper before there is code.

### Impact

Keys, sealed bytes and deletion are described in one document that an outside expert can read. It unblocks M08-S2. Red tier: encryption and on-disk bytes. You read it for the signature in M08-S2.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S1 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/development-plan/00-contracts.md B0, B3 to B8, B21, B22 and C6; DATABASE_SPEC.md 4, 5 and 6.6; docs/format.md and docs/storage.md (signed); crates/format/src/block.rs and writer.rs; crates/engine/src/log/record.rs, fileheader.rs and manifest/edit.rs. By title: RFC 5869, NIST SP 800-38D.

Goal: Fix keys, nonces, sealed bytes, key destruction and new tables. This slice is documents only.

Files:
  - Add docs/encryption.md

Build (structures as tables: offset, size, name, meaning; little-endian unless said):
1. First line: "Status: draft, not signed". Threat model. Covered: a stolen disk or backup, an operator who reads files but lacks the master key. Not covered: a compromised running process, its memory, swap and core dumps; anyone with master key and keyring; whole files removed or replaced by older copies.
2. Keys. The master key (KeyProvider) wraps a random ring key. The ring key seals keys/keyring, which holds a random 256-bit key per domain and version. File key = HKDF-SHA-256(domain key, salt = the 16 random bytes of the file header, info = "file key v1", purpose u8, file id u64, domain u32, key id u32). Purposes: 1 log, 2 segment, 3 keyring, 4 spill, 5 manifest. Cipher AES-256-GCM, tag 16 bytes.
3. Nonce: four zero bytes, then u64 big-endian: the record number in a log file, elsewhere a counter from 1 per file. Argue uniqueness for: a crash, a failed write, several domains in one file, rotation, a restored backup, a data folder copied and run twice, a virtual machine resumed twice (name the remaining risk).
4. Domains. Encryption is chosen when a database is created (encryption.enabled). Domain 1 is the database's own: every table without a domain_column, never destroyed. A domain_column must be the first key column (a delete and a point read know only the key), ascending (its key_desc is false), not null, of type Text, Uuid, I32 or I64. Its value as text is the domain's name. In engine tables (ids below 1,000) it is an I32 holding the domain id. A domain covers all branches. A destroyed name is never used again.
5. Place. Sealed kinds: 1, 2, 16, 17, 18, 48, 49. Open: 19 and M07's 40, which hold only ids and counts. A sealed kind found unsealed is Corrupt. Additional data: that of docs/format.md, then unit offset u64 and inner offset u64. Unit: the file offset of the page or data block (keyring: 0). Inner: 0, or for a long value block its offset from the end of the data block. Log record with rows: payload sealed, one record per domain, additional data = the 64-byte header with checksum zero, length counts the tag.
6. keys/keyring: file header with magic part "KEY", file id = generation. At 4,096: CRC32C u32, length u32, wrapped ring key (up to 4,000 bytes). At 8,192: a kind 48 block (domain and key id 0), the same bytes twice, each padded to 4,096. Body: name key 32, digest key 32, count u32; per domain id u32, created i64, state u8, name length u8, key count u16, name, then per key id u32, created i64, key 32. A destroyed domain keeps no key; its name becomes 16 bytes of HMAC-SHA-256(name key, name). Wrapping with a local master key: version u8, salt 32, 48 sealed bytes under HKDF(master key, salt, "wrap v1"), nonce 0.
7. Manifest edits: 64 key created (domain, key id, created i64), 65 destruction started (domain, at i64), 66 destroyed (same), 67 sealed schema (table u32, version u32, domain u32, key id u32, salt 16, sealed payload of edit 18). 67 replaces 18 when encrypted: a column's missing value is user data. Key: purpose 5, that salt, file id 0; nonce 0; the open fields are additional data.
8. Spill files: magic part "TMP", kind 49 chunks up to 64 KB, a random key made at each start and never stored.
9. Tables. 15: key (branch I64, key Uuid), digest Bytes, started TimestampTz; the row's sequence number is the commit's. 17: key (run Text, token Uuid), actor, started, changes I64, domains Bytes. 18: key (domain I32, run Text, token Uuid, number I64), table I32, op I16, row key Bytes; its domain column is domain when encrypted.
10. Leak table, one row per place: index keys, filters (their pages are sealed, so the hash needs no key: argue it), min and max, dictionaries, log, spill files, manifest, separators at a domain border, request digests (keyed, or they confirm guesses), actor and run names (domain 1, so they outlive a tenant), errors, log lines, metrics, core dumps. Then what stays visible: sizes, counts, times, ids, branch names (in M07's manifest edits).
11. Destroy, in order: edit 65; new keyring under a new ring key (temporary name, sync, rename, sync folder); zeros over the old file; forget the key in memory; edit 66. Create and rotate: keyring first, then edit 64. State after a crash at each step. At open, destroyed on either side means destroyed.
12. Reading afterwards: a key or range inside it gives KeyDestroyed; a wider scan leaves its rows out, like deleted rows. A key missing without a recorded destruction is always an error.
13. Limits of deletion: old blocks on SSDs, copies of the keyring, spill files of running queries, totals over several tenants (statistics, views: recompute them).
14. Rotation, change of master key, its sources (file, environment), room for outside key managers.
15. Small tenants: at least three 4 KB pages each per segment. Formula for size and top index memory, one worked case.
16. Test vectors (file key, sealed page, long value, log record, wrapped key) from a throwaway script, first checked against RFC 5869 case 1 and a published AES-256-GCM case.
17. Three rejected designs, one being pages shared by small tenants. Open questions with defaults.

Check: none (documents only)

Do not build: code.

Done when: every byte has a name, each leak row names its seal or says visible, and each crash step has one answer.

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

## M08-S2 Sign the encryption design

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M08-S1

### Files

- Change: `docs/encryption.md`
- Add: `docs/decisions/M08-S2.md`

### How

1. Read the threat model and say in your own words what is not covered.
2. Recompute one key with a command and compare it with the document.
3. Follow the destruction of a key through a crash.
4. Send the document to an outside cryptographer, or note that this is still open.
5. Paste the prompt with your answers. It records the signature.

### Why

You will tell customers that a deleted tenant is gone. You must know exactly where that promise ends before anyone relies on it.

### Impact

The bytes of sealed data and the steps of a deletion are fixed, and M08-S3 can start. Red tier: encryption.

### Owner checklist

- [ ] Read the threat model. Write one sentence on what a thief with only the disk gets, and one on what an administrator with the master key gets. Good result: nothing readable for the first, everything for the second, and the document says the same.
- [ ] Recompute the first test vector, with the document's hex values in place of the capitals: `python3 -c "import hmac,hashlib; h=lambda k,m: hmac.new(k,m,hashlib.sha256).digest(); p=h(bytes.fromhex('SALT'),bytes.fromhex('DOMAINKEY')); print(h(p,bytes.fromhex('INFO')+b'\x01').hex())"`. The output must equal the file key in the document.
- [ ] Read the nonce argument for "a data folder copied and run twice". Good result: you can explain why the two copies never use the same key for new files.
- [ ] Take the destruction steps. Pretend the power fails after edit 65, then after the rename. Good result: in both cases the next start finishes the destruction, and no step brings the tenant back.
- [ ] Read the leak table. Ask about any place in the data folder that has no row. Good result: you find none.
- [ ] Read "Limits of deletion". Decide whether you can promise customers this text as it stands. It says that an old copy of `keys/keyring` together with the master key still opens old data.
- [ ] Look for a cryptographer or a security firm that reviews designs, and ask for a written review of `docs/encryption.md` (a few days of work, so expect a real invoice). Questions to send: is the nonce argument complete; is HKDF with a random salt per file used correctly; does the place in the additional data stop every swap; is the order of the destruction steps right; does it matter that AES-GCM does not commit to its key; what would you change. Do this before anyone stores real data. The build may go on meanwhile.
- [ ] Decide the default source of the master key. Default: a file outside the data folder. The environment variable is easier in containers, but other processes of the same user can read it.
- [ ] Decide on small tenants. Default: accept the cost, measure it in M08-S8, and advise that tenants under about 1 MB share a domain. The other way, pages shared by several tenants, means changing the signed `docs/storage.md` now.
- [ ] Decide the other defaults: encryption only when a database is created; a destroyed name is never used again; retry keys are kept 24 hours; actor and run names outlive a destroyed tenant, so applications should pass ids and not email addresses.
- [ ] Look up the licences of `aws-lc-rs` and `aws-lc-sys` on crates.io. Contracts A9 allow Apache-2.0, MIT, BSD, ISC and a few more. If another licence is listed, such as OpenSSL, ask your lawyer and decide.
- [ ] Decide where you will keep the master key and the copy of the keyring for your own databases. They must be in two different places, and neither beside the backups.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S2 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md; docs/development-plan/00-contracts.md A9, A10, B8, B22, C1 and C5; docs/decisions/README.md.

Goal: Record the owner's decision on the encryption design. This slice is documents only. You record; you do not judge or improve the design.

Results from the owner (fill in before pasting):
- Date: ____
- GitHub login: ____
- What a thief with the disk gets, in the owner's words: ____
- What someone with the master key gets, in the owner's words: ____
- First test vector recomputed and equal (yes or no): ____
- Crash after edit 65 and after the rename agree with the document (yes or no): ____
- Places missing from the leak table ("none" if none): ____
- Outside review (done, booked for a date, or not yet), and by whom: ____
- Points of that review and what to do with each ("none" if not done): ____
- Default source of the master key (file or environment): ____
- Small tenants (accept the cost, or change the storage design first): ____
- Encryption only at creation (keep or change): ____
- Destroyed names never used again (keep or change): ____
- Hours a retry key is kept: ____
- Actor and run names outlive a tenant (accept or change): ____
- Licences of aws-lc-rs and aws-lc-sys, and accepted (yes or no): ____
- Exact text changes to docs/encryption.md, or "none": ____
- Decision (signed or not signed): ____

Files:
  - Change docs/encryption.md
  - Add docs/decisions/M08-S2.md

Build:
1. If any blank above is empty, stop and ask for it. Never fill one in yourself, and never recompute the vector in place of the owner.
2. If the vector or a crash story does not agree, if a place is missing from the leak table, or if the decision is "not signed": write only docs/decisions/M08-S2.md with the reasons, leave the status line as it is, and say that M08-S1 has to run again. M08-S3 must not start.
3. If the owner wants the storage design changed for small tenants, stop as in 2 and name the sections of docs/storage.md that would need a new signature.
4. If it is signed: apply the listed text changes word for word. If one contradicts another part of the document, a test vector or contracts B8, stop and show both places. Then set the first line to "Status: signed by <login> on <date>, version 1".
5. Move each answered question from "Open questions" to "Decided by the owner", with its answer.
6. docs/decisions/M08-S2.md in the format of docs/decisions/README.md: every decision with the owner's reason if one was given, the two sentences on the threat model, the review with its points, the licences, date and login.
7. If the outside review is not done, add a heading "Open" with this sentence: no real data may be stored with encryption on, and experimental.encryption stays off by default, while this review is open.
8. If a licence outside contracts A9 was accepted, name it, so that M08-S3 can add it to deny.toml.

Check: none (documents only)

Do not build: code, new design, or an answer to a question the owner left open. List those at the end instead.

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

## M08-S3 Scaffold: crypt modules, commit hooks, tables

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 3
- **Runs after:** M08-S2

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `deny.toml`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/base/src/settings/encryption.rs`
- Add: `crates/base/src/settings/retries.rs`
- Add: `crates/base/src/settings/audit.rs`
- Change: `crates/env/src/lib.rs`
- Change: `crates/env/src/real/mod.rs`
- Add: `crates/env/src/real/secret.rs`
- Add: `crates/env/tests/it_secret.rs`
- Change: `crates/engine/Cargo.toml`
- Change: `crates/engine/src/lib.rs`
- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/scan.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/fileheader.rs`
- Change: `crates/engine/src/folder.rs`
- Change: `crates/engine/src/fuzz.rs`
- Change: `crates/engine/src/manifest/edit.rs`
- Change: `crates/engine/src/commit/mod.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/commit/stages.rs`
- Change: `crates/engine/src/commit/conflict.rs`
- Change: `crates/engine/src/compaction/mod.rs`
- Add: `crates/engine/src/systables.rs`
- Add: `crates/engine/src/crypt/mod.rs`
- Add: `crates/engine/src/crypt/types.rs`
- Add: `crates/engine/src/crypt/keyring.rs`
- Add: `crates/engine/src/crypt/provider.rs`
- Add: `crates/engine/src/crypt/domain.rs`
- Add: `crates/engine/src/crypt/seal.rs`
- Add: `crates/engine/src/crypt/spillseal.rs`
- Add: `crates/engine/src/compaction/domain_partition.rs`
- Add: `crates/engine/src/commit/idempotency.rs`
- Add: `crates/engine/src/commit/conditions.rs`
- Add: `crates/engine/src/commit/audit.rs`
- Change: `crates/engine/tests/fuzz_quick.rs`
- Add: `crates/engine/tests/prop_key_edits.rs`
- Add: `crates/engine/tests/golden_key_edits.rs`
- Add: `crates/engine/golden/v1/key-edits.bin`
- Add: `crates/engine/tests/it_stages.rs`
- Add: `crates/engine/benches/seal.rs`
- Add: `crates/engine/benches/tenant_size.rs`
- Add: `fuzz/fuzz_targets/keyring_file.rs`
- Add: `fuzz/fuzz_targets/spill_file.rs`

### How

1. Add the cryptography library, the settings, the error codes and the empty modules.
2. Finish the small shared parts: key types, file kinds, manifest edits, the three system tables.
3. Extend the commit path with hooks that run before the lock, so retries, conditions and audit each live in one file.
4. Keep `encryption.enabled` refused until files are really encrypted.

### Why

Four slices build next at the same time. The commit path is shared by three of them, so its hooks have to be in place before they start.

### Impact

M08-S4 to M08-S7 can start together without touching a shared file. Commits that use none of the new features behave as before. Red tier: manifest bytes and the commit path.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S3 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md (signed) and docs/decisions/M08-S2.md; docs/development-plan/00-contracts.md A1 to A6, B0, B4 to B6, B8, B21 to B23, C2; all of crates/engine/src/commit/, bulk.rs, engine.rs, state.rs, snapshot.rs, scan.rs, manifest/, fileheader.rs, folder.rs; crates/base/src/settings/; crates/env/src/real/mod.rs.

Goal: Add the modules of this milestone with final signatures. Finish the parts that four parallel slices share.

Files:
  - Change Cargo.toml, Cargo.lock, deny.toml, fuzz/Cargo.toml, fuzz/Cargo.lock, crates/engine/Cargo.toml
  - Change crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs
  - Add crates/base/src/settings/encryption.rs, crates/base/src/settings/retries.rs, crates/base/src/settings/audit.rs
  - Change crates/env/src/lib.rs, crates/env/src/real/mod.rs
  - Add crates/env/src/real/secret.rs, crates/env/tests/it_secret.rs
  - Change crates/engine/src/lib.rs, crates/engine/src/engine.rs, crates/engine/src/snapshot.rs, crates/engine/src/scan.rs, crates/engine/src/state.rs, crates/engine/src/bulk.rs, crates/engine/src/fileheader.rs, crates/engine/src/folder.rs, crates/engine/src/fuzz.rs
  - Change crates/engine/src/manifest/edit.rs, crates/engine/src/commit/mod.rs, crates/engine/src/commit/path.rs, crates/engine/src/commit/stages.rs, crates/engine/src/commit/conflict.rs, crates/engine/src/compaction/mod.rs
  - Add crates/engine/src/systables.rs, crates/engine/src/crypt/mod.rs, crates/engine/src/crypt/types.rs, crates/engine/src/crypt/keyring.rs, crates/engine/src/crypt/provider.rs, crates/engine/src/crypt/domain.rs, crates/engine/src/crypt/seal.rs, crates/engine/src/crypt/spillseal.rs
  - Add crates/engine/src/compaction/domain_partition.rs, crates/engine/src/commit/idempotency.rs, crates/engine/src/commit/conditions.rs, crates/engine/src/commit/audit.rs
  - Change crates/engine/tests/fuzz_quick.rs
  - Add crates/engine/tests/prop_key_edits.rs, crates/engine/tests/golden_key_edits.rs, crates/engine/golden/v1/key-edits.bin, crates/engine/tests/it_stages.rs, crates/engine/benches/seal.rs, crates/engine/benches/tenant_size.rs
  - Add fuzz/fuzz_targets/keyring_file.rs, fuzz/fuzz_targets/spill_file.rs

Build:
1. engine gets aws-lc-rs 1.20 (default features off; aws-lc-sys and alloc on) and zeroize 1.9. Keep crypt out of the Miri filters, because it calls C code. Touch deny.toml only for a licence that M08-S2 accepted; if cargo-deny refuses another, stop.
2. Settings. encryption: enabled (false), master_key_source and previous_master_key_source (empty), max_domains (10,000; 1 to 50,000). retries: keep_hours (24; 1 to 720), sweep_minutes (60; 1 to 1,440). audit: list_changes (true). Signed values win. Set "built" for the three switches. Codes: Corrupt "sealed data" 800, "keyring" 801; NotFound "keyring" 802, "encryption key" 803, "domain" 804; AlreadyExists "domain" 805, "destroyed domain" 806; Conflict "condition failed" 810.
3. secret.rs, complete: read_secret(source) -> Result<Vec<u8>> for "file:<absolute path>" (at most 4,096 bytes; warn when group or others can read it) and "env:<NAME>". Errors name the source, never the content.
4. crypt/types.rs, complete: Purpose, FileInfo { purpose, file_id, salt }, FileKey (seal and open in place, no Clone, Debug prints nothing secret), derive_file_key(secret, domain, key_id, &FileInfo), Digester (SHA-256, or HMAC-SHA-256 with the ring's digest key), DomainInfo { id, name: Option, key_id, created_micros, destroyed_micros: Option }, and
   trait KeySource: Send + Sync { current(domain) -> Result<KeyId>; file_key(domain, key_id, &FileInfo) -> Result<FileKey>; domain_of(&TableSchema, first_key: &Value) -> Result<DomainId>; digester() -> Digester; generation() -> u64 /* rises when a key is destroyed */ }.
   KeyDestroyed for a destroyed domain; NotFound "encryption key" or "domain" for an unknown one.
5. manifest/edit.rs and state.rs, complete: KeyEdit { Created, DestroyStarted, Destroyed, Schema(SealedSchema) } as edits 64 to 67. State keeps per domain its key ids and status, and sealed schemas as bytes, written again unchanged by a rewrite. Destroyed never becomes live; a second Created with the same ids is AlreadyExists. Schemas::with accepts a domain_column that is the first key column, not descending, of an allowed type, else InvalidArgument; without encryption it stays NotSupported("experimental.encryption").
6. fileheader.rs and folder.rs: file kinds "KEY" and "TMP"; paths of the keyring, its temporary name, and tmp/<n>.spl.
7. systables.rs, complete: schemas of tables 15, 17 and 18; ensure(engine, table) registers one at its first use, so an unused feature leaves no trace. Table 18 names its domain column only in an encrypted database.
8. stages.rs. CommitStage of B5 gains two methods with empty defaults: tap(&TapCtx) -> Result<Option<Box<dyn RowTap>>> and prepare(&CommitRequest, &mut Prepared) -> Result<()>. trait RowTap: Send { see(&mut self, op: &WriteOp, schema, domain: DomainId, out: &mut Vec<WriteOp>); finish(self: Box<Self>, &mut Prepared, out) }, both returning Result. TapCtx: engine, branch, idempotency, actor, started_micros (never below the last commit time), keys. Prepared: started_micros, snapshot, digest, idem_row, conditions. CommitCtx gains prepared and newest_since(table, key, after: Seq) -> Result<Option<Found>>, visible or not. It and the conflict stage call one search function, which stays in conflict.rs, because M07-S5 extends it. It skips every segment whose max_seq is at most after, and counts blocks it reads in commit_lock_reads_total. Order: idempotency, conflict, conditions, then the rest.
9. path.rs, before the lock: settings.require for each feature the request uses: experimental.safe_retries for a key or client_conditions, never for conditions, which the product itself sets (B8). Prepared holds both lists as one. Pass every op through the taps, with domain_of when the engine has keys and domain 0 without; add their rows to the commit; take a snapshot and call prepare only when the request has a key or conditions. The shortcut for "no writes" stays only for requests with neither. A retry inside path.rs keeps Prepared.
10. bulk.rs: BulkWriter::tag(idempotency, actor), InvalidArgument after the first write. write() feeds the taps, commit() finishes them before the last merge, then runs prepare and check. A request whose key or actor was not given to tag() is InvalidArgument.
11. engine.rs: a field keys: Option<Arc<dyn KeySource>>, None for now; open_with_keys(env, settings, Arc<dyn KeyProvider>); encryption.enabled = true is NotSupported("M08-S9"), so nobody trusts encryption that is not there; spawn and stop idempotency::sweep_task. Refuse to open with a switch off when its keys or tables exist. snapshot.rs: visible_rows(table, range), a RowSource whose key() keeps the sequence number. scan.rs: Scan::from_fn. state.rs: View::has_live_children(branch) -> bool, false for now. M07-S1 adds the same method with the real answer: when the two meet, keep M07's.
12. fuzz.rs: keyring_file and spill_file, complete, each run as given and with checksums repaired; one test each in fuzz_quick.rs. Benches: empty groups seal_block and tenant_size.
13. Stubs with NotSupported: keyring, provider, domain (S4), seal, spillseal, domain_partition (S5), idempotency, conditions (S6), audit (S7). A stage stub lets requests pass that do not use it.

Tests to write:
- prop_key_edits.rs (property): edits round-trip, each flipped bit is an error, random valid and invalid sequences agree with a small model. golden_key_edits.rs: one of each edit.
- it_stages.rs (integration): each switch off gives NotSupported naming it; on, the stub's slice id; conditions give the slice id with every switch off; a plain commit writes no table 15 to 18.
- it_secret.rs: file, environment, relative path, missing, too large. unit: HKDF against RFC 5869 case 1 and the document's file key; Debug output holds no key bytes.

Check: `cargo xtask check base env engine --sim recovery --fuzz keyring_file,spill_file,manifest_file`

Hot path: `cargo xtask bench engine_commit`, before and after.

Do not build: any stub's body.

Done when: the check passes, and S4 to S7 need no shared file.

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

## M08-S4 Keys: create, wrap, rotate, destroy

- **Kind:** Build
- **Category:** Encryption
- **Stage:** 4
- **Runs after:** M08-S3

### Files

- Change: `crates/engine/src/crypt/keyring.rs`
- Change: `crates/engine/src/crypt/provider.rs`
- Change: `crates/engine/src/crypt/domain.rs`
- Add: `crates/engine/tests/crash_keyring.rs`
- Add: `crates/engine/tests/it_keys.rs`
- Add: `crates/engine/tests/golden_keyring.rs`
- Add: `crates/engine/golden/v1/keyring.bin`
- Add: `fuzz/corpus/keyring_file/`

### How

1. Read the master key from a file or the environment, and use it only to wrap one other key.
2. Keep all domain keys in one small sealed file, always replaced as a whole.
3. Create and rotate: the new key is safe on disk before anything mentions it.
4. Destroy: first note the intention for good, then write a key file without the key, then note that it is done.
5. After any crash, compare the key file with the manifest and finish what was begun.

### Why

A lost key loses a tenant's data. A key that survives its destruction breaks a promise to a customer. Both come down to the order of a few disk writes.

### Impact

Domains can be created, rotated and destroyed safely, though no file is encrypted yet. It unblocks M08-S9. Red tier: encryption, and it deletes data for good.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S4 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md, sections on keys, domains, the keyring file, manifest edits, destruction and limits (signed, final); docs/development-plan/00-contracts.md A2 to A4, B2, B8 and C6; crates/engine/src/crypt/ (types.rs is complete), manifest/, state.rs, fileheader.rs, folder.rs; crates/env/src/real/secret.rs; crates/engine/tests/crash_manifest.rs as a pattern.

Goal: Keep one random key per domain in one small sealed file. No crash loses a live key, and no crash or old file brings a destroyed one back.

Files:
  - Change crates/engine/src/crypt/keyring.rs, crates/engine/src/crypt/provider.rs, crates/engine/src/crypt/domain.rs
  - Add crates/engine/tests/crash_keyring.rs, crates/engine/tests/it_keys.rs, crates/engine/tests/golden_keyring.rs, crates/engine/golden/v1/keyring.bin
  - Add fuzz/corpus/keyring_file/

Build:
1. provider.rs: LocalKeyProvider with from_bytes([u8; 32], env.rng) and from_source(env, source) through read_secret. Accept 64 hex digits with an optional line end, or exactly 32 bytes. Anything else, and a key of zeros, is InvalidArgument naming the source, never the content. Refuse it when a file of at most 4,096 bytes in the root or in keys/ holds the same key. An unwrap that fails is InvalidArgument("the master key does not open this keyring"). Wipe buffers with Zeroizing.
2. keyring.rs, load(env, provider): header, wrapped ring key, body. If the first copy of the body is damaged, use the second and warn; both damaged is Corrupt { what: "keyring" }. A missing file is NotFound { what: "keyring" }. Check every length and count before use; ids rise; names are 1 to 128 bytes of UTF-8 without control characters. Hold a BudgetLine::Process reservation for the file and for the keys in memory. If it does not unwrap and encryption.previous_master_key_source is set, try that one, then save at once under the new master key.
3. save(next): a fresh ring key and salt from env.rng, generation plus one. Seal the body with frame_block and a small private Sealer over FileKey (nonce 1, place 0 and 0); seal.rs is built at the same time as this slice. Write keys/keyring.tmp (remove a left-over one first), sync, open the old file, rename over it, sync_dir(keys). Then write zeros over the old file through its open handle and sync; a failure there is only a warning. A body over the block limit is InvalidArgument.
   DiskFull before the rename changes nothing. If the rename or the folder sync fails, nobody knows which file is current: later changes return SyncFailed until reopened, and reads go on.
4. The ring in memory is an Arc<Ring> behind a mutex held only to clone or swap it, so sealing never waits for the disk. Implement KeySource on it. domain_of: domain 1 for a table without a domain column; the I32 itself for engine tables below id 1,000; otherwise the value as text (integers in decimal, uuid in lower case with hyphens), looked up by name. A name whose tag is among the destroyed ones is KeyDestroyed; an unknown one NotFound "domain".
5. domain.rs, Domains { ring, manifest, provider, env }: open, create, destroy, rotate, list. One change runs at a time. The Engine methods of B8 call these. Switch off: NotSupported("experimental.encryption"). No ring: InvalidArgument("this database is not encrypted").
6. Domains::open(state): with no key in the manifest and encryption.enabled, set up keyring and domain 1 if the database is empty (no schema, no segment, so no row either), else InvalidArgument("encryption can only be turned on for a new database"). Otherwise compare both sides:
   - live in the ring, unknown to the manifest (a create cut off, or a restored folder): apply KeyEdit::Created.
   - in the manifest, not in the ring, no sign of destruction: Corrupt "keyring", and a log line with the number of missing domains and the first id. Never go on without them.
   - destroyed or destruction started on either side: finish the destruction on both.
7. create(name): AlreadyExists "domain" or "destroyed domain"; InvalidArgument at encryption.max_domains. The id is one above the highest on either side. Save the ring, apply Created, return.
8. rotate(id): a new key version, ring first, then the edit. Old versions stay, because old files and backups need them.
9. destroy(id): domain 1 is InvalidArgument, unknown NotFound, already destroyed Ok. Then: apply DestroyStarted; from here every use returns KeyDestroyed; save the ring with the name's tag and no key; swap the ring, raise generation(); apply Destroyed. Ok only after that. If a step fails (the provider cannot be reached, for example), return the error; the next call or the next open goes on from there. The doc comment repeats the limits.
10. Log lines and errors hold ids and counts, never names or keys.

Tests to write:
- crash_keyring.rs, suite "keyring": random create, rotate and destroy on Sim with every crash fault. Crash after a random number of disk calls, also inside open, up to 5 times. Every acknowledged key still opens a block sealed before the crash. A domain whose destruction was acknowledged, or whose DestroyStarted is on disk, never gives a key again. An unacknowledged create may appear.
- it_keys.rs (integration): first body copy damaged; both damaged; wrong master key; change of master key; a provider that fails inside destroy, then works; disk full in create; an older keyring put back after a destroy (the domain stays destroyed); a newer keyring with an older manifest; a missing keyring; every refused name.
- golden_keyring.rs (golden): keyring.bin with fixed random bytes and a fixed master key.
- unit: Debug and error text hold no key bytes and no names; the document's wrapped key vector.

Check: `cargo xtask check engine --sim keyring --fuzz keyring_file`

Do not build: sealing of files (M08-S5, M08-S9), outside key managers (the owner decides, spec 8.1), backup of the keyring (M14).

Done when: 200 crash seeds lose no acknowledged key and revive no destroyed one, and a test reaches each crash step of the document (list them in M08-S4.md).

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

## M08-S5 Seal blocks, pages, log records and spill files

- **Kind:** Build
- **Category:** Encryption
- **Stage:** 4
- **Runs after:** M08-S3

### Files

- Change: `crates/engine/src/crypt/seal.rs`
- Change: `crates/engine/src/crypt/spillseal.rs`
- Change: `crates/engine/src/compaction/domain_partition.rs`
- Change: `crates/engine/src/log/record.rs`
- Change: `crates/engine/src/log/writer.rs`
- Change: `crates/engine/src/log/reader.rs`
- Change: `crates/engine/benches/seal.rs`
- Change: `crates/engine/benches/log_append.rs`
- Add: `crates/engine/tests/prop_seal.rs`
- Add: `crates/engine/tests/it_seal_vectors.rs`
- Add: `crates/engine/tests/crash_sealed_log.rs`
- Add: `crates/engine/tests/golden_sealed_log.rs`
- Add: `crates/engine/golden/v1/sealed-log.bin`
- Add: `fuzz/corpus/spill_file/`

### How

1. Derive one key per file and domain, and count nonces upwards inside the file.
2. Bind every sealed block to its file and its place, so that a moved block does not open.
3. Seal log records with the same scheme, under the record's own number.
4. Write temporary files under a key that exists only in memory.
5. Walk sorted rows and say when the tenant changes or is gone.

### Why

These few functions are the only code that turns readable bytes into sealed ones. Keeping them in one place, tested against vectors made by another program, is what makes them checkable.

### Impact

Log records and spill files can be encrypted, and segments have what they need. It unblocks M08-S9. Red tier: encryption and on-disk bytes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S5 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md, sections on keys, nonces, place, log records, spill files and test vectors (signed, final); docs/format.md, sections on sealing and long values; docs/storage.md, section on the log; docs/development-plan/00-contracts.md A2 to A4, B3, B4, B6, B8 and C6; crates/engine/src/crypt/types.rs (complete), crates/engine/src/log/, compaction/partition.rs, fileheader.rs; crates/format/src/block.rs, header.rs, writer.rs, reader.rs and longvalue.rs; crates/engine/tests/crash_log.rs.

Goal: Seal and open blocks, pages, log records and spill files exactly as the document says. A nonce never repeats under a key, and a block opens only in its own file and place.

Files:
  - Change crates/engine/src/crypt/seal.rs, crates/engine/src/crypt/spillseal.rs, crates/engine/src/compaction/domain_partition.rs
  - Change crates/engine/src/log/record.rs, crates/engine/src/log/writer.rs, crates/engine/src/log/reader.rs
  - Change crates/engine/benches/seal.rs, crates/engine/benches/log_append.rs
  - Add crates/engine/tests/prop_seal.rs, crates/engine/tests/it_seal_vectors.rs, crates/engine/tests/crash_sealed_log.rs, crates/engine/tests/golden_sealed_log.rs, crates/engine/golden/v1/sealed-log.bin
  - Add fuzz/corpus/spill_file/

Build:
1. seal.rs, FileKeys::new(source: Arc<dyn KeySource>, info: FileInfo). It holds one AtomicU64 nonce counter for the whole file, starting at 1, and the last 4 derived keys. Before a cached key is used, compare generation(); when it changed, drop the cache and ask again, so a destroyed key stops at once.
2. FileKeys::sealer(domain) -> Result<FileSealer>, with the domain's current key. FileSealer implements format's Sealer. next_nonce takes the counter and never gives a number back, also when the block is thrown away. FileSealer::place(offset) must be called before each BlockWriter::finish or frame_block; sealing without it is InvalidArgument.
3. The writer in crates/format seals the long value blocks of one data block in file order. So in seal() read the kind at byte 10 of the additional data. Kind 2: inner = running sum of the stored sizes (64 + body + 16) since place(). Other kinds: inner = 0. Append unit and inner to the additional data in a fixed 80-byte array.
4. FileKeys::opener(unit, inner) -> PlacedOpener, implementing Opener. For a long value of several chunks inner moves on by each chunk's stored size. A tag that does not fit is Corrupt { what: "sealed data" } with an empty file; the caller adds the place. KeyDestroyed and NotFound pass through. On any error the body is cleared.
5. seal_schema and open_schema for manifest edit 67.
6. Log. LogWriter::start_with(env, settings, budget, begin, keys: Option<Arc<dyn KeySource>>); start() calls it with None, and LogReader::open does the same with open_with(env, from, keys). A record with a domain and rows is sealed inside append_all: under the queue mutex, because the nonce is the record's number. First check the space including tags, then derive the keys of all its records, then number and seal them, so nothing can fail after a nonce was used. Set the sealed flag and key id, make the header final, seal with that header (checksum zero) as additional data, then compute the checksum. After rotate() the queue uses the new file's FileKeys.
7. LogReader::next() returns a sealed record as it is. unseal(&mut rec) -> Result<Unsealed>, for the record last returned: Plain, or Destroyed(domain) with an empty payload. A tag that does not fit behind a good checksum is Corrupt with file and offset. It is never a torn tail. A record with rows that is not sealed although keys were given is Corrupt.
8. spillseal.rs: SpillKeys::new(env) makes a random 32-byte key that is never written. SpillWriter::create(env, keys: Option<&SpillKeys>, budget), write(bytes), finish() -> SpillFile; SpillFile::read_chunk(n, out) and an iterator. Chunks hold up to 64 KB with frame and tag and start on 4,096. Without keys they are framed and checksummed only. One buffer per writer under BudgetLine::Query. Dropping a SpillFile removes it. Disk full is DiskFull, and the file is removed.
9. domain_partition.rs: DomainPartition implements Partition: true only for equal domains. DomainWalk::step(schema, key) -> Result<Walk>, Walk { Same, Enter(DomainId), Destroyed }, for keys in sorted order. Remember the encoded bytes of the last first column: a key that starts with them has the same domain, because those bytes end themselves. Ask domain_of only when they change, or when the table or generation() changes.
10. benches/seal.rs, group seal_block: seal and open of 4 KB and 64 KB, and one key derivation. Add a sealed variant to log_append.

Tests to write:
Keys come from a small KeySource in the test files, because M08-S4 is built at the same time.
- it_seal_vectors.rs: every vector of the document, byte for byte, sealed and opened.
- prop_seal.rs (property): blocks from BlockWriter with long values of 1 to 3 chunks read back through BlockReader. Moving a block to another offset, file id, purpose or domain, swapping two long values of one block, or flipping any bit is an error and returns no plaintext. Over 10,000 seals in several threads no (key, nonce) pair repeats, also with failed and repeated finish calls.
- prop_seal.rs: spill files round-trip, sealed and not; DomainWalk agrees with asking for every row.
- crash_sealed_log.rs, suite "sealed_log": the test of crash_log.rs with records of 3 domains. After the crash every acknowledged record opens and is unchanged. When one domain is destroyed, its records say Destroyed and all others open.
- golden_sealed_log.rs (golden): sealed-log.bin with fixed keys and salt.
- unit: seal without place(); a key destroyed between two seals; an unsealed record under keys.

Check: `cargo xtask check engine --sim sealed_log --fuzz spill_file,log_record,log_file`

Hot path: `cargo xtask bench log_append`, before and after without encryption, then `cargo xtask bench seal_block`.

Do not build: the keyring (M08-S4), sealing of segments and the engine's use of all this (M08-S9), sort runs of queries (M11).

Done when: all vectors match, no moved or changed block opens, and unencrypted log bytes are the same as before (golden_log.rs passes unchanged).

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

## M08-S6 Idempotency keys and conditional writes

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M08-S3

### Files

- Change: `crates/engine/src/commit/idempotency.rs`
- Change: `crates/engine/src/commit/conditions.rs`
- Add: `crates/engine/tests/it_retries.rs`
- Add: `crates/engine/tests/it_conditions.rs`
- Add: `crates/engine/tests/crash_retries.rs`

### How

1. Compute a digest of the writes while they pass by.
2. Store the client's key and the digest as one more row of the same commit.
3. When the key comes again, give back the first result and write nothing.
4. Check conditions before the commit lock, and under the lock only look at what changed since. Conditions the product sets itself need no switch.
5. Remove old keys slowly in the background, but never on a branch that a live branch comes from: that would block its fast-forward.

### Why

After a lost connection a client cannot know whether its commit went through. Without this it must choose between losing a write and making it twice.

### Impact

A repeated commit has no second effect, also across a crash, and a commit can depend on the state of rows. This is the feature "Safe retries" of the spec. Red tier: it decides whether a commit is applied.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S6 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md, sections on the tables and on request digests (signed, final); docs/development-plan/00-contracts.md A2 to A4, B4, B5, B8 and B22; DATABASE_SPEC.md 5, row "Safe retries"; crates/engine/src/commit/, systables.rs, bulk.rs, snapshot.rs; crates/engine/src/crypt/types.rs (Digester); crates/engine/tests/crash_recovery.rs as a pattern.

Goal: A commit sent twice with the same key takes effect once, even when the server crashed between the two. A commit can also name conditions that must hold when it is applied.

Files:
  - Change crates/engine/src/commit/idempotency.rs, crates/engine/src/commit/conditions.rs
  - Add crates/engine/tests/it_retries.rs, crates/engine/tests/it_conditions.rs, crates/engine/tests/crash_retries.rs

Build:
1. idempotency.rs, tap(): Some only when the request has a key; it calls systables::ensure for table 15. see() feeds a Digester with the operation (u8), table (u32) and every value: type tag, length as u64, bytes; floats by their bits. The order of the writes counts. Snapshot, conditions, reads and actor do not, because a retry may differ there. Use keys.digester() in an encrypted database, plain SHA-256 otherwise.
2. finish(): keep the first 16 bytes as Prepared.digest, and add one Put to table 15: (branch, key, digest, started_micros). The branch is part of the key, so the same key on two branches is two requests, and inherited rows do no harm. The row is in the commit's own log record, so both exist or neither.
3. prepare(): read the row for (branch, key) at Prepared.snapshot into Prepared.idem_row, with its sequence number.
4. check(), the first stage under the lock: newest_since(table 15, key, snapshot.seq()) finds a version that came later, visible or not, and it wins over idem_row; a delete means no row. No row, or started_micros - row.started above retries.keep_hours: Continue, and the new row replaces the old one. Same digest: AlreadyDone(CommitInfo { seq: the row's sequence number, replayed: true }). Another digest: InvalidArgument("the idempotency key was used for other writes"). path.rs then waits until that sequence number is durable, so a replay never answers before the original is safe. If the original's sync fails, so does the replay.
5. A refused commit (conflict, condition, disk full) stores nothing, and the same key may be tried again. Say so in the doc comment, and that a key must be new for each request, best a random UUID.
6. A request with a key and no writes is still a commit.
7. conditions.rs, prepare(): conditions (set by the product) and client_conditions are judged alike, as one list of at most 1,000, else InvalidArgument. Check table, number and types of the key values. Read each row at the snapshot, no columns, and keep whether it exists and its sequence number.
8. conditions.rs, check(): for each condition newest_since(table, key, snapshot.seq()) replaces what prepare saw, where a delete means absent. RowExists: there is a row. RowAbsent: there is none. RowUnchangedSince: there is a row and its sequence number is at most seq; a missing row fails, because its delete may already be compacted away. A seq above the last commit is InvalidArgument. The first condition that fails gives Conflict { why: "condition failed" }. Conditions look at the state before this commit, also for keys it writes. A commit with only conditions checks them and returns the visible sequence number.
9. Under the commit lock call nothing but newest_since. A request on cold data adds nothing to commit_lock_reads_total; test it.
10. sweep_task(): only with experimental.safe_retries on. Every retries.sweep_minutes it walks table 15 for MAIN and each branch that committed with a key since open, 1,024 rows per step, and deletes expired rows in commits of at most 1,000 deletes. It skips a branch while View::has_live_children(branch) is true, and asks again before each commit: its commit would count as a move of that branch, and a later fast-forward would be a Conflict (B7). The expired keys then wait; that costs only space, since check() ignores them. Say so in the doc comment. The commits carry the walk's snapshot, so a key used again meanwhile is a conflict and stays. The task holds a Weak<Engine>, skips a round when the disk is low, and stops with the engine.
11. With experimental.safe_retries off, a key or client_conditions is NotSupported("experimental.safe_retries"). conditions always work: the product's own checks rest on them, such as that of a table's catalog row. The list alone says who set a condition.

Tests to write:
- it_retries.rs (integration, Sim without faults): a replay returns the same seq and replayed = true and changes nothing; other writes, another order or value are refused; of 8 tasks that send one request at once exactly one is no replay; a replay of an overwritten commit; a failed condition, then the same key again; expiry one microsecond before and after the limit; a clock that goes back; replay after a flush, compaction and a restart; bulk commits; the sweep removes expired rows only. If Engine::create_branch exists in your tree (M07), also the same key on two branches, and a sweep that leaves the parent of a live branch alone (also in M09-S1).
- it_conditions.rs: every condition on a row that exists, never existed, was deleted, was deleted and written again; a change between prepare and the lock (two tasks on Sim); conditions on keys the commit writes itself; 1,001 conditions; both lists with the switch on and off.
- crash_retries.rs, suite "retries": clients add 1 to counters through read, commit with snapshot and key. After a crash every client repeats all unacknowledged requests and a third of the acknowledged ones. Up to 5 crashes. A request that conflicted reads again and uses a new key. At the end each counter equals the number of keys answered with Ok.

Check: `cargo xtask check engine --sim retries`

Hot path: `cargo xtask bench engine_commit`, before and after. Commits without a key must not become slower.

Do not build: SQL syntax for keys (M12), keys for schema changes, the audit rows (M08-S7).

Done when: 200 crash seeds show exactly one effect per key, and no condition is judged on data older than the commit lock.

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

## M08-S7 Actor and run on every commit

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M08-S3

### Files

- Change: `crates/engine/src/commit/audit.rs`
- Add: `crates/engine/tests/it_audit.rs`
- Add: `crates/engine/tests/crash_audit.rs`

### How

1. Accept an actor and a run name with a commit, both short.
2. For each changed row, add a small row that names the table, the key and the operation.
3. Add one row for the commit itself, found by its run.
4. Write all of them in the same commit, so the record can never disagree with the data.
5. List every change of one run, in order, without loading it all into memory.

### Why

When an agent has done something wrong, the first question is what exactly it changed. Row versions alone cannot answer that, because compaction removes old ones.

### Impact

Every change made by one run can be listed, also after compaction and restarts. This is the feature "Audit trail" of the spec. A commit without an actor writes nothing extra. Amber tier: it adds rows to commits but changes no rule of durability. Read how tenant keys end up in the tenant's own domain.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S7 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md, sections on the tables and leaks (signed, final); docs/development-plan/00-contracts.md A2 to A4, B1, B5, B8 and C6; DATABASE_SPEC.md 5, row "Audit trail"; crates/engine/src/commit/stages.rs and path.rs (from M08-S3), systables.rs, bulk.rs, snapshot.rs (visible_rows), scan.rs (Scan::from_fn); crates/base/src/keyenc.rs.

Goal: Record who changed what, in the same commit as the change, and list every change of one run.

Files:
  - Change crates/engine/src/commit/audit.rs
  - Add crates/engine/tests/it_audit.rs, crates/engine/tests/crash_audit.rs

Build:
1. Checks: actor 1 to 128 bytes, run absent or 1 to 128 bytes, no control characters; otherwise InvalidArgument that names the field, not its content. Without an actor tap() returns None, and the commit costs nothing extra. A run without an actor cannot be expressed. With an actor tap() calls systables::ensure for tables 17 and 18.
2. Token, 16 bytes as Uuid: started_micros as i64 with its sign bit flipped, big-endian; then 4 random bytes made once per open from env.rng; then a u32 counter. So tokens of one process never repeat and sort by start time. When the counter wraps, draw new random bytes.
3. see(op): for every write of a table outside 15 to 19 add one Put to table 18: (domain, run or empty text, token, number from 0, table, op, row key). Row key is the encode_key bytes of the row's key, with that table's key_desc. domain is the domain of the changed row, 0 without encryption. So a tenant's row keys lie in the tenant's own domain and go when its key is destroyed. Writes to catalog tables count too, since a schema change is a change.
4. finish(): add one Put to table 17: (run or empty text, token, actor, started_micros, number of changes, domains). domains is the sorted list of domain ids as u32 little-endian; above 1,000 ids it is empty and means "look in all".
5. The sequence number is not stored: it is that of the audit rows themselves. Values are not copied either. The doc comment says so, and that after a fast-forward (M07) the target shows these changes under the sequence number of the fast-forward.
6. audit.list_changes = false: write only the row in table 17.
7. The extra rows count towards buffer.max_commit_bytes. When a commit is refused for its size because of them, the message names experimental.audit as well as the setting.
8. Bulk commits: BulkWriter::tag gives the actor before the first row, and each write() passes see(). Memory must not grow with the number of rows; only the set of domains is kept.
9. Engine::changes_by_run(branch, run) -> Result<Scan>. Columns, ids 1 to 6: seq I64, started TimestampTz, table I32, op I16 (0 put, 1 delete), row_key Bytes, actor Text. Take a snapshot of the branch and hold it in the Scan. Walk table 17 for the run with visible_rows, which also gives each row's sequence number. For each commit, for each of its domains, walk table 18 for (domain, run, token), through a function that a unit test can replace. Build batches of at most 1,024 rows through Scan::from_fn, with a BudgetLine::Query reservation. The order is by start time, then by number inside a domain; a caller that needs commit order sorts by seq. Say so.
10. A commit whose changes cannot be listed gives one row with table, op and row_key null: when list_changes was off, and once for each domain whose walk returns KeyDestroyed. A gap must be visible, never silent. If rows are missing against the count in table 17 although no domain is destroyed, return Corrupt { what: "segment" }.
11. A branch shows the changes it inherited from its parent up to the fork, and its own. An empty run name is InvalidArgument. An unknown run is an empty Scan. With experimental.audit off, a request with an actor and changes_by_run are NotSupported("experimental.audit").
12. Metrics and log lines never contain an actor or a run.

Tests to write:
- it_audit.rs (integration, Sim without faults): 20 commits by 3 runs over 3 tables with puts, deletes and rows written twice; changes_by_run equals a list kept by the test. The same after overwriting all rows, a flush, compaction and a restart. A bulk commit of 50,000 rows with a small budget. A commit that repeats an idempotency key writes no second audit row (skip with a message while M08-S6 is not merged). Actor and run of 128 and 129 bytes, empty, with a line break, with 4-byte characters. A run name that is the start of another one. list_changes off. A clock that goes back between commits. A commit without an actor writes no row in tables 17 and 18 and registers no table.
- unit in audit.rs: ops given to see() with domains 2 and 3 land in rows with those domains; when the walk of domain 3 returns KeyDestroyed, the list has all of domain 2 and one null row. Real encryption comes in M08-S9, and M08-S8 tests it.
- crash_audit.rs, suite "audit": clients commit with actors, flushes and compaction run, crash at a random disk call, reopen. For every commit that survived, tables 17 and 18 hold exactly its changes, and no audit row belongs to a commit that did not survive.

Check: `cargo xtask check engine --sim audit`

Hot path: `cargo xtask bench engine_commit`, before and after, without an actor. Then once with an actor, for information.

Do not build: SQL functions for this list (M16 may add a view), removal of old audit rows, export of the audit log (spec 8.1 lists it as possibly paid), protection against an administrator who edits files.

Done when: the list equals the model on every test, and a crash never separates a change from its record.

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

## M08-S9 Encrypt segments, commits and compaction

- **Kind:** Build
- **Category:** Encryption
- **Stage:** 5
- **Runs after:** M08-S4, M08-S5

### Files

- Change: `crates/engine/src/engine.rs`
- Change: `crates/engine/src/snapshot.rs`
- Change: `crates/engine/src/state.rs`
- Change: `crates/engine/src/recover.rs`
- Change: `crates/engine/src/flush.rs`
- Change: `crates/engine/src/bulk.rs`
- Change: `crates/engine/src/read.rs`
- Change: `crates/engine/src/filter.rs`
- Change: `crates/engine/src/index/top.rs`
- Change: `crates/engine/src/buffer/table.rs`
- Change: `crates/engine/src/segment/writer.rs`
- Change: `crates/engine/src/segment/reader.rs`
- Change: `crates/engine/src/compaction/merge.rs`
- Change: `crates/engine/src/compaction/picker.rs`
- Change: `crates/engine/src/commit/path.rs`
- Change: `crates/engine/src/stats.rs`
- Change: `crates/engine/benches/seal.rs`
- Add: `crates/engine/tests/it_sealed.rs`
- Add: `crates/engine/tests/model_sealed.rs`
- Add: `crates/engine/tests/crash_sealed.rs`
- Add: `crates/engine/tests/mem_sealed.rs`
- Add: `crates/engine/tests/golden_sealed_segment.rs`
- Add: `crates/engine/golden/v1/sealed.seg`

### How

1. Find each row's tenant from its key when it is committed, and write one log record per tenant.
2. Start a new block, index page and filter page whenever the tenant changes.
3. Open every page and block with the key of its tenant, at the place it was read from.
4. Skip the rows of a destroyed tenant in scans, flushes and merges. Refuse a read that asks for them.
5. Turn encryption on only now, when every file is covered.

### Why

Keys and sealing exist, but nothing uses them yet. Encryption that covers most files is no encryption.

### Impact

A database created with `encryption.enabled = true` seals all rows in every file, and compaction drops the data of destroyed tenants. It unblocks M08-S8. Red tier: encryption, recovery and deletion.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S9 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md (signed, final); docs/storage.md, sections on order, segments, log and recovery; docs/development-plan/00-contracts.md A2 to A4, B2 to B6, B8, B25.8 and C6; all of crates/engine/src/crypt/, segment/, index/, buffer/table.rs, compaction/, log/, commit/path.rs, flush.rs, bulk.rs, read.rs, filter.rs, recover.rs and engine.rs.

Goal: In an encrypted database every row reaches every file sealed under its own domain's key. An unencrypted database writes the same bytes as before.

Files:
  - Change crates/engine/src/engine.rs, crates/engine/src/snapshot.rs, crates/engine/src/state.rs, crates/engine/src/recover.rs, crates/engine/src/flush.rs, crates/engine/src/bulk.rs, crates/engine/src/read.rs, crates/engine/src/filter.rs, crates/engine/src/stats.rs
  - Change crates/engine/src/index/top.rs, crates/engine/src/buffer/table.rs, crates/engine/src/segment/writer.rs, crates/engine/src/segment/reader.rs, crates/engine/src/compaction/merge.rs, crates/engine/src/compaction/picker.rs, crates/engine/src/commit/path.rs, crates/engine/benches/seal.rs
  - Add crates/engine/tests/it_sealed.rs, crates/engine/tests/model_sealed.rs, crates/engine/tests/crash_sealed.rs, crates/engine/tests/mem_sealed.rs, crates/engine/tests/golden_sealed_segment.rs, crates/engine/golden/v1/sealed.seg

Build:
1. engine.rs, recover.rs: remove NotSupported("M08-S9"). Order at open: manifest, Domains::open, unseal the schemas, segments, log. register_schema writes edit 67 when encrypted and keeps the plain schema only in memory. An encrypted database needs experimental.encryption on (NotSupported naming it) and a master key (InvalidArgument naming the setting). Set the engine's keys and pass them to the log, segments, bulk and compaction. Make one SpillKeys per open.
2. path.rs, before the lock: find the domain of every write from its first key value, remembering the last one. Unknown is NotFound "domain", destroyed KeyDestroyed. Sort the writes by domain, keeping their order inside one. Cut the encoded rows where the domain changes and at log.max_record_bytes less 80. All pieces but the last are type 2 records, the last is type 1; each names its domain. ctx.extra rows follow the same rule.
3. segment/writer.rs: create_with(..., keys), and set_domain(domain). On a change: finish the block writer until pending_rows() is 0, then close the index page, filter page and top page. The first index entry of a domain uses its whole first row key, never a separator built with the neighbour's key. Call place(offset) before each finish(). Offsets of pages are known only at the end, so keep page bodies at their real length with their domain, and seal them in finish(). If a key is destroyed meanwhile, finish() returns KeyDestroyed and removes the file; the flush or merge starts again and now skips that domain.
4. segment/reader.rs, filter.rs, read.rs: open every page and block with opener(its offset, 0), long values with opener(data block offset, reference offset). In an encrypted database an unsealed page of a sealed kind is Corrupt { what: "sealed data" }. The cache keeps bytes as they are on disk, so a destroyed domain leaves nothing readable there; opening goes into a scratch buffer under BudgetLine::Query.
5. index/top.rs: store the domain of each entry. A top page of a destroyed domain gives no entries. A lookup whose nearest entry has another domain than the key ends as "not here". A segment's lower bound is its first readable separator; an upper bound that cannot be read counts as open. picker.rs treats an unknown bound as wider, never narrower. A segment in which nothing is readable becomes a compaction job without output.
6. Row sources skip destroyed domains by themselves, so every walk above them is right: scans, merges, visible_rows, M07's fast-forward. TableIter (buffer/table.rs) uses DomainWalk and seeks past the run, or in front of it in a Backward scan. SegmentIter leaves out the pages. Count skipped runs in crypt_skipped_runs_total. A domain destroyed during a walk is skipped from the next page on.
7. flush.rs, merge.rs, bulk.rs: use DomainWalk and DomainPartition; Enter calls set_domain. When a flush has no rows left, apply only the LogStart edit. A missing key without a destruction stops the job and keeps its inputs: never drop rows on doubt. bulk.rs writes its sort runs through SpillWriter.
8. snapshot.rs: get and get_many ask for the key's domain first: destroyed is KeyDestroyed, an unknown name is no row. A scan whose range fixes the first key column to a destroyed domain is KeyDestroyed. Any other scan leaves such rows out.
9. recover.rs: unseal each record. Destroyed: skip its rows, keep its sequence number. Everything else as before.
10. stats.rs: number of live and destroyed domains. No names.
11. benches/seal.rs: groups sealed_get and sealed_commit, the same work as engine_get and engine_commit in an encrypted database.

Tests to write:
- model_sealed.rs (model): 4 domains and an ordinary table, puts, deletes, old snapshots, flush, compaction, bulk commits, reopen, against a BTreeMap. Now and then destroy a domain: its keys give KeyDestroyed, wide scans equal the model without it, and after full compaction the segments hold no block of it.
- crash_sealed.rs, suite "sealed": commits over several domains with flush, compaction and rotation, crash, reopen up to 5 times. Acknowledged commits are complete in all domains.
- it_sealed.rs: every block and page holds one domain and is sealed, checked by reading open headers. Two blocks of one file swapped, a block of another file, and an unsealed copy are Corrupt with file and offset. Switch off, wrong key and no key refuse to open. Rotation: old and new files read. An unknown tenant is refused. Destroy during a flush and during a merge.
- mem_sealed.rs (memory): flush and merge of 5,000 domains with 3 rows each stay inside the reservations plus 256 KB.
- golden_sealed_segment.rs (golden): sealed.seg with fixed keys. golden_segment.rs passes unchanged.

Check: `cargo xtask check engine --sim sealed --fuzz segment_file,index_page,log_file`, then `cargo xtask sim recovery --seeds 1000`

Hot path: `cargo xtask bench engine_get` and `cargo xtask bench engine_commit`, before and after, without encryption. Then sealed_get and sealed_commit.

Do not build: a cache of decrypted pages, pages shared by tenants, SQL syntax for domains, backups (M14).

Done when: model and crash suites pass, no page mixes domains, and unencrypted golden files are unchanged.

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

## M08-S8 Hunt for leaks and prove deletion

- **Kind:** Build
- **Category:** Tests
- **Stage:** 6
- **Runs after:** M08-S6, M08-S7, M08-S9

### Files

- Add: `crates/engine/tests/support/markers.rs`
- Add: `crates/engine/tests/leak_encryption.rs`
- Add: `crates/engine/tests/it_destroy.rs`
- Add: `crates/engine/tests/crash_destroy.rs`
- Add: `crates/engine/examples/tenants.rs`
- Change: `crates/engine/benches/tenant_size.rs`
- Add: `docs/encryption-costs.md`

### How

1. Write rows full of random marker bytes through every feature of the engine.
2. Search every byte of every file, every error and every log line for any piece of a marker.
3. Run the same search on an unencrypted database, where it must find them. That proves the search works.
4. Destroy a tenant, then try to read it from the folder, old copies and a backup without keys.
5. Measure what encryption costs for small tenants, and write it down.

### Why

One forgotten file undoes all the others. A search for known bytes finds the leak that nobody thought of.

### Impact

The claims of `docs/encryption.md` are backed by tests that would fail if one broke. This completes the feature "Per-tenant deletion" of the spec inside the engine and unblocks M09; M14-S5 repeats it for backups. Amber tier: tests and an example only, but read the list of what the search covers.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M08-S8 of docs/development-plan/M08-encryption-retries-audit.md.

Read first: docs/encryption.md, above all the leak table, destruction and limits (signed, final); docs/development-plan/00-contracts.md A4, B5, B8 and C6; DATABASE_SPEC.md 4 and 6.6; crates/engine/src/crypt/, engine.rs, bulk.rs and commit/; crates/engine/examples/folder.rs; crates/testkit/src/seeds.rs and model.rs; docs/testing.md.

Goal: Prove by search that no plaintext of an encrypted database reaches a file, an error or a log line, and that a destroyed tenant cannot be read from anything that is left.

Files:
  - Add crates/engine/tests/support/markers.rs, crates/engine/tests/leak_encryption.rs, crates/engine/tests/it_destroy.rs, crates/engine/tests/crash_destroy.rs
  - Add crates/engine/examples/tenants.rs
  - Change crates/engine/benches/tenant_size.rs
  - Add docs/encryption-costs.md

Build:
1. support/markers.rs: markers are 32 random bytes from the seed, a new one for each value, used as Bytes and, as 64 hex digits, as Text. An index holds every 8-byte window of every marker (raw, hex, and the encode_key form). search(bytes) slides over the input and returns the first hit with its marker's origin: table, column, row. Eight bytes also catch cut keys and 16-byte min and max values, and a chance hit is so rare that one hit is a failure.
2. A workload that sends markers through everything: key columns, short and long text, a 3 MB value, few distinct values (dictionary), long similar texts in cold blocks (trained dictionary), a column's missing value, tenant names, actor and run names, idempotency keys, deletes, conditions, a bulk commit that spills, a second branch if Engine::create_branch exists in your tree, a key rotation, flushes, compaction to the last level, log rotation, a manifest rewrite, a crash, a recovery. Encrypted with domain 1 and three tenants.
3. Because removed files are gone at the end, search during the run too: a Disk wrapper in the test file passes every write_at through search() before it goes on. At the end also read every file of the folder.
4. Control: the same workload without encryption must find markers in at least one log file, one data block, one index page, one spill file and the manifest. If one place shows none, the search is blind there. Change the workload, not the test's demand.
5. Texts: a small tracing Subscriber written in the test file collects every event and field. Collect Display and Debug of every error from a list of failing calls: wrong types, null, key too long, conflict, condition, reused idempotency key, unknown tenant, damaged block, wrong master key; and the names from metrics::snapshot(). Markers, tenant names and key bytes appear in none.
6. Structure check: walk all files and read open headers. Every block of kinds 1, 2, 16, 17, 18, 48 and 49 and every log record with rows has the sealed flag. List each other kind that was met, with the reason of the document. An unknown kind fails the test.
7. examples/tenants.rs: `make <dir> <keyfile>` (tenants alice, bob and carol, 2,000 rows each, every row with the text SECRET-<tenant>-<n> and 100 random letters; the first half is flushed to a segment, the second stays in the log; prints counts), `read <dir> <keyfile>` (rows per tenant, or its error), `destroy <dir> <keyfile> <tenant>`, `retry <dir> <keyfile>` (commits with a fixed idempotency key, prints seq and replayed), `runs <dir> <keyfile> <run>` (changes_by_run). `make-plain <dir>` is the same without encryption. Further arguments are settings.
8. benches/tenant_size.rs, group tenant_size: the same 200,000 rows of chat-like text split into 1, 100, 1,000 and 10,000 tenants, in one table without encryption, with one domain, and with one domain per tenant, all fully compacted. Print bytes on disk, bytes per tenant, blocks, pages, top index memory and load time.
9. docs/encryption-costs.md, under 120 lines: the table from 8 with machine, commit and command; seal_block, sealed_get and sealed_commit beside their unencrypted versions; how small a tenant may be before its pages outweigh its data, computed from these numbers; the advice to group small tenants, with its price: they can only be deleted together. State that these are laptop numbers, not gate results. Never fill in a number you did not measure.

Tests to write:
- leak_encryption.rs: items 1 to 6, over 20 seeds.
- it_destroy.rs (integration): after destroy_domain get and a scan inside the tenant are KeyDestroyed, wide scans hold every other row, a write is refused, create_domain with the name is AlreadyExists, the audit list shows its null row. The same after a restart and after full compaction, when no block of the tenant is left. A copy of the folder taken before, without keys/, does not open. The copy with today's keyring opens, and the tenant is KeyDestroyed there too. The copy with its own old keyring still opens the tenant: assert it, with a comment that this is the documented limit.
- it_destroy.rs: a recording Rng collects every 32-byte draw. None of them stands in any file, except the salt of the wrapped key at its place in the keyring. Today's keyring does not open with the ring key of the one before.
- crash_destroy.rs, suite "destroy": commits, flushes, compaction and destroy_domain at once, crash at any disk call, reopen. A tenant is either complete, or destroyed for good. Once KeyDestroyed was returned, it never comes back. Other tenants lose nothing.

Check: `cargo xtask check engine --sim destroy --fuzz keyring_file,spill_file`, then `cargo xtask sim destroy --seeds 2000`

Then run `cargo xtask bench tenant_size` once for docs/encryption-costs.md.

Do not build: fixes in other files. If a test finds a leak, keep the failing test, stop, and report the place and the slice that owns it. Do not build backups (M14) or a review of the cryptography, which is a person's work.

Done when: the control finds markers in all five places, the encrypted run finds none, and every row of the leak table is covered by a named test (list them in M08-S8.md).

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

After every slice has merged, the owner does these by hand, from the repository root. The example program is `crates/engine/examples/tenants.rs`. Make a master key first: `openssl rand -hex 32 > /tmp/master.key && chmod 600 /tmp/master.key`.

- **All tests:** `cargo xtask check engine --sim destroy --fuzz keyring_file,spill_file`, then `cargo xtask sim keyring --seeds 5000` and `cargo xtask sim retries --seeds 5000`. All pass. Read the list of skipped tests.
- **Search the files yourself:** `cargo run -p engine --example tenants -- make-plain /tmp/plain`, then `grep -rac SECRET /tmp/plain`. At least one file shows a number above 0. Now `cargo run -p engine --example tenants -- make /tmp/sealed /tmp/master.key` and `grep -rac SECRET /tmp/sealed`. Every file shows 0. Also try `grep -ra alice /tmp/sealed`: it prints nothing.
- **Delete a tenant:** `cp -R /tmp/sealed /tmp/copy`, then `cargo run -p engine --example tenants -- destroy /tmp/sealed /tmp/master.key bob` and `cargo run -p engine --example tenants -- read /tmp/sealed /tmp/master.key`. Alice and Carol have 2,000 rows each. Bob gives a "key destroyed" error.
- **An old copy without its keys:** `rm -r /tmp/copy/keys` and run `read` on `/tmp/copy`. It refuses and says the keyring is missing. Now `cp -R /tmp/sealed/keys /tmp/copy/keys` and run `read` again. Alice and Carol are back, Bob is not. This is what a restored backup looks like.
- **Break it on purpose:** change four bytes of a segment with `printf '\xff\xff\xff\xff' | dd of=/tmp/copy/seg/<file> bs=1 seek=5000 conv=notrunc` (take the name from `ls /tmp/copy/seg`) and run `read`. It must name the file and an offset, and show no rows from that block. Then run `read` on `/tmp/sealed` with another key file. It must say that the master key does not open the keyring.
- **Retry after a restart:** run `cargo run -p engine --example tenants -- retry /tmp/sealed /tmp/master.key` twice. The first run prints `replayed: false`, the second prints the same sequence number and `replayed: true`.
- **Turn the switch off:** run `read` with the extra argument `experimental.encryption=false`. It must refuse to open and name the switch.
- **Read the price:** open `docs/encryption-costs.md`. Decide whether the size for your typical tenant is acceptable. If it is not, talk about it before Gate 2, because the way out changes bytes on disk.
- **The outside review:** if `docs/decisions/M08-S2.md` still has the heading "Open", chase the reviewer. No real data with encryption on before that.
