//! The run `gate1-questions` on small datasets made here: every metric of the five questions,
//! padding where there is some and none where there is none, what leaving an encoding out costs,
//! a dataset without long values, a second start, and variants that differ in one setting.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::{
    Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, Result, TableId, TableSchema,
    Value,
};
use bench::gate1::Entry;
use bench::gate1::ours::OurTable;
use bench::gate1::questions::{
    BASE, BLOCK_VARIANTS, LONG_VARIANTS, Plan, SEQ_VARIANTS, Variant, block_padding, chunk_sizes,
    column_padding, loss, report, run_with,
};
use bench::record::RunRecord;
use bench::runs::RunArgs;
use datagen::rng::DataRng;
use datagen::{Dataset, Kind, RowIter, Scale, WriteClock};
use format::encoding::{all, by_id};
use format::{BlockSpec, EncodingId, Temperature};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// A table made of one value per row and column, in the order of its key, which is column 1.
struct Made {
    name: &'static str,
    types: Vec<ColumnType>,
    rows: u64,
    value: fn(u64, usize) -> Value,
    /// How often its rows were asked for.
    asked: Arc<AtomicUsize>,
}

impl Made {
    fn entry(self) -> Entry {
        Entry {
            dataset: Box::new(self),
            scale: Scale(1),
            source: "made by a test".to_owned(),
            sha256: None,
        }
    }
}

impl Dataset for Made {
    fn name(&self) -> &str {
        self.name
    }

    fn kind(&self) -> Kind {
        Kind::Table
    }

    fn is_real(&self) -> bool {
        false
    }

    fn schema(&self) -> Arc<TableSchema> {
        let columns = (1..).zip(&self.types).map(|(id, &ty)| ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: false,
            missing: None,
        });
        Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: columns.collect(),
            key: vec![ColumnId(1)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: 65_536,
        })
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        None
    }

    fn rows(&self, _seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let starts = (0..self.rows).step_by(1_024);
        Ok(Box::new(starts.map(move |first| {
            let last = (first + 1_024).min(self.rows);
            let mut columns = Vec::new();
            for (at, &ty) in self.types.iter().enumerate() {
                let mut column = ColumnVector::new(ty);
                for row in first..last {
                    column.push(&(self.value)(row, at))?;
                }
                columns.push(column);
            }
            Ok(Batch {
                rows: (last - first) as usize,
                columns,
                selection: None,
            })
        })))
    }
}

/// About 3 KB of words that a row number decides.
fn words(row: u64) -> String {
    const WORDS: [&str; 16] = [
        "a", "branch", "of", "the", "data", "keeps", "what", "it", "was", "told", "when", "one",
        "row", "is", "written", "again",
    ];
    let mut rng = DataRng::new(7, "it_questions", row);
    let mut text = String::new();
    while text.len() < 3_000 {
        text.push_str(rng.pick(&WORDS));
        text.push(' ');
    }
    text
}

/// A key, a text of 3 KB, a status of few values and a number with two decimal places.
fn chats(asked: &Arc<AtomicUsize>) -> Made {
    Made {
        name: "chats",
        types: vec![
            ColumnType::I64,
            ColumnType::Text,
            ColumnType::Text,
            ColumnType::F64,
        ],
        rows: 300,
        value: |row, column| match column {
            0 => Value::I64(row as i64),
            1 => Value::Text(words(row).into()),
            2 => Value::Text(["open", "done", "failed"][(row % 3) as usize].into()),
            _ => Value::F64((row * 37 % 1_000) as f64 / 100.0),
        },
        asked: Arc::clone(asked),
    }
}

/// A key and two narrow numbers.
fn narrow(rows: u64) -> Made {
    Made {
        name: "narrow",
        types: vec![ColumnType::I32, ColumnType::I16, ColumnType::I16],
        rows,
        value: |row, column| match column {
            0 => Value::I32(row as i32),
            1 => Value::I16((row % 10) as i16),
            _ => Value::I16((row * 7 % 300) as i16),
        },
        asked: Arc::default(),
    }
}

