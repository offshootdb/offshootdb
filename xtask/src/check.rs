//! `cargo xtask check`, the one check a slice, a pull request and the nightly run share. Every
//! step runs even after a failure, and the last line says how it went.
//!
//! The nightly run's slow tests, Miri and AddressSanitizer are here too, as they read the same
//! crate lists.

use crate::cargo_out::{self, TestLog};
use crate::{
    Crate, Outcome, Stop, TEST_KNOBS, Workspace, add_features, cannot_run, cargo, fuzz, git, linux,
    name, require, run_status, sim, verdict,
};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

/// Seeds of the ordinary test step, and of a named crash suite (contracts A5).
const TEST_SEEDS: &str = "25";
const SIM_SEEDS: &str = "200";
const LOCKS: [&str; 2] = ["Cargo.lock", "fuzz/Cargo.lock"];
const DENY_INSTALL: &str = "cargo install --locked cargo-deny --version 0.22.3";
const RUSTUP_INSTALL: &str = "rustup component add rustfmt clippy";

#[derive(clap::Args)]
pub struct Args {
    /// Crates to check
    #[arg(
        value_name = "CRATE",
        required_unless_present = "all",
        conflicts_with = "all"
    )]
    crates: Vec<String>,
    /// Fuzz targets to run shortly, through the crates' tests/fuzz_quick.rs
    #[arg(long, value_delimiter = ',', value_name = "TARGET")]
    fuzz: Vec<String>,
    /// Crash suites to run with 200 seeds
    #[arg(long, value_delimiter = ',', value_name = "SUITE")]
    sim: Vec<String>,
    /// More features, as `crate/feature` or as a feature of the named crates
    #[arg(long, value_delimiter = ',', value_name = "FEATURE")]
    features: Vec<String>,
    /// Every crate, crash suite and fuzz target
    #[arg(long)]
    all: bool,
}

/// What one run of the check covers, worked out before anything runs.
struct Scope<'a> {
    crates: Vec<&'a Crate>,
    fuzz: Vec<(String, &'a Crate)>,
    not_wired: Vec<String>,
    sim: Vec<(String, &'a Crate)>,
    extra_features: Vec<String>,
}

impl Scope<'_> {
    fn features(&self, krate: &Crate) -> Vec<String> {
        let prefix = format!("{}/", krate.name);
        let mut features = krate.check_features();
        features.extend(
            self.extra_features
                .iter()
                .filter(|f| f.starts_with(&prefix))
                .cloned(),
        );
        features.sort();
        features.dedup();
        features
    }
}

/// Everything named on the command line must exist: nothing named is ever skipped.
fn scope<'a>(ws: &'a Workspace, args: &Args) -> Result<Scope<'a>, Stop> {
    for name in &args.crates {
        ws.get(name)?;
    }
    let crates: Vec<&Crate> = ws
        .crates
        .iter()
        .filter(|c| args.all || args.crates.contains(&c.name))
        .collect();

    let targets = fuzz::targets(&ws.root)?;
    let mut wanted = args.fuzz.clone();
    let mut not_wired = Vec::new();
    for name in &args.fuzz {
        fuzz::check_target(&targets, name)?;
        if fuzz::quick_crates(ws, name).is_empty() {
            return Err(Stop(format!(
                "fuzz target {name} is not wired: no crates/*/tests/fuzz_quick.rs names it"
            )));
        }
    }
    if args.all {
        for target in &targets {
            if fuzz::quick_crates(ws, target).is_empty() {
                not_wired.push(target.clone());
            } else {
                wanted.push(target.clone());
            }
        }
    }
    wanted.sort();
    wanted.dedup();
    let fuzz = wanted
        .iter()
        .flat_map(|t| {
            fuzz::quick_crates(ws, t)
                .into_iter()
                .map(move |c| (t.clone(), c))
        })
        .collect();

    let mut suites = Vec::new();
    for name in &args.sim {
        let krate = sim::find(ws, name)?;
        suites.push((name.clone(), krate));
    }
    if args.all {
        suites = sim::all(ws);
    }

    let mut extra_features = Vec::new();
    for feature in &args.features {
        match feature.split_once('/') {
            Some((name, short)) => {
                let krate = crates.iter().find(|c| c.name == name);
                if !krate.is_some_and(|c| c.declared.iter().any(|d| d == short)) {
                    return Err(Stop(format!("no feature {feature} among the named crates")));
                }
                extra_features.push(feature.clone());
            }
            None => {
                let owners: Vec<&&Crate> = crates
                    .iter()
                    .filter(|c| c.declared.iter().any(|d| d == feature))
                    .collect();
                if owners.is_empty() {
                    return Err(Stop(format!("no named crate has a feature {feature}")));
                }
                extra_features.extend(owners.iter().map(|c| format!("{}/{feature}", c.name)));
            }
        }
    }

    Ok(Scope {
        crates,
        fuzz,
        not_wired,
        sim: suites,
        extra_features,
    })
}

