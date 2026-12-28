Status: signed, version 1, on 24 December 2026 by het-dave

**Added after the signature, on 26 December 2026 (M03-S13), and not signed yet:** squeezed batches (6.4), encodings 15, 16 and 17 (7.14 to 7.16), their rows in the table of section 7, and example 13.6. They are for cold blocks only. Nothing that was signed changes, and every block written before reads as it did. The owner's merge of M03-S13 signs them.

**Changing this document** (contracts C1). A later change needs a new format version or, before Gate 1 only, a new signature by the owner. A later milestone may add a section for its own reserved ids; the owner's merge signs it.

# Block format, version 1

These are the bytes of one block. The aim is that a second reader can be written from this text alone.

It covers the data block and the long value blocks behind it. It does not cover files, index and filter pages, the log or keys.

## 1. Rules for all bytes

- **Numbers.** Integers are little-endian. Signed integers are two's complement. Floats are IEEE 754 binary32 and binary64, stored as their bit pattern. Lookup keys (4.5) and numeric values (4.6) are big-endian, so that byte order equals value order.
- **Bits.** In a string of words of W bits, bit k is bit `k mod W` of word `k div W`, counted from the least significant bit.
- **Offsets in the tables** count from the first byte of the structure the table describes.
- **Offsets stored in a block** count from the body start, which is byte 64 of the block. Three kinds do not: batch offsets inside column data count from the first byte of that column data (5.1), batch key offsets from the first key byte (4.5), and long value offsets from the end of the data block (8).
- **Parts.** Every part of a structure starts on a multiple of 8 counted from the body start. Where the part before it has a variable length, a table writes this as `round8(...)`. The exceptions are the places a table marks "follows directly" and the fields of a fixed header, which stand at the offsets given. `round8(...)` holds even when the part that starts there is empty; an empty patch list (6.2) is the one exception.
- **Gaps** between parts are zero, and so are the unused bytes of a fixed field. A reader need not look at them. They never get a meaning.
- **Reserved bytes and undefined flag bits** are zero. A reader refuses any other content with `NotSupported`.
- **On its own.** A block is decoded from its own bytes and, when sealed, its key. No schema, no other block and no file name is needed. A long value is not part of the data block: it is in blocks of its own (8).
- **Writer rules.** A sentence that starts with "Writer:" says what the version 1 writer does. A reader accepts any bytes that keep the other rules.
- **Errors.** `Corrupt`: a value that cannot be. `NotSupported`: something a later writer may have made. `VersionTooNew`: another format version. An error names offsets, ids and counts, never a value or a key.

`round8(x)` below is x rounded up to a multiple of 8.

## 2. A block

```
data block        | open header 64 | body                              | tag 16, sealed only |
  its body        | body header 64 | column entries, 64 each | batch keys | column data and long value tables |
long value block  | open header 64 | body: chunk header 32, then data  | tag 16, sealed only |
```

A data block holds rows of one table and one schema version, from any number of branches. Its long value blocks follow it directly. Blocks are packed without padding between them. With encryption on, a writer puts the rows of one encryption domain only in a block (spec 6.6).

The header fields that spec 6.5 asks for:

| Spec 6.5 | Here |
|---|---|
| Neutral magic bytes and format version | open header: `magic`, `format_version` |
| CRC32C over the stored bytes | open header: `checksum` |
| Row count, column count, column offsets | body header: `rows`, `columns`; column entry: `offset` |
| Encoding id per column | column entry: `encoding` |
| Lowest and highest sequence number | body header: `min_seq`, `max_seq` |
| Encryption domain and key id | open header: `domain`, `key_id` |
| Min and max per column | column entry: `stat_flags`, `min_len`, `max_len`, `min`, `max` |
| Reserved space | open header bytes 44 to 63, body header bytes 48 to 63, and more in smaller structures |

## 3. Open header, 64 bytes

It is never secret.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 8 | `magic` | `89 42 4C 4B 0D 0A 1A 0A` |
| 8 | 2 | `format_version` | 1 |
| 10 | 1 | `kind` | 1 data, 2 long value. 3 to 15 are unused. 16 and above belong to other documents, which also say what `header_len` means for them |
| 11 | 1 | `flags` | bit 0 sealed, bit 1 cold |
| 12 | 4 | `header_len` | size of the body header. Data block: `64 + 64*columns + 4*(batches + 1) + batch_key_bytes`, exact. Long value block: 32 |
| 16 | 4 | `stored_len` | the whole block: this header, the body and the tag |
| 20 | 4 | `checksum` | CRC32C of the `stored_len` bytes of the block, with these 4 bytes taken as zero |
| 24 | 4 | `domain` | encryption domain, 0 none |
| 28 | 4 | `key_id` | key inside the domain, 0 none |
| 32 | 12 | `nonce` | chosen by the sealer |
| 44 | 20 | reserved | zero |

The sizes add up to 64.

- **CRC32C** (Castagnoli): polynomial `0x1EDC6F41`, input and output reflected, start value and final XOR `0xFFFFFFFF`. The 9 bytes `123456789` give `0xE3069283`.
- **Never changes, in any version:** the magic, the places of `format_version`, `stored_len` and `checksum`, and the way the checksum is computed. So an old reader can tell a damaged block from a newer one.
- A block that is not sealed has `domain`, `key_id` and `nonce` all zero, else `Corrupt`.
- A cold block may use zstd (encodings 10, 11 and 15 to 17, long value codec 1). Writer: a hot block never does. A reader does not depend on the flag.

## 4. Body of a data block

### 4.1 Body header, 64 bytes

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 4 | `rows` | 1 to 65,536 |
| 4 | 2 | `columns` | 4 to 1,603, the three internal columns included |
| 6 | 2 | `batches` | `rows / 1,024`, rounded up |
| 8 | 4 | `table` | table id |
| 12 | 4 | `schema_version` | version of the table's schema |
| 16 | 8 | `min_seq` | lowest sequence number of any row |
| 24 | 8 | `max_seq` | highest sequence number of any row |
| 32 | 2 | `key_columns` | 1 to 255, and at most `columns - 3` |
| 34 | 2 | `flags` | no bit is defined |
| 36 | 4 | `deletes` | rows whose operation is 1; at most `rows` |
| 40 | 4 | `batch_key_bytes` | length of the key bytes in the batch keys |
| 44 | 4 | `body_len` | length of the whole body: `stored_len - 64`, less 16 when sealed |
| 48 | 16 | reserved | zero |

The sizes add up to 64. `columns` column entries follow at offset 64, and the batch keys at `64 + 64*columns`. Then come the column data in the order of the entries, each column's long value table (if it has one) right behind its data. The first starts at `round8(header_len)`, each later part at `round8` of the end of the one before. The body ends with the last byte of the last part.

### 4.2 Column entry, 64 bytes

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 4 | `id` | column id, unique in the block |
| 4 | 1 | `type` | type tag (4.3) |
| 5 | 1 | `key_position` | 0: not a key column. 1 to `key_columns`: its place in the key, each place once |
| 6 | 2 | `encoding` | encoding id (7) |
| 8 | 4 | `type_param` | parameter of the type (4.3) |
| 12 | 4 | `offset` | start of the column data |
| 16 | 4 | `length` | length of the column data; the long value table is not counted |
| 20 | 4 | `nulls` | rows that are null |
| 24 | 4 | `long_values` | rows stored as long values (8). 0 unless the class is 8 and the column is not a key column |
| 28 | 1 | `stat_flags` | bit 0 has min, bit 1 has max, bit 2 min is exact, bit 3 max is exact, bit 4 a NaN is present |
| 29 | 1 | `min_len` | 0 to 16 |
| 30 | 1 | `max_len` | 0 to 16 |
| 31 | 1 | `key_flags` | bit 0 descending; only on a key column |
| 32 | 16 | `min` | the first `min_len` bytes count |
| 48 | 16 | `max` | the first `max_len` bytes count |

The sizes add up to 64.

### 4.3 Column types and storage classes

The tags count from 1 in the order of `ColumnType`. The class says how values are stored: 1 bit, 2 i16, 3 i32, 4 i64, 5 i128, 6 f32, 7 f64, 8 variable bytes, 9 fixed width. The value width is the bytes one value takes, and 0 for classes 1 and 8.

