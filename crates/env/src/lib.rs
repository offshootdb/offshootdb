//! Disk, clock, randomness and background work (contracts A3).
//!
//! No other crate calls `std::fs`, `std::time`, `std::thread::spawn` or a random number
//! generator. There are two versions of everything here: the real one ([`Env::real`]) and the
//! simulator (`Sim`, feature `sim`). The doc comments below are what both do.

pub mod across;
pub mod buf;
pub mod path;
pub mod real;
pub mod settings_file;
#[cfg(feature = "sim")]
pub mod sim;

pub use across::read_across;
pub use buf::AlignedBuf;
pub use path::DbPath;
pub use real::{RealInfo, RealOptions, real_with};
pub use settings_file::load_settings;
#[cfg(feature = "sim")]
pub use sim::{Faults, Sim};

use base::{Error, Result};
use std::any::Any;
use std::sync::Arc;

/// Everything a database needs from the machine.
#[derive(Clone)]
pub struct Env {
    pub disk: Arc<dyn Disk>,
    pub clock: Arc<dyn Clock>,
    pub rng: Arc<dyn Rng>,
    pub tasks: Arc<dyn Tasks>,
}

impl Env {
    /// The real machine, with the data folder at `root`.
    pub fn real(root: &std::path::Path) -> Result<Env> {
        real_with(root, RealOptions::default()).map(|(env, _)| env)
    }
}

/// The files of the data folder.
///
/// New, renamed and removed names, folders included, are durable only after [`Disk::sync_dir`] of
/// the folder that holds them. Until then a crash may undo them.
pub trait Disk: Send + Sync {
    /// Opens a file. With `create` a missing file is made and an existing one is kept as it is,
    /// never emptied. Without `create` a missing file fails with `Io` of kind `NotFound`, as does
    /// a missing parent folder.
    fn open(&self, path: &DbPath, opts: OpenOpts) -> Result<Arc<dyn DiskFile>>;

    /// The files of a folder, not its folders, sorted by name. A missing folder fails with `Io`
    /// of kind `NotFound`.
    fn list(&self, dir: &DbPath) -> Result<Vec<DirEntry>>;

    /// Renames a file, replacing a file that has the new name. Open handles follow the file. A
    /// missing `from` fails with `Io` of kind `NotFound`.
    fn rename(&self, from: &DbPath, to: &DbPath) -> Result<()>;

    /// Removes a file. Open handles keep working. A missing file fails with `Io` of kind
    /// `NotFound`.
    fn remove(&self, path: &DbPath) -> Result<()>;

    /// Makes one folder and succeeds when it exists already. A missing parent fails with `Io` of
    /// kind `NotFound`, a file in the way with `Io` of kind `AlreadyExists`.
    fn create_dir(&self, path: &DbPath) -> Result<()>;

    /// Makes the names in a folder durable. A failed sync is final: every later `sync_dir` of
    /// that folder fails with `SyncFailed`.
    fn sync_dir(&self, dir: &DbPath) -> Result<()>;

    /// The bytes that can still be written.
    fn free_bytes(&self) -> Result<u64>;

