//! A dataset in our own block format, held in memory, made with the public API of `format` alone.
//! What [`OurTable::sizes`] counts is what gate 1 takes as our size.

use base::Value;
use base::{Batch, ColumnData, ColumnType, ColumnVector, Error, MAIN, Result, Seq, TableSchema};
use datagen::fingerprint::Fingerprint;
use datagen::{Dataset, Scale, WriteClock, raw_bytes};
use format::block::{BRANCH_COLUMN, OPERATION_COLUMN, SEQ_COLUMN};
use format::longvalue::{append_long, decode_long};
use format::{BlockReader, BlockSpec, BlockWriter, EncodedBlock};
use format::{LongRef, LongValues, RowBatch, RowMeta, RowOp};
use std::sync::Arc;

/// Rows with one sequence number, when no column says when a row was written.
const ROWS_PER_SEQ: u64 = 10;
/// A lookup at this sees every version.
const ANY_SEQ: Seq = Seq(u64::MAX >> 1);

/// One column of a row, as its block holds it.
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Value(Value),
    /// A long value: the row holds where it lies, and [`OurTable::read_long`] gets it.
    Long(LongRef),
}

/// The bytes a table holds. `block_bytes`, `long_bytes` and `dictionary_bytes` add up to all of
/// it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    /// The data blocks.
    pub block_bytes: u64,
    /// The long value blocks behind them.
    pub long_bytes: u64,
    /// Dictionaries kept outside the blocks. Format 1 has none: every dictionary and symbol
    /// table lies inside its block and is counted there.
    pub dictionary_bytes: u64,
    /// Of `block_bytes`, the columns for branch, sequence number and operation.
    pub internal_bytes: u64,
    pub blocks: u64,
    /// Each key has one row.
    pub keys: u64,
}

/// A data block and its long value blocks.
struct Block {
    /// The data block, then the long value blocks.
    bytes: Vec<u8>,
    data_bytes: usize,
    /// The number of its first row among all rows of the table.
    first_row: u64,
    rows: u32,
    internal_bytes: u64,
}

impl Block {
    /// The chunk blocks of a long value.
    fn chunks(&self, at: &LongRef) -> Result<&[u8]> {
        let stored = usize::try_from(at.offset)
            .ok()
            .and_then(|offset| self.data_bytes.checked_add(offset))
            .and_then(|start| self.bytes.get(start..)?.get(..at.stored_len as usize));
        stored.ok_or_else(|| Error::Corrupt {
            what: "a long value past the end of its blocks",
            file: String::new(),
            offset: at.offset,
        })
    }
}

impl LongValues for Block {
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        decode_long(self.chunks(at)?, None, at, out)
    }

    fn append(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        append_long(self.chunks(at)?, None, at, out)
    }
}

/// The write clock of a dataset, resolved against its schema.
#[derive(Clone, Copy)]
struct Clock {
    /// Where the column stands in the schema.
    column: usize,
    start: i64,
    tick: i64,
}

impl Clock {
    fn of(schema: &TableSchema, clock: WriteClock) -> Result<Clock> {
        let column = schema.columns.iter().position(|c| {
            c.id == clock.column && matches!(c.ty, ColumnType::Timestamp | ColumnType::TimestampTz)
        });
        match column {
            Some(column) if clock.tick_micros >= 1 => Ok(Clock {
                column,
                start: clock.start_micros,
                tick: clock.tick_micros,
            }),
            _ => Err(Error::InvalidArgument(format!(
                "a write clock needs a timestamp column and a tick of 1 or more, not column {} \
                 and {}",
                clock.column.0, clock.tick_micros
            ))),
        }
    }
}

/// The sequence number of row `at` of a batch, which is row `row` of the table: 1 and the ticks
/// from the start of the clock to the row's time, or without a clock 1 and a tenth of the row's
/// number. A null time, and one before the start, counts as the start.
fn seq_of(clock: Option<Clock>, batch: &Batch, at: usize, row: u64) -> Seq {
    let Some(clock) = clock else {
        return Seq(1 + row / ROWS_PER_SEQ);
    };
    let time = batch.columns.get(clock.column).and_then(|column| {
        let (ColumnData::Timestamp(times) | ColumnData::TimestampTz(times)) = &column.data else {
            return None;
        };
        times.get(at).copied().filter(|_| !column.is_null(at))
    });
    let since = time.map_or(0, |time| time.saturating_sub(clock.start).max(0));
    Seq(1 + (since / clock.tick) as u64)
}

