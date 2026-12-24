# The lab

Everything a measured run needs, apart from the code in `crates/bench`. Nothing
here ships with the product.

| Folder | Holds |
|---|---|
| `machine/` | What a machine is, and the scripts that prepare one |
| `datasets/` | One manifest for each approved dataset |
| `rivals/` | The settings of each other database, with their reasons |
| `results/` | The result files of the runs |

## Commands

    cargo run -p bench -- list                     the runs there are
    cargo xtask lab <run>                          a measured run
    cargo run -p bench -- report <files>           result files as one report
    cargo run -p bench -- compare <before> <after> how far each metric moved
    cargo run -p bench -- judge <run> <files>      what the run's gate says
    cargo run -p bench -- dataset verify <name>    check a dataset's files

`cargo xtask lab <run>` builds in release mode with the feature `rivals` and
passes further flags to `bench run`: `--seed` (1), `--scale` (the run's own
default), `--runs` (3) and `--rehearsal`.

`bench` works on the repository it is started in. It exits with 0 when it is
done or a gate passed, 1 on a failure, 2 on wrong use and 3 on a verdict that is
not a pass.

Measuring (M02-S6) and the rivals (M02-S5) are built apart from this frame.
Until they are merged, their commands answer `not supported` with the slice id.

## What a run needs

Two files in `machine/`, neither of which is ever committed:

- `this-machine.toml`, a copy of `this-machine.example.toml` filled in. `bench`
  reads `work_dir`, `datasets_dir` and `postgres_bin` from it; a relative path
  counts from the top of the repository. On a developer's computer, `work` in
  `lab/` is ignored by git and may serve as `work_dir`.
- `facts.json`, what the machine is, with the fields of `Machine` in
  `crates/bench/src/record.rs`.

`work_dir` holds the scratch files of a run and, in `progress/`, its finished
parts. Keep it outside the repository or in an ignored folder: an untracked file
anywhere else makes the tree dirty.

## A run that stops

Start it again with the same command. `results/README.md` says what is kept.