/// A repository with one commit, and a work folder beside it. Removed when dropped.
struct Lab {
    top: PathBuf,
    args: RunArgs,
}

impl Lab {
    fn new(name: &str) -> Lab {
        let id = std::process::id();
        let top = std::env::temp_dir().join(format!("bench-questions-{id}-{name}"));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("repo")).unwrap();
        let args = RunArgs {
            seed: 1,
            scale: Some(1),
            runs: 2,
            work_dir: top.join("work"),
            datasets_dir: top.join("datasets"),
            out_dir: top.join("repo/lab/results"),
            ..RunArgs::default()
        };
        let lab = Lab { top, args };
        fs::write(lab.top.join("repo/README"), "a repository for one test\n").unwrap();
        lab.git(&["init", "--quiet"]);
        lab.git(&["add", "-A"]);
        lab.git(&["commit", "--quiet", "-m", "start"]);
        lab
    }

    fn git(&self, args: &[&str]) {
        let mut command = Command::new("git");
        // A hook or a rebase names its own repository here.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            command.env_remove(name);
        }
        let identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"];
        let status = command
            .arg("-C")
            .arg(self.top.join("repo"))
            .args(identity)
            .args(args)
            .status();
        assert!(status.unwrap().success(), "git {args:?}");
    }

    /// Runs on `datasets` with reads and timings short enough for a test.
    fn run(&self, datasets: &[Entry]) -> Result<Vec<RunRecord>> {
        let plan = Plan {
            datasets,
            warm_up: Duration::ZERO,
            min_time: Duration::from_millis(1),
            point_reads: 1_000,
            encoding_blocks: 200,
        };
        let files = run_with(&self.args, &plan)?;
        files.iter().map(|file| RunRecord::read(file)).collect()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

/// The value of a metric in every run, which must all be there.
fn runs_of<'a>(record: &'a RunRecord, metric: &str, system: &str) -> &'a [f64] {
    let found = record
        .metrics
        .iter()
        .find(|m| m.name == metric && m.system == system);
    let Some(found) = found else {
        panic!("no metric {metric} of {system}");
    };
    &found.runs
}

fn value(record: &RunRecord, metric: &str, system: &str) -> f64 {
    runs_of(record, metric, system)[0]
}

