# RocksDB

Version: RocksDB 11.8.1, built from source by the `rocksdb` crate 0.25.0
(`librocksdb-sys` 0.19.0+11.8.1) with zstd as the only compression library. The adapter is
`crates/bench/src/rivals/rocksdb.rs`.

The table is one column family. The key is `base::keyenc::encode_key` of the key columns. The
value is a null bitmap and then the other columns; the layout is in the module comment.

## Profiles

Each profile is one block size with one way of writing integers. The default is `16k-varint`:
16 KB is the block size RocksDB's tuning guide starts from.

`16k-varint`, `16k-fixed`, `32k-varint`, `32k-fixed`, `64k-varint`, `64k-fixed`

## Settings

"Default" is what this build of RocksDB uses when nothing is set.

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `profile` | one of the six | none | The caller tries all and keeps the smallest. | this adapter |
| `number_style` | `varint` or `fixed` | none | RocksDB stores bytes, so the row format is ours. Zigzag varints are shorter before compression; fixed widths sometimes compress better. Both are tried. | this adapter |
| `block_size` | 16384, 32768 or 65536 | 4096 | The guide suggests 16 KB; larger blocks give the compressor more to work with. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `compression` | `kZSTD` | `kNoCompression` | zstd on every level. | [Compression](https://github.com/meta/rocksdb/wiki/Compression) |
| `compression_opts` | level 3, the library's window, no dictionary | level left to the library | zstd level 3, the same as every rival that takes a level. | [Compression](https://github.com/meta/rocksdb/wiki/Compression) |
| `bottommost_compression` | `kZSTD` | off | After settle every row is on the bottom level. | [Compression](https://github.com/meta/rocksdb/wiki/Compression) |
| `bottommost_compression_opts` | level 3, `max_dict_bytes` 16384, `zstd_max_train_bytes` 1638400 | no dictionary | A dictionary for each file, trained on 100 times its size, as RocksDB advises for zstd's trainer. | [Dictionary Compression](https://github.com/meta/rocksdb/wiki/Dictionary-Compression) |
| `level_compaction_dynamic_level_bytes` | true | true | Keeps most data on the last level. Written out because it matters for space. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `compaction_style` | level | level | The default, and the one with the least space overhead. | [Leveled Compaction](https://github.com/meta/rocksdb/wiki/Leveled-Compaction) |
| `num_levels` | 7 | 7 | Not changed. | [Leveled Compaction](https://github.com/meta/rocksdb/wiki/Leveled-Compaction) |
| `write_buffer_size` | 64 MB | 64 MB | Not changed. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `target_file_size_base` | 64 MB | 64 MB | Not changed. | [Leveled Compaction](https://github.com/meta/rocksdb/wiki/Leveled-Compaction) |
| `index_type` | `kTwoLevelIndexSearch` | `kBinarySearch` | Partitioned index: only the parts in use take cache. | [Partitioned Index and Filters](https://github.com/meta/rocksdb/wiki/Partitioned-Index-Filters) |
| `partition_filters` | true | false | Partitioned filters, for the same reason. | [Partitioned Index and Filters](https://github.com/meta/rocksdb/wiki/Partitioned-Index-Filters) |
| `metadata_block_size` | 4096 | 4096 | The size of one partition. | [Partitioned Index and Filters](https://github.com/meta/rocksdb/wiki/Partitioned-Index-Filters) |
| `filter_policy` | full Bloom filter, 10 bits for each key | none | Point reads of missing keys skip the data blocks. | [Bloom Filter](https://github.com/meta/rocksdb/wiki/RocksDB-Bloom-Filter) |
| `whole_key_filtering` | true | true | Point reads use whole keys. | [Bloom Filter](https://github.com/meta/rocksdb/wiki/RocksDB-Bloom-Filter) |
| `cache_index_and_filter_blocks` | true | false | Index and filters count against the cache size, so the memory given is the memory used. | [Block Cache](https://github.com/meta/rocksdb/wiki/Block-Cache) |
| `pin_l0_filter_and_index_blocks_in_cache` | true | false | Recommended together with the line above. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `pin_top_level_index_and_filter` | true | true | The top level of a partitioned index stays in the cache. | [Partitioned Index and Filters](https://github.com/meta/rocksdb/wiki/Partitioned-Index-Filters) |
| `format_version` | 7 | 7 | The newest the build writes by default. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `checksum` | `kXXH3` | `kXXH3` | Not changed. | [Basic Operations](https://github.com/meta/rocksdb/wiki/Basic-Operations) |
| `block_cache_type` | HyperClockCache | HyperClockCache | RocksDB's own default kind, built at the size asked for. | [Block Cache](https://github.com/meta/rocksdb/wiki/Block-Cache) |
| `block_cache_bytes` | `cache_bytes` | 32 MB | The memory the caller gives every rival for caching. | [Block Cache](https://github.com/meta/rocksdb/wiki/Block-Cache) |
| `use_direct_reads` | true | false | RocksDB caches blocks itself; the operating system would cache them again. | [Direct IO](https://github.com/meta/rocksdb/wiki/Direct-IO) |
| `use_direct_io_for_flush_and_compaction` | true | false | The same, for background writes. | [Direct IO](https://github.com/meta/rocksdb/wiki/Direct-IO) |
| `compaction_readahead_size` | 2 MB | 2 MB | Not changed. | [Direct IO](https://github.com/meta/rocksdb/wiki/Direct-IO) |
| `max_background_jobs` | `threads`, at least 2 | 2 | `increase_parallelism` with the caller's thread count. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `max_open_files` | -1 | -1 | Not changed: every file stays open. | [Setup Options](https://github.com/meta/rocksdb/wiki/Setup-Options-and-Basic-Tuning) |
| `create_if_missing` | true | false | The folder starts empty. | [Basic Operations](https://github.com/meta/rocksdb/wiki/Basic-Operations) |
| `wal_during_load` | off | on | The load is one pass that is repeated from the start if it fails. | [Basic Operations](https://github.com/meta/rocksdb/wiki/Basic-Operations) |
| `bottommost_level_compaction` | force | only files a compaction filter would change | Settle flushes, compacts every key with the bottom level rewritten, so all of it gets the dictionary, and waits for background work. | [Manual Compaction](https://github.com/meta/rocksdb/wiki/Manual-Compaction) |
| `scan_readahead_size` | 2 MB | automatic, from 8 KB up | A scan reads the whole table. | [Iterator](https://github.com/meta/rocksdb/wiki/Iterator) |
| `scan_fill_cache` | false | true | A full scan must not push out what point reads use. | [Basic Operations](https://github.com/meta/rocksdb/wiki/Basic-Operations) |

Reported by `settings()` from the table properties, not set:

| Reported | Reason |
|---|---|
| `data_bytes` | What the data blocks cost. |
| `index_bytes` | What the index costs. |
| `filter_bytes` | What the Bloom filters cost. |

The size on disk is every file in the folder but the text logs, `LOG` and `LOG.old.*`.

## Types

| Ours | In the value |
|---|---|
| bool | 1 byte |
| i16, i32, i64 | zigzag varint, or 2, 4 or 8 bytes |
| f32, f64 | 4 or 8 bytes |
| decimal(p, s) | the scaled integer: zigzag varint, or 4 (p ≤ 9), 8 (p ≤ 18) or 16 bytes |
| date, time, timestamp, timestamptz | as integers of our own, 4 or 8 bytes |
| uuid | 16 bytes |
| text, json, bytes | varint length and the bytes |
| vector(n) | n f32 |
| numeric, interval, halfvec, bit vector | refused |

A float key column is refused.

## Considered and rejected

- Building the files with `SstFileWriter` and ingesting them: RocksDB's fastest way to load, but
  the lab times a load through the write path.
- Universal compaction: it trades space for fewer writes, and nothing is written after the load.
- Lighter compression on upper levels: zstd is asked for on every level.
- Ribbon filters: smaller than Bloom filters for more work to build. The lab's setting is Bloom.
- A prefix Bloom filter or a hash index: the point reads are of whole keys.
- Column families for groups of columns: a layout an application would design for its queries.
- `async_io` for scans: it needs a build with io_uring and exists on Linux only.

## Where this may be unfair to the rival

- The row format is ours. A system built on RocksDB, such as MyRocks, may pack rows more tightly.
- A scan decodes whole rows; RocksDB has no columns to skip.
- Loading goes through `WriteBatch`, not through ingestion of built files.
- With direct reads RocksDB gets no help from the operating system's page cache, which the other
  embedded rivals do use beside their own caches.
- The dictionary is trained on blocks picked at random, so two loads of the same rows can differ
  a little in size.
- On macOS direct I/O is the `F_NOCACHE` flag, which is not the same as `O_DIRECT` on Linux.
