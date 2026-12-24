# DuckDB

Version: DuckDB v2.0.1, built from the sources bundled with the `duckdb` crate 1.20001.0, with no
extensions. The adapter is `crates/bench/src/rivals/duckdb.rs`.

One table in one database file, without an index.

**Point reads are not what DuckDB is for.** It is built for queries over many rows. Without a
primary key, a point read finds its row through zone maps, the smallest and largest value of
each block, and then reads that block's column. Read its point read numbers with that in mind.

## Profiles

One: `default`.

## Settings

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `profile` | default | none | Nothing to try for one table: DuckDB picks each column's compression itself. | this adapter |
| `threads` | `threads` | one for each core | The same for every rival. | [configuration](https://duckdb.org/docs/2.0/configuration/overview) |
| `memory_limit` | the larger of `cache_bytes` and 125 MB for each thread, set as `max_memory` | 80% of the machine's memory | The memory the caller gives every rival, but not below DuckDB's stated minimum. | [environment](https://duckdb.org/docs/2.0/guides/performance/environment) |
| `preserve_insertion_order` | true | true | A scan without `ORDER BY` returns the rows as they were loaded, which is key order. | [order preservation](https://duckdb.org/docs/2.0/sql/dialect/order_preservation) |
| `autoinstall_known_extensions` | false | true | A benchmark fetches nothing from the network. | [configuration](https://duckdb.org/docs/2.0/configuration/overview) |
| `autoload_known_extensions` | false | true | The same. | [configuration](https://duckdb.org/docs/2.0/configuration/overview) |
| `storage_compatibility_version` | latest | latest | The newest storage format, with all its compression. Written out so that a later version cannot change it unseen. | [storage](https://duckdb.org/docs/2.0/internals/storage) |
| `arrow_lossless_conversion` | true | false | Query results carry a uuid as its 16 bytes and not as text. | [configuration](https://duckdb.org/docs/2.0/configuration/overview) |
| `checkpoint_threshold` | 16 MiB | 16 MiB | Not changed; settle forces a checkpoint. | [checkpoint](https://duckdb.org/docs/2.0/sql/statements/checkpoint) |
| `force_compression` | auto | auto | Not changed: DuckDB chooses for each column segment. | [configuration](https://duckdb.org/docs/2.0/configuration/overview) |
| `primary_key` | none | none | DuckDB's guide advises against constraints and indexes for bulk data unless they guard integrity. No column is declared `NOT NULL` either. | [indexing](https://duckdb.org/docs/2.0/guides/performance/indexing), [schema](https://duckdb.org/docs/2.0/guides/performance/schema) |
| `load` | appender | none | DuckDB's way to load rows from a program. | [appender](https://duckdb.org/docs/2.0/data/appender) |

Reported by `settings()` from the file, not set:

| Reported | Reason |
|---|---|
| `storage_version` | Shows that the newest storage format was written. |
| `file_block_size` | The unit the file grows by. |
| `file_free_blocks` | Blocks that are counted in the size and hold nothing. |
| `file_compressions` | The compression methods DuckDB chose. |

Settle runs `FORCE CHECKPOINT`, closes the database and opens it again
([checkpoint](https://duckdb.org/docs/2.0/sql/statements/checkpoint)). The size on disk is every
file in the folder.

## Types

| Ours | DuckDB |
|---|---|
| bool | `BOOLEAN` |
| i16, i32, i64 | `SMALLINT`, `INTEGER`, `BIGINT` |
| f32, f64 | `FLOAT`, `DOUBLE` |
| decimal(p, s) | `DECIMAL(p, s)` |
| date, time | `DATE`, `TIME` |
| timestamp, timestamptz | `TIMESTAMP`, `TIMESTAMPTZ` |
| uuid | `UUID` |
| text, json | `VARCHAR` |
| bytes | `BLOB` |
| vector(n) | `FLOAT[n]` |
| numeric, interval, halfvec, bit vector | refused |

We count days and microseconds from 2000 and DuckDB from 1970, so both are shifted. Its plus and
minus infinity are its largest value and that value negated; ours map to them.
([types](https://duckdb.org/docs/2.0/sql/data_types/overview)) A float key column is refused.

## Considered and rejected

- A primary key with its ART index: see above. It would speed point reads and cost load time and
  space.
- `preserve_insertion_order=false`: it saves memory on large loads and gives up the order a scan
  relies on.
- Forcing one compression method: DuckDB's own choice for each segment is what its users get.
- `ENUM` for text with few values: it needs the values before the table is made.

## Where this may be unfair to the rival

- Point reads: see above.
- `memory_limit` bounds all of DuckDB's work, queries included, while the cache settings of
  others bound only their block caches. A small `cache_bytes` is harder on DuckDB.
- The appender is fed row by row. Appending whole Arrow arrays may load faster.
- The crate has no uuid value, so each uuid goes in as text that DuckDB parses. Load time
  includes that.
- A scan hands results over as Arrow arrays, which the adapter copies into our batches.
- DuckDB's file is made of large blocks, so a small table takes a few of them however few its
  rows.
