//! The rules of contracts A8 on stops and findings: a finished part is never measured again,
//! nothing is reused under another commit, machine, seed, scale or setting, and no start goes
//! past a finding.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::Error;
use bench::progress::{Progress, each_part};
use bench::record::{Drive, Fio, Machine};
use bench::runs::RunArgs;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A repository with one commit, and a work folder beside it. Removed when dropped.
struct Lab {
    top: PathBuf,
    args: RunArgs,
    /// How often any part was measured, which also goes into each value.
    measured: u64,
}

impl Lab {
    fn new(name: &str) -> Lab {
        let top =
            std::env::temp_dir().join(format!("bench-progress-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("repo")).unwrap();
        let drive = |name: &str, bytes| Drive {
            name: name.into(),
            model: "a drive".into(),
            bytes,
            scheduler: "none".into(),
        };
        let args = RunArgs {
            seed: 1,
            runs: 3,
            work_dir: top.join("work"),
            datasets_dir: top.join("datasets"),
            out_dir: top.join("repo/lab/results"),
            postgres_bin: top.join("pg"),
            machine: Machine {
                label: "test-1".into(),
                kernel: "6.8".into(),
                drives: vec![drive("nvme0n1", 1_000), drive("nvme1n1", 2_000)],
                fio: Some(Fio {
                    p50_us: 80.0,
                    ..Fio::default()
                }),
                ..Machine::default()
            },
            ..RunArgs::default()
        };
        let lab = Lab {
            top,
            args,
            measured: 0,
        };
        lab.git(&["init", "--quiet"]);
        lab.write("tracked.txt", "one\n");
        lab.write(".gitignore", "/lab/machine/\n");
        lab.commit();
        lab
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.top.join("repo").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(self.top.join("repo"))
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
    }

    fn commit(&self) {
        self.git(&["add", "."]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", "a commit"]);
    }

    /// Runs the parts `a`, `b` and `c` of `run`, failing on `fail`. Returns the values and the
    /// parts that were measured now.
    fn measure_run(
        &mut self,
        run: &str,
        fail: Option<&str>,
    ) -> (base::Result<Vec<(String, u64)>>, Vec<String>) {
        let mut now = Vec::new();
        let parts = ["a", "b", "c"].map(str::to_owned);
        let values = each_part(&self.args, run, &parts, &mut |part| {
            now.push(part.to_owned());
            if fail == Some(part) {
                return Err(Error::Cancelled);
            }
            self.measured += 1;
            Ok((part.to_owned(), self.measured))
        });
        (values, now)
    }

    fn measure(&mut self) -> (base::Result<Vec<(String, u64)>>, Vec<String>) {
        self.measure_run("baseline", None)
    }

    /// The names of the parts measured by a start that must succeed.
    #[track_caller]
    fn measured_now(&mut self) -> Vec<String> {
        let (values, now) = self.measure();
        values.unwrap();
        now
    }

    fn state_files(&self, run: &str) -> Vec<PathBuf> {
        let dir = self.args.work_dir.join("progress").join(run);
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        files
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

const ALL: [&str; 3] = ["a", "b", "c"];
const NONE: [&str; 0] = [];

#[test]
fn a_stop_after_part_2_of_3_measures_only_part_3() {
    let mut lab = Lab::new("stop");
    let (result, now) = lab.measure_run("baseline", Some("c"));
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert_eq!(now, ALL);

    let (values, now) = lab.measure();
    assert_eq!(now, ["c"]);
    let expected = [("a", 1), ("b", 2), ("c", 3)].map(|(p, n)| (p.to_owned(), n));
    assert_eq!(values.unwrap(), expected);

    // A finished run is not measured again either.
    let (values, now) = lab.measure();
    assert_eq!(now, NONE);
    assert_eq!(values.unwrap(), expected);
}

#[test]
fn another_commit_machine_seed_scale_or_setting_reuses_nothing() {
    let mut lab = Lab::new("other");
    assert_eq!(lab.measured_now(), ALL);
    let original = lab.args.clone();

    type Change = fn(&mut RunArgs);
    let changes: [(&str, Change); 11] = [
        ("seed", |a| a.seed = 2),
        ("scale", |a| a.scale = Some(10)),
        ("runs", |a| a.runs = 4),
        ("rehearsal", |a| a.rehearsal = true),
        ("datasets_dir", |a| a.datasets_dir.push("other")),
        ("postgres_bin", |a| a.postgres_bin.push("other")),
        ("kernel", |a| a.machine.kernel = "6.9".into()),
        ("governor", |a| a.machine.governor = "powersave".into()),
        ("turbo", |a| a.machine.turbo = Some(false)),
        ("drive", |a| a.machine.drives[0].bytes += 1),
        ("label", |a| a.machine.label = "test-2".into()),
    ];
    for (what, change) in changes {
        lab.args = original.clone();
        change(&mut lab.args);
        assert_eq!(lab.measured_now(), ALL, "another {what}");
        assert_eq!(lab.measured_now(), NONE, "the same {what} again");
    }
    lab.args = original.clone();
    assert_eq!(lab.measured_now(), NONE, "the first parts are kept");

    let (values, now) = lab.measure_run("gate1", None);
    values.unwrap();
    assert_eq!(now, ALL, "another run");

    lab.commit();
    assert_eq!(lab.measured_now(), ALL, "another commit");
}

/// The same machine after a restart: the drive measured again, the drives named the other way.
#[test]
fn a_new_fio_reading_and_new_drive_names_are_the_same_machine() {
    let mut lab = Lab::new("same");
    assert_eq!(lab.measured_now(), ALL);
    lab.args.machine.fio = None;
    lab.args.machine.drives[0].name = "nvme1n1".into();
    lab.args.machine.drives[1].name = "nvme0n1".into();
    lab.args.machine.drives.reverse();
    assert_eq!(lab.measured_now(), NONE);
}

#[test]
fn a_dirty_tree_saves_nothing_and_reuses_nothing() {
    let mut lab = Lab::new("dirty");
    lab.write("new.txt", "x");
    assert_eq!(lab.measured_now(), ALL);
    assert_eq!(lab.measured_now(), ALL, "dirty again");
    assert!(!lab.args.work_dir.join("progress/baseline").exists());

    fs::remove_file(lab.top.join("repo/new.txt")).unwrap();
    let (clean, now) = lab.measure();
    assert_eq!(now, ALL, "nothing from the dirty tree is used");
    let clean = clean.unwrap();

    lab.write("tracked.txt", "two\n");
    assert_eq!(lab.measured_now(), ALL, "dirty reuses nothing");
    lab.write("tracked.txt", "one\n");
    let (values, now) = lab.measure();
    assert_eq!(now, NONE);
    assert_eq!(values.unwrap(), clean);
}

#[test]
fn a_cut_state_file_is_an_error() {
    let mut lab = Lab::new("cut");
    assert_eq!(lab.measured_now(), ALL);
    let file = lab.state_files("baseline").remove(0);
    let whole = fs::read(&file).unwrap();
    for length in [whole.len() - 1, whole.len() / 2, 1, 0] {
        fs::write(&file, &whole[..length]).unwrap();
        let (result, _) = lab.measure();
        assert!(
            matches!(result, Err(Error::Corrupt { .. })),
            "cut to {length}: {result:?}"
        );
    }
    fs::write(&file, &whole).unwrap();
    assert_eq!(lab.measured_now(), NONE);

    // The state of one part under the name of another is not taken for it.
    let other = lab.state_files("baseline").remove(1);
    fs::write(&file, fs::read(other).unwrap()).unwrap();
    let (result, _) = lab.measure();
    assert!(matches!(result, Err(Error::Corrupt { .. })), "{result:?}");
}

fn is_a_finding<T: std::fmt::Debug>(result: &base::Result<T>) -> bool {
    matches!(result, Err(Error::InvalidArgument(why)) if why.contains("finding"))
}

#[test]
fn after_a_finding_no_start_goes_on() {
    let mut lab = Lab::new("finding");
    Progress::check(&lab.args).unwrap();
    let (result, _) = lab.measure_run("baseline", Some("b"));
    assert!(result.is_err());
    Progress::finding(&lab.args, "baseline", "a commit was lost").unwrap();
    Progress::finding(&lab.args, "baseline", "and a second one").unwrap();

    let blocked = |lab: &mut Lab, run: &str, what: &str| {
        let (result, now) = lab.measure_run(run, None);
        assert!(is_a_finding(&result), "{what}: {result:?}");
        assert_eq!(now, NONE, "{what}");
        assert!(is_a_finding(&Progress::check(&lab.args)), "{what}");
    };
    blocked(&mut lab, "baseline", "the same start");
    blocked(&mut lab, "gate1", "another run");
    lab.args.seed = 2;
    blocked(&mut lab, "baseline", "another seed");
    lab.args.machine.kernel = "6.9".into();
    blocked(&mut lab, "baseline", "another machine");
    lab.write("new.txt", "x");
    blocked(&mut lab, "baseline", "a dirty tree");

    // Only a new commit clears it.
    lab.commit();
    Progress::check(&lab.args).unwrap();
    assert_eq!(lab.measured_now(), ALL);
}

#[test]
fn a_finding_inside_a_part_ends_the_run() {
    for (at, expected) in [("a", &["a"][..]), ("c", &ALL[..])] {
        let lab = Lab::new(&format!("inside-{at}"));
        let mut now = Vec::new();
        let parts = ALL.map(str::to_owned);
        let result = each_part(&lab.args, "baseline", &parts, &mut |part| {
            now.push(part.to_owned());
            if part == at {
                Progress::finding(&lab.args, "baseline", "a wrong answer")?;
            }
            Ok(())
        });
        assert!(is_a_finding(&result), "{at}: {result:?}");
        assert_eq!(now, expected, "{at}");
    }
}

#[test]
fn the_notes_name_every_stop() {
    let mut lab = Lab::new("notes");
    let (result, _) = lab.measure_run("baseline", Some("c"));
    assert!(result.is_err());
    let (result, _) = lab.measure_run("baseline", Some("c"));
    assert!(result.is_err());
    assert_eq!(lab.measured_now(), ["c"]);
    assert_eq!(
        Progress::stops(&lab.args, "baseline").unwrap(),
        [
            "part `a` was taken from saved progress",
            "part `b` was taken from saved progress",
            "part `c` was begun 3 times: it was stopped",
        ]
    );

    lab.args.seed = 2;
    assert_eq!(lab.measured_now(), ALL);
    let notes = Progress::stops(&lab.args, "baseline").unwrap();
    assert_eq!(notes, Vec::<String>::new(), "a start without a stop");
    let notes = Progress::stops(&lab.args, "gate1").unwrap();
    assert_eq!(notes, Vec::<String>::new(), "a run never started");
}

#[test]
fn a_value_that_json_cannot_hold_is_not_saved() {
    let lab = Lab::new("nan");
    let part = ["p".to_owned()];
    let result = each_part(&lab.args, "baseline", &part, &mut |_| Ok(f64::NAN));
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );
    let result = each_part(&lab.args, "baseline", &part, &mut |_| Ok(1.5_f64));
    assert_eq!(result.unwrap(), [1.5]);
}

/// A value that JSON writes as null is still a finished part.
#[test]
fn an_empty_value_is_saved_too() {
    let lab = Lab::new("none");
    let part = ["p".to_owned()];
    let mut calls = 0;
    for _ in 0..2 {
        let result = each_part(&lab.args, "baseline", &part, &mut |_| {
            calls += 1;
            Ok(None::<u64>)
        });
        assert_eq!(result.unwrap(), [None]);
    }
    assert_eq!(calls, 1);
}

#[test]
fn names_that_would_mix_up_saved_parts_are_refused() {
    let lab = Lab::new("names");
    let run = |name: &str, parts: &[&str]| {
        let parts: Vec<String> = parts.iter().map(|p| (*p).to_owned()).collect();
        each_part(&lab.args, name, &parts, &mut |_| Ok(0_u8))
    };
    for name in ["", "findings", "Gate", "a/b", ".."] {
        let result = run(name, &["a"]);
        assert!(matches!(result, Err(Error::InvalidArgument(_))), "{name}");
        let result = Progress::finding(&lab.args, name, "x");
        assert!(matches!(result, Err(Error::InvalidArgument(_))), "{name}");
    }
    let result = run("baseline", &["a", "b", "a"]);
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
    // Part names are free: they are never used as file names.
    assert_eq!(run("baseline", &["../x", "a b/c", ""]).unwrap(), [0, 0, 0]);
}

fn bench(lab: &Lab, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bench"))
        .args(args)
        .current_dir(lab.top.join("repo"))
        .output()
        .unwrap()
}

#[track_caller]
fn exits(lab: &Lab, args: &[&str], code: i32, says: &str) {
    let output = bench(lab, args);
    assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(said.contains(says), "{args:?}: {says}: {said}");
}

#[test]
fn the_program_lists_runs_and_starts_none_past_a_finding() {
    let mut lab = Lab::new("program");
    let listed = bench(&lab, &["list"]);
    assert!(listed.status.success());
    let listed = String::from_utf8(listed.stdout).unwrap();
    assert!(listed.starts_with("baseline "), "{listed}");

    exits(&lab, &["run", "nope"], 2, "no run `nope`");
    exits(&lab, &["run"], 2, "Usage");
    exits(&lab, &["judge", "baseline", "x.json"], 2, "no gate");
    exits(
        &lab,
        &["run", "baseline"],
        1,
        "this-machine.toml is missing",
    );
    let work = lab.args.work_dir.display();
    lab.write(
        "lab/machine/this-machine.toml",
        &format!("label = 'x'\nwork_dir = '{work}'\ndatasets_dir = 'd'\npostgres_bin = 'p'\n"),
    );
    exits(&lab, &["run", "baseline"], 1, "facts.json");
    lab.write("lab/machine/facts.json", "{\"label\": \"test-1\"}");
    exits(&lab, &["run", "baseline"], 1, "missing field");
    let facts = serde_json::to_string(&lab.args.machine).unwrap();
    lab.write("lab/machine/facts.json", &facts);
    // Everything is there, and without the rivals there is nothing to measure.
    #[cfg(not(feature = "rivals"))]
    exits(&lab, &["run", "baseline"], 1, "bench feature rivals");

    Progress::finding(&lab.args, "baseline", "a killed server").unwrap();
    exits(&lab, &["run", "baseline"], 1, "a finding is recorded");

    // A file that is no result file.
    lab.args.seed = 1;
    exits(&lab, &["report", "tracked.txt"], 1, "corrupt result file");
    exits(
        &lab,
        &["compare", "tracked.txt", "tracked.txt"],
        1,
        "corrupt",
    );
}
