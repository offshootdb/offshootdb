//! Latency under a fixed rate of requests, and throughput.
//!
//! The load is open: request `i` is due at `start + i / rate`, whether or not the system has
//! answered the ones before it, and its latency is counted from that moment. A stall therefore
//! shows in every request it delays. A load that waits for each answer before it asks again
//! leaves them out, which Gil Tene calls coordinated omission.

use crate::latency::Histogram;
use crate::record::{Better, Metric};
use base::{Error, Result};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A worker sleeps until this long before a request is due, and spins for the rest.
const SPIN: Duration = Duration::from_micros(50);
/// From the start of a run to its first request, so that every worker is there for it.
const LEAD: Duration = Duration::from_millis(1);
/// A run that finishes less than this part of the offered rate did not keep up.
const KEPT_UP: f64 = 0.98;

/// One worker's way to serve request number `i`.
pub type Worker = Box<dyn FnMut(u64) -> Result<()> + Send>;

#[derive(Clone, Debug)]
pub struct OpenLoop {
    pub metric: String,
    pub system: String,
    pub rate_per_sec: f64,
    pub workers: usize,
    pub warm_up: Duration,
    pub min_time: Duration,
    pub runs: u32,
}

/// What a load at a fixed rate gave.
#[derive(Clone, Debug)]
pub struct Load {
    /// Requests per second.
    pub offered: f64,
    /// The rate at which the counted requests were finished, in the worst run.
    pub achieved: f64,
    /// The system could not keep up, so its latencies mean nothing.
    pub saturated: bool,
    pub metric: Metric,
}

#[derive(Clone, Debug)]
pub struct Throughput {
    pub metric: String,
    pub system: String,
    pub unit: String,
    pub warm_up: Duration,
    pub min_time: Duration,
    pub runs: u32,
}

/// Where the time of a measurement comes from.
trait Time: Sync {
    /// The time since a fixed point.
    fn now(&self) -> Duration;
    /// Returns once `now` has reached `moment`.
    fn wait_until(&self, moment: Duration);
    /// `workers` more threads are going to wait on this clock.
    fn join(&self, _workers: usize) {}
    /// One of them is done.
    fn leave(&self) {}
}

/// The computer's own clock.
struct Real {
    origin: Instant,
}

impl Real {
    fn new() -> Real {
        Real {
            origin: Instant::now(),
        }
    }
}

impl Time for Real {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    fn wait_until(&self, moment: Duration) {
        if let Some(sleep) = moment.checked_sub(self.now().saturating_add(SPIN)) {
            std::thread::sleep(sleep);
        }
        while self.now() < moment {
            std::hint::spin_loop();
        }
    }
}

/// A clock that moves only when it is waited for, so that a test needs no quiet machine.
///
/// Under [`open_loop_manual`] it is a simulation: once every worker waits, time jumps to the
/// first moment one of them waits for. A worker says how long its work takes by calling
/// [`ManualClock::sleep`]. A worker that waits here while it holds a lock that another worker
/// wants stops the clock for good.
#[derive(Debug, Default)]
pub struct ManualClock {
    state: Mutex<Manual>,
    moved: Condvar,
}

#[derive(Debug, Default)]
struct Manual {
    now: Duration,
    /// The workers that take part.
    workers: usize,
    /// Those of them that are not waiting. Time stands still while there is one.
    running: usize,
    /// The moments waited for, and by how many.
    waiting: BTreeMap<Duration, usize>,
}

impl ManualClock {
    pub fn new() -> ManualClock {
        ManualClock::default()
    }

    /// The time since the clock was made.
    pub fn now(&self) -> Duration {
        self.state().now
    }

    /// Lets `by` pass for the caller, as work that takes that long does.
    pub fn sleep(&self, by: Duration) {
        self.wait_until(self.now().saturating_add(by));
    }

    /// Returns once the clock has reached `moment`.
    pub fn sleep_until(&self, moment: Duration) {
        self.wait_until(moment);
    }

