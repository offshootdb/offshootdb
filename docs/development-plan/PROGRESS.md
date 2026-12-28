# Where we stand

Phase 1 is almost built. Gate 1 is what blocks the rest: one of its rules, hot decoding at 3 times the speed of Parquet, is still missed on four of six datasets on x86_64, the processor it runs on. The three slices left in this phase are yours and need the rented server, so nothing is rented until that rule is met in a rehearsal.

## Being worked on

- **M03-S15,** on a branch of its own: faster decoding of text without a change to the format. It is not in the plan. The owner asked for it.
- **Measurements on x86_64:** hot text stored without compression, and why text is slow on Zen 3. They are for your decision about hot text, below.

## What comes next

1. **Decoding of text.** Numbers are about done. Text is at 1.0 to 2.4 times Parquet on x86_64, depending on the processor, and needs your decision below. The processor of the server, an Intel E-2388G, has not been tried.
2. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
3. **Your reading, before any number counts:** `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9. The five files in `lab/rivals/` are done: you read them on 28 December 2026, as `63aa8e3` left them, and found them correct. If one of them changes, it has to be read again. For each rival you still need one published result on similar hardware, with its link. The signature itself comes in window 1, after the baseline (M02-S7).
4. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **Hot text:** store it without compression, which is fast but takes 1.5 to 1.9 times the memory, look for another way to store it, or change the rule of Gate 1 for text, with a date and a reason, before the real run.
- **Block size of cold blocks:** 64 KB now. 128 KB makes every cold table smaller and gives `oasst1` a margin against RocksDB, but a cold read fetches twice as much (spec section 13).
- **Two texts to correct:** the table of spec 6.5 says "Same" for numbers in cold blocks, and contracts B3 lists the encoding ids up to 14. M03-S13 added 15 to 17.
- **BranchBench:** ask its authors for permission. M17-S4 cannot start without a yes.

## Gate 1 in rehearsal

These numbers count for no gate. Decoding is an estimate of 28 December 2026 on a shared x86_64 machine (AMD EPYC 9V45) at a scale of 100. Sizes are at a scale of 1,000 (`oasst1`: all of its rows), measured on 26 December at `7a6cec8`.

| Dataset | Decoding, times Parquet (at least 3) | Cold size to Parquet (at most 1.15) | Cold size to RocksDB (below 1) |
|---|---|---|---|
| events | 3.28 | 0.899 | 0.619 |
| nyc-yellow-taxi | 3.19 | 1.067 | 0.598 |
| chat | 2.42 | 1.096 | 0.955 |
| oasst1 | 2.42 | 1.051 | 0.9999 |
| toolcalls | 1.97 | 1.052 | 0.974 |
| orders | 1.92 | 1.125 | 0.783 |

The processor matters much. Decoding, times Parquet, on each that was tried:

| Processor | events | taxi | chat | oasst1 | toolcalls | orders |
|---|---|---|---|---|---|---|
| AMD EPYC 9V45, Zen 5 | 3.28 | 3.19 | 2.42 | 2.42 | 1.97 | 1.92 |
| AMD EPYC 7763, Zen 3 | 3.60 | 2.92 | 1.39 | 1.27 | 1.05 | 1.52 |
| Apple M1 Pro, Linux | 3.89 | 3.05 | 3.02 | 2.46 | 1.99 | 2.27 |

The fourth rule, one row from a hot block in under 20 microseconds at p99, is close: 11 to 17 on the Mac, 14 to 21 on Zen 5 and 24 to 28 on Zen 3.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, M03-S13 made cold blocks smaller, so that every size rule is met, and M03-S14 made numbers and text decode faster again. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
