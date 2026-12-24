//! The load at a fixed rate, on a clock the test moves: a planted stall shows, a server that is
//! too slow is called saturated, an error stops the load and the warm-up is not counted.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::Error;
use bench::measure::{ManualClock, OpenLoop, Worker, open_loop_manual};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SERVICE: Duration = Duration::from_micros(100);

fn load(warm_up: u64, min_time: u64, runs: u32) -> OpenLoop {
    OpenLoop {
        metric: "point_read".into(),
        system: "test".into(),
        rate_per_sec: 1_000.0,
        workers: 4,
        warm_up: Duration::from_secs(warm_up),
        min_time: Duration::from_secs(min_time),
        runs,
    }
}

/// Workers of a server that serves all of them at once, each request in 100 microseconds, and
/// stops answering from `stall.0` to `stall.1`.
fn server(
    clock: &Arc<ManualClock>,
    stall: (Duration, Duration),
) -> impl Fn(usize) -> base::Result<Worker> {
    let clock = clock.clone();
    move |_| {
        let clock = clock.clone();
        Ok(Box::new(move |_| {
            if (stall.0..stall.1).contains(&clock.now()) {
                clock.sleep_until(stall.1);
            }
            clock.sleep(SERVICE);
            Ok(())
        }))
    }
}

const NO_STALL: (Duration, Duration) = (Duration::ZERO, Duration::ZERO);

fn near(figure: Option<f64>, duration: Duration) -> bool {
    let want = duration.as_nanos() as f64;
    figure.is_some_and(|got| (got - want).abs() <= want / 100.0)
}

#[test]
fn a_stall_of_one_second_shows_in_the_p99() {
    let clock = Arc::new(ManualClock::new());
    let stall = (Duration::from_secs(5), Duration::from_secs(6));
    let load = open_loop_manual(&load(0, 10, 1), &clock, &server(&clock, stall)).unwrap();
    // The 1,000 requests due in the stall waited for it: the 100th worst of 10,000 waited most
    // of a second. A load that waits for each answer would have seen 4 slow requests.
    let p99 = load.metric.p99.unwrap();
    assert!(p99 > 100e6, "p99 {p99}");
    assert!(near(load.metric.p50, SERVICE), "{:?}", load.metric);
    assert_eq!(load.metric.samples, 10_000);
    assert_eq!(load.metric.runs, vec![p99]);
    // The server caught up afterwards, so its latencies stand.
    assert!(!load.saturated, "{load:?}");
}

#[test]
fn a_server_that_is_quick_enough_is_not_saturated() {
    let clock = Arc::new(ManualClock::new());
    let load = open_loop_manual(&load(1, 10, 3), &clock, &server(&clock, NO_STALL)).unwrap();
    assert!(!load.saturated, "{load:?}");
    assert_eq!((load.offered, load.achieved), (1_000.0, 1_000.0));
    assert_eq!(load.metric.samples, 30_000);
    assert_eq!(load.metric.runs.len(), 3);
    for figure in [load.metric.p50, load.metric.p99, load.metric.p999] {
        assert!(near(figure, SERVICE), "{:?}", load.metric);
    }
    assert_eq!(load.metric.mean, Some(100_000.0));
    // Three runs of 11 seconds of the clock's time, one after the other.
    assert!(clock.now() >= Duration::from_secs(33), "{:?}", clock.now());
}

#[test]
fn each_run_is_separate_and_the_figures_are_of_all_of_them() {
    let clock = Arc::new(ManualClock::new());
    // Each run of 10 seconds follows the one before. The stall falls into the second.
    let stall = (Duration::from_secs(15), Duration::from_secs(16));
    let load = open_loop_manual(&load(0, 10, 3), &clock, &server(&clock, stall)).unwrap();
    let runs = &load.metric.runs;
    assert_eq!(runs.len(), 3);
    assert!(near(Some(runs[0]), SERVICE), "{runs:?}");
    assert!(runs[1] > 100e6, "{runs:?}");
    assert!(near(Some(runs[2]), SERVICE), "{runs:?}");
    // A thirtieth of all requests waited, so the p99 of the merged table shows it too.
    assert!(load.metric.p99.unwrap() > 100e6, "{:?}", load.metric);
    assert_eq!(load.metric.samples, 30_000);
}

#[test]
fn a_server_at_half_the_offered_rate_is_saturated() {
    let clock = Arc::new(ManualClock::new());
    // One server for all workers, which takes 2 ms for each request: 500 a second.
    let free = Arc::new(Mutex::new(Duration::ZERO));
    let load = open_loop_manual(&load(0, 10, 1), &clock, &|_| {
        let (clock, free) = (clock.clone(), free.clone());
        Ok(Box::new(move |_| {
            let done = {
                let mut free = free.lock().unwrap();
                *free = (*free).max(clock.now()) + Duration::from_millis(2);
                *free
            };
            clock.sleep_until(done);
            Ok(())
        }))
    })
    .unwrap();
    assert!(load.saturated, "{load:?}");
    assert!((load.achieved - 500.0).abs() < 5.0, "{load:?}");
    assert_eq!(load.metric.samples, 10_000);
}

#[test]
fn an_error_stops_the_load() {
    let clock = Arc::new(ManualClock::new());
    let served = Arc::new(AtomicU64::new(0));
    let result = open_loop_manual(&load(0, 10, 3), &clock, &|_| {
        let (clock, served) = (clock.clone(), served.clone());
        Ok(Box::new(move |i| {
            clock.sleep(SERVICE);
            served.fetch_add(1, Ordering::SeqCst);
            match i {
                100 => Err(Error::ShuttingDown),
                // A later error does not replace the first.
                101.. => Err(Error::Cancelled),
                _ => Ok(()),
            }
        }))
    });
    assert!(matches!(result, Err(Error::ShuttingDown)), "{result:?}");
    // Of 30,000 requests, at most one for each other worker was served after the failed one.
    let served = served.load(Ordering::SeqCst);
    assert!((101..=104).contains(&served), "{served} served");
}

#[test]
fn requests_due_in_the_warm_up_are_run_and_not_counted() {
    let clock = Arc::new(ManualClock::new());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let load = open_loop_manual(&load(2, 3, 1), &clock, &|_| {
        let (clock, seen) = (clock.clone(), seen.clone());
        Ok(Box::new(move |i| {
            seen.lock().unwrap().push(i);
            // Three times slower in the warm-up, and still fast enough to keep up.
            let service = if i < 2_000 { 3_000 } else { 100 };
            clock.sleep(Duration::from_micros(service));
            Ok(())
        }))
    })
    .unwrap();
    assert_eq!(load.metric.samples, 3_000);
    assert_eq!(load.metric.mean, Some(100_000.0));
    assert!(!load.saturated, "{load:?}");
    let mut seen = seen.lock().unwrap().clone();
    seen.sort_unstable();
    assert_eq!(seen, (0..5_000).collect::<Vec<u64>>());
}