#[test]
fn a_small_dataset_gives_every_metric_of_the_five_questions() {
    let lab = Lab::new("all");
    let records = lab.run(&[chats(&Arc::default()).entry()]).unwrap();
    let [record] = records.as_slice() else {
        panic!("{} records", records.len());
    };
    assert_eq!(record.run, "gate1-questions");
    assert_eq!(record.dataset.name, "chats");
    assert_eq!(record.dataset.rows, 300);
    assert!(record.dataset.raw_bytes > 900_000);

    for v in &BLOCK_VARIANTS {
        for metric in [
            "q1_cold_bytes",
            "q1_hot_bytes",
            "q1_decode",
            "q1_rows_per_block",
            "q2_padding_bytes",
            "q2_padding_share",
            "q2_small_block_share",
            "q2_cold_padding_bytes",
            "q2_cold_padding_share",
            "q2_cold_small_block_share",
        ] {
            assert_eq!(runs_of(record, metric, v.name).len(), 2, "{metric}");
        }
        assert_eq!(runs_of(record, "q1_point_read", v.name).len(), 2);
        let hot = value(record, "q2_padding_bytes", v.name);
        assert!(hot > 0.0);
        // The encodings of cold blocks alone store no padding (`docs/format.md` 6.4). FSST, which
        // a cold text takes where it is smaller than zstd, pads the lengths of a short batch.
        let cold = value(record, "q2_cold_padding_share", v.name);
        assert!((0.0..0.05).contains(&cold), "{cold} of the cold bytes");
        let share = value(record, "q2_padding_share", v.name);
        assert!(share > 0.0 && share < 1.0, "{share}");
    }
    for v in &LONG_VARIANTS {
        for metric in [
            "q3_cold_bytes",
            "q3_hot_bytes",
            "q3_scan_other",
            "q3_point_read",
            "q3_point_read_long",
        ] {
            assert_eq!(runs_of(record, metric, v.name).len(), 2, "{metric}");
        }
    }
    for temperature in ["hot", "cold"] {
        assert!(value(record, "q4_chunks", temperature) > 0.0);
        assert!(value(record, "q4_picker_gap", temperature) >= 0.0);
        for encoding in all() {
            let system = format!("{temperature}_{}", encoding.name());
            for metric in ["q4_loss_bytes", "q4_loss_share", "q4_chosen", "q4_sole"] {
                assert_eq!(runs_of(record, metric, &system).len(), 2, "{metric}");
            }
        }
    }
    for system in [
        "hot_zstd",
        "hot_zstd_dict",
        "hot_squeezed",
        "hot_squeezed_dict",
        "hot_squeezed_text",
    ] {
        assert_eq!(value(record, "q4_loss_bytes", system), 0.0);
        assert_eq!(value(record, "q4_chosen", system), 0.0);
    }

    // The variants were built as they say.
    let rows_per_block = |v: &str| value(record, "q1_rows_per_block", v);
    assert!(rows_per_block("block_16k") < rows_per_block("block_64k"));
    assert!(rows_per_block("block_64k") < rows_per_block("block_256k"));
    let hot = |v: &str| value(record, "q3_hot_bytes", v);
    assert_ne!(hot("long_2k"), hot("long_8k"), "3 KB texts are apart at 2k");
    assert_eq!(hot("long_8k"), value(record, "q1_hot_bytes", "block_64k"));
    let [assigned, one] = SEQ_VARIANTS.map(|v| value(record, "q5_internal_bytes", v.name));
    assert!(one < assigned, "{one} against {assigned}");

    let printed = report(&records);
    for title in [
        "## Block size",
        "## Padding",
        "## Long value limit",
        "## Encodings",
        "## Internal columns",
        "block_64k (base)",
        "long_8k (base)",
        "seq_assigned (base)",
        "all encodings (base)",
        "point read p99.9 ns",
    ] {
        assert!(printed.contains(title), "no `{title}` in\n{printed}");
    }
    assert_eq!(printed.matches("Held constant:").count(), 5);
}

#[test]
fn whole_batches_of_narrow_numbers_have_no_padding() {
    let padding = |rows| {
        let mut table = OurTable::build(&narrow(rows), 1, Scale(1), BlockSpec::default()).unwrap();
        table.verify().unwrap();
        assert_eq!(table.blocks(), 1);
        let (block, _) = table.block_bytes(0).unwrap();
        block_padding(block).unwrap()
    };
    assert_eq!(padding(2_048), (0.0, 2_048));
    let (bytes, rows) = padding(2_000);
    assert!(bytes > 0.0, "{bytes}");
    assert_eq!(rows, 2_000);
}

/// A column of `rows` values.
fn column(ty: ColumnType, rows: u64, value: impl Fn(u64) -> Value) -> ColumnVector {
    let mut column = ColumnVector::new(ty);
    for row in 0..rows {
        column.push(&value(row)).unwrap();
    }
    column
}

fn padding_of(encoding: EncodingId, column: &ColumnVector) -> Result<f64> {
    let mut data = Vec::new();
    by_id(encoding)?.encode(column, &mut data)?;
    column_padding(&data)
}

#[test]
fn padding_is_the_padded_share_of_the_packed_words() {
    // Falling from 1,023 in each batch, so 10 bits a value in both and 1,280 bytes of words in
    // each. With one width the share is exact: 476 values of the second batch are 595 bytes, and
    // the other 685 are padding.
    let numbers = column(ColumnType::I32, 1_500, |row| {
        Value::I32((1_023 - row % 1_024) as i32)
    });
    let bytes = padding_of(EncodingId::BITPACKED, &numbers).unwrap();
    assert_eq!(bytes, 2_560.0 * (1.0 - 1_500.0 / 2_048.0));
    assert_eq!(bytes, (1_280 - 595) as f64);
}

