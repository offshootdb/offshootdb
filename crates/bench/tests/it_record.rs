//! Result records: what is written is read back, nothing is replaced, the commit and its state
//! come from git, and everything that keeps a record from counting is named.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::Error;
use bench::record::{
    DatasetInfo, Drive, Fio, Machine, Metric, REHEARSAL, RunRecord, SystemInfo, git_state,
};
use bench::runs::RunArgs;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder of one test alone, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("bench-record-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn remove(&self, file: &str) {
        fs::remove_file(self.0.join(file)).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.0)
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
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// A repository with one commit.
    fn repository(name: &str) -> Folder {
        let folder = Folder::new(name);
        folder.git(&["init", "--quiet"]);
        folder.write("tracked.txt", "one\n");
        folder.write(".gitignore", "ignored.txt\n");
        folder.write("lab/results/README.md", "results\n");
        folder.git(&["add", "."]);
        folder.git(&["commit", "--quiet", "-m", "first"]);
        folder
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn machine() -> Machine {
    Machine {
        label: "test-1".into(),
        cpu_model: "a processor".into(),
        sockets: 1,
        cores: 8,
        threads: 16,
        simd: vec!["avx2".into()],
        ram_bytes: 64 << 30,
        swap_bytes: 0,
        kernel: "6.8".into(),
        distro: "a distribution".into(),
        virtualised: "none".into(),
        governor: "performance".into(),
        turbo: Some(false),
        smt: true,
        drives: vec![Drive {
            name: "nvme0n1".into(),
            model: "a drive".into(),
            bytes: u64::MAX,
            scheduler: "none".into(),
        }],
        filesystem: "ext4".into(),
        mount_options: "rw,noatime".into(),
        fio: Some(Fio {
            p50_us: 81.92,
            p99_us: 0.1 + 0.2,
            p999_us: 1e-300,
            taken_utc: "2026-12-24T12:00:00Z".into(),
        }),
    }
}

/// A record with nothing against it.
fn record() -> RunRecord {
    let settings = BTreeMap::from([("page".to_owned(), "4096".to_owned())]);
    RunRecord {
        run: "baseline".into(),
        started_utc: "2026-12-24T12:34:56Z".into(),
        commit: "0123456789abcdef0123456789abcdef01234567".into(),
        dirty: false,
        seed: u64::MAX,
        machine: machine(),
        systems: vec![SystemInfo {
            name: "sqlite".into(),
            version: "3".into(),
            settings: settings.clone(),
        }],
        dataset: DatasetInfo {
            name: "rows".into(),
            source: "generated".into(),
            rows: 10,
            raw_bytes: 1_000,
            scale: 10,
            sha256: None,
        },
        settings: BTreeMap::from([(REHEARSAL.to_owned(), "false".to_owned())]),
        metrics: vec![Metric {
            name: "point_read".into(),
            system: "sqlite".into(),
            unit: "nanos".into(),
            p50: Some(123_456.789_012_345_6),
            p99: Some(0.1 + 0.2),
            p999: None,
            mean: Some(f64::MAX),
            samples: 30_000,
            runs: vec![1.0 / 3.0, f64::MIN_POSITIVE, 2.5],
        }],
        notes: vec!["a note".into()],
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_record_is_read_back_as_written() {
    let folder = Folder::new("round-trip");
    let written = record();
    let path = written.write(&folder.0.join("results/baseline")).unwrap();
    let read = RunRecord::read(&path).unwrap();
    assert_eq!(read, written);
    let bits =
        |r: &RunRecord| -> Vec<u64> { r.metrics[0].runs.iter().map(|n| n.to_bits()).collect() };
    assert_eq!(bits(&read), bits(&written));
}

#[test]
fn an_unknown_field_is_refused_at_every_level() {
    let folder = Folder::new("unknown");
    let path = record().write(&folder.0).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    for before in [
        "\"run\"",
        "\"label\"",
        "\"model\"",
        "\"p50_us\"",
        "\"version\"",
        "\"rows\"",
        "\"unit\"",
    ] {
        let changed = text.replacen(before, &format!("\"extra\": 1, {before}"), 1);
        assert_ne!(changed, text, "{before}");
        fs::write(&path, changed).unwrap();
        let result = RunRecord::read(&path);
        assert!(matches!(result, Err(Error::Corrupt { .. })), "{before}");
    }
    fs::write(&path, &text[..text.len() / 2]).unwrap();
    let result = RunRecord::read(&path);
    assert!(matches!(result, Err(Error::Corrupt { .. })), "cut");
    fs::remove_file(&path).unwrap();
    assert!(matches!(RunRecord::read(&path), Err(Error::Io { .. })));
}

#[test]
fn a_number_that_is_not_finite_is_refused_and_nothing_is_written() {
    type Change = fn(&mut RunRecord, f64);
    let places: [(&str, Change); 8] = [
        ("p50", |r, n| r.metrics[0].p50 = Some(n)),
        ("p99", |r, n| r.metrics[0].p99 = Some(n)),
        ("p999", |r, n| r.metrics[0].p999 = Some(n)),
        ("mean", |r, n| r.metrics[0].mean = Some(n)),
        ("runs", |r, n| r.metrics[0].runs.push(n)),
        ("fio p50", |r, n| r.machine.fio.as_mut().unwrap().p50_us = n),
        ("fio p99", |r, n| r.machine.fio.as_mut().unwrap().p99_us = n),
        ("fio p999", |r, n| {
            r.machine.fio.as_mut().unwrap().p999_us = n
        }),
    ];
    let folder = Folder::new("nan");
    for (place, change) in places {
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut record = record();
            change(&mut record, number);
            let result = record.write(&folder.0.join("out"));
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{place} {number}"
            );
        }
    }
    assert!(!folder.0.join("out").exists());
}

#[test]
fn writes_of_one_day_are_numbered_and_nothing_is_replaced() {
    let folder = Folder::new("numbers");
    let dir = folder.0.join("baseline");
    let mut record = record();
    let first = record.write(&dir).unwrap();
    assert_eq!(first, dir.join("2026-12-24-1.json"));
    record.seed = 2;
    let second = record.write(&dir).unwrap();
    assert_eq!(second, dir.join("2026-12-24-2.json"));
    assert_eq!(RunRecord::read(&first).unwrap().seed, u64::MAX);
    assert_eq!(RunRecord::read(&second).unwrap().seed, 2);

    fs::write(dir.join("2026-12-24-3.json"), "not ours").unwrap();
    let third = record.write(&dir).unwrap();
    assert_eq!(third, dir.join("2026-12-24-4.json"));
    assert_eq!(
        fs::read_to_string(dir.join("2026-12-24-3.json")).unwrap(),
        "not ours"
    );

    record.started_utc = "2026-12-25T00:00:00Z".into();
    assert_eq!(record.write(&dir).unwrap(), dir.join("2026-12-25-1.json"));
    // No temporary file stays behind.
    assert!(names(&dir).iter().all(|n| n.ends_with(".json")), "{dir:?}");
}

#[test]
fn a_start_time_that_is_no_date_names_no_file() {
    let folder = Folder::new("date");
    for started in ["", "today", "../../escape", "2026/12/24T00:00:00Z"] {
        let mut record = record();
        record.started_utc = started.into();
        let result = record.write(&folder.0);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{started}"
        );
    }
    assert_eq!(names(&folder.0), Vec::<String>::new());
}

