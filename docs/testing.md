# Testing

How to test a change. The examples use the planted store of
`crates/testkit/tests/planted/`, a small durable store of counters with a switch
for each classic mistake. It is not part of the engine.

## Which kind of test

| You want to show | Kind | File |
|---|---|---|
| One function, its edge cases, every error path | Unit | `#[cfg(test)]` in the module |
| Round trips, ordering, two versions agree | Property | `tests/prop_<area>.rs` |
| It equals a simple model under random operations | Model | `tests/model_<area>.rs` |
| What was acknowledged survives a crash | Crash | `tests/crash_<area>.rs` on `Sim` |
| New code reads old bytes | Golden | `tests/golden_<area>.rs`, `golden/v<N>/` |
| Corrupt input gives an error, not a panic | Fuzz | `src/fuzz.rs`, `tests/fuzz_quick.rs` |
| Every interleaving of a small lock-free part | Concurrency | `tests/loom_<area>.rs` |
| Peak heap stays inside the budget | Memory | `tests/mem_<area>.rs` |
| Several parts work together | Integration | `tests/it_<area>.rs` |
| A bug found once stays fixed | Regression | `tests/regress_<slice>.rs` |

Before you finish, run what CI runs for your crates:

    cargo xtask check <crate>... --sim <suite> --fuzz <target>,<target>

## Examples

Where a kind has no file for the planted store, the example says "not in the
tree".

### Unit

Not in the tree. Run with `cargo test -p <crate> --lib`.

```rust
#[test]
fn a_name_over_4096_bytes_is_refused() {
    assert!(encode(&"x".repeat(4097), 1, &mut Vec::new()).is_err());
}
```

### Property

Not in the tree. Run with `cargo test -p <crate> --test prop_<area>`.
`testkit::run_prop` uses the seed `TEST_SEED` (default 1).

```rust
run_prop(256, ("[a-z]{0,20}", any::<i64>()), |(name, by)| {
    let mut bytes = Vec::new();
    encode(&name, by, &mut bytes).unwrap();
    let read = next_record(&bytes, Bug::None);
    prop_assert!(matches!(read, Next::Record(n, b, _) if n == name && b == by));
    Ok(())
});
```

### Model

`model_planted.rs`: say what an operation is, do it on both sides, compare.

```rust
match *op {
    Op::Add(name, by) => { /* add to the model and to the store */ }
    Op::Compact => system.store.compact().map_err(|e| e.to_string())?,
    Op::Reopen => system.store = open(&system.sim, system.bug)?,
}
```

`run_model` cuts a failing list down to the few operations that still fail.

    cargo test -p testkit --test model_planted

### Crash

`crash_planted.rs`: tasks work on a simulator, the power is cut, a new
simulator holds what a real disk might, and the reopened store is compared with
what the tasks were told.

```rust
sim.cut_power_after(rng.range(1, 200)); // disk calls until the lights go out
let told = work(&sim, bug, &mut rng);
let after = sim.crash();                // lost, torn and reordered writes
let store = CounterStore::open(&after.env(), &budget(), bug)?;
```

Acknowledged adds must be there. An add that returned an error may or may not.

    cargo test -p testkit --test crash_planted
    cargo xtask sim planted --seeds 2000

### Golden

Not in the tree: the planted store has no format to keep.

```rust
testkit::golden::check(env!("CARGO_MANIFEST_DIR"), 1, "header.bin", &header());
```

    cargo xtask golden <crate> --check
    cargo xtask golden <crate> --write v1

A golden file is added once and never replaced.

### Fuzz

`fuzz_planted.rs` runs the record decoder on 20,000 inputs.

```rust
quick("correct_decoder", correct);
```

    cargo test -p testkit --test fuzz_planted
    cargo test -p base --features fuzzing --test fuzz_quick
    cargo xtask fuzz key_decode --secs 60      # nightly Rust, coverage guided

In a crate of the product the target is a `pub fn <target>(data: &[u8])` in
`src/fuzz.rs`, and the test in `tests/fuzz_quick.rs` has the same name.

### Concurrency

`loom_planted.rs`: loom runs the closure once for every order of the threads.

```rust
loom::model(move || {
    let limit = new();
    let other = limit.clone();
    let theirs = loom::thread::spawn(move || take(&other));
    let mine = take(&limit);
    // assert what must hold in every order
});
```

    RUSTFLAGS="--cfg loom" cargo test -p testkit --release --test loom_planted --target-dir target/loom

