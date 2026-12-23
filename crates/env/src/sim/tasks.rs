//! One task at a time, in an order chosen by the seed. Built in M01-S5.
//!
//! Each task has a thread of its own, but only the holder of the baton runs. The holder is the
//! test's own thread, "main", or one task. It gives the baton away when its step ends, or when it
//! waits for something that is not yet so. A call into the simulator therefore always comes from
//! the holder, and the simulator need not ask which thread is calling.

use super::core::{Event, State, World, below};
use crate::{Mono, Step, Task, TaskControl, TaskHandle, TaskId, Tasks};
use base::{Error, Result};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, MutexGuard, PoisonError};
use std::thread::JoinHandle;

/// The same as a real task has (contracts B11).
const STACK_BYTES: usize = 512 << 10;
/// Turns given away without main getting on, before the run counts as stuck.
const MAX_TURNS: u64 = 10_000_000;

/// Who can hold the baton.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Who {
    #[default]
    Main,
    Task(u64),
}

#[derive(Clone, Copy, Default)]
enum Phase {
    /// Holds the baton. Main is also this while it runs the test's own code.
    #[default]
    Running,
    /// A task whose next step may run now.
    Ready,
    Idle,
    IdleUntil(u64),
    /// Inside a call that returns once something is so, main or a task in the middle of a step.
    Waiting {
        /// The count of progress when it last looked.
        tested: u64,
        deadline: Option<u64>,
        /// Whether a power cut ends the wait. It does not end the wait of a `stop`.
        interruptible: bool,
    },
    /// Main inside `Sim::run`, with the task turns it still gives.
    Driving(u64),
    Done,
}

struct Slot {
    name: &'static str,
    phase: Phase,
    woken: bool,
    stop: bool,
    error: Option<Error>,
    turn: Arc<Condvar>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub(super) struct Sched {
    tasks: BTreeMap<u64, Slot>,
    main: Phase,
    holder: Who,
    last_id: u64,
    /// Steps that did work, wakes and waits that ended: what may have made something so.
    progress: u64,
    turns: u64,
    /// The first task that panicked. Every wait fails from then on.
    panicked: Option<&'static str>,
    /// Why the run cannot go on. Main panics with it.
    broken: Option<String>,
}

impl Sched {
    /// The holder's name and id, `None` for main.
    pub(super) fn holder_name(&self) -> Option<(&'static str, u64)> {
        match self.holder {
            Who::Main => None,
            Who::Task(id) => self.tasks.get(&id).map(|slot| (slot.name, id)),
        }
    }

    fn set_phase(&mut self, who: Who, phase: Phase) {
        match who {
            Who::Main => self.main = phase,
            Who::Task(id) => {
                if let Some(slot) = self.tasks.get_mut(&id) {
                    slot.phase = phase;
                }
            }
        }
    }

