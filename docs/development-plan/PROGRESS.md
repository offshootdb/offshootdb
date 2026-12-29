# Where we stand

Phase 1 is almost built. Gate 1 is what blocks the rest: one of its rules, hot decoding at 3 times the speed of Parquet, is still missed on `main` on the four datasets with much text on x86_64, the processor it runs on, and `events` is right at the limit on Intel. M03-S15 mends most of it and waits for your answers below. The three slices left in this phase are yours and need the rented server, so nothing is rented until that rule is met in a rehearsal.

## Being worked on

- **M03-S15** is built, on a branch of its own that is not merged: faster decoding of text without a change to the format. It is not in the plan. The owner asked for it. One test fails with it, which is yours to decide on.
- **Two faults in the benchmark tool** are fixed on a branch of their own: a rival's settings were read before it had settled, and "Where we lose" left out sizes.

## What comes next

1. **Merge M03-S15,** once you have answered the questions below. With it and its faster checksum, all six datasets are over 3 times Parquet on Intel Granite Rapids and Zen 4 (on Zen 5 without that checksum too), and all but `nyc-yellow-taxi` on Intel Ice Lake.
2. **`nyc-yellow-taxi` on Ice Lake,** at 2.75. The first server the plan names has an Intel E-2388G, a Rocket Lake, whose core comes from Ice Lake. It has not been tried, so this is the best guess of what the gate would show there.
3. **One row from a hot block.** Its slowest 1% took 24 to 36 microseconds on Intel, over the limit of 20. The faster checksum brought Zen 4 from 20 to 22 down to 18 to 20, and Intel Granite Rapids to 24 to 26. The machines were shared, which makes this worse than it is, so it needs a machine of its own to be known.
4. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
5. **Your reading, before any number counts:** `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9. The five files in `lab/rivals/` are done: you read them on 28 December 2026, as `63aa8e3` left them, and found them correct. If one of them changes, it has to be read again. For each rival you still need one published result on similar hardware, with its link. The signature itself comes in window 1, after the baseline (M02-S7).
6. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **The faster checksum of M03-S15:** it gives the same checksums, so no stored byte changes, but contracts A7 says that this kernel has no version of its own for x86_64. Without it `orders` stays at 2.87 to 2.93 on Zen 4 and Granite Rapids.
- **A test that M03-S15 breaks:** it asks that cold blocks hold less than a quarter of the padding of hot ones. They now hold 3,465 bytes against 4,158, while the cold blocks as a whole became 11% smaller. A limit on padding as a share of the block would say what is meant. It is 2% now.
- **Slower writing with M03-S15:** hot tables take 24 to 55% longer to build where there is much text, and cold ones 9 to 25%.
- **Hot text:** stay with compressed text. With M03-S15 it no longer has to be stored plain, which would take 1.2 to 2.0 times the memory for a whole table.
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
| Intel Xeon 8370C, Ice Lake | 2.96 | 2.72 | 2.44 | 2.19 | 1.64 | 2.42 |
| Apple M1 Pro, Linux | 3.89 | 3.05 | 3.02 | 2.46 | 1.99 | 2.27 |

With M03-S15, which is not merged, measured on 28 and 29 December. The last three lines have its faster checksum too. Each processor was run once, but Granite Rapids four times without the checksum, and there the lowest is given:

| Processor | events | taxi | chat | oasst1 | toolcalls | orders |
|---|---|---|---|---|---|---|
| Intel Xeon 6975P-C, Granite Rapids | 3.06 | 3.27 | 3.31 | 3.14 | 3.10 | 2.90 |
| Intel Xeon 8370C, Ice Lake | 3.04 | 2.75 | 4.35 | 3.77 | 3.50 | 3.54 |
| AMD EPYC 9V74, Zen 4 | 3.46 | 3.19 | 3.76 | 3.49 | 3.24 | 2.87 |
| AMD EPYC 9V45, Zen 5 | 3.31 | 3.39 | 4.87 | 4.30 | 4.09 | 3.19 |
| AMD EPYC 7763, Zen 3 | 3.72 | 3.02 | 1.88 | 1.68 | 1.73 | 1.88 |
| Granite Rapids, checksum | 3.22 | 3.38 | 3.48 | 3.29 | 3.27 | 3.09 |
| Ice Lake, checksum | 3.07 | 2.74 | 4.36 | 3.71 | 3.47 | 3.52 |
| Zen 4, checksum | 3.69 | 3.38 | 4.43 | 3.76 | 3.50 | 3.07 |

The fourth rule, one row from a hot block in under 20 microseconds at p99, is not met on most x86_64 machines: 11 to 17 on the Mac, 14 to 21 on Zen 5, 22 to 26 on Zen 4, 24 to 28 on Zen 3 and 24 to 36 on Intel. All but the Mac were shared.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, M03-S13 made cold blocks smaller, so that every size rule is met, and M03-S14 made numbers and text decode faster again. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
