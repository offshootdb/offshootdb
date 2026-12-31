//! Encodings 10 and 11, zstd without and with a dictionary (`docs/format.md` 7.10), for cold
//! blocks. A batch is the packed lengths, the length of the values together and one zstd frame
//! (RFC 8878) of the values. In this module the crate `zstd` is `::zstd`.
//!
//! Encoding 17 is encoding 10 with its lengths in a squeezed batch (7.16), which has no padding and
//! takes less than half of the packed one.
//!
//! A frame is untrusted: every size is checked before memory is taken for it.
//!
//! Each thread keeps one compression and one decompression context, made on first use. zstd
//! allocates them itself, so no counter of the Rust allocator sees them.

use crate::block::{EncodingId, MAX_BATCH_BYTES, corrupt, offset_by};
use crate::encoding::Encoding;
use crate::encoding::column::{
    ColumnBuilder, ColumnView, as_bytes, as_bytes_mut, decode_or_clear, fill_nulls,
};
use crate::encoding::packed::SLOTS;
use crate::encoding::plain::{
    estimate_by_share, gather, missing_row, no_shared, push_ends, read_lengths, rows_of, value_at,
    write_lengths,
};
use crate::encoding::squeeze::{Squeezed, write_squeezed};
use ::zstd::zstd_safe::{self, CCtx, CParameter, DCtx, DParameter, FrameHeaderStatus, FrameType};
use base::{BATCH_ROWS, ColumnVector, Error, Result, Value, VarBytes};
use std::cell::RefCell;

/// The compression level of the writer.
const LEVEL: i32 = 3;
/// The largest window of a frame: 8 MiB, as the logarithm that zstd takes.
const WINDOW_LOG_MAX: u32 = 23;
const WINDOW_MAX: u64 = 1 << WINDOW_LOG_MAX;
/// The sizes a dictionary is held between, and the bytes of values for each of its bytes.
const DICTIONARY_MIN: usize = 1024;
const DICTIONARY_MAX: usize = 16 * 1024;
const DICTIONARY_SHARE: usize = 64;

thread_local! {
    static COMPRESSOR: RefCell<Option<CCtx<'static>>> = const { RefCell::new(None) };
    static DECOMPRESSOR: RefCell<Option<DCtx<'static>>> = const { RefCell::new(None) };
}

/// A failure of zstd that no input explains: it could not get memory.
fn failed(op: &'static str) -> Error {
    Error::Io {
        op,
        path: String::new(),
        kind: std::io::ErrorKind::OutOfMemory,
    }
}

fn new_compressor() -> Result<CCtx<'static>> {
    let mut context = CCtx::try_create().ok_or_else(|| failed("make a zstd context"))?;
    for parameter in [
        CParameter::CompressionLevel(LEVEL),
        CParameter::ContentSizeFlag(true),
        CParameter::ChecksumFlag(false),
        CParameter::DictIdFlag(false),
    ] {
        context
            .set_parameter(parameter)
            .map_err(|_| failed("set up zstd compression"))?;
    }
    Ok(context)
}

fn new_decompressor() -> Result<DCtx<'static>> {
    let mut context = DCtx::try_create().ok_or_else(|| failed("make a zstd context"))?;
    context
        .set_parameter(DParameter::WindowLogMax(WINDOW_LOG_MAX))
        .map_err(|_| failed("set up zstd decompression"))?;
    Ok(context)
}