| Tag | Type | `type_param` | Class | Value width | A value |
|---|---|---|---|---|---|
| 1 | Bool | 0 | 1 | 0 | false or true |
| 2 | I16 | 0 | 2 | 2 | |
| 3 | I32 | 0 | 3 | 4 | |
| 4 | I64 | 0 | 4 | 8 | |
| 5 | F32 | 0 | 6 | 4 | |
| 6 | F64 | 0 | 7 | 8 | |
| 7 | Decimal | `precision + 256*scale`; precision 1 to 38, scale at most precision | 5 | 16 | the number times `10^scale` |
| 8 | Numeric | 0 | 8 | 0 | the bytes of 4.6 |
| 9 | Date | 0 | 3 | 4 | days from 2000-01-01 |
| 10 | Time | 0 | 4 | 8 | microseconds from midnight |
| 11 | Timestamp | 0 | 4 | 8 | microseconds from 2000-01-01 |
| 12 | TimestampTz | 0 | 4 | 8 | the same, in UTC |
| 13 | Interval | 0 | 9 | 16 | months i32, days i32, microseconds i64 |
| 14 | Uuid | 0 | 9 | 16 | its 16 bytes |
| 15 | Text | 0 | 8 | 0 | UTF-8 |
| 16 | Bytes | 0 | 8 | 0 | any bytes |
| 17 | Json | 0 | 8 | 0 | the document as UTF-8 text |
| 18 | Vector | dims, 1 to 65,535 | 9 | `4*dims` | dims f32 |
| 19 | HalfVector | dims, 1 to 65,535 | 9 | `2*dims` | dims 16-bit float patterns |
| 20 | BitVector | bits, at least 1 | 9 | `bits / 8`, rounded up | the bytes as given |

For Date, Timestamp and TimestampTz the smallest and largest integer mean minus and plus infinity. Another tag, another parameter or a class that is not the tag's is `Corrupt`. So are Text or Json that is not UTF-8, a Numeric whose bytes do not keep 4.6, a Decimal outside its precision, and a key column of type Json, Vector, HalfVector or BitVector.

### 4.4 Internal columns

The first three column entries of every data block are these.

| `id` | Name | Type | A value |
|---|---|---|---|
| `0xFFFFFFF0` | branch | I32 | the u32 branch id, same bits |
| `0xFFFFFFF1` | seq | I64 | the sequence number, 0 to `2^63 - 1` |
| `0xFFFFFFF2` | operation | I16 | 0 put, 1 delete |

They have `key_position`, `type_param`, `key_flags`, `nulls` and `long_values` 0. Every other column has an id below `0xFFFFFFF0`. A negative seq or another operation is `Corrupt`. A delete is null in every column outside the key.

### 4.5 Rows, lookup keys and batch keys

Rows are sorted by their **lookup key**, and no two are equal:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 4 | branch | u32, big-endian |
| 4 | K | key | the key columns in the order of `key_position`, encoded as below; at most 2,704 bytes |
| 4 + K, follows directly | 8 | inverted seq | every bit of the u64 seq inverted, big-endian, so the newest version of a key comes first |

**The key encoding.** The values stand one after the other. Each is a marker byte, `01` present or `02` null, and for a present value the bytes below. In a descending column every byte of the value is inverted, the marker included. Nulls therefore sort last ascending and first descending.

| Type | Bytes, big-endian |
|---|---|
| Bool | 0 or 1 |
| I16, I32, I64, Date, Time, Timestamp, TimestampTz | the integer with its sign bit flipped |
| Decimal | the i128 with its sign bit flipped, 16 bytes |
| F32, F64 | -0 becomes 0 and every NaN becomes `7FC00000` or `7FF8000000000000`; then all bits are inverted if the sign bit is set, else the sign bit is flipped |
| Uuid | its 16 bytes |
| Text, Bytes | each `00` written as `00 FF`, then `00 01` at the end |
| Interval | `(months*30 + days) * 86,400,000,000 + microseconds` as i128, sign bit flipped, 16 bytes |
| Numeric | the bytes of 4.6 without the display scale |

No encoded value is the start of another of the same type, so no lookup key is the start of another.

**Batch keys** let a reader choose a batch without decoding any row.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | `4*(batches + 1)` | `offsets` | u32 each, counted from the first key byte. Never falling. Entry b is the bytes from `offsets[b]` to `offsets[b+1]` |
| `4*(batches + 1)`, follows directly | `batch_key_bytes` | bytes | the entries, one after another |

`offsets[0]` is 0 and `offsets[batches]` is `batch_key_bytes`. Entry 0 is empty. Entry b, from 1 on, is the shortest separator of the last lookup key of batch b-1 and the first of batch b: the first key of batch b, up to and including the first byte where it differs from the other. It is above the one and at most the other.

### 4.6 Numeric values

The bytes of a Numeric value, all big-endian:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | class | `10` -infinity, `20` negative, `30` zero, `40` positive, `50` infinity, `60` NaN |
| 1 | 2 | weight | negative and positive only: the power of 10,000 of the first digit, plus 32,768 |
| 3, follows directly | `2*d` | digits | negative and positive only, `d` at least 1: each base-10,000 digit plus 1, most significant first; the first and last digit are not zero |
| 3 + 2d, follows directly | 2 | end mark | negative and positive only: 0 |
| follows directly | 2 | display scale | 0 to 16,383; 0 for the infinities and NaN |

In a negative number the weight, the digits and the end mark are inverted.

## 5. Column data

All encodings share this frame.

### 5.1 Layout

Let `B` be the number of batches, `rows / 1,024` rounded up, and `V` the size of the validity: `8 * (rows / 64, rounded up)` when there are nulls, else 0.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 2 | `encoding` | as in the column entry |
| 2 | 1 | `class` | storage class |
| 3 | 1 | `flags` | bit 0 has nulls: set exactly when `nulls` is above 0 |
| 4 | 4 | `value_width` | as in 4.3 |
| 8 | 4 | `rows` | rows of the block; in a nested column its own count |
| 12 | 4 | `nulls` | as in the column entry |
| 16 | V | validity | u64 words (5.2) |
| `16 + V` | 4 | `shared_len` | length of the shared part |
| `20 + V`, follows directly | `4*(B + 1)` | `batch_offsets` | u32 each, from byte 0 of the column data |
| `S = round8(20 + V + 4*(B + 1))` | `shared_len` | shared part | what all batches use; the encoding says what it holds |
| `round8(S + shared_len)` | | batches | B of them |

`batch_offsets[0]` is where batch 0 starts, `round8(S + shared_len)`. `batch_offsets[b+1]` is the exact end of batch b. Batch b+1 starts at the next multiple of 8. So batch b is the bytes from `round8(batch_offsets[b])` to `batch_offsets[b+1]`, and `batch_offsets[B]` is the column's `length`. A batch is exactly as long as its content needs. Longer or shorter is `Corrupt`, and so are offsets that fall or pass `length`.

Batch b holds rows `1,024*b` to `min(rows, 1,024*(b+1)) - 1`. Below, `n` is how many that is.

`encoding`, `class`, `value_width`, `rows` and `nulls` agree with the column entry, the type and the block, else `Corrupt`.

### 5.2 Validity

Bit i of the words (section 1) is 1 when row i has a value. The unused bits of the last word are zero and the number of zero bits among the rows is `nulls`, else `Corrupt`.

A null row keeps its place: an encoding that stores something for each row stores it for a null row too. What that holds is not read, but it keeps the rules of the encoding (a dictionary code stays in range). Writer: a null row repeats the value before it, or zero; a variable value is empty.

### 5.3 One value

Where an encoding stores whole values, a value is: class 1 one byte, 0 or 1; classes 2 to 7 and 9, `value_width` bytes; class 8 the bytes themselves, their length known from the structure around them.

## 6. Packed batches

Most encodings store their numbers this way.

### 6.1 Layout

A packed batch holds 1,024 unsigned numbers of `T` = 16, 32 or 64 bits, each packed into `w` bits, in `S = 1,024 / T` lanes of `T` numbers each (64, 32 or 16 lanes).

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | `T` | 16, 32 or 64 |
| 1 | 1 | `w` | 0 to T |
| 2 | 2 | `patch_count` | `p`, 0 to 1,024 |
| 4 | 4 | `flags` | bit 0: a reference follows |
| 8 | R | `reference` | i64. `R` is 8 when flag bit 0 is set, else 0 and the field is absent |
| `8 + R` | `128*w` | words | the packed numbers |
| `8 + R + 128*w` | | patches | a patch list (6.2) of `p` entries, `T/8` bytes each |

`T` is what the encoding says, and the reference is present exactly when the encoding says "with reference", else `Corrupt`.

**Where number i is.** It is in lane `l = i mod S`, row `r = i div S`. A lane is `w` words of T bits. Row r fills bits `r*w` to `r*w + w - 1` of its lane. Word k of lane l is the T-bit integer at byte `(k*S + l) * T/8` of the words. So:

```
k = (r*w) div T,  s = (r*w) mod T
x = word(k, l) >> s
if s + w > T:  x = x | (word(k + 1, l) << (T - s))
x = x mod 2^w
```

