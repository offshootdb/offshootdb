//! Seeds for random tests, and the line that replays a failure.
//!
//! `TEST_SEED=<n>` runs one seed. Otherwise a test runs `TEST_SEEDS` seeds (by default as many
//! as it asks for) from `TEST_SEED_START` (by default 1). A value that does not parse stops the
//! test: a silent default would run other seeds than the ones asked for.

use ::env::{Faults, Sim};
use proptest::strategy::Strategy;
use proptest::test_runner::{Config, RngSeed, TestCaseResult, TestError, TestRunner};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng as _};
use std::any::Any;
use std::env::VarError;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;

/// The seeds a random test runs; `TEST_SEED=<n>` gives only `n`.
pub fn seeds(default_count: u64) -> Vec<u64> {
    plan(
        number("TEST_SEED"),
        number("TEST_SEED_START"),
        number("TEST_SEEDS"),
        default_count,
    )
}

fn plan(one: Option<u64>, start: Option<u64>, count: Option<u64>, default_count: u64) -> Vec<u64> {
    if let Some(seed) = one {
        return vec![seed];
    }
    assert!(count != Some(0), "TEST_SEEDS=0 would run nothing and pass");
    let start = start.unwrap_or(1);
    let Some(end) = start.checked_add(count.unwrap_or(default_count)) else {
        panic!("TEST_SEED_START plus TEST_SEEDS is past the last seed");
    };
    (start..end).collect()
}

/// An environment variable, or `None` when it is not set.
pub(crate) fn variable(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(value) => Some(value),
        Err(VarError::NotPresent) => None,
        Err(VarError::NotUnicode(_)) => panic!("{name} is not text"),
    }
}

fn number(name: &str) -> Option<u64> {
    variable(name).map(|text| parse(name, &text))
}

fn parse(name: &str, text: &str) -> u64 {
    match text.parse() {
        Ok(number) => number,
        Err(_) => panic!("{name} must be a whole number from 0 to 2^64 - 1, got {text:?}"),
    }
}

/// Random numbers from a seed: the same seed gives the same numbers.
#[derive(Clone, Debug)]
pub struct TestRng(ChaCha8Rng);

impl TestRng {
    pub fn new(seed: u64) -> TestRng {
        TestRng(ChaCha8Rng::seed_from_u64(seed))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// A number from 0 to `n - 1`, each as likely as the others. Panics when `n` is 0.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "there is no number below 0");
        // Lemire, "Fast Random Integer Generation in an Interval", 2019.
        let mut product = u128::from(self.next_u64()) * u128::from(n);
        if (product as u64) < n {
            let reject = n.wrapping_neg() % n;
            while (product as u64) < reject {
                product = u128::from(self.next_u64()) * u128::from(n);
            }
        }
        (product >> 64) as u64
    }

    /// A number from `a` up to `b`, `b` not included, like `a..b`. Panics when that is empty.
    pub fn range(&mut self, a: u64, b: u64) -> u64 {
        assert!(a < b, "the range {a}..{b} is empty");
        a + self.below(b - a)
    }

    /// True with probability `p`: never at 0, always at 1.
    pub fn chance(&mut self, p: f64) -> bool {
        // The top 53 bits as a fraction from 0 up to, not including, 1.
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64) < p
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        let mut bytes = vec![0; len];
        self.0.fill_bytes(&mut bytes);
        bytes
    }

    /// One of the items. Panics on an empty slice.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.index(items.len())]
    }

    /// [`TestRng::below`] for a position in a slice.
    pub(crate) fn index(&mut self, len: usize) -> usize {
        self.below(len as u64) as usize
    }
}

/// Runs a test once per seed of [`seeds`]. On a panic, prints the seed, the message and the
/// command that runs this seed again, then panics with the same message.
pub fn for_each_seed(default_count: u64, run: impl Fn(u64)) {
    for seed in seeds(default_count) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| run(seed))) {
            report(seed, &panic_message(panic.as_ref()));
            resume_unwind(panic);
        }
    }
}

