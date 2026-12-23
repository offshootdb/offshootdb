//! `cargo xtask mem64`: one test binary in a cgroup with 64 MB of memory and no swap. The binary
//! is built first, outside the limit.

use crate::cargo_out::{self, TestLog};
use crate::{
    Crate, Outcome, Stop, Workspace, add_features, cannot_run, cargo, linux, require, verdict,
};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

const LIMITS: [&str; 7] = [
    "--scope",
    "--quiet",
    "-p",
    "MemoryMax=64M",
    "-p",
    "MemorySwapMax=0",
    // Without this systemd may end the whole scope after a kill, and the peak is lost.
    "--property=OOMPolicy=continue",
];

/// Runs inside the scope with shell builtins only, so it adds almost nothing to the memory in use.
/// It refuses to run without the limit, then prints the peak and tells a kill from a failure.
const INSIDE: &str = r#"
read -r line < /proc/self/cgroup
cg=/sys/fs/cgroup${line#0::}
max= swap=
read -r max < "$cg/memory.max"
read -r swap < "$cg/memory.swap.max"
if [ "$max" != 67108864 ] || [ "$swap" != 0 ]; then
  echo "the 64 MB limit is not applied: memory.max=$max memory.swap.max=$swap" >&2
  exit 125
fi
"$@"
code=$?
read -r peak < "$cg/memory.peak"
echo "memory.peak: $peak bytes"
kills=0
while read -r key value; do [ "$key" = oom_kill ] && kills=$value; done < "$cg/memory.events"
[ "$kills" = 0 ] || exit 137
exit "$code"
"#;

#[derive(clap::Args)]
pub struct Args {
    /// The test file in a crate's tests/ folder, without .rs
    #[arg(required_unless_present = "all", conflicts_with = "all")]
    test: Option<String>,
    /// Every test in the crates' mem64 lists
    #[arg(long)]
    all: bool,
}

fn has_test(krate: &Crate, test: &str) -> bool {
    krate.tests(test).iter().any(|t| t == test)
}

/// What to run: the named test, or every listed one.
fn chosen<'a>(ws: &'a Workspace, args: &Args) -> Result<Vec<(&'a Crate, String)>, Stop> {
    let Some(test) = &args.test else {
        let mut all = Vec::new();
        for krate in &ws.crates {
            for test in &krate.mem64 {
                if !has_test(krate, test) {
                    return Err(Stop(format!(
                        "{} lists {test} for mem64 and has no tests/{test}.rs",
                        krate.name
                    )));
                }
                all.push((krate, test.clone()));
            }
        }
        return Ok(all);
    };
    let holders: Vec<&Crate> = ws.crates.iter().filter(|c| has_test(c, test)).collect();
    match holders.as_slice() {
        [one] => Ok(vec![(*one, test.clone())]),
        [] => Err(Stop(format!("no crates/*/tests/{test}.rs"))),
        many => {
            let names: Vec<&str> = many.iter().map(|c| c.name.as_str()).collect();
            Err(Stop(format!(
                "{test} is a test of {}; the names must differ",
                names.join(" and ")
            )))
        }
    }
}