With `w` = 0 there are no words and every `x` is 0.

**The number** is `(reference + x) mod 2^T` with a reference, else `x`. A patch then replaces the number at its position. A patch holds the complete number, reference included, so nothing is added to it. Patches touch different positions and can be applied all at once.

The reference is a signed T-bit number held in 64 bits: its bits above `T - 1` repeat bit `T - 1`, else `Corrupt`.

### 6.2 Patch list

The same layout carries the patches of a packed batch and the exceptions of encodings 12 and 13.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | `2*p` | positions | u16 each, rising, none twice, below 1,024 |
| `round8(2*p)` | `p*v` | values | `v` bytes each, in the order of the positions |

With `p` = 0 there is no list: it has no bytes and nothing is padded in front of it. Positions that do not rise or reach 1,024, a `p` above 1,024 and a `w` above `T` are `Corrupt`.

A packed batch is therefore `8 + R + 128*w` bytes, plus `round8(2*p) + p*T/8` when `p` is above 0.

### 6.3 Short batches

A batch of fewer than 1,024 rows still packs 1,024 numbers. Slots from `n` on are not read. Writer: a short batch is first padded to 1,024 values with copies of its last value (spec 13), and then encoded.

Writer (width and reference): every width from 0 to T is tried and, for a batch with a reference, as reference the numbers at ranks 0, 8 and 32 of the 1,024 sorted as signed numbers. The smallest batch wins; among equals the smaller width, then the lower rank. A patched slot packs 0.

### 6.4 Squeezed batches

What encodings 15, 16 and 17 store where the others have a packed batch. It is for cold blocks: it takes fewer bytes, but no number can be read without the others of its batch.

A squeezed batch holds `n` unsigned numbers, one for each row of the batch, of `w` bytes each. Nothing is padded.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | `w` | bytes of a number: 0 to 8 in form 0, 1 to 16 in form 1 |
| 1 | 1 | `form` | 0: byte planes. 1: whole numbers. Another form is `NotSupported` |
| 2, follows directly | `2*k` | `sizes` | u16 each: the stored bytes of each part |
| `2 + 2*k`, follows directly | the sum of the sizes | parts | one after another |

- **Form 0** has `k = w` parts. Part `j` is byte `j` of every number, the lowest byte first: n bytes. With `w` = 0 there is no part, and every number is 0.
- **Form 1** has one part, `k` = 1: the n numbers one after another, `n*w` bytes, each little-endian.

A part whose size is its full length (n, or `n*w`) is stored as it is. A smaller one is a zstd frame (RFC 8878) that expands to exactly that length, without its first four bytes, which are always `28 B5 2F FD`. The frame is held to the rules of 7.10 before any memory is taken. A size above the full length, or a `w` outside its range, is `Corrupt`.

Writer: `w` is the fewest bytes that hold the largest number. Both forms are made, and the smaller is kept; among equals form 0. A part is compressed at level 3, without a checksum, and kept as a frame only when that is smaller than the part.

## 7. Encodings

| Id | Name | Classes | Shared part | A batch | Packs 1,024 slots |
|---|---|---|---|---|---|
| 1 | plain | 8 | none | lengths, bytes | lengths |
| 2 | constant | 1 to 9 | the value | nothing | no |
| 3 | bit-packed | 2, 3, 4 | none | packed numbers | yes |
| 4 | frame of reference | 2, 3, 4, 5 | none | packed numbers with reference | yes |
| 5 | delta | 2, 3, 4 | none | bases, packed deltas | yes |
| 6 | run-length | 2 to 7; 9 up to width 16 | none | run ends, values | no |
| 7 | boolean bitmap | 1 | none | bits | no |
| 8 | dictionary | 2 to 8; 9 up to width 16 | a column of entries | packed codes | codes |
| 9 | FSST | 8 | symbol table | lengths, codes | lengths |
| 10 | zstd | 8 | none | lengths, raw length, frame | lengths |
| 11 | zstd with dictionary | 8 | dictionary | as 10 | lengths |
| 12 | ALP | 6, 7 | none | exponents, packed integers, exceptions | integers |
| 13 | ALP-RD | 6, 7 | cut position, left parts | codes, right parts, exceptions | codes, right parts |
| 14 | raw fixed width | 2 to 7, 9 | none | values | no |
| 15 | squeezed numbers | 2 to 7; 9 up to width 16 | none | reference, squeezed numbers, exceptions | no |
| 16 | squeezed dictionary | 2 to 8; 9 up to width 16 | a column of entries | squeezed codes | no |
| 17 | squeezed text | 8 | none | squeezed lengths, frame | no |

Another id is `NotSupported`. A listed id on another class is `Corrupt`. "None" means `shared_len` is 0.

### 7.1 Encoding 1, plain

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | L | lengths | packed batch, T = 32, no reference: the bytes of each value |
| `round8(L)` | sum of the first n lengths | bytes | the n values, one after another |

### 7.2 Encoding 2, constant

The shared part is the one value (5.3) of all rows that are not null. It is empty when every row is null. Else `shared_len` is 1 for class 1, `value_width` for classes 2 to 7 and 9, and the value's length for class 8. Every batch is empty. Writer: used when all values that are not null have the same bits, or all are null.

### 7.3 Encoding 3, bit-packed

A batch is one packed batch without reference, T = 16, 32 or 64 for class 2, 3 or 4. A number is the value's bits. Writer: only for columns without negative values.

### 7.4 Encoding 4, frame of reference

For classes 2, 3 and 4 a batch is one packed batch with reference, T = 16, 32 or 64. A number is the value's bits.

For class 5 (i128):

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 16 | reference | i128 |
| 16 | | differences | packed batch, T = 64, no reference |

A value is `reference + difference`, the difference unsigned, the sum in i128. A sum outside i128 is `Corrupt`. A patch in this packed batch holds a complete difference; the 16-byte reference is still added to it. Writer: the reference is the smallest value of the batch. A column with a batch whose values span `2^64` or more cannot use this encoding.

### 7.5 Encoding 5, delta

The batch is cut into `S = 1,024 / T` lanes of T **consecutive** values: value `x` (0 to 1,023) is in delta lane `l = x div T` at row `r = x mod T`. T is 16, 32 or 64 for class 2, 3 or 4.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 128 | `bases` | S numbers of T bits; `base[l]` at byte `l*T/8` |
| 128 | | `deltas` | packed batch with reference; its number `i = r*S + l` is `delta(l, r)` |

`delta(l, r)` is the value at `l*T + r` minus the value before it in the lane; before row 0 stands `base[l]`. All sums are modulo `2^T`:

```
value[l*T + r] = base[l] + delta(l, 0) + delta(l, 1) + ... + delta(l, r)
```

By the rule of 6.1, number `r*S + l` sits in packed lane l, row r. So each delta lane is one packed lane: all lanes decode side by side, and one value needs only its own lane. Patch positions are positions `i` in the delta array.

Writer: `m` is the smallest of the deltas of rows 1 and up, as a signed number; `delta(l, 0) = m` and `base[l] = value[l*T] - m`. A short batch is padded before the split into lanes.

### 7.6 Encoding 6, run-length

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 2 | `runs` | `k`, at least 1 |
| 2, follows directly | `2*k` | `ends` | u16 each: the row, counted from the batch start, after each run. They rise, none twice, the first at least 1, the last equal to n |
| `round8(2 + 2*k)` | `k*value_width` | values | one value per run |

No run crosses a batch. Row j of the batch has the value of the first run whose end is above j. Ends that break the rules are `Corrupt`.

### 7.7 Encoding 7, boolean bitmap

A batch is `n / 64` (rounded up) u64 words. Row j of the batch is bit j of the words. The unused bits are zero; a set one is `Corrupt`.

### 7.8 Encoding 8, dictionary

The shared part is a complete column data (5.1) holding the entries. Its batch offsets count from its own first byte. It has the column's class and value width, `rows` = E entries (1 to 4,096), no nulls, and encoding 14 for classes 2 to 7 and 9, or 1 or 9 for class 8. Any other encoding, a null or more than 4,096 entries is `Corrupt`.

A batch is one packed batch, T = 16, no reference: the code of each row. A row's value is entry number `code`. The codes of all n rows, null rows included, are below E, else `Corrupt`.

Writer: the entries rise without repeats (numbers by value, floats by IEEE total order, bytes and fixed values by unsigned bytes). A null row takes the code of the row before, or 0. A column of nulls only gets one entry, zero or empty. A reader does not depend on the order.

### 7.9 Encoding 9, FSST

