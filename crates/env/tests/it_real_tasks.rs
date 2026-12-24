//! Background tasks on real threads. Every wait has a deadline far beyond what it needs, so a
//! lost wake shows as a failure and not as a hang.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::{Error, Result};
use env::{Env, Mono, RealOptions, Step, TaskHandle, real_with, task_fn};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SECOND: u64 = 1_000_000_000;

/// An `Env` with a data folder of its own, removed afterwards.
struct Machine {
    env: Env,
    dir: PathBuf,
}

impl Machine {
    fn new() -> Machine {
        Machine::with(RealOptions::default())
    }

    fn with(opts: RealOptions) -> Machine {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "env-tasks-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        let (env, _) = real_with(&dir, opts).unwrap();
        Machine { env, dir }
    }

    /// The moment `nanos` from now.
    fn after(&self, nanos: u64) -> Mono {
        Mono(self.env.clock.mono().0 + nanos)
    }

    fn wait(&self, mut ready: impl FnMut() -> bool) -> Result<()> {
        let deadline = self.after(10 * SECOND);
        let result = self.env.tasks.wait_until(&mut ready, Some(deadline));
        // A waiter whose wake was lost sleeps until the deadline, looks once more, finds its
        // condition true and succeeds. So success alone proves nothing.
        if result.is_ok() {
            let now = self.env.clock.mono();
            assert!(now < deadline, "slept until the deadline: a wake was lost");
        }
        result
    }

    fn spawn(&self, step: impl FnMut() -> Result<Step> + Send + 'static) -> TaskHandle {
        self.env.tasks.spawn(task_fn("test", step))
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 1,000 times: ask a sleeping task for one thing, wake it and wait for the answer.
fn ping_pong(idle: fn(Mono) -> Step) {
    let machine = Machine::new();
    let asked = Arc::new(AtomicU64::new(0));
    let answered = Arc::new(AtomicU64::new(0));
    let far = machine.after(3600 * SECOND);
    let task = {
        let (asked, answered) = (asked.clone(), answered.clone());
        machine.spawn(move || {
            let want = asked.load(Ordering::Acquire);
            if answered.load(Ordering::Relaxed) < want {
                answered.store(want, Ordering::Release);
                return Ok(Step::Worked);
            }
            // Room for a wake to arrive between the look above and the sleep.
            for _ in 0..want % 64 {
                std::thread::yield_now();
            }
            Ok(idle(far))
        })
    };
    for round in 1..=1_000 {
        asked.store(round, Ordering::Release);
        machine.env.tasks.wake(task.id());
        machine
            .wait(|| answered.load(Ordering::Acquire) == round)
            .unwrap_or_else(|error| panic!("round {round}: {error}"));
    }
    task.stop().unwrap();
}

#[test]
fn a_thousand_wakes_of_an_idle_task_are_all_heard() {
    ping_pong(|_| Step::Idle);
}

#[test]
fn a_thousand_wakes_of_a_task_with_a_timer_are_all_heard() {
    ping_pong(Step::IdleUntil);
}

#[test]
fn progress_between_a_look_and_the_sleep_is_not_missed() {
    let machine = Machine::new();
    let asked = Arc::new(AtomicBool::new(false));
    let answered = Arc::new(AtomicBool::new(false));
    let task = {
        let (asked, answered) = (asked.clone(), answered.clone());
        machine.spawn(move || {
            if asked.load(Ordering::Acquire) && !answered.load(Ordering::Relaxed) {
                answered.store(true, Ordering::Release);
                return Ok(Step::Worked);
            }
            Ok(Step::Idle)
        })
    };
    let mut first = true;
    let result = machine.wait(|| {
        if !std::mem::take(&mut first) {
            return answered.load(Ordering::Acquire);
        }
        // The first look says no, and all the work is done before the waiter can sleep.
        asked.store(true, Ordering::Release);
        machine.env.tasks.wake(task.id());
        let limit = machine.after(5 * SECOND);
        while !answered.load(Ordering::Acquire) {
            assert!(machine.env.clock.mono() < limit, "the task was not woken");
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(20));
        false
    });
    assert_eq!(result, Ok(()));
}

#[test]
fn stop_during_a_long_sleep_returns_within_a_second() {
    for idle in [Step::Idle, Step::IdleUntil(Mono(u64::MAX))] {
        let machine = Machine::new();
        let asleep = Arc::new(AtomicBool::new(false));
        let seen = asleep.clone();
        let task = machine.spawn(move || {
            seen.store(true, Ordering::Release);
            Ok(idle)
        });
        // `Idle` wakes nobody, so look until the step has run, and give it time to sleep.
        while !asleep.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(20));
        assert!(!task.is_done());
        let start = machine.env.clock.mono();
        task.stop().unwrap();
        let took = machine.env.clock.mono().0 - start.0;
        assert!(took < SECOND, "stop took {took} ns");
    }
}

#[test]
fn a_timer_wakes_its_task_without_a_wake() {
    let machine = Machine::new();
    let steps = Arc::new(AtomicU64::new(0));
    let counted = steps.clone();
    let clock = machine.env.clock.clone();
    let start = clock.mono();
    let task = machine.spawn(move || {
        if counted.fetch_add(1, Ordering::Relaxed) < 3 {
            return Ok(Step::IdleUntil(Mono(clock.mono().0 + SECOND / 100)));
        }
        Ok(Step::Done)
    });
    machine.wait(|| task.is_done()).unwrap();
    assert_eq!(steps.load(Ordering::Relaxed), 4);
    let took = machine.env.clock.mono().0 - start.0;
    assert!(took >= 3 * SECOND / 100, "three sleeps took {took} ns");
    task.stop().unwrap();
}

#[test]
fn a_panicking_task_fails_every_waiter() {
    let machine = Machine::new();
    let go = Arc::new(AtomicBool::new(false));
    let told = go.clone();
    let task = machine.env.tasks.spawn(task_fn("boom", move || {
        assert!(!told.load(Ordering::Acquire), "the planned panic");
        Ok(Step::Idle)
    }));
    let dead = Err(Error::Io {
        op: "task",
        path: "boom".into(),
        kind: ErrorKind::Other,
    });
    std::thread::scope(|scope| {
        let waiters: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| machine.wait(|| false)))
            .collect();
        std::thread::sleep(Duration::from_millis(20));
        go.store(true, Ordering::Release);
        machine.env.tasks.wake(task.id());
        for waiter in waiters {
            assert_eq!(waiter.join().unwrap(), dead);
        }
    });
    // Later waits too, whatever they wait for.
    assert_eq!(machine.wait(|| true), dead);
    assert!(task.is_done());
    machine.env.tasks.wake(task.id());
    assert_eq!(task.stop(), dead);
}

