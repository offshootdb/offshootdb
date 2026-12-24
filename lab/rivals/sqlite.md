# SQLite

Version: SQLite 3.55.0, the copy bundled with `libsqlite3-sys` 0.41.0, through the `rusqlite`
crate 0.44.0. The adapter is `crates/bench/src/rivals/sqlite.rs`.

One table with a primary key, in one database file in write-ahead logging mode.

## Profiles

Each profile is a page size, with rowid tables or `WITHOUT ROWID`. The default is `4096-rowid`,
SQLite's own defaults.

`4096-rowid`, `4096-without-rowid`, `8192-rowid`, `8192-without-rowid`, `16384-rowid`,
`16384-without-rowid`

In the rowid profiles a single ascending integer key is declared `INTEGER PRIMARY KEY`, which
makes it the rowid. Any other key is a `PRIMARY KEY` with its own index.

## Settings

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `profile` | one of the six | none | The caller tries all and keeps the smallest. | this adapter |
| `page_size` | 4096, 8192 or 16384 | 4096 | Large rows fit better in large pages; small ones waste less in small pages. | [page_size](https://www.sqlite.org/pragma.html#pragma_page_size) |
| `without_rowid` | false or true | false | `WITHOUT ROWID` keeps the rows in the tree of the key, which saves the second tree for keys that are not one integer. | [WITHOUT ROWID](https://www.sqlite.org/withoutrowid.html) |
| `journal_mode` | wal | delete | Readers and the writer do not block each other. | [WAL](https://www.sqlite.org/wal.html) |
| `synchronous` | 2 (FULL) | 2 (FULL) | Every commit is durable. | [synchronous](https://www.sqlite.org/pragma.html#pragma_synchronous) |
| `cache_size` | `cache_bytes`, as KiB | -2000 (2000 KiB) | The memory the caller gives every rival for caching. Set on the writer and on each reader. | [cache_size](https://www.sqlite.org/pragma.html#pragma_cache_size) |
| `threads` | `threads` - 1 | 0 | Helper threads for sorting, which building an index does. | [threads](https://www.sqlite.org/pragma.html#pragma_threads) |
| `mmap_size` | 0 | 0 | Not set: memory-mapped reads would use memory outside the cache size. | [mmap_size](https://www.sqlite.org/pragma.html#pragma_mmap_size) |
| `auto_vacuum` | 0 (none) | 0 | Settle runs `VACUUM`. | [auto_vacuum](https://www.sqlite.org/pragma.html#pragma_auto_vacuum) |
| `encoding` | UTF-8 | UTF-8 | Our text is UTF-8. | [encoding](https://www.sqlite.org/pragma.html#pragma_encoding) |
| `wal_autocheckpoint` | 1000 pages | 1000 pages | Not changed. | [wal_autocheckpoint](https://www.sqlite.org/pragma.html#pragma_wal_autocheckpoint) |
| `transaction_rows` | 10000 | 1 (each statement alone) | A commit for each row would time the disk's sync, not the database. | [FAQ 19](https://www.sqlite.org/faq.html#q19) |
| `prepared_statements` | true | none | Each statement is parsed once and run with new values. | [prepare](https://www.sqlite.org/c3ref/prepare.html) |

Reported by `settings()` from the database, not set:

| Reported | Reason |
|---|---|
| `page_count` | The pages of the file, which gives its size. |
| `freelist_count` | Pages that hold nothing; none are left after `VACUUM`. |

Also in the code:

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `ANALYZE` | at settle | not run | Statistics for the query planner. | [ANALYZE](https://www.sqlite.org/lang_analyze.html) |
| `VACUUM` | at settle | not run | Rebuilds the file without free space. | [VACUUM](https://www.sqlite.org/lang_vacuum.html) |
| `wal_checkpoint(TRUNCATE)` | at settle | passive, by itself | Moves the log into the database and empties it. A busy checkpoint is an error. | [wal_checkpoint](https://www.sqlite.org/pragma.html#pragma_wal_checkpoint) |
| `SQLITE_OPEN_READONLY`, `SQLITE_OPEN_NOMUTEX` | on each reader | read and write, serialized | Each reader has its own connection and one thread. | [open](https://www.sqlite.org/c3ref/open.html) |
| `ORDER BY rowid` | scans of rowid tables | none | Rows are inserted in key order, so this walks the table itself and sorts nothing. `WITHOUT ROWID` tables are read by their key. | [rowid tables](https://www.sqlite.org/rowidtable.html) |

The size on disk is every file in the folder, with the write-ahead log, empty after settle, and
its shared-memory index.

## Types

| Ours | SQLite |
|---|---|
| bool, i16, i32, i64 | `INTEGER` |
| date, time, timestamp, timestamptz | `INTEGER`, as we count them |
| f64 | `REAL`; NaN and -0 as their 8 bytes in a blob |
| f32 | 4 bytes in a blob |
| decimal(p, s), p ≤ 18 | the scaled integer as `INTEGER` |
| decimal(p, s), p > 18 | 16 bytes in a blob, big-endian with the sign turned, so that bytes sort as numbers |
| uuid | 16 bytes in a blob |
| text, json | `TEXT` |
| bytes | `BLOB` |
| vector(n) | 4n bytes in a blob |
| numeric, interval, halfvec, bit vector | refused |

SQLite stores an integer in as few bytes as its value needs, so a type's width is kept in
meaning and not in bytes. It keeps NaN as null and -0 as the integer 0, and it has no float of 4
bytes, hence the blobs ([types](https://www.sqlite.org/datatype3.html),
[floating point](https://www.sqlite.org/floatingpoint.html)). A float key column is refused.

## Considered and rejected

- `STRICT` tables: they refuse the blobs that keep NaN and -0 in a `REAL` column.
- `synchronous=NORMAL` or `OFF`, or `journal_mode=OFF`, for the load: the lab asks for `FULL`.
- `mmap_size`: see above.
- Page sizes of 32 and 64 KB: not among the lab's profiles.
- A compression extension: SQLite itself compresses nothing, and extensions are other products.

## Where this may be unfair to the rival

- SQLite stores rows uncompressed, so its size stands beside formats that compress. That is what
  SQLite ships.
- It commits durably during the load, while RocksDB loads with its log off.
- Each reader has its own cache of the full size, so several readers use more memory than one
  RocksDB cache. This favours SQLite.
- The shared-memory index, a small file, is counted in the size.
- `mmap_size` stays 0; an application that mapped the file might read faster.
