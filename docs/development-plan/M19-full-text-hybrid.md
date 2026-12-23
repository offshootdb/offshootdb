# M19 · Full-text and hybrid search

**Goal:** Find documents by their words, best match first, with the types and functions of PostgreSQL's full-text search. Join word search, vector search and ordinary filters in one query. Every result, down to its score, obeys the snapshot, the branch and row security.<br>
**Phase:** 4, search<br>
**Depends on:** M18<br>
**Spec:** section 5 (rows "Hybrid search" and "Full-text search"), sections 4, 9 (milestone 4) and 10<br>
**Switches:** `experimental.full_text`. Hybrid queries need `experimental.vectors` too<br>
**Reserved ids:** engine tables 90 to 99 (90 used), error codes 1900 to 1999 (1900 and 1901 used), encodings 80 to 95 and block kinds 72 to 79 (none used). The tables of each index get ordinary storage ids from 1,000 up, as vector indexes do<br>
**Goes live when:** Gate 4 is approved in M20. Until then `experimental.full_text` stays off by default.

This file has one slice more than its brief. The types and functions as SQL sees them are M19-S9. It runs alone between the search code and the index work, because it compares everything before it with a real PostgreSQL. So the later slices moved down one stage.

Several slices record answers of a real PostgreSQL 18. The top of `M10-sql-core.md` says how to install it in the Linux machine; the prompts call its folder `PG18_BIN`.

How an index works, in short: for each word there is a list of the documents that hold it. Changing such a list for every new document would make all writers wait for each other at common words. So a writer only adds small rows of its own, one per word. A background task later packs these rows into compressed groups of up to 128 documents. A deleted document gets a mark, and the next clean-up removes it from its groups. A search reads the groups, the new rows and the marks of one snapshot, so it is exact at every moment.

Refused with a clear error, on purpose: `ts_headline`, `ts_rank_cd`, `ts_rewrite`, `ts_stat`, own text search configurations, and `gin` indexes on arrays, JSON or trigrams. Generated columns do not exist yet either; an index on the expression `to_tsvector('english', body)` does the same work.

## Slice map

| Slice | Title | Kind | Stage | Runs after |
|---|---|---|---|---|
| M19-S1 | Scaffold: text search modules and the bytes of a text index | Build | 1 | none |
| M19-S2 | Words, stems, tsvector and tsquery | Build | 2 | M19-S1 |
| M19-S3 | Postings and index maintenance | Build | 2 | M19-S1 |
| M19-S4 | Ranking and top-k | Build | 2 | M19-S1 |
| M19-S9 | Text search types and functions in SQL | Build | 3 | M19-S2, M19-S4 |
| M19-S5 | SQL: @@, GIN, ranking functions, planner rule | Build | 4 | M19-S3, M19-S4, M19-S9 |
| M19-S6 | Hybrid queries | Build | 4 | M19-S9 |
| M19-S7 | Snapshots, branches and row security in search | Build | 5 | M19-S5, M19-S6 |
| M19-S8 | Judge the search results | Owner | 6 | M19-S7 |

## M19-S1 Scaffold: text search modules and the bytes of a text index

- **Kind:** Build
- **Category:** Scaffold
- **Stage:** 1
- **Runs after:** none

### Files