#[test]
fn padding_is_found_in_every_layout_of_the_format() {
    let mix = |row: u64| row.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 24;
    let columns = [
        column(ColumnType::I16, 1_500, |row| {
            Value::I16((mix(row) % 50) as i16)
        }),
        column(ColumnType::I32, 1_500, |row| {
            Value::I32((mix(row) % 70) as i32)
        }),
        column(ColumnType::I64, 1_500, |row| {
            Value::I64(1_000 + 3 * row as i64 + (row % 2) as i64)
        }),
        column(
            ColumnType::Decimal {
                precision: 12,
                scale: 2,
            },
            1_500,
            |row| Value::Decimal((mix(row) % 90) as i128),
        ),
        column(ColumnType::F32, 1_500, |row| {
            Value::F32((mix(row) % 80) as f32 / 4.0)
        }),
        column(ColumnType::F64, 1_500, |row| {
            Value::F64((mix(row) % 90) as f64 / 100.0)
        }),
        column(ColumnType::Text, 1_500, |row| {
            Value::Text(format!("an order of kind {}", mix(row) % 40).into())
        }),
    ];
    let without_words = [
        EncodingId::CONSTANT,
        EncodingId::RUN_LENGTH,
        EncodingId::BOOLEAN,
        EncodingId::RAW,
    ];
    let mut packed = Vec::new();
    for column in &columns {
        for (id, _) in chunk_sizes(column, Temperature::Cold).unwrap() {
            let bytes = padding_of(id, column).unwrap();
            if without_words.contains(&id) {
                assert_eq!(bytes, 0.0, "{id:?}");
            } else {
                assert!(bytes >= 0.0, "{id:?}: {bytes}");
                packed.push(id);
            }
        }
    }
    // Delta of rising numbers, a dictionary and its codes, ALP and ALP-RD were all read.
    for id in [
        EncodingId::PLAIN,
        EncodingId::BITPACKED,
        EncodingId::FRAME,
        EncodingId::DELTA,
        EncodingId::DICTIONARY,
        EncodingId::FSST,
        EncodingId::ZSTD,
        EncodingId::ZSTD_DICT,
        EncodingId::ALP,
        EncodingId::ALP_RD,
    ] {
        assert!(packed.contains(&id), "{id:?} was not tried");
    }
}

#[test]
fn one_repeated_value_needs_the_constant_and_no_zstd() {
    let text = column(ColumnType::Text, 3_000, |_| {
        Value::Text("the same words in every row".into())
    });
    let numbers = column(ColumnType::I64, 3_000, |_| Value::I64(123_456_789));
    for column in [&text, &numbers] {
        let hot = chunk_sizes(column, Temperature::Hot).unwrap();
        assert!(loss(&hot, EncodingId::CONSTANT).unwrap() > 0, "{hot:?}");
        assert_eq!(loss(&hot, EncodingId::ZSTD), Some(0));
        assert_eq!(loss(&hot, EncodingId::ZSTD_DICT), Some(0));
        let zstd = |id| matches!(id, EncodingId::ZSTD | EncodingId::ZSTD_DICT);
        assert!(!hot.iter().any(|&(id, _)| zstd(id)), "{hot:?}");
    }
    let cold = chunk_sizes(&text, Temperature::Cold).unwrap();
    assert!(cold.iter().any(|&(id, _)| id == EncodingId::ZSTD));
}

#[test]
fn a_loss_is_the_next_smallest_size_less_the_smallest() {
    let sizes = [
        (EncodingId::PLAIN, 100),
        (EncodingId::CONSTANT, 40),
        (EncodingId::FSST, 70),
    ];
    assert_eq!(loss(&sizes, EncodingId::CONSTANT), Some(30));
    assert_eq!(loss(&sizes, EncodingId::FSST), Some(0));
    assert_eq!(loss(&sizes, EncodingId::ZSTD), Some(0));
    assert_eq!(loss(&sizes[..1], EncodingId::PLAIN), None);
}

