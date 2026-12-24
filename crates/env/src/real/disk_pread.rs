//! The real disk with `pread` and `pwrite`, shared by both read paths.
//!
//! Two rules keep it honest. A transfer has succeeded only when every byte of its buffer has
//! moved. And a sync that failed stays failed: Linux may drop the pages it could not write, so a
//! later sync that succeeds proves nothing.

#[cfg(target_os = "linux")]
use super::disk_uring::{RingTicket, Rings};
use crate::{DbPath, DirEntry, Disk, DiskFile, OpenOpts, ReadReq, ReadTicket};
use base::{Error, Result};
use rustix::fs::{FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;

/// The alignment of direct I/O.
const BLOCK: usize = 4096;
/// The most one call is asked to move. macOS refuses more than `INT_MAX`.
pub(super) const MAX_CALL_BYTES: usize = 1 << 30;
/// How often in a row a direct transfer may end no further than it did before.
const MAX_STALLS: u32 = 4;
const READ_STACK_BYTES: usize = 128 << 10;
/// Files and folders are for their owner alone.
const FILE_MODE: Mode = Mode::RUSR.union(Mode::WUSR);
pub(super) const FOLDER_MODE: Mode = Mode::RWXU;

/// Locks a mutex. A panic elsewhere does not make the value unusable.
pub(super) fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn io_error(op: &'static str, path: &str, errno: Errno) -> Error {
    Error::io(op, path, &std::io::Error::from(errno))
}

fn kind_error(op: &'static str, path: &str, kind: ErrorKind) -> Error {
    Error::Io {
        op,
        path: path.to_owned(),
        kind,
    }
}

/// Whether `len` bytes from `offset` lie where a file can be. Beyond that the system calls see a
/// negative offset, which `io_uring` reads as "wherever the file stands".
pub(super) fn in_range(offset: u64, len: usize) -> bool {
    offset
        .checked_add(len as u64)
        .is_some_and(|end| end <= i64::MAX as u64)
}

/// The rule of [`OpenOpts::direct`], checked before any system call.
fn check_aligned(offset: u64, data: &[u8]) -> Result<()> {
    let block = BLOCK as u64;
    let address = data.as_ptr() as usize;
    if offset.is_multiple_of(block)
        && data.len().is_multiple_of(BLOCK)
        && address.is_multiple_of(BLOCK)
    {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!(
            "direct I/O of {} bytes at offset {offset}: offset, length and address must be \
             multiples of {BLOCK}",
            data.len()
        )))
    }
}

/// How far the transfer of one buffer has come.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Progress {
    /// The bytes that need not move again.
    pub done: usize,
    furthest: usize,
    stalls: u32,
}

impl Progress {
    /// Notes that a call that started at `done` moved `got` of `len` bytes. `false` when the
    /// transfer cannot go on: the end of the file, or a device that takes nothing more.
    pub(super) fn advance(&mut self, got: usize, len: usize, direct: bool) -> bool {
        if got == 0 {
            return false;
        }
        let end = self.done.saturating_add(got).min(len);
        if !direct || end == len {
            self.done = end;
            return true;
        }
        // A direct file goes on from a multiple of 4,096, which moves some bytes again.
        if end > self.furthest {
            self.furthest = end;
            self.stalls = 0;
        } else {
            self.stalls += 1;
        }
        self.done = end - end % BLOCK;
        self.stalls < MAX_STALLS
    }
}

/// Why a transfer stopped before its buffer was done.
#[derive(Debug, PartialEq, Eq)]
enum Short {
    /// A call moved nothing, or no further than the calls before it.
    Nothing,
    Failed(Errno),
}

/// `pwrite` until all of `data` is written.
fn write_all(
    data: &[u8],
    offset: u64,
    direct: bool,
    mut pwrite: impl FnMut(&[u8], u64) -> rustix::io::Result<usize>,
) -> std::result::Result<(), Short> {
    let mut progress = Progress::default();
    while progress.done < data.len() {
        let end = data.len().min(progress.done.saturating_add(MAX_CALL_BYTES));
        match pwrite(&data[progress.done..end], offset + progress.done as u64) {
            Ok(got) => {
                if !progress.advance(got, data.len(), direct) {
                    return Err(Short::Nothing);
                }
            }
            Err(Errno::INTR) => {}
            Err(errno) => return Err(Short::Failed(errno)),
        }
    }
    Ok(())
}

/// `pread` until `buf` is full, from where `progress` stands.
fn read_all(
    buf: &mut [u8],
    offset: u64,
    direct: bool,
    progress: &mut Progress,
    mut pread: impl FnMut(&mut [u8], u64) -> rustix::io::Result<usize>,
) -> std::result::Result<(), Short> {
    let len = buf.len();
    while progress.done < len {
        let start = progress.done;
        let end = len.min(start.saturating_add(MAX_CALL_BYTES));
        match pread(&mut buf[start..end], offset + start as u64) {
            Ok(got) => {
                if !progress.advance(got, len, direct) {
                    return Err(Short::Nothing);
                }
            }
            Err(Errno::INTR) => {}
            Err(errno) => return Err(Short::Failed(errno)),
        }
    }
    Ok(())
}

/// One open file, as the read paths see it. Reads in flight hold it, so it stays open for them.
pub(super) struct Handle {
    pub file: Arc<File>,
    /// The path it was opened at, for errors.
    pub path: DbPath,
    pub direct: bool,
}

