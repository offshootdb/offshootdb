# OffshootDB

A PostgreSQL-compatible database written from scratch in Rust. `DATABASE_SPEC.md` says what to build.

## Read first

- `docs/development-plan/00-contracts.md`: the shared names and rules. A name there is final.
- `docs/development-plan/tools/rules.txt`: the rules every session follows.
- The slice you are building, in `docs/development-plan/M<nn>-*.md`. Change only the files it lists.
- `docs/decisions/`: what earlier slices chose and why. Write yours as `docs/decisions/<slice>.md`.

## Easy to miss

- Disk, time, randomness and background work go only through `crates/env`. `clippy.toml` bans
  the direct calls.
- The product name is in no Rust file but `crates/base/src/branding.rs`. Never write it to disk or
  the network.
- A stub returns `NotSupported("<slice id>")`, or `unimplemented!("<slice id>")` when it cannot
  return an error.
- Error messages name files, offsets, ids and counts, never values or keys.
- An allocation that can pass 64 KB, or that grows with data, holds a budget reservation (B2).
- `unsafe` only in `crates/kernels`, `env/src/buf.rs`, `env/src/real/` and
  `testkit/src/alloc.rs`, with a `SAFETY` comment on each use.
- A crate may depend only on crates above it in contracts A1, dev-dependencies aside.

## Commands

The whole check:

    cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features && cargo deny check

- One crate: `cargo test -p <crate> --all-features`
- Fuzzing, nightly, from `fuzz/`: `cargo fuzz run <target>`
- `cargo xtask <check|sim|fuzz|bench|golden|linux|mem64|plan|lab>` (contracts A5) is built in
  M01-S7. Until then each exits 2.
- On Linux from a Mac: `limactl start dev`, then
  `limactl shell --workdir "$PWD" dev bash -lc 'CARGO_TARGET_DIR=$HOME/target cargo test --workspace --all-features'`

## Git

One branch per slice. Commits start with the slice id. Do not push, merge or publish unless asked.