- Change: `Cargo.toml`
- Change: `Cargo.lock`
- Change: `fuzz/Cargo.toml`
- Change: `fuzz/Cargo.lock`
- Change: `docs/catalog.md`
- Add: `docs/full-text.md`
- Change: `crates/base/src/error.rs`
- Change: `crates/base/src/settings/mod.rs`
- Change: `crates/base/src/settings/experimental.rs`
- Add: `crates/base/src/settings/text.rs`
- Change: `crates/search/Cargo.toml`
- Change: `crates/search/src/lib.rs`
- Change: `crates/search/src/fuzz.rs`
- Change: `crates/search/src/vector/host.rs`
- Add: `crates/search/src/hybrid.rs`
- Add: `crates/search/src/text/mod.rs`
- Add: `crates/search/src/text/def.rs`
- Add: `crates/search/src/text/host.rs`
- Add: `crates/search/src/text/tokenize.rs`
- Add: `crates/search/src/text/config.rs`
- Add: `crates/search/src/text/stem.rs`
- Add: `crates/search/src/text/tsvector.rs`
- Add: `crates/search/src/text/tsquery.rs`
- Add: `crates/search/src/text/matching.rs`
- Add: `crates/search/src/text/postings.rs`
- Add: `crates/search/src/text/store.rs`
- Add: `crates/search/src/text/maintain.rs`
- Add: `crates/search/src/text/pack.rs`
- Add: `crates/search/src/text/merge.rs`
- Add: `crates/search/src/text/check.rs`
- Add: `crates/search/src/text/score.rs`
- Add: `crates/search/src/text/stats.rs`
- Add: `crates/search/src/text/topk.rs`
- Add: `crates/search/src/text/background.rs`
- Add: `crates/search/benches/text_words.rs`
- Add: `crates/search/benches/text_index.rs`
- Add: `crates/search/benches/text_search.rs`
- Change: `crates/search/tests/fuzz_quick.rs`
- Add: `crates/search/tests/support/texts.rs`
- Add: `crates/search/tests/prop_text_forms.rs`
- Add: `crates/search/tests/golden_text.rs`
- Add: `crates/search/golden/v1/text-index.rows`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/catalog/info.rs`
- Change: `crates/sql/src/catalog/tables.rs`
- Change: `crates/sql/src/catalog/bootstrap.rs`
- Change: `crates/sql/src/catalog/lookup.rs`
- Change: `crates/sql/src/catalog/ddl.rs`
- Change: `crates/sql/src/types/mod.rs`
- Change: `crates/sql/src/syscat/mod.rs`
- Change: `crates/sql/src/expr/func.rs`
- Change: `crates/sql/src/bind/mod.rs`
- Change: `crates/sql/src/bind/select.rs`
- Change: `crates/sql/src/bind/expr.rs`
- Change: `crates/sql/src/index/mod.rs`
- Change: `crates/sql/src/plan/logical.rs`
- Change: `crates/sql/src/plan/physical.rs`
- Change: `crates/sql/src/plan/lower.rs`
- Change: `crates/sql/src/opt/mod.rs`
- Change: `crates/sql/src/opt/rules.rs`
- Change: `crates/sql/src/opt/decorrelate.rs`
- Change: `crates/sql/src/opt/estimate.rs`
- Change: `crates/sql/src/opt/cost.rs`
- Change: `crates/sql/src/opt/choose.rs`
- Change: `crates/sql/src/opt/explain.rs`
- Change: `crates/sql/src/exec/mod.rs`
- Change: `crates/sql/src/exec/build.rs`
- Change: `crates/sql/src/rls/apply.rs`
- Add: `crates/sql/src/types/textsearch.rs`
- Add: `crates/sql/src/syscat/textsearch.rs`
- Add: `crates/sql/src/expr/func/textfn.rs`
- Add: `crates/sql/src/bind/textquery.rs`
- Add: `crates/sql/src/bind/hybrid.rs`
- Add: `crates/sql/src/index/text.rs`
- Add: `crates/sql/src/opt/text_rule.rs`
- Add: `crates/sql/src/opt/hybrid_rule.rs`
- Add: `crates/sql/src/exec/textscan.rs`
- Add: `crates/sql/src/exec/hybrid.rs`
- Add: `crates/sql/tests/golden_catalog_m19.rs`
- Add: `crates/sql/golden/v1/catalog-m19.rows`
- Add: `fuzz/fuzz_targets/text_words.rs`
- Add: `fuzz/fuzz_targets/text_forms.rs`
- Add: `fuzz/fuzz_targets/text_rows.rs`

### How

1. Create every module of the milestone with its final signatures.
2. Write `docs/full-text.md`: how a document's words and a query are stored, the five tables of an index, and the four rules that keep them right.
3. Finish exactly the code that decides these bytes, with a golden file.
4. Add the catalog row, settings, switch, fuzz targets and empty benchmarks.
5. Give the planner two new steps that later slices fill, so these slices never touch the same file.

### Why

Three slices build next at the same time and meet in the same rows on disk. If each had its own idea of what a mark or a waiting document means, a search would show deleted rows or lose new ones, and nobody would get an error.

### Impact

M19-S2, M19-S3 and M19-S4 can start together. A database without text search is stored as before. Red tier: new rows on disk. Merging it is your sign-off of `docs/full-text.md`, so read that document first, above all its four rules.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S1 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/development-plan/00-contracts.md A1 to A6, B0 to B2, B5, B9, B14, B17, B21, B22, C1; docs/vectors.md; docs/catalog.md; docs/decisions/M18-S1.md, M18-S5.md; crates/search/src/vector/def.rs, host.rs, store.rs (patterns); crates/sql/src/catalog/, database.rs, index/vector.rs, opt/choose.rs, rls/apply.rs.

Goal: Fix the bytes of the two text types and of a text index, finish what later slices share, give every other module its signatures.

This narrows contracts B17 on purpose: an index is five engine tables, because a writer must never rewrite a group that others write too.

Files:
  - Change Cargo.toml, Cargo.lock, fuzz/Cargo.toml, fuzz/Cargo.lock, docs/catalog.md, crates/base/src/error.rs, crates/base/src/settings/mod.rs, crates/base/src/settings/experimental.rs, crates/search/Cargo.toml, crates/search/src/lib.rs, crates/search/src/fuzz.rs, crates/search/src/vector/host.rs, crates/search/tests/fuzz_quick.rs
  - Add docs/full-text.md, crates/base/src/settings/text.rs, crates/search/src/hybrid.rs, crates/search/src/text/mod.rs, crates/search/src/text/def.rs, crates/search/src/text/host.rs, crates/search/src/text/tokenize.rs, crates/search/src/text/config.rs, crates/search/src/text/stem.rs, crates/search/src/text/tsvector.rs, crates/search/src/text/tsquery.rs, crates/search/src/text/matching.rs, crates/search/src/text/postings.rs, crates/search/src/text/store.rs
  - Add crates/search/src/text/maintain.rs, crates/search/src/text/pack.rs, crates/search/src/text/merge.rs, crates/search/src/text/check.rs, crates/search/src/text/score.rs, crates/search/src/text/stats.rs, crates/search/src/text/topk.rs, crates/search/src/text/background.rs
  - Add crates/search/benches/text_words.rs, crates/search/benches/text_index.rs, crates/search/benches/text_search.rs, crates/search/tests/support/texts.rs, crates/search/tests/prop_text_forms.rs, crates/search/tests/golden_text.rs, crates/search/golden/v1/text-index.rows
  - Change crates/sql/src/database.rs, crates/sql/src/catalog/info.rs, crates/sql/src/catalog/tables.rs, crates/sql/src/catalog/bootstrap.rs, crates/sql/src/catalog/lookup.rs, crates/sql/src/catalog/ddl.rs, crates/sql/src/types/mod.rs, crates/sql/src/syscat/mod.rs, crates/sql/src/expr/func.rs, crates/sql/src/bind/mod.rs, crates/sql/src/bind/select.rs, crates/sql/src/bind/expr.rs, crates/sql/src/index/mod.rs
  - Change crates/sql/src/plan/logical.rs, crates/sql/src/plan/physical.rs, crates/sql/src/plan/lower.rs, crates/sql/src/opt/mod.rs, crates/sql/src/opt/rules.rs, crates/sql/src/opt/decorrelate.rs, crates/sql/src/opt/estimate.rs, crates/sql/src/opt/cost.rs, crates/sql/src/opt/choose.rs, crates/sql/src/opt/explain.rs, crates/sql/src/exec/mod.rs, crates/sql/src/exec/build.rs, crates/sql/src/rls/apply.rs
  - Add crates/sql/src/types/textsearch.rs, crates/sql/src/syscat/textsearch.rs, crates/sql/src/expr/func/textfn.rs, crates/sql/src/bind/textquery.rs, crates/sql/src/bind/hybrid.rs, crates/sql/src/index/text.rs, crates/sql/src/opt/text_rule.rs, crates/sql/src/opt/hybrid_rule.rs, crates/sql/src/exec/textscan.rs, crates/sql/src/exec/hybrid.rs
  - Add crates/sql/tests/golden_catalog_m19.rs, crates/sql/golden/v1/catalog-m19.rows, fuzz/fuzz_targets/text_words.rs, fuzz/fuzz_targets/text_forms.rs, fuzz/fuzz_targets/text_rows.rs

Build:
1. Settings text (default; range): fresh_rows (2,000; 100 to 1,000,000), build_bytes (4 MB; 2 MB to 64 GB), search_bytes (3 MB; 1 MB to 1 GB), background (true), sweep_minutes (1,440); per session bm25_k1 (1.2; 0 to 10), bm25_b (0.75; 0 to 1), hybrid_depth (100; 10 to 10,000). Corrupt "text index" 1900, "text value" 1901. Set the built flag. Pin rust-stemmers, unicode-segmentation.
2. docs/full-text.md, first line "Status: draft until the owner merges M19-S1", describes 3 to 7; that code is complete.
3. tsvector.rs, a Bytes value: version u8 = 1, three zero bytes, count u32; per lexeme text_end u32 and pos_end u32; lexeme bytes; positions u16. Lexemes: UTF-8, 1 to 2,046 bytes, unique, in byte order. A position is 1 to 16,383 with its label in the top two bits (A 3, B 2, C 1, D 0), rising, at most 256 per lexeme. At most 1,048,575 bytes. TsVec::open checks all; doc_len = positions, a lexeme without any counting 1. TsVecBuilder.
4. tsquery.rs: version u8 = 1, node count u16, nodes in prefix order, left operand first: 1 lexeme (label mask u8, prefix u8, length u16, bytes), 2 not, 3 and, 4 or, 5 phrase (distance u16). At most 1,000 deep; read with a loop. operands(): the different (lexeme, prefix, mask) in byte order, marked when only under not.
5. store.rs, schemas and row structs. A domain column comes first in all five.
   groups: term Bytes, first I64; last I64, n I32, max_tf I32, min_len I32, body Bytes (when at most 96 bytes, else null).
   bodies: term, first; body.
   fresh: term, number I64, rest of the row key; len I32, positions Bytes.
   docs: row key; number I64, len I32, lexemes I32.
   numbers: number I64; row Bytes (encode_key of the rest of the row key); on row 0 only: next, docs, len, loose I64, filled_to, merged_to Bytes.
   block_bytes 16 KB, bodies 32 KB. Column ids as in docs/vectors.md.
6. postings.rs, encode_group and decode_group: flags u8 (1 positions, 2 labels), bit widths u8 for gaps, counts, lengths, positions; then streams, lowest bit first, each from a new byte: gap - 1 between numbers, positions per document (0: none stored), len - min_len, positions as the first and then difference - 1, labels of 2 bits. At most 128 documents and 8,000 bytes.
7. The four rules, also the doc comment of text/mod.rs:
   (a) A row with a vector has one docs row. Number 0, waiting: one fresh row (term, 0, key) for each lexeme and one for the empty term. Number n, packed: all its postings are in groups under n, numbers n names it, and no fresh row has 0.
   (b) A number in a group whose document changed or went has a mark, the fresh row (term, n, key), for each of its terms until the group is rewritten.
   (c) Documents with a term = sum of n over groups + waiting rows - marks. All documents = docs of row 0 + waiting rows - marks of the empty term; the same with len.
   (d) Writers write fresh and docs and delete from numbers. Only build and background write the rest. A number is never used twice.
8. def.rs: TextDef (ids, key, domain, text_version), TextIndex { def, domain }. mod.rs: TEXT_VERSION = 1. host.rs: OpSink { push(op), finish() -> bool: commits any size and frees locks; false: conflict, nothing written }; TextHost { begin -> Arc<dyn TableReads>, lock(keys) -> Vec<bool>, changed(table, keys, since) -> Vec<bool>, sink(view), check }; DocSource { vectors(reads, keys), scan(reads, after) } for stored vectors. vector/host.rs: TableReads gains scan_many, by default one scan after another.
9. Catalog, complete: 90 text_indexes: index; bodies, fresh, docs, numbers, text_version, format. groups is the storage in row 22, with method gin. CatalogWriter adds and drops them, all five storages to 26. It also registers table 90 for the first tsvector or tsquery column, and sets the format in table 20 to 4; accept 1 to 4. Database::open with 90 registered and the switch off is NotSupported("experimental.full_text").
10. Plans: physical TextScan and TextStats; HybridRank, logical and physical, whose three child plans apply.rs protects one by one. choose.rs asks text_rule and hybrid_rule, which return None; build.rs and explain.rs ask exec/textscan.rs and exec/hybrid.rs for operator and text. bind/expr.rs hands bm25 and hybrid_rank to textquery.rs and hybrid.rs; select.rs calls both once LIMIT is bound.
11. fuzz.rs complete. Empty bench groups. The rest: stubs naming their slice.

Tests to write:
- prop_text_forms.rs (property): all forms round-trip; a cut or flipped byte is an error or another valid value.
- golden_text.rs, golden_catalog_m19.rs (golden). support/texts.rs: a TextHost on Sim, a DocSource over stored vectors, documents of made-up words by Zipf.

Check: `cargo xtask check base search sql --sim catalog --fuzz text_words,text_forms,text_rows,catalog_row`

Do not build: any stub's body.

Done when: the check passes and no parallel slice needs a mod.rs or Cargo.toml.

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

## M19-S2 Words, stems, tsvector and tsquery

- **Kind:** Build
- **Category:** Search code
- **Stage:** 2
- **Runs after:** M19-S1

### Files

- Change: `crates/search/src/text/tokenize.rs`
- Change: `crates/search/src/text/config.rs`
- Change: `crates/search/src/text/stem.rs`
- Change: `crates/search/src/text/tsvector.rs`
- Change: `crates/search/src/text/tsquery.rs`
- Change: `crates/search/benches/text_words.rs`
- Add: `crates/search/data/stop/`
- Add: `crates/search/tests/it_words_pg.rs`
- Add: `crates/search/tests/it_text_forms_pg.rs`
- Add: `crates/search/tests/prop_words.rs`
- Add: `crates/search/tests/golden_words.rs`
- Add: `crates/search/golden/v1/words.tsv`
- Add: `crates/search/tests/fixtures/pg18-words.cases`
- Add: `crates/search/tests/fixtures/pg18-words.tsv`
- Add: `crates/search/tests/fixtures/pg18-text-forms.cases`
- Add: `crates/search/tests/fixtures/pg18-text-forms.tsv`
- Add: `fuzz/corpus/text_words/`
- Add: `fuzz/corpus/text_forms/`

### How

1. Cut a text into words, numbers, addresses and so on, with PostgreSQL's names for these kinds.
2. Bring each word to its base form with the rules of its language, and leave out words such as "the".
3. Read and write the two types as text and in binary form.
4. Turn what a person types into a query, in the four ways PostgreSQL offers.
5. Compare each step with recorded answers of a real PostgreSQL, and list what differs.

### Why

A document is found only if its words and the words of the question are treated in the same way. And an index keeps these words for years, so a new version of a library must not change them without anybody noticing.

### Impact

Text becomes words and questions become queries, in 19 configurations. It unblocks M19-S9. Red tier: these words are stored in indexes. Read the list of differences in `docs/decisions/M19-S2.md`, and the licence question at the top of the prompt.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S2 of docs/development-plan/M19-full-text-hybrid.md.

Answers from the owner (fill in before pasting). If one is empty, stop and ask.
- Ship the stop word lists of PostgreSQL 18 as data, with its licence text (yes or no): ____
- Answered by (GitHub login) and date: ____

Read first: docs/full-text.md; docs/development-plan/00-contracts.md A2, A4, B17 and B23; DATABASE_SPEC.md 8; crates/search/src/text/ (the stored forms in tsvector.rs and tsquery.rs are complete); compat/pgdiff/record.sh and README.md; PostgreSQL 18 documentation, chapters 8.11, 12.1 to 12.3, 12.5 and 12.6. Behaviour only: do not open PostgreSQL's source.

Goal: Turn text into tsvector and questions into tsquery as PostgreSQL 18 does, and list every difference that stays.

Files:
  - Change crates/search/src/text/tokenize.rs, crates/search/src/text/config.rs, crates/search/src/text/stem.rs, crates/search/src/text/tsvector.rs, crates/search/src/text/tsquery.rs, crates/search/benches/text_words.rs
  - Add crates/search/data/stop/, crates/search/tests/it_words_pg.rs, crates/search/tests/it_text_forms_pg.rs, crates/search/tests/prop_words.rs, crates/search/tests/golden_words.rs, crates/search/golden/v1/words.tsv
  - Add crates/search/tests/fixtures/pg18-words.cases, crates/search/tests/fixtures/pg18-words.tsv, crates/search/tests/fixtures/pg18-text-forms.cases, crates/search/tests/fixtures/pg18-text-forms.tsv, fuzz/corpus/text_words/, fuzz/corpus/text_forms/

Build:
1. config.rs: simple and the languages of rust-stemmers, with pg_catalog in front or not. A language that only PostgreSQL has is 0A000 `text search configuration "basque" is not supported`; an unknown name 42704. Each names a dictionary for ASCII words and one for other words; they differ for Russian. Record pg_ts_config_map of PostgreSQL and follow it.
2. data/stop/: copy the .stop files of these languages from share/postgresql/18/tsearch_data unchanged, with PostgreSQL's COPYRIGHT beside them, and build them in with include_str!. A language without a file has no stop words. If the owner said no, stop and ask which lists to use.
3. tokenize.rs: tokens(text) -> iterator of { kind, start, end }, borrowing the text, in time linear to its length, without recursion. Kinds with PostgreSQL's names and numbers: asciiword, word, numword, asciihword, hword, numhword, their parts, email, protocol, url, host, url_path, file, sfloat, float, int, uint, version, tag, entity, blank. A hyphenated word gives the whole, then its parts. Letters and digits come from the Unicode properties in std; combining marks stay with their letter. Runs of Han, Kana, Thai, Lao, Khmer or Burmese are cut with unicode-segmentation. PostgreSQL keeps such a run as one word, which nobody can search; this is our one planned difference.
4. stem.rs: lexize(dictionary, word) -> Keep(text) or Stop: lower case by character, stop list, then the stemmer; a word over 1,000 bytes is not stemmed. Word kinds use the language, all others simple. blank, tag, entity and protocol are not indexed.
5. to_vector(config, text, charge) -> Result<(Vec<u8>, notices)>. Each indexed token takes the next position, stop words too. Positions stop at 16,383, 256 per lexeme are kept. A word over 2,046 bytes is skipped with PostgreSQL's notice. A result over the limit of the stored form is 54000 `string is too long for tsvector`. charge(bytes) runs before anything grows.
6. tsvector.rs, text: 'fat':2A,4 'rat':3 with quotes always on output, quotes and backslashes doubled. Input as chapter 8.11 describes: lexemes with or without quotes, any order, repeats joined, the higher label wins at one position. Bad text is 42601 `syntax error in tsvector`, without the value (contracts A2).
7. tsquery.rs, text: & | ! <-> <N> and brackets, :* and :AB behind a lexeme, output with PostgreSQL's brackets and spaces. NOT binds tightest, then phrase, AND, OR. Bad text is 42601 `syntax error in tsquery`. Explicit stack; over 1,000 levels 54001.
8. to_query(config, text, mode): Plain joins with &, Phrase with <-> and the distances that dropped stop words leave, Web knows quotes, or, and minus, and never fails, Tsquery reads operators first and then normalises each operand. Removing stop words follows chapter 12.3.2; the recorded answers settle the details. An empty result comes with PostgreSQL's notice.
9. Binary, for tsvector and tsquery as PostgreSQL's send and receive functions: big-endian counts, strings that end in a zero byte. Check every count against the bytes left before allocating. Bad input is 22P03.
10. TEXT_VERSION: golden_words.rs compares 4,000 words and 200 texts with words.tsv, made by our own code. Its message says: if this fails after an update of a library, TEXT_VERSION must go up, because every text index has to be built again.

Tests to write:
- pg18-words.cases: 500 token cases through ts_parse, 300 through to_tsvector, and per language 2,000 words of the Snowball project's sample vocabulary (repository snowball-data; check its licence and note the commit) through ts_lexize. If no PostgreSQL 18 is at hand, stop and ask. Never write a .tsv by hand.
- it_words_pg.rs: tokens and vectors equal. For stems print the share of equal words per language and list the others in M19-S2.md; PostgreSQL 18 may use a newer Snowball. A different stem is no wrong answer, since documents and questions get the same one.
- it_text_forms_pg.rs: 500 cases of input, output, all four query modes, and binary forms as hex: equal text and SQLSTATE. A difference stays only with a reason in M19-S2.md.
- prop_words.rs (property): random Unicode text: tokens cover it without gap or overlap and lie on character borders; printing and reading a vector or query gives the same bytes; 1 MB of one letter, of hyphens, of "a." and of "<" each end within 200 ms in a release build.
- fuzz corpora from the fixtures.

Check: `cargo xtask check search --fuzz text_words,text_forms`

Hot path: `cargo xtask bench text_words` (to_vector of 1 MB of English in documents of 2 KB). Save the first numbers with --save before.

Do not build: whether a document matches (M19-S4), SQL functions (M19-S9), synonym or ispell dictionaries, own configurations.

Done when: every recorded answer matches or has its reason in M19-S2.md, and no text can make the parser slow or fail.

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

## M19-S3 Postings and index maintenance

- **Kind:** Build
- **Category:** Search code
- **Stage:** 2
- **Runs after:** M19-S1

### Files

- Change: `crates/search/src/text/postings.rs`
- Change: `crates/search/src/text/store.rs`
- Change: `crates/search/src/text/maintain.rs`
- Change: `crates/search/src/text/pack.rs`
- Change: `crates/search/src/text/merge.rs`
- Change: `crates/search/src/text/check.rs`
- Change: `crates/search/benches/text_index.rs`
- Add: `crates/search/tests/prop_postings.rs`
- Add: `crates/search/tests/model_text_index.rs`
- Add: `crates/search/tests/it_text_build.rs`
- Add: `crates/search/tests/crash_text_index.rs`
- Add: `crates/search/tests/mem_text_index.rs`
- Add: `fuzz/corpus/text_rows/`

### How

1. For each changed row write one small entry per word, in the same commit. Two writers never touch the same entry.
2. Pack waiting documents into compressed groups. Do the slow part without any lock, then lock the rows for a moment and look whether one changed meanwhile.
3. If one did change, mark it at once in the groups just made, instead of starting again.
4. From time to time join small groups and remove marked documents.
5. Build an index for existing rows with the same packing step, and write a checker that compares the whole index with the table.

### Why

A word like "order" stands in every second document. If each new document had to change the list of that word, only one session could write at a time. And an entry that is missing or left over gives a wrong search result without an error.

### Impact

Index entries follow rows exactly, on every branch, beside running writers. It unblocks M19-S5. Red tier: stored data, and it deletes entries. Read `maintain.rs` and step 4 of the prompt against the four rules in `docs/full-text.md`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S3 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/full-text.md (bytes and rules (a) to (d), final); docs/development-plan/00-contracts.md A2 to A4, B2, B5, B7, B10, B17, C6; crates/search/src/text/ (def.rs, host.rs, store.rs, postings.rs, tsvector.rs are complete) and tests/support/texts.rs; docs/decisions/M18-S5.md; crates/engine/src/bulk.rs. Paper: Büttcher and Clarke, "Indexing Time vs. Query Time Trade-offs" (2005).

Goal: Keep a text index equal to its table in every commit, pack it, and build it for existing rows, beside writers, in fixed memory.

Files:
  - Change crates/search/src/text/postings.rs, crates/search/src/text/store.rs, crates/search/src/text/maintain.rs, crates/search/src/text/pack.rs, crates/search/src/text/merge.rs, crates/search/src/text/check.rs, crates/search/benches/text_index.rs
  - Add crates/search/tests/prop_postings.rs, crates/search/tests/model_text_index.rs, crates/search/tests/it_text_build.rs, crates/search/tests/crash_text_index.rs, crates/search/tests/mem_text_index.rs, fuzz/corpus/text_rows/

Build:
1. postings.rs: a faster decode_group, same output: one loop per bit width, positions only when asked. store.rs: a bad row is Corrupt { what: "text index" }.
2. maintain::entries(cx, changes: &[RowChange { key, old, new }], out: &mut dyn FnMut(WriteOp) -> Result<()>), old and new being stored vectors or None. Ops go out one by one: a row can hold 100,000 lexemes.
   - No old vector: Put docs with number 0, one fresh row per lexeme with positions and len, and one for the empty term. No read.
   - Else one get_many on docs. No row there: the build has not come so far, so go on as without an old vector. len or lexemes unlike the old vector: Corrupt, since a wrong list would leave ghosts.
   - Equal vectors and a docs row: nothing.
   - Number 0: Delete the fresh rows of lexemes that went, Put those that differ in positions or len.
   - Number n: a mark (term, n, key) for each old lexeme and, with the old len, for the empty term; Delete numbers n; then rows as for a new vector.
   - No new vector: Delete docs, and deletes or marks as above.
   A key over MAX_KEY_BYTES is 54000 `index row size exceeds maximum 2704 for index "i"`.
3. pack.rs, Packer { new(def, domain, next, sink), push(key, vector) -> full, finish }: gives rising numbers, collects postings in one WorkMemory of text.build_bytes, sorts by term and number, writes groups. M19-S5 uses it too.
4. pack::round(host, source, from, cx) -> Result<Round { packed, left, more }>. from is Waiting (rows of the empty term with number 0) or Table (rows after filled_to without a docs row; walk both tables side by side).
   a. host.begin(), row 0, up to 2,048 documents while memory lasts, vectors from DocSource at this view; their groups go into host.sink(). No lock is held yet.
   b. host.lock(keys), then host.changed for those it gave: on docs for Waiting, on the user's table for Table.
   c. Locked and unchanged: Put docs and numbers; for Waiting Delete the fresh rows with 0.
   d. Every other one is in the groups already: write a mark for each of its lexemes, not for the empty term, and do not count it. Its number is born dead (rule (b)); its writer owns the real entry.
   e. Row 0: next, docs, len, loose; for Table also filled_to, never past the first row that lock refused, since its writer may roll back.
   f. finish(). On false start again on a new view with half as many, at most 5 times, then Conflict.
5. merge::round(host, cx) -> More or Done, from merged_to on: walk groups and fresh side by side by term. First subtract the marks of the empty term from docs and len, and delete them. For other terms rewrite groups with a marked number, join neighbours that together have at most 128 documents and 7,000 bytes, delete the marks used. A mark without its number in a group is Corrupt. Commit after the term that passes half of buffer.max_commit_bytes. A pass starts with loose = 0 and ends with merged_to = null. No writer writes a group, so no locks.
6. merge::due(row 0, waiting, marks): Pack when waiting >= text.fresh_rows; Merge when loose >= max(8 * fresh_rows, docs / 4) or marks >= max(fresh_rows, docs / 8); else None.
7. pack::Build::step(host, source, cx) -> More | Wait(Mono) | Done(report): rounds from Table; when only refused rows are left wait 1 ms, doubling to 100 ms; one merge pass; filled_to = null; domain after domain. After a crash it goes on from filled_to.
8. check::verify(reads, index, source) -> Result<TextReport { rows, documents, waiting, marks, groups, bad_documents, bad_groups, bad_terms }>, in fixed memory: hash each (term, number or key, positions, len) to 128 bits and add it to one of 1,024 sums, chosen by the term, once from table and docs, once from waiting rows and live numbers in groups. The sums, rule (c), numbers and row 0 must agree.
9. host.check() in every round. Logs and errors hold counts, never a term or key.

Tests to write:
- prop_postings.rs (property): all group sizes, gaps to 2^40, 0 to 256 positions, fast against simple.
- model_text_index.rs (model): random inserts, changes, deletes, the same key again, null and empty vectors, on up to 5 branches and old snapshots, pack and merge rounds in between, with and without a domain, keys of int, uuid, two texts. Every 20 steps verify is clean and 20 terms give the model's documents.
- it_text_build.rs (Sim tasks): 6 writers beside build and packing; long locks, rolled back; an update that keeps the vector, before and after the build passed; a delete ahead of it; cancel. verify is clean, no writer fails.
- crash_text_index.rs, suite "text_index": the same with up to 5 power cuts.
- mem_text_index.rs (memory): 100,000 documents of 200 words, and one of 1 MB, build and pack with 4 MB: heap peak at most 5 MB beyond the engine's own.
- unit: the op list of each case in 2.

Check: `cargo xtask check search --sim text_index --fuzz text_rows`

Hot path: `cargo xtask bench text_index` (decode; build 20,000 documents; bytes per posting). Save the first numbers.

Do not build: search (M19-S4), SQL and real locks (M19-S5), the task (M19-S7).

Done when: verify is clean on every seed, and packing never makes a writer fail.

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

## M19-S4 Ranking and top-k

- **Kind:** Build
- **Category:** Search code
- **Stage:** 2
- **Runs after:** M19-S1

### Files

- Change: `crates/search/src/text/matching.rs`
- Change: `crates/search/src/text/score.rs`
- Change: `crates/search/src/text/stats.rs`
- Change: `crates/search/src/text/topk.rs`
- Change: `crates/search/benches/text_search.rs`
- Add: `crates/search/tests/support/text_shapes.rs`
- Add: `crates/search/tests/prop_matching.rs`
- Add: `crates/search/tests/prop_topk.rs`
- Add: `crates/search/tests/it_topk.rs`
- Add: `crates/search/tests/it_matching_pg.rs`
- Add: `crates/search/tests/mem_topk.rs`
- Add: `crates/search/tests/fixtures/pg18-matching.cases`
- Add: `crates/search/tests/fixtures/pg18-matching.tsv`

### How

1. Decide whether a document matches a query, phrases included, by PostgreSQL's rules.
2. Score it with BM25, which counts how often a word stands there, how long the document is and how rare the word is.
3. Read a small table of contents of each word's list first. It says how good the best document of each group can be.
4. Skip every group that cannot reach the best results found so far, without reading it.
5. Test the filter before a document may take a place in the result.

### Why

A common word stands in hundreds of thousands of documents. Scoring all of them for ten results wastes nearly all the work. But a shortcut that drops one right result would be a wrong answer, so each shortcut must be provably safe.

### Impact

The best documents for a query come back from the index, exactly as if every document had been scored. It unblocks M19-S9 and M19-S5. Amber tier: it only reads. Read how a group is skipped, and the test that compares with scoring everything.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S4 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/full-text.md (bytes and rules (a) to (d), final); docs/development-plan/00-contracts.md A2 to A4, B2, B5, B14, B17 and C6; crates/search/src/text/ (def.rs, host.rs, store.rs, postings.rs, tsvector.rs and tsquery.rs are complete); crates/search/src/vector/host.rs (TableReads, RowFilter); docs/decisions/M18-S6.md and M18-S10.md; PostgreSQL 18 documentation, chapters 8.11.2 and 12.1.2. Papers: Robertson and Zaragoza, "The Probabilistic Relevance Framework: BM25 and Beyond" (2009); Ding and Suel, "Faster Top-k Document Retrieval Using Block-Max Indexes" (2011).

Goal: Say whether a document matches, score it, and return the k best of one snapshot that pass a filter, with exactly the scores that a look at every document gives.

Files:
  - Change crates/search/src/text/matching.rs, crates/search/src/text/score.rs, crates/search/src/text/stats.rs, crates/search/src/text/topk.rs, crates/search/benches/text_search.rs
  - Add crates/search/tests/support/text_shapes.rs, crates/search/tests/prop_matching.rs, crates/search/tests/prop_topk.rs, crates/search/tests/it_topk.rs, crates/search/tests/it_matching_pg.rs, crates/search/tests/mem_topk.rs, crates/search/tests/fixtures/pg18-matching.cases, crates/search/tests/fixtures/pg18-matching.tsv

M19-S2 and M19-S3 are built at the same time. Build queries and vectors from their stored forms. An "operand" is one entry of Query::operands().

Build:
1. matching.rs: trait Lookup { find(operand) -> one list of positions per lexeme it matches }, for a TsVec and for decoded postings. matches(query, lookup) -> bool, with an explicit stack. A label mask keeps only positions with these labels. Phrase: each node gives a set of end positions, a width, and whether the set means "everywhere but here"; AND, OR and NOT inside a phrase work on these sets. The distance is exact; 0 means the same position. Lexemes without positions form no phrase. The recorded answers settle each corner.
2. needs_lexeme(query): false when a document with none of the lexemes would match, as for !a or a | !b; then no index can help. required(query): operands that every match holds.
3. score.rs, bm25 in f64: idf = ln(1 + (docs - df + 0.5) / (df + 0.5)); part = idf * tf * (k1 + 1) / (tf + k1 * (1 - b + b * len / avg)), avg = total len / docs. tf is the sum of the weights of the operand's positions, 1 each by default; a lexeme without positions counts once, as label D. Add the parts in operand order, without operands that stand only under not. No documents: 0.
4. stats.rs: Corpus { docs, len, df per operand }, add(vector), merge, a stored form for SQL. from_index(reads, index, query) by rule (c). df counts documents that hold the lexeme, whatever its labels; for a prefix, at least one of its lexemes. Both ways of counting must agree.
5. topk.rs: search(reads, index, source, query, params { k, rank: Bm25 { corpus, weights, k1, b } | Each(&dyn Fn(&dyn Lookup, len) -> f64), filter, row_limit }) -> TextOutcome { hits, complete, stats }. The caller gives the corpus and so decides whose documents count. One reservation of at most text.search_bytes; if refused, complete = false and the caller looks at every row.
6. Open: one scan_many over groups for all operands: first, last, max_tf, min_len of each group in memory. One over fresh: marks as sorted numbers.
7. Waiting documents: merge the rows of all operands by row key, match, score.
8. Packed documents: cut the numbers into intervals at the borders of groups, so that each operand has one group or none in it. The bound is the sum of bm25 parts at (largest weight * max_tf, min_len), times 1 + 1e-12 for rounding. Pass over an interval when a required operand has no group there, or when k hits are found and the bound is not above the k-th score. Collect intervals until their bodies make 32 groups, then 64, up to a third of the memory; read them with one scan_many, test each bound again, score. Leave out marked numbers. Take candidates from the shortest required list, else from all lists.
9. Filter: up to 128 candidates that could enter wait together. Read their numbers rows, then the user's rows, and call keep. Only a row that passes enters the result or raises the k-th score. After row_limit rows stop with complete = false.
10. Each has no bound, so every match is scored. ts_rank will use it (M19-S9, M19-S5).
11. A prefix operand: one bit per number for all its lexemes, marked ones cleared, and the waiting keys. Read every candidate of such a query through DocSource::vectors, then match and score it.
12. Equal scores: any of these rows may come, the same ones each time at one snapshot. Keys of the final hits come from one get_many.
13. TextMatches: all matching keys, no score, 1,024 per call. Check cancel before each read.

Tests to write:
- text_shapes.rs: writes documents as a valid index of random shape: any split into waiting and packed, any group sizes, dead numbers with marks.
- prop_matching.rs (property): against a slow version that tries every way to place a phrase.
- prop_topk.rs (property): random shapes, nested queries, NOT, phrases, masks, prefixes, any k, k1 and b at their edges, weights, filters that keep 0 to 100%: the scores equal, bit for bit, those of scoring every document; rows above the k-th score are the same.
- it_topk.rs: two words over 100,000 documents read under half of the bodies (counter); 200 operands; an empty query; a damaged group; cancel within 50 ms; a destroyed tenant is KeyDestroyed.
- it_matching_pg.rs: 300 cases of @@ from PostgreSQL 18 (compat/pgdiff/record.sh), read by a small reader in the test for the printed form. If none is at hand, stop and ask.
- mem_topk.rs (memory): 8 searches at once stay in their reservations plus 512 KB.

Check: `cargo xtask check search --fuzz text_rows`

Hot path: `cargo xtask bench text_search` (100,000 documents, one rare, one common and two common words, k = 10). Save the first numbers.

Do not build: parsing (M19-S2), ts_rank and SQL (M19-S9, M19-S5), several threads.

Done when: skipping never changes a score on any seed, and a filtered row never takes a place.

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

## M19-S9 Text search types and functions in SQL

- **Kind:** Build
- **Category:** SQL types
- **Stage:** 3
- **Runs after:** M19-S2, M19-S4

### Files

- Change: `crates/sql/src/types/textsearch.rs`
- Change: `crates/sql/src/types/pgtype.rs`
- Change: `crates/sql/src/types/text_io.rs`
- Change: `crates/sql/src/types/binary_io.rs`
- Change: `crates/sql/src/types/cast.rs`
- Change: `crates/sql/src/types/range_stub.rs`
- Change: `crates/sql/src/expr/func/textfn.rs`
- Change: `crates/sql/src/expr/func.rs`
- Change: `crates/sql/src/expr/ops.rs`
- Change: `crates/sql/src/expr/compare.rs`
- Change: `crates/sql/src/expr/agg.rs`
- Change: `crates/sql/src/exec/funcscan.rs`
- Change: `crates/sql/src/bind/coerce.rs`
- Change: `crates/sql/src/opt/analyze.rs`
- Change: `crates/sql/src/session/settings.rs`
- Change: `crates/sql/src/syscat/types.rs`
- Change: `crates/sql/src/syscat/textsearch.rs`
- Change: `crates/search/src/text/tokenize.rs`
- Change: `crates/search/src/text/config.rs`
- Change: `crates/search/src/text/stem.rs`
- Change: `crates/search/src/text/tsvector.rs`
- Change: `crates/search/src/text/tsquery.rs`
- Change: `crates/search/src/text/matching.rs`
- Change: `crates/search/src/text/score.rs`
- Change: `crates/search/golden/v1/words.tsv`
- Add: `crates/sql/tests/it_text_types.rs`
- Add: `crates/sql/tests/prop_text_types.rs`
- Add: `crates/sql/tests/fixtures/pg18-text.cases`
- Add: `crates/sql/tests/fixtures/pg18-text.tsv`
- Add: `compat/pgdiff/scripts/m19-text.sql`
- Add: `crates/sql/tests/slt/m19-text.slt`

### How

1. Make `tsvector`, `tsquery` and `regconfig` types that columns, parameters and drivers can use.
2. Offer PostgreSQL's functions and operators on them, all as thin calls into the search code.
3. Add the two inner functions that `bm25` will be made of.
4. Show the configurations in the system tables, where tools look for them.
5. Run the same statements on a real PostgreSQL, and repair the search code where the answers show a fault.

### Why

The search code was tested in parts. Here it meets SQL for the first time, and every difference to PostgreSQL shows up in one place, before an index is built on top of it.

### Impact

Full-text search works from SQL without an index, slowly and exactly. It unblocks M19-S5 and M19-S6, which both compare with it. Red tier: the stored form of two types. Read the list of functions that are refused.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S9 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/full-text.md; docs/development-plan/00-contracts.md A2, A4, B1, B9, B12, B17 and B22; docs/decisions/M19-S1.md, M19-S2.md, M19-S4.md, M18-S2.md and M13-S3.md; crates/search/src/text/; crates/sql/src/types/vector.rs and expr/func/vecfn.rs as patterns, types/, expr/, syscat/, exec/funcscan.rs, session/settings.rs; compat/pgdiff/record.sh and README.md; PostgreSQL 18 documentation, chapters 9.13 and 12.3.

Goal: PostgreSQL's text search types, operators and functions in SQL, with its results and error codes.

Files:
  - Change crates/sql/src/types/textsearch.rs, crates/sql/src/types/pgtype.rs, crates/sql/src/types/text_io.rs, crates/sql/src/types/binary_io.rs, crates/sql/src/types/cast.rs, crates/sql/src/types/range_stub.rs, crates/sql/src/expr/func/textfn.rs, crates/sql/src/expr/func.rs, crates/sql/src/expr/ops.rs, crates/sql/src/expr/compare.rs, crates/sql/src/expr/agg.rs
  - Change crates/sql/src/exec/funcscan.rs, crates/sql/src/bind/coerce.rs, crates/sql/src/opt/analyze.rs, crates/sql/src/session/settings.rs, crates/sql/src/syscat/types.rs, crates/sql/src/syscat/textsearch.rs
  - Change crates/search/src/text/score.rs, and only to repair what PostgreSQL's answers show crates/search/src/text/tokenize.rs, crates/search/src/text/config.rs, crates/search/src/text/stem.rs, crates/search/src/text/tsvector.rs, crates/search/src/text/tsquery.rs, crates/search/src/text/matching.rs, crates/search/golden/v1/words.tsv
  - Add crates/sql/tests/it_text_types.rs, crates/sql/tests/prop_text_types.rs, crates/sql/tests/fixtures/pg18-text.cases, crates/sql/tests/fixtures/pg18-text.tsv, compat/pgdiff/scripts/m19-text.sql, crates/sql/tests/slt/m19-text.slt

Build:
1. pgtype.rs: tsvector 3614 (array 3643), tsquery 3615 (3645), regconfig 3734 (3735), with their input, output, send and receive functions. The first two are stored as Bytes in the forms of docs/full-text.md, regconfig as I64 with PostgreSQL's oids. Take all three out of range_stub.rs. types/textsearch.rs calls crates/search for text and binary forms and maps its errors to PostgreSQL's words up to the colon, never with the value (contracts A2). A stored value that TsVec::open refuses is Corrupt { what: "text value" }.
2. regconfig: 'english' and 'pg_catalog.english' in any case, or an oid; output is qualified only when the search path does not find it. Unknown is 42704, a language we lack 0A000.
3. Making vectors: to_tsvector([regconfig,] text, json or jsonb; of JSON only the string values, in PostgreSQL's order), array_to_tsvector, setweight with 2 and 3 arguments, strip, ts_delete, ts_filter, ||. Making queries: to_tsquery, plainto_tsquery, phraseto_tsquery, websearch_to_tsquery, tsquery_phrase, &&, ||, !!, <->. Asking: @@ in all four forms, text included, @> and <@ on queries, length, numnode, querytree, tsvector_to_array, get_current_ts_config, ts_rank in all four forms. unnest(tsvector) returns lexeme, positions, weights through funcscan.rs.
4. Forms with a regconfig are immutable, those without are stable, because they read default_text_search_config. So an index on to_tsvector(body) is refused with 42P17, as in PostgreSQL. None is leakproof.
5. coerce.rs: <-> and || now have candidates for vectors, text, arrays, JSON and tsquery. An untyped string beside a tsvector or tsquery takes the type PostgreSQL gives it; the recorded cases show which.
6. score.rs gains ts_rank(weights, lookup, query, len, lexemes, bits), in f32, weights D 0.1, C 0.2, B 0.4, A 1.0. Top node AND or phrase with two or more operands: for each pair of their positions at distance d > 0: c = sqrt(w1 * w2 * f), f = 1 / (1.005 + 0.05 * exp(d / 1.5 - 2)), 1e-30 for d above 100; r starts as c, then r = 1 - (1 - r) * (1 - c); no pair gives 1e-20. Otherwise, for each operand and each lexeme it matches, with weights w1, w2, ... by position: s = sum of wj / j^2, m the largest, first at place p: add (m + s - m / p^2) / 1.64493406685; divide the sum by the number of operands. Bits in this order: 1 divides by log2(len + 1), 2 by len, 8 by lexemes, 16 by log2(lexemes + 1), 32 gives r / (r + 1). A lexeme without positions stands at position 0 with label D; two such are 16,384 apart. Recorded answers settle the rest.
7. bm25_score(weights, vector, query, corpus, k1, b) and the aggregate bm25_stats(vector, query), over score.rs and stats.rs. A user who names one gets 42883. bm25 itself is 0A000 until M19-S5. A null vector does not count as a document. The state has a fixed size per query and can be saved and merged.
8. compare.rs: = and <> and group_key for both types, so DISTINCT and GROUP BY work. Order between them (<, ORDER BY, a btree or key column) is 0A000. ANALYZE takes null share and width only.
9. settings.rs: default_text_search_config; its default is what SHOW says on the PostgreSQL of compat/pgdiff/pg18.sh, noted in M19-S9.md. Session forms of text.bm25_k1, text.bm25_b and text.hybrid_depth, with their ranges (22023).
10. syscat: pg_type rows; pg_ts_config, pg_ts_config_map, pg_ts_dict, pg_ts_parser, pg_ts_template with what we have, so psql's \dF works.
11. 0A000 with the function's name: ts_headline, ts_rank_cd, ts_rewrite, ts_stat, ts_debug, ts_parse, ts_lexize, ts_token_type, tsvector_update_trigger, CREATE, ALTER and DROP TEXT SEARCH. For ts_rank_cd add the hint `Use ts_rank or bm25.`
12. With experimental.full_text off, naming one of the three types, these functions, or the operators through them is NotSupported and names the switch.
13. Growing results call cx.scratch.charge first. to_tsvector runs once per batch over one borrowed config.

Tests to write:
- pg18-text.cases: at least 500 cases over 3 with nulls, empty strings, every error, every normalisation of ts_rank, phrases over stripped vectors, JSON. Record with record.sh. If no PostgreSQL 18 is at hand, stop and ask. Never write a .tsv or .slt by hand.
- it_text_types.rs: every line gives the same type, text and SQLSTATE; floats of ts_rank equal to the last printed digit. The switch off; the inner functions refused; \dF's query; a tsvector column through INSERT, UPDATE, ALTER TABLE ADD COLUMN, COPY both ways and a branch; binary parameters and results.
- prop_text_types.rs (property): bm25_stats over any split of the rows, merged through save, equals one pass; bm25_score equals the formula in docs/full-text.md in a second version in the test; @@ through SQL equals matching.rs.
- m19-text.sql: 200 statements as applications send them, among them all queries of chapters 12.1 to 12.3 that use nothing refused.
- Every repair in crates/search: first the smallest case in regress_m19_s9.rs there, then the fix. If a repair changes words.tsv, make it again and say so: no index exists yet, so TEXT_VERSION stays 1.

Check: `cargo xtask check search sql --fuzz text_words,text_forms`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/pgdiff/run.sh`

