# M03 · Block format

**Goal:** Fix the bytes of version 1 of the block, get them signed, then build the encodings, the block writer and the block reader. At the end a table's rows go into compressed blocks of about 64 KB and come back exactly, and one row can be read without decoding the rest of its block.<br>
**Phase:** 1, block format and compression benchmark<br>
**Depends on:** M01<br>
**Spec:** sections 6.5, 7, 10, 12 and 13; the fourth rule of Gate 1 (section 9)<br>
**Switches:** none<br>
**Reserved ids:** encoding ids 1 to 63, block kinds 1 to 15; error codes 100 to 399 are shared with M01<br>
**Goes live when:** the owner approves Gate 1 in M04-S6. Nothing is stored for a user before that.

M03-S1 and M03-S2 are documents only. They can start as soon as the repository exists. M03-S11 is listed after M03-S7 because it belongs to the same stage.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M03-S1 | Write docs/format.md | Build | 1 | none |
| M03-S2 | Sign the block layout | Owner | 2 | M03-S1 |
| M03-S3 | Scaffold: format modules, kernels, fuzz targets | Build | 3 | M03-S2, M01-S7 |
| M03-S4 | Integer encodings | Build | 4 | M03-S3 |
| M03-S5 | String encodings | Build | 4 | M03-S3 |
| M03-S6 | Float and decimal encodings | Build | 4 | M03-S3 |
| M03-S7 | Header, checksum, statistics | Build | 4 | M03-S3 |
| M03-S11 | Fast kernels: unpack, delta, filter, key comparison | Build | 4 | M03-S3 |
| M03-S8 | Block writer and encoding picker | Build | 5 | M03-S4, M03-S5, M03-S6, M03-S7, M03-S11 |
| M03-S9 | Block reader | Build | 5 | M03-S4, M03-S5, M03-S6, M03-S7, M03-S11 |
| M03-S10 | Round trips, golden files and the point read cost | Build | 6 | M03-S8, M03-S9 |

## M03-S1 Write docs/format.md

- **Kind:** Build
- **Category:** Design document
- **Stage:** 1
- **Runs after:** none

### Files

- Add: `docs/format.md`

### How

1. Give every header field its offset, size and meaning.
2. Describe one common frame for a column, and one common layout for a batch of packed integers. All encodings are built from these two.
3. Describe each of the 14 encodings on top of them.
4. Say what is sealed, what stays visible, and what a reader does with bytes it does not know.
5. Add worked examples in hex, the rejected alternatives and the open questions.

### Why

These bytes outlive every version of the code. A mistake found here costs an hour. The same mistake found after customers have data costs a migration.

### Impact

Everybody after this builds against one written layout. It unblocks M03-S2. Red tier: on-disk bytes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S1 of docs/development-plan/M03-block-format.md.

Read first: docs/development-plan/00-contracts.md A7, B0, B1, B3, B6, B8, B21 and C1; DATABASE_SPEC.md 4, 6.2 to 6.6, 12, 13 and 15. The FastLanes, ALP, FSST and G-ALP papers, for ideas only.

Goal: Write the exact bytes of block format version 1, so that a stranger could write a second reader from this text alone.

Files:
  - Add docs/format.md

Build (each structure as a table of offset, size, name, meaning):
1. First line: "Status: draft, not signed". Offsets count from the body start (byte 64). Parts start on multiples of 8, gaps are zero. A block decodes from its own bytes and key.
2. Open header, 64 bytes, as B3. Magic: 89 42 4C 4B 0D 0A 1A 0A. Kinds: 1 data, 2 long value. Flags: bit 0 sealed, bit 1 cold. header_len is the body header's size; stored_len is the whole block with open header and seal tag. Magic, version, stored_len and checksum never move later.
3. Body header, 64 bytes, in this order: rows u32, columns u16, batches u16, table u32, schema version u32, lowest and highest seq u64, key columns u16, flags u16, deletes u32, batch key bytes u32, body length u32, 16 reserved. Then 64 bytes per column: id u32, type tag u8, key position u8 (0: none), encoding u16, type parameter u32, offset u32, length u32, nulls u32, long values u32, stat flags u8, min length u8, max length u8, key flags u8 (bit 0: descending), min 16, max 16. Then the batch keys.
4. Type tags count from 1 in the order of ColumnType. Internal columns come first: branch 0xFFFFFFF0 as i32, seq 0xFFFFFFF1 as i64, operation 0xFFFFFFF2 as i16 (0 put, 1 delete). A delete has null in every column outside the key.
5. Rows sort by lookup key: branch u32 big-endian, encode_key of the key columns with their descending flags, inverted seq u64 big-endian. Batch keys: (batches + 1) offsets u32, then bytes. Entry b is shortest_separator(last key of batch b-1, first key of b); entry 0 is empty.
6. Column data: prelude (encoding u16, storage class u8, flags u8 with bit 0 "has nulls", value width u32, rows u32, nulls u32); validity in u64 words if there are nulls; shared length u32, (batches + 1) batch offsets u32, shared part, batches. Classes: 1 bit, 2 i16, 3 i32, 4 i64, 5 i128, 6 f32, 7 f64, 8 variable bytes, 9 fixed width. Map every ColumnType to one.
7. Packed batch: 1,024 unsigned values of T = 16, 32 or 64 bits in S = 1,024 / T lanes. Value i is in lane i mod S, row i div S. Row r fills bits r*w to r*w + w - 1 of its lane; word k of lane l is at (k*S + l) * T/8. Bytes: T u8, w u8 (0 to T), patch count u16, flags u32 (bit 0: an i64 reference follows), 128*w bytes, patch positions u16, then patch values. A patch is the complete value, reference included. A short last batch is padded with its last value (spec 13).
8. Encodings. 1: packed lengths, bytes. 2: the value once, shared. 3: packed batch. 4: packed batch with reference; for i128 a 16-byte reference, differences under 2^64. 5: value l*T + r sits in lane l, row r; one base per lane (the value before row 0), then wrapping deltas as a packed batch with reference. 6: run count, exclusive ends u16, values; no run crosses a batch. 7: bits. 8: at most 4,096 distinct values, ascending, as a shared nested column (1, 9 or 14, nothing deeper), then packed codes. 9: shared symbol table (at most 255 symbols of 1 to 8 bytes, code 255 escapes one byte), packed compressed lengths, codes. 10, 11: packed lengths, raw length u32, one zstd frame; the dictionary of 11 is shared. 12: exponent, factor, packed integers with reference, exceptions; print both power-of-ten tables as bit patterns. 13: cut position and up to 8 left parts shared, packed codes, packed right bits, exceptions. 14: plain values.
9. Long values (class 8, over long_value_limit, never a key) are stored as empty. After the column data: their rows u32, then 24-byte references: offset u64 from the end of the data block, stored length u32, value length u32, chunk count u16, 6 reserved. Chunks of up to 1 MiB follow the data block as kind 2 blocks. Their body header, 32 bytes: value length u32, chunk u16, chunks u16, raw length u32, codec u32 (0 raw, 1 zstd, 2 FSST), column u32, table u32, 8 reserved.
10. Min and max ignore nulls and NaN; NaN sets a flag; zero is -0 in min and +0 in max. Bytes keep 16: min is cut; max is cut and its last byte below FF raised, or left out. None for numeric, json, interval, vectors. Warn: skipping on a non-key column is unsafe while another block can hold an older version (M06).
11. Sealing covers the whole body. Additional data: the open header with stored_len and checksum zero. List what stays visible.
12. Reader order: size, magic, stored_len, checksum, version (VersionTooNew), the rest. Behind a good checksum an unknown kind, flag, encoding or non-zero reserved byte is NotSupported; other impossible values are Corrupt.
13. Limits: 1,603 columns, 65,536 rows, 16 MiB per block, 8 MiB decoded per column batch, keys as MAX_KEY_BYTES, values 1 GiB.
14. Hex examples from a throwaway script, with inputs: open header; encoding 4 on 1,024 i32 values, width 3, no patch; dictionary; one patch; one min/max cut. Sections "What one point read touches" (bytes, 10 columns) and "What would force version 2".
15. Three rejected designs, among them a segment-wide dictionary. Open questions with defaults.

Check: none (documents only)

Do not build: code, or anything outside a block (M05, M06, M08).

Done when: every byte has a name, the sizes add up, and the examples follow from the text.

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

## M03-S2 Sign the block layout

- **Kind:** Owner
- **Category:** Owner decision
- **Stage:** 2
- **Runs after:** M03-S1

### Files

- Change: `docs/format.md`
- Add: `docs/decisions/M03-S2.md`

### How

1. Read `docs/format.md` once from start to end and mark what you do not understand.
2. Tick the header fields the spec demands.
3. Decode one value by hand from the hex example.
4. Answer the open questions, or keep the defaults.
5. Paste the prompt with your answers. It records them and marks the document as signed.

### Why

A signature makes the layout fixed for the eight slices that follow. A person who decodes one example by hand has proof that the text and the bytes agree.

### Impact

The layout is final until Gate 1. Later changes need a new signature. It unblocks M03-S3. Red tier: on-disk bytes.

### Owner checklist