impl Handle {
    pub(super) fn error(&self, op: &'static str, errno: Errno) -> Error {
        io_error(op, self.path.as_str(), errno)
    }

    /// The error of a read that the file is too short for.
    pub(super) fn end_of_file(&self) -> Error {
        kind_error("read", self.path.as_str(), ErrorKind::UnexpectedEof)
    }

    /// Fills the rest of one read with `pread`.
    pub(super) fn fill(&self, read: &mut ReadReq, progress: &mut Progress) -> Result<()> {
        if progress.done >= read.buf.len() {
            return Ok(());
        }
        if !in_range(read.offset, read.buf.len()) {
            return Err(self.end_of_file());
        }
        read_all(
            &mut read.buf,
            read.offset,
            self.direct,
            progress,
            |rest, at| rustix::io::pread(&*self.file, rest, at),
        )
        .map_err(|short| match short {
            Short::Nothing => self.end_of_file(),
            Short::Failed(errno) => self.error("read", errno),
        })
    }
}

/// A file or folder as the system knows it, whatever its name: device and inode.
type FileId = (u64, u64);

/// Which syncs have failed, and a lock for each open file and folder.
#[derive(Default)]
struct Syncs {
    state: Mutex<SyncStates>,
    /// How many system calls were made, for the tests.
    #[cfg(test)]
    calls: std::sync::atomic::AtomicUsize,
}

#[derive(Default)]
struct SyncStates {
    gates: BTreeMap<FileId, Weak<Mutex<()>>>,
    /// The size of `gates` at which those of closed files are dropped.
    prune_at: usize,
    failed_paths: BTreeSet<DbPath>,
    /// Each failed file is kept open, so that its number is never given to another one.
    failed_files: BTreeMap<FileId, Arc<File>>,
}

impl Syncs {
    fn gate(&self, id: FileId) -> Arc<Mutex<()>> {
        let mut state = guard(&self.state);
        if let Some(gate) = state.gates.get(&id).and_then(Weak::upgrade) {
            return gate;
        }
        if state.gates.len() >= state.prune_at {
            state.gates.retain(|_, gate| gate.strong_count() > 0);
            state.prune_at = 2 * state.gates.len() + 16;
        }
        let gate = Arc::new(Mutex::new(()));
        state.gates.insert(id, Arc::downgrade(&gate));
        gate
    }

    /// Runs one sync of a file or folder. Never two at once for the same one, because the system
    /// may report a failure to only one of them. And never again once one has failed, by its path
    /// or by the file itself, so that a rename cannot make a failed file look sound.
    fn run(
        &self,
        path: &DbPath,
        file: &Arc<File>,
        id: FileId,
        gate: &Mutex<()>,
        sync: impl FnOnce() -> rustix::io::Result<()>,
    ) -> Result<()> {
        let _one_at_a_time = guard(gate);
        let failed = || Error::SyncFailed {
            path: path.to_string(),
        };
        {
            let state = guard(&self.state);
            if state.failed_paths.contains(path) || state.failed_files.contains_key(&id) {
                return Err(failed());
            }
        }
        #[cfg(test)]
        self.calls.fetch_add(1, Ordering::Relaxed);
        match sync() {
            Ok(()) => Ok(()),
            Err(errno) => {
                tracing::error!(
                    path = path.as_str(),
                    error = %errno,
                    "a sync failed and will not be tried again"
                );
                let mut state = guard(&self.state);
                state.failed_paths.insert(path.clone());
                state.failed_files.insert(id, file.clone());
                Err(failed())
            }
        }
    }
}

/// Makes a file's data, and the size it needs to be read back, durable.
#[cfg(target_os = "linux")]
fn sync_file(file: &File) -> rustix::io::Result<()> {
    rustix::fs::fdatasync(file)
}

/// `fsync` on macOS leaves the data in the drive's cache; `F_FULLFSYNC` empties it.
#[cfg(target_vendor = "apple")]
fn sync_file(file: &File) -> rustix::io::Result<()> {
    rustix::fs::fcntl_fullfsync(file)
}

/// Makes the names in a folder durable.
#[cfg(target_os = "linux")]
pub(super) fn sync_folder(folder: &File) -> rustix::io::Result<()> {
    rustix::fs::fsync(folder)
}

/// Makes the names in a folder durable.
#[cfg(target_vendor = "apple")]
pub(super) fn sync_folder(folder: &File) -> rustix::io::Result<()> {
    match rustix::fs::fcntl_fullfsync(folder) {
        // Some file systems refuse F_FULLFSYNC on a folder. `fsync` then hands the names to the
        // drive, but does not make it empty its cache.
        Err(Errno::NOTSUP | Errno::INVAL) => rustix::fs::fsync(folder),
        result => result,
    }
}

/// One read for a thread of the pool, or for the thread that waits.
struct Job {
    handle: Arc<Handle>,
    batch: Arc<Batch>,
    index: usize,
    read: ReadReq,
}

impl Job {
    fn run(self) {
        let Job {
            handle,
            batch,
            index,
            mut read,
        } = self;
        let result = handle.fill(&mut read, &mut Progress::default());
        batch.finish(index, result.map(|()| read));
    }
}

/// The reads of one ticket.
struct Batch {
    state: Mutex<BatchState>,
    ended: Condvar,
}