Hot path: `cargo xtask bench text_words`, before and after repairs, and `sql_point`, which must not change.

Do not build: indexes and the planner (M19-S5), the function bm25, hybrid_rank (M19-S6).

Done when: every recorded answer matches, or the difference stays out of the script and has its reason in M19-S9.md.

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

## M19-S5 SQL: @@, GIN, ranking functions, planner rule

- **Kind:** Build
- **Category:** SQL
- **Stage:** 4
- **Runs after:** M19-S3, M19-S4, M19-S9

### Files

- Change: `crates/sql/src/bind/index.rs`
- Change: `crates/sql/src/bind/textquery.rs`
- Change: `crates/sql/src/index/text.rs`
- Change: `crates/sql/src/index/maintain.rs`
- Change: `crates/sql/src/index/build.rs`
- Change: `crates/sql/src/ddl/rewrite.rs`
- Change: `crates/sql/src/opt/text_rule.rs`
- Change: `crates/sql/src/exec/textscan.rs`
- Change: `crates/sql/src/syscat/class.rs`
- Change: `crates/sql/src/syscat/deparse.rs`
- Add: `crates/sql/tests/it_text_index.rs`
- Add: `crates/sql/tests/it_text_plans.rs`
- Add: `crates/sql/tests/it_bm25.rs`
- Add: `crates/sql/tests/it_text_txn.rs`
- Add: `crates/sql/tests/it_text_writers.rs`
- Add: `compat/pgdiff/scripts/m19-text-index.sql`
- Add: `crates/sql/tests/slt/m19-text-index.slt`