    /// Locks a file, making it if it is missing. While another holder lives, in this process or
    /// another, this fails with `AlreadyExists`. Dropping the result releases the lock.
    fn lock(&self, path: &DbPath) -> Result<Box<dyn Send + Sync>>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenOpts {
    /// Make the file when it is missing.
    pub create: bool,
    /// Without this, `write_at` and `truncate` fail with `InvalidArgument`.
    pub write: bool,
    /// Go past the operating system's cache. The offset, the length and the address of every
    /// read and write must then be multiples of 4,096, or the call fails with `InvalidArgument`,
    /// also where the real disk cannot do direct I/O.
    pub direct: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DirEntry {
    pub name: String,
    pub len: u64,
}

/// One open file.
// Contracts A3 fixes the methods, and a length here is a call that can fail, not a collection's.
#[allow(clippy::len_without_is_empty)]
pub trait DiskFile: Send + Sync {
    fn len(&self) -> Result<u64>;

    /// Writes all of `data` or fails. Writing past the end makes the file longer, with zeros in
    /// any gap. A full disk is `DiskFull`. Not durable until [`DiskFile::sync_data`].
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()>;

    /// Starts all the reads, so that they are in flight together. The file's backend owns the
    /// buffers until the read ends. A ticket may be dropped without [`DiskFile::wait`].
    fn submit_reads(&self, reads: Vec<ReadReq>) -> Result<ReadTicket>;

    /// Waits until every read of the ticket has ended and returns them in the order submitted.
    /// Each read fills its whole buffer, or the call fails: past the end of the file with `Io`
    /// of kind `UnexpectedEof`. A ticket from another kind of file is `InvalidArgument`.
    fn wait(&self, ticket: ReadTicket) -> Result<Vec<ReadReq>>;

    /// [`DiskFile::submit_reads`], then [`DiskFile::wait`].
    fn read_many(&self, reads: Vec<ReadReq>) -> Result<Vec<ReadReq>> {
        let ticket = self.submit_reads(reads)?;
        self.wait(ticket)
    }

    /// Makes every earlier write and truncate durable. A failed sync is final for the path:
    /// after one, every later `sync_data` on any handle of it fails with `SyncFailed`, because
    /// the system may have dropped the unwritten data.
    fn sync_data(&self) -> Result<()>;

    /// Sets the length, cutting the file or filling it with zeros. Not durable until
    /// [`DiskFile::sync_data`].
    fn truncate(&self, len: u64) -> Result<()>;
}

/// One read: fill `buf` from `offset`.
#[derive(Debug)]
pub struct ReadReq {
    pub offset: u64,
    pub buf: AlignedBuf,
}

/// Reads in flight. It holds whatever the backend needs, the buffers included; dropping it is
/// safe at any time.
pub struct ReadTicket(Box<dyn Any + Send>);

impl ReadTicket {
    /// For backends: wraps the state of reads in flight.
    pub fn new(state: Box<dyn Any + Send>) -> ReadTicket {
        ReadTicket(state)
    }

    /// For backends: the state back. Another backend's ticket is `InvalidArgument`.
    pub fn downcast<T: Any>(self) -> Result<Box<T>> {
        self.0.downcast().map_err(|_| {
            Error::InvalidArgument("the read ticket belongs to another kind of file".into())
        })
    }
}

/// Time. `Mono` never goes backwards; the wall clock may.
pub trait Clock: Send + Sync {
    /// Microseconds since 1970-01-01 UTC. Column values count from 2000-01-01 instead.
    fn wall_micros(&self) -> i64;
    fn mono(&self) -> Mono;
}

/// A moment in nanoseconds from an arbitrary start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mono(pub u64);

/// Randomness: fit for keys on the real machine, from the seed in the simulator.
pub trait Rng: Send + Sync {
    fn fill(&self, out: &mut [u8]);
}

/// What a task says after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// It did some work and may have more.
    Worked,
    /// Nothing to do before this moment, unless woken.
    IdleUntil(Mono),
    /// Nothing to do until woken.
    Idle,
    /// Finished. It is not stepped again.
    Done,
}

/// Background work as a row of short steps, so the simulator can interleave and crash it at any
/// step. A step that returns an error ends the task, and [`TaskHandle::stop`] returns that error.
pub trait Task: Send {
    fn name(&self) -> &'static str;
    /// One short piece of work.
    fn step(&mut self) -> Result<Step>;
}

/// A [`Task`] from a closure.
pub fn task_fn(
    name: &'static str,
    step: impl FnMut() -> Result<Step> + Send + 'static,
) -> Box<dyn Task> {
    struct Closure<F> {
        name: &'static str,
        step: F,
    }

    impl<F: FnMut() -> Result<Step> + Send> Task for Closure<F> {
        fn name(&self) -> &'static str {
            self.name
        }

        fn step(&mut self) -> Result<Step> {
            (self.step)()
        }
    }