/// The vectors a decode writes into, kept from one call to the next.
struct Decoded {
    batch: Batch,
    meta: Vec<RowMeta>,
    scratch: Vec<u8>,
}

/// A whole dataset in blocks. Like the rest of `bench` it holds no budget reservation: the budget
/// of contracts B2 is the database's (M02-S2).
pub struct OurTable {
    dataset: String,
    schema: Arc<TableSchema>,
    spec: BlockSpec,
    clock: Option<Clock>,
    blocks: Vec<Block>,
    rows: u64,
    raw_bytes: u64,
    /// Of the rows that went in.
    input: Fingerprint,
    verified: bool,
    decoded: Decoded,
}

impl OurTable {
    /// Writes every row of the dataset into blocks: branch `MAIN`, a put, and the sequence number
    /// of the row's write time, because one number for all rows would make the internal columns
    /// cost nothing.
    pub fn build(
        dataset: &dyn Dataset,
        seed: u64,
        scale: Scale,
        spec: BlockSpec,
    ) -> Result<OurTable> {
        // The rows first: a generator that is not written yet says so here.
        let rows = dataset.rows(seed, scale)?;
        let schema = dataset.schema();
        let clock = match dataset.clock(scale) {
            Some(clock) => Some(Clock::of(&schema, clock)?),
            None => None,
        };
        let columns = schema.columns.iter();
        let batch = Batch {
            rows: 0,
            columns: columns.map(|c| ColumnVector::new(c.ty)).collect(),
            selection: None,
        };
        let mut table = OurTable {
            dataset: dataset.name().to_owned(),
            schema: Arc::clone(&schema),
            spec,
            clock,
            blocks: Vec::new(),
            rows: 0,
            raw_bytes: 0,
            input: Fingerprint::new(),
            verified: false,
            decoded: Decoded {
                batch,
                meta: Vec::new(),
                scratch: Vec::new(),
            },
        };
        let mut writer = BlockWriter::new(schema, spec);
        for batch in rows {
            let batch = batch?;
            table.input.add_batch(&batch)?;
            table.raw_bytes += raw_bytes(&batch);
            let first = table.rows;
            let meta = (0..batch.rows).map(|at| RowMeta {
                branch: MAIN,
                seq: seq_of(clock, &batch, at, first + at as u64),
                op: RowOp::Put,
            });
            let meta = meta.collect();
            table.rows += batch.rows as u64;
            writer.push(&RowBatch { meta, batch })?;
            while writer.is_full() {
                table.add(writer.finish(None)?);
            }
        }
        while writer.pending_rows() > 0 {
            table.add(writer.finish(None)?);
        }
        Ok(table)
    }

    fn add(&mut self, block: EncodedBlock) {
        let internal = [BRANCH_COLUMN, SEQ_COLUMN, OPERATION_COLUMN];
        let columns = block.stats.columns.iter();
        let internal_bytes = columns
            .filter(|column| internal.contains(&column.id))
            .map(|column| column.stored_bytes)
            .sum();
        let first_row = self
            .blocks
            .last()
            .map_or(0, |b| b.first_row + u64::from(b.rows));
        let mut bytes = block.bytes;
        bytes.shrink_to_fit();
        self.blocks.push(Block {
            bytes,
            data_bytes: block.stats.block_len as usize,
            first_row,
            rows: block.stats.rows,
            internal_bytes,
        });
    }

    /// What the table holds. A table that has not passed [`OurTable::verify`] has no size.
    pub fn sizes(&self) -> Result<Sizes> {
        if !self.verified {
            return Err(Error::InvalidArgument(format!(
                "our table of {} has not passed verify, so it has no size",
                self.dataset
            )));
        }
        let mut sizes = Sizes {
            blocks: self.blocks.len() as u64,
            keys: self.rows,
            ..Sizes::default()
        };
        for block in &self.blocks {
            sizes.block_bytes += block.data_bytes as u64;
            sizes.long_bytes += (block.bytes.len() - block.data_bytes) as u64;
            sizes.internal_bytes += block.internal_bytes;
        }
        Ok(sizes)
    }