### How

1. Accept `CREATE INDEX ... USING gin` on a `tsvector` column or expression and build our index.
2. Keep it right with every change of a row, in the same transaction.
3. Turn `bm25(vector, query)` into a score plus an ordinary subquery that counts documents. Row security then applies to the counting by itself.
4. Use the index for `@@`, and for the best k by `ts_rank` or `bm25`, when that is cheaper.
5. If the index cannot give a full answer, run the plan without it.

### Why

An application should get fast search by creating the index PostgreSQL's manual tells it to create. And a score that is computed from documents a user may not see would tell that user something about them.

### Impact

Search in SQL is fast, ranked and exact. It unblocks M19-S7. Red tier: it changes the write path and decides which rows a query returns. Read `textquery.rs`, where the rule for row security sits, and `textscan.rs`.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S5 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/full-text.md; docs/development-plan/00-contracts.md A2, B5, B7 to B10, B14, B17, B22 and C6; docs/catalog.md; docs/decisions/M18-S7.md, M19-S3.md, M19-S4.md, M19-S9.md, M15-S3.md and M15-S9.md; crates/search/src/text/; crates/sql/src/index/ (vector.rs shows both hosts), opt/vector_rule.rs, opt/choose.rs, exec/vectorscan.rs, bind/index.rs, ddl/rewrite.rs; PostgreSQL 18 documentation, chapters 12.2, 12.9 and 65.4.

