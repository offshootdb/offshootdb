# Rental windows

A window is one rented server, one frozen commit and one script (contracts A12). No server is
rented outside one, and no script here rents or deletes a server.

| File | Does | Runs on |
|---|---|---|
| `window-1.sh` | The steps of window 1, for Gate 1, and what they do | both |
| `kit.sh` | The commands: rehearse, start, watch, sign and the rest | your computer |
| `server.sh` | Runs the steps and keeps the ledger, as the user unit `lab-window` | the server |
| `prepare.sh` | SSH by key only, a firewall for SSH only, the lab drive on `/lab` | the server, as root |
| `check-machine.sh` | Is this the machine of A12? fio on the lab drive | the server |
| `datasets.sh` | The approved datasets, downloaded and verified | the server |
| `tests/run.sh` | Tests of all of this, on pretend machines | anywhere |

Every one has `--help`. Run them from the repository root.

## Before renting

Your computer needs `git`, `jq`, `rsync`, `ssh` and, for the rehearsal, Lima with the VM `dev`
of M01-S1 (another name: `LAB_VM`).

```sh
git switch main && git pull
lab/window/window-1.sh rehearse          # every step in the VM, small; nothing counts
lab/window/window-1.sh sign rivals       # it waits here, as the real window will
lab/window/window-1.sh rehearse          # goes on to the end
```

The rehearsal changes the VM: `lab/machine/setup.sh` runs in it, `/lab` is made, and the
datasets (about 10 GB) are downloaded into `/lab/datasets`. `lab/machine/README.md` says how to
undo the settings; `limactl delete dev` makes a clean one. A rehearsal that stops goes on when
you give `rehearse` again. A new commit starts a new rehearsal ledger.

## The window

```sh
lab/window/window-1.sh start --host <ssh name> --commit <commit> --lab-drive /dev/nvme1n1 --hours 26
lab/window/window-1.sh watch
```

`start` sends the commit as a git bundle, so the server holds no key of the repository. It
installs the unit and returns; the steps go on when the connection is lost and after a reboot.
`start` can be given again at any time: it goes on where the last one stopped and tries a failed
step once more. It refuses a commit that is not on `main`, a changed working tree, and a commit
without a passed rehearsal.

`watch` looks every 5 minutes, copies the results here, runs the steps that belong on your
computer, and shows a notification when a hold waits, a step failed, a run has a finding, 80% or
100% of `--hours` are used, or the server is safe to delete. It never stops a run.

`--set NAME=VALUE` stays on your computer, in a file only you can read, for the steps that run
there. It is never sent.

### Window 1, step by step

| Step | What happens | Its result |
|---|---|---|
| prepare | SSH by key only, SSH the one open port, the lab drive on `/lab` | |
| setup | `lab/machine/setup.sh`, Rust, sqlite3, DuckDB's command line, reboot | |
| check-machine | The machine of A12, and fio for 11 minutes after a 200 GB file | `evidence/machine.md` |
| datasets | Every manifest of `lab/datasets`, downloaded and verified | |
| build | `bench` with the rivals, `RUSTFLAGS="-C target-cpu=native"`, and `-C target-feature=+prefer-no-gather` where the microcode makes gather slow | |
| facts | `lab/machine/facts.sh --fio` | `evidence/facts.json` |
| refusal | `gate1` built without `RUSTFLAGS` must refuse | `evidence/gate1-refusal.txt` |
| fingerprints-owner | The four generators' fingerprints, on your computer | |
| fingerprints | The same on the server, which must be equal | `evidence/fingerprints.txt` |
| baseline | The baseline, keeping each rival's work folder | `results/baseline/` |
| by-hand | Row counts with sqlite3 and DuckDB, and `du` of each folder | `evidence/by-hand.md` |
| gate1-questions | The open format questions | `results/gate1-questions/` |
| **rivals** | A hold: read the rivals' settings and the baseline, then `sign rivals` | |
| gate1 | Gate 1 | `results/gate1/` |
| taxi-parquet | The taxi data as Parquet, by DuckDB | `evidence/by-hand.md` |
| judge | The report and the verdict | `evidence/report.md`, `evidence/judge.txt` |

Choose turbo before the first measuring step if you want other than what the machine does: set
`turbo` in `lab/machine/this-machine.toml` on the server and run `sudo lab/machine/setup.sh`
there again (`lab/machine/README.md`). `check-machine` keeps what you chose.

The files are copied to `lab/window/state/1/`. Result files also go to `lab/results/`, where
they are committed from; a file there is never replaced.

### Repeating a run

```sh
lab/window/window-1.sh again baseline --reason "the machine was not quiet"
```

Only `baseline`, `gate1-questions` and `gate1`, only when finished, and only with a reason,
which goes into the ledger. The whole run is repeated, and what lies on it: after `baseline`,
also `by-hand`, `rivals` and `taxi-parquet`; after `gate1`, `judge`. The old result files stay.
After a finding (contracts A8) nothing is repeated: only a new commit goes past it.

### Ending

`status` prints `SAFE TO DELETE` only when every step is finished, every file on the server has
an equal copy here, and every result file holds the bytes its step recorded. A finding or a `no`
ends the window: the other steps still finish, and the evidence still has to be copied.

Then delete the server at the provider, and record the hours:

```sh
lab/window/window-1.sh close
```

## The ledger

`/lab/work/window/1/ledger.jsonl` has one line per finished step: commit, command, exit code,
start, end and the SHA-256 of each result file, and one per signature and repeat. A finished
step is never run again on that commit; `prepare`, `setup`, `check-machine` and `datasets`
count for every commit on the machine. A finished step whose command changed is an error. The
logs are beside it, in `logs/<step>.log`, and copied here with everything else.

## Writing a later window

`window-<n>.sh` holds only `window_steps` and the functions its steps call, and ends with the
same few lines as `window-1.sh`. `step`, `hold` and `laptop` are described at the top of
`server.sh`. Set `WINDOW_USES_WITH=yes` when a step compares against `$LAB_WITH`.
