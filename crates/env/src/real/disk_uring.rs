//! Parallel reads through `io_uring` on Linux.
//!
//! # Why the buffers are safe
//!
//! The kernel may write into a buffer from the moment its entry is submitted until its completion
//! is reaped, at any time and from another thread. A [`RingTicket`] owns every buffer and its
//! ring for exactly that long:
//!
//! - `in_flight` counts the entries put on the ring whose completions have not been reaped.
//! - No buffer, and no reference to its bytes, leaves the ticket while `in_flight > 0`:
//!   [`RingTicket::wait`] takes the reads only after the count is zero.
//! - Dropping the ticket waits for zero before the buffers are freed.
//! - Should the ring refuse to be waited on, the buffers and the ring are leaked, never freed.
//! - Moving the ticket, or a `ReadReq`, moves the pointer to the bytes, not the bytes.
//! - Leaking the ticket (`mem::forget`) leaks the buffers with it, which is safe.
//!
//! The file stays open for as long as the ticket holds its [`Handle`].

use super::disk_pread::{Handle, MAX_CALL_BYTES, Progress, guard, in_range};
use crate::{AlignedBuf, DbPath, ReadReq};
use base::{Error, Result};
use io_uring::{IoUring, Probe, opcode, types};
use rustix::io::Errno;
use std::fs::File;
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Rings of one disk. A ticket holds one until it is waited for or dropped.
const MAX_RINGS: usize = 32;
/// Tries, a millisecond apart, of a call that is short of memory before the reads are given up.
const MAX_BUSY: u32 = 1000;

#[derive(Default)]
struct Pool {
    idle: Vec<IoUring>,
    /// The rings that exist, idle or held by a ticket.
    made: usize,
}

/// The rings of one disk.
pub(super) struct Rings {
    entries: u32,
    pool: Mutex<Pool>,
}

/// What the start-up probe says of a failure: a refusal to fall back from, or a real error.
fn refusal<T>(what: &str, error: &std::io::Error) -> Result<std::result::Result<T, String>> {
    match error.kind() {
        // ENOSYS, EPERM or EACCES, EINVAL, ENOMEM.
        ErrorKind::Unsupported
        | ErrorKind::PermissionDenied
        | ErrorKind::InvalidInput
        | ErrorKind::OutOfMemory => Ok(Err(format!("{what}: {error}"))),
        _ => Err(Error::io("io_uring", "", error)),
    }
}

impl Rings {
    /// Builds the first ring and proves that it reads. `Ok(Err(reason))` when the system refuses
    /// `io_uring` and the reads have to go another way.
    pub(super) fn probe(entries: u32) -> Result<std::result::Result<Arc<Rings>, String>> {
        let ring = match IoUring::new(entries) {
            Ok(ring) => ring,
            Err(error) => return refusal("setting up a ring", &error),
        };
        let mut probe = Probe::new();
        if let Err(error) = ring.submitter().register_probe(&mut probe) {
            return refusal("asking what a ring can do", &error);
        }
        if !probe.is_supported(opcode::Read::CODE) {
            return Ok(Err("a ring has no read operation".into()));
        }
        let rings = Arc::new(Rings {
            entries,
            pool: Mutex::new(Pool {
                idle: vec![ring],
                made: 1,
            }),
        });
        // One read, because operations can be refused one by one.
        let zero = match File::open("/dev/zero") {
            Ok(zero) => zero,
            Err(error) => return Ok(Err(format!("no /dev/zero for the test read: {error}"))),
        };
        let handle = Arc::new(Handle {
            file: Arc::new(zero),
            path: DbPath::root(),
            direct: false,
        });
        let mut buf = AlignedBuf::zeroed(4096)?;
        buf.fill(0xFF);
        let ticket = match RingTicket::start(&rings, &handle, vec![ReadReq { offset: 0, buf }]) {
            Ok(ticket) => ticket,
            Err((errno, _)) => {
                let errno = errno.unwrap_or(Errno::NOMEM);
                return refusal("submitting the test read", &errno.into());
            }
        };
        match ticket.wait() {
            Ok(reads) if reads.iter().all(|read| read.buf.iter().all(|b| *b == 0)) => Ok(Ok(rings)),
            Ok(_) => Ok(Err("the test read gave wrong bytes".into())),
            Err(Error::Io { kind, .. }) => refusal("the test read", &kind.into()),
            Err(error) => Err(error),
        }
    }