#[test]
fn a_tree_is_dirty_with_a_change_that_no_commit_holds() {
    let repo = Folder::repository("dirty");
    // A folder that a run has not made yet.
    let out = repo.0.join("lab/results/baseline");
    let commit = repo.git(&["rev-parse", "HEAD"]);
    let dirty = || {
        let state = git_state(&out).unwrap();
        assert_eq!(state.commit, commit);
        state.dirty
    };
    assert!(!dirty(), "clean");

    repo.write("lab/results/baseline/2026-12-24-1.json", "{}");
    assert!(!dirty(), "an untracked result");
    repo.write("ignored.txt", "x");
    assert!(!dirty(), "an ignored file");

    for untracked in ["new.txt", "lab/other.txt", "lab/resultsmore/x", "a b.txt"] {
        repo.write(untracked, "x");
        assert!(dirty(), "{untracked}");
        repo.remove(untracked);
        assert!(!dirty(), "without {untracked}");
    }
    for tracked in ["tracked.txt", "lab/results/README.md", ".gitignore"] {
        repo.write(tracked, "changed\nignored.txt\n");
        assert!(dirty(), "changed {tracked}");
        repo.git(&["add", tracked]);
        assert!(dirty(), "staged {tracked}");
        repo.git(&["reset", "--quiet", "--hard"]);
        assert!(!dirty(), "restored {tracked}");
    }
    repo.remove("tracked.txt");
    assert!(dirty(), "a deleted file");
    repo.git(&["reset", "--quiet", "--hard"]);
    repo.git(&["mv", "tracked.txt", "lab/results/moved.txt"]);
    assert!(dirty(), "a moved file");
}