struct BatchState {
    reads: Vec<Option<ReadReq>>,
    left: usize,
    /// The failure of the earliest read in the order submitted.
    error: Option<(usize, Error)>,
}

impl Batch {
    fn new(len: usize) -> Arc<Batch> {
        Arc::new(Batch {
            state: Mutex::new(BatchState {
                reads: (0..len).map(|_| None).collect(),
                left: len,
                error: None,
            }),
            ended: Condvar::new(),
        })
    }

    fn finish(&self, index: usize, result: Result<ReadReq>) {
        let mut state = guard(&self.state);
        match result {
            Ok(read) => {
                if let Some(slot) = state.reads.get_mut(index) {
                    *slot = Some(read);
                }
            }
            Err(error) => {
                if state.error.as_ref().is_none_or(|(first, _)| index < *first) {
                    state.error = Some((index, error));
                }
            }
        }
        state.left -= 1;
        if state.left == 0 {
            self.ended.notify_all();
        }
    }

    /// Waits for every read, then gives them back in order, or the first failure.
    fn wait(&self) -> Result<Vec<ReadReq>> {
        let mut state = guard(&self.state);
        while state.left > 0 {
            state = self
                .ended
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if let Some((_, error)) = state.error.take() {
            return Err(error);
        }
        // With no failure every slot was filled.
        Ok(std::mem::take(&mut state.reads)
            .into_iter()
            .flatten()
            .collect())
    }
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    closed: bool,
}

#[derive(Default)]
struct PoolShared {
    queue: Mutex<Queue>,
    work: Condvar,
}

impl PoolShared {
    /// A worker: runs jobs until the pool is closed and empty.
    fn work(&self) {
        loop {
            let job = {
                let mut queue = guard(&self.queue);
                loop {
                    if let Some(job) = queue.jobs.pop_front() {
                        break job;
                    }
                    if queue.closed {
                        return;
                    }
                    queue = self
                        .work
                        .wait(queue)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            job.run();
        }
    }
}

/// The threads that read when `io_uring` does not.
struct ReadPool {
    shared: Arc<PoolShared>,
    threads: usize,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl ReadPool {
    fn new(threads: usize) -> ReadPool {
        ReadPool {
            shared: Arc::default(),
            threads,
            workers: Mutex::default(),
        }
    }

    /// Queues the reads. A read that is alone is left for [`PoolTicket::wait`], which runs it on
    /// the caller's thread. As soon as two wait in the queue, the workers take them, so that they
    /// are in flight together, also when each is a batch of its own ([`crate::read_across`]).
    fn submit(&self, handle: &Arc<Handle>, reads: Vec<ReadReq>) -> PoolTicket {
        let batch = Batch::new(reads.len());
        let lone = reads.len() == 1;
        let waiting = {
            let mut queue = guard(&self.shared.queue);
            for (index, read) in reads.into_iter().enumerate() {
                queue.jobs.push_back(Job {
                    handle: handle.clone(),
                    batch: batch.clone(),
                    index,
                    read,
                });
            }
            queue.jobs.len()
        };
        if waiting > 1 {
            self.start();
            for _ in 0..waiting.min(self.threads) {
                self.shared.work.notify_one();
            }
        }
        PoolTicket {
            shared: self.shared.clone(),
            batch,
            lone,
            // Without a single worker the waiter has to do all the reading.
            unattended: guard(&self.workers).is_empty(),
        }
    }

    /// Starts the workers, the first time they are needed.
    fn start(&self) {
        let mut workers = guard(&self.workers);
        if !workers.is_empty() {
            return;
        }
        for _ in 0..self.threads {
            let shared = self.shared.clone();
            let spawned = std::thread::Builder::new()
                .name("disk-read".into())
                .stack_size(READ_STACK_BYTES)
                .spawn(move || shared.work());
            match spawned {
                Ok(worker) => workers.push(worker),
                Err(error) => {
                    tracing::warn!(%error, "a read thread did not start");
                    break;
                }
            }
        }
    }
}

impl Drop for ReadPool {
    fn drop(&mut self) {
        guard(&self.shared.queue).closed = true;
        self.shared.work.notify_all();
        for worker in guard(&self.workers).drain(..) {
            // A worker that panicked has nothing left to give back.
            let _ = worker.join();
        }
    }
}

/// Reads in flight in the pool.
struct PoolTicket {
    shared: Arc<PoolShared>,
    batch: Arc<Batch>,
    lone: bool,
    unattended: bool,
}

impl PoolTicket {
    fn wait(self) -> Result<Vec<ReadReq>> {
        if self.lone || self.unattended {
            while let Some(job) = self.take_job() {
                job.run();
            }
        }
        self.batch.wait()
    }

    /// A read of this ticket that no worker has taken.
    fn take_job(&self) -> Option<Job> {
        let mut queue = guard(&self.shared.queue);
        let at = queue
            .jobs
            .iter()
            .position(|job| Arc::ptr_eq(&job.batch, &self.batch))?;
        queue.jobs.remove(at)
    }
}

impl Drop for PoolTicket {
    fn drop(&mut self) {
        // Nobody will look at these reads, so those not started are never made. One that a
        // worker has keeps its buffer until it ends.
        guard(&self.shared.queue)
            .jobs
            .retain(|job| !Arc::ptr_eq(&job.batch, &self.batch));
    }
}

/// What a ticket of this disk holds.
enum Ticket {
    Pool(PoolTicket),
    /// Boxed: a ring is many times the size of the other.
    #[cfg(target_os = "linux")]
    Ring(Box<RingTicket>),
}

/// The two ways to read, shared by a disk and its files.
struct Readers {
    pool: ReadPool,
    #[cfg(target_os = "linux")]
    rings: Option<Arc<Rings>>,
}

/// The data folder on a real file system.
pub(super) struct RealDisk {
    root: PathBuf,
    syncs: Arc<Syncs>,
    readers: Arc<Readers>,
    warned_no_direct: AtomicBool,
}

impl RealDisk {
    pub(super) fn new(
        root: PathBuf,
        read_threads: usize,
        #[cfg(target_os = "linux")] rings: Option<Arc<Rings>>,
    ) -> RealDisk {
        RealDisk {
            root,
            syncs: Arc::default(),
            readers: Arc::new(Readers {
                pool: ReadPool::new(read_threads),
                #[cfg(target_os = "linux")]
                rings,
            }),
            warned_no_direct: AtomicBool::new(false),
        }
    }

    fn full(&self, path: &DbPath) -> PathBuf {
        if path.as_str().is_empty() {
            self.root.clone()
        } else {
            self.root.join(path.as_str())
        }
    }

    fn warn_no_direct(&self) {
        if !self.warned_no_direct.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "this file system refuses direct I/O: direct files go through the system's cache"
            );
        }
    }

    /// Opens with `O_DIRECT` when the file is direct and the file system takes it.
    #[cfg(target_os = "linux")]
    fn open_fd(
        &self,
        flags: OFlags,
        direct: bool,
        open: impl Fn(OFlags) -> rustix::io::Result<OwnedFd>,
    ) -> rustix::io::Result<OwnedFd> {
        if !direct {
            return open(flags);
        }
        match open(flags | OFlags::DIRECT) {
            Err(Errno::INVAL) => {
                let fd = open(flags)?;
                self.warn_no_direct();
                Ok(fd)
            }
            result => result,
        }
    }

    /// Opens and turns the cache off with `F_NOCACHE` when the file is direct.
    #[cfg(target_vendor = "apple")]
    fn open_fd(
        &self,
        flags: OFlags,
        direct: bool,
        open: impl Fn(OFlags) -> rustix::io::Result<OwnedFd>,
    ) -> rustix::io::Result<OwnedFd> {
        let fd = open(flags)?;
        if direct {
            match rustix::fs::fcntl_nocache(&fd, true) {
                Err(Errno::INVAL | Errno::NOTSUP) => self.warn_no_direct(),
                result => result?,
            }
        }
        Ok(fd)
    }

    /// Opens the file of [`Disk::open`].
    fn open_file(&self, path: &DbPath, opts: OpenOpts) -> Result<File> {
        let full = self.full(path);
        let mut flags = OFlags::CLOEXEC;
        flags |= if opts.write {
            OFlags::RDWR
        } else {
            OFlags::RDONLY
        };
        if opts.create {
            flags |= OFlags::CREATE;
        }
        let fd = self
            .open_fd(flags, opts.direct, |flags| {
                rustix::io::retry_on_intr(|| rustix::fs::open(&full, flags, FILE_MODE))
            })
            .map_err(|errno| io_error("open", path.as_str(), errno))?;
        let file = File::from(fd);
        let meta = file
            .metadata()
            .map_err(|e| Error::io("open", path.as_str(), &e))?;
        // A folder opens for reading too, and is not a file.
        if !meta.is_file() {
            let kind = if meta.is_dir() {
                ErrorKind::IsADirectory
            } else {
                ErrorKind::InvalidInput
            };
            return Err(kind_error("open", path.as_str(), kind));
        }
        Ok(file)
    }

    /// Takes an open file in.
    fn adopt(&self, file: File, path: &DbPath, opts: OpenOpts) -> Result<RealFile> {
        let meta = file
            .metadata()
            .map_err(|e| Error::io("open", path.as_str(), &e))?;
        let id = (meta.dev(), meta.ino());
        Ok(RealFile {
            handle: Arc::new(Handle {
                file: Arc::new(file),
                path: path.clone(),
                direct: opts.direct,
            }),
            write: opts.write,
            id,
            gate: self.syncs.gate(id),
            syncs: self.syncs.clone(),
            readers: self.readers.clone(),
        })
    }
}

impl Disk for RealDisk {
    fn open(&self, path: &DbPath, opts: OpenOpts) -> Result<Arc<dyn DiskFile>> {
        let file = self.open_file(path, opts)?;
        Ok(Arc::new(self.adopt(file, path, opts)?))
    }