#[test]
fn a_task_that_panics_as_it_is_dropped_fails_the_waiters() {
    struct Boom;
    impl Drop for Boom {
        fn drop(&mut self) {
            panic!("the planned panic");
        }
    }
    let machine = Machine::new();
    let boom = Boom;
    let task = machine.spawn(move || {
        let _kept = &boom;
        Ok(Step::Done)
    });
    let result = machine.wait(|| false);
    assert!(
        matches!(result, Err(Error::Io { op: "task", .. })),
        "{result:?}"
    );
    assert_eq!(task.stop(), result);
}

#[test]
fn a_failed_step_ends_the_task_and_stop_returns_its_error() {
    let machine = Machine::new();
    let steps = Arc::new(AtomicU64::new(0));
    let counted = steps.clone();
    let task = machine.spawn(move || {
        counted.fetch_add(1, Ordering::Relaxed);
        Err(Error::DiskFull)
    });
    machine.wait(|| task.is_done()).unwrap();
    machine.env.tasks.wake(task.id());
    assert_eq!(task.stop(), Err(Error::DiskFull));
    assert_eq!(steps.load(Ordering::Relaxed), 1);
}

#[test]
fn sixteen_waiters_on_one_task_all_return() {
    let machine = Machine::new();
    let count = Arc::new(AtomicU64::new(0));
    let counted = count.clone();
    let task = machine.spawn(move || {
        Ok(if counted.fetch_add(1, Ordering::Release) + 1 < 1_600 {
            Step::Worked
        } else {
            Step::Done
        })
    });
    std::thread::scope(|scope| {
        for waiter in 1..=16 {
            let (machine, count) = (&machine, &count);
            scope.spawn(move || {
                machine
                    .wait(|| count.load(Ordering::Acquire) >= waiter * 100)
                    .unwrap_or_else(|error| panic!("waiter {waiter}: {error}"));
            });
        }
    });
    task.stop().unwrap();
}

#[test]
fn a_passed_deadline_is_a_timeout() {
    let machine = Machine::new();
    let tasks = &machine.env.tasks;
    let wait = |nanos| tasks.wait_until(&mut || false, Some(machine.after(nanos)));
    assert_eq!(wait(0), Err(Error::Timeout));
    let start = machine.env.clock.mono();
    assert_eq!(wait(SECOND / 20), Err(Error::Timeout));
    assert!(machine.env.clock.mono().0 - start.0 >= SECOND / 20);
    // Also while a task keeps working, so that no sleep is ever reached.
    let task = machine.spawn(|| Ok(Step::Worked));
    assert_eq!(wait(SECOND / 20), Err(Error::Timeout));
    task.stop().unwrap();
    // A condition that holds already wins over the deadline.
    assert_eq!(tasks.wait_until(&mut || true, Some(Mono(0))), Ok(()));
}

#[test]
fn dropping_the_handle_ends_the_task() {
    let machine = Machine::new();
    let alive = Arc::new(());
    let held = alive.clone();
    let task = machine.spawn(move || {
        let _kept = &held;
        Ok(Step::Worked)
    });
    drop(task);
    // The drop joined the thread, and the thread dropped the task.
    assert_eq!(Arc::strong_count(&alive), 1);
}