The shared part is a **symbol table**:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | `count` | `c`, 0 to 255 |
| 1, follows directly | c | `lengths` | the length of each symbol, 1 to 8 |
| `1 + c`, follows directly | sum of the lengths | symbols | the symbols, one after another, code 0 first |

`shared_len` is exactly this size.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | L | lengths | packed batch, T = 32, no reference: the compressed bytes of each value |
| `round8(L)` | sum of the first n lengths | codes | the n compressed values, one after another |

Each value is decoded alone. Read a byte `b`. If `b` is below `c`, write symbol `b`. If `b` is 255, write the next byte as it is. Any other `b` is `Corrupt`, and so is 255 as the last byte of a value.

### 7.10 Encodings 10 and 11, zstd

Cold blocks only (writer rule).

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | L | lengths | packed batch, T = 32, no reference: the bytes of each value |
| `round8(L)` | 4 | `raw_len` | u32: the sum of the first n lengths |
| `round8(L) + 4`, follows directly | to the batch end | frame | one zstd frame (RFC 8878) that expands to the n values, one after another |

Checked before any memory is taken, else `Corrupt`: `raw_len` equals the sum and is at most 8 MiB; the frame header states a content size equal to `raw_len`; the window is at most 8 MiB; the frame ends exactly at the end of the batch.

Encoding 10 has no shared part. In encoding 11 the shared part is the dictionary of every frame in the column, in the form zstd takes it (RFC 8878 section 5); empty means none. Writer: compression level 3, content size on, no frame checksum, no dictionary id; one dictionary per column, trained on the column's values, raw size / 64 held between 1 KiB and 16 KiB.

### 7.11 Encoding 12, ALP

Floats that were short decimals become small integers. T is 64 for f64 and 32 for f32.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | `e` | exponent, 0 to 18 (f64) or 0 to 10 (f32) |
| 1 | 1 | `f` | factor, 0 to e |
| 2 | 2 | reserved | zero |
| 4 | 2 | `exceptions` | `x`, 0 to 1,024 |
| 6 | 2 | reserved | zero |
| 8 | L | integers | packed batch with reference |
| `round8(8 + L)` | | exception list | a patch list (6.2) of x entries; a value is the float's bits, 8 or 4 bytes |

Number i of the packed batch (after its own patches), read as a signed T-bit integer `d`, gives

```
v = (float(d) * F[f]) * G[e]
```

`float(d)` and both multiplications are in the column's own precision (f32 arithmetic for f32), each rounded to nearest, ties to even, in this order and never fused. Then each exception replaces `v` at its position with its own bits. `F[i]` is the float nearest to `10^i` and `G[i]` the one nearest to `10^-i`. An `e` or `f` outside its range is `Corrupt`.

Bit patterns, written as hexadecimal numbers with the most significant digit first:

| i | F[i] for f64 | G[i] for f64 | F[i] for f32 | G[i] for f32 |
|---|---|---|---|---|
| 0 | `3ff0000000000000` | `3ff0000000000000` | `3f800000` | `3f800000` |
| 1 | `4024000000000000` | `3fb999999999999a` | `41200000` | `3dcccccd` |
| 2 | `4059000000000000` | `3f847ae147ae147b` | `42c80000` | `3c23d70a` |
| 3 | `408f400000000000` | `3f50624dd2f1a9fc` | `447a0000` | `3a83126f` |
| 4 | `40c3880000000000` | `3f1a36e2eb1c432d` | `461c4000` | `38d1b717` |
| 5 | `40f86a0000000000` | `3ee4f8b588e368f1` | `47c35000` | `3727c5ac` |
| 6 | `412e848000000000` | `3eb0c6f7a0b5ed8d` | `49742400` | `358637bd` |
| 7 | `416312d000000000` | `3e7ad7f29abcaf48` | `4b189680` | `33d6bf95` |
| 8 | `4197d78400000000` | `3e45798ee2308c3a` | `4cbebc20` | `322bcc77` |
| 9 | `41cdcd6500000000` | `3e112e0be826d695` | `4e6e6b28` | `3089705f` |
| 10 | `4202a05f20000000` | `3ddb7cdfd9d7bdbb` | `501502f9` | `2edbe6ff` |
| 11 | `42374876e8000000` | `3da5fd7fe1796495` |  |  |
| 12 | `426d1a94a2000000` | `3d719799812dea11` |  |  |
| 13 | `42a2309ce5400000` | `3d3c25c268497682` |  |  |
| 14 | `42d6bcc41e900000` | `3d06849b86a12b9b` |  |  |
| 15 | `430c6bf526340000` | `3cd203af9ee75616` |  |  |
| 16 | `4341c37937e08000` | `3c9cd2b297d889bc` |  |  |
| 17 | `4376345785d8a000` | `3c670ef54646d497` |  |  |
| 18 | `43abc16d674ec800` | `3c32725dd1d243ac` |  |  |

Writer: `v` is stored as `round(v * F[e] * G[f])` only when the formula above gives back the bits of `v`; otherwise it is an exception, and its slot holds the first integer of the batch that could be stored, or 0.

### 7.12 Encoding 13, ALP-RD

For floats that use all their bits. Each value's bits are cut at position `p` into a left and a right part: `bits = (left << p) | right`. With `W` = 64 (f64) or 32 (f32), `p` is 48 to 63 or 16 to 31.

The shared part:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | `p` | cut position |
| 1 | 1 | `count` | `c`, 1 to 8 |
| 2 | `2*c` | `left_parts` | u16 each |

A batch:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 2 | `exceptions` | `x`, 0 to 1,024 |
| 2 | 6 | reserved | zero |
| 8 | L1 | codes | packed batch, T = 16, no reference |
| `round8(8 + L1)` | L2 | right parts | packed batch, T = W, no reference |
| `round8(end of right parts)` | | exception list | a patch list (6.2) of x entries; a value is a left part, 2 bytes |

Value i is `(left << p) | right[i]`, where `left` is `left_parts[code[i]]`, or the value of the exception at position i. The codes of all n rows are below `c` (writer: an exception has code 0). A right part of `2^p` or more, a left part of `2^(W - p)` or more, or a `p` or `c` outside its range is `Corrupt`.

### 7.13 Encoding 14, raw fixed width

A batch is the n values, one after another, `n * value_width` bytes. Nothing is padded.

### 7.14 Encoding 15, squeezed numbers

Cold blocks only (writer rule), as are 16 and 17. A batch of class 9 is one squeezed batch (6.4) of form 1 whose `w` is the value width, and nothing else. For the other classes, with `W` the value width:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 1 | `form` | 0: from the reference. 1: from the value before. Another is `NotSupported` |
| 1 | 1 | `e` | exponent, as in 7.11, or 255 |
| 2 | 1 | `f` | factor, as in 7.11, or 255 |
| 3 | 1 | reserved | zero |
| 4 | 2 | `exceptions` | `x`, 0 to 1,024 |
| 6 | 2 | reserved | zero |
| 8 | R | `reference` | i64, `R` = 8; for class 5 an i128, `R` = 16 |
| `8 + R` | 8 | `first` | i64, only with `form` = 1 |
| follows directly | L | numbers | squeezed batch: `s[0]` to `s[n-1]`, of at most 8 bytes each |
| `round8(end of numbers)` | | exception list | a patch list (6.2) of `x` entries, `W` bytes a value |

The numbers give one integer `v[i]` for each row, all arithmetic modulo 2^64:

```
form 0:  v[i] = reference + s[i]
form 1:  v[0] = first,  v[i] = v[i-1] + reference + s[i];  s[0] is not read
```

- **Classes 2, 3 and 4:** the value is the low `8*W` bits of `v[i]`.
- **Class 5:** the value is `reference + s[i]` as an i128; a sum outside i128 is `Corrupt`, and so is form 1.
- **Classes 6 and 7, `e` and `f` both 255:** the low `8*W` bits of `v[i]` are the bits of the float.
- **Classes 6 and 7 otherwise:** `v[i]` is the integer `d` of 7.11, and the value is `(d * 10^f) * 10^-e` by the rules and the tables given there. An exception then replaces the value at its position. A position of n or more is `Corrupt`.

`e` and `f` other than 255 on classes 2 to 5, an `e` or `f` outside the range of 7.11, and exceptions beside 255 are `Corrupt`.

Writer: both forms are made, and the smaller is kept; among equals form 0. The reference is the smallest value, or in form 1 the smallest step. A float column takes the pairs of 7.11. A batch tries the integers when at most half of its values are exceptions, and the bits when more than one value in 16 is. A batch of class 5 that spans 2^64 or more cannot be written this way.

### 7.15 Encoding 16, squeezed dictionary

As encoding 8 (7.8), with two differences:

- A batch is one squeezed batch of the codes of the n rows, and nothing else.
- The entries may also have encoding 15, for classes 2 to 7 and 9, or 17, for class 8.