/// Why cargo-deny has to run, or `None` when neither lock file moved.
fn licence_reason(root: &Path, all: bool) -> Option<&'static str> {
    if all {
        return Some("--all");
    }
    let Some(base) = git(root, &["merge-base", "HEAD", "origin/main"]) else {
        return Some("there is no merge base with origin/main");
    };
    let diff = git(
        root,
        &[&["diff", "--name-only", &base, "--"], &LOCKS[..]].concat(),
    );
    if diff.is_none_or(|d| !d.is_empty()) {
        return Some("a lock file differs from the merge base with origin/main");
    }
    let status = git(
        root,
        &[
            &["status", "--porcelain", "--untracked-files=all", "--"],
            &LOCKS[..],
        ]
        .concat(),
    );
    if status.is_none_or(|s| !s.is_empty()) {
        return Some("a lock file is not committed");
    }
    None
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    let ws = Workspace::load(root)?;
    let scope = scope(&ws, args)?;
    let licences = licence_reason(root, args.all);
    require("cargo", &["fmt", "--version"], RUSTUP_INSTALL)?;
    require("cargo", &["clippy", "--version"], RUSTUP_INSTALL)?;
    if licences.is_some() {
        require("cargo", &["deny", "--version"], DENY_INSTALL)?;
    }
    let mut report = Report::default();

    let mut format = cargo(root);
    format.args(["fmt", "--all", "--check"]);
    report.command("format", format)?;

    let since = report.start("names", "xtask name");
    let found = name::find(root)?;
    name::print(&found);
    report.record("names", found.is_empty(), since);

    match licences {
        Some(why) => {
            println!("\ncargo-deny runs because {why}");
            let mut deny = cargo(root);
            deny.args(["deny", "check"]);
            report.command("licences", deny)?;
            if root.join("fuzz/Cargo.toml").is_file() {
                let mut deny = cargo(root);
                deny.args(["deny", "--manifest-path", "fuzz/Cargo.toml", "check"]);
                report.command("licences fuzz", deny)?;
            }
        }
        None => report
            .skipped
            .push("licences: Cargo.lock and fuzz/Cargo.lock match origin/main".into()),
    }

    let mut clippy = cargo(root);
    clippy.arg("clippy");
    let mut features = Vec::new();
    for krate in &scope.crates {
        features.extend(scope.features(krate));
        if !args.all {
            clippy.args(["-p", &krate.name]);
        }
    }
    if args.all {
        clippy.arg("--workspace");
    }
    clippy.arg("--all-targets");
    add_features(&mut clippy, &features);
    clippy.args(["--", "-D", "warnings"]);
    report.command("clippy", clippy)?;

    // Per crate: tests that ran, and whether every test step of the crate passed.
    let mut ran = vec![(0u64, true); scope.crates.len()];
    for (krate, count) in scope.crates.iter().zip(&mut ran) {
        let mut test = test_command(root, krate, &scope.features(krate));
        test.arg("--no-fail-fast");
        let (ok, log) = report.test(&format!("test {}", krate.name), &krate.name, test, false)?;
        *count = (log.ran(), ok);
    }
    for (krate, count) in scope.crates.iter().zip(&mut ran) {
        for file in krate.tests("loom_") {
            let mut test = test_command(root, krate, &scope.features(krate));
            test.args(["--release", "--test", &file, "--target-dir"])
                .arg(target_dir(root, "loom"));
            add_loom_cfg(&mut test);
            let step = format!("loom {} {file}", krate.name);
            let (ok, log) = report.test(&step, &krate.name, test, true)?;
            *count = (count.0 + log.ran(), count.1 && ok);
        }
    }
    for (krate, (ran, ok)) in scope.crates.iter().zip(ran) {
        // A crate whose tests all vanished must not pass quietly.
        if ok && ran == 0 && !krate.tests("").is_empty() {
            let step = format!("tests of {} (it has test files, none ran)", krate.name);
            report.steps.push((step, false, 0.0));
        }
    }

    for (target, krate) in &scope.fuzz {
        let mut test = test_command(root, krate, &scope.features(krate));
        test.args(["--test", "fuzz_quick", "--", "--exact", target]);
        report.test(&format!("fuzz {target}"), &krate.name, test, true)?;
    }
    for (suite, krate) in &scope.sim {
        let mut test = test_command(root, krate, &scope.features(krate));
        test.env("TEST_SEEDS", SIM_SEEDS)
            .args(["--test", &format!("crash_{suite}")]);
        report.test(&format!("sim {suite}"), &krate.name, test, true)?;
    }

    for target in scope.not_wired {
        report.skipped.push(format!(
            "fuzz {target}: not wired, no crates/*/tests/fuzz_quick.rs names it"
        ));
    }
    Ok(report.finish("CHECK"))
}