    fn is_done(&self, id: u64) -> bool {
        self.tasks
            .get(&id)
            .is_none_or(|slot| matches!(slot.phase, Phase::Done))
    }
}

fn task_error(name: &str) -> Error {
    Error::Io {
        op: "task",
        path: name.to_owned(),
        kind: ErrorKind::Other,
    }
}

/// Whether one in this phase may get the baton.
fn can_run(state: &State, phase: Phase, woken: bool) -> bool {
    match phase {
        Phase::Ready => true,
        Phase::Idle => woken,
        Phase::IdleUntil(at) => woken || at <= state.now,
        Phase::Waiting {
            tested,
            deadline,
            interruptible,
        } => {
            tested < state.sched.progress
                || deadline.is_some_and(|at| at <= state.now)
                || (interruptible && state.frozen)
        }
        Phase::Running | Phase::Driving(_) | Phase::Done => false,
    }
}

/// The earliest moment at which someone who cannot run now can.
fn next_timer(sched: &Sched) -> Option<u64> {
    let phases = sched.tasks.values().map(|slot| slot.phase);
    phases
        .chain([sched.main])
        .filter_map(|phase| match phase {
            Phase::IdleUntil(at) => Some(at),
            Phase::Waiting { deadline, .. } => deadline,
            _ => None,
        })
        .min()
}

/// Chooses who gets the baton. Main gets it back when its `run` is over and when the run cannot
/// go on.
fn pick(state: &mut State) -> Who {
    loop {
        if state.dead || matches!(state.sched.main, Phase::Driving(0)) {
            return Who::Main;
        }
        let mut ready: Vec<Who> = Vec::new();
        for (id, slot) in &state.sched.tasks {
            // A task to be stopped gets a turn to end, unless it is in the middle of a step.
            let ending =
                slot.stop && matches!(slot.phase, Phase::Ready | Phase::Idle | Phase::IdleUntil(_));
            if ending || can_run(state, slot.phase, slot.woken) {
                ready.push(Who::Task(*id));
            }
        }
        if can_run(state, state.sched.main, false) {
            ready.push(Who::Main);
        }

        if ready.is_empty() {
            if let Some(at) = next_timer(&state.sched) {
                state.now = at;
                state.record(Event::new("clock", "").result("moved"));
                continue;
            }
            // Nothing left to do ends a `run`. A wait that nothing can end is a deadlock.
            if !matches!(state.sched.main, Phase::Driving(_)) {
                let report = deadlock(state);
                break_run(state, report);
            }
            return Who::Main;
        }
        state.sched.turns += 1;
        if state.sched.turns > MAX_TURNS {
            let report = format!("no progress after {MAX_TURNS} turns, seed {}", state.seed);
            break_run(state, report);
            return Who::Main;
        }
        let count = ready.len() as u64;
        let next = ready[below(&mut state.random.schedule, count) as usize];
        if next != Who::Main
            && let Phase::Driving(left) = &mut state.sched.main
        {
            *left -= 1;
        }
        return next;
    }
}

fn break_run(state: &mut State, report: String) {
    state.sched.broken = Some(report);
    state.dead = true;
}

fn deadlock(state: &State) -> String {
    let mut report = format!("simulator deadlock, seed {}: main waits", state.seed);
    for (id, slot) in &state.sched.tasks {
        let doing = match slot.phase {
            Phase::Running => "running".to_owned(),
            Phase::Ready => "ready".to_owned(),
            Phase::Idle => "idle".to_owned(),
            Phase::IdleUntil(at) => format!("idle until {at}"),
            Phase::Waiting { .. } => "waits inside a step".to_owned(),
            Phase::Driving(_) => "driving".to_owned(),
            Phase::Done => "done".to_owned(),
        };
        report.push_str(&format!("; {}#{id} {doing}", slot.name));
    }
    report
}

fn give(world: &World, state: &mut State, next: Who) {
    state.sched.holder = next;
    match next {
        Who::Main => world.main.notify_all(),
        Who::Task(id) => {
            if let Some(slot) = state.sched.tasks.get(&id) {
                slot.turn.notify_all();
            }
        }
    }
}

/// Returns once `me` holds the baton.
fn take<'a>(world: &'a World, mut state: MutexGuard<'a, State>, me: Who) -> MutexGuard<'a, State> {
    let turn = match me {
        Who::Main => None,
        Who::Task(id) => state.sched.tasks.get(&id).map(|slot| slot.turn.clone()),
    };
    let turn = turn.as_deref().unwrap_or(&world.main);
    while state.sched.holder != me {
        state = turn.wait(state).unwrap_or_else(PoisonError::into_inner);
    }
    state
}

/// Gives the baton away from `me`, who has said in its phase what it waits for, and returns when
/// it is back. Main panics here when the run is broken.
fn hand_over<'a>(
    world: &'a World,
    mut state: MutexGuard<'a, State>,
    me: Who,
) -> MutexGuard<'a, State> {
    let next = pick(&mut state);
    give(world, &mut state, next);
    state = take(world, state, me);
    state.sched.set_phase(me, Phase::Running);
    if me == Who::Main
        && let Some(report) = state.sched.broken.take()
    {
        drop(state);
        panic!("{report}");
    }
    state
}

/// `Sim::run`.
pub(super) fn run(world: &World, steps: u64) -> Result<()> {
    let mut state = world.lock();
    if state.sched.holder != Who::Main {
        return Err(Error::InvalidArgument(
            "only the test's thread can call run".into(),
        ));
    }
    if state.dead {
        return Err(Error::ShuttingDown);
    }
    state.sched.turns = 0;
    state.sched.main = Phase::Driving(steps);
    state = hand_over(world, state, Who::Main);
    match state.sched.panicked {
        Some(name) => Err(task_error(name)),
        None => Ok(()),
    }
}

