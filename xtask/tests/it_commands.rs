//! The commands, run as programs against small throwaway projects.

// Tests are exempt from the ban of contracts A3: they make folders and run programs.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::branding::{BINARY_NAME, DISPLAY_NAME, ENV_PREFIX};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A temporary folder, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("xtask-it-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap_or_default()
    }

    fn remove(&self, file: &str) {
        std::fs::remove_file(self.0.join(file)).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args(["-c", "user.name=test"])
            .args(["-c", "user.email=test@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// Commits everything and calls that commit origin/main, so no licence step runs.
    fn publish(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", "x"]);
        self.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    }

    /// Adds a member crate with an empty library.
    fn crate_named(&self, name: &str) {
        self.write(
            &format!("crates/{name}/Cargo.toml"),
            &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        );
        self.write(&format!("crates/{name}/src/lib.rs"), "//! Nothing yet.\n");
    }

    /// Adds a fuzz target to `fuzz/Cargo.toml`, which is only read, never built.
    fn fuzz_target(&self, name: &str) {
        let manifest = format!("[workspace]\n\n[[bin]]\nname = \"{name}\"\n");
        self.write("fuzz/Cargo.toml", &manifest);
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A committed workspace with the one crate `demo`.
fn project(name: &str) -> Folder {
    let folder = Folder::new(name);
    folder.write(
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\"crates/demo\"]\n",
    );
    folder.write(".gitignore", "/target/\n/seen.txt\n");
    folder.crate_named("demo");
    let locked = Command::new("cargo")
        .args(["generate-lockfile", "--offline", "--quiet"])
        .current_dir(&folder.0)
        .status()
        .unwrap();
    assert!(locked.success());
    folder.git(&["init", "--quiet"]);
    folder.publish();
    folder
}

struct Run {
    code: i32,
    out: String,
    err: String,
}

impl Run {
    fn last_line(&self) -> &str {
        self.out.lines().last().unwrap_or_default()
    }

    #[track_caller]
    fn expect(self, code: i32) -> Run {
        assert_eq!(
            self.code, code,
            "stdout:\n{}\nstderr:\n{}",
            self.out, self.err
        );
        self
    }
}

/// The program under test, without what the outer test run put in the environment.
fn command(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
    command.arg("--root").arg(root).args(args);
    for variable in [
        "CARGO_TARGET_DIR",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "TEST_SEED",
        "TEST_SEEDS",
        "TEST_SEED_START",
        "TEST_TRACE",
        "GOLDEN_WRITE",
        "LINUX_VM",
    ] {
        command.env_remove(variable);
    }
    command
}

fn output(mut command: Command) -> Run {
    let output = command.output().unwrap();
    Run {
        code: output.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn xtask(folder: &Folder, args: &[&str]) -> Run {
    output(command(&folder.0, args))
}

/// A test that appends what it sees of the test variables to `seen.txt`.
fn recording_test(kind: &str, name: &str) -> String {
    format!(
        r#"#[test]
fn {name}() {{
    use std::io::Write;
    let var = |n| std::env::var(n).unwrap_or_else(|_| "-".into());
    let line = format!(
        "{kind} seeds={{}} seed={{}} start={{}} trace={{}}\n",
        var("TEST_SEEDS"),
        var("TEST_SEED"),
        var("TEST_SEED_START"),
        var("TEST_TRACE"),
    );
    let seen = concat!(env!("CARGO_MANIFEST_DIR"), "/../../seen.txt");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(seen)
        .unwrap();
    file.write_all(line.as_bytes()).unwrap();
    assert_ne!(var("TEST_SEED"), "9", "planted failure");
}}
"#
    )
}

#[test]
fn the_name_is_found_in_any_case_and_only_branding_may_hold_it() {
    let folder = Folder::new("name");
    let named = format!("pub const NAME: &str = \"{DISPLAY_NAME}\";\n");
    folder.write("crates/base/src/branding.rs", &named);
    folder.write(
        "crates/a/src/lib.rs",
        &format!(
            "// {DISPLAY_NAME} in a comment\n\
             const PREFIX: &str = \"{ENV_PREFIX}X\";\n\
             const PROGRAM: &str = \"run {BINARY_NAME} now\";\n\
             const OTHER: &str = \"nothing\";\n"
        ),
    );
    folder.write("target/debug/built.rs", &named);
    folder.write("nested/.git", "gitdir: elsewhere\n");
    folder.write("nested/copy.rs", &named);
    folder.write("notes.txt", &named);

    let run = xtask(&folder, &["name"]).expect(1);
    let places: Vec<&str> = run
        .out
        .lines()
        .filter_map(|line| Some(line.split_once(": holds")?.0))
        .collect();
    assert_eq!(
        places,
        [
            "crates/a/src/lib.rs:1",
            "crates/a/src/lib.rs:2",
            "crates/a/src/lib.rs:3"
        ]
    );

    folder.remove("crates/a/src/lib.rs");
    xtask(&folder, &["name"]).expect(0);
}

#[test]
fn what_does_not_exist_is_wrong_use_and_is_never_skipped() {
    let folder = project("unknown");
    folder.fuzz_target("lonely");
    let cases: &[(&[&str], &str)] = &[
        (&["check", "nosuch"], "no crate nosuch"),
        (
            &["check", "demo", "--sim", "nosuch"],
            "no crash suite nosuch",
        ),
        (
            &["check", "demo", "--fuzz", "nosuch"],
            "no fuzz target nosuch",
        ),
        (
            &["check", "demo", "--fuzz", "lonely"],
            "lonely is not wired",
        ),
        (
            &["check", "demo", "--features", "nosuch"],
            "has a feature nosuch",
        ),
        (&["check"], "required"),
        (&["sim", "nosuch", "--seeds", "1"], "no crash suite nosuch"),
        (&["sim", "nosuch"], "required"),
        (&["fuzz", "nosuch", "--secs", "1"], "no fuzz target nosuch"),
        (&["fuzz", "lonely"], "--secs"),
        (&["fuzz", "lonely", "--secs", "0"], "--secs"),
        (&["golden", "nosuch", "--check"], "no crate nosuch"),
        (&["golden", "demo", "--check"], "no tests/golden_"),
        (&["mem64", "nosuch"], "no crates/*/tests/nosuch.rs"),
        (&["bench", "nosuch"], "no bench group nosuch"),
        (
            &["nightly", "fuzz", "--group", "nosuch", "--secs", "1"],
            "no fuzz target group",
        ),
    ];
    for (args, why) in cases {
        let run = xtask(&folder, args).expect(2);
        assert!(run.err.contains(why), "{args:?}: {}", run.err);
        assert!(!run.out.contains("=="), "{args:?} ran a step: {}", run.out);
    }

    assert_eq!(
        xtask(&folder, &["fuzz", "--list"]).expect(0).out,
        "lonely\n"
    );
    let groups = xtask(&folder, &["nightly", "groups"]).expect(0);
    assert_eq!(groups.out, "[\"other\"]\n");
    assert_eq!(xtask(&folder, &["nightly", "suites"]).expect(0).out, "[]\n");
    xtask(&folder, &["mem64", "--all"]).expect(0);
}

#[test]
fn two_crash_suites_of_one_name_are_wrong_use() {
    let folder = Folder::new("two-suites");
    folder.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
    );
    for name in ["a", "b"] {
        folder.crate_named(name);
        folder.write(&format!("crates/{name}/tests/crash_log.rs"), "");
    }
    let run = xtask(&folder, &["sim", "log", "--seeds", "1"]).expect(2);
    assert!(run.err.contains("in a and b"), "{}", run.err);
    let suites = xtask(&folder, &["nightly", "suites"]).expect(0);
    assert_eq!(suites.out, "[\"log\"]\n");
}

#[test]
fn lab_refuses_without_the_machine_file() {
    let folder = project("lab");
    let run = xtask(&folder, &["lab", "baseline"]).expect(2);
    assert!(
        run.err.contains("lab/machine/this-machine.toml"),
        "{}",
        run.err
    );
    assert!(!run.err.contains("Compiling"), "cargo ran: {}", run.err);
}

#[test]
fn a_failing_step_gives_exit_1_and_check_failed_last() {
    let folder = project("failing");
    folder.write(
        "crates/demo/src/lib.rs",
        "//! Badly laid out.\npub fn  f( ) {}\n",
    );
    folder.write(
        "crates/demo/tests/it_fail.rs",
        "#[test]\nfn fails() {\n    panic!(\"planted\");\n}\n\n\
         #[test]\n#[ignore = \"linux only\"]\nfn skipped() {}\n",
    );
    folder.publish();

    let run = xtask(&folder, &["check", "demo"]).expect(1);
    assert_eq!(
        run.last_line(),
        "CHECK FAILED: format, test demo",
        "{}",
        run.out
    );
    // Every step after the first failure still ran.
    for step in ["== names", "== clippy", "== test demo"] {
        assert!(run.out.contains(step), "{step}: {}", run.out);
    }
    assert!(
        run.out.contains("demo: skipped (linux only)"),
        "{}",
        run.out
    );
    assert!(run.out.contains("  demo: fails"), "{}", run.out);
    assert!(run.out.contains("licences: Cargo.lock"), "{}", run.out);
}

#[test]
fn every_kind_of_step_runs_with_its_own_seeds() {
    let folder = project("passing");
    folder.fuzz_target("parse_demo");
    // As the real workspace does, or clippy refuses `cfg(loom)`.
    let manifest = folder.read("crates/demo/Cargo.toml");
    folder.write(
        "crates/demo/Cargo.toml",
        &format!(
            "{manifest}\n[lints.rust]\n\
             unexpected_cfgs = {{ level = \"warn\", check-cfg = [\"cfg(loom)\"] }}\n"
        ),
    );
    let test = |file: &str, text: String| folder.write(&format!("crates/demo/tests/{file}"), &text);
    test("it_env.rs", recording_test("ordinary", "sees"));
    test("crash_x.rs", recording_test("crash", "survives"));
    test("fuzz_quick.rs", recording_test("fuzz", "parse_demo"));
    let loom = recording_test("loom", "interleaves");
    test("loom_y.rs", format!("#![cfg(loom)]\n{loom}"));
    folder.publish();

    let mut command = command(
        &folder.0,
        &["check", "demo", "--sim", "x", "--fuzz", "parse_demo"],
    );
    // A check must not shrink to one seed because the shell has one set.
    command.env("TEST_SEED", "9").env("TEST_SEEDS", "1");
    let run = output(command).expect(0);
    assert_eq!(run.last_line(), "CHECK PASSED", "{}", run.out);

    let mut seen: Vec<String> = folder.read("seen.txt").lines().map(str::to_owned).collect();
    seen.sort();
    let line = |kind: &str, seeds: u32| format!("{kind} seeds={seeds} seed=- start=- trace=-");
    let mut expected = vec![
        line("crash", 25),
        line("crash", 200),
        line("fuzz", 25),
        line("fuzz", 25),
        line("loom", 25),
        line("ordinary", 25),
    ];
    expected.sort();
    assert_eq!(seen, expected);
}

#[test]
fn a_crate_whose_tests_all_vanished_fails() {
    let folder = project("vanished");
    folder.write(
        "crates/demo/tests/it_nothing.rs",
        "#[cfg(any())]\n#[test]\nfn gone() {}\n",
    );
    folder.publish();
    let run = xtask(&folder, &["check", "demo"]).expect(1);
    assert!(
        run.last_line().contains("tests of demo"),
        "{}",
        run.last_line()
    );
}

#[test]
fn sim_replays_one_seed_and_runs_more() {
    let folder = project("sim");
    folder.write(
        "crates/demo/tests/crash_x.rs",
        &recording_test("crash", "survives"),
    );
    folder.publish();

    xtask(&folder, &["sim", "x", "--seed", "5"]).expect(0);
    assert_eq!(
        folder.read("seen.txt"),
        "crash seeds=- seed=5 start=- trace=1\n"
    );
    folder.remove("seen.txt");
    xtask(&folder, &["sim", "x", "--seeds", "3", "--start", "10"]).expect(0);
    assert_eq!(
        folder.read("seen.txt"),
        "crash seeds=3 seed=- start=10 trace=-\n"
    );
    let failed = xtask(&folder, &["sim", "x", "--seed", "9"]).expect(1);
    assert!(
        failed.out.contains("cargo xtask sim x --seed"),
        "{}",
        failed.out
    );
}

#[test]
fn golden_files_are_added_and_never_replaced() {
    let folder = project("golden");
    folder.write(
        "crates/demo/tests/golden_a.rs",
        r#"#[test]
fn writes_what_is_asked() {
    if std::env::var("GOLDEN_WRITE").is_ok_and(|v| v == "v1") {
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/golden/v1/new.txt"),
            "new\n",
        )
        .unwrap();
    }
}
"#,
    );
    let old = "crates/demo/golden/v1/old.txt";
    folder.write(old, "old\n");
    folder.publish();
    let write = || xtask(&folder, &["golden", "demo", "--write", "v1"]);

    xtask(&folder, &["golden", "demo", "--check"]).expect(0);
    assert_eq!(folder.read("crates/demo/golden/v1/new.txt"), "");
    write().expect(0);
    assert_eq!(folder.read("crates/demo/golden/v1/new.txt"), "new\n");
    // A file that was only added does not stand in the way.
    write().expect(0);

    let refused = |how: &str| {
        let run = write().expect(1);
        assert_eq!(
            run.last_line(),
            "GOLDEN WRITE REFUSED",
            "{how}: {}",
            run.out
        );
    };
    folder.write(old, "changed\n");
    refused("changed");
    folder.remove(old);
    refused("deleted");
    folder.git(&["add", "-A"]);
    folder.git(&["commit", "--quiet", "-m", "delete it"]);
    refused("deleted in a commit that origin/main does not have");

    xtask(&folder, &["golden", "demo", "--write", "1"]).expect(2);
}

#[test]
fn plan_passes_the_exit_code_on() {
    let folder = Folder::new("plan");
    let tools = "docs/development-plan/tools";
    folder.write(
        &format!("{tools}/check_plan.py"),
        "import sys\nsys.exit(3)\n",
    );
    folder.write(&format!("{tools}/build_page.py"), "print('page built')\n");
    let failed = xtask(&folder, &["plan"]).expect(3);
    assert!(!failed.out.contains("page built"));
    folder.write(&format!("{tools}/check_plan.py"), "");
    assert!(
        xtask(&folder, &["plan"])
            .expect(0)
            .out
            .contains("page built")
    );
}

/// A `limactl` that reports the status in `bin/status` and saves what `shell` was given.
#[cfg(not(target_os = "linux"))]
#[test]
fn linux_uses_the_machine_and_says_how_to_start_it() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("linux");
    folder.write(
        "bin/limactl",
        "#!/bin/sh\nhere=$(dirname \"$0\")\ncase \"$1\" in\n  list) cat \"$here/status\" ;;\n  \
         shell) printf '%s\\n' \"$@\" > \"$here/args\" ;;\nesac\n",
    );
    let fake = folder.0.join("bin/limactl");
    std::fs::set_permissions(fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let linux = |args: &[&str]| {
        let mut command = command(&folder.0, args);
        let path = std::env::var("PATH").unwrap_or_default();
        command.env("PATH", format!("{}:{path}", folder.0.join("bin").display()));
        command.env("TEST_SEEDS", "7");
        output(command)
    };

    folder.write("bin/status", "Stopped\n");
    let stopped = linux(&["linux", "true"]).expect(2);
    assert!(stopped.err.contains("limactl start dev"), "{}", stopped.err);
    assert_eq!(folder.read("bin/args"), "");

    folder.write("bin/status", "Running\n");
    linux(&["linux", "cargo", "test", "--", "--nocapture", "a b"]).expect(0);
    let args = folder.read("bin/args");
    let words: Vec<&str> = args.lines().collect();
    assert_eq!(words[..2], ["shell", "--workdir"]);
    assert!(words.contains(&"dev"));
    assert!(
        args.ends_with("TEST_SEEDS=7\ncargo\ntest\n--\n--nocapture\na b\n"),
        "{args}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_runs_the_command_here() {
    let folder = Folder::new("linux");
    xtask(&folder, &["linux", "true"]).expect(0);
    xtask(&folder, &["linux", "false"]).expect(1);
    xtask(&folder, &["linux", "no-such-program"]).expect(2);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
fn mem64_holds_a_test_to_64_mb() {
    let folder = project("mem64");
    folder.write("crates/demo/tests/mem_small.rs", "#[test]\nfn small() {}\n");
    folder.write(
        "crates/demo/tests/mem_large.rs",
        "#[test]\nfn large() {\n    let all = vec![1u8; 200 << 20];\n    \
         assert_eq!(std::hint::black_box(&all).len(), 200 << 20);\n}\n",
    );
    folder.publish();

    let small = xtask(&folder, &["mem64", "mem_small"]).expect(0);
    assert!(small.out.contains("memory.peak: "), "{}", small.out);
    let large = xtask(&folder, &["mem64", "mem_large"]).expect(1);
    assert!(
        large.out.contains("mem_large went over 64 MB"),
        "{}",
        large.out
    );
}