/// Runs `run` with the thread's compressor. One that failed is dropped, so that the next call
/// starts with a new one.
fn with_compressor<R>(run: impl FnOnce(&mut CCtx<'static>) -> Result<R>) -> Result<R> {
    COMPRESSOR.with_borrow_mut(|slot| {
        let mut context = match slot.take() {
            Some(context) => context,
            None => new_compressor()?,
        };
        let result = run(&mut context);
        if result.is_ok() {
            *slot = Some(context);
        }
        result
    })
}

/// [`with_compressor`] for the thread's decompressor.
fn with_decompressor<R>(run: impl FnOnce(&mut DCtx<'static>) -> Result<R>) -> Result<R> {
    DECOMPRESSOR.with_borrow_mut(|slot| {
        let mut context = match slot.take() {
            Some(context) => context,
            None => new_decompressor()?,
        };
        let result = run(&mut context);
        if result.is_ok() {
            *slot = Some(context);
        }
        result
    })
}

/// Appends one frame of `bytes`, compressed with what the context holds. `scratch` is for reuse.
fn compress_into(
    context: &mut CCtx<'static>,
    bytes: &[u8],
    scratch: &mut Vec<u8>,
    out: &mut Vec<u8>,
) -> Result<()> {
    scratch.clear();
    scratch.reserve(zstd_safe::compress_bound(bytes.len()));
    context
        .compress2(scratch, bytes)
        .map_err(|_| failed("compress with zstd"))?;
    out.extend_from_slice(scratch);
    Ok(())
}

/// Writes one zstd frame of `bytes`, without a dictionary. More than 8 MiB is `InvalidArgument`.
pub fn compress_frame(bytes: &[u8], out: &mut Vec<u8>) -> Result<()> {
    if bytes.len() > MAX_BATCH_BYTES {
        return Err(Error::InvalidArgument(format!(
            "{} bytes are over the {MAX_BATCH_BYTES} of one frame",
            bytes.len()
        )));
    }
    with_compressor(|context| compress_into(context, bytes, &mut Vec::new(), out))
}

/// What must hold before memory is taken for a frame, in this order.
fn check_frame(frame: &[u8], raw_len: usize) -> Result<()> {
    let refuse = |what| Err(corrupt(what, 0));
    if raw_len > MAX_BATCH_BYTES {
        return refuse("a raw length of more than 8 MiB");
    }
    let header = match zstd_safe::get_frame_header(frame) {
        Ok(FrameHeaderStatus::Complete(header)) if header.frameType == FrameType::ZSTD_frame => {
            header
        }
        _ => return refuse("no zstd frame"),
    };
    // A frame that states no size has the largest number here.
    if header.frameContentSize != raw_len as u64 {
        return refuse("a zstd frame of another content size");
    }
    if header.windowSize > WINDOW_MAX {
        return refuse("a zstd window of more than 8 MiB");
    }
    if zstd_safe::find_frame_compressed_size(frame) != Ok(frame.len()) {
        return refuse("a zstd frame that does not end where its batch ends");
    }
    Ok(())
}

/// Appends the `raw_len` bytes of the frame, which `dictionary` belongs to; an empty one means
/// none. Every size is checked before memory is taken. On an error `out` is as it was.
pub fn expand_frame(
    frame: &[u8],
    raw_len: usize,
    dictionary: &[u8],
    out: &mut Vec<u8>,
) -> Result<()> {
    check_frame(frame, raw_len)?;
    let start = out.len();
    out.reserve_exact(raw_len);
    out.resize(start + raw_len, 0);
    let result = with_decompressor(|context| {
        let damaged = |_| corrupt("a zstd frame that does not decode", 0);
        if !dictionary.is_empty() {
            context
                .load_dictionary(dictionary)
                .map_err(|_| corrupt("a zstd dictionary that cannot be loaded", 0))?;
        }
        let to = out.get_mut(start..).unwrap_or_default();
        let written = context.decompress(to, frame).map_err(damaged)?;
        if !dictionary.is_empty() {
            // Frees the context's copy.
            context.load_dictionary(&[]).map_err(damaged)?;
        }
        if written != raw_len {
            return Err(corrupt("a zstd frame of another content size", 0));
        }
        Ok(())
    });
    if result.is_err() {
        out.truncate(start);
    }
    result
}

/// A dictionary for the values of a column, its size a 64th of their bytes and 1 to 16 KiB.
/// Empty, which means none, when zdict cannot train one.
fn train(values: &VarBytes) -> Vec<u8> {
    let mut samples = Vec::new();
    let mut sizes = Vec::new();
    for row in 0..values.len() {
        let value = values.get(row).unwrap_or_default();
        if !value.is_empty() {
            samples.extend_from_slice(value);
            sizes.push(value.len());
        }
    }
    if sizes.is_empty() {
        return Vec::new();
    }
    let size = (samples.len() / DICTIONARY_SHARE).clamp(DICTIONARY_MIN, DICTIONARY_MAX);
    ::zstd::dict::from_continuous(&samples, &sizes, size).unwrap_or_default()
}

/// Appends the column data of a column whose nulls are filled, with `dictionary` as the shared
/// part.
fn write(
    id: EncodingId,
    column: &ColumnVector,
    dictionary: &[u8],
    out: &mut Vec<u8>,
) -> Result<()> {
    let mut builder = ColumnBuilder::new(out, id, column)?;
    let values = as_bytes(&column.data)?;
    builder.set_shared(dictionary)?;
    // Squeezed lengths take the compressor for themselves, so they are written before it is held.
    let mut squeezed = Vec::new();
    if id == EncodingId::SQUEEZED_TEXT {
        for batch in 0..builder.batches() {
            let lengths = builder.batch_rows(batch).map(|row| {
                let value = values.get(row).ok_or_else(missing_row)?;
                Ok(value.len() as u64)
            });
            let mut out = Vec::new();
            write_squeezed(&lengths.collect::<Result<Vec<_>>>()?, &mut out)?;
            squeezed.push(out);
        }
    }
    with_compressor(|context| {
        let damaged = |_| failed("load a zstd dictionary");
        if !dictionary.is_empty() {
            context.load_dictionary(dictionary).map_err(damaged)?;
        }
        let (mut bytes, mut scratch) = (Vec::new(), Vec::new());
        let mut lengths = Vec::with_capacity(SLOTS);
        for batch in 0..builder.batches() {
            gather(values, builder.batch_rows(batch), &mut bytes, &mut lengths)?;
            let to = builder.batch();
            if let Some(lengths) = squeezed.get(batch) {
                to.extend_from_slice(lengths);
            } else {
                write_lengths(&lengths, to)?;
                to.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            }
            compress_into(context, &bytes, &mut scratch, to)?;
        }
        if !dictionary.is_empty() {
            context.load_dictionary(&[]).map_err(damaged)?;
        }
        Ok(())
    })?;
    builder.finish()
}

/// [`write`], leaving `out` as it was when it fails.
fn write_or_undo(
    id: EncodingId,
    column: &ColumnVector,
    dictionary: &[u8],
    out: &mut Vec<u8>,
) -> Result<()> {
    let start = out.len();
    let result = write(id, column, dictionary, out);
    if result.is_err() {
        out.truncate(start);
    }
    result
}

/// Reads the squeezed lengths at the start of a batch of encoding 17 into the first places of
/// `lengths`. Gives their sum, which is at most 8 MiB, and the frame behind them.
pub(crate) fn squeezed_lengths<'a>(
    view: &ColumnView<'a>,
    batch: usize,
    lengths: &mut [u32; SLOTS],
) -> Result<(usize, &'a [u8])> {
    let at = view.batch_offset(batch);
    let rows = view.batch_rows(batch).len();
    let (squeezed, frame) =
        Squeezed::parse(view.batch(batch)?, rows).map_err(|error| offset_by(error, at))?;
    let mut numbers = [0; SLOTS];
    squeezed
        .unpack(&mut numbers)
        .map_err(|error| offset_by(error, at))?;
    let mut total = 0;
    for (len, &number) in lengths.iter_mut().zip(&numbers).take(rows) {
        // Each is held to a batch before it is added, so the sum cannot run over.
        let number = usize::try_from(number).unwrap_or(usize::MAX);
        total += number.min(MAX_BATCH_BYTES + 1);
        *len = u32::try_from(number).unwrap_or(u32::MAX);
    }
    if total > MAX_BATCH_BYTES {
        return Err(corrupt(
            "lengths that add up to more than a batch",
            at as u64,
        ));
    }
    Ok((total, frame))
}

/// Appends the values of one batch to `out` and puts their lengths into the first places of
/// `lengths`.
fn expand_batch(
    view: &ColumnView<'_>,
    batch: usize,
    dictionary: &[u8],
    lengths: &mut [u32; SLOTS],
    out: &mut Vec<u8>,
) -> Result<()> {
    let at = view.batch_offset(batch);
    let rows = view.batch_rows(batch).len();
    let bytes = view.batch(batch)?;
    let (total, frame) = if view.encoding() == EncodingId::SQUEEZED_TEXT {
        squeezed_lengths(view, batch, lengths)?
    } else {
        let (total, rest) = read_lengths(bytes, at, MAX_BATCH_BYTES, lengths, rows)?;
        let (&raw_len, frame) = rest
            .split_first_chunk::<4>()
            .ok_or_else(|| corrupt("a zstd batch without its raw length", at as u64))?;
        if u32::from_le_bytes(raw_len) as usize != total {
            return Err(corrupt(
                "a raw length that is not the sum of the lengths",
                at as u64,
            ));
        }
        (total, frame)
    };
    expand_frame(frame, total, dictionary, out)
        .map_err(|error| offset_by(error, at + bytes.len() - frame.len()))
}

/// The dictionary of a column: the shared part of encoding 11, and none for the others.
fn dictionary_of<'a>(view: &ColumnView<'a>) -> Result<&'a [u8]> {
    if view.encoding() == EncodingId::ZSTD_DICT {
        Ok(view.shared())
    } else {
        no_shared(view)?;
        Ok(&[])
    }
}