    /// Submits the reads on a ring of their own. They come back when no ring is to be had.
    pub(super) fn submit(
        self: &Arc<Rings>,
        handle: &Arc<Handle>,
        reads: Vec<ReadReq>,
    ) -> std::result::Result<RingTicket, Vec<ReadReq>> {
        RingTicket::start(self, handle, reads).map_err(|(_, reads)| reads)
    }

    fn take(&self) -> Option<IoUring> {
        {
            let mut pool = guard(&self.pool);
            if let Some(ring) = pool.idle.pop() {
                return Some(ring);
            }
            if pool.made >= MAX_RINGS {
                return None;
            }
            pool.made += 1;
        }
        match IoUring::new(self.entries) {
            Ok(ring) => Some(ring),
            Err(error) => {
                tracing::warn!(%error, "no further ring: the read threads read instead");
                guard(&self.pool).made -= 1;
                None
            }
        }
    }

    /// Takes a ring back. It has no entry left.
    fn give(&self, ring: IoUring) {
        guard(&self.pool).idle.push(ring);
    }

    /// Notes that a ring is gone.
    fn lose(&self) {
        guard(&self.pool).made -= 1;
    }
}

/// What one completion says.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// So many bytes were read. None is the end of the file.
    Got(usize),
    /// Interrupted, out of a resource or cancelled, say by the end of the thread that submitted:
    /// `pread` does it instead.
    Redo,
    Failed(Errno),
}

fn judge(result: i32) -> Outcome {
    match usize::try_from(result) {
        Ok(got) => Outcome::Got(got),
        Err(_) => match Errno::from_raw_os_error(result.wrapping_neg()) {
            Errno::INTR | Errno::AGAIN | Errno::CANCELED => Outcome::Redo,
            errno => Outcome::Failed(errno),
        },
    }
}

/// Reads in flight on a ring of their own.
pub(super) struct RingTicket {
    rings: Arc<Rings>,
    /// `None` once it is lost.
    ring: Option<IoUring>,
    handle: Arc<Handle>,
    reads: Vec<(ReadReq, Progress)>,
    /// The first read that was not put on the ring yet.
    next: usize,
    in_flight: usize,
    failed: Option<Error>,
}

impl RingTicket {
    /// Takes a ring, puts on it as many reads as it holds and submits once. On failure the
    /// kernel has taken nothing, and the reads come back.
    fn start(
        rings: &Arc<Rings>,
        handle: &Arc<Handle>,
        reads: Vec<ReadReq>,
    ) -> std::result::Result<RingTicket, (Option<Errno>, Vec<ReadReq>)> {
        let Some(ring) = rings.take() else {
            return Err((None, reads));
        };
        let mut ticket = RingTicket {
            rings: rings.clone(),
            ring: Some(ring),
            handle: handle.clone(),
            reads: reads
                .into_iter()
                .map(|read| (read, Progress::default()))
                .collect(),
            next: 0,
            in_flight: 0,
            failed: None,
        };
        ticket.fill();
        match ticket.enter(0) {
            Ok(()) => Ok(ticket),
            Err(errno) => {
                // An error means that the call submitted no entry at all, so the kernel has
                // none of the buffers. The ring still holds the entries: it is thrown away.
                ticket.in_flight = 0;
                if ticket.ring.take().is_some() {
                    ticket.rings.lose();
                }
                let reads = std::mem::take(&mut ticket.reads);
                Err((
                    Some(errno),
                    reads.into_iter().map(|(read, _)| read).collect(),
                ))
            }
        }
    }

