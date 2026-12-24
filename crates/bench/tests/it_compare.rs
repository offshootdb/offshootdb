//! What the comparison finds and what it leaves alone, over 1,000 seeded pairs of 5 runs with 1%
//! noise: a planted slowdown of 5% is found, and noise alone is not called a change.
//!
//! `TEST_SEED=<n>` draws the pairs from another seed. `bench` has no development dependencies,
//! so this does not use `testkit`.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use bench::compare::{Change, compare};
use bench::record::Metric;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng as _};

const PAIRS: u64 = 1_000;
const RUNS: usize = 5;
/// The standard deviation of a run, as a part of its true value.
const NOISE: f64 = 0.01;

fn seed() -> u64 {
    match std::env::var("TEST_SEED") {
        Ok(text) => text
            .parse()
            .unwrap_or_else(|_| panic!("TEST_SEED is {text:?}")),
        Err(_) => 1,
    }
}

/// A number from above 0 up to 1.
fn unit(rng: &mut ChaCha8Rng) -> f64 {
    ((rng.next_u64() >> 11) + 1) as f64 / (1u64 << 53) as f64
}

/// Five runs around `truth` with normal noise (Box and Muller, 1958).
fn runs(rng: &mut ChaCha8Rng, name: &str, measure: &str, truth: f64) -> Metric {
    let runs = (0..RUNS)
        .map(|_| {
            let radius = (-2.0 * unit(rng).ln()).sqrt();
            let normal = radius * (std::f64::consts::TAU * unit(rng)).cos();
            truth * (1.0 + NOISE * normal)
        })
        .collect();
    Metric {
        name: name.into(),
        system: "test".into(),
        unit: measure.into(),
        p50: None,
        p99: None,
        p999: None,
        mean: None,
        samples: RUNS as u64,
        runs,
    }
}

/// How many of the pairs are reported as `Slower` and as `Faster`, when `after` holds values
/// around `after` and `before` around `before`.
fn reported(measure: &str, before: f64, after: f64) -> (u64, u64) {
    let seed = seed();
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let (mut slower, mut faster) = (0, 0);
    for _ in 0..PAIRS {
        let old = runs(&mut rng, "m", measure, before);
        let new = runs(&mut rng, "m", measure, after);
        match compare(&old, &new).unwrap().change {
            Change::Slower => slower += 1,
            Change::Faster => faster += 1,
            Change::NoClearChange => {}
            Change::TooFewRuns => panic!("5 runs are enough (seed {seed})"),
        }
    }
    println!("seed {seed}: {measure} {before} to {after}: {slower} slower, {faster} faster");
    (slower, faster)
}

fn replay(test: &str) -> String {
    let seed = seed();
    format!(
        "seed {seed}; TEST_SEED={seed} cargo test -p bench --test it_compare {test} -- --exact \
         --nocapture"
    )
}

#[test]
fn a_planted_slowdown_of_five_percent_is_found() {
    let replay = replay("a_planted_slowdown_of_five_percent_is_found");
    // A latency 5% longer, and a rate 5% lower.
    for (measure, before, after) in [
        ("nanos", 1_000.0, 1_050.0),
        ("per_second", 1_050.0, 1_000.0),
    ] {
        let (slower, faster) = reported(measure, before, after);
        assert!(
            slower * 100 >= PAIRS * 95,
            "{measure}: {slower} of {PAIRS} found; {replay}"
        );
        assert_eq!(faster, 0, "{measure}; {replay}");
    }
}

#[test]
fn noise_alone_is_not_called_a_change() {
    let replay = replay("noise_alone_is_not_called_a_change");
    for measure in ["nanos", "per_second"] {
        let (slower, faster) = reported(measure, 1_000.0, 1_000.0);
        assert!(
            (slower + faster) * 100 <= PAIRS * 5,
            "{measure}: {slower} slower and {faster} faster of {PAIRS}; {replay}"
        );
    }
}

#[test]
fn four_runs_are_too_few() {
    let mut rng = ChaCha8Rng::seed_from_u64(seed());
    let mut before = runs(&mut rng, "m", "nanos", 1_000.0);
    let after = runs(&mut rng, "m", "nanos", 2_000.0);
    before.runs.truncate(4);
    for (old, new) in [(&before, &after), (&after, &before)] {
        assert_eq!(compare(old, new).unwrap().change, Change::TooFewRuns);
    }
}
