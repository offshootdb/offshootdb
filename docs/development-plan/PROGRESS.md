# Where we stand

Phase 1 is almost built. Gate 1 is what blocks the rest: one of its rules, hot decoding at 3 times the speed of Parquet, is still missed on the four datasets with much text on x86_64, the processor it runs on, and `events` is right at the limit on Intel. The three slices left in this phase are yours and need the rented server, so nothing is rented until that rule is met in a rehearsal.

## Being worked on

- **M03-S15,** on a branch of its own: faster decoding of text without a change to the format. It is not in the plan. The owner asked for it.

## What comes next

1. **Decoding of text.** Numbers are about done. Text is at 1.0 to 2.4 times Parquet on x86_64, depending on the processor. M03-S15 comes first, then your decision below. The processor of the server, an Intel E-2388G, has not been tried. A newer Intel has.
2. **One row from a hot block.** Its slowest 1% took 24 to 36 microseconds on Intel, over the limit of 20. The machines were shared, which makes this worse than it is, so it needs a machine of its own to be known.
3. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
4. **Your reading, before any number counts:** `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9. The five files in `lab/rivals/` are done: you read them on 28 December 2026, as `63aa8e3` left them, and found them correct. If one of them changes, it has to be read again. For each rival you still need one published result on similar hardware, with its link. The signature itself comes in window 1, after the baseline (M02-S7).
5. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **Hot text:** wait for M03-S15 first. Stored without compression, long values too, all four text datasets decode at 2.9 to 5.9 times Parquet on x86_64, but `orders` has no margin (2.90 to 3.05), and a whole table takes 1.2 to 2.0 times the memory. A change of the rule for text is the last resort, as the plan says that gates do not move to fit a result.
- **Block size of cold blocks:** 64 KB now. 128 KB makes every cold table smaller and gives `oasst1` a margin against RocksDB, but a cold read fetches twice as much (spec section 13).
- **Two texts to correct:** the table of spec 6.5 says "Same" for numbers in cold blocks, and contracts B3 lists the encoding ids up to 14. M03-S13 added 15 to 17.
- **BranchBench:** ask its authors for permission. M17-S4 cannot start without a yes.

## Gate 1 in rehearsal

These numbers count for no gate. Decoding is an estimate of 28 December 2026 on shared x86_64 machines (Intel Xeon 6975P-C, the lowest of three) at a scale of 100. Sizes are at a scale of 1,000 (`oasst1`: all of its rows), measured on 26 December at `7a6cec8`.

| Dataset | Decoding, times Parquet (at least 3) | Cold size to Parquet (at most 1.15) | Cold size to RocksDB (below 1) |
|---|---|---|---|
| events | 2.93 | 0.899 | 0.619 |
| nyc-yellow-taxi | 3.33 | 1.067 | 0.598 |
| chat | 2.10 | 1.096 | 0.955 |
| oasst1 | 2.11 | 1.051 | 0.9999 |
| toolcalls | 1.59 | 1.052 | 0.974 |
| orders | 2.02 | 1.125 | 0.783 |

The processor matters much. Decoding, times Parquet, on each that was tried:

| Processor | events | taxi | chat | oasst1 | toolcalls | orders |
|---|---|---|---|---|---|---|
| Intel Xeon 6975P-C | 2.93 | 3.33 | 2.10 | 2.11 | 1.59 | 2.02 |
| AMD EPYC 9V74, Zen 4 | 3.43 | 3.30 | 2.03 | 2.00 | 1.51 | 1.97 |
| AMD EPYC 9V45, Zen 5 | 3.28 | 3.19 | 2.42 | 2.42 | 1.97 | 1.92 |
| AMD EPYC 7763, Zen 3 | 3.60 | 2.92 | 1.39 | 1.27 | 1.05 | 1.52 |
| Apple M1 Pro, Linux | 3.89 | 3.05 | 3.02 | 2.46 | 1.99 | 2.27 |

The fourth rule, one row from a hot block in under 20 microseconds at p99, is not met on most x86_64 machines: 11 to 17 on the Mac, 14 to 21 on Zen 5, 22 to 26 on Zen 4, 24 to 28 on Zen 3 and 24 to 36 on Intel. All but the Mac were shared.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, M03-S13 made cold blocks smaller, so that every size rule is met, and M03-S14 made numbers and text decode faster again. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