    /// Submits what is on the ring and waits for `want` completions.
    fn enter(&mut self, want: usize) -> std::result::Result<(), Errno> {
        let Some(ring) = self.ring.as_mut() else {
            return Err(Errno::BADF);
        };
        let mut busy = 0;
        loop {
            let Err(error) = ring.submit_and_wait(want) else {
                return Ok(());
            };
            match Errno::from_io_error(&error) {
                Some(Errno::INTR) => {}
                Some(Errno::AGAIN | Errno::BUSY) if busy < MAX_BUSY => {
                    busy += 1;
                    std::thread::sleep(Duration::from_millis(1));
                }
                errno => return Err(errno.unwrap_or(Errno::IO)),
            }
        }
    }

    /// Puts waiting reads on the ring, as many as it has room for.
    fn fill(&mut self) {
        let room = self
            .ring
            .as_ref()
            .map_or(0, |ring| ring.params().sq_entries() as usize);
        while self.failed.is_none() && self.next < self.reads.len() && self.in_flight < room {
            self.queue(self.next);
            self.next += 1;
        }
    }

    /// Puts the rest of one read on the ring. The read has no entry there, and there is room,
    /// because no more are in flight than the ring has entries.
    fn queue(&mut self, index: usize) {
        let (Some(ring), Some((read, progress))) = (self.ring.as_mut(), self.reads.get_mut(index))
        else {
            return;
        };
        let rest = read.buf.len().saturating_sub(progress.done);
        if rest == 0 {
            return;
        }
        if !in_range(read.offset, read.buf.len()) {
            // Never handed to the ring, where offset -1 means "wherever the file stands".
            self.failed.get_or_insert(self.handle.end_of_file());
            return;
        }
        let entry = opcode::Read::new(
            types::Fd(self.handle.file.as_raw_fd()),
            read.buf[progress.done..].as_mut_ptr(),
            rest.min(MAX_CALL_BYTES) as u32,
        )
        .offset(read.offset + progress.done as u64)
        .build()
        .user_data(index as u64);
        // SAFETY: the entry's pointer and length lie inside the buffer of this read. The ticket
        // keeps the buffer and the file until the completion is reaped (see the module's notes),
        // and no other entry points into this buffer.
        if unsafe { ring.submission().push(&entry) }.is_ok() {
            self.in_flight += 1;
        } else {
            // Cannot happen; a read that is left out must not pass for done.
            self.failed
                .get_or_insert(self.handle.error("read", Errno::BUSY));
        }
    }

    /// Deals with every completion that has arrived.
    fn reap(&mut self) {
        while let Some((index, result)) = self.ring.as_mut().and_then(|ring| {
            let entry = ring.completion().next()?;
            Some((entry.user_data() as usize, entry.result()))
        }) {
            self.complete(index, result);
        }
    }

    fn complete(&mut self, index: usize, result: i32) {
        self.in_flight = self.in_flight.saturating_sub(1);
        if self.failed.is_some() {
            // The call fails whatever this one read says.
            return;
        }
        let Some((read, progress)) = self.reads.get_mut(index) else {
            return;
        };
        let failure = match judge(result) {
            Outcome::Got(got) => {
                if progress.advance(got, read.buf.len(), self.handle.direct) {
                    // A short read goes on from where it stopped; a full one adds nothing.
                    self.queue(index);
                    return;
                }
                self.handle.end_of_file()
            }
            Outcome::Redo => match self.handle.fill(read, progress) {
                Ok(()) => return,
                Err(error) => error,
            },
            Outcome::Failed(errno) => self.handle.error("read", errno),
        };
        self.failed = Some(failure);
    }

    /// Waits until the kernel holds none of the reads, starting those that wait for room as
    /// others end.
    fn drive(&mut self) {
        loop {
            self.fill();
            if self.in_flight == 0 {
                return;
            }
            if let Err(errno) = self.enter(1) {
                self.abandon(errno);
                return;
            }
            self.reap();
        }
    }