Writer: the entries take the smallest of the encodings they may have; among equals the lowest id.

### 7.16 Encoding 17, squeezed text

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | L | lengths | squeezed batch: the bytes of each value |
| L, follows directly | to the batch end | frame | one zstd frame (RFC 8878), whole, that expands to the n values, one after another |

As encoding 10 (7.10), whose packed lengths take 1,024 places in a batch of any size. There is no `raw_len`: the frame states a content size equal to the sum of the lengths, which is at most 8 MiB, else `Corrupt`. The other checks and the level are those of 7.10. Writer: it takes the place of encoding 10, which a reader still reads.

## 8. Long values

A value of class 8 in a column that is not a key column may be stored outside its data block. Writer: every such value longer than `long_value_limit` bytes (a writer setting, 8,192 by default). In the column it is stored as an empty value that is not null, and the column entry counts it in `long_values`.

### 8.1 Long value table

A column with `m = long_values` above 0 has this table at `round8(offset + length)`.

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | `4*m` | rows | u32 each: the row of each long value. They rise, are below the row count and are not null |
| `round8(4*m)` | `24*m` | references | one per row, in the same order |

A reference:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 8 | `offset` | from the end of the data block to the value's first chunk block |
| 8 | 4 | `stored_len` | the bytes of all chunk blocks of the value |
| 12 | 4 | `value_len` | 1 to 1,073,741,824 |
| 16 | 2 | `chunks` | at least 1 |
| 18 | 6 | reserved | zero |

The chunk blocks of one value stand one after another, in order. No two references share bytes. Writer: the chunk blocks follow the data block without gaps, in column order, then row order.

### 8.2 Chunk blocks

A value is cut into chunks of 1 to 1,048,576 bytes (writer: every 1,048,576 bytes). Each chunk is a block of kind 2, with its own open header, checksum and, when sealed, nonce. Its `header_len` is 32. Its body:

| Offset | Size | Name | Meaning |
|---|---|---|---|
| 0 | 4 | `value_len` | length of the whole value |
| 4 | 2 | `chunk` | number of this chunk, from 0 |
| 6 | 2 | `chunks` | how many there are |
| 8 | 4 | `raw_len` | bytes of the value that this chunk holds |
| 12 | 4 | `codec` | 0 raw, 1 zstd, 2 FSST |
| 16 | 4 | `column` | column id |
| 20 | 4 | `table` | table id |
| 24 | 8 | reserved | zero |
| 32 | to the body end | data | by the codec |

- Codec 0: the `raw_len` bytes.
- Codec 1: one zstd frame without dictionary, with a content size equal to `raw_len` and a window of at most 8 MiB.
- Codec 2: a symbol table (7.9), then directly the codes of the chunk's bytes as one value. They decode to exactly `raw_len` bytes.

Another codec is `NotSupported`. `chunk`, `chunks`, `column`, `table` and `value_len` agree with the reference and its column, and the `raw_len` of all chunks add up to `value_len`, else `Corrupt`. `value_len` is not trusted: memory is taken only as far as the chunks in hand justify.

Writer: cold blocks use codec 1 and hot blocks codec 2, and either stores a chunk raw when the codec saves less than 5%.

A reader that cannot reach the chunk blocks returns an error for a long value, never the empty value.

## 9. Min and max

They cover the values of the column that are not null. A long value counts with its real content.

| Types | Stored | Order |
|---|---|---|
| Bool, integers, Decimal, Date, Time, Timestamp, TimestampTz | the value's bytes, `value_width` of them (Bool: 1) | signed |
| F32, F64 | the value's bytes | numeric, NaN left out |
| Uuid | its 16 bytes | unsigned bytes |
| Text, Bytes | at most 16 bytes | unsigned bytes; a value that starts another comes first |
| Numeric, Json, Interval, Vector, HalfVector, BitVector | none: `stat_flags` is 0 | |

- **Floats.** A NaN sets bit 4. A minimum of zero is stored as -0 and a maximum of zero as +0. NaN sorts above every number, so a block with bit 4 may hold a value above its max.
- **Cut min.** A minimum longer than 16 bytes is cut to its first 16 bytes. That is still below every value. Bit 2 is clear.
- **Raised max.** A maximum longer than 16 bytes is cut to 16 bytes; then the last byte below `FF` among them is raised by one and what follows it is dropped. That is above every value. Bit 3 is clear. When all 16 bytes are `FF` there is no max: bit 1 clear, `max_len` 0.
- **Exact** (bits 2 and 3) means the stored bytes are a value of the column (floats: equal to one as a number).
- A column with no value, or only NaN, has neither min nor max.
- A cut or raised bound is bytes, not text: it may end inside a UTF-8 letter.

The internal columns have min and max by the same rules, compared as signed numbers. A branch id of `2^31` or more therefore sorts below 1.

**Warning.** Skipping a block because its min and max of a column outside the key rule out a match is unsafe while another block can hold an older version of the same keys. The newer version would be skipped and the older one would answer. Which skips are safe is for the engine (M06).

## 10. Sealing

A sealed block stores the body as ciphertext of the same length, then a 16-byte tag. So `stored_len` is `64 + body_len + 16`. The whole body is sealed. The **additional data** is the 64-byte open header with `stored_len` and `checksum` as zero. The checksum is over the stored bytes, so damage is found without the key. The cipher, the keys and the nonces belong to `encryption.md`; so does tying a block to its place in a file.

**What stays readable without the key:**

- magic, format version, kind, and whether the block is sealed and cold
- `header_len`. In a data block it is `64 + 64*columns + 4*(batches + 1) + batch_key_bytes`, so someone who knows the number of columns learns `4*(batches + 1) + batch_key_bytes`: roughly the row count, and the total length of the batch keys, though none of their bytes
- `stored_len`, so every block's size; the checksum of the stored bytes
- `domain` and `key_id`
- the nonce. If it is a counter, it shows the order in which blocks were sealed
- in a file: where blocks start and end, so how many long value blocks follow a data block and how large each is after compression

**What does not:** the row count, table, schema version, sequence numbers, column ids and types, encodings, null counts, min and max, batch keys, values, dictionaries and symbol tables, long value tables and chunk headers.

## 11. How a reader reads

### 11.1 Opening any block, in this order

1. Fewer than 64 bytes: `Corrupt`.
2. Wrong magic: `Corrupt`.
3. `stored_len` below 64, above 16,777,216 or above the bytes at hand: `Corrupt`. Bytes behind `stored_len` are not looked at.
4. Wrong checksum: `Corrupt`.
5. `format_version` 0: `Corrupt`. Above 1: `VersionTooNew`.
6. The rest of the open header: unknown kind or flag bit, or a non-zero reserved byte: `NotSupported`. Not sealed but with a domain, key id or nonce, or sealed with `stored_len` below 80: `Corrupt`.
7. A sealed body is opened with the key. The opener's error passes through.
8. The body, by its kind.

From step 6 on, behind a good checksum: an unknown kind, flag, encoding or codec, or a non-zero reserved byte, is `NotSupported`. Every other impossible value is `Corrupt`.

### 11.2 Checking a data block

Before any field is used, in arithmetic that cannot overflow:

- `header_len` fits the body and equals `64 + 64*columns + 4*(batches + 1) + batch_key_bytes`; `body_len` equals the real body length
- `rows`, `columns`, `batches`, `key_columns` and `deletes` keep the rules of 4.1; `min_seq` is at most `max_seq`
- the first three entries are the internal columns; ids are unique; types and parameters are valid
- key positions are 1 to `key_columns`, each once; only key columns may be descending
- each column data, and each long value table, starts on a multiple of 8, lies inside the body, and follows the one before without overlap
- `nulls` is at most `rows`; `long_values` is at most `rows - nulls`; `min_len` and `max_len` are at most 16
- batch key offsets start with two zeros, never fall and end at `batch_key_bytes`

Column data is checked when it is read, by the rules of sections 5 to 7. No size read from the block is used to take memory before it is checked against section 12.

### 11.3 Finding a row

To find a key in a branch as of sequence number `max_seq`, build the target lookup key from the branch, the key (with the descending flags of the column entries) and `max_seq` inverted. Strings of bytes compare byte by byte, and one comes before any longer one that starts with it. Take the last batch whose batch key is at or below the target; entry 0 is empty, so there is one. In that batch, search by halving for the first row whose lookup key is at or above the target. If every row is below it, take row 0 of the next batch, if there is one. The row found answers the search only if its branch and key equal the target's. It is then the newest version not above `max_seq`. Its operation may be delete. Choosing the block is the index's work.

## 12. Limits