fn decode_batch(id: EncodingId, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
    decode_or_clear(out, |out| {
        let mut view = ColumnView::empty();
        view.read_as(data, id)?;
        view.check_output(&out.data)?;
        let dictionary = dictionary_of(&view)?;
        let mut lengths = [0; SLOTS];
        let values = as_bytes_mut(&mut out.data)?;
        expand_batch(&view, batch, dictionary, &mut lengths, &mut values.bytes)?;
        let rows = view.batch_rows(batch).len();
        push_ends(values, lengths.get(..rows).unwrap_or_default());
        view.finish_batch(batch, out)
    })
}

/// One value, for which its whole batch is expanded.
fn decode_one(id: EncodingId, data: &[u8], row: u32) -> Result<Value> {
    let mut view = ColumnView::empty();
    view.read_as(data, id)?;
    let (batch, index) = view.locate(row)?;
    if view.is_null(row as usize) {
        return Ok(Value::Null);
    }
    let dictionary = dictionary_of(&view)?;
    let mut lengths = [0; SLOTS];
    let mut bytes = Vec::new();
    expand_batch(&view, batch, dictionary, &mut lengths, &mut bytes)?;
    Ok(Value::Bytes(value_at(&lengths, &bytes, index)?.into()))
}

/// Encoding 10.
pub struct Zstd;