    /// The raw bytes of the rows that went in, as [`datagen::raw_bytes`] counts them.
    pub fn raw_bytes(&self) -> u64 {
        self.raw_bytes
    }

    pub fn rows(&self) -> u64 {
        self.rows
    }

    pub fn schema(&self) -> &Arc<TableSchema> {
        &self.schema
    }

    pub fn spec(&self) -> BlockSpec {
        self.spec
    }

    /// How many data blocks there are.
    pub fn blocks(&self) -> usize {
        self.blocks.len()
    }

    fn block(&self, block: usize) -> Result<&Block> {
        self.blocks.get(block).ok_or_else(|| {
            Error::InvalidArgument(format!("block {block} of {} blocks", self.blocks.len()))
        })
    }

    /// The bytes of a data block, and of the long value blocks behind it.
    pub fn block_bytes(&self, block: usize) -> Result<(&[u8], &[u8])> {
        let block = self.block(block)?;
        Ok(block.bytes.split_at(block.data_bytes))
    }

    /// The block that holds row `row` of the table, and the row's number in it.
    pub fn block_of(&self, row: u64) -> Option<(usize, u32)> {
        let block = self.blocks.partition_point(|b| b.first_row <= row);
        let block = block.checked_sub(1)?;
        let found = self.blocks.get(block)?;
        let at = u32::try_from(row - found.first_row).ok()?;
        (at < found.rows).then_some((block, at))
    }

    /// Opens a block, which checks its checksum. `scratch` is for sealed blocks, and ours are
    /// not sealed.
    pub fn open<'a>(&'a self, block: usize, scratch: &'a mut Vec<u8>) -> Result<BlockReader<'a>> {
        let found = self.block(block)?;
        Ok(BlockReader::open(&found.bytes, None, scratch)?.with_long_values(found))
    }

    /// The key of a row of an open block, in the order of the schema's key.
    pub fn key_of(&self, reader: &BlockReader<'_>, row: u32) -> Result<Vec<Value>> {
        let columns = self.schema.key.iter();
        columns.map(|&id| reader.read_value(id, row)).collect()
    }

    /// Finds a key in an open block and reads every column of its row, in the order of the
    /// schema. A long value stays where it is: the row gives its pointer.
    pub fn read_row(&self, reader: &BlockReader<'_>, key: &[Value]) -> Result<Option<Vec<Field>>> {
        let Some(row) = reader.find(MAIN, key, ANY_SEQ)? else {
            return Ok(None);
        };
        let mut fields = Vec::with_capacity(self.schema.columns.len());
        for column in &self.schema.columns {
            fields.push(match reader.long_ref(column.id, row)? {
                Some(at) => Field::Long(at),
                None => Field::Value(reader.read_value(column.id, row)?),
            });
        }
        Ok(Some(fields))
    }

    /// One point read: [`OurTable::open`] and [`OurTable::read_row`].
    pub fn read_in_block(&self, block: usize, key: &[Value]) -> Result<Option<Vec<Field>>> {
        let mut scratch = Vec::new();
        let reader = self.open(block, &mut scratch)?;
        self.read_row(&reader, key)
    }