| What | Limit |
|---|---|
| Columns in a block | 1,603: 1,600 of a table and 3 internal |
| Rows in a block | 65,536 |
| Rows in a batch | 1,024 |
| `stored_len` | 16 MiB, 16,777,216 bytes |
| Decoded bytes of one batch of one column, as held in the block | 8 MiB, 8,388,608 bytes: `n * value_width`, or for class 8 the sum of the value lengths. Checked before memory is taken |
| Key | 2,704 bytes of key encoding (`MAX_KEY_BYTES`) |
| Key columns | 255 |
| One value | 1 GiB, as a long value; a value of class 9 at most 8 MiB |
| Dictionary entries | 4,096 |
| FSST symbols | 255, of 1 to 8 bytes |
| ALP-RD left parts | 8 |
| Long value chunk | 1 MiB of the value |

A writer ends a block early, or refuses a row, so that these hold.

## 13. Worked examples

All hex comes from a script that follows this text. The offsets at the left of a dump are hexadecimal, and `*` means that the line above repeats up to the next offset shown.

### 13.1 A whole data block

Table 1000, schema version 1, with two columns: `id` (column id 1, I32, the key, ascending) and `name` (column id 2, Text). Three rows on branch 1. The block is hot and not sealed.

| Row | id | seq | operation | name | Lookup key (4.5) |
|---|---|---|---|---|---|
| 0 | 1 | 5 | put | "ant" | `00 00 00 01 01 80 00 00 01 ff ff ff ff ff ff ff fa` |
| 1 | 2 | 7 | delete | null | `00 00 00 01 01 80 00 00 02 ff ff ff ff ff ff ff f8` |
| 2 | 3 | 6 | put | "bee" | `00 00 00 01 01 80 00 00 03 ff ff ff ff ff ff ff f9` |

The example stores branch with encoding 2; seq, operation and id with encoding 14; name with encoding 1. A writer may choose other encodings. The block is 950 bytes. The offsets of the dump are offsets in the block: add 64 to a stored offset.

```
0000  89 42 4c 4b 0d 0a 1a 0a  01 00 01 00 88 01 00 00
0010  b6 03 00 00 a3 fa e4 f7  00 00 00 00 00 00 00 00
0020  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
*
0040  03 00 00 00 05 00 01 00  e8 03 00 00 01 00 00 00
0050  05 00 00 00 00 00 00 00  07 00 00 00 00 00 00 00
0060  01 00 00 00 01 00 00 00  00 00 00 00 76 03 00 00
0070  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
0080  f0 ff ff ff 03 00 02 00  00 00 00 00 88 01 00 00
0090  28 00 00 00 00 00 00 00  00 00 00 00 0f 04 04 00
00a0  01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
*
00c0  f1 ff ff ff 04 00 0e 00  00 00 00 00 b0 01 00 00
00d0  38 00 00 00 00 00 00 00  00 00 00 00 0f 08 08 00
00e0  05 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00f0  07 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
0100  f2 ff ff ff 02 00 0e 00  00 00 00 00 e8 01 00 00
0110  26 00 00 00 00 00 00 00  00 00 00 00 0f 02 02 00
0120  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
0130  01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
0140  01 00 00 00 03 01 0e 00  00 00 00 00 10 02 00 00
0150  2c 00 00 00 00 00 00 00  00 00 00 00 0f 04 04 00
0160  01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
0170  03 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
0180  02 00 00 00 0f 00 01 00  00 00 00 00 40 02 00 00
0190  36 01 00 00 01 00 00 00  00 00 00 00 0f 03 03 00
01a0  61 6e 74 00 00 00 00 00  00 00 00 00 00 00 00 00
01b0  62 65 65 00 00 00 00 00  00 00 00 00 00 00 00 00
01c0  00 00 00 00 00 00 00 00  02 00 03 00 04 00 00 00
01d0  03 00 00 00 00 00 00 00  04 00 00 00 28 00 00 00
01e0  28 00 00 00 00 00 00 00  01 00 00 00 00 00 00 00
01f0  0e 00 04 00 08 00 00 00  03 00 00 00 00 00 00 00
0200  00 00 00 00 20 00 00 00  38 00 00 00 00 00 00 00
0210  05 00 00 00 00 00 00 00  07 00 00 00 00 00 00 00
0220  06 00 00 00 00 00 00 00  0e 00 02 00 02 00 00 00
0230  03 00 00 00 00 00 00 00  00 00 00 00 20 00 00 00
0240  26 00 00 00 00 00 00 00  00 00 01 00 00 00 00 00
0250  0e 00 03 00 04 00 00 00  03 00 00 00 00 00 00 00
0260  00 00 00 00 20 00 00 00  2c 00 00 00 00 00 00 00
0270  01 00 00 00 02 00 00 00  03 00 00 00 00 00 00 00
0280  01 00 08 01 00 00 00 00  03 00 00 00 01 00 00 00
0290  05 00 00 00 00 00 00 00  00 00 00 00 28 00 00 00
02a0  36 01 00 00 00 00 00 00  20 02 00 00 00 00 00 00
02b0  ff ff ff ff fc ff ff ff  ff ff ff ff ff ff ff ff
02c0  ff ff ff ff ff ff ff ff  ff ff ff ff ff ff ff ff
*
03b0  61 6e 74 62 65 65
```

| Block offset | Bytes | What |
|---|---|---|
| `0x0000` | 64 | open header |
| `0x0040` | 64 | body header |
| `0x0080` | 64 | column entry of branch |
| `0x00c0` | 64 | column entry of seq |
| `0x0100` | 64 | column entry of operation |
| `0x0140` | 64 | column entry of id |
| `0x0180` | 64 | column entry of name |
| `0x01c0` | 8 | batch keys: two offsets, both 0, and no bytes |
| `0x01c8` | 40 | column data of branch |
| `0x01f0` | 56 | column data of seq |
| `0x0228` | 38 | column data of operation |
| `0x0250` | 44 | column data of id |
| `0x0280` | 310 | column data of name |

The bytes between these are gaps.

**The open header**

| Offset | Bytes | Name | Value |
|---|---|---|---|
| 0 | `89 42 4c 4b 0d 0a 1a 0a` | magic | |
| 8 | `01 00` | format_version | 1 |
| 10 | `01` | kind | 1, data |
| 11 | `00` | flags | 0: not sealed, hot |
| 12 | `88 01 00 00` | header_len | 392 = 64 + 64*5 + 4*2 + 0 |
| 16 | `b6 03 00 00` | stored_len | 950 |
| 20 | `a3 fa e4 f7` | checksum | `0xf7e4faa3` |
| 24 | `00 00 00 00` | domain | 0 |
| 28 | `00 00 00 00` | key_id | 0 |
| 32 | zero | nonce, reserved | |

The checksum is the CRC32C of all 950 bytes with bytes 20 to 23 as zero.

**The body header:** `rows` 3, `columns` 5, `batches` 1, `table` 1000, `schema_version` 1, `min_seq` 5, `max_seq` 7, `key_columns` 1, `flags` 0, `deletes` 1, `batch_key_bytes` 0, `body_len` 886.

**The column entries**

| id | type | key_position | encoding | offset | length | nulls | stat_flags | min | max |
|---|---|---|---|---|---|---|---|---|---|
| `0xFFFFFFF0` | 3 | 0 | 2 | 392 | 40 | 0 | `0f` | `01 00 00 00` | `01 00 00 00` |
| `0xFFFFFFF1` | 4 | 0 | 14 | 432 | 56 | 0 | `0f` | `05 00 00 00 00 00 00 00` | `07 00 00 00 00 00 00 00` |
| `0xFFFFFFF2` | 2 | 0 | 14 | 488 | 38 | 0 | `0f` | `00 00` | `01 00` |
| `1` | 3 | 1 | 14 | 528 | 44 | 0 | `0f` | `01 00 00 00` | `03 00 00 00` |
| `2` | 15 | 0 | 1 | 576 | 310 | 1 | `0f` | `61 6e 74` | `62 65 65` |

**The column data of `name`** (offsets from its first byte, block offset `0x0280`): prelude of 16 bytes (encoding 1, class 8, has nulls, width 0, 3 rows, 1 null); validity word 5, so rows 0 and 2 have a value; `shared_len` 0; batch offsets 40 and 310; a packed batch of the lengths 3, 0, 3 (and 3 in every padded slot) at 40, with `w` = 2, 264 bytes; the text `antbee` at 304.

### 13.2 Frame of reference: 1,024 i32 values, width 3, no patch

The input is value `i = 70000 + ((3*i + i div 9) mod 8)` for i from 0 to 1,023, none null. Each line starts with the position of its first value.