Only types from `loom` and `base::sync` are explored, so keep the part small.

### Memory

`mem_planted.rs` measures the opening of an 8 MB log.

```rust
#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

let (store, heap) = measure(|| CounterStore::open(&env, &budget, bug).unwrap());
assert!(heap.peak < 256 * 1024);
```

    cargo test -p testkit --test mem_planted

It uses the real disk: the simulator's own trace would be counted too.

### Integration and regression

Integration, `crates/env/tests/it_settings.rs`:
`cargo test -p env --test it_settings`.

Regression, not in the tree. It holds the seed or input that found a bug, and is
written before the fix. Had zeros once been read as records:

```rust
#[test]
fn zeros_after_the_log_are_not_a_record() {
    assert!(matches!(next_record(&[0; 18], Bug::None), Next::Bad));
}
```

## Replaying a seed

A failing random test prints the line that runs it again. Paste it:

    TEST_SEED=19 cargo test -p testkit --test crash_planted accept_torn_is_caught -- --exact --nocapture

The line names one test. `cargo xtask sim <suite> --seed <n>` runs every test of
a suite with that seed and prints the traces. In the planted suite, the tests
that expect a bug then fail for seeds that do not show theirs.

Two lines need more than they say. A fuzz test behind a feature needs
`--features fuzzing`. A loom test needs the `RUSTFLAGS` and `--target-dir` above.

## Reading a trace

`TEST_TRACE=1` prints it. One line per event, columns split by tabs:

    number  time(ns)  task  operation  path  offset  length  hash  result

    12  1000000000  adder#1  write        counters.log  16   718  f237c99a532947e3  ok
    43  2000000000  main     crash-write  counters.log  16   718  -                 lost

- `main` is the test's thread. The others are tasks, by name and id.
- The hash is of the data, so equal writes are easy to find.
- `crash-write`, `crash-name` and `crash-truncate` open the world after a crash:
  what it did to whatever was not synced (`lost` or `torn`).
- Read upwards from the last operation on the file that is wrong. Look for the
  sync that should have come between its write and the crash.

The same seed gives the same trace. `for_each_sim` prints the trace of the
simulator it made; a test that calls `Sim::crash` prints the later ones itself,
as `crash_planted.rs` does.

## Variables

| Variable | Does |
|---|---|
| `TEST_SEED=<n>` | Runs that one seed |
| `TEST_SEEDS=<n>` | Runs `n` seeds instead of the test's own count |
| `TEST_SEED_START=<n>` | The first seed (default 1) |
| `TEST_TRACE=1` | Prints simulator traces even when the test passes |
| `FUZZ_INPUT=<path>` | `quick` runs that one file |
| `GOLDEN_WRITE=v<N>` | Writes the golden files of version `N` that are missing |

`testkit::first_failure`, for a test that expects a bug, ignores `TEST_SEEDS`
and `TEST_SEED_START`: a shorter run could miss it.

## Rules that surprise people

- **`testkit` is used only from `tests/` folders** in `base` and `env`. A unit
  test there would see two copies of the crate, and their types would not match.
- **One measured section at a time.** `measure` inside `measure` waits for
  itself. It counts the whole process, so a test beside it in the same binary
  must take a lock shared with it.
- **No lock is held across `wait_until`.** And after making something true that
  another task waits for, call `wake`: the simulator may notice without it, and
  the real machine may not.
- **Bench group names are unique** in the whole workspace: `cargo xtask bench`
  finds a bench by its group name.
- **A name is durable only after `sync_dir`** of its folder: create, rename and
  remove alike.
- **A failed sync is final.** Do not sync again and believe the answer.
- **Make a generator once per run,** not once per operation. In a debug build
  seeding one costs far more than drawing from it.

## When a nightly issue appears

The nightly run opens or updates one issue labelled `nightly`.

1. Read the job name, then the `seeds:`, `TEST_SEED=` or `FUZZ_INPUT=` lines.
2. Download the artifact it links to. Fuzz inputs are in it.
3. Replay it on your machine: paste the `TEST_SEED=` line, or for a fuzz input
   `FUZZ_INPUT=<file> cargo test -p <crate> --features fuzzing --test fuzz_quick <target> -- --exact`.
4. Add a regression test with that seed or input, see it fail, then fix.
5. Do not close the issue by raising a limit or dropping the seed.