- [ ] Compare the header tables with the table in spec 6.5. Tick all eight: magic and version, checksum, row and column counts with column offsets, encoding id per column, lowest and highest sequence number, domain and key id, min and max per column, reserved space. A good result is eight ticks.
- [ ] Add up the sizes in each header table. The open header, the body header and one column entry must each end at exactly 64 bytes.
- [ ] Look for the product name in the magic bytes and tables. It must not appear.
- [ ] Decode value number 40 of the i32 example by hand. It sits in lane 8, row 1. Run `python3 -c "b=bytes.fromhex('PACKED HEX'); w=3; ref=REFERENCE; print(ref + (int.from_bytes(b[32:36],'little') >> w) % 2**w)"` with the 384 packed bytes and the reference from the document. A good result is the value the document's input list shows at position 40, counted from 0.
- [ ] Do the min and max example by hand: the raised maximum must sort after the original text.
- [ ] Read "What one point read touches". It should be the header, one batch of the key columns, one batch of each wanted column and small shared parts. If it says a whole column or a whole block, ask why. Cold text in zstd is the known exception: one batch of text is decompressed as a whole.
- [ ] Read the list of what stays visible when a block is sealed. Expect sizes, the domain and key numbers, and the time order of blocks. Values, keys, min and max, and dictionaries must not be on it.
- [ ] Read "What would force version 2". New encodings and new block kinds should not be on it.
- [ ] Decide the open questions. The main ones: the largest single value (default 1 GiB, as PostgreSQL), the trained dictionary inside each block (default yes, so a read never needs a second disk round for it), and padding of a short last batch (default yes, spec section 13, measured in M04-S5).
- [ ] Optional but worth its price: ask someone who has built a storage engine or a file format to read the document for two hours. Note their questions.
- [ ] Decide: approve, approve with the changes you list, or send it back to M03-S1.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S2 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md; docs/development-plan/00-contracts.md A10, B3, B21 and C1; DATABASE_SPEC.md 6.5 and 13; docs/decisions/README.md.

Results from the owner (fill in before pasting):
- Header fields of spec 6.5 found, out of 8, and any that is missing: ____
- All three 64-byte tables add up (yes or no): ____
- Value 40 of the i32 example, decoded by hand, and the value in the document: ____
- Min and max example agrees (yes or no): ____
- Anything readable in a sealed block that should not be ("none" if none): ____
- Largest single value (keep 1 GiB, or a number): ____
- Trained dictionary inside each block (keep, or change to what): ____
- Short last batch (keep padding, or change to what): ____
- Other open questions in the document, one answer each ("defaults" to keep all): ____
- Outside reader (name or role, and their points, or "none"): ____
- Changes the owner wants in the text ("none" if none): ____
- Decision (approve, approve with these changes, or send back): ____
- Decided by (GitHub login) and date: ____

Goal: Record the owner's decision on the block layout. If it is approved, make docs/format.md the signed version.

If a blank is empty, stop and ask for it. Never fill one in yourself, and never decode the example in place of the owner.

Files:
  - Change docs/format.md
  - Add docs/decisions/M03-S2.md

Write:
1. If a result is bad (a missing field, a table that does not add up, the two values differ, a leak, or the decision is "send back"), do not sign. Write the decision file with the finding, leave docs/format.md as it is, and tell the owner that M03-S1 has to run again with these points.
2. Otherwise apply exactly the changes listed above to docs/format.md. If a change makes another part of the document wrong (an offset, a limit, a worked example), stop and name the part. Do not repair it silently.
3. Replace the status line with "Status: signed, version 1", the date and the login. Move every answered question from "Open questions" to a section "Decided by the owner", with its answer.
4. Under the status line add the change rule of contracts C1: later changes need a new version or, before Gate 1 only, a new signature.
5. docs/decisions/M03-S2.md in the format of contracts A10: the decision, each answer with its reason if the owner gave one, the hand-decoded value, the outside reader's points and what was done with each, date and login.

Check: none (documents only)

Do not build: any code. Change nothing else, and do not edit files in docs/development-plan/. If an answer contradicts a contract, name the contract section in your final answer.

Done when: the document is signed or clearly not signed, and every filled blank appears in the decision file.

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

## M03-S3 Scaffold: format modules, kernels, fuzz targets

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 3
- **Runs after:** M03-S2, M01-S7

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `crates/format/Cargo.toml`
- Change: `crates/format/src/lib.rs`
- Change: `crates/kernels/Cargo.toml`
- Change: `crates/kernels/src/lib.rs`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Add: `crates/format/src/block.rs`
- Add: `crates/format/src/header.rs`
- Add: `crates/format/src/stats.rs`
- Add: `crates/format/src/longvalue.rs`
- Add: `crates/format/src/writer.rs`
- Add: `crates/format/src/reader.rs`
- Add: `crates/format/src/picker.rs`
- Add: `crates/format/src/fuzz.rs`
- Add: `crates/format/src/encoding/mod.rs`
- Add: `crates/format/src/encoding/column.rs`
- Add: `crates/format/src/encoding/packed.rs`
- Add: `crates/format/src/encoding/patch.rs`
- Add: `crates/format/src/encoding/raw.rs`
- Add: `crates/format/src/encoding/plain.rs`
- Add: `crates/format/src/encoding/constant.rs`
- Add: `crates/format/src/encoding/bitpack.rs`
- Add: `crates/format/src/encoding/frame.rs`
- Add: `crates/format/src/encoding/delta.rs`
- Add: `crates/format/src/encoding/runlen.rs`
- Add: `crates/format/src/encoding/boolean.rs`
- Add: `crates/format/src/encoding/dict.rs`
- Add: `crates/format/src/encoding/fsst.rs`
- Add: `crates/format/src/encoding/zstd.rs`
- Add: `crates/format/src/encoding/alp.rs`
- Add: `crates/format/src/encoding/alprd.rs`
- Add: `crates/format/src/encoding/decimal.rs`
- Add: `crates/format/tests/prop_column.rs`
- Add: `crates/format/tests/fuzz_quick.rs`
- Add: `crates/format/benches/int_encodings.rs`
- Add: `crates/format/benches/string_encodings.rs`
- Add: `crates/format/benches/float_encodings.rs`
- Add: `crates/format/benches/block_decode.rs`
- Add: `crates/format/benches/block_point_read.rs`
- Add: `crates/kernels/src/level.rs`
- Add: `crates/kernels/src/crc/mod.rs`
- Add: `crates/kernels/src/crc/scalar.rs`
- Add: `crates/kernels/src/unpack/mod.rs`
- Add: `crates/kernels/src/unpack/scalar.rs`
- Add: `crates/kernels/src/unpack/x86.rs`
- Add: `crates/kernels/src/unpack/neon.rs`
- Add: `crates/kernels/src/delta/mod.rs`
- Add: `crates/kernels/src/delta/scalar.rs`
- Add: `crates/kernels/src/delta/x86.rs`
- Add: `crates/kernels/src/delta/neon.rs`
- Add: `crates/kernels/src/filter/mod.rs`
- Add: `crates/kernels/src/filter/scalar.rs`
- Add: `crates/kernels/src/filter/x86.rs`
- Add: `crates/kernels/src/filter/neon.rs`
- Add: `crates/kernels/src/keycmp/mod.rs`
- Add: `crates/kernels/src/keycmp/scalar.rs`
- Add: `crates/kernels/src/keycmp/x86.rs`
- Add: `crates/kernels/src/keycmp/neon.rs`
- Add: `crates/kernels/benches/kernels.rs`
- Add: `fuzz/fuzz_targets/decode_ints.rs`
- Add: `fuzz/fuzz_targets/decode_strings.rs`
- Add: `fuzz/fuzz_targets/decode_floats.rs`
- Add: `fuzz/fuzz_targets/block_header.rs`
- Add: `fuzz/fuzz_targets/block_open.rs`
- Add: `fuzz/fuzz_targets/long_value.rs`

### How

1. Create every module with its final signatures, so that the next slices only fill in bodies.
2. Finish the small parts that all encodings share: the column frame, packed integer batches, patches and simple scalar kernels.
3. Finish one encoding, raw, as the pattern to copy.
4. Finish the fuzz functions, so that every decoder is fuzzed from the day it lands.

### Why

Five slices run at the same time next. They can only do that if the parts they share already work and nobody has to edit a shared file.

### Impact

One encoding round-trips, and everything else fails with the id of the slice that will build it. It unblocks M03-S4, M03-S5, M03-S6, M03-S7 and M03-S11. Red tier: the column frame and packed batches are on-disk bytes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S3 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md (signed, final) and docs/decisions/M03-S2.md; docs/development-plan/00-contracts.md A2, A4 to A7, B0, B1, B3, B21, B23 and C2; crates/base/src/types.rs, batch.rs, bitmap.rs, error.rs and keyenc.rs; crates/testkit/src/fuzzrun.rs and generate.rs; crates/base/tests/fuzz_quick.rs; fuzz/Cargo.toml.

Goal: Create every module of the block format and the CPU kernels with final signatures. Finish the small parts that five parallel slices build on next.