#[test]
fn a_record_starts_with_the_commit_of_its_results_folder() {
    let repo = Folder::repository("start");
    let args = RunArgs {
        seed: 7,
        runs: 3,
        rehearsal: true,
        out_dir: repo.0.join("lab/results"),
        machine: machine(),
        ..RunArgs::default()
    };
    let record = RunRecord::start("baseline", &args).unwrap();
    assert_eq!(record.run, "baseline");
    assert_eq!(record.commit, repo.git(&["rev-parse", "HEAD"]));
    assert!(!record.dirty);
    assert_eq!(record.seed, 7);
    assert_eq!(record.machine, machine());
    assert_eq!(record.settings[REHEARSAL], "true");
    assert_eq!(record.started_utc.len(), 20, "{}", record.started_utc);

    repo.write("new.txt", "x");
    let record = RunRecord::start("baseline", &args).unwrap();
    assert!(record.dirty);
}

#[test]
fn without_a_repository_with_a_commit_there_is_no_record() {
    let folder = Folder::new("no-repo");
    let result = git_state(&folder.0);
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
    folder.git(&["init", "--quiet"]);
    let result = git_state(&folder.0);
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
}

#[test]
fn a_record_with_nothing_against_it_has_no_gate_problem() {
    assert_eq!(record().gate_problems(), Vec::<String>::new());
    let mut record = record();
    record.machine.turbo = None;
    record.machine.smt = false;
    record.machine.swap_bytes = 0;
    assert_eq!(record.gate_problems(), Vec::<String>::new());
}

#[track_caller]
fn one_problem(change: impl FnOnce(&mut RunRecord), holds: &str) {
    let mut record = record();
    change(&mut record);
    let problems = record.gate_problems();
    assert_eq!(problems.len(), 1, "{holds}: {problems:?}");
    assert!(problems[0].contains(holds), "{holds}: {problems:?}");
}

#[test]
fn each_gate_problem_alone_is_named() {
    one_problem(|r| r.dirty = true, "no commit holds");
    one_problem(
        |r| r.metrics[0].runs.truncate(2),
        "fewer than 3 full runs in: point_read of sqlite",
    );
    one_problem(
        |r| r.machine.virtualised = "kvm".into(),
        "virtual machine: kvm",
    );
    one_problem(
        |r| {
            r.settings.insert(REHEARSAL.into(), "true".into());
        },
        "a rehearsal",
    );
    one_problem(
        |r| {
            r.settings.remove(REHEARSAL);
        },
        "does not say",
    );
}

#[test]
fn each_missing_machine_fact_alone_is_named() {
    type Change = fn(&mut Machine);
    let facts: [(&str, Change); 18] = [
        ("label", |m| m.label.clear()),
        ("cpu_model", |m| m.cpu_model.clear()),
        ("sockets", |m| m.sockets = 0),
        ("cores", |m| m.cores = 0),
        ("threads", |m| m.threads = 0),
        ("simd", |m| m.simd.clear()),
        ("ram_bytes", |m| m.ram_bytes = 0),
        ("kernel", |m| m.kernel.clear()),
        ("distro", |m| m.distro.clear()),
        ("virtualised", |m| m.virtualised.clear()),
        ("governor", |m| m.governor.clear()),
        ("drives", |m| m.drives.clear()),
        ("drives", |m| m.drives[0].model.clear()),
        ("drives", |m| m.drives[0].bytes = 0),
        ("drives", |m| m.drives[0].scheduler.clear()),
        ("filesystem", |m| m.filesystem.clear()),
        ("mount_options", |m| m.mount_options.clear()),
        ("fio", |m| m.fio = None),
    ];
    for (fact, change) in facts {
        one_problem(
            |r| change(&mut r.machine),
            &format!("missing machine facts: {fact}"),
        );
    }
}