    fn state(&self) -> MutexGuard<'_, Manual> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn advance_if_all_wait(&self, state: &mut Manual) {
        if state.running == 0
            && let Some((moment, waiters)) = state.waiting.pop_first()
        {
            state.now = moment;
            state.running = waiters;
            self.moved.notify_all();
        }
    }
}

impl Time for ManualClock {
    fn now(&self) -> Duration {
        ManualClock::now(self)
    }

    fn wait_until(&self, moment: Duration) {
        let mut state = self.state();
        if state.now >= moment {
            return;
        }
        // With no workers there is nobody to wait for.
        if state.workers == 0 {
            state.now = moment;
            return;
        }
        *state.waiting.entry(moment).or_default() += 1;
        state.running = state.running.saturating_sub(1);
        self.advance_if_all_wait(&mut state);
        while state.now < moment {
            let woken = self.moved.wait(state);
            state = woken.unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn join(&self, workers: usize) {
        let mut state = self.state();
        state.workers += workers;
        state.running += workers;
    }

    fn leave(&self) {
        let mut state = self.state();
        state.workers = state.workers.saturating_sub(1);
        state.running = state.running.saturating_sub(1);
        self.advance_if_all_wait(&mut state);
    }
}

/// Starts each request at the time it is due, and measures from that time. `make` is called
/// once for each worker, with its number.
///
/// Requests are numbered from 0 in each run. Those due before `warm_up + min_time` are run, and
/// those due from `warm_up` on are counted. The first error from a worker is returned.
///
/// The metric is what was measured, saturated or not; [`crate::report::add_load`] puts it into a
/// record without the latencies that mean nothing. A run with fewer than 1,000 counted requests
/// has no p99, and adds nothing to `Metric.runs`.
pub fn open_loop(cfg: &OpenLoop, make: &dyn Fn(usize) -> Result<Worker>) -> Result<Load> {
    Ok(open_loop_with_latencies(cfg, make)?.0)
}

/// [`open_loop`] on a clock that a test moves.
pub fn open_loop_manual(
    cfg: &OpenLoop,
    clock: &ManualClock,
    make: &dyn Fn(usize) -> Result<Worker>,
) -> Result<Load> {
    Ok(load_on(clock, cfg, make)?.0)
}

/// [`open_loop`], with the table that the metric's figures come from, for a caller that merges
/// several loads.
pub(crate) fn open_loop_with_latencies(
    cfg: &OpenLoop,
    make: &dyn Fn(usize) -> Result<Worker>,
) -> Result<(Load, Histogram)> {
    load_on(&Real::new(), cfg, make)
}

/// Whether a rate that was achieved means that the offered one was kept up.
pub(crate) fn saturated(offered: f64, achieved: f64) -> bool {
    achieved < KEPT_UP * offered
}

fn load_on<T: Time>(
    time: &T,
    cfg: &OpenLoop,
    make: &dyn Fn(usize) -> Result<Worker>,
) -> Result<(Load, Histogram)> {
    let end = checked_end(cfg)?;
    let mut workers = (0..cfg.workers).map(make).collect::<Result<Vec<_>>>()?;
    let mut latencies = Histogram::new();
    let mut runs = Vec::new();
    let mut achieved = cfg.rate_per_sec;
    for _ in 0..cfg.runs {
        let start = time.now().saturating_add(LEAD);
        let run = one_run(time, cfg, start, end, &mut workers)?;
        // A run lasts at least `min_time`, however soon the last request was answered.
        time.wait_until(start.saturating_add(end));
        // The counted requests were offered over `min_time`. Finishing them took as long, or
        // longer when the system fell behind.
        let took = run.last.saturating_sub(start.saturating_add(cfg.warm_up));
        let took = took.max(cfg.min_time);
        let ratio = cfg.min_time.as_secs_f64() / took.as_secs_f64();
        achieved = achieved.min(cfg.rate_per_sec * ratio);
        if let Some(p99) = run.latencies.quantile(0.99) {
            runs.push(p99 as f64);
        }
        latencies.merge(&run.latencies);
    }
    let figure = |q| latencies.quantile(q).map(|ns| ns as f64);
    let load = Load {
        offered: cfg.rate_per_sec,
        achieved,
        saturated: saturated(cfg.rate_per_sec, achieved),
        metric: Metric {
            name: cfg.metric.clone(),
            system: cfg.system.clone(),
            unit: "nanos".to_owned(),
            p50: figure(0.5),
            p99: figure(0.99),
            p999: figure(0.999),
            mean: latencies.mean(),
            samples: latencies.count(),
            runs,
        },
    };
    Ok((load, latencies))
}

/// When a run's last request is due, after its start; refuses what cannot be measured.
fn checked_end(cfg: &OpenLoop) -> Result<Duration> {
    let invalid = |why: &str| {
        Error::InvalidArgument(format!("the load {} of {}: {why}", cfg.metric, cfg.system))
    };
    if !(cfg.rate_per_sec.is_finite() && cfg.rate_per_sec > 0.0) {
        return Err(invalid("the rate must be a number above 0"));
    }
    if cfg.workers == 0 || cfg.runs == 0 || cfg.min_time.is_zero() {
        return Err(invalid("workers, runs and min_time must not be 0"));
    }
    let end = cfg.warm_up.checked_add(cfg.min_time);
    let end = end.ok_or_else(|| invalid("warm_up and min_time are too long"))?;
    let first = (cfg.warm_up.as_secs_f64() * cfg.rate_per_sec).ceil() as u64;
    if due(first, cfg.rate_per_sec).is_none_or(|due| due >= end) {
        return Err(invalid("no request is due in min_time at this rate"));
    }
    Ok(end)
}

/// How long after the start of a run request `i` is due.
fn due(i: u64, rate_per_sec: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(i as f64 / rate_per_sec).ok()
}

/// What one run gave.
struct Run {
    latencies: Histogram,
    /// When the last counted request was finished.
    last: Duration,
}

/// What the workers of a run share.
#[derive(Default)]
struct Shared {
    next: AtomicU64,
    stop: AtomicBool,
    failed: Mutex<Option<Error>>,
}

impl Shared {
    /// Stops the load. The first error is the one that is kept.
    fn fail(&self, error: Error) {
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        failed.get_or_insert(error);
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Takes a worker off the clock when its thread ends, however it ends.
struct Leaving<'a, T: Time> {
    time: &'a T,
    stop: &'a AtomicBool,
}

impl<T: Time> Drop for Leaving<'_, T> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.stop.store(true, Ordering::SeqCst);
        }
        self.time.leave();
    }
}

