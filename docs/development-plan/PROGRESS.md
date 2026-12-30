# Where we stand

Phase 1 is almost built. Gate 1 is what blocks the rest, and one of its rules is still missed for one dataset: hot decoding has to be 3 times as fast as Parquet, and `nyc-yellow-taxi` reached 2.78 on the server that the plan names, at the gate's own scale (30 December 2026). The other five datasets are over 3, `orders` with little margin. One row from a hot block, the other rule in doubt, is met there for every dataset. The three slices left in this phase are yours and need the rented server again, so no window starts until decoding is met in a rehearsal.

## Being worked on

- **M03-S16, faster decoding of hot blocks,** is built and waits for the server test, as you decided on 30 December 2026: first about 3.2 times on GitHub's machines, then the server. At full size `nyc-yellow-taxi` is now at 3.20 to 4.28 times the faster Parquet on every one of the 24 machines tried, where it was at 2.59 to 3.09. With AVX-512, which the plan's servers have, all six datasets are over 3.2. Without it the four with much text are at 2.2 to 2.9. No dataset got slower beyond what the runs vary. What helped most, besides the slow gather instruction that is gone: headers are no longer copied for each batch, which every column of every dataset pays, and which makes reads of one row 4 to 19% faster too.

## What comes next

1. **The short server test once more,** with M03-S16 and the faster Parquet, about an hour on the same kind of server. The machines of GitHub have no slow gather, so only this shows whether `nyc-yellow-taxi` is over 3 there. The guess is 3.2 to 3.3.
2. **Merge M03-S16.**
3. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
4. **Your reading, before any number counts:** `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9. The five files in `lab/rivals/` are done: you read them on 28 December 2026, as `63aa8e3` left them, and found them correct. If one of them changes, it has to be read again. For each rival you still need one published result on similar hardware, with its link. The signature itself comes in window 1, after the baseline (M02-S7).
5. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **Block size of cold blocks:** 64 KB now. 128 KB makes every cold table smaller and gives `oasst1` a margin against RocksDB, but a cold read fetches twice as much (spec section 13).
- **Two texts to correct:** the table of spec 6.5 says "Same" for numbers in cold blocks, and contracts B3 lists the encoding ids up to 14. M03-S13 added 15 to 17.
- **BranchBench:** ask its authors for permission. M17-S4 cannot start without a yes.

## Gate 1 in rehearsal

These numbers count for no gate. Decoding and single rows are from 30 December 2026, one run at commit `ceed2a8` on a rented server of its own, the one the plan names first (Vultr `vbm-8c-132gb-v2`, Intel E-2388G), at a scale of 1,000 or with all rows of the real data. Sizes are at the same scale (`oasst1`: all of its rows), measured on 26 December at `7a6cec8`. At a scale of 100, M03-S15 left cold `chat`, `oasst1` and `toolcalls` as they were and made `orders` 2.4% smaller.

| Dataset | Decoding, times Parquet (at least 3) | Cold size to Parquet (at most 1.15) | Cold size to RocksDB (below 1) |
|---|---|---|---|
| events | 3.40 | 0.899 | 0.619 |
| nyc-yellow-taxi | 2.78 | 1.067 | 0.598 |
| chat | 3.92 | 1.096 | 0.955 |
| oasst1 | 3.65 | 1.051 | 0.9999 |
| toolcalls | 3.39 | 1.052 | 0.974 |
| orders | 3.05 | 1.125 | 0.783 |

At a scale of 100 the same server gave 3.77, 3.16, 4.14, 3.58, 3.43 and 3.13 times, so the scale matters: `nyc-yellow-taxi` loses 12% at full size. All of this is before M03-S16, and with a Parquet that used the slow gather too. Built without it, Parquet decodes `nyc-yellow-taxi` 18% faster and we were at 2.64.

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

The fourth rule, one row from a hot block in under 20 microseconds at p99, is met on the rented server: 13.7 for `events`, 12.7 for `nyc-yellow-taxi`, 14.1 for `chat`, 14.6 for `oasst1`, 14.8 for `toolcalls`, 11.7 for `orders`. It is 15 to 20 with the turbo of the processor off. Memory in pages of 2 MB changes nothing. The shared machines gave more: 14 to 21 on Zen 5, 18 to 20 on Zen 4 with the new checksum, 24 to 28 on Zen 3 and 24 to 36 on Intel.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, M03-S13 made cold blocks smaller, so that every size rule is met, M03-S14 and M03-S15 made numbers and text decode faster again, and M03-S16 does so for what the server test found. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **Hot text stays compressed.** You decided it on 29 December 2026, with three more things about M03-S15: the checksum gets a version for AVX-512 (contracts A7), a test limits the padding of cold blocks to 5% of their bytes where it compared it with that of hot ones, and hot tables may take 24 to 55% longer to build where there is much text.
- **Gate 1 compares with a faster Parquet.** You decided it on 30 December 2026. Where the microcode makes gather slow, everything is built without it, which helps Parquet more than us, and `gate1` refuses another build.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