```
   0: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
  16: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
  32: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
  48: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
  64: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
  80: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
  96: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 112: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 128: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
 144: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
 160: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
 176: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
 192: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
 208: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
 224: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
 240: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 256: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 272: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
 288: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
 304: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
 320: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
 336: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
 352: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
 368: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
 384: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 400: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 416: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
 432: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
 448: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
 464: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
 480: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
 496: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
 512: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
 528: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 544: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 560: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
 576: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
 592: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
 608: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
 624: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
 640: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
 656: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
 672: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 688: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 704: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
 720: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
 736: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
 752: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
 768: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
 784: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
 800: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
 816: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 832: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 848: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
 864: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
 880: 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000
 896: 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002
 912: 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004
 928: 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007 70002 70005
 944: 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001 70004 70007
 960: 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003 70006 70001
 976: 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004 70000 70003
 992: 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006 70001 70004
1008: 70000 70003 70006 70001 70004 70007 70002 70005 70000 70004 70007 70002 70005 70000 70003 70006
```

The column data with encoding 4, 432 bytes. Offsets are from its first byte.

```
0000  04 00 03 00 04 00 00 00  00 04 00 00 00 00 00 00
0010  00 00 00 00 20 00 00 00  b0 01 00 00 00 00 00 00
0020  20 03 00 00 01 00 00 00  70 11 01 00 00 00 00 00
0030  d8 e5 14 c4 b3 1a 82 9f  4e 41 ec 72 21 f8 59 0d
0040  c4 2e a7 20 9f d5 10 fc  72 0a 62 97 0d c1 cf 6a
0050  20 76 39 05 fc ac 86 e0  97 53 10 bb 6a 08 7e 56
0060  05 b1 cb 29 e0 67 35 04  bb 9c 82 d8 56 43 f0 b3
0070  29 88 5d 4e 04 3f ab 21  d8 e5 14 c4 b3 1a 82 9f
0080  4e 41 ec 72 21 f8 59 0d  c4 2e a7 20 9f d5 10 fc
0090  72 0a 62 97 0d c1 cf 6a  20 76 39 05 fc ac 86 e0
00a0  97 53 10 bb 6a 08 7e 56  05 b1 cb 29 e0 67 35 04
00b0  2e a7 20 76 d5 10 fc ac  0a 62 97 53 c1 cf 6a 08
00c0  76 39 05 b1 ac 86 e0 67  53 10 bb 9c 08 7e 56 43
00d0  b1 cb 29 88 67 35 04 3f  9c 82 d8 e5 43 f0 b3 1a
00e0  88 5d 4e 41 3f ab 21 f8  e5 14 c4 2e 1a 82 9f d5
00f0  41 ec 72 0a f8 59 0d c1  2e a7 20 76 d5 10 fc ac
0100  0a 62 97 53 c1 cf 6a 08  76 39 05 b1 ac 86 e0 67
0110  53 10 bb 9c 08 7e 56 43  b1 cb 29 88 67 35 04 3f
0120  9c 82 d8 e5 43 f0 b3 1a  88 5d 4e 41 3f ab 21 f8
0130  39 05 b1 cb 86 e0 67 35  10 bb 9c 82 7e 56 43 f0
0140  cb 29 88 5d 35 04 3f ab  82 d8 e5 14 f0 b3 1a 82
0150  5d 4e 41 ec ab 21 f8 59  14 c4 2e a7 82 9f d5 10
0160  ec 72 0a 62 59 0d c1 cf  a7 20 76 39 10 fc ac 86
0170  62 97 53 10 cf 6a 08 7e  39 05 b1 cb 86 e0 67 35
0180  10 bb 9c 82 7e 56 43 f0  cb 29 88 5d 35 04 3f ab
0190  82 d8 e5 14 f0 b3 1a 82  5d 4e 41 ec ab 21 f8 59
01a0  14 c4 2e a7 82 9f d5 10  ec 72 0a 62 59 0d c1 cf
```

Read: prelude (encoding 4, class 3, width 4, 1,024 rows); `shared_len` 0; batch offsets 32 and 432. The batch at 32: `T` 32, `w` 3, no patch, flags 1, reference 70000, then 384 bytes of words from offset 48.

The 384 bytes of words on one line, to copy:

```
d8e514c4b31a829f4e41ec7221f8590dc42ea7209fd510fc720a62970dc1cf6a20763905fcac86e0975310bb6a087e5605b1cb29e0673504bb9c82d85643f0b329885d4e043fab21d8e514c4b31a829f4e41ec7221f8590dc42ea7209fd510fc720a62970dc1cf6a20763905fcac86e0975310bb6a087e5605b1cb29e06735042ea72076d510fcac0a629753c1cf6a08763905b1ac86e0675310bb9c087e5643b1cb29886735043f9c82d8e543f0b31a885d4e413fab21f8e514c42e1a829fd541ec720af8590dc12ea72076d510fcac0a629753c1cf6a08763905b1ac86e0675310bb9c087e5643b1cb29886735043f9c82d8e543f0b31a885d4e413fab21f83905b1cb86e0673510bb9c827e5643f0cb29885d35043fab82d8e514f0b31a825d4e41ecab21f85914c42ea7829fd510ec720a62590dc1cfa720763910fcac8662975310cf6a087e3905b1cb86e0673510bb9c827e5643f0cb29885d35043fab82d8e514f0b31a825d4e41ecab21f85914c42ea7829fd510ec720a62590dc1cf
```

**One value by the rule of 6.1.** Value 100 is in lane 4, row 3. Its bits start at bit 9 of the lane, so in word 0 of the lane at shift 9. That word is at byte 16 of the words: `c4 2e a7 20`, the number `0x20a72ec4`. Shifted right by 9 and cut to 3 bits it is 7, and 70000 + 7 = 70007, which is value 100 of the input.

### 13.3 A dictionary

A Text column of six values, none null: "red", "green", "red", "blue", "green", "red". The column data with encoding 8 is 624 bytes.

```
0000  08 00 08 00 00 00 00 00  06 00 00 00 00 00 00 00
0010  44 01 00 00 68 01 00 00  70 02 00 00 00 00 00 00
0020  01 00 08 00 00 00 00 00  03 00 00 00 00 00 00 00
0030  00 00 00 00 20 00 00 00  44 01 00 00 00 00 00 00
0040  20 02 02 00 00 00 00 00  fc ff ff ff fc ff ff ff
0050  ff ff ff ff ff ff ff ff  ff ff ff ff ff ff ff ff
*
0140  ff ff ff ff ff ff ff ff  00 00 01 00 00 00 00 00
0150  04 00 00 00 05 00 00 00  62 6c 75 65 67 72 65 65
0160  6e 72 65 64 00 00 00 00  10 02 00 00 00 00 00 00
0170  aa aa a9 aa aa aa a8 aa  a9 aa aa aa aa aa aa aa
0180  aa aa aa aa aa aa aa aa  aa aa aa aa aa aa aa aa
*
0260  aa aa aa aa aa aa aa aa  aa aa aa aa aa aa aa aa
```

Read: prelude (encoding 8, class 8, 6 rows); `shared_len` 324; batch offsets 360 and 624.

- The shared part at 32 is a column data of its own: encoding 1, class 8, 3 rows. Its batch at 32 (from its own start) has `T` 32, `w` 2 and 2 patches: positions 0 and 1 with values 4 and 5, the lengths that do not fit in 2 bits. Then the bytes `bluegreenred`. So the entries are 0 = "blue", 1 = "green", 2 = "red".
- The batch of codes at 360 has `T` 16, `w` 2, no reference. The six codes are 2, 1, 2, 0, 1, 2. Every padded slot repeats the last code.

A writer may store these entries with encoding 9 when that is smaller.

### 13.4 One patch

The input is 1,024 i32 values: value `i = 100 + ((i div 32) mod 8)`, except value 700, which is 1,000,000. The batch of encoding 4 is 412 bytes. Offsets are from its first byte.

```
0000  20 03 01 00 01 00 00 00  64 00 00 00 00 00 00 00
0010  88 c6 fa 88 88 c6 fa 88  88 c6 fa 88 88 c6 fa 88
*
0090  c6 fa 88 c6 c6 fa 88 c6  c6 fa 88 c6 c6 fa 88 c6
*
0100  c6 fa 88 46 c6 fa 88 c6  c6 fa 88 c6 c6 fa 88 c6
0110  fa 88 c6 fa fa 88 c6 fa  fa 88 c6 fa fa 88 c6 fa
*
0180  f8 88 c6 fa fa 88 c6 fa  fa 88 c6 fa fa 88 c6 fa
0190  bc 02 00 00 00 00 00 00  40 42 0f 00
```