    fn list(&self, dir: &DbPath) -> Result<Vec<DirEntry>> {
        let failed = |e: std::io::Error| Error::io("list", dir.as_str(), &e);
        let mut files = Vec::new();
        for entry in std::fs::read_dir(self.full(dir)).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            // No path of ours is anything but ASCII, so such a file is not ours.
            let Ok(name) = entry.file_name().into_string() else {
                tracing::warn!(dir = dir.as_str(), "left out a name that is not UTF-8");
                continue;
            };
            let meta = match std::fs::metadata(entry.path()) {
                Ok(meta) => meta,
                // Removed or renamed since the folder was read.
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(failed(error)),
            };
            if meta.is_file() {
                files.push(DirEntry {
                    name,
                    len: meta.len(),
                });
            }
        }
        files.sort();
        Ok(files)
    }

    fn rename(&self, from: &DbPath, to: &DbPath) -> Result<()> {
        rustix::fs::rename(self.full(from), self.full(to))
            .map_err(|errno| io_error("rename", from.as_str(), errno))
    }

    fn remove(&self, path: &DbPath) -> Result<()> {
        rustix::fs::unlink(self.full(path))
            .map_err(|errno| io_error("remove", path.as_str(), errno))
    }

    fn create_dir(&self, path: &DbPath) -> Result<()> {
        let full = self.full(path);
        match rustix::fs::mkdir(&full, FOLDER_MODE) {
            Ok(()) => Ok(()),
            Err(Errno::EXIST) => {
                let meta = std::fs::metadata(&full)
                    .map_err(|e| Error::io("create_dir", path.as_str(), &e))?;
                if meta.is_dir() {
                    Ok(())
                } else {
                    Err(kind_error(
                        "create_dir",
                        path.as_str(),
                        ErrorKind::AlreadyExists,
                    ))
                }
            }
            Err(errno) => Err(io_error("create_dir", path.as_str(), errno)),
        }
    }