    Box::new(Closure { name, step })
}

/// Runs tasks: a thread each on the real machine, a queue in seeded order in the simulator.
pub trait Tasks: Send + Sync {
    fn spawn(&self, task: Box<dyn Task>) -> TaskHandle;

    /// Makes an idle task step again soon. A wake that comes before the task goes idle is not
    /// lost. Waking a finished task does nothing.
    fn wake(&self, id: TaskId);

    /// Returns once `ready` is true. `ready` is tested again after every step that did work and
    /// after every wake. A passed `deadline` is `Timeout`. A task that panicked makes this
    /// return `Io { op: "task", path: <task name> }`. The caller holds no lock while it waits.
    fn wait_until(&self, ready: &mut dyn FnMut() -> bool, deadline: Option<Mono>) -> Result<()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskId(pub u64);

/// What a [`Tasks`] backend keeps for one spawned task.
pub trait TaskControl: Send + Sync {
    /// Whether the task will not be stepped again.
    fn is_done(&self) -> bool;

    /// Lets the current step finish, ends the task and returns its error, if a step failed or
    /// panicked. Called once. Called from inside the task itself it does not wait.
    fn stop(self: Box<Self>) -> Result<()>;
}

/// The owner of a spawned task. Dropping it stops the task.
pub struct TaskHandle {
    id: TaskId,
    control: Option<Box<dyn TaskControl>>,
}

impl TaskHandle {
    /// For backends.
    pub fn new(id: TaskId, control: Box<dyn TaskControl>) -> TaskHandle {
        TaskHandle {
            id,
            control: Some(control),
        }
    }

    pub fn id(&self) -> TaskId {
        self.id
    }

    pub fn is_done(&self) -> bool {
        self.control
            .as_ref()
            .is_none_or(|control| control.is_done())
    }

    /// Stops the task and returns its error, if it had one.
    pub fn stop(mut self) -> Result<()> {
        match self.control.take() {
            Some(control) => control.stop(),
            None => Ok(()),
        }
    }
}

impl Drop for TaskHandle {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            // Nobody is left to tell: `stop` is the way to see a task's error.
            let _ = control.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Control {
        stops: Arc<AtomicUsize>,
    }

    impl TaskControl for Control {
        fn is_done(&self) -> bool {
            false
        }

        fn stop(self: Box<Self>) -> Result<()> {
            self.stops.fetch_add(1, Ordering::Relaxed);
            Err(Error::Cancelled)
        }
    }

    fn handle(stops: &Arc<AtomicUsize>) -> TaskHandle {
        let control = Box::new(Control {
            stops: stops.clone(),
        });
        TaskHandle::new(TaskId(4), control)
    }

    #[test]
    fn a_handle_stops_its_task_exactly_once() {
        let stops = Arc::new(AtomicUsize::new(0));
        let stopped = handle(&stops);
        assert_eq!((stopped.id(), stopped.is_done()), (TaskId(4), false));
        assert_eq!(stopped.stop(), Err(Error::Cancelled));
        assert_eq!(stops.load(Ordering::Relaxed), 1);
        drop(handle(&stops));
        assert_eq!(stops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_closure_is_a_task() {
        let mut left = 2;
        let mut task = task_fn("count", move || {
            left -= 1;
            Ok(if left == 0 { Step::Done } else { Step::Worked })
        });
        assert_eq!(task.name(), "count");
        assert_eq!(task.step(), Ok(Step::Worked));
        assert_eq!(task.step(), Ok(Step::Done));
    }

    #[test]
    fn a_ticket_gives_its_state_back_only_as_what_it_is() {
        let ticket = ReadTicket::new(Box::new(5u32));
        assert_eq!(ticket.downcast::<u32>(), Ok(Box::new(5)));
        let ticket = ReadTicket::new(Box::new(5u32));
        assert!(matches!(
            ticket.downcast::<u64>(),
            Err(Error::InvalidArgument(_))
        ));
    }
}
