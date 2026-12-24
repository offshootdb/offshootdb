# Results

Each run writes `<run>/<YYYY-MM-DD>-<n>.json`, one `RunRecord` as contracts A8
defines it and `crates/bench/src/record.rs` writes it. A file is never edited or
replaced. An untracked file here does not make the tree dirty.

The folder `long/` holds the outcomes of the long run (contracts A9), which are
not run records.

## When a result counts for a gate

It counts only from the lab machine of a rental window (contracts A12). A record
does not count when:

- the tree held changes that no commit holds (`dirty`);
- a metric has fewer than 3 full runs;
- a fact about the machine is missing;
- the machine is virtual (`virtualised` is not `none`);
- the run was a rehearsal, or `settings.rehearsal` does not say it was not.

`bench` names each of these.

## Numbers

- `Metric.runs` holds one value for each full run: the p99 of that run for a
  latency, the value itself for anything else.
- Latency is measured from the time a request was due, so a stall is not hidden.
- Units are `bytes`, `nanos`, `micros` and `seconds`, where lower is better, and
  `per_second` and `bytes_per_second`, where higher is better.
- Speeds of two commits are compared only inside one window, on its machine.

## Stops

A stop never costs finished work. Every finished part of a run is saved in
`<work_dir>/progress/<run>/` with its commit, machine, seed, scale and settings,
and is never measured again, whether its number was good or bad. An interrupted
part starts from its own beginning. Under any other commit, machine, seed, scale
or setting nothing is reused, and a dirty tree saves and reuses nothing. The
record's notes name every stop.

The same machine after a restart is the same machine: a new fio reading and
NVMe drives named in another order change nothing.

## Findings

A finding (a lost commit, a wrong answer, a killed server) is saved in
`<work_dir>/progress/findings/`. No start on that commit goes past it, of any
run, and nothing but a new commit clears it.

## Repeating a finished run

The owner alone decides it, with a written reason such as a machine that was not
quiet. It repeats the whole run, never one part of it. The old files stay, and
the gate's decision file names them.
