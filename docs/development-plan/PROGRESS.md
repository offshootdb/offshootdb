# Where we stand

Phase 1 is almost built, and in the last test on the server that the plan names every rule of Gate 1 that was measured is met (31 December 2026, one run, which counts for no gate). Hot decoding has to be 3 times as fast as Parquet: the six datasets are at 3.17 to 4.07 at the gate's own scale, `nyc-yellow-taxi` at 3.36 where it was at 2.78, and `orders` has the least margin. One row from a hot block, the other rule that was in doubt, takes 11.6 to 14.1 microseconds at p99 of 20 allowed. The three slices left in this phase are yours and need the rented server again, after a full rehearsal on the final commit.

## Being worked on

- **M03-S16, faster decoding of hot blocks,** is built, has passed the server test and waits to be merged. On the server `nyc-yellow-taxi` went from 2.64 to 3.36 times the faster Parquet at full size, and no dataset paid for it. On GitHub's machines it is at 3.20 to 4.28 on every one of the 24 that were tried. With AVX-512, which the plan's servers have, all six datasets are over 3.2 there. Without it the four with much text are at 2.2 to 2.9. What helped most, besides the slow gather instruction that is gone: headers are no longer copied for each batch, which every column of every dataset pays, and which makes reads of one row faster too.

## What comes next

1. **Merge M03-S16.**
2. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
3. **Your reading, before any number counts:** `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9. The five files in `lab/rivals/` are done: you read them on 28 December 2026, as `63aa8e3` left them, and found them correct. If one of them changes, it has to be read again. For each rival you still need one published result on similar hardware, with its link. The signature itself comes in window 1, after the baseline (M02-S7).
4. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **Block size of cold blocks:** 64 KB now. 128 KB makes every cold table smaller and gives `oasst1` a margin against RocksDB, but a cold read fetches twice as much (spec section 13).
- **Two texts to correct:** the table of spec 6.5 says "Same" for numbers in cold blocks, and contracts B3 lists the encoding ids up to 14. M03-S13 added 15 to 17.
- **BranchBench:** ask its authors for permission. M17-S4 cannot start without a yes.

## Gate 1 in rehearsal

These numbers count for no gate. Decoding and single rows are from 31 December 2026, one run of M03-S16 (`c01f33e`) on a rented server of its own, the one the plan names first (Vultr `vbm-8c-132gb-v2`, Intel E-2388G), against the faster Parquet, at a scale of 1,000 or with all rows of the real data. Sizes are at the same scale (`oasst1`: all of its rows), measured on 26 December at `7a6cec8`. At a scale of 100, M03-S15 left cold `chat`, `oasst1` and `toolcalls` as they were and made `orders` 2.4% smaller.

| Dataset | Decoding, times Parquet (at least 3) | Cold size to Parquet (at most 1.15) | Cold size to RocksDB (below 1) |
|---|---|---|---|
| events | 3.82 | 0.899 | 0.619 |
| nyc-yellow-taxi | 3.36 | 1.067 | 0.598 |
| chat | 4.07 | 1.096 | 0.955 |
| oasst1 | 3.62 | 1.051 | 0.9999 |
| toolcalls | 3.44 | 1.052 | 0.974 |
| orders | 3.17 | 1.125 | 0.783 |

At a scale of 100 it gave 4.11, 3.67, 4.14, 3.63, 3.46 and 3.31 times, so the scale still matters for `nyc-yellow-taxi`. The same test on 30 December, before M03-S16 and with a Parquet that used the slow gather too, gave 3.40, 2.78, 3.92, 3.65, 3.39 and 3.05 at full size. Built without gather, Parquet decodes `nyc-yellow-taxi` 18% faster, and we were at 2.64 then.

The processor matters much. Decoding, times Parquet, on each that was tried, before M03-S15:

| Processor | events | taxi | chat | oasst1 | toolcalls | orders |
|---|---|---|---|---|---|---|
| Intel Xeon 6975P-C | 2.93 | 3.33 | 2.10 | 2.11 | 1.59 | 2.02 |
| AMD EPYC 9V74, Zen 4 | 3.43 | 3.30 | 2.03 | 2.00 | 1.51 | 1.97 |
| AMD EPYC 9V45, Zen 5 | 3.28 | 3.19 | 2.42 | 2.42 | 1.97 | 1.92 |
| AMD EPYC 7763, Zen 3 | 3.60 | 2.92 | 1.39 | 1.27 | 1.05 | 1.52 |
| Intel Xeon 8370C, Ice Lake | 2.96 | 2.72 | 2.44 | 2.19 | 1.64 | 2.42 |
| Apple M1 Pro, Linux | 3.89 | 3.05 | 3.02 | 2.46 | 1.99 | 2.27 |

With M03-S15, measured on 28 and 29 December. The first five lines are without its faster checksum and the last three with it. Each processor was run once, but Granite Rapids four times without the checksum, and there the lowest is given:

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

With M03-S16, on 30 and 31 December, against the faster Parquet, the lowest of each kind. The last column has all rows of `nyc-yellow-taxi`, which is what the gate takes:

| Processor | events | taxi | chat | oasst1 | toolcalls | orders | taxi, all rows |
|---|---|---|---|---|---|---|---|
| Granite Rapids (5) | 3.78 | 3.97 | 3.52 | 3.36 | 3.21 | 3.21 | 3.77 |
| Emerald Rapids (2) | 4.05 | 4.10 | 3.60 | 3.36 | 3.40 | 3.26 | 3.93 |
| Zen 5 (3) | 4.53 | 4.46 | 5.39 | 5.01 | 4.59 | 3.73 | 4.12 |
| Zen 4 (4) | 4.56 | 4.23 | 3.62 | 3.78 | 3.50 | 3.32 | 3.95 |
| Zen 4 without AVX-512 (2) | 4.29 | 3.84 | 2.88 | 2.72 | 2.75 | 2.75 | 3.62 |
| Zen 3, which has none (8) | 4.10 | 3.49 | 2.50 | 2.24 | 2.30 | 2.48 | 3.20 |

The fourth rule, one row from a hot block in under 20 microseconds at p99, is met on the rented server: 13.1 for `events`, 12.2 for `nyc-yellow-taxi`, 13.9 for `chat`, 14.1 for `oasst1`, 14.1 for `toolcalls`, 11.6 for `orders`. It is 15 to 20 with the turbo of the processor off. The shared machines gave more, before M03-S16: 14 to 21 on Zen 5, 18 to 20 on Zen 4 with the new checksum, 24 to 28 on Zen 3 and 24 to 36 on Intel.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, M03-S13 made cold blocks smaller, so that every size rule is met, M03-S14 and M03-S15 made numbers and text decode faster again, and M03-S16 does so for what the server test found. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **Hot text stays compressed.** You decided it on 29 December 2026, with three more things about M03-S15: the checksum gets a version for AVX-512 (contracts A7), a test limits the padding of cold blocks to 5% of their bytes where it compared it with that of hot ones, and hot tables may take 24 to 55% longer to build where there is much text.
- **Gate 1 compares with a faster Parquet.** You decided it on 30 December 2026. Where the microcode makes gather slow, everything is built without it, which helps Parquet more than us, and `gate1` refuses another build.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
