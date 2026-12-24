# PostgreSQL

Version: PostgreSQL 18, any minor version, from the folder of programs the caller names. Other
major versions are refused. `settings()` reports the minor version that ran; the adapter was
built and tested with 18.7. The server needs a build with LZ4. The adapter is
`crates/bench/src/rivals/postgres.rs`.

A server of its own in the rival's folder: `initdb`, then `pg_ctl start`, reached over a Unix
socket in that folder with TCP off. It is stopped when the rival and its readers are dropped. It
refuses to run as root.

## Profiles

One: `default`.

## Settings

Set in `postgresql.conf`, or by `initdb`. "Default" is PostgreSQL 18's.

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `profile` | default | none | One set of values that suit a table loaded once. | this adapter |
| `listen_addresses` | empty | localhost | TCP off. | [connections](https://www.postgresql.org/docs/18/runtime-config-connection.html) |
| `port` | 5432 | 5432 | It only names the socket. | [connections](https://www.postgresql.org/docs/18/runtime-config-connection.html) |
| `unix_socket_directories` | the rival's folder | /tmp | The server is reached only from that folder. Not reported: it is a path. | [connections](https://www.postgresql.org/docs/18/runtime-config-connection.html) |
| `unix_socket_permissions` | 0700 | 0777 | Only the owner connects, which is what makes `trust` safe. | [connections](https://www.postgresql.org/docs/18/runtime-config-connection.html) |
| `shared_buffers` | `cache_bytes`, at least 128 kB | 128 MB | The memory the caller gives every rival for caching. | [resource use](https://www.postgresql.org/docs/18/runtime-config-resource.html) |
| `default_toast_compression` | lz4 | pglz | Long values are compressed with LZ4. | [client defaults](https://www.postgresql.org/docs/18/runtime-config-client.html) |
| `max_wal_size` | 16 GB | 1 GB | No checkpoint is forced by log volume during a load. | [populating a database](https://www.postgresql.org/docs/18/populate.html) |
| `wal_level` | minimal | replica | A table made and filled in one transaction is then not written to the log too. | [populating a database](https://www.postgresql.org/docs/18/populate.html) |
| `max_wal_senders` | 0 | 10 | Needed for `wal_level=minimal`. | [replication](https://www.postgresql.org/docs/18/runtime-config-replication.html) |
| `autovacuum` | off | on | The table is loaded once and vacuumed by settle; a worker later would change the size and add noise. | [vacuuming](https://www.postgresql.org/docs/18/runtime-config-vacuum.html) |
| `maintenance_work_mem` | 1 GB | 64 MB | For building the primary key and for `VACUUM`. | [populating a database](https://www.postgresql.org/docs/18/populate.html) |
| `synchronize_seqscans` | off | on | A scan then starts at the first row and returns the rows in the order they were loaded. | [compatibility](https://www.postgresql.org/docs/18/runtime-config-compatible.html) |
| `logging_collector` | off | off | The log goes to `server.log` by way of `pg_ctl`. | [logging](https://www.postgresql.org/docs/18/runtime-config-logging.html) |
| `max_worker_processes` | `threads`, at least 8 | 8 | Room for the parallel workers below. | [resource use](https://www.postgresql.org/docs/18/runtime-config-resource.html) |
| `max_parallel_workers` | `threads` | 8 | The same thread count for every rival. | [resource use](https://www.postgresql.org/docs/18/runtime-config-resource.html) |
| `max_parallel_maintenance_workers` | `threads` - 1 | 2 | The workers that help build the index, beside the leader. | [resource use](https://www.postgresql.org/docs/18/runtime-config-resource.html) |
| `locale` | C | from the environment | `initdb --locale=C`: text sorts by its bytes, as our keys do, and fastest. | [locale](https://www.postgresql.org/docs/18/locale.html) |
| `server_encoding` | UTF8 | from the locale | `initdb --encoding=UTF8`. | [initdb](https://www.postgresql.org/docs/18/app-initdb.html) |
| `load` | binary `COPY`, then the primary key, in one transaction | none | PostgreSQL's advice for a bulk load. | [COPY](https://www.postgresql.org/docs/18/sql-copy.html), [populating a database](https://www.postgresql.org/docs/18/populate.html) |

Not changed, and reported by `settings()` from the server:

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `server_version` | 18 | none | Which server ran. | [preset options](https://www.postgresql.org/docs/18/runtime-config-preset.html) |
| `block_size` | 8192 | 8192 | Fixed when the server is built. | [preset options](https://www.postgresql.org/docs/18/runtime-config-preset.html) |
| `data_checksums` | on | on | What `initdb` of 18 does. | [initdb](https://www.postgresql.org/docs/18/app-initdb.html) |
| `fsync` | on | on | Durable, as every rival is after settle. | [write ahead log](https://www.postgresql.org/docs/18/runtime-config-wal.html) |
| `synchronous_commit` | on | on | A commit is on disk when it returns. | [write ahead log](https://www.postgresql.org/docs/18/runtime-config-wal.html) |
| `full_page_writes` | on | on | Safe against torn pages. | [write ahead log](https://www.postgresql.org/docs/18/runtime-config-wal.html) |
| `work_mem` | 4 MB | 4 MB | No query of the lab sorts or hashes. | [resource use](https://www.postgresql.org/docs/18/runtime-config-resource.html) |
| `io_method` | worker | worker | The default way of reading ahead. | [resource use](https://www.postgresql.org/docs/18/runtime-config-resource.html) |
| `jit` | on | on | Takes effect only in a server built with LLVM, and only for costly queries. | [query planning](https://www.postgresql.org/docs/18/runtime-config-query.html) |

Also in the code:

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `initdb -U postgres --auth=trust --no-instructions` | at load | the system user; trust, with a warning | No password over a socket only the owner can open. | [initdb](https://www.postgresql.org/docs/18/app-initdb.html) |
| `pg_ctl start -w`, `stop -w -m fast` | at load and drop | wait, fast | The server is ready when `start` returns and gone when `stop` returns. | [pg_ctl](https://www.postgresql.org/docs/18/app-pg-ctl.html) |
| `LC_ALL=C` | for those programs | from the environment | They then behave the same whatever the caller's environment sets. | [locale](https://www.postgresql.org/docs/18/locale.html) |
| `VACUUM (FULL, FREEZE, ANALYZE)`, then `CHECKPOINT` | at settle | not run | Rewrites the table without free space, freezes every row, and writes all to disk. | [VACUUM](https://www.postgresql.org/docs/18/sql-vacuum.html), [CHECKPOINT](https://www.postgresql.org/docs/18/sql-checkpoint.html) |
| prepared statements | point reads | none | Each is parsed once and run with new values. | [PREPARE](https://www.postgresql.org/docs/18/sql-prepare.html) |

The size is `pg_total_relation_size`: the table, its overflow table and its indexes.

## Types

| Ours | PostgreSQL |
|---|---|
| bool | `boolean` |
| i16, i32, i64 | `smallint`, `integer`, `bigint` |
| f32, f64 | `real`, `double precision` |
| decimal(p, s) | `numeric(p, s)` |
| date, time | `date`, `time` |
| timestamp, timestamptz | `timestamp`, `timestamptz` |
| uuid | `uuid` |
| text, json | `text`, `json` |
| bytes | `bytea` |
| vector(n) | `real[]` |
| numeric, interval, halfvec, bit vector | refused |

PostgreSQL counts dates and times from 2000, as we do, with the same infinities. Its text holds
no zero byte, so such a value is refused. A float key column is refused.

## Considered and rejected

- `pgvector`: an extension, not part of PostgreSQL.
- `jsonb`: it stores a parsed form and does not return the text it was given.
- `ORDER BY` the key in scans: an index scan or a sort on every scan.
- An unlogged table: its rows are lost after a crash.
- `effective_cache_size`, `random_page_cost`: they steer the planner, and the lab's queries have
  one sensible plan.
- `huge_pages`: needs a setting of the machine.

## Where this may be unfair to the rival

- A server answers every call over a socket, where the embedded rivals are a function call away.
  Point reads pay for that. It is how PostgreSQL is used.
- The size leaves out the write-ahead log and the system catalogs, which a server needs. This
  favours PostgreSQL.
- A scan reads the table in the order it was filled and sorts nothing. This favours PostgreSQL:
  SQL promises that order only with `ORDER BY`.
- A vector is a `real[]`, which has a header for each value.
- The server's build is the caller's: its compiler settings and whether it has LLVM change speed.