    fn sync_dir(&self, dir: &DbPath) -> Result<()> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let fd =
            rustix::io::retry_on_intr(|| rustix::fs::open(self.full(dir), flags, Mode::empty()))
                .map_err(|errno| io_error("sync_dir", dir.as_str(), errno))?;
        let folder = Arc::new(File::from(fd));
        let meta = folder
            .metadata()
            .map_err(|e| Error::io("sync_dir", dir.as_str(), &e))?;
        let id = (meta.dev(), meta.ino());
        let gate = self.syncs.gate(id);
        self.syncs
            .run(dir, &folder, id, &gate, || sync_folder(&folder))
    }

    fn free_bytes(&self) -> Result<u64> {
        let stat =
            rustix::fs::statvfs(&self.root).map_err(|errno| io_error("free_bytes", "", errno))?;
        // The blocks an ordinary user can still fill.
        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }

    fn lock(&self, path: &DbPath) -> Result<Box<dyn Send + Sync>> {
        let flags = OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC;
        let full = self.full(path);
        let fd = rustix::io::retry_on_intr(|| rustix::fs::open(&full, flags, FILE_MODE))
            .map_err(|errno| io_error("lock", path.as_str(), errno))?;
        match rustix::fs::flock(&fd, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Box::new(Locked(fd))),
            Err(Errno::WOULDBLOCK) => Err(Error::AlreadyExists { what: "lock" }),
            Err(errno) => Err(io_error("lock", path.as_str(), errno)),
        }
    }
}

/// A lock on a file, held until dropped.
struct Locked(OwnedFd);

impl Drop for Locked {
    fn drop(&mut self) {
        // Closing would release it, but a program that is just being started holds a copy of the
        // descriptor for a moment. If this fails, closing is all that is left.
        let _ = rustix::fs::flock(&self.0, FlockOperation::Unlock);
    }
}

struct RealFile {
    handle: Arc<Handle>,
    write: bool,
    id: FileId,
    gate: Arc<Mutex<()>>,
    syncs: Arc<Syncs>,
    readers: Arc<Readers>,
}

impl RealFile {
    fn check_writable(&self) -> Result<()> {
        if self.write {
            Ok(())
        } else {
            Err(Error::InvalidArgument(format!(
                "{} is not open for writing",
                self.handle.path
            )))
        }
    }
}

impl DiskFile for RealFile {
    fn len(&self) -> Result<u64> {
        self.handle
            .file
            .metadata()
            .map(|meta| meta.len())
            .map_err(|e| Error::io("len", self.handle.path.as_str(), &e))
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        self.check_writable()?;
        if self.handle.direct {
            check_aligned(offset, data)?;
        }
        if !in_range(offset, data.len()) {
            return Err(Error::InvalidArgument(format!(
                "cannot write {} bytes at offset {offset}",
                data.len()
            )));
        }
        let path = self.handle.path.as_str();
        write_all(data, offset, self.handle.direct, |rest, at| {
            rustix::io::pwrite(&*self.handle.file, rest, at)
        })
        .map_err(|short| match short {
            Short::Nothing => kind_error("write", path, ErrorKind::WriteZero),
            Short::Failed(errno) => io_error("write", path, errno),
        })
    }

    fn submit_reads(&self, reads: Vec<ReadReq>) -> Result<ReadTicket> {
        if self.handle.direct {
            for read in &reads {
                check_aligned(read.offset, &read.buf)?;
            }
        }
        #[cfg(target_os = "linux")]
        let reads = match &self.readers.rings {
            Some(rings) => match rings.submit(&self.handle, reads) {
                Ok(ticket) => {
                    let ticket = Ticket::Ring(Box::new(ticket));
                    return Ok(ReadTicket::new(Box::new(ticket)));
                }
                // No ring is free: the pool reads them.
                Err(reads) => reads,
            },
            None => reads,
        };
        let ticket = self.readers.pool.submit(&self.handle, reads);
        Ok(ReadTicket::new(Box::new(Ticket::Pool(ticket))))
    }

    fn wait(&self, ticket: ReadTicket) -> Result<Vec<ReadReq>> {
        match *ticket.downcast::<Ticket>()? {
            Ticket::Pool(ticket) => ticket.wait(),
            #[cfg(target_os = "linux")]
            Ticket::Ring(ticket) => ticket.wait(),
        }
    }