/// Encoding 17.
pub struct SqueezedText;

/// Both encodings without a dictionary, which differ in their lengths alone.
macro_rules! without_dictionary {
    ($encoding:ty, $id:expr, $name:literal) => {
        impl Encoding for $encoding {
            fn id(&self) -> EncodingId {
                $id
            }

            fn name(&self) -> &'static str {
                $name
            }

            fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
                estimate_by_share(sample, |part| {
                    let mut out = Vec::new();
                    self.encode(part, &mut out).ok()?;
                    Some(out.len())
                })
            }

            fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
                let column = fill_nulls(column)?;
                write_or_undo($id, &column, &[], out)
            }

            fn decode_batch(
                &self,
                data: &[u8],
                batch: usize,
                out: &mut ColumnVector,
            ) -> Result<()> {
                decode_batch($id, data, batch, out)
            }

            fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
                decode_one($id, data, row)
            }
        }
    };
}

without_dictionary!(Zstd, EncodingId::ZSTD, "zstd");
without_dictionary!(SqueezedText, EncodingId::SQUEEZED_TEXT, "squeezed_text");

/// Encoding 11.
pub struct ZstdDictionary;

impl Encoding for ZstdDictionary {
    fn id(&self) -> EncodingId {
        EncodingId::ZSTD_DICT
    }