Goal: PostgreSQL's gin index on tsvector works, and @@, ts_rank and bm25 use it, in transactions, on branches and under row security.

Files:
  - Change crates/sql/src/bind/index.rs, crates/sql/src/bind/textquery.rs, crates/sql/src/index/text.rs, crates/sql/src/index/maintain.rs, crates/sql/src/index/build.rs, crates/sql/src/ddl/rewrite.rs, crates/sql/src/opt/text_rule.rs, crates/sql/src/exec/textscan.rs, crates/sql/src/syscat/class.rs, crates/sql/src/syscat/deparse.rs
  - Add crates/sql/tests/it_text_index.rs, crates/sql/tests/it_text_plans.rs, crates/sql/tests/it_bm25.rs, crates/sql/tests/it_text_txn.rs, crates/sql/tests/it_text_writers.rs, compat/pgdiff/scripts/m19-text-index.sql, crates/sql/tests/slt/m19-text-index.slt

Build:
1. bind/index.rs: USING gin over one tsvector column or immutable expression, class tsvector_ops or none, WHERE allowed. fastupdate and gin_pending_list_limit are kept for pg_get_indexdef and have no effect. 0A000: several columns, other types and classes (`gin indexes are supported on tsvector only`), UNIQUE, INCLUDE, ASC and DESC with PostgreSQL's texts, and gist on tsvector with the hint to use gin. Switch off: NotSupported naming it.
2. index/text.rs: two TextHosts beside those of vector.rs. OwnCommits: locks on the user's rows with OnBusy::Skip under an owner of its own; changed() asks Engine::changed_since; a sink that commits small work with Engine::commit and larger work with Engine::bulk, with the view's seq as snapshot and the condition RowUnchangedSince on row 90 of the index. InBlock: the ReadView, no locks, writes into the WriteSet. TableReads for ReadView: the Snapshot's scan_many when the transaction wrote nothing to that table, else plain scans. DocSource evaluates the index expression and WHERE.
3. CREATE INDEX by the steps of M18-S7, with pack::Build. One left building by a crash waits for M19-S7. TRUNCATE starts empty. rewrite.rs fills new storages through Packer.
4. maintain.rs: evaluate old and new vector of each changed row, leave out equal ones once the index is valid, and call text::maintain::entries with the WriteSet as out. As for vectors, after the row locks are granted read docs on a new snapshot with this transaction's writes on top, and give these ops that seq as base. Otherwise packing would make a user's transaction fail. A row outside the index's WHERE has no vector.
5. textquery.rs, a query in FROM: one call to a tsquery function over constants and parameters, joined by comma or CROSS JOIN, becomes its expression: `FROM doc, websearch_to_tsquery('english', $1) q WHERE tsv @@ q`.
6. textquery.rs, bm25([weights real[4],] vector, query) -> double precision: vector uses columns of exactly one base table of this FROM, query no column; else 0A000 saying so. Bind it as bm25_score(weights, vector, query, corpus, k1, b). corpus is a scalar subquery: SELECT bm25_stats(vector, query) FROM the same table. Its Scan is written Undecided, with the ScanCheck of the outer one. So protect() puts the same policies on it, and documents a role cannot see change none of its scores. Never mark this Scan Open. User filters do not narrow the corpus. On a table with a domain column WHERE must fix that column; the same term goes into the subquery, else 0A000.
7. text_rule.rs, called from choose.rs, sees through projections, filters, Barrier over Filter over Scan, and the Single join that M11's rules make of the corpus.
   - Match: a filter term `vector @@ query` whose vector equals the index's; index valid, its WHERE implied, domain fixed, needs_lexeme true. TextScan without order.
   - Top k: Limit over a Sort by one descending ts_rank or bm25_score of the same vector and query, with that filter term present. k is at most 10,000.
   - Counting: bm25_stats over a bare Scan, or one with only the domain term, no partial index: TextStats, from the index. Under a policy it stays a scan of the visible rows.