Files:
  - Change Cargo.toml, Cargo.lock, crates/format/Cargo.toml, crates/format/src/lib.rs, crates/kernels/Cargo.toml, crates/kernels/src/lib.rs, fuzz/Cargo.toml, fuzz/Cargo.lock
  - Add crates/format/src/block.rs, crates/format/src/header.rs, crates/format/src/stats.rs, crates/format/src/longvalue.rs, crates/format/src/writer.rs, crates/format/src/reader.rs, crates/format/src/picker.rs, crates/format/src/fuzz.rs
  - Add crates/format/src/encoding/mod.rs, crates/format/src/encoding/column.rs, crates/format/src/encoding/packed.rs, crates/format/src/encoding/patch.rs, crates/format/src/encoding/raw.rs, crates/format/src/encoding/plain.rs, crates/format/src/encoding/constant.rs, crates/format/src/encoding/bitpack.rs, crates/format/src/encoding/frame.rs, crates/format/src/encoding/delta.rs, crates/format/src/encoding/runlen.rs, crates/format/src/encoding/boolean.rs, crates/format/src/encoding/dict.rs, crates/format/src/encoding/fsst.rs, crates/format/src/encoding/zstd.rs, crates/format/src/encoding/alp.rs, crates/format/src/encoding/alprd.rs, crates/format/src/encoding/decimal.rs
  - Add crates/format/tests/prop_column.rs, crates/format/tests/fuzz_quick.rs, crates/format/benches/int_encodings.rs, crates/format/benches/string_encodings.rs, crates/format/benches/float_encodings.rs, crates/format/benches/block_decode.rs, crates/format/benches/block_point_read.rs
  - Add crates/kernels/src/level.rs, crates/kernels/src/crc/mod.rs, crates/kernels/src/crc/scalar.rs, crates/kernels/src/unpack/mod.rs, crates/kernels/src/unpack/scalar.rs, crates/kernels/src/unpack/x86.rs, crates/kernels/src/unpack/neon.rs, crates/kernels/src/delta/mod.rs, crates/kernels/src/delta/scalar.rs, crates/kernels/src/delta/x86.rs, crates/kernels/src/delta/neon.rs
  - Add crates/kernels/src/filter/mod.rs, crates/kernels/src/filter/scalar.rs, crates/kernels/src/filter/x86.rs, crates/kernels/src/filter/neon.rs, crates/kernels/src/keycmp/mod.rs, crates/kernels/src/keycmp/scalar.rs, crates/kernels/src/keycmp/x86.rs, crates/kernels/src/keycmp/neon.rs, crates/kernels/benches/kernels.rs
  - Add fuzz/fuzz_targets/decode_ints.rs, fuzz/fuzz_targets/decode_strings.rs, fuzz/fuzz_targets/decode_floats.rs, fuzz/fuzz_targets/block_header.rs, fuzz/fuzz_targets/block_open.rs, fuzz/fuzz_targets/long_value.rs

