//! The simulated world: one lock around the disk, the clock, the random streams, the scheduler and
//! the trace. Built in M01-S5.

use super::Faults;
use super::disk::{DiskState, SimDisk};
use super::tasks::{self, Sched, SimTasks};
use crate::{Clock, Env, Mono, Rng};
use base::{Error, Result};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng as _};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Where the monotonic clock of a first world starts: one second, so that `Mono(0)` is past.
const FIRST_NOW: u64 = 1_000_000_000;
/// The wall clock at `Mono(0)`: 2026-01-01 00:00:00 UTC in microseconds since 1970.
const WALL_AT_ZERO: i64 = 1_767_225_600_000_000;
/// How much later the world after a crash starts, in nanoseconds.
const REBOOT_NANOS: u64 = 1_000_000_000;
const TRACE_LINES: usize = 100_000;

/// A disk, a clock, randomness and tasks, all decided by one seed.
///
/// Its [`Env`] works while the `Sim` lives. After the drop, as after [`Sim::crash`], its calls
/// return `ShuttingDown`.
pub struct Sim {
    world: Arc<World>,
}

impl Sim {
    pub fn new(seed: u64, faults: Faults) -> Sim {
        Sim::start(seed, faults, DiskState::default(), FIRST_NOW)
    }

    fn start(seed: u64, faults: Faults, disk: DiskState, now: u64) -> Sim {
        let state = State {
            seed,
            faults,
            random: Random::new(seed),
            now,
            disk,
            sched: Sched::default(),
            trace: Trace::default(),
            cut_after: None,
            frozen: false,
            dead: false,
        };
        Sim {
            world: Arc::new(World {
                state: Mutex::new(state),
                main: Condvar::new(),
            }),
        }
    }

    /// The [`Env`] of this world.
    pub fn env(&self) -> Env {
        Env {
            disk: Arc::new(SimDisk(self.world.clone())),
            clock: Arc::new(SimClock(self.world.clone())),
            rng: Arc::new(SimRng(self.world.clone())),
            tasks: Arc::new(SimTasks(self.world.clone())),
        }
    }

    /// Lets the tasks run for `steps` turns, or until everything is idle with no timer.
    pub fn run(&self, steps: u64) -> Result<()> {
        tasks::run(&self.world, steps)
    }

    /// A new world with the disk as a crash at this moment could leave it. This one is dead.
    ///
    /// Each call draws its own image, from the disk as it was when this world died.
    pub fn crash(&self) -> Sim {
        let mut state = self.world.lock();
        let seed = state.random.crash.next_u64();
        let mut losses = Vec::new();
        let disk = {
            let State {
                disk,
                random,
                faults,
                ..
            } = &mut *state;
            disk.crash_image(faults, &mut random.crash, &mut losses)
        };
        let now = state.now.saturating_add(REBOOT_NANOS);
        let faults = state.faults;
        state.record(Event::new("crash", ""));
        state.dead = true;
        drop(state);
        tasks::shut_down(&self.world);
        let next = Sim::start(seed, faults, disk, now);
        let mut state = next.world.lock();
        for loss in losses {
            state.record(loss);
        }
        drop(state);
        next
    }

    /// Freezes the disk after `disk_ops` more calls that change it, also in the middle of a
    /// step.
    pub fn cut_power_after(&self, disk_ops: u64) {
        let mut state = self.world.lock();
        if disk_ops == 0 {
            state.cut_power();
        } else {
            state.cut_after = Some(disk_ops);
        }
    }

    /// The shared state, for the simulator's own tests to change faults in mid-run.
    #[cfg(test)]
    pub(super) fn world(&self) -> &World {
        &self.world
    }

    /// Moves the clock forward.
    pub fn advance(&self, by: Duration) {
        let mut state = self.world.lock();
        let by = u64::try_from(by.as_nanos()).unwrap_or(u64::MAX);
        state.now = state.now.saturating_add(by);
        state.record(Event::new("clock", "").result("advanced"));
    }

    /// One line per disk call, step, clock move and fault.
    ///
    /// The columns, split by tabs: number, simulated time in nanoseconds, task, operation, path,
    /// offset, length, FNV-1a 64 of the data, result. `-` stands for none. Only the last 100,000
    /// lines are kept, and the first line says how many were dropped.
    pub fn trace(&self) -> String {
        self.world.lock().trace.render()
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        self.world.lock().dead = true;
        tasks::shut_down(&self.world);
    }
}

/// What the [`Sim`] and every part of its [`Env`] share.
pub(super) struct World {
    state: Mutex<State>,
    /// Where the test's thread waits for the baton.
    pub(super) main: Condvar,
}

impl World {
    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        // A panic under this lock is a bug of the simulator; the state is still the best there is.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(super) struct State {
    pub(super) seed: u64,
    pub(super) faults: Faults,
    pub(super) random: Random,
    /// The monotonic clock in nanoseconds.
    pub(super) now: u64,
    pub(super) disk: DiskState,
    pub(super) sched: Sched,
    trace: Trace,
    /// The calls that may still change the disk before the power goes.
    cut_after: Option<u64>,
    /// The power was cut: the disk does not change and no call reaches it.
    pub(super) frozen: bool,
    /// The world is over, after a crash, a drop or a broken run.
    pub(super) dead: bool,
}

impl State {
    pub(super) fn check_power(&self) -> Result<()> {
        if self.dead || self.frozen {
            Err(Error::ShuttingDown)
        } else {
            Ok(())
        }
    }

