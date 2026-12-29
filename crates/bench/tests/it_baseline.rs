//! The baseline against rivals that live in memory, with 1,000 rows: what it records, that a
//! rival which loses or changes a row fails the run, and that what a rival cannot do is a note.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::{
    BATCH_ROWS, Batch, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema, Value,
};
use bench::baseline::{Plan, run_with};
use bench::record::RunRecord;
use bench::report::{OURS, markdown};
use bench::rivals::{Rival, RivalOpts, RivalReader};
use bench::runs::RunArgs;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io};

const ROWS: u64 = 1_000;

/// What is wrong with a rival of a test.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Fault {
    #[default]
    None,
    /// Loading keeps one row fewer and says so.
    DropsARow,
    /// A scan leaves out one row and still says that there were all.
    HidesARow,
    /// A scan returns one value changed.
    ChangesAValue,
    /// A point read returns the row of the key before.
    ReadsTheWrongRow,
    NoPointReads,
    NoSettle,
    /// Loading fails as a full disk would.
    CannotWrite,
}

type Rows = Arc<Vec<Vec<Value>>>;

struct Memory {
    dir: PathBuf,
    fault: Fault,
    types: Vec<ColumnType>,
    rows: Rows,
    settled: bool,
}

impl Memory {
    fn open(fault: Fault, opts: &RivalOpts) -> Box<dyn Rival> {
        // The folder is there and empty.
        assert_eq!(fs::read_dir(&opts.dir).unwrap().count(), 0);
        assert_eq!(opts.profile, "plain");
        assert!(opts.threads > 0 && opts.cache_bytes > 0);
        Box::new(Memory {
            dir: opts.dir.clone(),
            fault,
            types: Vec::new(),
            rows: Rows::default(),
            settled: false,
        })
    }
}

impl Rival for Memory {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn version(&self) -> Result<String> {
        Ok("1.0".into())
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        Ok(BTreeMap::from([
            ("kept".into(), "in memory".into()),
            ("settled".into(), self.settled.to_string()),
        ]))
    }

    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        if self.fault == Fault::CannotWrite {
            return Err(Error::Io {
                op: "write",
                path: self.dir.display().to_string(),
                kind: io::ErrorKind::StorageFull,
            });
        }
        self.types = schema.columns.iter().map(|c| c.ty).collect();
        let mut kept = Vec::new();
        for batch in rows {
            let batch = batch?;
            for row in 0..batch.rows {
                let values: Result<Vec<Value>> = batch.columns.iter().map(|c| c.get(row)).collect();
                kept.push(values?);
            }
        }
        if self.fault == Fault::DropsARow {
            kept.pop();
        }
        let count = kept.len() as u64;
        fs::write(self.dir.join("data"), count.to_string()).unwrap();
        self.rows = Arc::new(kept);
        Ok(count)
    }

    fn settle(&mut self) -> Result<()> {
        if self.fault == Fault::NoSettle {
            return Err(Error::NotSupported("settling"));
        }
        self.settled = true;
        Ok(())
    }

    fn size_on_disk(&self) -> Result<u64> {
        if !self.settled {
            return Err(Error::InvalidArgument("not settled".into()));
        }
        Ok(fs::metadata(self.dir.join("data")).unwrap().len())
    }

    fn reader(&self) -> Result<Box<dyn RivalReader>> {
        Ok(Box::new(Reader {
            fault: self.fault,
            types: self.types.clone(),
            rows: self.rows.clone(),
        }))
    }
}

struct Reader {
    fault: Fault,
    types: Vec<ColumnType>,
    rows: Rows,
}

impl RivalReader for Reader {
    fn point_read(&mut self, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        if self.fault == Fault::NoPointReads {
            return Err(Error::NotSupported("point reads"));
        }
        let [Value::I64(key)] = key else {
            panic!("a key of one i64")
        };
        let found = self.rows.binary_search_by_key(key, |row| match row[0] {
            Value::I64(id) => id,
            _ => panic!("the key is an i64"),
        });
        Ok(found.ok().map(|mut at| {
            if self.fault == Fault::ReadsTheWrongRow {
                at = if at == 0 { 1 } else { at - 1 };
            }
            let value = |column: &ColumnId| self.rows[at][column.0 as usize - 1].clone();
            columns.iter().map(value).collect()
        }))
    }

    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let mut rows: Vec<Vec<Value>> = self.rows.to_vec();
        match self.fault {
            Fault::HidesARow => {
                rows.remove(500);
            }
            Fault::ChangesAValue => rows[500][1] = Value::I32(-1),
            _ => {}
        }
        for chunk in rows.chunks(BATCH_ROWS) {
            let mut made = Vec::new();
            for column in columns {
                let at = column.0 as usize - 1;
                let mut vector = ColumnVector::new(self.types[at]);
                for row in chunk {
                    vector.push(&row[at])?;
                }
                made.push(vector);
            }
            each(&Batch {
                rows: chunk.len(),
                columns: made,
                selection: None,
            })?;
        }
        Ok(self.rows.len() as u64)
    }
}