/// [`for_each_seed`] with a fresh simulator per seed. The trace of the simulator is printed when
/// the test fails, or for every seed with `TEST_TRACE=1`. A simulator that `run` makes itself,
/// with `Sim::crash` for one, prints nothing here.
pub fn for_each_sim(
    default_count: u64,
    faults: impl Fn(&mut TestRng) -> Faults,
    run: impl Fn(&Sim, &mut TestRng),
) {
    let always = match variable("TEST_TRACE").as_deref() {
        None | Some("0") => false,
        Some("1") => true,
        Some(other) => panic!("TEST_TRACE must be 0 or 1, got {other:?}"),
    };
    for seed in seeds(default_count) {
        let mut world = None;
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut rng = TestRng::new(seed);
            let faults = faults(&mut rng);
            let sim = world.insert(Sim::new(seed, faults));
            run(sim, &mut rng);
        }));
        if let Some(sim) = &world
            && (always || outcome.is_err())
        {
            // A world whose test has just failed may be unable to say what happened.
            match catch_unwind(AssertUnwindSafe(|| sim.trace())) {
                Ok(trace) => eprintln!("trace of seed {seed}:\n{trace}"),
                Err(_) => eprintln!("the trace of seed {seed} cannot be read"),
            }
        }
        if let Err(panic) = outcome {
            report(seed, &panic_message(panic.as_ref()));
            resume_unwind(panic);
        }
    }
}

/// The first seed of 1 to `count` for which `run` panics, with the message; `None` when every
/// seed passes. For tests that expect a bug to be found, and their twins that expect none.
///
/// `TEST_SEEDS` and `TEST_SEED_START` do not apply: a shorter run could miss the bug. `TEST_SEED`
/// does, so that the printed command replays one seed.
pub fn first_failure(count: u64, run: impl Fn(u64)) -> Option<(u64, String)> {
    let (first, last) = match number("TEST_SEED") {
        Some(seed) => (seed, seed),
        None => (1, count),
    };
    for seed in first..=last {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| run(seed))) {
            let message = panic_message(panic.as_ref());
            report(seed, &message);
            return Some((seed, message));
        }
    }
    None
}

/// Runs a proptest property with the seed `TEST_SEED` (by default 1) and writes no regression
/// file. A failure panics with the smallest failing input and the command that finds it again.
pub fn run_prop<S: Strategy>(cases: u32, strategy: S, test: impl Fn(S::Value) -> TestCaseResult) {
    let seed = number("TEST_SEED").unwrap_or(1);
    let mut runner = TestRunner::new(Config {
        cases,
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        ..Config::default()
    });
    let failure = match runner.run(&strategy, test) {
        Ok(()) => return,
        Err(TestError::Fail(reason, input)) => {
            format!("{reason}\nsmallest failing input: {input:?}")
        }
        Err(TestError::Abort(reason)) => format!("proptest gave up: {reason}"),
    };
    let replay = replay_command("TEST_SEED", &seed.to_string());
    panic!("seed {seed} failed: {failure}\n{replay}");
}

fn report(seed: u64, message: &str) {
    let replay = replay_command("TEST_SEED", &seed.to_string());
    eprintln!("seed {seed} failed: {message}\n{replay}");
}

/// The text of a panic.
pub(crate) fn panic_message(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().copied();
    let text = text.or_else(|| panic.downcast_ref::<String>().map(String::as_str));
    text.unwrap_or("a panic without a message").to_owned()
}