    /// Adds a line to the trace, and counts the call towards a power cut if it was one that changes
    /// the disk.
    pub(super) fn record(&mut self, event: Event) {
        let changes = event.changes;
        self.trace.push(self.now, self.sched.holder_name(), event);
        if changes && let Some(left) = self.cut_after {
            if left <= 1 {
                self.cut_power();
            } else {
                self.cut_after = Some(left - 1);
            }
        }
    }

    fn cut_power(&mut self) {
        self.cut_after = None;
        self.frozen = true;
        self.record(Event::new("power-cut", ""));
    }
}

/// One stream per use, so that for example a new disk call does not change the schedule.
pub(super) struct Random {
    pub(super) schedule: ChaCha8Rng,
    pub(super) faults: ChaCha8Rng,
    pub(super) crash: ChaCha8Rng,
    env: ChaCha8Rng,
}

impl Random {
    fn new(seed: u64) -> Random {
        let stream = |number| {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            rng.set_stream(number);
            rng
        };
        Random {
            schedule: stream(1),
            faults: stream(2),
            crash: stream(3),
            env: stream(4),
        }
    }
}

/// A number below `n`, which is not zero, each one equally likely.
pub(super) fn below(rng: &mut ChaCha8Rng, n: u64) -> u64 {
    // Values from `zone` on would make the small results more likely.
    let zone = u64::MAX - u64::MAX % n;
    loop {
        let value = rng.next_u64();
        if value < zone {
            return value % n;
        }
    }
}

pub(super) fn coin(rng: &mut ChaCha8Rng) -> bool {
    rng.next_u64() & 1 == 1
}

/// True with probability `rate`. A rate of zero takes nothing from the stream.
pub(super) fn chance(rng: &mut ChaCha8Rng, rate: f64) -> bool {
    // The top 53 bits are every whole number an `f64` holds exactly.
    rate > 0.0 && ((rng.next_u64() >> 11) as f64) < rate * (1u64 << 53) as f64
}

/// One line of the trace, without its number, time and task.
pub(super) struct Event {
    pub(super) op: &'static str,
    pub(super) path: String,
    pub(super) offset: Option<u64>,
    pub(super) len: Option<u64>,
    hash: Option<u64>,
    pub(super) result: Cow<'static, str>,
    /// The call reached the disk to change it, so it counts towards a power cut.
    pub(super) changes: bool,
}

impl Event {
    pub(super) fn new(op: &'static str, path: &str) -> Event {
        Event {
            op,
            path: path.to_owned(),
            offset: None,
            len: None,
            hash: None,
            result: Cow::Borrowed("ok"),
            changes: false,
        }
    }

    pub(super) fn at(mut self, offset: u64, len: usize) -> Event {
        self.offset = Some(offset);
        self.len = Some(len as u64);
        self
    }

    pub(super) fn result(mut self, result: impl Into<Cow<'static, str>>) -> Event {
        self.result = result.into();
        self
    }

    /// Notes the length and the FNV-1a 64 of the bytes moved. The bytes themselves are not kept.
    pub(super) fn data(&mut self, data: &[u8]) {
        let hash = data.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        self.len = Some(data.len() as u64);
        self.hash = Some(hash);
    }
}

struct Line {
    at: u64,
    /// The task's name and id; `None` for the test's thread.
    task: Option<(&'static str, u64)>,
    event: Event,
}

/// The last lines of the run.
#[derive(Default)]
struct Trace {
    lines: VecDeque<Line>,
    /// All lines ever added.
    count: u64,
}

impl Trace {
    fn push(&mut self, at: u64, task: Option<(&'static str, u64)>, event: Event) {
        if self.lines.len() == TRACE_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(Line { at, task, event });
        self.count += 1;
    }

    fn render(&self) -> String {
        let dropped = self.count - self.lines.len() as u64;
        let mut out = String::new();
        // Writing to a `String` cannot fail.
        if dropped > 0 {
            let _ = writeln!(out, "{dropped} earlier lines dropped");
        }
        for (number, line) in (dropped + 1..).zip(&self.lines) {
            let _ = write!(out, "{number}\t{}\t", line.at);
            let _ = match line.task {
                None => write!(out, "main"),
                Some((name, id)) => write!(out, "{name}#{id}"),
            };
            let event = &line.event;
            let path = if event.path.is_empty() {
                "-"
            } else {
                &event.path
            };
            let _ = write!(out, "\t{}\t{path}", event.op);
            for number in [event.offset, event.len] {
                let _ = match number {
                    None => write!(out, "\t-"),
                    Some(number) => write!(out, "\t{number}"),
                };
            }
            let _ = match event.hash {
                None => write!(out, "\t-"),
                Some(hash) => write!(out, "\t{hash:016x}"),
            };
            let _ = writeln!(out, "\t{}", event.result);
        }
        out
    }
}

struct SimClock(Arc<World>);

impl Clock for SimClock {
    fn wall_micros(&self) -> i64 {
        // Nanoseconds over 1,000 always fit an `i64`.
        WALL_AT_ZERO.saturating_add((self.0.lock().now / 1_000) as i64)
    }

    fn mono(&self) -> Mono {
        Mono(self.0.lock().now)
    }
}

struct SimRng(Arc<World>);

impl Rng for SimRng {
    fn fill(&self, out: &mut [u8]) {
        self.0.lock().random.env.fill_bytes(out);
    }
}