/// A repository with one commit, and a work folder beside it. Removed when dropped.
struct Lab {
    top: PathBuf,
    args: RunArgs,
    /// The systems opened, in order.
    opened: RefCell<Vec<String>>,
}

impl Lab {
    fn new(name: &str, runs: u32) -> Lab {
        let top =
            std::env::temp_dir().join(format!("bench-baseline-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("repo")).unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(top.join("repo"))
                .args([
                    "-c",
                    "user.name=test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                ])
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "--quiet"]);
        git(&["commit", "--quiet", "--allow-empty", "-m", "a commit"]);
        let args = RunArgs {
            seed: 1,
            scale: Some(ROWS),
            runs,
            work_dir: top.join("work"),
            out_dir: top.join("repo/lab/results"),
            ..RunArgs::default()
        };
        Lab {
            top,
            args,
            opened: RefCell::new(Vec::new()),
        }
    }

    /// Runs the baseline of these systems, each with its fault, reading for `min_time`.
    fn run(
        &self,
        systems: &[(&str, Fault)],
        min_time: Duration,
        keep_work: bool,
    ) -> Result<Vec<PathBuf>> {
        let names: Vec<&str> = systems.iter().map(|(name, _)| *name).collect();
        let open = |name: &str, opts: &RivalOpts| {
            self.opened.borrow_mut().push(name.to_owned());
            let fault = systems
                .iter()
                .find(|(system, _)| *system == name)
                .unwrap()
                .1;
            Ok(Memory::open(fault, opts))
        };
        let plan = Plan {
            systems: &names,
            open: &open,
            profile: &|_| Ok("plain"),
            warm_up: Duration::ZERO,
            min_time,
            scan_min_time: Duration::ZERO,
            keep_work,
        };
        run_with(&self.args, &plan)
    }

    fn record(&self, systems: &[(&str, Fault)], min_time: Duration) -> RunRecord {
        let files = self.run(systems, min_time, false).unwrap();
        assert_eq!(files.len(), 1);
        RunRecord::read(&files[0]).unwrap()
    }

    fn results(&self) -> usize {
        fs::read_dir(self.args.out_dir.join("baseline")).map_or(0, Iterator::count)
    }

    fn work(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.args.work_dir.join("baseline"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

const SHORT: Duration = Duration::from_millis(40);

fn metric<'a>(
    record: &'a RunRecord,
    name: &str,
    system: &str,
) -> Option<&'a bench::record::Metric> {
    record
        .metrics
        .iter()
        .find(|m| m.name == name && m.system == system)
}

#[test]
fn a_thousand_rows_are_loaded_sized_scanned_and_read() {
    let lab = Lab::new("whole", 3);
    // 1,100 reads in each run: enough for a p99.
    let record = lab.record(&[("memory", Fault::None)], Duration::from_millis(1_100));
    assert_eq!(record.run, "baseline");
    assert_eq!(record.dataset.rows, ROWS);
    assert_eq!(record.dataset.scale, ROWS);
    // 28 bytes of numbers and 40 to 200 of text in each row.
    let raw = record.dataset.raw_bytes;
    assert!((68 * ROWS..=228 * ROWS).contains(&raw), "{raw}");
    let names: Vec<&str> = record.metrics.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["load_rows", "scan_rows", "size", "point_read"]);
    for metric in &record.metrics {
        assert_eq!(metric.runs.len(), 3, "{metric:?}");
        assert!(metric.runs.iter().all(|run| *run > 0.0), "{metric:?}");
        assert_eq!(metric.system, "memory");
    }
    // The file the rival wrote holds "1000".
    assert_eq!(metric(&record, "size", "memory").unwrap().runs, [4.0; 3]);
    assert_eq!(
        metric(&record, "point_read", "memory").unwrap().samples,
        3_300
    );
    let system = &record.systems[0];
    assert_eq!(
        (system.name.as_str(), system.version.as_str()),
        ("memory", "1.0")
    );
    assert_eq!(system.settings["profile"], "plain");
    assert_eq!(system.settings["kept"], "in memory");
    // What settling changes, as the files of a compaction, is in the settings of the record.
    assert_eq!(system.settings["settled"], "true");
    assert_eq!(record.settings["point_read_per_second"], "1000");
    assert_eq!(lab.opened.borrow().len(), 3);
    assert_eq!(
        lab.work(),
        Vec::<String>::new(),
        "the work folders are gone"
    );
    let report = markdown(&[record], OURS).unwrap();
    assert!(report.contains("| point_read | memory |"), "{report}");
}

#[test]
fn the_work_folders_stay_when_they_are_to_be_kept() {
    let lab = Lab::new("keep", 2);
    lab.run(&[("memory", Fault::None)], SHORT, true).unwrap();
    assert_eq!(lab.work(), ["memory-run1", "memory-run2"]);
}

/// The run fails, writes no result, and no later start goes past what it found.
fn a_wrong_answer_fails_the_run(name: &str, fault: Fault, says: &str) {
    let lab = Lab::new(name, 1);
    let error = lab.run(&[("memory", fault)], SHORT, false).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("memory: ") && text.contains(says), "{text}");
    assert_eq!(lab.results(), 0);
    assert_eq!(lab.work(), Vec::<String>::new());
    let again = lab.run(&[("memory", Fault::None)], SHORT, false);
    let again = again.unwrap_err().to_string();
    assert!(again.contains("a finding is recorded"), "{again}");
}

#[test]
fn a_rival_that_drops_a_row_fails_the_run() {
    a_wrong_answer_fails_the_run("drops", Fault::DropsARow, "loading took 999 of 1000 rows");
}

#[test]
fn a_rival_whose_scan_hides_a_row_fails_the_run() {
    a_wrong_answer_fails_the_run(
        "hides",
        Fault::HidesARow,
        "returned 1000 and handed over 999",
    );
}

#[test]
fn a_rival_that_changes_a_value_fails_the_run() {
    a_wrong_answer_fails_the_run(
        "changes",
        Fault::ChangesAValue,
        "checksum of the values different",
    );
}

#[test]
fn a_rival_that_reads_the_wrong_row_fails_the_run() {
    a_wrong_answer_fails_the_run(
        "wrong-row",
        Fault::ReadsTheWrongRow,
        "did not return its row",
    );
}

#[test]
fn what_a_rival_cannot_do_is_a_note() {
    let lab = Lab::new("notes", 2);
    let record = lab.record(
        &[
            ("memory", Fault::None),
            ("no-reads", Fault::NoPointReads),
            ("no-settle", Fault::NoSettle),
        ],
        SHORT,
    );
    let reads = "no-reads: point reads: not supported (point reads)";
    let settle = "no-settle: settling: not supported (settling)";
    for note in [reads, settle, "no-settle: no size, as it cannot settle"] {
        let times = record.notes.iter().filter(|n| *n == note).count();
        assert_eq!(times, 1, "{note}: {:?}", record.notes);
    }
    assert!(metric(&record, "point_read", "no-reads").is_none());
    assert!(metric(&record, "size", "no-settle").is_none());
    // A rival that cannot settle still says how it is set.
    let unsettled = record.systems.iter().find(|s| s.name == "no-settle");
    assert_eq!(unsettled.unwrap().settings["settled"], "false");
    // What the rival could do is still measured, once in each run.
    for (name, system) in [
        ("load_rows", "no-reads"),
        ("scan_rows", "no-reads"),
        ("size", "no-reads"),
        ("load_rows", "no-settle"),
        ("scan_rows", "no-settle"),
    ] {
        assert_eq!(metric(&record, name, system).unwrap().runs.len(), 2);
    }
    // 80 reads are too few for a p99, so a latency has no value for each run.
    for system in ["no-settle", "memory"] {
        let reads = metric(&record, "point_read", system).unwrap();
        assert_eq!((reads.samples, reads.runs.len()), (80, 0), "{reads:?}");
    }
    let report = markdown(&[record], OURS).unwrap();
    let row = report
        .lines()
        .find(|line| line.starts_with("| point_read | no-reads |"))
        .unwrap();
    assert!(row.contains("not measured"), "{row}");
}

#[test]
fn any_other_error_ends_the_run_and_may_be_tried_again() {
    let lab = Lab::new("disk-full", 1);
    let result = lab.run(&[("memory", Fault::CannotWrite)], SHORT, false);
    assert!(
        matches!(
            result,
            Err(Error::Io {
                kind: io::ErrorKind::StorageFull,
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(lab.results(), 0);
    assert_eq!(lab.work(), Vec::<String>::new());
    lab.run(&[("memory", Fault::None)], SHORT, false).unwrap();
    assert_eq!(lab.results(), 1);
}

#[test]
fn a_stop_keeps_the_runs_that_were_finished() {
    let lab = Lab::new("stopped", 2);
    let first = [("memory", Fault::None), ("other", Fault::CannotWrite)];
    lab.run(&first, SHORT, false).unwrap_err();
    assert_eq!(*lab.opened.borrow(), ["memory", "other"]);
    lab.opened.borrow_mut().clear();
    let record = lab.record(&[("memory", Fault::None), ("other", Fault::None)], SHORT);
    // The first run of `memory` is not measured again.
    assert_eq!(*lab.opened.borrow(), ["other", "memory", "other"]);
    assert_eq!(metric(&record, "size", "memory").unwrap().runs.len(), 2);
    let notes = record.notes.join("\n");
    assert!(notes.contains("`other-run1` was begun 2 times"), "{notes}");
    assert!(notes.contains("`memory-run1` was taken"), "{notes}");
}

#[test]
fn nothing_is_measured_without_rows_or_runs_or_with_a_name_that_is_no_folder() {
    let mut lab = Lab::new("refused", 1);
    let refused = |lab: &Lab, system: &str| {
        let result = lab.run(&[(system, Fault::None)], SHORT, false);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{result:?}"
        );
        assert!(lab.opened.borrow().is_empty());
    };
    refused(&lab, "../out");
    lab.args.scale = Some(0);
    refused(&lab, "memory");
    lab.args.scale = Some(ROWS);
    lab.args.runs = 0;
    refused(&lab, "memory");
    assert!(!Path::new(&lab.args.work_dir).exists());
}
