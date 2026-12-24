//! Reads what `cargo test` prints: what passed, what failed, and what was ignored and why.
//!
//! cargo's exit status says whether a run passed. This says what it covered.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;

/// The counts and names of one or more `cargo test` runs.
#[derive(Debug, Default, PartialEq)]
pub struct TestLog {
    pub passed: u64,
    pub failed: u64,
    pub ignored: u64,
    pub failures: Vec<String>,
    /// Ignored tests with the reason the test gives, if any.
    pub skipped: Vec<(String, Option<String>)>,
    pub compile_error: bool,
}

impl TestLog {
    /// Tests that ran, whatever their result.
    pub fn ran(&self) -> u64 {
        self.passed + self.failed
    }

    /// Tests that were there, ran or not.
    pub fn found(&self) -> u64 {
        self.ran() + self.ignored
    }

    pub fn line(&mut self, line: &str) {
        let line = plain(line);
        if let Some(totals) = line.strip_prefix("test result: ") {
            for part in totals.split([';', '.']) {
                let mut words = part.split_whitespace();
                let count = words.next().and_then(|w| w.parse::<u64>().ok());
                match (count, words.next()) {
                    (Some(n), Some("passed")) => self.passed += n,
                    (Some(n), Some("failed")) => self.failed += n,
                    (Some(n), Some("ignored")) => self.ignored += n,
                    _ => {}
                }
            }
        } else if let Some(test) = line.strip_prefix("test ") {
            let Some((name, result)) = test.split_once(" ... ") else {
                return;
            };
            let name = name.strip_suffix(" - should panic").unwrap_or(name);
            if result == "FAILED" {
                self.failures.push(name.to_owned());
            } else if let Some(rest) = result.strip_prefix("ignored") {
                let reason = rest.strip_prefix(", ").map(str::to_owned);
                self.skipped.push((name.to_owned(), reason));
            }
        } else if line.starts_with("error[E") || line.starts_with("error: could not compile") {
            self.compile_error = true;
        }
    }
}

/// The line without terminal colour codes.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // ESC [ ... ends at the first letter.
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Runs `command`, passes its output through and reads it into `log`.
pub fn run(command: &mut Command, log: &mut TestLog) -> std::io::Result<ExitStatus> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    let log = Mutex::new(log);
    std::thread::scope(|scope| {
        if let Some(out) = out {
            scope.spawn(|| forward(out, std::io::stdout(), &log));
        }
        if let Some(err) = err {
            forward(err, std::io::stderr(), &log);
        }
    });
    child.wait()
}

fn forward(from: impl Read, mut to: impl Write, log: &Mutex<&mut TestLog>) {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        match from.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        // A closed terminal must not stop the child's output from being read.
        let _ = to.write_all(&line);
        let _ = to.flush();
        if let Ok(mut log) = log.lock() {
            log.line(String::from_utf8_lossy(&line).trim_end());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(output: &str) -> TestLog {
        let mut log = TestLog::default();
        output.lines().for_each(|line| log.line(line));
        log
    }

    /// Saved from cargo 1.100.1.
    const PASSES_FAILURES_AND_IGNORED: &str = "
   Compiling probe v0.1.0 (/tmp/probe)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.16s
     Running unittests src/main.rs (target/debug/build/probe/9619/out/probe-9619)

running 5 tests
test tests::skipped ... ignored
test tests::skipped_with_reason ... ignored, linux only
test tests::passes ... ok
test tests::fails ... FAILED
test tests::panics - should panic ... ok

failures:

---- tests::fails stdout ----

thread 'tests::fails' (1137602) panicked at src/main.rs:12:26:
assertion `left == right` failed: planted
  left: 1
 right: 2


failures:
    tests::fails

test result: FAILED. 2 passed; 1 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--bin probe`
";

    const ZERO_TESTS: &str = "
     Running tests/it_empty.rs (target/debug/build/probe/ae63/out/it_empty-ae63)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
";

    const COMPILE_ERROR: &str = "
   Compiling probe v0.1.0 (/tmp/probe)
error[E0308]: mismatched types
 --> src/main.rs:1:25
  |
1 | fn main() { let x: u8 = \"s\"; }
  |                    --   ^^^ expected `u8`, found `&str`

For more information about this error, try `rustc --explain E0308`.
error: could not compile `probe` (bin \"probe\") due to 1 previous error
";

    #[test]
    fn passes_failures_and_ignored_tests() {
        let log = read(PASSES_FAILURES_AND_IGNORED);
        assert_eq!((log.passed, log.failed, log.ignored), (2, 1, 2));
        assert_eq!(log.failures, ["tests::fails"]);
        assert_eq!(
            log.skipped,
            [
                ("tests::skipped".to_owned(), None),
                (
                    "tests::skipped_with_reason".to_owned(),
                    Some("linux only".to_owned())
                ),
            ]
        );
        assert_eq!((log.ran(), log.found()), (3, 5));
        assert!(!log.compile_error);
    }

    #[test]
    fn zero_tests() {
        let log = read(ZERO_TESTS);
        assert_eq!(log, TestLog::default());
        assert_eq!(log.ran(), 0);
    }

    #[test]
    fn a_compile_error_is_not_an_empty_pass() {
        let log = read(COMPILE_ERROR);
        assert!(log.compile_error);
        assert_eq!(log.found(), 0);
    }

    #[test]
    fn runs_add_up() {
        let log = read(&[PASSES_FAILURES_AND_IGNORED, ZERO_TESTS].concat());
        assert_eq!((log.passed, log.failed, log.ignored), (2, 1, 2));
        let twice = read(&PASSES_FAILURES_AND_IGNORED.repeat(2));
        assert_eq!((twice.passed, twice.failed, twice.ignored), (4, 2, 4));
    }

    #[test]
    fn colour_codes_are_ignored() {
        let log = read(
            "\u{1b}[0mtest a ... \u{1b}[32mok\u{1b}[0m\n\
             test b ... \u{1b}[31mFAILED\u{1b}[0m\n\
             \u{1b}[1m\u{1b}[91merror\u{1b}[0m: could not compile `x`",
        );
        assert_eq!(log.failures, ["b"]);
        assert!(log.compile_error);
    }
}