Build:
1. Dependencies: zstd 0.14 in format (default-features = false, features ["zdict_builder"]); crc32c 0.6 in kernels; proptest, criterion and testkit for tests. Features of format: fuzzing and count-touched, both listed in [package.metadata.check]. Add the kernels to the Miri filters.
2. Kernels, all mod.rs and scalar.rs complete, with plain loops: unpack::unpack<L: Lane>(width: u8, reference: L, packed: &[u8], out: &mut [L; 1024]) -> Result<()> (Lane: u16, u32, u64; adds the reference, wrapping) and unpack::pack; delta::undelta<L>(bases: &[L], deltas: &[L; 1024], out: &mut [L; 1024]) -> Result<()>; filter::compare<V>(op: CmpOp, values: &[V], with: V, out: &mut [u64; 16]) -> Result<()> for i16, i32, i64, f32, f64, NaN greatest and equal to itself, -0 equal to 0; keycmp::common_prefix(a, b) -> usize and compare(a, b) -> Ordering; crc::crc32c(seed: u32, bytes) -> u32 through the crc32c crate, or scalar. mod.rs checks arguments and picks a table once; level.rs reads KERNELS. x86.rs and neon.rs return None from table() for now. A hidden versions() lists the tables this machine can run, for tests.
3. block.rs, complete: EncodingId(u16) with the constants of B3, RowOp { Put, Delete }, RowMeta, RowBatch, Temperature, BlockSpec (default 65,536, Hot, 8,192), all limits of docs/format.md as constants, Sealer and Opener as B3. B3 gives the writer no source for a nonce, so add Sealer::next_nonce(&self) -> Result<[u8; 12]>. EncodedBlock.bytes is the data block followed directly by its long value blocks. corrupt(what, offset) makes Error::Corrupt with an empty file name; the engine adds name and position. The crate knows no Budget: it reports sizes and the caller reserves. Say so in the crate docs.
4. encoding/mod.rs, complete: the trait of B3 (estimate: the bytes the sample itself would take; decode_one: the Value of the storage class, fixed width as Bytes, which the reader turns into the column's type), all(), by_id (NotSupported when unknown), random_access(id) (false for 10 and 11), and candidates(class, temperature): bits 2, 7; i16 to i64 2, 3, 4, 5, 6, 8, 14; i128 2, 4, 6, 8, 14; floats 2, 6, 8, 12, 13, 14; bytes 1, 2, 8, 9, and when cold 10, 11; fixed 2, 14, and 8 up to width 16.
5. encoding/column.rs, complete: StorageClass and its mapping from ColumnData; ColumnView::parse(data) with every length checked, then rows, validity, shared(), batch(i), batch_rows(i); ColumnBuilder that writes prelude, validity, shared part and batches; typed access such as as_i64 and as_i64_mut; fill_nulls (a null repeats the value before it, bytes stay empty) for encoders; finish_batch, which sets validity and puts zero or empty back into null rows. With count-touched, count the bytes handed out per thread.
6. packed.rs and patch.rs, complete: write_packed(values, with_reference, out) tries every width with patches and keeps the smallest; references tried are the values at rank 0, 8 and 32 of the batch sorted as signed numbers; ties take the smaller width. A patched slot packs 0. read_packed(bytes, out) returns the bytes used, read_packed_one(bytes, i) reads one value without unpacking. Patch positions must rise and stay under 1,024.
7. raw.rs (14), complete for classes 2 to 7 and 9. It is the pattern the other encodings copy.
8. Signatures only, with NotSupported("<slice id>"): plain, dict, fsst (also compress_one(value, out), expand_one(bytes, raw_len, out)) and zstd (also compress_frame(bytes, out), expand_frame(frame, raw_len, dictionary, out)) for M03-S5; constant, bitpack, frame, delta, runlen, boolean for M03-S4; alp, alprd and decimal::{estimate, encode, decode_batch, decode_one} for M03-S6; for M03-S7 OpenHeader, BlockHeader, ColumnDesc, BlockParts, open_block(bytes, opener, scratch), BlockHeader::parse, frame_block(kind, temperature, header_len, body, sealer), assemble(parts, sealer), ColumnStats, BlockStats, column_stats, LongRef, trait LongValues { fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()>; }, encode_long, decode_long, write_long_table, read_long_table; picker::pick and BlockWriter of B3 plus pending_rows() and memory_bytes() for M03-S8; BlockReader of B3 plus with_long_values(source), long_ref(column, row) and decoded_bytes(column, batch) for M03-S9.
9. fuzz.rs, complete: decode_* take one byte for the encoding, one for the class, and the rest as column data, then decode every batch and some single values. block_open runs twice, as given and with stored_len and checksum repaired, or nothing deep is ever reached. fuzz_quick.rs has one test per target.
10. Each bench holds an empty criterion group named like its file; kernels.rs has kernel_unpack, kernel_delta, kernel_filter and kernel_keycmp.

Tests to write:
- prop_column.rs (property): raw round-trips for each class at 1, 1,023, 1,024, 1,025 and 65,536 rows with no, some and only nulls; packed batches round-trip at every width with 0 to 1,024 patches, and read_packed_one agrees; every cut of valid bytes is Corrupt.
- unit: the examples of docs/format.md for frame of reference and patches, byte for byte; crc of "123456789" is 0xE3069283.

Check: `cargo xtask check kernels format --fuzz decode_ints,decode_strings,decode_floats,block_header,block_open,long_value`

Do not build: any stub's body, SIMD versions (M03-S11).

Done when: the check passes, the document's packed example matches, and no later slice of this stage needs a change to mod.rs, lib.rs or Cargo.toml.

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

## M03-S4 Integer encodings

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M03-S3

### Files

- Change: `crates/format/src/encoding/constant.rs`
- Change: `crates/format/src/encoding/bitpack.rs`
- Change: `crates/format/src/encoding/frame.rs`
- Change: `crates/format/src/encoding/delta.rs`
- Change: `crates/format/src/encoding/runlen.rs`
- Change: `crates/format/src/encoding/boolean.rs`
- Change: `crates/format/benches/int_encodings.rs`
- Add: `crates/format/tests/prop_ints.rs`

### How

1. Store a column that holds one value only once.
2. Pack small numbers in as few bits as they need, with or without a reference value.
3. Store sorted numbers as differences, in lanes that decode side by side.
4. Store long runs as run ends and values, and booleans as bits.
5. Test every encoding at the edges of its type, with nulls, and one value at a time.

### Why

Ids, dates, counters and the three internal columns are integers. They are in every block, so their size and decode speed count everywhere.

### Impact

Integer, date, time and boolean columns can be stored compactly and read by batch or by value. It unblocks M03-S8 and M03-S9. Red tier: on-disk bytes.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S4 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md, the sections on column data, packed batches and encodings 2 to 7 (signed, final); docs/development-plan/00-contracts.md A2, A4 and B3; crates/format/src/encoding/mod.rs, column.rs, packed.rs, patch.rs and raw.rs (from M03-S3; raw.rs is the pattern to copy); crates/kernels/src/unpack/mod.rs and crates/kernels/src/delta/mod.rs.

Goal: Write encodings 2 to 7. Each one turns a column into bytes and gives back every batch, and every single value, exactly.

Files:
  - Change crates/format/src/encoding/constant.rs, crates/format/src/encoding/bitpack.rs, crates/format/src/encoding/frame.rs, crates/format/src/encoding/delta.rs, crates/format/src/encoding/runlen.rs, crates/format/src/encoding/boolean.rs
  - Change crates/format/benches/int_encodings.rs
  - Add crates/format/tests/prop_ints.rs

Build:
1. Common rules. encode calls fill_nulls first and writes through ColumnBuilder. decode_batch parses the ColumnView, checks that the batch exists and that out has the right class (InvalidArgument), clears out, fills it, and ends with finish_batch. On an error out is left empty. decode_one returns Value::Null for a null row and InvalidArgument for a row past the end. estimate is exact for these encodings: it computes the size without writing it.
2. constant.rs (2), all classes. Applies when all values that are not null have the same bits, or when all are null. The value is stored once in the shared part, nothing in the batches. An all-null column has an empty shared part. For floats "same" means the same bits, so 0 and -0 differ.
3. bitpack.rs (3), classes 2, 3 and 4. estimate is None when a value is negative. Each batch is write_packed without a reference, in lanes of the class width.
4. frame.rs (4), classes 2, 3 and 4. Each batch is write_packed with a reference. Differences are wrapping and unsigned, so a batch that holds both i64::MIN and i64::MAX still works, at full width. Class 5 is passed to the four functions of encoding/decimal.rs; M03-S6 fills them, so do not test class 5 here.
5. delta.rs (5), classes 2, 3 and 4. For lanes of T bits put value l*T + r into lane l, row r. delta(r) = v(r) - v(r-1), wrapping. Row 0 has no neighbour: set its delta to m, the smallest signed delta of the batch, and base(l) = v(l*T) - m, wrapping. Store the bases (128 bytes), then all 1,024 deltas with write_packed and a reference. Decode: read_packed, then kernels::delta::undelta, which starts each lane at its base. decode_one sums only its own lane up to its row, at most T steps. A short last batch is padded with its last value before the split into lanes.
6. runlen.rs (6), classes 2 to 7, and 9 up to width 16. Runs are found by bits and end at a batch border. Store the count u16, exclusive ends u16, then values. A reader checks: count at least 1, ends rise strictly, the last end equals the rows of the batch, or Corrupt. decode_one searches the ends by bisection. estimate is None when the average run is shorter than 3.
7. boolean.rs (7), class 1. Bits in u64 words, low bit first; unused bits of the last word are zero, and a reader refuses set ones.
8. Every batch slice must have exactly the length its content needs. Longer or shorter is Corrupt, with the offset inside the column. Use no unchecked index and no unsafe.
9. benches/int_encodings.rs, group int_encodings: decode of 64 batches of i32 and i64 for each encoding, on random small numbers, sorted timestamps with jitter, and runs. Report throughput in bytes of decoded values. Also decode_one at random rows.

Tests to write:
- prop_ints.rs (property): for each encoding and each class it takes, encode then decode gives the same bits. Shapes: random, small with outliers, sorted with jitter, sorted with one huge gap, runs, constant, alternating minimum and maximum of the type. Rows: 1, 2, 1,023, 1,024, 1,025, 5,000, 65,536. Nulls: none, some, all.
- prop_ints.rs: decode_one equals decode_batch at every row; each batch decoded alone, in any order, equals its slice of the input.
- prop_ints.rs: any cut of the bytes is an error. Any single changed byte gives an error or some decoded column, never a panic.
- prop_ints.rs: estimate of a whole column equals the encoded length.
- unit: hand-made byte strings for delta (16 rows of i64) and run-length; run ends that fall, repeat or stop early are Corrupt; the range i64::MIN to i64::MAX survives frame and delta.

Check: `cargo xtask check format --fuzz decode_ints`

Then run `cargo xtask bench int_encodings` once and report it. There is no earlier version to compare with.

Do not build: faster kernels (M03-S11), decimals (M03-S6), the choice between encodings (M03-S8), changes to packed.rs, patch.rs or column.rs.

Done when: all six encodings pass the round trips on every class they accept, and no input makes a decoder panic.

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

## M03-S5 String encodings

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M03-S3

### Files

- Change: `crates/format/src/encoding/plain.rs`
- Change: `crates/format/src/encoding/dict.rs`
- Change: `crates/format/src/encoding/fsst.rs`
- Change: `crates/format/src/encoding/zstd.rs`
- Change: `crates/format/benches/string_encodings.rs`
- Add: `crates/format/tests/prop_strings.rs`
- Add: `crates/format/tests/mem_strings.rs`

### How

1. Store text as packed lengths followed by the bytes.
2. Replace repeated values by numbers into a sorted dictionary.
3. Write FSST from the paper: a table of up to 255 short symbols, one byte per symbol, each value readable alone.
4. Wrap zstd, with and without a trained dictionary, for cold blocks.
5. Refuse any input that claims to expand beyond the limits, before memory is taken.

### Why

Text and JSON are most of the bytes in chat and agent data. Text also carries the largest risk: a few hostile bytes can claim to expand into gigabytes.

### Impact

Text, bytes, json and numeric columns compress, and hot text can be read one value at a time. It unblocks M03-S8 and M03-S9. Red tier: on-disk bytes and untrusted input.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S5 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md, the sections on column data, packed batches, encodings 1, 8, 9, 10 and 11, and limits (signed, final); docs/development-plan/00-contracts.md A2, A4 and B3; crates/format/src/encoding/mod.rs, column.rs, packed.rs and raw.rs (from M03-S3; raw.rs is the pattern to copy); crates/format/src/block.rs. The paper "FSST: Fast Random Access String Compression" (VLDB 2020), algorithm and pseudocode only.

Goal: Write the encodings for variable bytes, and the dictionary for all classes. Hot ones read one value cheaply. Cold ones may use zstd.

Files:
  - Change crates/format/src/encoding/plain.rs, crates/format/src/encoding/dict.rs, crates/format/src/encoding/fsst.rs, crates/format/src/encoding/zstd.rs
  - Change crates/format/benches/string_encodings.rs
  - Add crates/format/tests/prop_strings.rs, crates/format/tests/mem_strings.rs

Build:
1. Common rules. Copy the shape of raw.rs: ColumnBuilder to write, ColumnView to read, finish_batch at the end, out empty after an error. Lengths are one packed batch of 32-bit lanes without a reference. After unpacking, sum them in u64 and compare with the bytes present and with MAX_BATCH_BYTES before anything is allocated. A mismatch is Corrupt. Text is not checked for UTF-8 here; the block reader does that.
2. plain.rs (1), class 8: packed lengths, then the bytes. decode_one sums the lengths up to its row.
3. dict.rs (8), classes 2 to 8, and 9 up to width 16. estimate is None when the sample holds more than 4,096 distinct values or more distinct values than half its rows. encode returns InvalidArgument over 4,096. Find distinct values with a hash map from a fixed hasher, then sort (numbers by value, floats with total_cmp on their bits, bytes by memcmp), so the same input always gives the same bytes. The nested column in the shared part uses encoding 14 for fixed classes, and for bytes the smaller of 1 and 9. Codes are packed in 16-bit lanes; a null row takes the code of the row before it, or 0. Reading: refuse a nested column with another encoding, with nulls or with more than 4,096 rows; check that every code is below the number of entries before any lookup.
4. fsst.rs (9), class 8. SymbolTable::train takes a sample of up to 16 KB: whole values picked evenly over the column, no random numbers. Run 5 rounds: compress the sample with the current table, count symbols and pairs of neighbours, keep the 255 candidates with the largest gain (count times length), ties by symbol bytes. Symbols are 1 to 8 bytes and never span two values. Compress with the longest match through a table on the first two bytes. A byte without a symbol becomes 255 and the byte. Each value is compressed alone. Decompress by copying 8 bytes per code and moving on by the symbol's length; near the end of the buffer copy exactly. Refuse: more than 255 symbols, a length of 0 or over 8, a code without a symbol, 255 as the last byte.
   compress_one(value, out) writes a table and the codes for one value; expand_one(bytes, raw_len, out) reads it and must produce exactly raw_len bytes. Long values use both (M03-S7).
5. zstd.rs (10 and 11), class 8, cold only. compress_frame uses level 3, content size on, checksum and dictionary id off. expand_frame checks in this order: raw_len at most MAX_BATCH_BYTES; the frame's own content size equals raw_len; the window is at most 8 MiB; the frame ends exactly at the end of the slice. Only then reserve raw_len bytes and decompress. Keep one compressor and one decompressor per thread, made on first use; measure their size and write it in the decision file. A batch is packed lengths, raw length u32, frame. decode_one has to expand the whole batch.
   Encoding 11 trains one dictionary per column with zdict on the column's values: size raw / 64, between 1 KiB and 16 KiB. Its estimate trains on the first half of the sample, compresses the second half and doubles the result; the dictionary's own size is left out, because the writer encodes its best two picks in full. encode returns InvalidArgument below 2 batches. If training fails, store an empty dictionary, which is valid and means none.
6. The other estimates compress the sample, at most 256 KB of it, and scaling by its share of the sample's bytes.
7. benches/string_encodings.rs, group string_encodings: decode of 1,024-row batches of short names, chat-like sentences and JSON made by a small generator inside the bench, for each encoding, in raw bytes per second; decode_one for 1, 8 and 9.

Tests to write:
- prop_strings.rs (property): round trip for each encoding with empty values, values with 0x00 and 0xFF, all 256 byte values, one 32 KB value, only empty values, only nulls; rows 1, 1,023, 1,024, 1,025 and 5,000. decode_one equals decode_batch. The dictionary also on i32, i64, i128, f64 with NaN payloads and -0, and uuid.
- prop_strings.rs: FSST of random bytes is never longer than twice the input plus the table; encoding twice gives the same bytes.
- prop_strings.rs: any cut is an error; any single changed byte gives an error or some decoded column, never a panic.
- mem_strings.rs (memory, testkit::alloc): a frame that declares 1 GiB, lengths that sum to 1 GiB, and a dictionary that claims 60,000 entries each fail with a peak under 1 MiB.
- unit: each refusal of 4 and 5.

Check: `cargo xtask check format --fuzz decode_strings`

Then run `cargo xtask bench string_encodings` once and report it. There is no earlier version to compare with.

Do not build: long value blocks (M03-S7), the choice between encodings (M03-S8), a dictionary shared between blocks.

Done when: all five encodings round-trip, no input makes one panic or allocate beyond its declared and checked size, and equal input gives equal bytes.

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

## M03-S6 Float and decimal encodings

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M03-S3

### Files

- Change: `crates/format/src/encoding/alp.rs`
- Change: `crates/format/src/encoding/alprd.rs`
- Change: `crates/format/src/encoding/decimal.rs`
- Change: `crates/format/benches/float_encodings.rs`
- Add: `crates/format/tests/prop_floats.rs`

### How

1. Turn floats that were once short decimals, such as 21.37, into small integers and pack those.
2. Keep every float that does not come back bit for bit as an exception, stored whole.
3. For floats that use all their bits, split each into a common left part and a packed right part.
4. Store decimals as differences from the smallest one in the batch.

### Why

Sensor readings and prices are floats and decimals. General compressors do poorly on them, and a lossy trick would break the rule that stored values are exact.

### Impact

Float and decimal columns shrink without losing a bit. It unblocks M03-S8 and M03-S9. Red tier: on-disk bytes, and exactness of stored values.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S6 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md, the sections on column data, packed batches, encodings 4 (128-bit form), 12 and 13, and the two tables of powers of ten (signed, final); docs/development-plan/00-contracts.md A2, A4, B3 and C6; crates/format/src/encoding/mod.rs, column.rs, packed.rs, patch.rs and raw.rs (from M03-S3; raw.rs is the pattern to copy). The papers "ALP: Adaptive Lossless floating-Point Compression" and "G-ALP" for the method, not for code.

Goal: Compress f32, f64 and decimal columns so that every value comes back with the same bits, including NaN payloads, infinities and -0.

Files:
  - Change crates/format/src/encoding/alp.rs, crates/format/src/encoding/alprd.rs, crates/format/src/encoding/decimal.rs
  - Change crates/format/benches/float_encodings.rs
  - Add crates/format/tests/prop_floats.rs

Build:
1. Common rules. Copy the shape of raw.rs: fill_nulls, ColumnBuilder, ColumnView, finish_batch, out empty after an error, exact batch lengths or Corrupt.
2. alp.rs (12), classes 6 and 7. For a pair (e, f) with f <= e: d = round(v * 10^e * 10^-f) as an integer; back = (d as float) * 10^f * 10^-e, two multiplications in this order, never fused. v is encodable when back has exactly the bits of v. e goes up to 18 for f64 and 10 for f32. Take the powers from constant tables whose bits equal those in docs/format.md. Skip a value before rounding when it is not finite or when v * 10^e * 10^-f is outside the range where the integer converts back exactly (2^53 for f64, 2^24 for f32), so no cast can saturate unnoticed.
3. Choosing (e, f): from up to 8 batches spread evenly take 32 values each, evenly spaced. For each sample try all pairs and count the cost: bits of the packed range plus, for each exception, 16 bits and the value's width. Keep the 5 pairs that win most often, ties by larger e, then larger f. Then each batch tests only these 5 on 32 of its own values and takes the cheapest. No random numbers.
4. Batch layout as docs/format.md: exponent u8, factor u8, 2 reserved, exception count u16, 2 reserved; the integers as one packed batch with a reference, in lanes of 64 bits for f64 and 32 for f32; then exception positions u16 and exception values as raw bits, two separate arrays through patch.rs. In the integer array an exception holds the first encodable integer of the batch, or 0 when there is none.
5. Decoding: unpack all 1,024 integers with the reference, multiply in one plain loop the compiler can vectorise, then write the exceptions. decode_one reads one integer, looks for its position among the exceptions by bisection, and does the same two multiplications. An exponent or factor out of range, f > e, or exception positions that do not rise are Corrupt.
6. alprd.rs (13), classes 6 and 7. Cut each value's bits at position p: 48 to 63 for f64, 16 to 31 for f32. Choose p, and up to 8 most frequent left parts, on the same sample by the smallest cost of p + code width + exceptions at 32 bits each. The shared part holds p u8, count u8 and the left parts u16. A batch holds codes (16-bit lanes), right parts (class width lanes, no reference), and exceptions as position u16 and left part u16; an exception's code is 0. A code at or above the count is Corrupt.
7. estimate for both: the exact cost of the sample. alp returns None when more than half of the sample are exceptions.
8. decimal.rs, the 128-bit form of encoding 4, called by frame.rs: for each batch the smallest value as a 16-byte reference, then the differences as u64 in a packed batch without its own reference. estimate returns None when any batch of the sample spans 2^64 or more. encode on such a column returns InvalidArgument; the writer then uses raw. Compute the span with checked arithmetic: i128::MAX - i128::MIN does not fit in i128. On reading, reference plus difference is checked, and an overflow is Corrupt.
9. benches/float_encodings.rs, group float_encodings: decode in raw bytes per second for prices with 2 decimals, sensor readings with 1 to 4 decimals, random full-precision doubles and decimals; decode_one at random rows.

Tests to write:
- prop_floats.rs (property): bit-exact round trip for f32 and f64 from: decimals with 0 to 10 places, random bit patterns (so NaN payloads, subnormals, infinities, -0), a mix with 1% outliers, constants, integers above 2^53. Rows 1, 1,023, 1,024, 1,025, 5,000; nulls none, some, all.
- prop_floats.rs: decimals of precision 1 to 38, including both ends of i128 in different batches; a batch spanning 2^64 is refused by encode and None in estimate; one spanning 2^64 - 1 works.
- prop_floats.rs: decode_one equals decode_batch; any cut is an error and no changed byte causes a panic; equal input gives equal bytes.
- unit: the constant tables equal the bit patterns in docs/format.md; a batch in which all 1,024 values are exceptions; 21.37 repeated with one NaN in the middle.

Check: `cargo xtask check format --fuzz decode_floats`

Then run `cargo xtask bench float_encodings` once and report it. There is no earlier version to compare with.

Do not build: frame.rs (M03-S4), the choice between encodings (M03-S8), any lossy path or tolerance.

Done when: no value of any test comes back with different bits, and the tables in the code and the document are identical.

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

## M03-S7 Header, checksum, statistics

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 4
- **Runs after:** M03-S3

### Files

- Change: `crates/format/src/header.rs`
- Change: `crates/format/src/stats.rs`
- Change: `crates/format/src/longvalue.rs`
- Change: `crates/kernels/src/crc/scalar.rs`
- Add: `crates/format/tests/prop_header.rs`
- Add: `crates/kernels/tests/prop_crc.rs`

### How

1. Write and read the open header, the body header and the column entries.
2. Check the checksum first, and every length and offset before it is used.
3. Compute min and max per column so that a block can be skipped safely.
4. Cut long values into chunks, each in its own block, and read them back.
5. Write a quick software checksum for machines without the CPU instruction.

### Why

The header is the first thing read from untrusted bytes, and everything else trusts its numbers. A wrong max would make a query skip a block that holds the answer.

### Impact

A block can be put together, opened and checked, sealed or not. It unblocks M03-S8 and M03-S9. Red tier: on-disk bytes and corruption detection.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S7 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md, the sections on open header, body header, types, batch keys, long values, min and max, sealing, reader order and limits (signed, final); docs/development-plan/00-contracts.md A2, A4, A7, B1, B3 and B8; crates/format/src/block.rs, header.rs, stats.rs, longvalue.rs (signatures from M03-S3); crates/format/src/encoding/column.rs; crates/kernels/src/crc/mod.rs; crates/base/src/types.rs and keyenc.rs.

Goal: Write everything of a block that is not column data: headers, checksum, statistics, and the separate blocks for long values.

Files:
  - Change crates/format/src/header.rs, crates/format/src/stats.rs, crates/format/src/longvalue.rs, crates/kernels/src/crc/scalar.rs
  - Add crates/format/tests/prop_header.rs, crates/kernels/tests/prop_crc.rs

Build:
1. frame_block(kind, temperature, header_len, body, sealer): build the 64-byte open header. With a sealer take next_nonce, set domain, key id and the sealed flag, and seal the body with the open header as additional data, stored_len and checksum zero. Then set stored_len, which now includes the seal's tag, and the checksum over all stored bytes. Without a sealer domain, key id and nonce are zero. Over 16 MiB is InvalidArgument.
2. open_block(bytes, opener, scratch) returns the open header and the body. Order: at least 64 bytes, magic, stored_len between 64 and the smaller of 16 MiB and bytes.len(), checksum, version (above 1 is VersionTooNew, 0 is Corrupt), kind, flags, reserved bytes. Bytes behind stored_len are ignored, because callers read whole pages. An unsealed body is borrowed from bytes without a copy. A sealed one is copied into scratch and opened there. No opener for a sealed block is InvalidArgument. The opener's own error, such as KeyDestroyed, passes through unchanged.
3. BlockHeader::parse(body, header_len). Check before use, in u64 arithmetic: header_len against the body; rows 1 to 65,536; batches equals rows / 1,024 rounded up; columns at least 4 and at most 1,603; the three internal columns first with their fixed ids and types; column ids unique; type tag and parameter valid; key positions 1 to n without gaps; the descending flag only on key columns; each column's data and long value table inside the body, on a multiple of 8, in descriptor order and without overlap; nulls and long values at most rows; lowest seq at most highest; min and max lengths at most 16; batch key offsets rising and inside their area; body length equal to the real one. A wrong value is Corrupt with its offset in the block. An unknown encoding or a non-zero reserved byte is NotSupported.
4. assemble(parts, sealer): place the encoded columns and long value tables, fill in offsets, lengths and batch keys, write the header, call frame_block. The gaps must be zero.
5. stats.rs: column_stats(ty, column) gives min, max, exact flags, NaN flag and null count by the rules of the document. Text and bytes compare as bytes. Raise the cut maximum at the last byte below 0xFF and drop what follows; when all 16 bytes are 0xFF there is no maximum. Values that go to long value blocks count with their real content. BlockStats: rows, deletes, block_len (the data block alone), first_key and last_key (full lookup keys), min_seq, max_seq, raw_bytes, padding_bytes (packed bytes that exist only because the last batch was padded), long_values, and per column id, encoding, stored bytes, raw bytes, nulls.
6. longvalue.rs: encode_long(value, column, table, temperature, sealer, out) cuts at 1 MiB. Cold chunks use zstd::compress_frame, hot ones fsst::compress_one, and either stays raw when that saves less than 5%. Each chunk is its own kind 2 block with its own nonce. It returns the LongRef. decode_long(stored, opener, at, out) checks every chunk: number, count, column, table, value length, and that the raw lengths add up to value_len. Never reserve more than the chunk in hand can justify: value_len is untrusted. The table functions check that rows rise and are below the row count, and that offsets do not overlap. M03-S5 fills fsst.rs and zstd.rs at the same time as you. Until then those paths return NotSupported, so test the raw codec through an inner function that takes the codec.
7. crc/scalar.rs: slicing by 8 with tables made in a const fn. mod.rs already calls the crc32c crate, which uses the CPU instruction, so there is no x86.rs or neon.rs here.

Tests to write:
- prop_header.rs (property): random valid parts survive assemble, open_block and parse, without and with a test sealer in the test file (XOR with a counter stream and a 16-byte tag; it says it is not encryption).
- prop_header.rs: every single flipped bit in a small block is an error from open_block. With the checksum repaired after each flip, parse returns an error or a header that keeps all limits, and never panics.
- prop_header.rs: min <= value <= max for every value and type, with NaN, both zeros, text of 15, 16, 17 and 40 bytes, and 16 or more bytes of 0xFF.
- prop_header.rs: long values of 8,193 bytes, exactly 1 MiB, 1 MiB + 1 and 3 MiB round-trip raw; swapped, missing and repeated chunks are Corrupt.
- prop_crc.rs: scalar equals the crate for all lengths 0 to 2,100, all alignments 0 to 63, and when the input is split at any point.
- unit: version 2 with a good checksum is VersionTooNew, with a bad one Corrupt; the header example of docs/format.md byte for byte; "123456789" gives 0xE3069283.

Check: `cargo xtask check kernels format --fuzz block_header,long_value`

Do not build: choosing encodings or filling blocks (M03-S8), BlockReader (M03-S9), real encryption (M08).

Done when: no flipped bit goes unnoticed, no header with impossible numbers is accepted, and every min and max holds for its column.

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

## M03-S11 Fast kernels: unpack, delta, filter, key comparison

- **Kind:** Build
- **Category:** CPU kernels
- **Stage:** 4
- **Runs after:** M03-S3

### Files

- Change: `crates/kernels/src/unpack/scalar.rs`
- Change: `crates/kernels/src/unpack/x86.rs`
- Change: `crates/kernels/src/unpack/neon.rs`
- Change: `crates/kernels/src/delta/scalar.rs`
- Change: `crates/kernels/src/delta/x86.rs`
- Change: `crates/kernels/src/delta/neon.rs`
- Change: `crates/kernels/src/filter/scalar.rs`
- Change: `crates/kernels/src/filter/x86.rs`
- Change: `crates/kernels/src/filter/neon.rs`
- Change: `crates/kernels/src/keycmp/scalar.rs`
- Change: `crates/kernels/src/keycmp/x86.rs`
- Change: `crates/kernels/src/keycmp/neon.rs`
- Change: `crates/kernels/benches/kernels.rs`
- Add: `crates/kernels/tests/prop_unpack.rs`
- Add: `crates/kernels/tests/prop_delta.rs`
- Add: `crates/kernels/tests/prop_filter.rs`
- Add: `crates/kernels/tests/prop_keycmp.rs`

### How

1. Measure the simple loops first.
2. Rewrite them lane by lane, so the compiler can use wide registers by itself.
3. Add AVX2 and NEON versions, and keep each one only where it is faster.
4. Prove that every version gives the same output as the simple one.

### Why

Gate 1 asks hot blocks to decode at least three times as fast as Parquet with zstd. Nearly every encoding goes through the unpack kernel, so its speed sets the limit.

### Impact

Unpacking, delta decoding, filtering and key comparison use the CPU's wide registers on both processor families. No bytes on disk change. It unblocks M03-S8 and M03-S9. Amber tier: it holds `unsafe` code, and tests prove it equal to the simple version.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S11 of docs/development-plan/M03-block-format.md.

Read first: docs/development-plan/00-contracts.md A4, A7 and C6; DATABASE_SPEC.md 7; docs/format.md, the sections on packed batches and encoding 5 (signed, final); all of crates/kernels/src/ (from M03-S3; mod.rs, level.rs and the function tables are final). Paper by title for the idea: The FastLanes Compression Layout.

Goal: Make four kernels fast on x86_64 with AVX2 and on aarch64 with NEON. Output stays identical to the simple versions, bit for bit.

Files:
  - Change crates/kernels/src/unpack/scalar.rs, crates/kernels/src/unpack/x86.rs, crates/kernels/src/unpack/neon.rs
  - Change crates/kernels/src/delta/scalar.rs, crates/kernels/src/delta/x86.rs, crates/kernels/src/delta/neon.rs
  - Change crates/kernels/src/filter/scalar.rs, crates/kernels/src/filter/x86.rs, crates/kernels/src/filter/neon.rs
  - Change crates/kernels/src/keycmp/scalar.rs, crates/kernels/src/keycmp/x86.rs, crates/kernels/src/keycmp/neon.rs
  - Change crates/kernels/benches/kernels.rs
  - Add crates/kernels/tests/prop_unpack.rs, crates/kernels/tests/prop_delta.rs, crates/kernels/tests/prop_filter.rs, crates/kernels/tests/prop_keycmp.rs

Build:
1. Fill benches/kernels.rs first and save the numbers of the loops from M03-S3: `cargo xtask bench kernel_unpack --save before`, and the same for kernel_delta, kernel_filter and kernel_keycmp. Unpack: u16, u32 and u64 at widths 1, 3, 7, 8, 13, 16, 21, 33 and 64 where they fit. Report bytes of output per second.
2. Copy the simple loops into the test files as the reference. scalar.rs may then become faster too, but must stay free of unsafe.
3. unpack, scalar: for each row r the bit position is r*w, so word index and shift are the same for all lanes of that row. Loop over rows outside and lanes inside. Make the width a const generic, so shift, mask and "crosses a word" are constants, and choose it through a table of 17, 33 or 65 functions. Width 0 fills with the reference. Width T copies. Add the reference with wrapping arithmetic.
4. unpack, x86.rs: the same row loop with 256-bit registers under #[target_feature(enable = "avx2")]. neon.rs: with 128-bit registers. First try the scalar body compiled under the target feature. Write intrinsics only where the benchmark shows that they are faster, and note both numbers in the decision file. mod.rs has already checked that packed holds 128*w bytes; state that in each SAFETY comment. Loads are unaligned.
5. delta: running sums over the rows for all lanes at once, starting from the bases, then a transposition, because value l*T + r of the output is lane l, row r. Transpose in blocks (4x4 for u64 and 8x8 for u32 with AVX2, 2x2 and 4x4 with NEON). u16 may stay with the scalar version if a wide one is not faster.
6. filter: up to 1,024 values against one constant, for the six operators, into 16 words of bits. Bits past the last value are zero. Integers are signed. Floats follow PostgreSQL: NaN equals NaN and is greater than everything, -0 equals 0. Handle a NaN constant before the loop. For a NaN in the values correct the result of the ordinary comparison with an "is not itself" mask. AVX2 uses movemask; NEON has none, so narrow the masks and add bit weights.
7. keycmp: common_prefix compares 32 bytes (AVX2) or 16 (NEON) per step and finds the first difference from the mask. Under 16 left bytes use an overlapping load when the slice is long enough, else single bytes. Never read outside either slice, not even inside the same page. compare is common_prefix plus one byte or the lengths.
8. table() in x86.rs returns Some only when is_x86_feature_detected!("avx2") holds, and None on other processors. NEON is always present on aarch64. No AVX-512 and no inline assembly in this slice.

Tests to write:
Each test runs every table from versions() against the reference copy.
- prop_unpack.rs: every width for u16, u32 and u64, random bytes, random references, input alignments 0 to 63; a slice one byte short is InvalidArgument; pack then unpack gives the input back.
- prop_delta.rs: random bases and deltas with wrapping, all three lane types; a wrong number of bases is InvalidArgument.
- prop_filter.rs: all types and operators, lengths 0 to 1,024, alignments 0 to 63; NaN with payloads, infinities, both zeros and integer extremes both as values and as the constant; 1,025 values is InvalidArgument.
- prop_keycmp.rs: lengths 0 to 2,100 with the first difference at every position up to 100; empty slices; one a prefix of the other. Place slices at the very end of their allocation, so that Miri and AddressSanitizer see any read past it.

Check: `cargo xtask check kernels format --fuzz decode_ints`, then the same with KERNELS=scalar in front. On a machine that is not x86_64 also run `cargo check -p kernels --target x86_64-unknown-linux-gnu` (add the target with rustup) and say that the AVX2 tests only run in CI.

Hot path: `cargo xtask bench kernel_unpack`, kernel_delta, kernel_filter and kernel_keycmp, before and after. The AVX2 versions need x86_64, and no server is rented for that. Ask the person running you to push the branch with a temporary workflow file that runs the four benchmarks, scalar and AVX2, in one job on ubuntu-24.04, three times. Take the file out again before the last commit. A shared machine is good enough to compare two versions in one job, and for nothing else.

Do not build: vector distances (M18), changes to mod.rs or to any encoding, a different bit layout.

Done when: every version equals the reference on all tests, each kept SIMD version is faster than scalar on the machine it was measured on, and every unsafe block has its SAFETY comment.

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

## M03-S8 Block writer and encoding picker

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 5
- **Runs after:** M03-S4, M03-S5, M03-S6, M03-S7, M03-S11

### Files

- Change: `crates/format/src/writer.rs`
- Change: `crates/format/src/picker.rs`
- Add: `crates/format/tests/prop_writer.rs`

### How

1. Collect sorted rows and refuse rows that are out of order.
2. Estimate how many rows fill the target size.
3. For each column estimate every allowed encoding on a sample, then encode with the best two and keep the smaller.
4. Move very long values into their own blocks.
5. Put the block together. Rows that do not fit stay for the next block.

### Why

The size on disk depends on two choices made here: which encoding each column gets, and how full each block is.

### Impact

Rows become finished blocks of the target size, with statistics for the index. It unblocks M03-S10, and M05 writes its segments with it. Red tier: on-disk bytes, and rows must never be dropped.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S8 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md (signed, final); docs/development-plan/00-contracts.md A2, A4, B1, B2, B3 and B5; DATABASE_SPEC.md 6.5; crates/format/src/block.rs, header.rs, stats.rs, longvalue.rs, writer.rs, picker.rs; crates/format/src/encoding/mod.rs and column.rs; crates/base/src/keyenc.rs.

Goal: Turn sorted row versions into blocks close to the target size, with a good encoding for each column. Equal input gives equal bytes, and no row is lost.

Files:
  - Change crates/format/src/writer.rs, crates/format/src/picker.rs
  - Add crates/format/tests/prop_writer.rs

Build:
1. push(rows): check everything first, then append, so a refused batch leaves the writer unchanged. InvalidArgument when: the batch has a selection, columns do not match the schema in number or type, a put has null in a column that forbids it, a key is over MAX_KEY_BYTES, a seq is 2^63 or more, a value is over the value limit, or a row does not sort strictly after the one before it by lookup key (branch, encode_key with schema.key_desc, newest seq first). Equal lookup keys count as unsorted. This check is always on. For a delete keep the key columns and set all others to null.
2. Hold pending rows by column, with the three internal columns in front. pending_rows() gives their number. memory_bytes() gives an upper bound for what is held now plus what finish will need, so the caller can keep a Reservation.
3. is_full(): true when the predicted size reaches target_bytes, when 65,536 rows are pending, or when their raw size reaches 4 MiB. Predict from the bytes per row of the block before; for the first block run the picker once when 1,024 rows or target_bytes of raw data are pending. push keeps the numbers up to date, so the call is cheap.
4. picker.rs, pick(column, temperature): take candidates() for the class and temperature. The sample is 1% of the rows but at least 1,024, as runs of 128 neighbours spread evenly from the first row to the last; up to 2,048 rows take all. No random numbers. Ask each candidate's estimate. Return the best two. Estimates within 2% count as equal, and then the one that decodes faster wins, in this fixed order: 2, 14, 7, 3, 4, 12, 8, 5, 6, 13, 9, 1, 10, 11. Hot never gets 10 or 11.
5. Encoding a column: encode with both picks and keep the smaller. If neither is smaller than the fallback of its class (7 for bits, 14 for fixed, 1 for bytes), use the fallback. InvalidArgument from an encoder means "try the next"; any other error stops finish.
6. finish(sealer): choose n rows from the prediction, at least 1 and at most all pending; never more than 65,536 rows or 4 MiB raw unless n is 1. Encode, look at the size of the data block. If it is over 105% of target_bytes, or under 95% while rows remain and no cap was hit, adjust n in proportion, inside the bounds the earlier tries gave, and try again with the same picks, at most 6 tries. Then take the largest try that is not over 105%. If all are over, halve n until it fits or n is 1. One row larger than the target gets a block of its own, up to 16 MiB; beyond that InvalidArgument.
7. The rows after n stay pending for the next block. Document it: before a table, an encryption domain or the input ends, the caller calls finish until pending_rows() is 0. finish with nothing pending is InvalidArgument. If finish fails, for example in the sealer, all rows stay pending and nothing is lost.
8. Long values: a class 8 value over long_value_limit that is not in a key column is encoded as empty. Its table entry has a fixed size, so the data block's size is known before the value is compressed. When n is settled, write the long value blocks in column, then row order behind the data block, and fill in the references. They do not count towards the target. Take statistics from the real values.
9. Batch keys through shortest_separator, over the lookup keys of step 1. Write each key column's descending flag into the header. BlockStats complete, with full first and last lookup keys and padding_bytes.
10. BlockSpec limits: target_bytes 4,096 to 1 MiB, long_value_limit 256 to 65,536. BlockWriter::new cannot return an error, so the first push reports a bad spec or schema as InvalidArgument.

Tests to write:
Read back with open_block, BlockHeader::parse and by_id. BlockReader is built at the same time as this slice.
- prop_writer.rs (property): for schemas (mixed key_desc included) and rows from testkit::generate, the rows of all blocks together equal the input, in order, hot and cold.
- prop_writer.rs: with many more rows than one block, every block but the last is within 5% of the target, unless a cap was hit or one row is larger than 5% of the target. Targets 16 KB, 64 KB and 256 KB.
- prop_writer.rs: the same pushes give the same bytes twice; a hot block never contains encoding 10 or 11.
- prop_writer.rs: on 20 fixed column shapes the kept encoding is at most 5% larger than the smallest of all candidates encoded in full.
- unit: unsorted rows, equal keys, a wrong type and null in a required column are refused and the writer goes on working; one row; one 300 KB row; a delete in a table without nullable columns; 200,000 rows of one repeated value close blocks at the caps; a sealer that fails once loses nothing; a 20 KB text next to short ones.

Check: `cargo xtask check format`

Do not build: BlockReader (M03-S9), segment files or index pages (M05, M06), new encodings, per-block settings beyond BlockSpec.

Done when: no test loses or reorders a row, sizes hold the 5% rule, and output is repeatable byte for byte.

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

## M03-S9 Block reader

- **Kind:** Build
- **Category:** Storage code
- **Stage:** 5
- **Runs after:** M03-S4, M03-S5, M03-S6, M03-S7, M03-S11

### Files

- Change: `crates/format/src/reader.rs`
- Add: `crates/format/tests/prop_reader.rs`
- Add: `crates/format/tests/it_partial_decode.rs`

### How

1. Open a block: check it, decrypt it if needed, read its header.
2. Read one batch of one column, or one single value.
3. Find a key with a search over the first keys of the batches, then inside one batch.
4. Fetch long values only through a source the caller supplies.
5. Count the bytes touched, and test that a point read stays inside one batch per column.

### Why

A point read that decodes the whole block would miss the 20 microsecond rule by far. A reader that panics on one bad byte would take the database down.

### Impact

Blocks can be scanned by batch and searched by key, on any input, without a crash. It unblocks M03-S10, and M05 and M06 read through it. Red tier: it decides which row version a query sees.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S9 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md (signed, final); docs/development-plan/00-contracts.md A2, A4, B1, B3 and B6; DATABASE_SPEC.md 6.3 and 6.5; crates/format/src/block.rs, header.rs, longvalue.rs, reader.rs; crates/format/src/encoding/mod.rs and column.rs; crates/kernels/src/keycmp/mod.rs; crates/base/src/batch.rs and keyenc.rs.

Goal: Read a block safely and touch as little of it as possible: one batch of one column, one value, or the newest visible version of one key.

Files:
  - Change crates/format/src/reader.rs
  - Add crates/format/tests/prop_reader.rs, crates/format/tests/it_partial_decode.rs

Build:
1. open(bytes, opener, scratch): open_block, then BlockHeader::parse. A kind other than data is InvalidArgument. Decode nothing else. bytes may be longer than the block. header() returns the parsed header.
2. Finding a column by id: a search over the descriptors. An unknown id is NotFound { what: "column" }, because the block may be older than the column; the engine decides what that means.
3. read_batch(column, batch, out): clear out, set it to the column's logical type, call the encoding named in the descriptor. The prelude inside the column data must agree with the descriptor in encoding, class, width, rows and nulls, or Corrupt. For Text and Json check UTF-8 once over the batch's bytes and then that every offset lies on a letter border. After any error out is empty, never half filled. A batch past the end is InvalidArgument.
4. read_value(column, row): encodings with random_access use decode_one. Others decode the batch and take one value. Convert to the logical Value (class i64 to Timestamp, class 8 to Text and so on), check UTF-8, and check a decimal against its precision.
5. read_meta(batch, out): the three internal columns into RowMeta. An operation other than 0 or 1, or a negative seq, is Corrupt.
6. Long values: long_ref(column, row) returns Option<LongRef> without any I/O. with_long_values(source) sets a source. When a batch or value holds a long value and a source is set, fetch through LongValues::read, check that the length equals value_len, check UTF-8, and rebuild offsets and bytes with the value in its place. Without a source return InvalidArgument("long value needs a source"). Never return the empty stand-in as if it were the value.
7. decoded_bytes(column, batch): the memory a read_batch will need, from lengths and headers only, so the caller can reserve it. For long values it adds the value lengths.
8. find(branch, key, max_seq): build the target lookup key from branch, encode_key(key, desc) and inverted max_seq. desc comes from the descending flags in the block's header, for the target and for every probed row, so the caller passes no schema. A key with another number of columns or other types is InvalidArgument. Choose the last batch whose batch key is <= target with keycmp::compare. Inside it find the first row >= target by bisection. For a probed row build its lookup key in a reused buffer from the internal columns and key columns through decode_one. If a key column has no random access, decode its batch once and probe in memory. If every row of the batch is smaller, the candidate is row 0 of the next batch, if there is one. Return the candidate only when branch and key are equal to the target's. Its seq is then the newest one <= max_seq. Return delete rows too; the caller reads the operation.
9. find must end after at most 11 probes in a batch even when a damaged block is not sorted. It may then miss, but never loop or panic.
10. No unsafe, no unchecked index. Reused buffers live in the reader, behind a RefCell if needed. BlockReader need not be Sync; say so in its doc comment.

Tests to write:
Build blocks with header::assemble and chosen encodings. BlockWriter is built at the same time as this slice.
- prop_reader.rs (property): random rows with many versions per key over several branches, keys of 1 to 4 columns with mixed directions; find agrees with a linear search over the rows for keys that exist, keys between them, below the first and above the last, and max_seq below, equal to and above each version. Include versions of one key that span two batches, and a key whose first visible version is row 0 of the next batch.
- prop_reader.rs: read_value equals read_batch at every row for all types and encodings, sealed and not.
- prop_reader.rs: with a repaired checksum, any single changed byte in a small block never panics open, read_batch, read_meta, read_value or find.
- it_partial_decode.rs (integration, feature count-touched): 16 batches, 10 columns, hot encodings. find plus read_value on one column touches only that batch of the key and internal columns and of the wanted column, plus shared parts; at most one more batch when the target lies on a border. Other columns count zero bytes.
- unit: text with broken UTF-8 is Corrupt; a long value without a source is an error, with a source it returns the real text; an unknown column is NotFound; out is empty after an error in the middle of a batch.

Check: `cargo xtask check format --fuzz block_open`

Do not build: BlockWriter (M03-S8), reading files, a block cache (M06), skipping blocks by min and max (M06-S9).

Done when: find equals the linear search on all seeds, the byte counter proves partial decoding, and no changed byte causes a panic.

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

## M03-S10 Round trips, golden files and the point read cost

- **Kind:** Build
- **Category:** Tests and wiring
- **Stage:** 6
- **Runs after:** M03-S8, M03-S9

### Files

- Change: `crates/format/src/lib.rs`
- Change: `crates/format/benches/block_decode.rs`
- Change: `crates/format/benches/block_point_read.rs`
- Add: `crates/format/examples/show_block.rs`
- Add: `crates/format/tests/support/seal.rs`
- Add: `crates/format/tests/prop_block.rs`
- Add: `crates/format/tests/golden_block.rs`
- Add: `crates/format/tests/mem_block.rs`
- Add: `crates/format/golden/v1/`
- Add: `fuzz/corpus/block_open/`
- Add: `fuzz/corpus/block_header/`
- Add: `fuzz/corpus/long_value/`
- Add: `fuzz/corpus/decode_ints/`
- Add: `fuzz/corpus/decode_strings/`
- Add: `fuzz/corpus/decode_floats/`

### How

1. Join the writer and the reader and send every type through both.
2. Save one block per encoding as a golden file, with its values in readable text.
3. Use these blocks as the starting inputs of the fuzzers.
4. Bound the memory that writing and hostile reading can take.
5. Measure block decoding and point reads, and add a small program that prints a block.

### Why

Writer and reader were built apart and tested against helpers. Only together can they show that they agree. The golden files then keep every later version honest.

### Impact

The block format is complete and frozen by files. It unblocks M04. Red tier: the golden files define what must stay readable.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M03-S10 of docs/development-plan/M03-block-format.md.

Read first: docs/format.md (signed, final); docs/development-plan/00-contracts.md A4, A5, A7, B1, B3 and C1; docs/testing.md; all of crates/format/src/; crates/testkit/src/golden.rs, generate.rs, alloc.rs and seeds.rs; crates/format/tests/fuzz_quick.rs.

Goal: Prove that writer and reader agree on every type and encoding, freeze version 1 in golden files, and measure decoding and point reads.

Files:
  - Change crates/format/src/lib.rs, crates/format/benches/block_decode.rs, crates/format/benches/block_point_read.rs
  - Add crates/format/examples/show_block.rs, crates/format/tests/support/seal.rs, crates/format/tests/prop_block.rs, crates/format/tests/golden_block.rs, crates/format/tests/mem_block.rs
  - Add crates/format/golden/v1/
  - Add fuzz/corpus/block_open/, fuzz/corpus/block_header/, fuzz/corpus/long_value/, fuzz/corpus/decode_ints/, fuzz/corpus/decode_strings/, fuzz/corpus/decode_floats/

Build:
1. lib.rs: re-export the public API of B3 with BlockHeader, ColumnDesc, BlockStats, LongRef and LongValues. Keep the encoding module public, because M04-S5 measures each encoding through it. Add a crate example that compiles as a doc test: write 3,000 rows, find one key, read one column.
2. tests/support/seal.rs: a Sealer and Opener for tests, XOR with a counter stream and a 16-byte tag over data and additional data. Its first line says that it is not encryption.
3. examples/show_block.rs: `cargo run -p format --example show_block -- <file>` prints the open header, the body header, one line per column (id, type, encoding, bytes, nulls, min, max) and the first 10 rows. On an error it prints the error and exits 1.
4. Golden files in golden/v1/, written through testkit::golden: one block per encoding id, named like 04-frame.blk, plus mixed-hot.blk, mixed-cold.blk, deletes.blk, long-values.blk, one-row.blk, nulls.blk, desc-key.blk (two key columns, the second descending) and sealed.blk. Each holds 1 to 2,500 rows of made-up data, built with header::assemble and a chosen encoding. Next to each a .rows text file: one line per row with branch, seq, operation and values, floats and binary as hex. With GOLDEN_WRITE set, golden_block.rs builds and writes the files once. Otherwise it only decodes every .blk and compares with its .rows. It does not encode again, because a better writer may choose other bytes later. Before you write the files, decode one small block by hand from the hex with docs/format.md and record the steps in the decision file.
5. Corpora: copy the golden blocks to block_open, their bodies to block_header, long value blocks to long_value, and column data with the two leading bytes that fuzz.rs expects to the three decode folders. Keep each folder under 1 MB.
6. benches/block_decode.rs, group block_decode: for hot and cold, blocks of 64 KB with a mixed table of 8 columns, all batches of all columns, bytes of decoded values per second, checksum included. A second set, hot only, one column kind at a time.
7. benches/block_point_read.rs, group block_point_read: 1,000 hot blocks of 64 KB in memory (more than the CPU's inner caches), random existing keys. One operation is open with checksum, find, and read_value for all 8 columns. Also measured apart: open alone, find alone, and a run with 2 columns. Add the same on cold blocks, for information.

Tests to write:
- prop_block.rs (property): testkit::generate schemas and rows of every column type, 1 to 20,000 rows, hot and cold, sealed and not, block targets 16 KB, 64 KB and 256 KB. Every row comes back with the same bits through read_batch; 200 random rows through find and read_value; long values through a source that serves them from EncodedBlock.bytes.
- prop_block.rs: print how often each encoding was chosen over the whole run. Report one that was never chosen; the golden files force each of them anyway.
- prop_block.rs: run this test binary again with KERNELS=scalar as a child process on a fixed seed. Blocks and decoded rows have the same hash.
- golden_block.rs (golden): as in 4. Also, a copy of each block with byte 100 changed is Corrupt, and one with version 2 and a repaired checksum is VersionTooNew.
- mem_block.rs (memory, testkit::alloc): while writing 200 blocks the peak never exceeds the largest value memory_bytes() reported plus 256 KB; while fully reading 5,000 damaged copies of the golden blocks with repaired checksums the peak stays under twice MAX_BATCH_BYTES plus 1 MiB.

Check: `cargo xtask check kernels format --fuzz block_open,block_header,long_value,decode_ints,decode_strings,decode_floats`, then `cargo xtask golden format --check`

Then run `cargo xtask bench block_decode` and `cargo xtask bench block_point_read` once and report the numbers with the machine. The rule "One row can be read from an in-memory hot block in under 20 microseconds" is judged at Gate 1 on the lab machine, not here.

Do not build: comparisons with other formats (M04), new encodings, speed work. If a round trip fails, add the regression test, then stop and report which file of an earlier slice has to change.

Done when: every type and encoding round-trips, the golden files are in place with readable rows, and both benches print numbers.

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

- Run `cargo xtask check kernels format` on the Mac, then `cargo xtask linux cargo xtask check kernels format`. Both must end with `CHECK PASSED`. Read the list of skipped tests: on the Mac it may name AVX2, nothing else.
- Run `KERNELS=scalar cargo xtask check format`. It must pass too, only slower.
- Look at a block. Run `cargo run -p format --example show_block -- crates/format/golden/v1/04-frame.blk`, then `xxd -l 128 crates/format/golden/v1/04-frame.blk`. Find the magic bytes, the version and the row count in the hex with `docs/format.md` beside you. They must match what the program printed.
- Break a block. Copy it with `cp crates/format/golden/v1/04-frame.blk scratch.blk`, change one byte with `printf '\xff' | dd of=scratch.blk bs=1 seek=200 conv=notrunc` (use `\x00` if that byte was already `ff`), and run `show_block` on it. It must print a `Corrupt` error and exit with 1, never show rows. Delete the copy.
- Break the code. On a scratch branch add 1 to the reference in `crates/format/src/encoding/packed.rs`, only in `read_packed`. `cargo xtask check format` must fail in `prop_ints.rs` and in `golden_block.rs`. Throw the branch away.
- Try to replace history. Run `cargo xtask golden format --write v1` after changing one golden file. It must refuse. Restore the file with `git checkout`.
- Fuzz for an hour: `cargo xtask fuzz block_open --secs 3600`. It must end without a crash. Keep any input it finds and open an issue with it.
- Run `cargo xtask bench block_point_read` and `cargo xtask bench block_decode` and note the numbers. The spec's rule is "One row can be read from an in-memory hot block in under 20 microseconds". Gate 1 judges it on the server of window 1 (contracts A12). If your laptop is far above it, talk about it before M04 starts, and long before anything is rented.