8. Costs: df of up to 32 operands from the index, which also gives the selectivity of @@; bodies; one row read per candidate the filter must see; against the exact plan. enable_indexscan works as elsewhere.
9. textscan.rs, TextScan { index, query, rank, k, filter, corpus, exact }: run corpus first; all filter terms in one RowFilter, a policy's first; row_limit the larger of 1,000 and a quarter of the table. When complete is false, run exact and return only its rows. A null or empty query gives no rows. ts_rank goes in as Each; with bits 8 or 16, which need the lexeme count, use TextScan without order below the Sort. The view shows own writes, so they need no extra step. SERIALIZABLE records the whole table as read.
10. EXPLAIN: `Text Index Scan using i on t`, Index Cond, Order By; ANALYZE adds groups read and skipped, rows checked, whether exact ran; none of them under a policy's Barrier.
11. pg_am, pg_opclass, pg_index and pg_get_indexdef show gin and tsvector_ops as written.

Tests to write:
- it_text_index.rs: every code above; column, expression, partial, tenant and hidden-key tables; an empty table filled later; ALTER TYPE, TRUNCATE, DROP; verify after each.
- it_text_plans.rs: 50 queries that must, or must not, use the index; scores equal, bit for bit, those with enable_indexscan off.
- it_bm25.rs: a hand-worked example of 5 documents; weights; k1 and b; each refusal; a filter changes no score.
- it_text_txn.rs: own inserts, updates and deletes, also in the counts; savepoints; rollback; an old snapshot; a branch; CREATE INDEX in a block. A role with a policy gets the scores of a table with only its rows, also after others add 1,000 documents.
- it_text_writers.rs (Sim tasks): 6 writers at each level beside pack and merge rounds: no 40001 that the same run without them lacks; verify clean.
- m19-text-index.sql: 80 statements; record the .slt from PostgreSQL 18. If none is at hand, stop and ask.

Check: `cargo xtask check search sql --sim index,txn`

Hot path: `cargo xtask bench sql_point`: no change without a text index.

Do not build: the background task (M19-S7), hybrid_rank (M19-S6), index use below a join, gin for other types.

Done when: no query returns another row or score with the index than without, and no writer fails by it.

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

## M19-S6 Hybrid queries

- **Kind:** Build
- **Category:** Search and SQL
- **Stage:** 4
- **Runs after:** M19-S9

### Files

- Change: `crates/search/src/hybrid.rs`
- Change: `crates/sql/src/bind/hybrid.rs`
- Change: `crates/sql/src/opt/hybrid_rule.rs`
- Change: `crates/sql/src/exec/hybrid.rs`
- Add: `crates/search/tests/prop_fuse.rs`
- Add: `crates/sql/tests/it_hybrid.rs`
- Add: `crates/sql/tests/prop_hybrid.rs`
- Add: `crates/sql/tests/mem_hybrid.rs`
- Add: `lab/search-judge/README.md`
- Add: `lab/search-judge/requirements.txt`
- Add: `lab/search-judge/embed.py`
- Add: `lab/search-judge/judge.py`
- Add: `lab/search-judge/test_judge.py`

### How

1. Give one function, `hybrid_rank`, that takes a vector distance and a text score.
2. Make two ordinary lists of it: the nearest rows and the best text matches. Both obey all filters of the query.
3. Join the lists by place, not by score, because a distance and a text score cannot be compared.
4. Let the planner choose an index or a plain scan for each list on its own.
5. Write a small tool that shows a person two result lists without saying which method made them.

### Why

A search by meaning finds "refund" for "money back", but misses a part number. A search by words does the reverse. Applications want both, and today they join the lists themselves, after the database has already cut them off.

### Impact

One SQL query searches by meaning and by words, with filters. It unblocks M19-S7, and its tool is what you use in M19-S8. Amber tier: it adds no bytes and reads only through plans that row security already covers. Read the definition in step 1 of the prompt.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S6 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/full-text.md; docs/development-plan/00-contracts.md A2, B2, B9, B14, B16, B17 and C6; DATABASE_SPEC.md 5, row "Hybrid search"; docs/decisions/M19-S1.md, M19-S9.md, M18-S7.md and M15-S3.md; crates/sql/src/bind/hybrid.rs, bind/select.rs, plan/, opt/choose.rs, opt/vector_rule.rs, rls/apply.rs, exec/spill.rs (MemGrant). Paper: Cormack, Clarke and Büttcher on "Reciprocal Rank Fusion" (2009).

Goal: ORDER BY hybrid_rank(distance, score) DESC LIMIT k: vectors, text and SQL filters in one query, defined so exactly that plain SQL can check it.

Files:
  - Change crates/search/src/hybrid.rs, crates/sql/src/bind/hybrid.rs, crates/sql/src/opt/hybrid_rule.rs, crates/sql/src/exec/hybrid.rs
  - Add crates/search/tests/prop_fuse.rs, crates/sql/tests/it_hybrid.rs, crates/sql/tests/prop_hybrid.rs, crates/sql/tests/mem_hybrid.rs
  - Add lab/search-judge/README.md, lab/search-judge/requirements.txt, lab/search-judge/embed.py, lab/search-judge/judge.py, lab/search-judge/test_judge.py

M19-S5 builds the text index and bm25 at the same time. Until then the text list is an exact sort. Mark tests with bm25 #[ignore = "after M19-S5"]; the others use ts_rank.

Build:
1. The definition, as the doc comment of bind/hybrid.rs. C = the rows that pass WHERE and row security. Depth = max(text.hybrid_depth, LIMIT + OFFSET). Vector list: the Depth rows of C with the smallest distance, without null and NaN. Text list: the Depth rows of C with the highest score among those whose vector matches the query. Place in a list = 1 + the number of rows with a better value, so equal values share a place. hybrid_rank = vector_weight / (60 + place in the vector list) + text_weight / (60 + place in the text list); a list without the row adds nothing. All other rows of C have 0.
2. hybrid_rank(distance, score [, vector_weight, text_weight]) -> double precision. Weights: constants or parameters, default 1, finite, not negative, not both 0 (22023). distance is <->, <=>, <#> or <+> between a column or its cast and a value without columns. score is a call of ts_rank or bm25; its vector and query decide which rows match.
3. Allowed as the only ORDER BY key, DESC, with a LIMIT, over one base table with any WHERE; and the same call in the select list, which shows the value. Elsewhere, over joins, or with DISTINCT, GROUP BY or a window: 0A000 `hybrid_rank needs ORDER BY hybrid_rank(...) DESC LIMIT over one table`, hint `Put the search into a subquery and join its result.` Depth over 10,000 is 54000. With one of the two switches off: NotSupported naming it.
4. bind/hybrid.rs builds HybridRank { vector, text, rest, weights, limit, offset } from three copies of the bound FROM and WHERE, each with new column ids and Undecided scans, so protect() treats each like any query:
   vector = Limit(Depth) over Sort(distance) over the copy; text = Limit(Depth) over Sort(score DESC) over Filter(vector @@ query) over the copy; rest = the copy.
   Each returns the row key, also a hidden one, and the columns the statement needs. vector_rule and text_rule look for exactly these shapes, so add no second sort key.
