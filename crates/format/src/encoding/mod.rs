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
pub mod numbers;
pub mod packed;
pub mod patch;
pub mod plain;
pub mod raw;
pub mod runlen;
mod squeeze;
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

    /// Two decimals that no value of a batch lies outside of, for an encoding that knows them
    /// without a look at each row. A reader holds every value to the precision of its column, and
    /// this spares it most of that.
    fn decimal_bounds(&self, _data: &[u8], _batch: usize) -> Option<(i128, i128)> {
        None
    }
}

static ALL: [&dyn Encoding; 17] = [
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
    &numbers::Numbers,
    &dict::SqueezedDictionary,
    &zstd::SqueezedText,
];

/// Every encoding, in the order of the ids.
pub fn all() -> &'static [&'static dyn Encoding] {
    &ALL
}

/// The encoding of an id; `NotSupported` for an id that is not listed.
pub fn by_id(id: EncodingId) -> Result<&'static dyn Encoding> {
    // `ALL` has them in the order of their ids, from 1. A reader asks for every batch it decodes, and
    // to ask each encoding for its id is a call of a function that the compiler does not know.
    let place = usize::from(id.0).checked_sub(1);
    place
        .and_then(|place| ALL.get(place))
        .copied()
        .ok_or(Error::NotSupported("an unknown encoding id"))
}

/// Whether the id is one of `docs/format.md` 7.
pub(crate) fn is_listed(id: EncodingId) -> bool {
    (1..=ALL.len()).contains(&usize::from(id.0))
}

/// Whether one value can be read without decoding its whole batch: not from a zstd frame.
pub fn random_access(id: EncodingId) -> bool {
    !cold_only(id)
}

/// Whether the encoding uses zstd, which a writer puts into cold blocks alone (spec 6.5).
pub fn cold_only(id: EncodingId) -> bool {
    matches!(
        id,
        EncodingId::ZSTD
            | EncodingId::ZSTD_DICT
            | EncodingId::SQUEEZED
            | EncodingId::SQUEEZED_DICT
            | EncodingId::SQUEEZED_TEXT
    )
}

/// Whether column data of this encoding may have this class, by the table of `docs/format.md` 7.
pub fn takes(id: EncodingId, class: StorageClass) -> bool {
    use StorageClass as C;
    let integer = matches!(class, C::I16 | C::I32 | C::I64);
    let float = matches!(class, C::F32 | C::F64);
    // Fixed values of up to 16 bytes go where numbers go.
    let short_fixed = matches!(class, C::Fixed(width) if width <= 16);
    match id {
        EncodingId::PLAIN
        | EncodingId::FSST
        | EncodingId::ZSTD
        | EncodingId::ZSTD_DICT
        | EncodingId::SQUEEZED_TEXT => class == C::Bytes,
        EncodingId::CONSTANT => true,
        EncodingId::BITPACKED | EncodingId::DELTA => integer,
        EncodingId::FRAME => integer || class == C::I128,
        EncodingId::RUN_LENGTH | EncodingId::SQUEEZED => {
            integer || float || class == C::I128 || short_fixed
        }
        EncodingId::BOOLEAN => class == C::Bit,
        EncodingId::DICTIONARY | EncodingId::SQUEEZED_DICT => {
            integer || float || short_fixed || matches!(class, C::I128 | C::Bytes)
        }
        EncodingId::ALP | EncodingId::ALP_RD => float,
        EncodingId::RAW => !matches!(class, C::Bit | C::Bytes),
        _ => false,
    }
}

