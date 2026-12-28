# Where we stand

Phase 1 is almost built. Gate 1 is what blocks the rest: one of its rules, hot decoding at 3 times the speed of Parquet, is still missed on five of six datasets. The three slices left in this phase are yours and need the rented server, so nothing is rented until that rule is met in a rehearsal.

## Being worked on

| Slice | What | Branch |
|---|---|---|
| M03-S14 | Faster decoding of numbers and of columns with few distinct values, the taxi data first | `m03-s14` |

## What comes next

1. **Decoding.** First the number columns (M03-S14), then text: chat, toolcalls and oasst1 spend over four fifths of their time in one text decoder, which needs a faster way to store hot text.
2. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
3. **Your reading, before any number counts:** the five files in `lab/rivals/`, `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9.
4. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **Block size of cold blocks:** 64 KB now. 128 KB makes every cold table smaller and gives `oasst1` a margin against RocksDB, but a cold read fetches twice as much (spec section 13).
- **Two texts to correct:** the table of spec 6.5 says "Same" for numbers in cold blocks, and contracts B3 lists the encoding ids up to 14. M03-S13 added 15 to 17.
- **BranchBench:** ask its authors for permission. M17-S4 cannot start without a yes.

## Gate 1 in rehearsal

These numbers count for no gate. Decoding is one run in the Linux virtual machine at a scale of 100, on aarch64. Sizes are at a scale of 1,000 (`oasst1`: all of its rows). Measured on 26 December 2026 at `1d59c7f` and `7a6cec8`.

| Dataset | Decoding, times Parquet (at least 3) | Cold size to Parquet (at most 1.15) | Cold size to RocksDB (below 1) |
|---|---|---|---|
| events | 3.19 | 0.899 | 0.619 |
| oasst1 | 2.09 | 1.051 | 0.9999 |
| chat | 2.08 | 1.096 | 0.955 |
| orders | 1.84 | 1.125 | 0.783 |
| toolcalls | 1.62 | 1.052 | 0.974 |
| nyc-yellow-taxi | 1.56 | 1.067 | 0.598 |

The fourth rule, one row from a hot block in under 20 microseconds at p99, was met: 15 to 19 on the four datasets measured.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, and M03-S13 made cold blocks smaller, so that every size rule is met. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
