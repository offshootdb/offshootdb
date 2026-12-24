# The long run

Contracts A9. It runs on your own computer, at night while work is going on, and costs nothing:

```sh
lab/long-run/run.sh
```

| Job | Command |
|---|---|
| One hour of fuzzing for each target group | `cargo xtask nightly fuzz --group <g> --secs 3600` |
| 20,000 new crash seeds for each suite | `cargo xtask sim <suite> --seeds 20000 --start <s>` |
| The slow tests, in the Linux VM on a Mac | `cargo xtask nightly slow` |
| The tests of `bench`'s rivals | `cargo test -p bench --features rivals`, 2 build jobs |

It needs what those need: the nightly toolchain and `cargo-fuzz` (`docs/decisions/M01-S1.md`),
the Lima VM, and `jq`. On a Mac it keeps the computer awake with `caffeinate`.

The seeds start at 10,000,000,000 + 20,000 × the number of files in `lab/results/long`, so no
two runs test the same ones. Keep and commit every file, red ones too: deleting one gives the
next run seeds that were already used.

At the end, also after a failed job, it writes `lab/results/long/<date>-<n>.json` with the
commit, the seeds and each job's outcome. A failed job then opens or updates the issue labelled
`nightly` with `.github/scripts/nightly-issue.sh`, which needs `gh auth login`. The logs have the
home folders and the computer's name taken out before they go there. A run stopped by hand
writes a file that says it is not complete.

## "Long runs green"

```sh
lab/long-run/run.sh --proof <commit>
```

Yes when the last seven runs are complete and green, ran on an unchanged tree, each on seeds of
its own, and the last on that commit. A gate also needs `.github/workflows/nightly.yml` green on
it, which this does not check.