    fn sync_data(&self) -> Result<()> {
        let file = &self.handle.file;
        self.syncs
            .run(&self.handle.path, file, self.id, &self.gate, || {
                sync_file(file)
            })
    }

    fn truncate(&self, len: u64) -> Result<()> {
        self.check_writable()?;
        rustix::io::retry_on_intr(|| rustix::fs::ftruncate(&*self.handle.file, len))
            .map_err(|errno| self.handle.error("truncate", errno))
    }
}

/// A folder of its own for one test, removed afterwards.
#[cfg(test)]
pub(super) mod scratch {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub struct Dir(pub PathBuf);

    impl Dir {
        pub fn new() -> Dir {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                "env-unit-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir(&path).unwrap();
            Dir(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::scratch::Dir;
    use super::*;
    use crate::AlignedBuf;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    fn disk(dir: &Dir, read_threads: usize) -> RealDisk {
        RealDisk::new(
            dir.0.clone(),
            read_threads,
            #[cfg(target_os = "linux")]
            None,
        )
    }

    fn path(name: &str) -> DbPath {
        DbPath::new(name).unwrap()
    }

    const WRITE: OpenOpts = OpenOpts {
        create: true,
        write: true,
        direct: false,
    };

    fn read_at(offset: u64, len: usize) -> ReadReq {
        ReadReq {
            offset,
            buf: AlignedBuf::zeroed(len).unwrap(),
        }
    }

    /// Where each call of a [`scripted`] writer was asked: offset and length.
    type Asked = Arc<Mutex<Vec<(u64, usize)>>>;

    /// A call for [`write_all`] that answers from a list and records where it was asked.
    fn scripted(
        answers: &[rustix::io::Result<usize>],
    ) -> (impl FnMut(&[u8], u64) -> rustix::io::Result<usize>, Asked) {
        let mut answers: VecDeque<_> = answers.iter().copied().collect();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let call = move |data: &[u8], at: u64| {
            guard(&log).push((at, data.len()));
            answers.pop_front().expect("no more calls expected")
        };
        (call, asked)
    }

    #[test]
    fn a_short_write_goes_on_until_every_byte_is_written() {
        let (call, asked) = scripted(&[Ok(3), Err(Errno::INTR), Ok(5), Ok(2)]);
        assert_eq!(write_all(&[0; 10], 100, false, call), Ok(()));
        assert_eq!(*guard(&asked), [(100, 10), (103, 7), (103, 7), (108, 2)]);
    }

    #[test]
    fn a_short_direct_write_goes_on_from_the_last_multiple_of_4096() {
        let (call, asked) = scripted(&[Ok(6000), Ok(4096), Ok(4096)]);
        assert_eq!(write_all(&[0; 12288], 8192, true, call), Ok(()));
        assert_eq!(
            *guard(&asked),
            [(8192, 12288), (12288, 8192), (16384, 4096)]
        );
    }

    #[test]
    fn a_write_that_stops_short_is_never_success() {
        let (call, _) = scripted(&[Ok(4), Ok(0)]);
        assert_eq!(write_all(&[0; 10], 0, false, call), Err(Short::Nothing));
        let (call, _) = scripted(&[Ok(4), Err(Errno::IO)]);
        assert_eq!(
            write_all(&[0; 10], 0, false, call),
            Err(Short::Failed(Errno::IO))
        );
        // Less than a block, again and again: not forever.
        let (call, asked) = scripted(&[Ok(100); 5]);
        assert_eq!(write_all(&[0; 8192], 0, true, call), Err(Short::Nothing));
        assert_eq!(guard(&asked).len(), 5);
    }

    #[test]
    fn a_full_disk_or_quota_is_disk_full() {
        for errno in [Errno::NOSPC, Errno::DQUOT] {
            assert_eq!(io_error("write", "f", errno), Error::DiskFull);
        }
    }

    #[test]
    fn a_short_read_goes_on_and_an_early_end_is_an_error() {
        let file = *b"0123456789";
        // A call that gives at most 3 bytes and is interrupted now and then.
        let mut calls = 0;
        let mut pread = |buf: &mut [u8], at: u64| {
            calls += 1;
            if calls % 2 == 0 {
                return Err(Errno::INTR);
            }
            let rest = &file[(at as usize).min(file.len())..];
            let got = buf.len().min(rest.len()).min(3);
            buf[..got].copy_from_slice(&rest[..got]);
            Ok(got)
        };
        let mut buf = [0; 8];
        let mut progress = Progress::default();
        assert_eq!(
            read_all(&mut buf, 1, false, &mut progress, &mut pread),
            Ok(())
        );
        assert_eq!(&buf, b"12345678");
        let mut progress = Progress::default();
        assert_eq!(
            read_all(&mut buf, 3, false, &mut progress, &mut pread),
            Err(Short::Nothing)
        );
        assert_eq!(progress.done, 7);
    }

    #[test]
    fn a_direct_read_of_a_file_with_an_odd_length_ends_in_an_error() {
        const LEN: u64 = 4196;
        let mut asked = Vec::new();
        let mut pread = |buf: &mut [u8], at: u64| {
            asked.push(at);
            assert_eq!(at % 4096, 0, "a direct call at an odd offset");
            Ok(buf.len().min(LEN.saturating_sub(at) as usize))
        };
        let mut buf = [0; 8192];
        let result = read_all(&mut buf, 0, true, &mut Progress::default(), &mut pread);
        assert_eq!(result, Err(Short::Nothing));
        assert!(asked.len() <= 6, "{asked:?}");
    }

    /// A pipe takes writes and cannot be synced, on Linux and on macOS.
    fn unsyncable(disk: &RealDisk, name: &str, pipe: &std::io::PipeWriter) -> RealFile {
        let file = File::from(OwnedFd::from(pipe.try_clone().unwrap()));
        disk.adopt(file, &path(name), WRITE).unwrap()
    }

    #[test]
    fn a_failed_sync_is_final_and_is_not_tried_again() {
        let dir = Dir::new();
        let disk = disk(&dir, 0);
        let (_reader, writer) = std::io::pipe().unwrap();
        let file = unsyncable(&disk, "log", &writer);
        let calls = || disk.syncs.calls.load(Ordering::Relaxed);
        let failed = |name: &str| Err(Error::SyncFailed { path: name.into() });

        assert_eq!(file.sync_data(), failed("log"));
        assert_eq!(calls(), 1);
        for _ in 0..3 {
            assert_eq!(file.sync_data(), failed("log"));
        }
        // Any other handle of that path, even of a file that syncs well.
        let sound = disk.open(&path("log"), WRITE).unwrap();
        assert_eq!(sound.sync_data(), failed("log"));
        // And the same file under another name, as after a rename.
        let renamed = unsyncable(&disk, "log.old", &writer);
        assert_eq!(renamed.sync_data(), failed("log.old"));
        assert_eq!(calls(), 1, "no second system call");

        let other = disk.open(&path("other"), WRITE).unwrap();
        assert_eq!(other.sync_data(), Ok(()));
        assert_eq!(calls(), 2);
    }

    #[test]
    fn a_sync_waits_for_the_one_before_it_on_the_same_file() {
        let dir = Dir::new();
        let disk = disk(&dir, 0);
        let folder = Arc::new(File::open(&dir.0).unwrap());
        let id = (1, 2);
        let gate = disk.syncs.gate(id);
        assert!(Arc::ptr_eq(&gate, &disk.syncs.gate(id)));
        let (entered, has_entered) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let released = Mutex::new(released);
        let second_calls = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                disk.syncs.run(&path("d"), &folder, id, &gate, || {
                    entered.send(()).unwrap();
                    guard(&released).recv().unwrap();
                    Err(Errno::IO)
                })
            });
            has_entered.recv().unwrap();
            let second = scope.spawn(|| {
                disk.syncs.run(&path("d"), &folder, id, &gate, || {
                    second_calls.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                })
            });
            std::thread::sleep(std::time::Duration::from_millis(50));
            // Looked at now, asserted once the first is free: a panic here would never end.
            let overlapped = second.is_finished();
            release.send(()).unwrap();
            assert!(!overlapped, "ran while the first was still out");
            let failed = Err(Error::SyncFailed { path: "d".into() });
            assert_eq!(first.join().unwrap(), failed);
            assert_eq!(second.join().unwrap(), failed);
        });
        assert_eq!(second_calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_folder_whose_sync_failed_is_not_synced_again() {
        let dir = Dir::new();
        let disk = disk(&dir, 0);
        disk.create_dir(&path("seg")).unwrap();
        let folder = Arc::new(File::open(dir.0.join("seg")).unwrap());
        let meta = folder.metadata().unwrap();
        let id = (meta.dev(), meta.ino());
        let gate = disk.syncs.gate(id);
        assert!(
            disk.syncs
                .run(&path("seg"), &folder, id, &gate, || Err(Errno::IO))
                .is_err()
        );
        assert_eq!(
            disk.sync_dir(&path("seg")),
            Err(Error::SyncFailed { path: "seg".into() })
        );
        assert_eq!(disk.syncs.calls.load(Ordering::Relaxed), 1);
        assert_eq!(disk.sync_dir(&DbPath::root()), Ok(()));
    }

    #[test]
    fn the_locks_of_closed_files_are_dropped() {
        let syncs = Syncs::default();
        for ino in 0..1_000 {
            drop(syncs.gate((0, ino)));
        }
        assert!(guard(&syncs.state).gates.len() <= 16);
    }

    #[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
    #[test]
    fn a_write_to_a_full_device_is_disk_full() {
        let dir = Dir::new();
        let disk = disk(&dir, 0);
        let full = File::options().write(true).open("/dev/full").unwrap();
        let file = disk.adopt(full, &path("full"), WRITE).unwrap();
        assert_eq!(file.write_at(0, b"x"), Err(Error::DiskFull));
    }

    #[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
    #[test]
    fn a_direct_file_is_opened_past_the_cache() {
        #[cfg(target_os = "linux")]
        {
            let dir = Dir::new();
            let disk = disk(&dir, 0);
            let direct = OpenOpts {
                direct: true,
                ..WRITE
            };
            for (opts, expected) in [(direct, true), (WRITE, false)] {
                let file = disk.open_file(&path("f"), opts).unwrap();
                let flags = rustix::fs::fcntl_getfl(&file).unwrap();
                assert_eq!(
                    flags.contains(OFlags::DIRECT),
                    expected,
                    "TMPDIR must be on a file system that takes O_DIRECT"
                );
            }
        }
    }

    #[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
    #[test]
    fn files_and_locks_are_closed_in_a_started_program() {
        #[cfg(target_os = "linux")]
        {
            let dir = Dir::new();
            let disk = disk(&dir, 0);
            let file = disk.open_file(&path("f"), WRITE).unwrap();
            let _lock = disk.lock(&path("LOCK")).unwrap();
            let cloexec = |fd: &str| {
                let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).unwrap();
                let flags = info.lines().find_map(|l| l.strip_prefix("flags:")).unwrap();
                let flags = u32::from_str_radix(flags.trim(), 8).unwrap();
                flags & OFlags::CLOEXEC.bits() != 0
            };
            let mine = std::fs::canonicalize(&dir.0).unwrap();
            let open: Vec<String> = std::fs::read_dir("/proc/self/fd")
                .unwrap()
                .filter_map(|entry| {
                    let entry = entry.unwrap();
                    let target = std::fs::read_link(entry.path()).ok()?;
                    let ours = target.starts_with(&mine);
                    ours.then(|| entry.file_name().into_string().unwrap())
                })
                .collect();
            assert_eq!(open.len(), 2, "the file and the lock file");
            assert!(open.iter().all(|fd| cloexec(fd)));
            drop(file);
        }
    }

