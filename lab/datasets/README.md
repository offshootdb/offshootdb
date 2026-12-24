# Datasets

One file `<name>.toml` for each approved dataset. A benchmark loads only what a
manifest lists, and only while the files are as they were when approved. The
data itself never enters the repository.

The files of a dataset lie in `<datasets_dir>/<name>/`, where `datasets_dir` is
set in `lab/machine/this-machine.toml`. Without that file,
`bench dataset verify` looks in `lab/datasets/files/<name>/`, which git ignores.

## Format

Every key below is required, and no other key is allowed.

```toml
name = "example"            # the file's name without .toml; only a-z, 0-9 and -
kind = "table"              # text, table or vectors
licence = "MIT"             # as the source names it
licence_url = "https://example.org/licence"
approved_by = "a-github-login"
approved_on = "2026-01-01"
rows = 1000                 # all files together
key = ["id"]                # column names, or ["#row"] for the number of the row

# One block for each file.
[[files]]
url = "https://example.org/data.parquet"   # where it is downloaded from
file = "data.parquet"                      # a plain name: no / or \ and no ..
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
bytes = 12345

# One block for each column that is loaded, in order.
[[columns]]
source = "ID"               # the column's name in the files
name = "id"                 # the name it gets here
type = "i64"
nullable = false
```

`type` is one of `bool`, `i16`, `i32`, `i64`, `f32`, `f64`, `text`, `json`,
`date`, `timestamp`, `timestamptz`, `uuid`, `decimal(p,s)` with 1 to 38 digits
of which `s` follow the point, and `vector(n)` with `n` from 1 to 65535. A
column of the key cannot be `json` or a vector.

`sha256` is 64 lower-case hexadecimal characters.

## What is refused

`load` refuses an unknown or missing key, an empty `licence`, `licence_url`,
`approved_by` or `approved_on`, a `name` that differs from the file's name or
has other characters than `a-z`, `0-9` and `-`, a file name with a separator or
`..`, and a list of files, columns or key that does not hold together.

`bench dataset verify <name>` then checks the length and the SHA-256 of every
file, and names the first that differs as corrupt.