    /// The ring cannot be waited on, so the kernel may write into the buffers at any later time:
    /// they are never freed, and neither is the ring.
    fn abandon(&mut self, errno: Errno) {
        tracing::error!(
            path = self.handle.path.as_str(),
            error = %errno,
            "a ring failed with reads in flight: their memory is given up"
        );
        std::mem::forget(std::mem::take(&mut self.reads));
        std::mem::forget(self.ring.take());
        self.rings.lose();
        self.in_flight = 0;
        self.failed = Some(self.handle.error("read", errno));
    }

    pub(super) fn wait(mut self) -> Result<Vec<ReadReq>> {
        self.drive();
        if let Some(error) = self.failed.take() {
            return Err(error);
        }
        // `drive` started every read and left none in flight. Nothing half read leaves here.
        let reads = std::mem::take(&mut self.reads);
        if reads
            .iter()
            .any(|(read, progress)| progress.done < read.buf.len())
        {
            return Err(self.handle.end_of_file());
        }
        Ok(reads.into_iter().map(|(read, _)| read).collect())
    }
}

impl Drop for RingTicket {
    fn drop(&mut self) {
        // Blocks until the kernel is done with every buffer; see the module's notes.
        if self.in_flight > 0 {
            // Start nothing new.
            self.failed.get_or_insert(Error::Cancelled);
            self.drive();
        }
        if let Some(ring) = self.ring.take() {
            self.rings.give(ring);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::disk_pread::scratch::Dir;
    use super::*;
    use std::io::Write;
    use std::os::fd::OwnedFd;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn rings(entries: u32) -> Arc<Rings> {
        Rings::probe(entries).unwrap().expect("io_uring is refused")
    }

    fn handle(file: File) -> Arc<Handle> {
        Arc::new(Handle {
            file: Arc::new(file),
            path: DbPath::new("f").unwrap(),
            direct: false,
        })
    }

    /// A file of the bytes 0, 1, 2 and so on.
    fn counting(dir: &Dir, len: usize) -> Arc<Handle> {
        let name = dir.0.join("f");
        let bytes: Vec<u8> = (0..len).map(|i| i as u8).collect();
        std::fs::write(&name, bytes).unwrap();
        handle(File::open(name).unwrap())
    }

    fn read_at(offset: u64, len: usize) -> ReadReq {
        ReadReq {
            offset,
            buf: AlignedBuf::zeroed(len).unwrap(),
        }
    }

    fn submit(rings: &Arc<Rings>, handle: &Arc<Handle>, reads: Vec<ReadReq>) -> RingTicket {
        rings.submit(handle, reads).expect("a free ring")
    }

    fn eof() -> Error {
        Error::Io {
            op: "read",
            path: "f".into(),
            kind: ErrorKind::UnexpectedEof,
        }
    }

    #[test]
    fn more_reads_than_entries_all_come_back_in_order() {
        let dir = Dir::new();
        let file = counting(&dir, 1_000);
        let rings = rings(2);
        let reads = (0..100).map(|i| read_at(i * 7, 3)).collect();
        let done = submit(&rings, &file, reads).wait().unwrap();
        assert_eq!(done.len(), 100);
        for (i, read) in done.iter().enumerate() {
            assert_eq!(read.buf[0], (i * 7) as u8);
        }
        assert_eq!(guard(&rings.pool).idle.len(), 1, "the ring came back");
    }

    #[test]
    fn a_read_past_the_end_fails_and_the_ring_stays_good() {
        let dir = Dir::new();
        let file = counting(&dir, 100);
        let rings = rings(4);
        for bad in [
            read_at(98, 4),
            read_at(100, 1),
            read_at(1 << 40, 1),
            // Offset -1 would read from the file's own position and succeed.
            read_at(u64::MAX, 1),
            read_at(u64::MAX - 4095, 4096),
        ] {
            let reads = vec![read_at(0, 4), bad, read_at(4, 4)];
            let result = submit(&rings, &file, reads).wait();
            assert_eq!(result.map(drop), Err(eof()));
        }
        let done = submit(&rings, &file, vec![read_at(1, 2)]).wait().unwrap();
        assert_eq!(&*done[0].buf, [1, 2]);
    }

    #[test]
    fn with_every_ring_taken_the_reads_come_back() {
        let dir = Dir::new();
        let file = counting(&dir, 16);
        let rings = rings(1);
        let held: Vec<_> = (0..MAX_RINGS)
            .map(|_| submit(&rings, &file, vec![read_at(0, 1)]))
            .collect();
        let refused = rings.submit(&file, vec![read_at(3, 1)]).map(drop);
        assert_eq!(refused.unwrap_err()[0].offset, 3);
        drop(held);
        assert_eq!(guard(&rings.pool).idle.len(), MAX_RINGS);
        assert!(rings.submit(&file, vec![read_at(3, 1)]).is_ok());
    }

    #[test]
    fn dropping_a_ticket_waits_for_the_kernel() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let pipe = handle(File::from(OwnedFd::from(reader)));
        let rings = rings(4);
        // Nothing is in the pipe, so this read stays in flight.
        let ticket = submit(&rings, &pipe, vec![read_at(0, 16)]);
        let dropped = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                drop(ticket);
                dropped.store(true, Ordering::Release);
            });
            std::thread::sleep(Duration::from_millis(100));
            assert!(
                !dropped.load(Ordering::Acquire),
                "the buffer was freed with the kernel still able to write it"
            );
            writer.write_all(&[7; 16]).unwrap();
        });
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(guard(&rings.pool).idle.len(), 1);
    }

    #[test]
    fn a_short_completion_goes_on_from_where_it_stopped() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let pipe = handle(File::from(OwnedFd::from(reader)));
        let rings = rings(4);
        // The pipe has less than is asked for, so the first completion is short.
        writer.write_all(b"abc").unwrap();
        let ticket = submit(&rings, &pipe, vec![read_at(0, 8)]);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| ticket.wait());
            std::thread::sleep(Duration::from_millis(50));
            writer.write_all(b"defgh").unwrap();
            let done = waiting.join().unwrap().unwrap();
            assert_eq!(&*done[0].buf, b"abcdefgh");
        });
    }

    #[test]
    fn completions_that_pread_can_redo_are_told_apart() {
        assert_eq!(judge(5), Outcome::Got(5));
        assert_eq!(judge(0), Outcome::Got(0));
        for errno in [Errno::INTR, Errno::AGAIN, Errno::CANCELED] {
            assert_eq!(judge(-errno.raw_os_error()), Outcome::Redo);
        }
        assert_eq!(judge(-Errno::IO.raw_os_error()), Outcome::Failed(Errno::IO));
    }

    #[test]
    fn a_redone_completion_reads_the_bytes_with_pread() {
        let dir = Dir::new();
        let file = counting(&dir, 100);
        let rings = rings(4);
        let mut ticket = submit(&rings, &file, vec![read_at(10, 4)]);
        // Take the kernel's own completion off the ring, clear what it read, and say that the
        // read was cancelled instead.
        ticket.enter(1).unwrap();
        let taken = ticket.ring.as_mut().unwrap().completion().next();
        assert!(taken.is_some());
        ticket.reads[0].0.buf.fill(0);
        ticket.complete(0, -Errno::CANCELED.raw_os_error());
        assert_eq!((ticket.in_flight, &ticket.failed), (0, &None));
        assert_eq!(&*ticket.wait().unwrap()[0].buf, [10, 11, 12, 13]);
    }

    #[test]
    fn only_a_refusal_falls_back() {
        for errno in [
            Errno::NOSYS,
            Errno::PERM,
            Errno::ACCESS,
            Errno::INVAL,
            Errno::NOMEM,
        ] {
            let said = refusal::<()>("x", &errno.into());
            assert!(matches!(said, Ok(Err(_))), "{errno}: {said:?}");
        }
        for errno in [Errno::MFILE, Errno::IO] {
            let said = refusal::<()>("x", &errno.into());
            assert!(said.is_err(), "{errno}: {said:?}");
        }
        // No ring has this many entries: EINVAL.
        assert!(Rings::probe(1 << 24).unwrap().is_err());
    }
}