    #[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
    #[test]
    fn a_refused_o_direct_opens_normally_and_warns_once() {
        #[cfg(target_os = "linux")]
        {
            let dir = Dir::new();
            let disk = disk(&dir, 0);
            let name = dir.0.join("f");
            let refuses = |flags: OFlags| {
                if flags.contains(OFlags::DIRECT) {
                    Err(Errno::INVAL)
                } else {
                    rustix::fs::open(&name, flags, FILE_MODE)
                }
            };
            let flags = OFlags::RDWR | OFlags::CREATE;
            assert!(!disk.warned_no_direct.load(Ordering::Relaxed));
            assert!(disk.open_fd(flags, true, refuses).is_ok());
            assert!(disk.warned_no_direct.load(Ordering::Relaxed));
            assert!(disk.open_fd(flags, true, refuses).is_ok());
            // Any other refusal is an error, and so is EINVAL without O_DIRECT.
            let denied = |_| Err(Errno::ACCESS);
            assert_eq!(
                disk.open_fd(flags, true, denied).map(drop),
                Err(Errno::ACCESS)
            );
            let invalid = |_| Err(Errno::INVAL);
            assert_eq!(
                disk.open_fd(flags, true, invalid).map(drop),
                Err(Errno::INVAL)
            );
        }
    }