/// `cargo test` for one crate, with the features given and 25 seeds, whatever the shell says.
pub fn test_command(root: &Path, krate: &Crate, features: &[String]) -> Command {
    let mut command = cargo(root);
    command.args(["test", "-p", &krate.name]);
    add_features(&mut command, features);
    for knob in TEST_KNOBS {
        command.env_remove(knob);
    }
    command.env("TEST_SEEDS", TEST_SEEDS);
    command
}

/// `target/<sub>`, or below `CARGO_TARGET_DIR` when that is set.
fn target_dir(root: &Path, sub: &str) -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => PathBuf::from(dir).join(sub),
        None => root.join("target").join(sub),
    }
}

/// Adds `--cfg loom` to whatever flags the shell already gives the compiler.
fn add_loom_cfg(command: &mut Command) {
    if let Ok(flags) = std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        let mut flags: Vec<&str> = flags.split('\u{1f}').filter(|f| !f.is_empty()).collect();
        flags.extend(["--cfg", "loom"]);
        command.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
    } else {
        let flags = std::env::var("RUSTFLAGS").unwrap_or_default();
        command.env("RUSTFLAGS", format!("{flags} --cfg loom").trim());
    }
}

/// The command as a person would type it, with the variables it sets.
fn shown(command: &Command) -> String {
    let variables = command.get_envs().filter_map(|(key, value)| {
        let value = value?.to_string_lossy();
        let quote = if value.contains(' ') { "'" } else { "" };
        Some(format!("{}={quote}{value}{quote}", key.to_string_lossy()))
    });
    let words = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(OsStr::to_string_lossy)
        .map(String::from);
    variables.chain(words).collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Report {
    /// Name, passed, seconds.
    steps: Vec<(String, bool, f64)>,
    skipped: Vec<String>,
    ignored: BTreeSet<String>,
    failed_tests: BTreeSet<String>,
}

impl Report {
    fn start(&self, name: &str, command: &str) -> Instant {
        println!("\n== {name}: {command}");
        Instant::now()
    }

    fn record(&mut self, name: &str, ok: bool, since: Instant) {
        self.steps
            .push((name.to_owned(), ok, since.elapsed().as_secs_f64()));
    }

    /// A step that is one command, judged by its exit status.
    fn command(&mut self, name: &str, mut command: Command) -> Result<(), Stop> {
        let since = self.start(name, &shown(&command));
        let ok = run_status(&mut command)?.success();
        self.record(name, ok, since);
        Ok(())
    }

    /// A `cargo test` step. With `needs_tests`, finding no test at all is a failure.
    fn test(
        &mut self,
        name: &str,
        of: &str,
        mut command: Command,
        needs_tests: bool,
    ) -> Result<(bool, TestLog), Stop> {
        command.stdin(Stdio::null());
        let since = self.start(name, &shown(&command));
        let mut log = TestLog::default();
        let status =
            cargo_out::run(&mut command, &mut log).map_err(|e| cannot_run(&command, &e))?;
        let mut ok = status.success();
        if ok && needs_tests && log.found() == 0 {
            println!("{name}: no test ran");
            ok = false;
        }
        for (test, reason) in &log.skipped {
            let reason = reason.as_deref().unwrap_or("no reason given");
            self.ignored.insert(format!("{of}: {test} ({reason})"));
        }
        for test in &log.failures {
            self.failed_tests.insert(format!("{of}: {test}"));
        }
        let shown_name = if log.compile_error {
            format!("{name} (did not compile)")
        } else {
            name.to_owned()
        };
        self.record(&shown_name, ok, since);
        Ok((ok, log))
    }

    /// Prints the summary. The last line is `<what> PASSED` or `<what> FAILED: <steps>`.
    fn finish(self, what: &str) -> std::process::ExitCode {
        println!("\n== steps");
        for (name, ok, seconds) in &self.steps {
            let mark = if *ok { "ok    " } else { "FAILED" };
            println!("{mark} {seconds:7.1}s  {name}");
        }
        print_list("skipped", &self.skipped);
        print_list("ignored tests", &self.ignored);
        print_list("failed tests", &self.failed_tests);
        let failed: Vec<&str> = self
            .steps
            .iter()
            .filter(|(_, ok, _)| !ok)
            .map(|(name, _, _)| name.as_str())
            .collect();
        if failed.is_empty() {
            println!("{what} PASSED");
        } else {
            println!("{what} FAILED: {}", failed.join(", "));
        }
        verdict(failed.is_empty())
    }
}

fn print_list<'a>(title: &str, lines: impl IntoIterator<Item = &'a String>) {
    let lines: Vec<&String> = lines.into_iter().collect();
    if lines.is_empty() {
        println!("{title}: none");
        return;
    }
    println!("{title} ({}):", lines.len());
    for line in lines {
        println!("  {line}");
    }
}

