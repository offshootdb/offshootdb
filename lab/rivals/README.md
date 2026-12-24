# Rival settings

A win against a badly set up rival is worth nothing (spec section 11). Each
system we compare with has one file here, `<system>.md`, written with its
adapter in `crates/bench/src/rivals/`: `rocksdb.md`, `sqlite.md`, `duckdb.md`,
`parquet.md` and `postgres.md`.

Changing a setting needs the owner (contracts A8). A setting never changes to
make a result pass.

## What each file holds

The version, then one table of every setting the code uses:

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|

`Source` is a link to the system's own documentation.

After the table:

- what our column types become in the system;
- what was considered and rejected;
- a section "Where this may be unfair to the rival".

No performance number goes into these files.