/// The words that start a command in its own scope: the user's, or else the system's by sudo.
fn scope() -> Result<Vec<String>, Stop> {
    require(
        "systemd-run",
        &["--version"],
        "sudo apt-get install systemd",
    )?;
    let id = |flag: &str| {
        let output = Command::new("id").arg(flag).output().ok();
        output.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let user = ["systemd-run", "--user"].map(str::to_owned);
    let mut system = ["sudo", "-n", "systemd-run"].map(str::to_owned).to_vec();
    if let (Some(uid), Some(gid)) = (id("-u"), id("-g")) {
        system.extend([format!("--uid={uid}"), format!("--gid={gid}")]);
    }
    for mut words in [user.to_vec(), system] {
        words.extend(LIMITS.map(str::to_owned));
        words.push("--".into());
        let works = Command::new(&words[0])
            .args(&words[1..])
            .arg("true")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if works {
            return Ok(words);
        }
    }
    Err(Stop(
        "cannot make a memory cgroup: needs systemd user scopes, or sudo without a password".into(),
    ))
}

/// The path cargo prints for the test binary: `Executable tests/x.rs (path)`.
fn executable(output: &str) -> Option<&str> {
    let line = output
        .lines()
        .find(|l| l.trim_start().starts_with("Executable "))?;
    Some(line.rsplit_once('(')?.1.strip_suffix(')')?.trim())
}

fn build(root: &Path, krate: &Crate, test: &str) -> Result<Option<PathBuf>, Stop> {
    let mut command = cargo(root);
    command.args(["test", "-p", &krate.name]);
    add_features(&mut command, &krate.check_features());
    command.args(["--no-run", "--test", test, "--color", "never"]);
    let output = command.output().map_err(|e| cannot_run(&command, &e))?;
    let text = String::from_utf8_lossy(&output.stderr);
    eprint!("{text}");
    if !output.status.success() {
        return Ok(None);
    }
    let path = executable(&text).ok_or_else(|| Stop("cargo named no test binary".into()))?;
    Ok(Some(root.join(path)))
}

fn killed(status: ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.code() == Some(137) || status.signal() == Some(9)
}

fn run_one(root: &Path, scope: &[String], krate: &Crate, test: &str) -> Result<bool, Stop> {
    let Some(binary) = build(root, krate, test)? else {
        return Ok(false);
    };
    let (program, args) = scope
        .split_first()
        .ok_or_else(|| Stop("no scope command".into()))?;
    let mut command = Command::new(program);
    command.current_dir(&krate.dir).args(args);
    // sudo starts from an empty environment, so what the test needs is named here.
    command.arg("env");
    command.arg(format!("CARGO_PKG_NAME={}", krate.name));
    command.arg(format!("CARGO_MANIFEST_DIR={}", krate.dir.display()));
    for name in linux::PASSED_ON {
        if let Ok(value) = std::env::var(name) {
            command.arg(format!("{name}={value}"));
        }
    }
    command
        .args(["sh", "-c", INSIDE, "sh"])
        .arg(binary)
        .arg("--test-threads=1");
    println!("\n== mem64 {test} of {}", krate.name);
    let mut log = TestLog::default();
    let status = cargo_out::run(&mut command, &mut log).map_err(|e| cannot_run(&command, &e))?;
    if killed(status) {
        println!("{test} went over 64 MB");
        return Ok(false);
    }
    if status.code() == Some(125) {
        return Err(Stop("the test did not run inside the 64 MB limit".into()));
    }
    if status.success() && log.ran() == 0 {
        println!("{test}: no test ran");
    }
    Ok(status.success() && log.ran() > 0)
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    let ws = Workspace::load(root)?;
    let chosen = chosen(&ws, args)?;
    if chosen.is_empty() {
        println!("no crate lists a mem64 test");
        return Ok(verdict(true));
    }
    if !cfg!(target_os = "linux") {
        let what = args.test.as_deref().unwrap_or("--all");
        let inner = ["cargo", "xtask", "mem64", what].map(str::to_owned);
        return linux::forward(root, &inner);
    }
    let scope = scope()?;
    let mut failed = Vec::new();
    for (krate, test) in chosen {
        if !run_one(root, &scope, krate, &test)? {
            failed.push(test);
        }
    }
    if failed.is_empty() {
        println!("MEM64 PASSED");
    } else {
        println!("MEM64 FAILED: {}", failed.join(", "));
    }
    Ok(verdict(failed.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_binary_is_read_from_what_cargo_prints() {
        // Saved from cargo 1.100.1.
        let printed = "   Compiling probe v0.1.0 (/tmp/probe)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.15s
  Executable tests/it_empty.rs (target/debug/build/probe/ae63/out/it_empty-ae63)
";
        assert_eq!(
            executable(printed),
            Some("target/debug/build/probe/ae63/out/it_empty-ae63")
        );
        assert_eq!(executable("error: could not compile `probe`"), None);
    }
}