/// Ends every task of a dead world, one at a time, and joins its thread.
pub(super) fn shut_down(world: &World) {
    let mut state = world.lock();
    // A task cannot join its own thread.
    if state.sched.holder != Who::Main {
        return;
    }
    let ids: Vec<u64> = state.sched.tasks.keys().copied().collect();
    for id in ids {
        while !state.sched.is_done(id) {
            give(world, &mut state, Who::Task(id));
            state = take(world, state, Who::Main);
        }
        if let Some(thread) = state.sched.tasks.get_mut(&id).and_then(|s| s.thread.take()) {
            drop(state);
            // Every panic of a task is caught inside its thread.
            let _ = thread.join();
            state = world.lock();
        }
    }
}

/// The body of a task's thread.
fn task_thread(world: Arc<World>, id: u64, mut task: Box<dyn Task>) {
    let me = Who::Task(id);
    let name = task.name();
    let mut state = take(&world, world.lock(), me);
    loop {
        let dead = state.dead;
        let Some(slot) = state.sched.tasks.get_mut(&id) else {
            break;
        };
        slot.phase = Phase::Running;
        if dead || slot.stop {
            break;
        }
        slot.woken = false;
        drop(state);
        // The payload of a panic is dropped here, without the lock: its drop is foreign code.
        let outcome = catch_unwind(AssertUnwindSafe(|| task.step())).map_err(drop);
        state = world.lock();

        let (next, result, worked) = match outcome {
            Ok(Ok(Step::Worked)) => (Phase::Ready, "worked".into(), true),
            Ok(Ok(Step::Idle)) => (Phase::Idle, "idle".into(), false),
            Ok(Ok(Step::IdleUntil(at))) => (
                Phase::IdleUntil(at.0),
                format!("idle until {}", at.0),
                false,
            ),
            Ok(Ok(Step::Done)) => (Phase::Done, "done".into(), true),
            Ok(Err(error)) => {
                let result = format!("error: {error}");
                if let Some(slot) = state.sched.tasks.get_mut(&id) {
                    slot.error = Some(error);
                }
                (Phase::Done, result, true)
            }
            Err(()) => {
                if let Some(slot) = state.sched.tasks.get_mut(&id) {
                    slot.error = Some(task_error(name));
                }
                state.sched.panicked.get_or_insert(name);
                (Phase::Done, "panic".into(), true)
            }
        };
        state.record(Event::new("step", "").result(result));
        if worked {
            state.sched.progress += 1;
        }
        if matches!(next, Phase::Done) {
            break;
        }
        state.sched.set_phase(me, next);
        state = hand_over(&world, state, me);
    }

    // The task is dropped while its thread still holds the baton, since its drop may call into the
    // simulator, and so without the lock.
    drop(state);
    let dropped = catch_unwind(AssertUnwindSafe(move || drop(task)));
    let mut state = world.lock();
    if dropped.is_err() {
        if let Some(slot) = state.sched.tasks.get_mut(&id) {
            slot.error.get_or_insert_with(|| task_error(name));
        }
        state.sched.panicked.get_or_insert(name);
    }
    state.sched.set_phase(me, Phase::Done);
    state.sched.progress += 1;
    let next = pick(&mut state);
    give(&world, &mut state, next);
}

pub(super) struct SimTasks(pub(super) Arc<World>);