5. opt/hybrid_rule.rs: plan each child by itself through choose; the cost is the sum of the first two. Children keep their fall-back to exact search.
6. search/hybrid.rs: fuse(vector: &[Ranked { key, value }], text: &[Ranked], weights) -> Vec<Fused { key, score }>, keys as encode_key bytes, f64, the vector part first. Order by score descending, then key, so a result repeats. RRF_K = 60 is a named constant from the paper.
7. exec/hybrid.rs: run vector, then text, in one MemGrant, a row in both kept once. Drop null and NaN distances. Fuse, skip OFFSET, return LIMIT rows. If the lists hold too few rows, fill up from rest with 0, without repeating a row, so the query never returns fewer rows than SQL says; LIMIT null gives all this way. close() at any time frees everything.
8. A null vector or a query without lexemes leaves that list empty; the other still works.
9. EXPLAIN: `Hybrid Rank`, children labelled Vector, Text and `Rest (only if needed)`.
10. lab/search-judge, for M19-S8, no part of the product: Python 3 with psycopg and fastembed (Apache-2.0), pinned with hashes; note the licences. README.md shows each command.
    - judge.py split <folder> <docs.jsonl>: .txt and .md files, cut at blank lines into pieces of about 200 words with id, title, text.
    - embed.py: adds embeddings to docs.jsonl and questions.txt with a local model, by default BAAI/bge-small-en-v1.5 (384 dimensions).
    - judge.py load: table, both indexes, wait until ready.
    - judge.py make: the first 5 by distance, by bm25 and by hybrid_rank. The text query joins the words with OR: replace(plainto_tsquery('english', $1)::text, ' & ', ' | ')::tsquery. Two cards per question, hybrid against each single method, sides and order from the secrets module, equal lists only counted. cards.md: question, lists A and B, blanks `Better (A, B or same): ____` and `Right answer in A, in B (yes or no): ____, ____`, and at the top the SHA-256 of key.json, which holds the sides.
    - judge.py score <cards.md> <key.json>, standard library only: exit code 1 for a blank, an unknown word or another hash; else counts: per pair hybrid better, other better, same, equal lists; per method lists with the right answer.

Tests to write:
- prop_fuse.rs (property): against the definition row by row.
- prop_hybrid.rs (property): random tables with null and equal values, filters, weights, LIMIT, OFFSET and depths, as superuser and under a policy: equal to a query with rank() over the filtered rows. Exact plans, and vector indexes with probes above their size. Where the row at the cut has an equal, compare scores.
- it_hybrid.rs: each refusal; a selective filter still fills the list; empty lists; all values as parameters; an uncommitted row; a branch.
- mem_hybrid.rs (memory): depth 10,000, rows of 2 KB, 4 MB: finishes, or 53200 with nothing left reserved.
- test_judge.py (unittest), without server or model: sides are mixed, counts are right, each refusal.

Check: `cargo xtask check search sql`, then `python3 lab/search-judge/test_judge.py`

Do not build: embeddings in the product, more than two lists, changes to text_rule.rs or vector_rule.rs.

Done when: every random query equals its definition in plain SQL, and no row outside the filter influences a place.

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

## M19-S7 Snapshots, branches and row security in search

- **Kind:** Build
- **Category:** Wiring and tests
- **Stage:** 5
- **Runs after:** M19-S5, M19-S6

### Files

- Change: `.github/workflows/nightly.yml`
- Change: `docs/full-text.md`
- Change: `crates/search/src/text/background.rs`
- Change: `crates/sql/Cargo.toml`
- Change: `crates/sql/src/database.rs`
- Change: `crates/sql/src/index/text.rs`
- Change: `crates/sql/src/sysviews/mod.rs`
- Add: `crates/sql/src/sysviews/text.rs`
- Change: `crates/sql/src/expr/func/textfn.rs`
- Change: `crates/sql/src/checker.rs`
- Change: `crates/sql/src/salvage.rs`
- Change: `crates/sql/src/domain/runs.rs`
- Change: `crates/sql/tests/it_hybrid.rs`
- Change: `crates/sql/tests/prop_hybrid.rs`
- Add: `crates/search/tests/it_text_task.rs`
- Add: `crates/sql/tests/model_text_sql.rs`
- Add: `crates/sql/tests/prop_text_security.rs`
- Add: `crates/sql/tests/it_text_milestone.rs`
- Add: `crates/sql/tests/crash_text_sql.rs`
- Add: `crates/sql/tests/leak_text.rs`
- Add: `crates/sql/tests/mem_text.rs`
- Add: `compat/fulltext/README.md`
- Add: `compat/fulltext/run.sh`
- Add: `compat/fulltext/requirements.txt`
- Add: `compat/fulltext/check.py`
- Add: `compat/fulltext/gaps.toml`

### How

1. Start the background task that packs and tidies indexes, and that goes on with a build after a crash.
2. Add a view and a check function, so a person can look at an index.
3. Compare every kind of search, on random branches, snapshots and roles, with a slow search through the visible rows only.
4. Do this while rows change and files are merged, and cut the power in between.
5. Write down what a search can still tell about hidden rows.

### Why

"Results respect the snapshot, branch and row security" is the spec's own test for this feature. Search is a favourite place for leaks, because a score or a count can betray a document that is never shown.

### Impact

Both search rows of the spec have a proof that runs in every build. It unblocks M19-S8 and M20. Red tier: row security and background deletes. Read `prop_text_security.rs` and the section "What search shows about hidden rows".

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S7 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/full-text.md; docs/development-plan/00-contracts.md A3 to A5, A9, B2, B7, B8, B12, B14, B16, B17, B22 and C6; DATABASE_SPEC.md 5, rows "Hybrid search" ("Results respect the snapshot, branch and row security") and "Full-text search" ("Ranked search with SQL filters"); the M19 files in docs/decisions/, M18-S8.md, M18-S9.md, M15-S7.md; crates/search/src/text/, vector/maintain_background.rs; crates/sql/src/ (the files below), sysviews/vectors.rs; crates/sql/tests/prop_rls_copy.rs, support/queries.rs, support/rls.rs.

Goal: Run the background work, and prove that no search shows a row, a score or a count that the snapshot, the branch, the tenant or a policy should hide.

Files:
  - Change .github/workflows/nightly.yml, docs/full-text.md, crates/search/src/text/background.rs, crates/sql/Cargo.toml, crates/sql/src/database.rs, crates/sql/src/index/text.rs, crates/sql/src/sysviews/mod.rs, crates/sql/src/expr/func/textfn.rs, crates/sql/src/checker.rs, crates/sql/src/salvage.rs, crates/sql/src/domain/runs.rs, crates/sql/tests/it_hybrid.rs, crates/sql/tests/prop_hybrid.rs
  - Add crates/sql/src/sysviews/text.rs, crates/search/tests/it_text_task.rs, crates/sql/tests/model_text_sql.rs, crates/sql/tests/prop_text_security.rs, crates/sql/tests/it_text_milestone.rs, crates/sql/tests/crash_text_sql.rs, crates/sql/tests/leak_text.rs, crates/sql/tests/mem_text.rs
  - Add compat/fulltext/README.md, compat/fulltext/run.sh, compat/fulltext/requirements.txt, compat/fulltext/check.py, compat/fulltext/gaps.toml