    fn name(&self) -> &'static str {
        "zstd_dict"
    }

    /// Trains on the first half of the sample, compresses the second half and doubles that. The
    /// dictionary's own size is left out: the writer encodes its best picks in full.
    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        estimate_by_share(sample, |part| {
            let half = part.len() / 2;
            let first = rows_of(part, 0..half)?;
            let second = rows_of(part, half..part.len())?;
            let dictionary = train(as_bytes(&first.data).ok()?);
            let second = fill_nulls(&second).ok()?;
            let mut out = Vec::new();
            write(EncodingId::ZSTD_DICT, &second, &dictionary, &mut out).ok()?;
            Some(2 * out.len().saturating_sub(dictionary.len()))
        })
    }

    /// Trains one dictionary on the column's values. Fewer than 2 batches is `InvalidArgument`.
    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        if column.len() <= BATCH_ROWS {
            return Err(Error::InvalidArgument(format!(
                "a zstd dictionary needs more than {BATCH_ROWS} rows, not {}",
                column.len()
            )));
        }
        let dictionary = train(as_bytes(&column.data)?);
        write_or_undo(EncodingId::ZSTD_DICT, &column, &dictionary, out)
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_batch(EncodingId::ZSTD_DICT, data, batch, out)
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        decode_one(EncodingId::ZSTD_DICT, data, row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame with one raw block of `content`, its header as given (RFC 8878 3.1.1): the
    /// magic number, the descriptor, the window byte if any and a content size of 4 bytes.
    fn frame(descriptor: u8, window: Option<u8>, content_size: u32, content: &[u8]) -> Vec<u8> {
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, descriptor];
        frame.extend(window);
        frame.extend(content_size.to_le_bytes());
        // The last block, raw, of this many bytes.
        let block = 1 | (content.len() as u32) << 3;
        frame.extend_from_slice(&block.to_le_bytes()[..3]);
        frame.extend_from_slice(content);
        frame
    }

    /// Single segment, 4 bytes of content size: the window is the content.
    const SINGLE: u8 = 0xA0;
    /// A window byte, 4 bytes of content size.
    const WINDOWED: u8 = 0x80;

    /// The message of the refusal; `out` must be as it was.
    fn refusal(frame: &[u8], raw_len: usize) -> &'static str {
        let mut out = vec![7];
        let result = expand_frame(frame, raw_len, &[], &mut out);
        assert_eq!(out, [7]);
        match result {
            Err(Error::Corrupt { what, .. }) => what,
            other => panic!("not Corrupt: {other:?}"),
        }
    }

    #[test]
    fn a_frame_is_checked_in_order_before_it_is_expanded() {
        let good = frame(SINGLE, None, 5, b"hello");
        let mut out = vec![7];
        expand_frame(&good, 5, &[], &mut out).unwrap();
        assert_eq!(out, b"\x07hello");
        // A window of 8 MiB is the largest: exponent 13 above 10.
        let widest = frame(WINDOWED, Some(13 << 3), 5, b"hello");
        expand_frame(&widest, 5, &[], &mut out).unwrap();

        let large = MAX_BATCH_BYTES + 1;
        assert_eq!(
            refusal(b"not a frame", large),
            "a raw length of more than 8 MiB"
        );
        assert_eq!(refusal(b"not a frame", 5), "no zstd frame");
        assert_eq!(refusal(&good[..4], 5), "no zstd frame");
        // A skippable frame: its magic number and its size.
        assert_eq!(
            refusal(&[0x50, 0x2A, 0x4D, 0x18, 0, 0, 0, 0], 0),
            "no zstd frame"
        );
        assert_eq!(refusal(&good, 4), "a zstd frame of another content size");
        // No content size: descriptor 0, then a window of 1 KiB.
        let mut unsized_frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0, 0];
        unsized_frame.extend([1 | 5 << 3, 0, 0]);
        unsized_frame.extend(b"hello");
        assert_eq!(
            refusal(&unsized_frame, 5),
            "a zstd frame of another content size"
        );
        // 9 MiB: exponent 13 and one eighth more.
        let wide = frame(WINDOWED, Some(13 << 3 | 1), 5, b"hello");
        assert_eq!(refusal(&wide, 5), "a zstd window of more than 8 MiB");
        let ends = "a zstd frame that does not end where its batch ends";
        assert_eq!(refusal(&[&good[..], &[0]].concat(), 5), ends);
        assert_eq!(refusal(&[&good[..], &good[..]].concat(), 5), ends);
        assert_eq!(refusal(&good[..good.len() - 1], 5), ends);
        // A frame whose block holds less than the header says.
        let short = frame(SINGLE, None, 6, b"hello");
        assert_eq!(refusal(&short, 6), "a zstd frame that does not decode");
        // The thread's context is made anew after that.
        expand_frame(&good, 5, &[], &mut out).unwrap();
    }

    #[test]
    fn a_frame_states_its_size_and_has_no_checksum_and_no_dictionary_id() {
        let bytes = b"one two three one two three".repeat(100);
        let mut frame = Vec::new();
        compress_frame(&bytes, &mut frame).unwrap();
        let FrameHeaderStatus::Complete(header) = zstd_safe::get_frame_header(&frame).unwrap()
        else {
            panic!("no header");
        };
        assert_eq!(header.frameContentSize, bytes.len() as u64);
        assert_eq!((header.checksumFlag, header.dictID), (0, 0));
        let mut out = Vec::new();
        expand_frame(&frame, bytes.len(), &[], &mut out).unwrap();
        assert_eq!(out, bytes);

        let long = vec![0; MAX_BATCH_BYTES + 1];
        assert!(matches!(
            compress_frame(&long, &mut Vec::new()),
            Err(Error::InvalidArgument(_))
        ));
    }

    /// The numbers of `docs/decisions/M03-S5.md`; run with `--nocapture` to see them.
    #[test]
    fn the_contexts_of_a_thread_stay_small() {
        let size = |input: usize| {
            let bytes: Vec<u8> = (0..input).map(|i| (i % 251) as u8).collect();
            let (mut frame, mut out) = (Vec::new(), Vec::new());
            compress_frame(&bytes, &mut frame).unwrap();
            expand_frame(&frame, bytes.len(), &[], &mut out).unwrap();
            let compressor = with_compressor(|c| Ok(c.sizeof())).unwrap();
            let decompressor = with_decompressor(|d| Ok(d.sizeof())).unwrap();
            println!(
                "after {input} bytes: compressor {compressor}, decompressor {decompressor} bytes"
            );
            (compressor, decompressor)
        };
        for input in [1 << 10, 64 << 10, MAX_BATCH_BYTES] {
            let (compressor, decompressor) = size(input);
            assert!(compressor < 32 << 20 && decompressor < 1 << 20);
        }
    }
}
