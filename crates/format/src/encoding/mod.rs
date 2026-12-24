//! The encodings of `docs/format.md` 7: the trait they share and the list of them.
//!
//! [`raw`] is the pattern to copy. It writes through [`column::ColumnBuilder`], reads through
//! [`column::ColumnView`], and leaves `out` empty when it fails.

pub mod alp;
pub mod alprd;
pub mod bitpack;
pub mod boolean;
pub mod column;
pub mod constant;
pub mod decimal;
pub mod delta;
pub mod dict;
pub mod frame;
pub mod fsst;
pub mod packed;
pub mod patch;
pub mod plain;
pub mod raw;
pub mod runlen;
pub mod zstd;

use crate::block::{EncodingId, Temperature};
use base::{ColumnVector, Error, Result, Value};
use column::StorageClass;

/// One way to write a column. The data it writes is a whole column data, frame included.
pub trait Encoding: Send + Sync {
    fn id(&self) -> EncodingId;

    fn name(&self) -> &'static str;

    /// The bytes the sample itself would take, or `None` when the encoding does not apply.
    fn estimate(&self, sample: &ColumnVector) -> Option<usize>;

    /// Appends the column data of `column`, or `InvalidArgument` when the encoding cannot hold
    /// it.
    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()>;

    /// Fills `out`, an empty or old column of the storage class of `data`, with one batch. On an
    /// error `out` is left empty.
    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()>;

    /// The value of one row as the [`Value`] of the storage class: a value of fixed width comes
    /// as `Bytes`, and a decimal or other logical type is the reader's to make.
    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value>;
}

static ALL: [&dyn Encoding; 14] = [
    &plain::Plain,
    &constant::Constant,
    &bitpack::BitPacked,
    &frame::Frame,
    &delta::Delta,
    &runlen::RunLength,
    &boolean::Boolean,
    &dict::Dictionary,
    &fsst::Fsst,
    &zstd::Zstd,
    &zstd::ZstdDictionary,
    &alp::Alp,
    &alprd::AlpRd,
    &raw::Raw,
];

/// Every encoding, in the order of the ids.
pub fn all() -> &'static [&'static dyn Encoding] {
    &ALL
}

/// The encoding of an id; `NotSupported` for an id that is not listed.
pub fn by_id(id: EncodingId) -> Result<&'static dyn Encoding> {
    ALL.iter()
        .copied()
        .find(|encoding| encoding.id() == id)
        .ok_or(Error::NotSupported("an unknown encoding id"))
}

/// Whether the id is one of `docs/format.md` 7.
pub(crate) fn is_listed(id: EncodingId) -> bool {
    by_id(id).is_ok()
}

/// Whether one value can be read without decoding its whole batch: not from a zstd frame.
pub fn random_access(id: EncodingId) -> bool {
    !matches!(id, EncodingId::ZSTD | EncodingId::ZSTD_DICT)
}

/// Whether column data of this encoding may have this class, by the table of `docs/format.md` 7.
pub fn takes(id: EncodingId, class: StorageClass) -> bool {
    use StorageClass as C;
    let integer = matches!(class, C::I16 | C::I32 | C::I64);
    let float = matches!(class, C::F32 | C::F64);
    // Fixed values of up to 16 bytes go where numbers go.
    let short_fixed = matches!(class, C::Fixed(width) if width <= 16);
    match id {
        EncodingId::PLAIN | EncodingId::FSST | EncodingId::ZSTD | EncodingId::ZSTD_DICT => {
            class == C::Bytes
        }
        EncodingId::CONSTANT => true,
        EncodingId::BITPACKED | EncodingId::DELTA => integer,
        EncodingId::FRAME => integer || class == C::I128,
        EncodingId::RUN_LENGTH => integer || float || class == C::I128 || short_fixed,
        EncodingId::BOOLEAN => class == C::Bit,
        EncodingId::DICTIONARY => {
            integer || float || short_fixed || matches!(class, C::I128 | C::Bytes)
        }
        EncodingId::ALP | EncodingId::ALP_RD => float,
        EncodingId::RAW => !matches!(class, C::Bit | C::Bytes),
        _ => false,
    }
}

