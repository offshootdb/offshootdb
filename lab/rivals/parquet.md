# Parquet

Version: the `parquet` crate 60.2.0 of `arrow-rs`, with `arrow` 60.2.0 and zstd. The adapter is
`crates/bench/src/rivals/parquet.rs`.

One file, written once and read with the crate's own Arrow reader. Parquet is a file format, not
a database: it has no point reads, and `point_read` returns `NotSupported`.

## Profiles

All use a dictionary; they differ in what a column falls back to when its dictionary grows too
large. The default is `dict-plain`, the Parquet writer's own default.

| Profile | Writer version | Fallback |
|---|---|---|
| `dict-plain` | 1 | plain |
| `dict-delta` | 2 | delta encodings for integers and byte arrays |
| `dict-delta-bss` | 2 | the same, and byte stream split for floats and vectors |

## Settings

"Default" is the writer's default.

| Setting | Value | Default | Reason | Source |
|---|---|---|---|---|
| `profile` | one of the three | none | The caller tries all and keeps the smallest. | this adapter |
| `writer_version` | `PARQUET_1_0` or `PARQUET_2_0` | `PARQUET_1_0` | Version 2 brings the delta encodings. | [WriterPropertiesBuilder](https://docs.rs/parquet/60.2.0/parquet/file/properties/struct.WriterPropertiesBuilder.html) |
| `compression` | zstd level 3 | uncompressed | The same level as RocksDB. | [configurations](https://parquet.apache.org/docs/file-format/configurations/) |
| `dictionary` | true | true | Columns with few values shrink to their indexes. | [encodings](https://parquet.apache.org/docs/file-format/data-pages/encodings/) |
| `fallback_encoding` | by profile | plain | What a column is written as once its dictionary is too large. | [encodings](https://parquet.apache.org/docs/file-format/data-pages/encodings/) |
| `max_row_group_rows` | 1048576 | 1048576 | The lab's row group. | [configurations](https://parquet.apache.org/docs/file-format/configurations/) |
| `statistics` | page | page | Smallest and largest value of each page. | [page index](https://parquet.apache.org/docs/file-format/pageindex/) |
| `page_index` | true | true | A reader can skip pages. | [page index](https://parquet.apache.org/docs/file-format/pageindex/) |
| `dictionary_page_size_limit` | 1 MiB | 1 MiB | Not changed. | [WriterPropertiesBuilder](https://docs.rs/parquet/60.2.0/parquet/file/properties/struct.WriterPropertiesBuilder.html) |
| `data_page_size_limit` | 1 MiB | 1 MiB | Not changed. | [configurations](https://parquet.apache.org/docs/file-format/configurations/) |
| `data_page_row_count_limit` | 20000 | 20000 | Not changed. | [WriterPropertiesBuilder](https://docs.rs/parquet/60.2.0/parquet/file/properties/struct.WriterPropertiesBuilder.html) |
| `created_by` | the writer's name | the writer's name | Not changed. | [WriterPropertiesBuilder](https://docs.rs/parquet/60.2.0/parquet/file/properties/struct.WriterPropertiesBuilder.html) |
| `write_threads` | 1 | 1 | The writer encodes on the calling thread. | [ArrowWriter](https://docs.rs/parquet/60.2.0/parquet/arrow/arrow_writer/struct.ArrowWriter.html) |
| `decode_threads` | 1 | 1 | `decode_native` measures one core. | [arrow reader](https://docs.rs/parquet/60.2.0/parquet/arrow/arrow_reader/index.html) |
| `decode_batch_sizes` | 1024, 8192 | 1024 | `decode_native` times both when a reader is made and keeps the faster. | [arrow reader](https://docs.rs/parquet/60.2.0/parquet/arrow/arrow_reader/index.html) |
| `decode_string_type` | `Utf8View`, `BinaryView` | `Utf8`, `Binary` | Views decode strings without copying them, the reader's fastest. | [arrow reader](https://docs.rs/parquet/60.2.0/parquet/arrow/arrow_reader/index.html) |

Reported by `settings()`, not set:

| Reported | Reason |
|---|---|
| `decode_native_batch_size` | The batch size that was faster for the last reader. |
| `file_row_groups` | The row groups the file has. |
| `file_version` | The format version written in the footer, 1 or 2. |
| `file_compression` | The codec of every column chunk, read from the file. The file does not record the level. |
| `file_encodings` | The encodings each column was really written with, read from the file. |
| `file_has_page_index` | That every column chunk has its page index. |

Settle syncs the file and its folder. The size on disk is that file.

`decode_native` reads the whole file into memory once, when the reader is made, decodes it on
one thread into Arrow arrays, and hands every array to `black_box`. It converts nothing to our
batches: that would charge Parquet for our format. `scan` reads from the file and does convert,
since it returns our batches, as every rival's scan does.

## Types

| Ours | Arrow | Parquet |
|---|---|---|
| bool | `Boolean` | `BOOLEAN` |
| i16 | `Int16` | `INT32`, as a 16-bit integer |
| i32, i64 | `Int32`, `Int64` | `INT32`, `INT64` |
| f32, f64 | `Float32`, `Float64` | `FLOAT`, `DOUBLE` |
| decimal(p, s) | `Decimal128(p, s)` | `DECIMAL` in `INT32` (p ≤ 9), `INT64` (p ≤ 18) or bytes |
| date | `Date32` | `DATE` |
| time | `Time64` in microseconds | `TIME` |
| timestamp, timestamptz | `Timestamp` in microseconds, without and with UTC | `TIMESTAMP` |
| uuid | `FixedSizeBinary(16)` | `FIXED_LEN_BYTE_ARRAY(16)` |
| text, json | `Utf8` | `BYTE_ARRAY`, as a string |
| bytes | `Binary` | `BYTE_ARRAY` |
| vector(n) | `FixedSizeList` of n `Float32` | a list of `FLOAT` |
| numeric, interval, halfvec, bit vector | refused | |

We count days and microseconds from 2000 and Parquet from 1970, so both are shifted. Parquet has
no infinity; ours stay the smallest and largest value. A float key column is refused.

## Considered and rejected

- Bloom filters: they serve lookups, which this rival does not offer.
- A larger dictionary page, so that more columns keep their dictionary: not the writer's default,
  and it grows the memory a reader needs.
- snappy or LZ4: the lab asks for zstd level 3.
- Writing columns on several threads: the crate's `ArrowWriter` does not.

## Where this may be unfair to the rival

- The dictionary stays on for floats in `dict-delta-bss`, so byte stream split takes effect only
  where a dictionary grows too large. A writer that knew its columns would turn the dictionary off
  for them.
- The rows arrive sorted and are written as they are; no other sorting for compression is done.
- Batch sizes and the string type are chosen for decoding speed only.
- No point reads, though a reader with a page index could offer them.