    #[test]
    fn a_folder_is_not_a_file_and_files_are_private() {
        let dir = Dir::new();
        let disk = disk(&dir, 0);
        disk.create_dir(&path("seg")).unwrap();
        for name in [path("seg"), DbPath::root()] {
            assert_eq!(
                disk.open(&name, OpenOpts::default()).map(drop),
                Err(kind_error("open", name.as_str(), ErrorKind::IsADirectory))
            );
        }
        disk.open(&path("seg/1"), WRITE).unwrap();
        drop(disk.lock(&path("LOCK")).unwrap());
        for (name, mode) in [("seg", 0o700), ("seg/1", 0o600), ("LOCK", 0o600)] {
            let found = std::fs::metadata(dir.0.join(name)).unwrap().mode() & 0o777;
            // The process's umask may take bits away, never add them.
            assert_eq!(found & !mode, 0, "{name} has mode {found:o}");
        }
    }

    #[test]
    fn the_pool_starts_its_threads_only_for_reads_that_wait_together() {
        let dir = Dir::new();
        let disk = disk(&dir, 3);
        let file = disk.open(&path("f"), WRITE).unwrap();
        file.write_at(0, b"0123456789").unwrap();
        let workers = || guard(&disk.readers.pool.workers).len();

        // One read at a time runs on the caller's thread: no thread exists to run it elsewhere.
        for offset in 0..3 {
            let done = file.read_many(vec![read_at(offset, 2)]).unwrap();
            assert_eq!(done[0].buf[0], b'0' + offset as u8);
        }
        assert_eq!(workers(), 0);

        // Two single reads in flight go to the workers, so that they overlap.
        let first = file.submit_reads(vec![read_at(0, 4)]).unwrap();
        assert_eq!(workers(), 0);
        let second = file.submit_reads(vec![read_at(4, 4)]).unwrap();
        assert_eq!(workers(), 3);
        assert_eq!(&*file.wait(second).unwrap()[0].buf, b"4567");
        assert_eq!(&*file.wait(first).unwrap()[0].buf, b"0123");
    }

    #[test]
    fn a_dropped_ticket_takes_its_waiting_reads_with_it() {
        let dir = Dir::new();
        let disk = disk(&dir, 0);
        let file = disk.open(&path("f"), WRITE).unwrap();
        let ticket = file.submit_reads(vec![read_at(0, 1)]).unwrap();
        assert_eq!(guard(&disk.readers.pool.shared.queue).jobs.len(), 1);
        drop(ticket);
        assert_eq!(guard(&disk.readers.pool.shared.queue).jobs.len(), 0);
    }

    #[test]
    fn the_failure_of_the_earliest_read_is_the_one_returned() {
        let batch = Batch::new(3);
        batch.finish(2, Err(Error::Cancelled));
        batch.finish(1, Err(Error::Timeout));
        batch.finish(0, Ok(read_at(0, 1)));
        assert_eq!(batch.wait().map(drop), Err(Error::Timeout));
    }
}