/// The command that runs the current test again with one variable set. It names the test after
/// the current thread, so call it on the test's own thread.
pub(crate) fn replay_command(name: &str, value: &str) -> String {
    let package = variable("CARGO_PKG_NAME").unwrap_or_else(|| "<crate>".into());
    let binary = std::env::current_exe().ok();
    let binary = binary.as_deref().and_then(Path::file_stem);
    let binary = binary.and_then(|stem| stem.to_str()).map(without_hash);
    let target = match binary {
        // A unit test: the binary is named after the crate.
        Some(file) if file == package.replace('-', "_") => {
            let library = variable("CARGO_MANIFEST_DIR")
                .is_none_or(|dir| Path::new(&dir).join("src/lib.rs").exists());
            if library {
                "--lib".to_owned()
            } else {
                format!("--bin {package}")
            }
        }
        Some(file) => format!("--test {file}"),
        None => "--all-targets".to_owned(),
    };
    let thread = std::thread::current();
    let test = match thread.name() {
        Some(test) if test != "main" => format!("{test} -- --exact --nocapture"),
        _ => "-- --nocapture".to_owned(),
    };
    format!(
        "{name}={} cargo test -p {package} {target} {test}",
        quoted(value)
    )
}

/// `it_seeds-0123456789abcdef` without the hash that cargo adds.
fn without_hash(stem: &str) -> &str {
    match stem.rsplit_once('-') {
        Some((name, hash)) if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
            name
        }
        _ => stem,
    }
}

/// A word as a POSIX shell reads it back.
fn quoted(word: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_./-".contains(&b);
    if !word.is_empty() && word.bytes().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_follows_the_variables() {
        assert_eq!(plan(None, None, None, 3), [1, 2, 3]);
        assert_eq!(plan(None, Some(10), None, 2), [10, 11]);
        assert_eq!(plan(None, Some(10), Some(3), 100), [10, 11, 12]);
        assert_eq!(plan(None, None, Some(2), 100), [1, 2]);
        assert_eq!(plan(Some(0), Some(10), Some(3), 100), [0]);
        assert_eq!(plan(None, None, None, 0), [0u64; 0]);
    }

    #[test]
    #[should_panic(expected = "would run nothing")]
    fn plan_refuses_an_empty_run() {
        plan(None, None, Some(0), 10);
    }

    #[test]
    #[should_panic(expected = "past the last seed")]
    fn plan_refuses_seeds_past_the_end() {
        plan(None, Some(u64::MAX), Some(2), 10);
    }

    #[test]
    #[should_panic(expected = "TEST_SEEDS must be a whole number")]
    fn a_value_that_does_not_parse_stops_the_test() {
        parse("TEST_SEEDS", "many");
    }

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let draw = |seed| {
            let mut rng = TestRng::new(seed);
            (rng.next_u64(), rng.below(1_000), rng.bytes(9))
        };
        assert_eq!(draw(5), draw(5));
        assert_ne!(draw(5), draw(6));
    }

    #[test]
    fn numbers_stay_in_their_bounds_and_reach_them() {
        let mut rng = TestRng::new(1);
        let mut seen = [false; 5];
        for _ in 0..1_000 {
            seen[rng.index(5)] = true;
            assert!((7..9).contains(&rng.range(7, 9)));
            assert!(rng.below(u64::MAX) < u64::MAX);
            assert!(!rng.chance(0.0));
            assert!(rng.chance(1.0));
            assert!([1, 2, 3].contains(rng.pick(&[1, 2, 3])));
        }
        assert_eq!(seen, [true; 5]);
        assert_eq!(rng.range(u64::MAX - 1, u64::MAX), u64::MAX - 1);
        let heads = (0..10_000).filter(|_| rng.chance(0.25)).count();
        assert!((2_200..2_800).contains(&heads), "{heads}");
    }

    #[test]
    fn hashes_and_shell_words() {
        assert_eq!(without_hash("it_seeds-0123456789abcdef"), "it_seeds");
        assert_eq!(without_hash("it_seeds"), "it_seeds");
        assert_eq!(without_hash("a-b"), "a-b");
        assert_eq!(quoted("/a/b_c-1.2"), "/a/b_c-1.2");
        assert_eq!(quoted("/a b"), "'/a b'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
    }

    #[test]
    fn a_unit_test_replays_through_the_library() {
        let line = replay_command("TEST_SEED", "4");
        assert_eq!(
            line,
            "TEST_SEED=4 cargo test -p testkit --lib \
             seeds::tests::a_unit_test_replays_through_the_library -- --exact --nocapture"
        );
    }
}