impl Tasks for SimTasks {
    fn spawn(&self, task: Box<dyn Task>) -> TaskHandle {
        let name = task.name();
        let mut state = self.0.lock();
        state.sched.last_id += 1;
        let id = state.sched.last_id;
        // A dead world starts no thread.
        let dead = state.dead;
        let slot = Slot {
            name,
            phase: if dead { Phase::Done } else { Phase::Ready },
            woken: false,
            stop: false,
            error: dead.then_some(Error::ShuttingDown),
            turn: Arc::default(),
            thread: None,
        };
        state.sched.tasks.insert(id, slot);
        state.record(Event::new("spawn", &format!("{name}#{id}")));
        drop(state);

        if !dead {
            let world = self.0.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("sim-{name}"))
                .stack_size(STACK_BYTES)
                .spawn(move || task_thread(world, id, task));
            let mut state = self.0.lock();
            let sched = &mut state.sched;
            if let Some(slot) = sched.tasks.get_mut(&id) {
                match spawned {
                    Ok(thread) => slot.thread = Some(thread),
                    // Like a task that panicked, so that nobody waits for it.
                    Err(error) => {
                        slot.phase = Phase::Done;
                        slot.error = Some(Error::io("spawn", name, &error));
                        sched.panicked.get_or_insert(name);
                        sched.progress += 1;
                    }
                }
            }
        }
        let world = self.0.clone();
        TaskHandle::new(TaskId(id), Box::new(Control { world, id }))
    }

    fn wake(&self, id: TaskId) {
        let mut state = self.0.lock();
        let sched = &mut state.sched;
        let Some(slot) = sched.tasks.get_mut(&id.0) else {
            return;
        };
        if matches!(slot.phase, Phase::Done) {
            return;
        }
        slot.woken = true;
        sched.progress += 1;
        let target = format!("{}#{}", slot.name, id.0);
        state.record(Event::new("wake", &target));
    }

    fn wait_until(&self, ready: &mut dyn FnMut() -> bool, deadline: Option<Mono>) -> Result<()> {
        let world = &*self.0;
        let deadline = deadline.map(|at| at.0);
        let mut state = world.lock();
        let me = state.sched.holder;
        if me == Who::Main {
            state.sched.turns = 0;
        }
        let mut waited = false;
        let result = loop {
            if let Err(error) = state.check_power() {
                break Err(error);
            }
            if let Some(name) = state.sched.panicked {
                break Err(task_error(name));
            }
            let tested = state.sched.progress;
            drop(state);
            let passed = ready();
            state = world.lock();
            // `ready` may have made the call that cut the power.
            if let Err(error) = state.check_power() {
                break Err(error);
            }
            if passed {
                if waited {
                    state.sched.progress += 1;
                }
                break Ok(());
            }
            // Even past its deadline a caller gives the others one turn first.
            if waited && deadline.is_some_and(|at| at <= state.now) {
                break Err(Error::Timeout);
            }
            waited = true;
            state.sched.set_phase(
                me,
                Phase::Waiting {
                    tested,
                    deadline,
                    interruptible: true,
                },
            );
            state = hand_over(world, state, me);
        };
        if waited {
            let event = Event::new("wait", "");
            state.record(match &result {
                Ok(()) => event.result("passed"),
                Err(error) => event.result(error.to_string()),
            });
        }
        result
    }
}

struct Control {
    world: Arc<World>,
    id: u64,
}

impl TaskControl for Control {
    fn is_done(&self) -> bool {
        self.world.lock().sched.is_done(self.id)
    }

    fn stop(self: Box<Self>) -> Result<()> {
        let world = &*self.world;
        let id = self.id;
        let mut state = world.lock();
        let me = state.sched.holder;
        if !state.sched.is_done(id) {
            if let Some(slot) = state.sched.tasks.get_mut(&id) {
                slot.stop = true;
            }
            // From inside the task there is nothing to wait for. While a panic unwinds, running
            // the others could panic again and end the process; the drop of the `Sim` ends them.
            if me == Who::Task(id) || std::thread::panicking() {
                return Ok(());
            }
            if me == Who::Main {
                state.sched.turns = 0;
            }
            while !state.sched.is_done(id) {
                // In a dead world the task ends when the world is shut down.
                if state.dead {
                    return Ok(());
                }
                let tested = state.sched.progress;
                state.sched.set_phase(
                    me,
                    Phase::Waiting {
                        tested,
                        deadline: None,
                        interruptible: false,
                    },
                );
                state = hand_over(world, state, me);
            }
            state.sched.progress += 1;
        }
        let Some(slot) = state.sched.tasks.get_mut(&id) else {
            return Ok(());
        };
        let error = slot.error.take();
        let thread = (me != Who::Task(id)).then(|| slot.thread.take()).flatten();
        drop(state);
        if let Some(thread) = thread {
            // Every panic of a task is caught inside its thread.
            let _ = thread.join();
        }
        error.map_or(Ok(()), Err)
    }
}
