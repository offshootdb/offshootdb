//! The seed helpers, seen from outside: a planted failure is replayed by the line it prints.

// Tests start processes and read variables (contracts A3).
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use proptest::prelude::*;
use std::process::{Command, Output};
use testkit::{first_failure, for_each_seed, run_prop, seeds};

/// Set in a child process: the test then plants its failure.
const PLANT: &str = "IT_SEEDS_PLANT";

fn planted() -> bool {
    std::env::var_os(PLANT).is_some()
}

/// A command without the variables that change which seeds run.
fn clean(program: &str) -> Command {
    let mut command = Command::new(program);
    for name in ["TEST_SEED", "TEST_SEEDS", "TEST_SEED_START", PLANT] {
        command.env_remove(name);
    }
    command
}

/// This test binary again, running one test.
fn child(test: &str, variables: &[(&str, &str)]) -> Output {
    let binary = std::env::current_exe().unwrap();
    clean(binary.to_str().unwrap())
        .args([test, "--exact", "--nocapture"])
        .envs(variables.iter().copied())
        .output()
        .unwrap()
}

/// A printed line as a person would paste it.
fn paste(line: &str) -> Output {
    clean("sh")
        .args(["-c", line])
        .env(PLANT, "1")
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    format!("{out}\n{err}")
}

fn replay_line(output: &str) -> &str {
    let line = output.lines().find(|line| line.starts_with("TEST_SEED="));
    line.unwrap_or_else(|| panic!("no replay line in:\n{output}"))
}

fn runs(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("running seed "))
        .collect()
}

#[test]
fn a_failing_seed_is_replayed_by_the_printed_line() {
    if planted() {
        for_each_seed(10, |seed| {
            eprintln!("running seed {seed}");
            assert!(seed != 7, "planted failure");
        });
        return;
    }
    let first = child(
        "a_failing_seed_is_replayed_by_the_printed_line",
        &[(PLANT, "1")],
    );
    let output = text(&first);
    assert!(!first.status.success(), "{output}");
    assert!(
        output.contains("seed 7 failed: planted failure"),
        "{output}"
    );
    assert_eq!(runs(&output), ["1", "2", "3", "4", "5", "6", "7"]);
    let line = replay_line(&output);
    assert_eq!(
        line,
        "TEST_SEED=7 cargo test -p testkit --test it_seeds \
         a_failing_seed_is_replayed_by_the_printed_line -- --exact --nocapture"
    );

    let again = paste(line);
    let output = text(&again);
    assert!(!again.status.success(), "{output}");
    assert!(
        output.contains("seed 7 failed: planted failure"),
        "{output}"
    );
    assert_eq!(runs(&output), ["7"], "{output}");
    assert_eq!(replay_line(&output), line);
}

#[test]
fn a_failing_property_is_shrunk_and_replayed_by_the_printed_line() {
    if planted() {
        run_prop(256, 0u32..1_000_000, |n| {
            prop_assert!(n < 1_000, "too large");
            Ok(())
        });
        return;
    }
    let first = child(
        "a_failing_property_is_shrunk_and_replayed_by_the_printed_line",
        &[(PLANT, "1"), ("TEST_SEED", "3")],
    );
    let output = text(&first);
    assert!(!first.status.success(), "{output}");
    assert!(
        output.contains("smallest failing input: 1000\n"),
        "{output}"
    );
    let line = replay_line(&output);
    assert_eq!(
        line,
        "TEST_SEED=3 cargo test -p testkit --test it_seeds \
         a_failing_property_is_shrunk_and_replayed_by_the_printed_line -- --exact --nocapture"
    );

    let again = paste(line);
    let output = text(&again);
    assert!(!again.status.success(), "{output}");
    assert!(output.contains("seed 3 failed: "), "{output}");
    assert!(
        output.contains("smallest failing input: 1000\n"),
        "{output}"
    );
}

#[test]
fn a_passing_property_runs_all_its_cases() {
    let cases = std::cell::Cell::new(0);
    run_prop(50, 0u8..10, |n| {
        cases.set(cases.get() + 1);
        prop_assert!(n < 10);
        Ok(())
    });
    assert_eq!(cases.get(), 50);
}

#[test]
fn the_variables_choose_the_seeds() {
    if planted() {
        println!("seeds {:?}", seeds(3));
        return;
    }
    let ask = |variables: &[(&str, &str)]| {
        let mut all = vec![(PLANT, "1")];
        all.extend_from_slice(variables);
        child("the_variables_choose_the_seeds", &all)
    };
    let shows = |variables: &[(&str, &str)], expected: &str| {
        let output = text(&ask(variables));
        assert!(output.contains(expected), "{variables:?}: {output}");
    };
    shows(&[], "seeds [1, 2, 3]");
    shows(&[("TEST_SEEDS", "2")], "seeds [1, 2]");
    shows(&[("TEST_SEED_START", "40")], "seeds [40, 41, 42]");
    shows(
        &[("TEST_SEED_START", "40"), ("TEST_SEEDS", "1")],
        "seeds [40]",
    );
    shows(&[("TEST_SEED", "9"), ("TEST_SEEDS", "5")], "seeds [9]");
    for bad in [
        ("TEST_SEED", "nine"),
        ("TEST_SEEDS", ""),
        ("TEST_SEED_START", "-1"),
    ] {
        let output = ask(&[bad]);
        assert!(!output.status.success(), "{bad:?} was accepted");
        assert!(text(&output).contains("must be a whole number"), "{bad:?}");
    }
}

#[test]
fn first_failure_returns_the_first_failing_seed() {
    if planted() {
        let found = first_failure(100, |seed| assert!(seed < 30, "seed {seed} is high"));
        println!("found {found:?}");
        return;
    }
    let ask = |variables: &[(&str, &str)]| {
        let mut all = vec![(PLANT, "1")];
        all.extend_from_slice(variables);
        text(&child("first_failure_returns_the_first_failing_seed", &all))
    };
    let output = ask(&[]);
    assert!(
        output.contains(r#"found Some((30, "seed 30 is high"))"#),
        "{output}"
    );
    assert!(
        replay_line(&output).starts_with("TEST_SEED=30 "),
        "{output}"
    );
    // A short run of the whole suite must not hide a planted bug.
    let output = ask(&[("TEST_SEEDS", "5"), ("TEST_SEED_START", "500")]);
    assert!(output.contains("found Some((30, "), "{output}");
    let output = ask(&[("TEST_SEED", "44")]);
    assert!(output.contains("found Some((44, "), "{output}");
    let output = ask(&[("TEST_SEED", "2")]);
    assert!(output.contains("found None"), "{output}");
}

#[test]
fn first_failure_is_none_when_every_seed_passes() {
    assert_eq!(first_failure(20, |_| {}), None);
}