/// The ignored tests of every crate. On Linux only, where the tests marked "linux only" are not
/// ignored and so are not mistaken for slow ones.
pub fn slow(root: &Path) -> Outcome {
    if !cfg!(target_os = "linux") {
        let inner = ["cargo", "xtask", "nightly", "slow"].map(str::to_owned);
        return linux::forward(root, &inner);
    }
    let ws = Workspace::load(root)?;
    let mut report = Report::default();
    for krate in &ws.crates {
        let mut test = test_command(root, krate, &krate.check_features());
        test.args(["--no-fail-fast", "--", "--ignored"]);
        report.test(&format!("slow {}", krate.name), &krate.name, test, false)?;
    }
    Ok(report.finish("SLOW TESTS"))
}

/// The tests matched by each crate's `miri` list, under Miri.
pub fn miri(root: &Path) -> Outcome {
    let ws = Workspace::load(root)?;
    let channel = fuzz::require_nightly(root)?;
    require(
        "rustup",
        &["run", &channel, "cargo", "miri", "--version"],
        &format!("rustup component add --toolchain {channel} miri rust-src"),
    )?;
    let mut report = Report::default();
    for krate in &ws.crates {
        for filter in &krate.miri {
            let mut test = fuzz::nightly_cargo(root, &channel);
            test.args(["miri", "test", "-p", &krate.name]);
            add_features(&mut test, &krate.check_features());
            test.args(["--", filter]);
            let step = format!("miri {} {filter}", krate.name);
            report.test(&step, &krate.name, test, true)?;
        }
    }
    if report.steps.is_empty() {
        report.skipped.push("miri: no crate lists a filter".into());
    }
    Ok(report.finish("MIRI"))
}

/// Every test under AddressSanitizer, without doc tests, which it cannot link.
pub fn asan(root: &Path) -> Outcome {
    let ws = Workspace::load(root)?;
    let channel = fuzz::require_nightly(root)?;
    let host = Command::new("rustup")
        .args(["run", &channel, "rustc", "-vV"])
        .output()
        .ok()
        .and_then(|o| {
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            text.lines()
                .find_map(|l| l.strip_prefix("host: ").map(str::to_owned))
        })
        .ok_or_else(|| Stop(format!("rustc of {channel} does not name its host")))?;
    let features: Vec<String> = ws.crates.iter().flat_map(Crate::check_features).collect();
    let mut test = fuzz::nightly_cargo(root, &channel);
    // --target keeps the sanitizer out of build scripts and proc macros.
    test.args(["test", "--workspace", "--target", &host, "--target-dir"])
        .arg(target_dir(root, "asan"));
    add_features(&mut test, &features);
    test.args(["--lib", "--bins", "--tests", "--no-fail-fast"]);
    for knob in TEST_KNOBS {
        test.env_remove(knob);
    }
    test.env("TEST_SEEDS", TEST_SEEDS)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("RUSTFLAGS", "-Zsanitizer=address");
    let mut report = Report::default();
    report.test("asan", "workspace", test, true)?;
    Ok(report.finish("ASAN"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary git repository, removed when dropped.
    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str) -> Repo {
            let dir = std::env::temp_dir().join(format!("xtask-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("fuzz")).unwrap();
            let repo = Repo(dir);
            repo.git(&["init", "--quiet"]);
            repo.write("Cargo.lock", "one\n");
            repo.commit();
            repo
        }

        fn git(&self, args: &[&str]) {
            let status = Command::new("git")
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
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        }

        fn write(&self, file: &str, text: &str) {
            std::fs::write(self.0.join(file), text).unwrap();
        }

        fn commit(&self) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "--quiet", "-m", "x"]);
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn licences_run_when_a_lock_file_moved_or_nobody_can_tell() {
        let repo = Repo::new("licences");
        let reason = |all| licence_reason(&repo.0, all);
        assert!(
            reason(false).is_some_and(|r| r.contains("merge base")),
            "no origin/main"
        );
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert_eq!(reason(false), None);
        assert_eq!(reason(true), Some("--all"));

        repo.write("other.txt", "no lock file\n");
        assert_eq!(reason(false), None);
        repo.write("Cargo.lock", "two\n");
        assert!(reason(false).is_some(), "changed, not committed");
        repo.commit();
        assert!(reason(false).is_some_and(|r| r.contains("differs")));

        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.write("fuzz/Cargo.lock", "new\n");
        assert!(
            reason(false).is_some_and(|r| r.contains("not committed")),
            "untracked"
        );
    }
}