/// The encodings a writer tries for a class, in the order of the ids.
pub fn candidates(class: StorageClass, temperature: Temperature) -> &'static [EncodingId] {
    use EncodingId as E;
    use StorageClass as C;
    match class {
        C::Bit => &[E::CONSTANT, E::BOOLEAN],
        C::I16 | C::I32 | C::I64 => &[
            E::CONSTANT,
            E::BITPACKED,
            E::FRAME,
            E::DELTA,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::RAW,
        ],
        C::I128 => &[E::CONSTANT, E::FRAME, E::RUN_LENGTH, E::DICTIONARY, E::RAW],
        C::F32 | C::F64 => &[
            E::CONSTANT,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::ALP,
            E::ALP_RD,
            E::RAW,
        ],
        C::Bytes => match temperature {
            Temperature::Hot => &[E::PLAIN, E::CONSTANT, E::DICTIONARY, E::FSST],
            Temperature::Cold => &[
                E::PLAIN,
                E::CONSTANT,
                E::DICTIONARY,
                E::FSST,
                E::ZSTD,
                E::ZSTD_DICT,
            ],
        },
        C::Fixed(width) if width <= 16 => &[E::CONSTANT, E::DICTIONARY, E::RAW],
        C::Fixed(_) => &[E::CONSTANT, E::RAW],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [StorageClass; 10] = [
        StorageClass::Bit,
        StorageClass::I16,
        StorageClass::I32,
        StorageClass::I64,
        StorageClass::I128,
        StorageClass::F32,
        StorageClass::F64,
        StorageClass::Bytes,
        StorageClass::Fixed(16),
        StorageClass::Fixed(17),
    ];

    #[test]
    fn the_ids_are_1_to_14_and_each_is_found() {
        let ids: Vec<u16> = all().iter().map(|e| e.id().0).collect();
        assert_eq!(ids, (1..=14).collect::<Vec<u16>>());
        for encoding in all() {
            let found = by_id(encoding.id()).unwrap();
            assert_eq!(found.name(), encoding.name());
            assert!(!encoding.name().is_empty());
        }
        for unknown in [0, 15, u16::MAX] {
            let result = by_id(EncodingId(unknown)).map(|e| e.name());
            assert!(matches!(result, Err(Error::NotSupported(_))), "{unknown}");
        }
        assert!(!random_access(EncodingId::ZSTD));
        assert!(!random_access(EncodingId::ZSTD_DICT));
        assert!(random_access(EncodingId::FSST));
    }

    #[test]
    fn the_classes_are_those_of_the_table_of_the_document() {
        // Per encoding id, the class bytes that docs/format.md 7 lists, 9 meaning width 16.
        let table: [&[u8]; 14] = [
            &[8],
            &[1, 2, 3, 4, 5, 6, 7, 8, 9],
            &[2, 3, 4],
            &[2, 3, 4, 5],
            &[2, 3, 4],
            &[2, 3, 4, 5, 6, 7, 9],
            &[1],
            &[2, 3, 4, 5, 6, 7, 8, 9],
            &[8],
            &[8],
            &[8],
            &[6, 7],
            &[6, 7],
            &[2, 3, 4, 5, 6, 7, 9],
        ];
        for (encoding, classes) in all().iter().zip(table) {
            for class in CLASSES {
                let mut listed = classes.contains(&class.tag());
                // Run-length and the dictionary stop at 16 bytes a value.
                let capped = [EncodingId::RUN_LENGTH, EncodingId::DICTIONARY];
                if class == StorageClass::Fixed(17) && capped.contains(&encoding.id()) {
                    listed = false;
                }
                assert_eq!(
                    takes(encoding.id(), class),
                    listed,
                    "{} {class:?}",
                    encoding.name()
                );
            }
        }
    }

    #[test]
    fn candidates_are_those_of_the_plan() {
        let ids = |class, temperature| -> Vec<u16> {
            candidates(class, temperature).iter().map(|e| e.0).collect()
        };
        for temperature in [Temperature::Hot, Temperature::Cold] {
            assert_eq!(ids(StorageClass::Bit, temperature), [2, 7]);
            for class in [StorageClass::I16, StorageClass::I32, StorageClass::I64] {
                assert_eq!(ids(class, temperature), [2, 3, 4, 5, 6, 8, 14]);
            }
            assert_eq!(ids(StorageClass::I128, temperature), [2, 4, 6, 8, 14]);
            for class in [StorageClass::F32, StorageClass::F64] {
                assert_eq!(ids(class, temperature), [2, 6, 8, 12, 13, 14]);
            }
            assert_eq!(ids(StorageClass::Fixed(16), temperature), [2, 8, 14]);
            assert_eq!(ids(StorageClass::Fixed(17), temperature), [2, 14]);
        }
        assert_eq!(ids(StorageClass::Bytes, Temperature::Hot), [1, 2, 8, 9]);
        assert_eq!(
            ids(StorageClass::Bytes, Temperature::Cold),
            [1, 2, 8, 9, 10, 11]
        );
        for class in CLASSES {
            for &id in candidates(class, Temperature::Cold) {
                assert!(takes(id, class), "{id:?} {class:?}");
            }
        }
    }
}
