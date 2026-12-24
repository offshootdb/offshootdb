//! One thread per background task.
//!
//! No wake is lost. Each task has a `woken` flag that its thread clears before a step and tests
//! before it sleeps. Each waiter reads a counter of progress before it tests its condition, and
//! sleeps only if the counter has not moved since.
//!
//! A thread may make something true and tell nobody. The counter moves when that thread gives way:
//! when it has to wait, when a step of its task ends, and when it stops a task. It does not move
//! when a wait ends, since what the thread does next is what the others wait for. In the simulator
//! a thread runs alone until it gives way, so a waiter there never looks too early.

use super::clock::RealClock;
use super::disk_pread::guard;
use crate::{Clock, Mono, Step, Task, TaskControl, TaskHandle, TaskId, Tasks};
use base::{Error, Result};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// The longest single sleep. A longer wait sleeps again.
const MAX_SLEEP: Duration = Duration::from_secs(3600);

#[derive(Default)]
struct Rung {
    woken: bool,
    stop: bool,
}

/// What wakes the thread of one task.
#[derive(Default)]
struct Bell {
    rung: Mutex<Rung>,
    ring: Condvar,
    done: AtomicBool,
}

impl Bell {
    /// Sleeps until woken, told to stop, or past `until`.
    fn sleep(&self, clock: &RealClock, until: Option<Mono>) {
        let mut rung = guard(&self.rung);
        while !rung.woken && !rung.stop {
            rung = match until {
                None => self.ring.wait(rung).unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let Some(left) = left(clock, until) else {
                        return;
                    };
                    self.ring
                        .wait_timeout(rung, left.min(MAX_SLEEP))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }
}

/// The time until `moment`, or `None` once it has come.
fn left(clock: &RealClock, moment: Mono) -> Option<Duration> {
    moment
        .0
        .checked_sub(clock.mono().0)
        .filter(|nanos| *nanos > 0)
        .map(Duration::from_nanos)
}

#[derive(Default)]
struct Progressed {
    /// Moves at every wake, every end of a step or a task, and before a thread waits or stops a
    /// task.
    count: u64,
    waiters: usize,
    /// The first task that panicked or never started. Every wait fails with it.
    dead: Option<Error>,
}

#[derive(Default)]
struct Shared {
    next_id: AtomicU64,
    live: Mutex<BTreeMap<TaskId, Arc<Bell>>>,
    progress: Mutex<Progressed>,
    moved: Condvar,
}

impl Shared {
    fn bump(&self) {
        let mut progress = guard(&self.progress);
        progress.count = progress.count.wrapping_add(1);
        if progress.waiters > 0 {
            self.moved.notify_all();
        }
    }

    /// Records that a task is dead, so that nobody waits for it.
    fn died(&self, error: Error) {
        guard(&self.progress).dead.get_or_insert(error);
        self.bump();
    }
}

pub(super) struct RealTasks {
    clock: Arc<RealClock>,
    stack_bytes: usize,
    shared: Arc<Shared>,
}

impl RealTasks {
    pub(super) fn new(clock: Arc<RealClock>, stack_bytes: usize) -> RealTasks {
        RealTasks {
            clock,
            stack_bytes,
            shared: Arc::default(),
        }
    }
}

/// Steps a task until it is done, fails or is told to stop. The task is dropped on the way out.
fn steps(mut task: Box<dyn Task>, bell: &Bell, shared: &Shared, clock: &RealClock) -> Result<()> {
    loop {
        {
            let mut rung = guard(&bell.rung);
            if rung.stop {
                return Ok(());
            }
            // A wake from here on keeps the task from sleeping after this step.
            rung.woken = false;
        }
        match task.step()? {
            Step::Worked => shared.bump(),
            Step::IdleUntil(moment) => {
                shared.bump();
                bell.sleep(clock, Some(moment));
            }
            Step::Idle => {
                shared.bump();
                bell.sleep(clock, None);
            }
            Step::Done => return Ok(()),
        }
    }
}

/// The life of a task's thread.
fn run(
    id: TaskId,
    task: Box<dyn Task>,
    bell: &Bell,
    shared: &Shared,
    clock: &RealClock,
) -> Result<()> {
    let name = task.name();
    // The task is moved in, so that a panic while it is dropped is caught too. Nothing it
    // touched is used again here.
    let outcome = catch_unwind(AssertUnwindSafe(|| steps(task, bell, shared, clock)));
    let (result, panic) = match outcome {
        Ok(result) => (result, None),
        Err(panic) => (Err(died_of_panic(name)), Some(panic)),
    };
    bell.done.store(true, Ordering::Release);
    guard(&shared.live).remove(&id);
    // The end of a task is progress too: a waiter may be waiting for it. It comes after `done`, so
    // that a waiter which hears of a panic finds the task done.
    match (&result, &panic) {
        (Err(error), Some(_)) => shared.died(error.clone()),
        _ => shared.bump(),
    }
    drop(panic);
    result
}

fn died_of_panic(name: &str) -> Error {
    Error::Io {
        op: "task",
        path: name.to_owned(),
        kind: ErrorKind::Other,
    }
}

impl Tasks for RealTasks {
    fn spawn(&self, task: Box<dyn Task>) -> TaskHandle {
        let id = TaskId(self.shared.next_id.fetch_add(1, Ordering::Relaxed));
        let name = task.name();
        let bell = Arc::new(Bell::default());
        guard(&self.shared.live).insert(id, bell.clone());
        let spawned = {
            let (bell, shared, clock) = (bell.clone(), self.shared.clone(), self.clock.clone());
            std::thread::Builder::new()
                .name(name.to_owned())
                .stack_size(self.stack_bytes)
                .spawn(move || run(id, task, &bell, &shared, &clock))
        };
        let thread = spawned.map_err(|error| {
            // No thread: the task will never be stepped, and whoever waits for it must hear.
            let error = Error::io("spawn", name, &error);
            bell.done.store(true, Ordering::Release);
            guard(&self.shared.live).remove(&id);
            self.shared.died(error.clone());
            error
        });
        let control = Control {
            name,
            bell,
            shared: self.shared.clone(),
            thread,
        };
        TaskHandle::new(id, Box::new(control))
    }

    fn wake(&self, id: TaskId) {
        let Some(bell) = guard(&self.shared.live).get(&id).cloned() else {
            return;
        };
        guard(&bell.rung).woken = true;
        bell.ring.notify_one();
        self.shared.bump();
    }

    fn wait_until(&self, ready: &mut dyn FnMut() -> bool, deadline: Option<Mono>) -> Result<()> {
        let mut gave_way = false;
        loop {
            let seen = {
                let progress = guard(&self.shared.progress);
                if let Some(error) = &progress.dead {
                    return Err(error.clone());
                }
                progress.count
            };
            if ready() {
                return Ok(());
            }
            // Once per call, or two waiters would wake each other for ever. It moves `seen` on too,
            // so this waiter looks once more before it sleeps.
            if !gave_way {
                gave_way = true;
                self.shared.bump();
            }
            let left = match deadline {
                Some(deadline) => Some(left(&self.clock, deadline).ok_or(Error::Timeout)?),
                None => None,
            };
            let mut progress = guard(&self.shared.progress);
            if progress.count != seen {
                continue;
            }
            progress.waiters += 1;
            progress = match left {
                None => self
                    .shared
                    .moved
                    .wait(progress)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(left) => {
                    self.shared
                        .moved
                        .wait_timeout(progress, left.min(MAX_SLEEP))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
            progress.waiters -= 1;
        }
    }
}

struct Control {
    name: &'static str,
    bell: Arc<Bell>,
    shared: Arc<Shared>,
    /// The error when no thread could be started.
    thread: std::result::Result<JoinHandle<Result<()>>, Error>,
}

impl TaskControl for Control {
    fn is_done(&self) -> bool {
        self.bell.done.load(Ordering::Acquire)
    }

    fn stop(self: Box<Self>) -> Result<()> {
        guard(&self.bell.rung).stop = true;
        self.bell.ring.notify_one();
        // The task may be inside a wait for something the caller did just now.
        self.shared.bump();
        let thread = self.thread?;
        if thread.thread().id() == std::thread::current().id() {
            // Called from inside the task: it ends after the step it is in.
            return Ok(());
        }
        thread
            .join()
            .unwrap_or_else(|_| Err(died_of_panic(self.name)))
    }
}
