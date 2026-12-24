//! The histogram against a sorted list of the same values: every quantile is within 1%, merged
//! tables equal one table of everything, and no value makes it panic.
//!
//! `TEST_SEED=<n>` runs one seed, `TEST_SEEDS` seeds are run from `TEST_SEED_START`, as
//! `testkit` does for the other crates. `bench` has no development dependencies.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use bench::latency::Histogram;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng as _};

const DEFAULT_SEEDS: u64 = 200;

fn seeds() -> Vec<u64> {
    let number = |name: &str| {
        let text = std::env::var(name).ok()?;
        Some(
            text.parse()
                .unwrap_or_else(|_| panic!("{name} is {text:?}")),
        )
    };
    if let Some(seed) = number("TEST_SEED") {
        return vec![seed];
    }
    let start: u64 = number("TEST_SEED_START").unwrap_or(1);
    let count = number("TEST_SEEDS").unwrap_or(DEFAULT_SEEDS);
    assert!(count > 0, "TEST_SEEDS=0 would run nothing and pass");
    (start..start.saturating_add(count)).collect()
}

/// Runs `check` for each seed, and on a failure prints the command that runs its seed again.
fn for_each_seed(test: &str, check: impl Fn(&mut ChaCha8Rng)) {
    for seed in seeds() {
        let run = std::panic::AssertUnwindSafe(|| check(&mut ChaCha8Rng::seed_from_u64(seed)));
        if let Err(panic) = std::panic::catch_unwind(run) {
            eprintln!(
                "seed {seed} failed\nTEST_SEED={seed} cargo test -p bench --test prop_latency \
                 {test} -- --exact --nocapture"
            );
            std::panic::resume_unwind(panic);
        }
    }
}

fn below(rng: &mut ChaCha8Rng, n: u64) -> u64 {
    ((u128::from(rng.next_u64()) * u128::from(n)) >> 64) as u64
}

/// Values below 2^40 of one of several shapes: every power of two, a narrow band, a few values
/// again and again, or small numbers.
fn values(rng: &mut ChaCha8Rng) -> Vec<u64> {
    let count = match below(rng, 4) {
        0 => below(rng, 25),
        1 => below(rng, 1_100),
        2 => 9_990 + below(rng, 20),
        _ => below(rng, 30_000),
    };
    let shape = below(rng, 4);
    let centre = 1 + below(rng, 1 << 39);
    let few = [below(rng, 300), below(rng, 1 << 20), below(rng, 1 << 40)];
    (0..count)
        .map(|_| match shape {
            0 => {
                let bits = below(rng, 40) + 1;
                below(rng, 1 << bits)
            }
            1 => centre + below(rng, 1 + centre / 50),
            2 => few[below(rng, 3) as usize],
            _ => below(rng, 300),
        })
        .collect()
}

fn of(values: &[u64]) -> Histogram {
    let mut histogram = Histogram::new();
    for value in values {
        histogram.record(*value);
    }
    histogram
}

#[test]
fn every_quantile_is_within_one_percent() {
    for_each_seed("every_quantile_is_within_one_percent", |rng| {
        let mut values = values(rng);
        let histogram = of(&values);
        values.sort_unstable();
        let n = values.len();
        let random = below(rng, 1_000_001) as f64 / 1_000_000.0;
        for q in [0.0, 0.01, 0.25, 0.5, 0.75, 0.9, 0.99, 0.999, 1.0, random] {
            // The nearest-rank definition: the rank is q * n, rounded up.
            let rank = ((q * n as f64 - 1e-6).ceil().max(1.0) as usize).min(n);
            let got = histogram.quantile(q);
            if n - (q * n as f64 - 1e-6).ceil().max(0.0) as usize >= 10 {
                let exact = values[rank - 1];
                let got = got.unwrap_or_else(|| panic!("q {q} of {n} values is None"));
                assert!(
                    got.abs_diff(exact) * 100 <= exact,
                    "q {q} of {n} values: {got} against {exact}"
                );
                assert!(got <= values[n - 1], "q {q}: {got} above the largest value");
            } else {
                assert_eq!(got, None, "q {q} of {n} values");
            }
        }
        assert_eq!(histogram.count(), n as u64);
        assert_eq!(histogram.max(), values.last().copied());
        let mean = (n > 0).then(|| values.iter().sum::<u64>() as f64 / n as f64);
        assert_eq!(histogram.mean(), mean);
    });
}

#[test]
fn merging_equals_recording_everything_in_one_table() {
    for_each_seed("merging_equals_recording_everything_in_one_table", |rng| {
        let mut values = values(rng);
        // Some seeds hold values too large for the table as well.
        if below(rng, 2) == 0 {
            values.extend([1 << 40, (1 << 40) + below(rng, 1 << 40)]);
        }
        let parts = 1 + below(rng, 5) as usize;
        let mut split = vec![Vec::new(); parts];
        for value in &values {
            split[below(rng, parts as u64) as usize].push(*value);
        }
        let mut merged = Histogram::new();
        for part in &split {
            merged.merge(&of(part));
        }
        let whole = of(&values);
        assert_eq!(merged.buckets(), whole.buckets(), "{parts} parts");
        assert_eq!(merged.count(), whole.count());
        assert_eq!(merged.quantile(0.5), whole.quantile(0.5));
        let back = Histogram::from_buckets(&whole.buckets()).unwrap();
        assert_eq!(back.buckets(), whole.buckets());
    });
}

#[test]
fn the_extremes_do_not_panic() {
    let mut histogram = Histogram::new();
    for value in [0, 1 << 40, u64::MAX] {
        for _ in 0..20 {
            histogram.record(value);
        }
    }
    let other = histogram.clone();
    histogram.merge(&other);
    assert_eq!(histogram.count(), 120);
    assert_eq!(histogram.max(), Some(u64::MAX));
    // The sum stops at its largest value and does not wrap.
    assert_eq!(histogram.mean(), Some(u64::MAX as f64 / 120.0));
    assert_eq!(histogram.quantile(0.0), Some(0));
    // 2^40 and above share the last bucket, whose middle is below 2^40.
    let high = histogram.quantile(0.9).unwrap();
    assert!(high < 1 << 40 && high > (1 << 40) - (1 << 32), "{high}");
    assert_eq!(histogram.buckets().clamped, 80);
}