fn one_run<T: Time>(
    time: &T,
    cfg: &OpenLoop,
    start: Duration,
    end: Duration,
    workers: &mut [Worker],
) -> Result<Run> {
    let shared = Shared::default();
    time.join(workers.len());
    let served: Vec<Run> = std::thread::scope(|scope| {
        let threads: Vec<_> = workers
            .iter_mut()
            .map(|worker| scope.spawn(|| serve(time, cfg, start, end, &shared, worker)))
            .collect();
        threads
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|p| std::panic::resume_unwind(p))
            })
            .collect()
    });
    let failed = shared.failed.into_inner();
    if let Some(error) = failed.unwrap_or_else(PoisonError::into_inner) {
        return Err(error);
    }
    let mut run = Run {
        latencies: Histogram::new(),
        last: Duration::ZERO,
    };
    for worker in served {
        run.latencies.merge(&worker.latencies);
        run.last = run.last.max(worker.last);
    }
    Ok(run)
}

/// One worker: takes the next request, waits until it is due and serves it, until none is left.
fn serve<T: Time>(
    time: &T,
    cfg: &OpenLoop,
    start: Duration,
    end: Duration,
    shared: &Shared,
    worker: &mut Worker,
) -> Run {
    let _leaving = Leaving {
        time,
        stop: &shared.stop,
    };
    let mut run = Run {
        latencies: Histogram::new(),
        last: Duration::ZERO,
    };
    while !shared.stop.load(Ordering::SeqCst) {
        let i = shared.next.fetch_add(1, Ordering::SeqCst);
        let Some(offset) = due(i, cfg.rate_per_sec).filter(|offset| *offset < end) else {
            break;
        };
        let due = start.saturating_add(offset);
        // A request that is late starts at once.
        time.wait_until(due);
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        let served = worker(i);
        let finished = time.now();
        match served {
            // From when it was due, never from when it started.
            Ok(()) if offset >= cfg.warm_up => {
                let latency = finished.saturating_sub(due).as_nanos();
                run.latencies
                    .record(u64::try_from(latency).unwrap_or(u64::MAX));
                run.last = run.last.max(finished);
            }
            Ok(()) => {}
            Err(error) => shared.fail(error),
        }
    }
    run
}