    /// The long value that a row of block `block` points to.
    pub fn read_long(&self, block: usize, at: &LongRef) -> Result<Value> {
        let mut bytes = Vec::new();
        self.block(block)?.read(at, &mut bytes)?;
        let corrupt = || Error::Corrupt {
            what: "a long value that does not fit its column",
            file: String::new(),
            offset: at.offset,
        };
        let column = self.schema.columns.iter().find(|c| c.id == at.column);
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).map_err(|_| corrupt());
        Ok(match column.ok_or_else(corrupt)?.ty {
            ColumnType::Text => Value::Text(text(bytes)?.into()),
            ColumnType::Json => Value::Json(text(bytes)?.into()),
            ColumnType::Bytes => Value::Bytes(bytes.into()),
            ColumnType::Numeric => Value::Numeric(bytes.into()),
            _ => return Err(corrupt()),
        })
    }

    /// Opens every block, checking its checksum, and reads the internal columns and every column
    /// of every batch into the same vectors each time. Returns the raw bytes of what it read.
    pub fn decode_all(&mut self) -> Result<u64> {
        let mut bytes = 0;
        self.for_each_batch(|batch, _| {
            bytes += raw_bytes(batch);
            Ok(())
        })?;
        Ok(bytes)
    }

    fn for_each_batch(
        &mut self,
        mut each: impl FnMut(&Batch, &[RowMeta]) -> Result<()>,
    ) -> Result<()> {
        let Decoded {
            batch,
            meta,
            scratch,
        } = &mut self.decoded;
        for block in &self.blocks {
            let reader = BlockReader::open(&block.bytes, None, scratch)?.with_long_values(block);
            for number in 0..reader.header().batches() {
                reader.read_meta(number, meta)?;
                for (def, column) in self.schema.columns.iter().zip(&mut batch.columns) {
                    reader.read_batch(def.id, number, column)?;
                }
                batch.rows = meta.len();
                each(batch, meta)?;
            }
        }
        Ok(())
    }

    /// Decodes everything and compares it with what went in: the rows by their fingerprint, and
    /// every internal column with what [`OurTable::build`] gives such a row.
    pub fn verify(&mut self) -> Result<()> {
        self.verified = false;
        let (clock, file) = (self.clock, format!("our table of {}", self.dataset));
        let wrong = |what, row| Error::Corrupt {
            what,
            file: file.clone(),
            offset: row,
        };
        let (mut rows, mut output) = (0, Fingerprint::new());
        self.for_each_batch(|batch, meta| {
            for (at, found) in meta.iter().enumerate() {
                let row = rows + at as u64;
                let written = RowMeta {
                    branch: MAIN,
                    seq: seq_of(clock, batch, at, row),
                    op: RowOp::Put,
                };
                if *found != written {
                    return Err(wrong("other internal columns than were written", row));
                }
            }
            rows += meta.len() as u64;
            output.add_batch(batch)
        })?;
        if rows != self.rows || output != self.input {
            return Err(wrong("other rows than went in", rows));
        }
        self.verified = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnDef, ColumnId, TableId};

    /// Keys 0 to 2,999.
    struct Numbers;

    impl Dataset for Numbers {
        fn name(&self) -> &str {
            "numbers"
        }

        fn kind(&self) -> datagen::Kind {
            datagen::Kind::Table
        }

        fn is_real(&self) -> bool {
            false
        }

        fn schema(&self) -> Arc<TableSchema> {
            Arc::new(TableSchema {
                table: TableId(1_000),
                version: 1,
                columns: vec![ColumnDef {
                    id: ColumnId(1),
                    ty: ColumnType::I64,
                    nullable: false,
                    missing: None,
                }],
                key: vec![ColumnId(1)],
                key_desc: Vec::new(),
                domain_column: None,
                block_bytes: 65_536,
            })
        }

        fn clock(&self, _scale: Scale) -> Option<WriteClock> {
            None
        }

        fn rows(&self, _seed: u64, _scale: Scale) -> Result<datagen::RowIter<'_>> {
            let batches = [0..1_024, 1_024..2_048, 2_048..3_000].into_iter();
            Ok(Box::new(batches.map(|range| {
                let mut column = ColumnVector::new(ColumnType::I64);
                for row in range {
                    column.push(&Value::I64(row))?;
                }
                Ok(Batch {
                    rows: column.len(),
                    columns: vec![column],
                    selection: None,
                })
            })))
        }
    }

    #[test]
    fn verify_notices_other_rows_and_other_sequence_numbers() {
        let build = || OurTable::build(&Numbers, 1, Scale(1), BlockSpec::default()).unwrap();
        let mut table = build();
        assert!(table.sizes().is_err(), "a size before verify");
        table.verify().unwrap();
        assert_eq!(table.sizes().unwrap().keys, 3_000);

        // As if the writer had been given other rows.
        table.input = Fingerprint::new();
        let failed = table.verify();
        assert!(matches!(failed, Err(Error::Corrupt { .. })), "{failed:?}");
        assert!(table.sizes().is_err(), "a failed table gives no size");

        // As if it had been given other sequence numbers.
        let mut table = build();
        table.clock = Some(Clock {
            column: 0,
            start: 0,
            tick: 1,
        });
        assert!(table.verify().is_err());
        assert!(table.sizes().is_err());
    }
}
