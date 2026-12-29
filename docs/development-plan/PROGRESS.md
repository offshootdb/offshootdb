# Where we stand

Phase 1 is almost built. Gate 1 is what blocks the rest: two of its rules are not safe yet. Hot decoding has to be 3 times as fast as Parquet: with M03-S15 every dataset is over it on the x86_64 processors tried that have AVX-512, but for `nyc-yellow-taxi` on Intel Ice Lake, and `orders` has little margin. One row from a hot block takes too long on Intel. The three slices left in this phase are yours and need the rented server, so no window starts until both rules are met in a rehearsal.

## Being worked on

- **A short test on the server that the plan names first** is written and tried in the Linux VM. It waits for you to rent the server for about two hours.

## What comes next

1. **The short server test.** Rent a Vultr `vbm-8c-132gb-v2` (Intel E-2388G, 0.479 dollars an hour on 29 December 2026), start `server-test/run.sh`, and delete the server when it says FINISHED. It times decoding and single rows with the code of gate 1, at a small scale and at the gate's, and shows what takes the time. It counts for no gate. The next two points depend on what it says.
2. **`nyc-yellow-taxi` on Ice Lake,** at 2.75. The first server the plan names has an Intel E-2388G, a Rocket Lake, whose core comes from Ice Lake. It has not been tried, so this is the best guess of what the gate would show there.
3. **One row from a hot block.** Its slowest 1% took 24 to 36 microseconds on Intel, over the limit of 20. The faster checksum brought Zen 4 from 20 to 22 down to 18 to 20, and Intel Granite Rapids to 24 to 26. The machines were shared, which makes this worse than it is, so it needs a machine of its own to be known.
4. **Ready to rent.** On the final commit: a new rehearsal, the workflow `lab-setup`, and the planted faults that are still open (the quiet check, a changed byte in a fetched result, one night of the long run).
5. **Your reading, before any number counts:** `docs/decisions/M04-S4.md`, and the limits in `crates/bench/src/gate1/verdict.rs` beside spec section 9. The five files in `lab/rivals/` are done: you read them on 28 December 2026, as `63aa8e3` left them, and found them correct. If one of them changes, it has to be read again. For each rival you still need one published result on similar hardware, with its link. The signature itself comes in window 1, after the baseline (M02-S7).
6. **Window 1:** M02-S1, M02-S7 and M04-S6 on one server.

## Decisions that wait for you

- **Block size of cold blocks:** 64 KB now. 128 KB makes every cold table smaller and gives `oasst1` a margin against RocksDB, but a cold read fetches twice as much (spec section 13).
- **Two texts to correct:** the table of spec 6.5 says "Same" for numbers in cold blocks, and contracts B3 lists the encoding ids up to 14. M03-S13 added 15 to 17.
- **BranchBench:** ask its authors for permission. M17-S4 cannot start without a yes.

## Gate 1 in rehearsal

These numbers count for no gate. Decoding is an estimate of 29 December 2026 with M03-S15, from one run on a shared x86_64 machine (Intel Xeon 6975P-C) at a scale of 100. Sizes are at a scale of 1,000 (`oasst1`: all of its rows), measured on 26 December at `7a6cec8`. At a scale of 100, M03-S15 left cold `chat`, `oasst1` and `toolcalls` as they were and made `orders` 2.4% smaller.

| Dataset | Decoding, times Parquet (at least 3) | Cold size to Parquet (at most 1.15) | Cold size to RocksDB (below 1) |
|---|---|---|---|
| events | 3.22 | 0.899 | 0.619 |
| nyc-yellow-taxi | 3.38 | 1.067 | 0.598 |
| chat | 3.48 | 1.096 | 0.955 |
| oasst1 | 3.29 | 1.051 | 0.9999 |
| toolcalls | 3.27 | 1.052 | 0.974 |
| orders | 3.09 | 1.125 | 0.783 |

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

The fourth rule, one row from a hot block in under 20 microseconds at p99, is not met on Intel: 11 to 17 on the Mac, 14 to 21 on Zen 5, 18 to 20 on Zen 4 with the new checksum, 24 to 28 on Zen 3 and 24 to 36 on Intel. All but the Mac were shared.

## What changed since the plan was written

- **The repository is public** since 26 December 2026, before Gate 2 as the plan had it. `main` is protected: a pull request and a green `ci-ok` are needed, for administrators too. Hosted CI is free for a public repository.
- **Slices were added to M03** because a rehearsal missed two rules of Gate 1: M03-S12 made hot decoding about twice as fast, M03-S13 made cold blocks smaller, so that every size rule is met, and M03-S14 and M03-S15 made numbers and text decode faster again. M03-S13 changed `docs/format.md`, and the owner's merge signed it.
- **Hot text stays compressed.** You decided it on 29 December 2026, with three more things about M03-S15: the checksum gets a version for AVX-512 (contracts A7), a test limits the padding of cold blocks to 5% of their bytes where it compared it with that of hot ones, and hot tables may take 24 to 55% longer to build where there is much text.
- **M09-S7 needs a new prompt** before it runs: it still writes a checklist for going public.