/// Calls `op` again and again; it returns how many units it did.
///
/// Each run first calls `op` until `warm_up` has passed, then until `min_time` has passed and at
/// least once, and gives the units of those calls per second. `samples` is how many calls were
/// counted.
pub fn throughput(cfg: &Throughput, op: &mut dyn FnMut() -> Result<u64>) -> Result<Metric> {
    throughput_on(&Real::new(), cfg, op)
}

fn throughput_on<T: Time>(
    time: &T,
    cfg: &Throughput,
    op: &mut dyn FnMut() -> Result<u64>,
) -> Result<Metric> {
    let invalid = |why: &str| {
        Error::InvalidArgument(format!(
            "throughput {} of {}: {why}",
            cfg.metric, cfg.system
        ))
    };
    Better::of(&cfg.unit)?;
    if cfg.runs == 0 {
        return Err(invalid("runs must not be 0"));
    }
    let mut runs = Vec::new();
    let mut calls = 0u64;
    for _ in 0..cfg.runs {
        let warming = time.now();
        while time.now().saturating_sub(warming) < cfg.warm_up {
            op()?;
        }
        let start = time.now();
        let mut units = 0u64;
        let took = loop {
            units = units.saturating_add(op()?);
            calls = calls.saturating_add(1);
            let took = time.now().saturating_sub(start);
            if took >= cfg.min_time {
                break took;
            }
        };
        if took.is_zero() {
            return Err(invalid("the calls took no time that can be measured"));
        }
        runs.push(units as f64 / took.as_secs_f64());
    }
    Ok(Metric {
        name: cfg.metric.clone(),
        system: cfg.system.clone(),
        unit: cfg.unit.clone(),
        p50: None,
        p99: None,
        p999: None,
        mean: None,
        samples: calls,
        runs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn open(rate_per_sec: f64, workers: usize, min_time: Duration) -> OpenLoop {
        OpenLoop {
            metric: "point_read".into(),
            system: "test".into(),
            rate_per_sec,
            workers,
            warm_up: Duration::ZERO,
            min_time,
            runs: 1,
        }
    }

    fn through(warm_up: u64, min_time: u64, runs: u32) -> Throughput {
        Throughput {
            metric: "scan_rows".into(),
            system: "test".into(),
            unit: "per_second".into(),
            warm_up: Duration::from_millis(warm_up),
            min_time: Duration::from_millis(min_time),
            runs,
        }
    }

    #[test]
    fn a_load_that_cannot_be_measured_is_refused_before_any_worker_is_made() {
        let second = Duration::from_secs(1);
        let bad = [
            open(0.0, 1, second),
            open(-1.0, 1, second),
            open(f64::NAN, 1, second),
            open(f64::INFINITY, 1, second),
            open(1.0, 0, second),
            open(1.0, 1, Duration::ZERO),
            OpenLoop {
                runs: 0,
                ..open(1.0, 1, second)
            },
            // warm_up and min_time together are past what a Duration holds.
            OpenLoop {
                warm_up: Duration::MAX,
                ..open(1.0, 1, second)
            },
            // The first request after the warm-up is due past the end.
            OpenLoop {
                warm_up: Duration::from_millis(1),
                ..open(1.0, 1, Duration::from_millis(100))
            },
        ];
        for cfg in &bad {
            let result = open_loop(cfg, &|_| panic!("a worker was made for {cfg:?}"));
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{cfg:?}: {result:?}"
            );
        }
    }

    #[test]
    fn a_worker_that_cannot_be_made_ends_the_load() {
        let cfg = open(1_000.0, 2, Duration::from_secs(1));
        let result = open_loop(&cfg, &|number| match number {
            0 => Ok(Box::new(|_| panic!("a request was served"))),
            _ => Err(Error::Cancelled),
        });
        assert!(matches!(result, Err(Error::Cancelled)));
    }

    #[test]
    fn the_real_clock_starts_each_request_no_sooner_than_it_is_due() {
        let clock = Arc::new(Instant::now());
        let cfg = open(2_000.0, 2, Duration::from_millis(50));
        let early = Arc::new(AtomicU64::new(0));
        let started = Instant::now();
        let load = open_loop(&cfg, &|_| {
            let (clock, early) = (clock.clone(), early.clone());
            Ok(Box::new(move |i| {
                // The run starts after this test's clock, so no request can come sooner.
                if clock.elapsed() < Duration::from_micros(500 * i) {
                    early.fetch_add(1, Ordering::Relaxed);
                }
                Ok(())
            }))
        })
        .unwrap();
        assert!(started.elapsed() >= Duration::from_millis(50));
        assert_eq!(load.metric.samples, 100);
        assert_eq!(early.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn latency_is_counted_from_when_a_request_was_due() {
        // One worker takes 10 ms for requests due 1 ms apart. From its own start each takes
        // 10 ms; from when it was due, request i takes 10 + 9 i ms.
        let clock = Arc::new(ManualClock::new());
        let cfg = open(1_000.0, 1, Duration::from_secs(1));
        let load = open_loop_manual(&cfg, &clock, &|_| {
            let clock = clock.clone();
            Ok(Box::new(move |_| {
                clock.sleep(Duration::from_millis(10));
                Ok(())
            }))
        })
        .unwrap();
        assert_eq!(load.metric.samples, 1_000);
        assert_eq!(load.metric.mean, Some((10.0 + 9.0 * 499.5) * 1e6));
        assert!(load.saturated, "{load:?}");
        assert!((load.achieved - 100.0).abs() < 1.0, "{load:?}");
    }

    #[test]
    fn a_manual_clock_with_no_workers_jumps() {
        let clock = ManualClock::new();
        clock.sleep(Duration::from_secs(3));
        clock.sleep_until(Duration::from_secs(1));
        assert_eq!(clock.now(), Duration::from_secs(3));
    }

    #[test]
    fn throughput_counts_the_calls_after_the_warm_up() {
        let clock = ManualClock::new();
        let mut calls = 0;
        let metric = throughput_on(&clock, &through(100, 1_000, 3), &mut || {
            calls += 1;
            clock.sleep(Duration::from_millis(10));
            Ok(5)
        })
        .unwrap();
        // 10 calls of warm-up and 100 counted ones in each run.
        assert_eq!(calls, 330);
        assert_eq!(metric.samples, 300);
        assert_eq!(metric.runs, vec![500.0; 3]);
        assert_eq!((metric.p99, metric.mean), (None, None));
    }

    #[test]
    fn throughput_makes_at_least_one_full_call_in_each_run() {
        let clock = ManualClock::new();
        let metric = throughput_on(&clock, &through(0, 1, 2), &mut || {
            clock.sleep(Duration::from_secs(4));
            Ok(2)
        })
        .unwrap();
        assert_eq!(metric.runs, vec![0.5; 2]);
        assert_eq!(metric.samples, 2);
    }

    #[test]
    fn throughput_refuses_what_it_cannot_measure() {
        let clock = ManualClock::new();
        let still = throughput_on(&clock, &through(0, 0, 1), &mut || Ok(1));
        assert!(matches!(still, Err(Error::InvalidArgument(_))), "{still:?}");
        let none = throughput_on(&clock, &through(0, 0, 0), &mut || Ok(1));
        assert!(matches!(none, Err(Error::InvalidArgument(_))));
        let mut unknown = through(0, 0, 1);
        unknown.unit = "rows".into();
        let unknown = throughput_on(&clock, &unknown, &mut || Ok(1));
        assert!(matches!(unknown, Err(Error::InvalidArgument(_))));
        let failed = throughput(&through(0, 1_000, 1), &mut || Err(Error::Cancelled));
        assert!(matches!(failed, Err(Error::Cancelled)));
    }
}