#[test]
fn a_dataset_without_long_values_gives_a_note_and_no_third_question() {
    let lab = Lab::new("short");
    let records = lab.run(&[narrow(3_000).entry()]).unwrap();
    let record = &records[0];
    let notes: Vec<&String> = record
        .notes
        .iter()
        .filter(|note| note.starts_with("q3"))
        .collect();
    assert_eq!(notes.len(), 1, "{:?}", record.notes);
    assert!(notes[0].contains("over 2,048 bytes"), "{}", notes[0]);
    assert!(!record.metrics.iter().any(|m| m.name.starts_with("q3")));
    assert!(record.metrics.iter().any(|m| m.name == "q1_hot_bytes"));
    assert!(report(&records).contains("| narrow | no value over 2,048 bytes | - | - | - | - |"));
}

#[test]
fn a_second_start_measures_no_finished_part_again() {
    let lab = Lab::new("again");
    let asked = Arc::default();
    let first = lab.run(&[chats(&asked).entry()]).unwrap();
    let measured = asked.load(Ordering::Relaxed);
    assert!(measured > 0);

    let second = lab.run(&[chats(&asked).entry()]).unwrap();
    assert_eq!(asked.load(Ordering::Relaxed), measured, "measured again");
    assert_eq!(second[0].metrics, first[0].metrics);
    assert_eq!(second[0].dataset, first[0].dataset);
}

#[test]
fn a_dataset_is_written_when_its_last_run_is_done() {
    struct Unwritten;
    impl Dataset for Unwritten {
        fn name(&self) -> &str {
            "unwritten"
        }
        fn kind(&self) -> Kind {
            Kind::Table
        }
        fn is_real(&self) -> bool {
            false
        }
        fn schema(&self) -> Arc<TableSchema> {
            narrow(1).schema()
        }
        fn clock(&self, _scale: Scale) -> Option<WriteClock> {
            None
        }
        fn rows(&self, _seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
            Err(Error::NotSupported("a later slice"))
        }
    }

    let lab = Lab::new("stop");
    let datasets = [
        narrow(100).entry(),
        Entry {
            dataset: Box::new(Unwritten),
            scale: Scale(1),
            source: "made by a test".to_owned(),
            sha256: None,
        },
    ];
    let stopped = lab.run(&datasets);
    assert_eq!(stopped, Err(Error::NotSupported("a later slice")));
    let written = json_files(&lab.args.out_dir.join("gate1-questions"));
    let [file] = written.as_slice() else {
        panic!("{written:?}");
    };
    assert_eq!(RunRecord::read(file).unwrap().dataset.name, "narrow");
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let listing = fs::read_dir(dir).unwrap();
    listing.map(|entry| entry.unwrap().path()).collect()
}

/// How many settings two variants differ in.
fn differences(a: &Variant, b: &Variant) -> usize {
    // Every field is named, so that a new setting cannot be left out here.
    let Variant {
        name: _,
        block_bytes,
        long_value_limit,
        one_seq,
    } = *a;
    usize::from(block_bytes != b.block_bytes)
        + usize::from(long_value_limit != b.long_value_limit)
        + usize::from(one_seq != b.one_seq)
}

#[test]
fn no_two_variants_of_a_question_differ_in_more_than_one_setting() {
    let questions: [&[Variant]; 3] = [&BLOCK_VARIANTS, &LONG_VARIANTS, &SEQ_VARIANTS];
    for variants in questions {
        for a in variants {
            assert!(differences(a, &BASE) <= 1, "{} and the base", a.name);
            for b in variants {
                let same = a.name == b.name;
                let wanted = usize::from(!same);
                assert_eq!(differences(a, b), wanted, "{} and {}", a.name, b.name);
            }
        }
        let bases = variants.iter().filter(|v| differences(v, &BASE) == 0);
        assert_eq!(bases.count(), 1);
    }
    let sizes = BLOCK_VARIANTS.map(|v| v.block_bytes);
    assert_eq!(sizes, [16_384, 65_536, 131_072, 262_144]);
    let limits = LONG_VARIANTS.map(|v| v.long_value_limit);
    assert_eq!(limits, [2_048, 4_096, 8_192, 16_384]);
    assert_eq!((BASE.block_bytes, BASE.long_value_limit), (65_536, 8_192));
}