Read: `T` 32, `w` 3, `patch_count` 1, flags 1, reference 100, 384 bytes of words. The patch list starts at 400: position 700, zeros up to the next multiple of 8, then the value 1,000,000. The value is complete: the reference is not added.

Slot 700 packs 0. It is in lane 28, row 21, so its three bits are bits 63 to 65 of the lane: one in word 1 and two in word 2. Those words are at bytes 256 and 384 of the batch.

### 13.5 A min and a max that are cut

A Text column whose lowest value is "a quiet morning by the harbour" (30 bytes) and whose highest is "zebra crossing at night" (23 bytes). Bytes 28 to 63 of its column entry:

```
001c  03 10 10 00 61 20 71 75  69 65 74 20 6d 6f 72 6e
002c  69 6e 67 20 7a 65 62 72  61 20 63 72 6f 73 73 69
003c  6e 67 20 62
```

`stat_flags` is `03`: there is a min and a max, and neither is exact. Both lengths are 16. `key_flags` is 0. The min is "a quiet morning ", the first 16 bytes. The max is "zebra crossing b": the first 16 bytes are "zebra crossing a", and the last of them is raised from `61` to `62`.

With the byte `61` followed by sixteen bytes `FF`, the only byte below `FF` among the first 16 is the first, so the max is the single byte `62`.

### 13.6 A squeezed batch

The three numbers 257, 258 and 259, two bytes each. No part is made smaller by zstd, so all are stored as they are. In planes, form 0, the batch is 12 bytes, and whole, form 1, it is 10, which the writer keeps:

```
form 0:  02 00 03 00 03 00 01 02 03 01 01 01
form 1:  02 01 06 00 01 01 02 01 03 01
```

Read form 0: `w` 2, two sizes of 3, then the low bytes `01 02 03` and the high bytes `01 01 01`. Read form 1: `w` 2, one size of 6, then the numbers one after another.

## 14. What one point read touches

A made-up hot block: a table of 10 columns and the 3 internal ones, 1,300 rows in two batches, no nulls, not sealed, no patches. The packed widths are assumed. The batch keys take 14 bytes. **These numbers are sums over the layouts above. Nothing was measured.**

The row read is in batch 0. "One batch" is what a reader decodes when it decodes that batch of the column. "One value" is the most it needs to decode one value alone; the four columns that the search reads count a whole batch there. Both count 28 bytes of prelude, shared length and two batch offsets, and the shared part.

| Column | Encoding | Column data | One batch | One value |
|---|---|---|---|---|
| branch | 2, one branch | 40 | 32 | 32 |
| seq | 5, i64, w = 12 | 3,392 | 1,708 | 1,708 |
| operation | 2, puts only | 40 | 30 | 30 |
| `order_id`, the key, i64 | 5, w = 2 | 832 | 428 | 428 |
| `customer`, i64 | 4, w = 17 | 4,416 | 2,220 | 60 |
| `created`, Date | 4, w = 10 | 2,624 | 1,324 | 52 |
| `status`, Text | 8, 5 entries, w = 3 | 1,288 | 888 | 508 |
| `total`, Decimal | 4, i128, w = 24 | 6,224 | 3,124 | 68 |
| `quantity`, i32 | 3, w = 7 | 1,840 | 932 | 44 |
| `weight`, F64 | 12, w = 20, 10 and 3 exceptions | 5,336 | 2,716 | 96 |
| `priority`, i16 | 6, 40 and 11 runs | 246 | 196 | 112 |
| `device`, Uuid | 14 | 20,832 | 16,412 | 44 |
| `comment`, Text | 9, 14 code bytes a value, w = 5 | 20,296 | 15,778 | 1,456 |
| open header, body header, 13 column entries, batch keys | | 986 | 986 | 986 |
| **Total, gaps not counted** | | **68,400**, the block, gaps included | **46,774** | **5,624** |

So one point read:

- **reads the whole block**, 68,400 bytes, in one request;
- **runs the checksum over all of it**, and when sealed decrypts the whole body. Both cover the block as one piece (spec 6.5 and contracts B25, item 8). This is the one step that touches every byte, and it decodes nothing;
- **decodes** the headers, one batch of the key and internal columns, one batch or one value of each wanted column, and the shared parts of those columns. Another column, and the other batch, are not decoded.

The search for the row probes at most 11 rows of one batch, in branch, seq and the key columns (11.3). Operation is read once.

With rows this wide a block has little more than one batch, so decoding one batch saves little: what keeps a point read small is decoding one value. Narrower rows give more batches to a block. Cold blocks are the known exception: in encodings 10, 11 and 15 to 17 one batch is expanded as a whole.

## 15. What would force version 2

A change forces a new `format_version` when a version 1 reader could read the new bytes as something else, or would call them damaged:

- moving, resizing or giving a new meaning to a field of any structure here
- another bit layout for packed batches or patch lists, another lane order for delta, or a batch of other than 1,024 rows
- another key encoding or row order, since batch keys and searches depend on both
- a new column type tag or storage class, or a new internal column
- giving a listed encoding id a new class or a new content
- raising a limit of section 12
- another tag length, other additional data, or another rule for min and max that an old reader would trust

These do **not** force it, because a version 1 reader refuses them with `NotSupported`: a new encoding id, a new block kind, a new long value codec, a new flag bit, and a new field in reserved bytes. Nor does anything a writer may already choose: encodings, references, widths, patches, block size, long value limit, and what padded and null slots hold.

## 16. Rejected designs

1. **One dictionary (or symbol table) for a whole segment.** It would be smaller when the same values fill many blocks. But a block would no longer decode from its own bytes and key, a point read would need a second disk round or a dictionary held in memory, and compaction, per-tenant deletion and salvage would all have to carry it along.
2. **General compression over a whole block or column**, as page-based file formats do. Cold text would be somewhat smaller. But one value could not be read without expanding everything, and hot blocks could not be decoded in parallel. zstd is kept for single batches of cold blocks.
3. **Exceptions grouped by lane, with a start and a count per lane** (the layout of G-ALP), or threaded through the data as a linked list. Grouping by lane lets a GPU thread patch while it decodes one value at a time, at a fixed cost in every batch. A linked list must be walked in order. We keep one sorted position list with separate values: any number of patches can be written in one parallel step. A per-lane layout could come later as a new encoding id.

## 17. Open questions

None. The owner answered all nine at signing (18).

## 18. Decided by the owner

On 24 December 2026, at signing. The reasons are in `docs/decisions/M03-S2.md`.

| Question | Answer |
|---|---|
| What is the largest single value? | 1 GiB, as PostgreSQL |
| Is a trained zstd dictionary stored inside each block that uses it? | Yes, so a read never needs a second disk round for it |
| Is a short last batch padded to 1,024? | Yes (spec 13). M04-S5 measures the waste |
| Up to which size does a value stay in the block? | 8 KB (spec 13). A writer setting, not a format rule. M04-S5 measures it |
| Is 64 KB the right block size? | 64 KB (spec 13). A writer setting. M04-S5 measures it |
| May `header_len` stay readable in a sealed block (section 10)? | Yes, the open header stays as it is |
| `key_position` is one byte, so a block holds at most 255 key columns, but `TableSchema::validate` has no such limit | A writer refuses more than 255 |
| A BitVector column of more than 67,108,864 bits has values over 8 MiB | It cannot be stored |
| An unknown type tag is `Corrupt`, so a new column type needs version 2. Should it be `NotSupported`? | No, it stays `Corrupt` |

## Sources

Ideas only; no code was taken from any implementation.

- A. Afroozeh and P. Boncz, "The FastLanes Compression Layout: Decoding >100 Billion Integers per Second with Scalar Code", PVLDB 16(9), 2023: 1,024 values, bits interleaved round-robin over lanes, delta lanes that decode side by side. The delta order here is simpler than the paper's Unified Transposed Layout.
- A. Afroozeh and P. Boncz, "The FastLanes File Format", PVLDB 18(11), 2025: exceptions in separate position and value arrays so that they can be patched in parallel.
- P. Boncz, T. Neumann and V. Leis, "FSST: Fast Random Access String Compression", PVLDB 13(11), 2020: the symbol table, symbols of 1 to 8 bytes, escape code 255, each value decodable alone.
- A. Afroozeh, L. Kuffó and P. Boncz, "ALP: Adaptive Lossless floating-Point Compression", SIGMOD 2024: encodings 12 and 13.
- S. Hepkema, A. Afroozeh, C. Felius, P. Boncz and S. Manegold, "G-ALP: Rethinking Light-weight Encodings for GPUs", DaMoN 2025: the per-lane exception layout (section 16).
- RFC 8878 (zstd frames and dictionaries); RFC 3720 (CRC32C).