#[test]
fn a_task_may_drop_its_own_handle() {
    let machine = Machine::new();
    let own: Arc<Mutex<Option<TaskHandle>>> = Arc::default();
    let steps = Arc::new(AtomicU64::new(0));
    let (slot, counted) = (own.clone(), steps.clone());
    let task = machine.spawn(move || {
        match slot.lock().unwrap().take() {
            // Waiting for its own thread here would never end.
            Some(handle) => drop(handle),
            None => return Ok(Step::Worked),
        }
        counted.fetch_add(1, Ordering::Release);
        Ok(Step::Worked)
    });
    *own.lock().unwrap() = Some(task);
    machine.wait(|| steps.load(Ordering::Acquire) == 1).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(steps.load(Ordering::Acquire), 1, "stepped after its stop");
}

#[test]
fn a_task_without_a_thread_fails_the_waiters() {
    let machine = Machine::with(RealOptions {
        task_stack_bytes: 1 << 60,
        ..RealOptions::default()
    });
    let task = machine.spawn(|| Ok(Step::Done));
    assert!(task.is_done());
    let result = machine.wait(|| false);
    assert!(
        matches!(result, Err(Error::Io { op: "spawn", .. })),
        "{result:?}"
    );
    assert_eq!(task.stop(), result);
}

#[test]
fn every_task_has_its_own_id_and_can_wait_for_another() {
    let machine = Machine::new();
    let done = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicBool::new(false));
    let waiter = {
        let (tasks, clock) = (machine.env.tasks.clone(), machine.env.clock.clone());
        let (done, seen) = (done.clone(), seen.clone());
        let deadline = machine.after(5 * SECOND);
        machine.spawn(move || {
            tasks.wait_until(&mut || done.load(Ordering::Acquire), Some(deadline))?;
            // As in `Machine::wait`: success at the deadline means a lost wake.
            seen.store(clock.mono() < deadline, Ordering::Release);
            Ok(Step::Done)
        })
    };
    let worker = {
        let done = done.clone();
        machine.spawn(move || {
            done.store(true, Ordering::Release);
            Ok(Step::Done)
        })
    };
    assert_ne!(waiter.id(), worker.id());
    machine.wait(|| waiter.is_done()).unwrap();
    assert!(seen.load(Ordering::Acquire), "the inner wait lost a wake");
    waiter.stop().unwrap();
    worker.stop().unwrap();
}

/// A wait inside a task. As in `Machine::wait`, success at the deadline means a lost wake.
fn hears_of(env: &Env, flag: &AtomicBool) -> Result<()> {
    let deadline = Mono(env.clock.mono().0 + 5 * SECOND);
    env.tasks
        .wait_until(&mut || flag.load(Ordering::Acquire), Some(deadline))?;
    if env.clock.mono() < deadline {
        Ok(())
    } else {
        Err(Error::Timeout)
    }
}

/// Long enough for the other threads to look and to go back to sleep.
fn let_the_others_sleep() {
    std::thread::sleep(Duration::from_millis(20));
}

/// The first task passes a wait and only then makes something true, without a `wake`. The second
/// waits for that. The first gives way by a second wait or, with `idle`, by the end of its step.
fn what_follows_a_wait_is_heard(idle: bool) {
    let machine = Machine::new();
    let made = Arc::new(AtomicBool::new(false));
    let went_on = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicBool::new(false));
    let first = {
        let (env, made, went_on) = (machine.env.clone(), made.clone(), went_on.clone());
        let seen = seen.clone();
        machine.spawn(move || {
            hears_of(&env, &made)?;
            let_the_others_sleep();
            went_on.store(true, Ordering::Release);
            if idle {
                return Ok(Step::Idle);
            }
            hears_of(&env, &seen)?;
            Ok(Step::Done)
        })
    };
    let second = {
        let (env, first) = (machine.env.clone(), first.id());
        machine.spawn(move || {
            let_the_others_sleep();
            made.store(true, Ordering::Release);
            env.tasks.wake(first);
            hears_of(&env, &went_on)?;
            seen.store(true, Ordering::Release);
            Ok(Step::Done)
        })
    };
    machine
        .wait(|| second.is_done() && (idle || first.is_done()))
        .unwrap();
    second.stop().unwrap();
    first.stop().unwrap();
}

/// The simulator's `the_end_of_a_wait_is_progress`, on real threads.
#[test]
fn what_a_task_does_between_two_waits_is_heard() {
    what_follows_a_wait_is_heard(false);
}

#[test]
fn what_a_task_does_between_a_wait_and_going_idle_is_heard() {
    what_follows_a_wait_is_heard(true);
}

#[test]
fn what_a_thread_does_before_it_stops_a_task_is_heard_by_that_task() {
    let machine = Machine::new();
    let started = Arc::new(AtomicBool::new(false));
    let go = Arc::new(AtomicBool::new(false));
    let task = {
        let (env, started, go) = (machine.env.clone(), started.clone(), go.clone());
        machine.spawn(move || {
            if !started.swap(true, Ordering::AcqRel) {
                return Ok(Step::Worked);
            }
            hears_of(&env, &go)?;
            Ok(Step::Done)
        })
    };
    machine.wait(|| started.load(Ordering::Acquire)).unwrap();
    let_the_others_sleep();
    go.store(true, Ordering::Release);
    task.stop().unwrap();
}