/// The encodings a writer tries for a class, in the order of the ids.
///
/// Encoding 10 is not among them: 17 is the same but for its shorter lengths, and the two together
/// would take both places of the picker from an encoding of another kind.
pub fn candidates(class: StorageClass, temperature: Temperature) -> &'static [EncodingId] {
    use EncodingId as E;
    use StorageClass as C;
    use Temperature::{Cold, Hot};
    match (class, temperature) {
        (C::Bit, _) => &[E::CONSTANT, E::BOOLEAN],
        (C::I16 | C::I32 | C::I64, Hot) => &[
            E::CONSTANT,
            E::BITPACKED,
            E::FRAME,
            E::DELTA,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::RAW,
        ],
        (C::I16 | C::I32 | C::I64, Cold) => &[
            E::CONSTANT,
            E::BITPACKED,
            E::FRAME,
            E::DELTA,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::RAW,
            E::SQUEEZED,
            E::SQUEEZED_DICT,
        ],
        (C::I128, Hot) => &[E::CONSTANT, E::FRAME, E::RUN_LENGTH, E::DICTIONARY, E::RAW],
        (C::I128, Cold) => &[
            E::CONSTANT,
            E::FRAME,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::RAW,
            E::SQUEEZED,
            E::SQUEEZED_DICT,
        ],
        (C::F32 | C::F64, Hot) => &[
            E::CONSTANT,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::ALP,
            E::ALP_RD,
            E::RAW,
        ],
        (C::F32 | C::F64, Cold) => &[
            E::CONSTANT,
            E::RUN_LENGTH,
            E::DICTIONARY,
            E::ALP,
            E::ALP_RD,
            E::RAW,
            E::SQUEEZED,
            E::SQUEEZED_DICT,
        ],
        (C::Bytes, Hot) => &[E::PLAIN, E::CONSTANT, E::DICTIONARY, E::FSST],
        (C::Bytes, Cold) => &[
            E::PLAIN,
            E::CONSTANT,
            E::DICTIONARY,
            E::FSST,
            E::ZSTD_DICT,
            E::SQUEEZED_DICT,
            E::SQUEEZED_TEXT,
        ],
        (C::Fixed(width), Hot) if width <= 16 => &[E::CONSTANT, E::DICTIONARY, E::RAW],
        (C::Fixed(width), Cold) if width <= 16 => &[
            E::CONSTANT,
            E::DICTIONARY,
            E::RAW,
            E::SQUEEZED,
            E::SQUEEZED_DICT,
        ],
        (C::Fixed(_), _) => &[E::CONSTANT, E::RAW],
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
    fn the_ids_are_1_to_17_and_each_is_found() {
        let ids: Vec<u16> = all().iter().map(|e| e.id().0).collect();
        assert_eq!(ids, (1..=17).collect::<Vec<u16>>());
        for encoding in all() {
            let found = by_id(encoding.id()).unwrap();
            assert_eq!(found.name(), encoding.name());
            assert!(!encoding.name().is_empty());
        }
        for unknown in [0, 18, u16::MAX] {
            let result = by_id(EncodingId(unknown)).map(|e| e.name());
            assert!(matches!(result, Err(Error::NotSupported(_))), "{unknown}");
        }
        assert!(!random_access(EncodingId::ZSTD));
        assert!(!random_access(EncodingId::ZSTD_DICT));
        assert!(random_access(EncodingId::FSST));
        for id in [15, 16, 17] {
            assert!(!random_access(EncodingId(id)), "{id}");
        }
    }

    #[test]
    fn the_classes_are_those_of_the_table_of_the_document() {
        // Per encoding id, the class bytes that docs/format.md 7 lists, 9 meaning width 16.
        let table: [&[u8]; 17] = [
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
            &[2, 3, 4, 5, 6, 7, 9],
            &[2, 3, 4, 5, 6, 7, 8, 9],
            &[8],
        ];
        for (encoding, classes) in all().iter().zip(table) {
            for class in CLASSES {
                let mut listed = classes.contains(&class.tag());
                // Run-length, the dictionaries and squeezed numbers stop at 16 bytes a value.
                let capped = [
                    EncodingId::RUN_LENGTH,
                    EncodingId::DICTIONARY,
                    EncodingId::SQUEEZED,
                    EncodingId::SQUEEZED_DICT,
                ];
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
        // A cold block has those of a hot one, and behind them the ones that use zstd.
        for (temperature, more) in [
            (Temperature::Hot, &[][..]),
            (Temperature::Cold, &[15, 16][..]),
        ] {
            let with = |hot: &[u16]| [hot, more].concat();
            assert_eq!(ids(StorageClass::Bit, temperature), [2, 7]);
            for class in [StorageClass::I16, StorageClass::I32, StorageClass::I64] {
                assert_eq!(ids(class, temperature), with(&[2, 3, 4, 5, 6, 8, 14]));
            }
            assert_eq!(
                ids(StorageClass::I128, temperature),
                with(&[2, 4, 6, 8, 14])
            );
            for class in [StorageClass::F32, StorageClass::F64] {
                assert_eq!(ids(class, temperature), with(&[2, 6, 8, 12, 13, 14]));
            }
            assert_eq!(ids(StorageClass::Fixed(16), temperature), with(&[2, 8, 14]));
            assert_eq!(ids(StorageClass::Fixed(17), temperature), [2, 14]);
        }
        assert_eq!(ids(StorageClass::Bytes, Temperature::Hot), [1, 2, 8, 9]);
        assert_eq!(
            ids(StorageClass::Bytes, Temperature::Cold),
            [1, 2, 8, 9, 11, 16, 17]
        );
        for class in CLASSES {
            let hot = candidates(class, Temperature::Hot);
            assert!(!hot.iter().any(|&id| cold_only(id)), "{class:?}");
        }
        for class in CLASSES {
            for &id in candidates(class, Temperature::Cold) {
                assert!(takes(id, class), "{id:?} {class:?}");
            }
        }
    }
}