Build:
1. background.rs, TextTask, one env Task for the database, through a trait like M18-S8's Hosts. Commits note (branch, index, domain) in a set of at most 1,024 entries. Every 10 seconds take one entry, count its waiting rows and marks, and ask merge::due. A step is one round. After open, and every text.sweep_minutes, look at every index of every branch once. With text.background = false the task sleeps, and search is right but slower.
2. Rest after a step as long as it took; no rest while over 32 * text.fresh_rows documents wait. On OverBudget wait 10 seconds. After an error leave that index alone for 10 minutes and log it once. A commit moves the branch, so ask may_commit(branch) first, the rule of M18-S9. KeyDestroyed or a missing index drops the note.
3. A building index of this branch: go on with pack::Build, then make it valid in one commit. An index with another text_version than TEXT_VERSION counts as not there: queries run exact, writers leave it alone, and the task builds it into new storages, the old five going into table 26.
4. database.rs starts the task when experimental.full_text is on; close stops it before the engine.
5. sysviews/text.rs, sys.text_indexes: index, table, branch, state, documents, waiting, marks, text_version. A role sees indexes of tables it may SELECT, and no counts where row security hides rows from it. text_index_check(regclass), owner only: one row with the report of check::verify. checker.rs decodes table 90 and calls verify in place of entry_of. salvage.rs copies such an index as building, without rows. domain/runs.rs leaves out all five storages.
6. it_hybrid.rs, prop_hybrid.rs: remove the marks "after M19-S5", nothing else.
7. docs/full-text.md gets four sections. "How to search": 12 queries that run as written (phrase, prefix, weights, ts_rank, bm25, filters, OR of a question's words, hybrid with and without filters, a query in FROM, an expression index, a tenant table), each with one sentence; M22 uses them. "Differences from PostgreSQL": from M19-S2.md, M19-S5.md and M19-S9.md. "What search shows about hidden rows": scores and counts nothing, by the way bm25 is bound; the time a search takes can tell that many hidden documents hold a word; bm25 under a policy reads every visible row once, so put the tenant first in the key, or use a domain column. "Settings", with costs only where a benchmark measured them.
8. compat/fulltext: Django's django.contrib.postgres.search (SearchVector, SearchQuery, SearchRank, SearchVectorField, GinIndex, a migration up and down) and SQLAlchemy with to_tsvector, match and a gin index. First on PostgreSQL 18, then on us; equal rows and ranks. SearchHeadline and cover_density are gaps (contracts B12). Pinned with hashes. nightly.yml runs it.

Tests to write:
- prop_text_security.rs (property): random documents of 1 to 4 tenants, random policies (permissive, restrictive, with subqueries), random queries: @@, NOT, phrases, prefixes, ts_rank, bm25, hybrid_rank, count(*), filters, LIMIT. Run each as the restricted role, and as superuser on a copy with only the visible rows, with and without indexes, vector.probes above the index's size: equal rows, SQLSTATE and scores, bit for bit. Then add, change and delete hidden documents with the same words: the role's results and scores do not change.
- prop_text_security.rs, planted through hand-built plans, never in the product: the corpus Scan made Open; the policy placed behind the top k. The test must find both within the default seeds.
- model_text_sql.rs (model): 4 sessions on up to 5 branches insert, change and delete documents, in blocks and with savepoints, fork, fast-forward and merge branches, beside the task, flush, compact_all and clean_up. Every 10 steps a random search on a branch or in an open REPEATABLE READ transaction equals one through the model's rows, scores included.
- crash_text_sql.rs, suite "text_sql": the same with CREATE and DROP INDEX and power cuts. After reopening verify is clean, each committed document is found by each of its words, no deleted one is, and an unfinished build ends valid.
- it_text_task.rs: 20,000 documents inserted after CREATE INDEX are packed and merged, then the task rests; may_commit false; an old text_version; a sweep after a restart.
- it_text_milestone.rs: the queries of docs/full-text.md, read from it; a destroyed tenant is KD001 and gone from every count; the switch off refuses to open; run_changes lists no index.
- leak_text.rs: encryption on, marker words in documents, queries and a spilled sort: in no file, error, notice, log line, sys view or pg_stats row. Without encryption the files must show them.
- mem_text.rs (memory, in the mem64 list): 100,000 documents of 200 words, memory.total_bytes 64 MB: load, build, then 4 sessions that search by words, meaning and both while one writes. The process lives under the kernel's limit. Print the peak.

Check: `cargo xtask check search sql --sim text_index,text_sql`, then `cargo xtask mem64 mem_text`, then `cargo xtask linux env PG18_BIN=/usr/lib/postgresql/18/bin bash compat/fulltext/run.sh`

Hot path: `cargo xtask bench engine_commit` and `sql_point` with the switch on and no text index: no change.

Do not build: new functions, defences against timing, speed comparisons. If a test shows a fault in an earlier slice's file, add the failing case, then stop and name the file.

Done when: no seed shows a difference to the copy, both planted faults are found, and the check passes.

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

## M19-S8 Judge the search results

- **Kind:** Owner
- **Category:** Hands-on check
- **Stage:** 6
- **Runs after:** M19-S7

### Files

- Add: `docs/decisions/M19-S8.md`

### How

1. Take text of your own that you know well, and write 30 questions before you see any result.
2. Let the tool search by meaning, by words and by both.
3. Judge pairs of result lists without knowing which method made which list.
4. Paste the prompt. It counts your answers and writes down the result.

### Why

All tests so far show that the results are what the definition says. None shows that they are useful. Only a person who knows the answers can say that, and only if the person cannot see which list is supposed to win.

### Impact

You know whether hybrid search helps on real text, and where it does not. M20-S5 puts your counts into the results of Gate 4. It completes M19. Green tier: it records results and changes no code.

### Owner checklist

- [ ] Choose the text: at least 200 pieces from something you know, such as your notes, a manual or old support mails. Save it as `.txt` or `.md` files in `~/judge/texts`. It stays on your machine. Do not put it into the repository.
- [ ] Write `~/judge/questions.txt`, one question per line, 30 lines, before you run any search. Make 10 that use words of the text, 10 that say the same thing in other words, and 10 that hold a name, a number or a code. Know the right answer to each. Good result: you did not look at a search result first.
- [ ] Read `lab/search-judge/README.md`. Install the tool: `python3 -m venv ~/judge/env && ~/judge/env/bin/pip install --require-hashes -r lab/search-judge/requirements.txt`. The first run of `embed.py` downloads a model; look at its page for the licence.
- [ ] Start a server as in M12-S9 on `~/judge/data`, with `server = true`, `vectors = true` and `full_text = true` below `[experimental]` in `config.toml`.
- [ ] Change to `~/judge`, so that no file with your text lands in the repository, and call the scripts by their full path with `~/judge/env/bin/python` in front. Prepare: `judge.py split texts docs.jsonl`, then `embed.py`, then `judge.py load`, with the options the README shows. Good result: the last line names the number of pieces, and both indexes are ready.
- [ ] In psql, `SELECT * FROM text_index_check('<text index>');` shows no bad document, group or term.
- [ ] Make the cards: `judge.py make`. Open `cards.md`. Do not open `key.json`. Good result: about 60 cards, each with a question and two lists.
- [ ] Judge every card in one or two sittings. Read both lists to the end. Write `A`, `B` or `same`, then `yes` or `no` for each list. If you catch yourself guessing which method it is, write the better list anyway. Do not change an answer later.
- [ ] Count: `judge.py score cards.md key.json`. Good result: it accepts the file and prints counts. If it says that the hash differs, the key was changed: make new cards.
- [ ] Only now look at the key for the cards where hybrid lost. Note in your own words what went wrong, for example "a common word pushed the right piece down".
- [ ] Try three searches of your own in psql that no card had, one of them with a filter such as `WHERE id < 100`, and one after you deleted the best hit. The filter holds, and the deleted piece is gone.
- [ ] Decide: accept; or send back with a reason. If hybrid is clearly worse than one single method on your text, say so. That is a result and no reason to repeat the cards until it wins.

### Prompt

```text
You are working in the OffshootDB repository. This is slice M19-S8 of docs/development-plan/M19-full-text-hybrid.md.

Read first: docs/decisions/README.md; docs/development-plan/00-contracts.md A10 and B17; lab/search-judge/README.md and judge.py; the owner checklist of M19-S8 in docs/development-plan/M19-full-text-hybrid.md.

Goal: Count the owner's blind answers and record them. This slice is documents only. You count and record; you do not judge, tune or explain away.

Results from the owner (fill in before pasting):
- Date: ____
- GitHub login: ____
- Commit tested (git rev-parse --short HEAD): ____
- Path of the filled cards.md: ____
- Path of key.json: ____
- Kind of text, number of pieces, language: ____
- Embedding model and its dimensions: ____
- Questions written before any result was seen (yes or no): ____
- key.json opened before all cards were filled (yes or no): ____
- text_index_check clean (yes or no): ____
- Own searches with a filter and after a delete were right (yes or no, and what was odd): ____
- What went wrong where hybrid lost, in the owner's words, or "nothing noticed": ____
- Decision (accept, or send back with the reason): ____

Files:
  - Add docs/decisions/M19-S8.md

Steps:
1. If a blank above is empty, stop and ask for it. Never fill one in and never guess an answer on a card.
2. Run `python3 lab/search-judge/judge.py score <cards.md> <key.json>`. If its exit code is not 0, show its message and stop. Do not repair the files, and do not count by hand.
3. If the questions were written after results were seen, or the key was opened too early, write in the first line of the document: "Not blind: these counts do not show which method is better." Go on with the rest.
4. docs/decisions/M19-S8.md, in the format of docs/decisions/README.md. First paragraph: what was compared, the number of cards, and the counts of hybrid better, other better, same and equal lists, for each pair. Then a table with these counts, and with the number of lists that held the right answer, per method.
5. For each pair one plain sentence on what the counts allow to say. With n = hybrid better + other better, compute the chance that fair coins give a split at least this uneven, both sides counted (exact binomial test), and write it as a number with the command that computed it. Above 0.05 write: "This does not show a difference."
6. Say in one sentence that this is one person, one text and 30 questions, and nothing about other data. It is no gate and no target.
7. The owner's words on what went wrong, unchanged. If a row that the filter excludes, a deleted row or a wrong count was seen, that is a fault, not an opinion: write "M19 is not accepted" at the top, with the steps to repeat it and the slice that owns it (M19-S5, M19-S6 or M19-S7).
8. The decision, who decided and when. If the owner wants other default weights or another depth, list it as a wish with its reason. Change no setting here.
9. Privacy: no question, title, text or name from the cards goes into any file, commit message or answer. Counts only.

Check: none (documents only)

Do not build: code, a change to the tool, new cards, a change to docs/full-text.md.

Done when: the counts in the document equal the tool's output, and a reader can see at once whether hybrid search helped on this text.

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

After every slice has merged, the owner does these by hand, from the repository root. Start a server as in M12-S9, with `vectors = true`, `full_text = true` and `row_security = true` added below `[experimental]` in `~/try/data/config.toml`, and sign in with psql.

- **All tests:** `cargo xtask check base search sql --sim text_index,text_sql --fuzz text_words,text_forms,text_rows`. The last line is `CHECK PASSED`. Then leave `cargo xtask sim text_index --seeds 10000` and `cargo xtask sim text_sql --seeds 10000` running. No failure.
- **A first search:** `CREATE TABLE note (id int PRIMARY KEY, owner text, body text); INSERT INTO note VALUES (1, 'anna', 'The cats sat on the mat'), (2, 'anna', 'A dog and a cat'), (3, 'ben', 'Stock prices rose');`, then `CREATE INDEX ON note USING gin (to_tsvector('english', body));`. `SELECT id, bm25(to_tsvector('english', body), q) AS score FROM note, websearch_to_tsquery('english', 'cat') q WHERE to_tsvector('english', body) @@ q ORDER BY score DESC;` returns rows 2 and 1. Row 1 is found although it says `cats`, and row 2 comes first because it is shorter. With `'"cat sat"'` in place of `'cat'` only row 1 is found.
- **The same as PostgreSQL:** enter `SELECT to_tsvector('english', 'The quick-witted fox visited https://example.com/a?b=1 at 10.5 km');` here and in a real PostgreSQL 18 (`compat/pgdiff/pg18.sh`, as in the check of M10). Both lines are equal.
- **With and without the index:** load a few thousand documents, for example the pieces of M19-S8. For five searches with `ORDER BY ... DESC LIMIT 10` run `EXPLAIN`, which names `Text Index Scan`, then the search, then `BEGIN; SET LOCAL enable_indexscan = off;`, the same search, `COMMIT;`. Scores are the same to the last digit.
- **Nothing hidden shows:** `CREATE ROLE anna LOGIN PASSWORD 'anna-pass-1'; GRANT SELECT ON note TO anna; ALTER TABLE note ENABLE ROW LEVEL SECURITY; CREATE POLICY own ON note USING (owner = current_user);`. As `anna`, note the scores of the search for `cat`. As `postgres`, `INSERT INTO note SELECT g, 'ben', 'cat cat cat' FROM generate_series(10, 1009) g;`. As `anna`, search again: the same two rows and exactly the same scores. As `postgres` there are a thousand more rows, and rows 1 and 2 have other scores.
- **A branch:** make a branch, delete note 1 there and search on it: gone there, still found on `main`. Insert a note inside `BEGIN`: this window finds it at once, a second window does not until `COMMIT`.
- **Kill it halfway:** start `CREATE INDEX` on a table with 200,000 documents and `pkill -9 offshootdb` while it runs. Start the server again. `SELECT * FROM sys.text_indexes;` shows the index as building, later as valid, and `waiting` stays small. `SELECT * FROM text_index_check('<index>');` shows nothing bad.
- **Refused, not ignored:** `SELECT ts_headline('english', 'a cat', to_tsquery('english', 'cat'));` and `CREATE INDEX ON note USING gin (body);` each give 0A000 or a clear error that names the part. Remove `full_text = true` and start the server on the same folder: it must refuse and name `experimental.full_text`.
- **Break it on purpose:** on a scratch branch, leave out the marks for a packed document in `crates/search/src/text/maintain.rs` and run `cargo xtask check search`: `model_text_index` must fail. Put it back, let `crates/sql/src/bind/textquery.rs` write the counting scan as open instead of undecided, and run `cargo xtask check sql`: `prop_text_security` must fail. If either is not caught, stop: the tests are too weak for Gate 4. Throw the branch away.
