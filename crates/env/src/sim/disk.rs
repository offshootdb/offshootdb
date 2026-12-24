//! The simulated disk: durable bytes, current bytes and what a crash keeps. Built in M01-S5.
//!
//! The disk lives in memory and holds no budget reservation: it stands for the disk, not for the
//! memory of the database under test.

use super::Faults;
use super::core::{Event, State, World, below, chance, coin};
use crate::{DbPath, DirEntry, Disk, DiskFile, OpenOpts, ReadReq, ReadTicket};
use base::{Error, Result};
use rand_chacha::ChaCha8Rng;
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::ops::Range;
use std::sync::Arc;

/// What the disk writes whole or not at all.
const SECTOR: u64 = 512;
const DIRECT_ALIGN: u64 = 4096;
/// A longer file is refused, so that a wrong offset is an error and not all of the memory.
const MAX_FILE_BYTES: u64 = 1 << 30;
/// The size of a disk with no `disk_full_at`.
const UNLIMITED_BYTES: u64 = 1 << 60;
/// 1 read in this many is short, with `short_reads`.
const SHORT_READ_ONE_IN: u64 = 64;

/// Files and their names. A name here is the text of a [`DbPath`].
#[derive(Default)]
pub(super) struct DiskState {
    inodes: BTreeMap<u64, Inode>,
    /// The names as calls see them.
    names: BTreeMap<String, Node>,
    /// The names before the first of `changes`.
    durable_names: BTreeMap<String, Node>,
    /// Every change of a name since then, oldest first.
    changes: Vec<NameChange>,
    last_inode: u64,
    /// Paths of files and folders whose sync failed once.
    failed_files: BTreeSet<String>,
    failed_dirs: BTreeSet<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Dir,
    File(u64),
}

#[derive(Default)]
struct Inode {
    /// The bytes a crash cannot take.
    durable: Vec<u8>,
    /// The bytes reads see: `durable` with all of `unsynced` applied.
    current: Vec<u8>,
    /// The writes and truncates since the last good sync, in order.
    unsynced: Vec<Change>,
    sync_failed: bool,
    /// Whether a name leads here.
    linked: bool,
    handles: u64,
    locked: bool,
}

enum Change {
    Write { offset: usize, data: Vec<u8> },
    Truncate { len: usize },
}

struct NameChange {
    edit: Edit,
    durable: bool,
}

enum Edit {
    Create {
        path: String,
        inode: u64,
    },
    MakeDir {
        path: String,
    },
    Rename {
        from: String,
        to: String,
        inode: u64,
        replaced: Option<u64>,
    },
    Remove {
        path: String,
        inode: u64,
    },
}

impl Edit {
    /// Whether the folder `dir` holds a name that this changes.
    fn touches(&self, dir: &str) -> bool {
        match self {
            Edit::Create { path, .. } | Edit::MakeDir { path } | Edit::Remove { path, .. } => {
                parent(path) == dir
            }
            Edit::Rename { from, to, .. } => parent(from) == dir || parent(to) == dir,
        }
    }

    /// The files whose names this changes.
    fn files(&self) -> impl Iterator<Item = u64> {
        let files = match self {
            Edit::Create { inode, .. } | Edit::Remove { inode, .. } => [Some(*inode), None],
            Edit::MakeDir { .. } => [None, None],
            Edit::Rename {
                inode, replaced, ..
            } => [Some(*inode), *replaced],
        };
        files.into_iter().flatten()
    }

    fn apply(&self, names: &mut BTreeMap<String, Node>) {
        match self {
            Edit::Create { path, inode } => {
                names.insert(path.clone(), Node::File(*inode));
            }
            Edit::MakeDir { path } => {
                names.insert(path.clone(), Node::Dir);
            }
            Edit::Rename {
                from, to, inode, ..
            } => {
                if names.get(from) == Some(&Node::File(*inode)) {
                    names.remove(from);
                }
                names.insert(to.clone(), Node::File(*inode));
            }
            Edit::Remove { path, inode } => {
                if names.get(path) == Some(&Node::File(*inode)) {
                    names.remove(path);
                }
            }
        }
    }

    fn label(&self) -> String {
        match self {
            Edit::Create { path, .. } => format!("create {path}"),
            Edit::MakeDir { path } => format!("mkdir {path}"),
            Edit::Rename { from, to, .. } => format!("rename {from}>{to}"),
            Edit::Remove { path, .. } => format!("remove {path}"),
        }
    }
}

/// The folder part of a name, empty for the data folder.
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The data folder shows as `.` in the trace.
fn shown(path: &str) -> &str {
    if path.is_empty() { "." } else { path }
}

fn io(op: &'static str, path: &str, kind: ErrorKind) -> Error {
    Error::Io {
        op,
        path: path.to_owned(),
        kind,
    }
}

/// The ranges of a write's data that fall into one sector each.
fn sectors(offset: usize, len: usize) -> impl Iterator<Item = Range<usize>> {
    let mut start = 0;
    std::iter::from_fn(move || {
        if start == len {
            return None;
        }
        let to_boundary = SECTOR as usize - (offset + start) % SECTOR as usize;
        let piece = start..len.min(start + to_boundary);
        start = piece.end;
        Some(piece)
    })
}

fn write_into(bytes: &mut Vec<u8>, offset: usize, data: &[u8]) {
    let end = offset + data.len();
    if bytes.len() < end {
        bytes.resize(end, 0);
    }
    bytes[offset..end].copy_from_slice(data);
}

impl Change {
    fn apply(&self, bytes: &mut Vec<u8>) {
        match self {
            Change::Write { offset, data } => write_into(bytes, *offset, data),
            Change::Truncate { len } => bytes.resize(*len, 0),
        }
    }
}

impl Inode {
    fn change(&mut self, change: Change) {
        change.apply(&mut self.current);
        self.unsynced.push(change);
    }

    fn sync(&mut self) {
        for change in self.unsynced.drain(..) {
            change.apply(&mut self.durable);
        }
    }

    /// The bytes a crash leaves: the durable ones with a part of the unsynced changes.
    fn after_crash(
        &self,
        faults: &Faults,
        rng: &mut ChaCha8Rng,
        path: &str,
        losses: &mut Vec<Event>,
    ) -> Vec<u8> {
        if !(faults.torn_writes || faults.drop_unsynced || faults.reorder_unsynced) {
            return self.current.clone();
        }
        let count = self.unsynced.len();
        let survives: Vec<bool> = if faults.reorder_unsynced {
            // The odds differ from file to file, so that crashes which keep all of many writes,
            // and ones which keep none, both happen.
            let odds = below(rng, 9);
            (0..count).map(|_| below(rng, 8) < odds).collect()
        } else if faults.drop_unsynced {
            let kept = below(rng, count as u64 + 1);
            (0..count).map(|i| (i as u64) < kept).collect()
        } else {
            vec![true; count]
        };
        let last = survives.iter().rposition(|survives| *survives);

        let mut bytes = self.durable.clone();
        for (i, (change, survives)) in self.unsynced.iter().zip(survives).enumerate() {
            match change {
                Change::Truncate { len } => {
                    if survives {
                        change.apply(&mut bytes);
                    } else {
                        let mut loss = Event::new("crash-truncate", path).result("lost");
                        loss.len = Some(*len as u64);
                        losses.push(loss);
                    }
                }
                Change::Write { offset, data } => {
                    // Without reordering, only the last write to reach the disk can be torn.
                    let may_tear = faults.torn_writes
                        && (faults.reorder_unsynced || Some(i) == last)
                        && sectors(*offset, data.len()).nth(1).is_some();
                    let mut arrived = 0;
                    if survives && may_tear && coin(rng) {
                        for piece in sectors(*offset, data.len()) {
                            if coin(rng) {
                                arrived += piece.len();
                                write_into(&mut bytes, offset + piece.start, &data[piece]);
                            }
                        }
                    } else if survives {
                        change.apply(&mut bytes);
                        arrived = data.len();
                    }
                    if arrived < data.len() {
                        let fate = if arrived == 0 { "lost" } else { "torn" };
                        let loss = Event::new("crash-write", path).at(*offset as u64, data.len());
                        losses.push(loss.result(fate));
                        // The new length can reach the disk without the data.
                        let end = offset + data.len();
                        if bytes.len() < end && coin(rng) {
                            bytes.resize(end, 0);
                        }
                    }
                }
            }
        }
        bytes
    }
}

impl DiskState {
    /// The disk after a crash: durable names and bytes, and a random part of the rest.
    pub(super) fn crash_image(
        &self,
        faults: &Faults,
        rng: &mut ChaCha8Rng,
        losses: &mut Vec<Event>,
    ) -> DiskState {
        let volatile = self.changes.iter().filter(|change| !change.durable).count() as u64;
        let mut kept = if faults.lost_renames {
            below(rng, volatile + 1)
        } else {
            volatile
        };
        let mut names = self.durable_names.clone();
        for change in &self.changes {
            if change.durable {
                change.edit.apply(&mut names);
            } else if kept > 0 {
                kept -= 1;
                change.edit.apply(&mut names);
            } else {
                losses.push(Event::new("crash-name", &change.edit.label()).result("lost"));
            }
        }

        let mut image = DiskState {
            last_inode: self.last_inode,
            ..DiskState::default()
        };
        // A folder sorts before what it holds, so what a lost folder holds is lost with it.
        for (path, node) in names {
            let dir = parent(&path);
            if !dir.is_empty() && image.names.get(dir) != Some(&Node::Dir) {
                losses.push(Event::new("crash-name", &path).result("lost with its folder"));
                continue;
            }
            if let Node::File(number) = node
                && let Some(inode) = self.inodes.get(&number)
            {
                let bytes = inode.after_crash(faults, rng, &path, losses);
                let survivor = Inode {
                    durable: bytes.clone(),
                    current: bytes,
                    linked: true,
                    ..Inode::default()
                };
                image.inodes.insert(number, survivor);
            }
            image.names.insert(path, node);
        }
        image.durable_names = image.names.clone();
        image
    }

    /// Whether `dir` and every folder above it is there.
    fn folder(&self, dir: &str) -> std::result::Result<(), ErrorKind> {
        if dir.is_empty() {
            return Ok(());
        }
        let ends = dir.match_indices('/').map(|(at, _)| at);
        for end in ends.chain([dir.len()]) {
            match self.names.get(&dir[..end]) {
                Some(Node::Dir) => {}
                Some(Node::File(_)) => return Err(ErrorKind::NotADirectory),
                None => return Err(ErrorKind::NotFound),
            }
        }
        Ok(())
    }

    /// The node of a file or folder. The folders above it must be there.
    fn find(&self, op: &'static str, path: &str) -> Result<Option<Node>> {
        if path.is_empty() {
            return Ok(Some(Node::Dir));
        }
        self.folder(parent(path))
            .map_err(|kind| io(op, path, kind))?;
        Ok(self.names.get(path).copied())
    }

    fn change_name(&mut self, edit: Edit) {
        edit.apply(&mut self.names);
        self.changes.push(NameChange {
            edit,
            durable: false,
        });
    }

    /// Finds a file, or makes it when `create` says so.
    fn open_file(
        &mut self,
        op: &'static str,
        path: &str,
        create: bool,
        event: &mut Event,
    ) -> Result<u64> {
        match self.find(op, path)? {
            Some(Node::File(number)) => Ok(number),
            Some(Node::Dir) => Err(io(op, path, ErrorKind::IsADirectory)),
            None if !create => Err(io(op, path, ErrorKind::NotFound)),
            None => {
                self.last_inode += 1;
                let number = self.last_inode;
                let inode = Inode {
                    linked: true,
                    ..Inode::default()
                };
                self.inodes.insert(number, inode);
                self.change_name(Edit::Create {
                    path: path.to_owned(),
                    inode: number,
                });
                event.op = "create";
                event.changes = true;
                Ok(number)
            }
        }
    }

    fn unlink(&mut self, number: u64) {
        if let Some(inode) = self.inodes.get_mut(&number) {
            inode.linked = false;
        }
    }

    fn inode(&mut self, number: u64) -> Result<&mut Inode> {
        // A file that is open or named is never dropped, so this finds it.
        self.inodes
            .get_mut(&number)
            .ok_or(Error::NotFound { what: "file" })
    }

    /// Makes durable every change that touches `dir`, and the earlier changes to the names of the
    /// same files.
    fn sync_names(&mut self, dir: &str) {
        let mut files = BTreeSet::new();
        for change in self.changes.iter_mut().rev() {
            if change.edit.touches(dir) || change.edit.files().any(|file| files.contains(&file)) {
                change.durable = true;
                files.extend(change.edit.files());
            }
        }
        let settled = self.changes.iter().take_while(|change| change.durable);
        let settled = settled.count();
        for change in self.changes.drain(..settled) {
            change.edit.apply(&mut self.durable_names);
        }
    }

    /// The bytes of every file that has a name or an open handle.
    fn used(&self) -> u64 {
        let held = self.inodes.values().filter(|i| i.linked || i.handles > 0);
        held.map(|inode| inode.current.len() as u64).sum()
    }
}

/// Records a fault beside the call it struck.
fn fault(state: &mut State, what: &'static str, path: &str) {
    state.record(Event::new("fault", path).result(what));
}

/// One disk call: refused without power, and traced with its result.
fn call<T>(
    world: &World,
    mut event: Event,
    body: impl FnOnce(&mut State, &mut Event) -> Result<T>,
) -> Result<T> {
    let mut state = world.lock();
    let result = state
        .check_power()
        .and_then(|()| body(&mut state, &mut event));
    if let Err(error) = &result {
        event.result = error.to_string().into();
    }
    state.record(event);
    result
}

pub(super) struct SimDisk(pub(super) Arc<World>);

impl Disk for SimDisk {
    fn open(&self, path: &DbPath, opts: OpenOpts) -> Result<Arc<dyn DiskFile>> {
        let name = path.as_str();
        let inode = call(&self.0, Event::new("open", shown(name)), |state, event| {
            let number = state.disk.open_file("open", name, opts.create, event)?;
            state.disk.inode(number)?.handles += 1;
            Ok(number)
        })?;
        Ok(Arc::new(SimFile(Arc::new(Handle {
            world: self.0.clone(),
            inode,
            path: name.to_owned(),
            write: opts.write,
            direct: opts.direct,
        }))))
    }

    fn list(&self, dir: &DbPath) -> Result<Vec<DirEntry>> {
        let dir = dir.as_str();
        call(&self.0, Event::new("list", shown(dir)), |state, _| {
            state
                .disk
                .folder(dir)
                .map_err(|kind| io("list", dir, kind))?;
            let prefix = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/")
            };
            let mut entries = Vec::new();
            let below = state.disk.names.range(prefix.clone()..);
            for (path, node) in below.take_while(|(path, _)| path.starts_with(&prefix)) {
                let name = &path[prefix.len()..];
                if let Node::File(number) = node
                    && !name.contains('/')
                    && let Some(inode) = state.disk.inodes.get(number)
                {
                    entries.push(DirEntry {
                        name: name.to_owned(),
                        len: inode.current.len() as u64,
                    });
                }
            }
            Ok(entries)
        })
    }

    fn rename(&self, from: &DbPath, to: &DbPath) -> Result<()> {
        let (from, to) = (from.as_str(), to.as_str());
        let event = Event::new("rename", &format!("{}>{}", shown(from), shown(to)));
        call(&self.0, event, |state, event| {
            let inode = match state.disk.find("rename", from)? {
                Some(Node::File(number)) => number,
                Some(Node::Dir) => {
                    return Err(Error::InvalidArgument("only a file can be renamed".into()));
                }
                None => return Err(io("rename", from, ErrorKind::NotFound)),
            };
            let replaced = match state.disk.find("rename", to)? {
                Some(Node::Dir) => return Err(io("rename", to, ErrorKind::IsADirectory)),
                Some(Node::File(number)) => Some(number),
                None => None,
            };
            event.changes = true;
            if from != to {
                if let Some(number) = replaced {
                    state.disk.unlink(number);
                }
                state.disk.change_name(Edit::Rename {
                    from: from.to_owned(),
                    to: to.to_owned(),
                    inode,
                    replaced,
                });
            }
            Ok(())
        })
    }

    fn remove(&self, path: &DbPath) -> Result<()> {
        let path = path.as_str();
        call(
            &self.0,
            Event::new("remove", shown(path)),
            |state, event| {
                let inode = match state.disk.find("remove", path)? {
                    Some(Node::File(number)) => number,
                    Some(Node::Dir) => return Err(io("remove", path, ErrorKind::IsADirectory)),
                    None => return Err(io("remove", path, ErrorKind::NotFound)),
                };
                event.changes = true;
                state.disk.unlink(inode);
                state.disk.change_name(Edit::Remove {
                    path: path.to_owned(),
                    inode,
                });
                Ok(())
            },
        )
    }

    fn create_dir(&self, path: &DbPath) -> Result<()> {
        let path = path.as_str();
        call(
            &self.0,
            Event::new("mkdir", shown(path)),
            |state, event| match state.disk.find("create_dir", path)? {
                Some(Node::Dir) => Ok(()),
                Some(Node::File(_)) => Err(io("create_dir", path, ErrorKind::AlreadyExists)),
                None => {
                    event.changes = true;
                    state.disk.change_name(Edit::MakeDir {
                        path: path.to_owned(),
                    });
                    Ok(())
                }
            },
        )
    }

    fn sync_dir(&self, dir: &DbPath) -> Result<()> {
        let dir = dir.as_str();
        call(
            &self.0,
            Event::new("sync_dir", shown(dir)),
            |state, event| {
                state
                    .disk
                    .folder(dir)
                    .map_err(|kind| io("sync_dir", dir, kind))?;
                event.changes = true;
                let failed = || Error::SyncFailed {
                    path: dir.to_owned(),
                };
                if state.disk.failed_dirs.contains(dir) {
                    return Err(failed());
                }
                if chance(&mut state.random.faults, state.faults.sync_error_rate) {
                    state.disk.failed_dirs.insert(dir.to_owned());
                    fault(state, "sync-error", shown(dir));
                    return Err(failed());
                }
                state.disk.sync_names(dir);
                Ok(())
            },
        )
    }

    fn free_bytes(&self) -> Result<u64> {
        call(&self.0, Event::new("free_bytes", ""), |state, event| {
            let limit = state.faults.disk_full_at.unwrap_or(UNLIMITED_BYTES);
            let free = limit.saturating_sub(state.disk.used());
            event.len = Some(free);
            Ok(free)
        })
    }

    fn lock(&self, path: &DbPath) -> Result<Box<dyn Send + Sync>> {
        let path = path.as_str();
        let inode = call(&self.0, Event::new("lock", shown(path)), |state, event| {
            let number = state.disk.open_file("lock", path, true, event)?;
            let inode = state.disk.inode(number)?;
            if inode.locked {
                return Err(Error::AlreadyExists { what: "lock" });
            }
            inode.locked = true;
            inode.handles += 1;
            Ok(number)
        })?;
        Ok(Box::new(Lock {
            world: self.0.clone(),
            inode,
            path: path.to_owned(),
        }))
    }
}

struct Lock {
    world: Arc<World>,
    inode: u64,
    path: String,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let mut state = self.world.lock();
        if let Ok(inode) = state.disk.inode(self.inode) {
            inode.locked = false;
            inode.handles -= 1;
        }
        state.record(Event::new("unlock", &self.path));
    }
}

/// An open file. It follows the file through a rename and a removal.
struct Handle {
    world: Arc<World>,
    inode: u64,
    /// The path it was opened with, for errors and the trace.
    path: String,
    write: bool,
    direct: bool,
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Ok(inode) = self.world.lock().disk.inode(self.inode) {
            inode.handles -= 1;
        }
    }
}

impl Handle {
    fn check_direct(&self, offset: u64, buf: &[u8]) -> Result<()> {
        // The address decides too, as on the real disk. An `AlignedBuf` always passes.
        let numbers = [offset, buf.len() as u64, buf.as_ptr() as u64];
        if self.direct && !numbers.iter().all(|n| n.is_multiple_of(DIRECT_ALIGN)) {
            return Err(Error::InvalidArgument(
                "direct I/O needs an offset, length and address in multiples of 4096".into(),
            ));
        }
        Ok(())
    }

    fn check_write(&self) -> Result<()> {
        if self.write {
            Ok(())
        } else {
            Err(Error::InvalidArgument(
                "the file is not open for writing".into(),
            ))
        }
    }

    fn check_len(&self, op: &'static str, len: Option<u64>) -> Result<usize> {
        match len {
            // At most `MAX_FILE_BYTES`, which fits a `usize`.
            Some(len) if len <= MAX_FILE_BYTES => Ok(len as usize),
            _ => Err(io(op, &self.path, ErrorKind::FileTooLarge)),
        }
    }

    fn write(&self, state: &mut State, event: &mut Event, offset: u64, data: &[u8]) -> Result<()> {
        self.check_write()?;
        self.check_direct(offset, data)?;
        let end = self.check_len("write", offset.checked_add(data.len() as u64))?;
        event.changes = true;
        if data.is_empty() {
            return Ok(());
        }
        // Not past `end`, so it fits.
        let offset = offset as usize;
        if let Some(limit) = state.faults.disk_full_at {
            let used = state.disk.used();
            let len = state.disk.inode(self.inode)?.current.len();
            let growth = end.saturating_sub(len) as u64;
            if growth > 0 && used.saturating_add(growth) > limit {
                // A full disk may have taken whole sectors of the write before it refused.
                let room = len as u64 + limit.saturating_sub(used);
                let fit: Vec<usize> = sectors(offset, data.len())
                    .map(|piece| piece.end)
                    .take_while(|end| (offset + end) as u64 <= room)
                    .collect();
                let taken = below(&mut state.random.faults, fit.len() as u64 + 1) as usize;
                if let Some(&bytes) = taken.checked_sub(1).and_then(|last| fit.get(last)) {
                    state.disk.inode(self.inode)?.change(Change::Write {
                        offset,
                        data: data[..bytes].to_vec(),
                    });
                }
                fault(state, "disk-full", &self.path);
                return Err(Error::DiskFull);
            }
        }
        state.disk.inode(self.inode)?.change(Change::Write {
            offset,
            data: data.to_vec(),
        });
        Ok(())
    }

    fn sync(&self, state: &mut State, event: &mut Event) -> Result<()> {
        event.changes = true;
        let failed = || Error::SyncFailed {
            path: self.path.clone(),
        };
        // Final for the path, as `DiskFile::sync_data` says, and for the file under any name.
        if state.disk.failed_files.contains(&self.path) || state.disk.inode(self.inode)?.sync_failed
        {
            return Err(failed());
        }
        if chance(&mut state.random.faults, state.faults.sync_error_rate) {
            state.disk.inode(self.inode)?.sync_failed = true;
            state.disk.failed_files.insert(self.path.clone());
            fault(state, "sync-error", &self.path);
            return Err(failed());
        }
        state.disk.inode(self.inode)?.sync();
        Ok(())
    }

    fn truncate(&self, state: &mut State, event: &mut Event, len: u64) -> Result<()> {
        self.check_write()?;
        let len = self.check_len("truncate", Some(len))?;
        event.changes = true;
        let old = state.disk.inode(self.inode)?.current.len();
        let growth = len.saturating_sub(old) as u64;
        if let Some(limit) = state.faults.disk_full_at
            && growth > 0
            && state.disk.used().saturating_add(growth) > limit
        {
            fault(state, "disk-full", &self.path);
            return Err(Error::DiskFull);
        }
        if len != old {
            state
                .disk
                .inode(self.inode)?
                .change(Change::Truncate { len });
        }
        Ok(())
    }

    fn read(&self, state: &mut State, read: &mut ReadReq) -> Result<()> {
        let faults = state.faults;
        if chance(&mut state.random.faults, faults.read_error_rate) {
            fault(state, "read-error", &self.path);
            return Err(io("read", &self.path, ErrorKind::Other));
        }
        let len = read.buf.len();
        if len == 0 {
            return Ok(());
        }
        let bytes = &state
            .disk
            .inodes
            .get(&self.inode)
            .ok_or(Error::NotFound { what: "file" })?
            .current;
        let start = usize::try_from(read.offset).map_or(bytes.len(), |at| at.min(bytes.len()));
        let found = len.min(bytes.len() - start);
        let short = faults.short_reads && below(&mut state.random.faults, SHORT_READ_ONE_IN) == 0;
        let filled = if short {
            below(&mut state.random.faults, len as u64).min(found as u64) as usize
        } else {
            found
        };
        read.buf[..filled].copy_from_slice(&bytes[start..start + filled]);
        if short {
            fault(state, "short-read", &self.path);
        }
        if filled < len {
            return Err(io("read", &self.path, ErrorKind::UnexpectedEof));
        }
        if chance(&mut state.random.faults, faults.bit_flip_rate) {
            let bit = below(&mut state.random.faults, len as u64 * 8) as usize;
            read.buf[bit / 8] ^= 1 << (bit % 8);
            fault(state, "bit-flip", &self.path);
        }
        Ok(())
    }
}

struct SimFile(Arc<Handle>);

/// Reads in flight. They happen when they are waited for.
struct Ticket {
    file: Arc<Handle>,
    reads: Vec<ReadReq>,
}

impl DiskFile for SimFile {
    fn len(&self) -> Result<u64> {
        let file = &self.0;
        call(
            &file.world,
            Event::new("len", &file.path),
            |state, event| {
                let len = state.disk.inode(file.inode)?.current.len() as u64;
                event.len = Some(len);
                Ok(len)
            },
        )
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        let file = &self.0;
        let mut event = Event::new("write", &file.path);
        event.offset = Some(offset);
        event.data(data);
        call(&file.world, event, |state, event| {
            file.write(state, event, offset, data)
        })
    }

    fn submit_reads(&self, reads: Vec<ReadReq>) -> Result<ReadTicket> {
        let file = &self.0;
        let mut state = file.world.lock();
        let checked = state.check_power().and_then(|()| {
            reads
                .iter()
                .try_for_each(|read| file.check_direct(read.offset, &read.buf))
        });
        if let Err(error) = checked {
            state.record(Event::new("submit", &file.path).result(error.to_string()));
            return Err(error);
        }
        for read in &reads {
            state.record(Event::new("submit", &file.path).at(read.offset, read.buf.len()));
        }
        drop(state);
        let file = file.clone();
        Ok(ReadTicket::new(Box::new(Ticket { file, reads })))
    }

    fn wait(&self, ticket: ReadTicket) -> Result<Vec<ReadReq>> {
        // `file` is declared first, so it is dropped after the lock is free.
        let Ticket { file, mut reads } = *ticket.downcast::<Ticket>()?;
        let mut state = file.world.lock();
        // A ticket without reads is a call on the disk too.
        let mut failed = state.check_power().err();
        for read in &mut reads {
            let mut event = Event::new("read", &file.path).at(read.offset, read.buf.len());
            let result = state
                .check_power()
                .and_then(|()| file.read(&mut state, read));
            match result {
                Ok(()) => event.data(&read.buf),
                Err(error) => {
                    event.result = error.to_string().into();
                    failed.get_or_insert(error);
                }
            }
            state.record(event);
        }
        drop(state);
        match failed {
            Some(error) => Err(error),
            None => Ok(reads),
        }
    }

    fn sync_data(&self) -> Result<()> {
        let file = &self.0;
        call(
            &file.world,
            Event::new("sync", &file.path),
            |state, event| file.sync(state, event),
        )
    }

    fn truncate(&self, len: u64) -> Result<()> {
        let file = &self.0;
        let mut event = Event::new("truncate", &file.path);
        event.len = Some(len);
        call(&file.world, event, |state, event| {
            file.truncate(state, event, len)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Sim;
    use crate::{AlignedBuf, Env};

    fn path(name: &str) -> DbPath {
        DbPath::new(name).unwrap()
    }

    fn create(env: &Env, name: &str) -> Arc<dyn DiskFile> {
        let opts = OpenOpts {
            create: true,
            write: true,
            direct: false,
        };
        env.disk.open(&path(name), opts).unwrap()
    }

    fn read(file: &Arc<dyn DiskFile>, offset: u64, len: usize) -> Result<Vec<u8>> {
        let buf = AlignedBuf::zeroed(len)?;
        let mut done = file.read_many(vec![ReadReq { offset, buf }])?;
        Ok(done.remove(0).buf.to_vec())
    }

    /// The whole file at `name`, or `None` when there is none.
    fn contents(env: &Env, name: &str) -> Option<Vec<u8>> {
        let file = match env.disk.open(&path(name), OpenOpts::default()) {
            Ok(file) => file,
            Err(error) => {
                let missing = io_kind::<()>(Err(error.clone())) == Some(ErrorKind::NotFound);
                assert!(missing, "{name}: {error}");
                return None;
            }
        };
        let len = file.len().unwrap() as usize;
        Some(read(&file, 0, len).unwrap())
    }

    fn io_kind<T>(result: Result<T>) -> Option<ErrorKind> {
        match result {
            Err(Error::Io { kind, .. }) => Some(kind),
            _ => None,
        }
    }

    fn quiet() -> (Sim, Env) {
        let sim = Sim::new(1, Faults::none());
        let env = sim.env();
        (sim, env)
    }

    fn with(faults: Faults) -> (Sim, Env) {
        let sim = Sim::new(1, faults);
        let env = sim.env();
        (sim, env)
    }

    #[test]
    fn missing_and_misplaced_names_are_refused() {
        let (_sim, env) = quiet();
        let disk = &env.disk;
        let read_only = OpenOpts::default();
        let making = OpenOpts {
            create: true,
            ..read_only
        };
        create(&env, "file");
        disk.create_dir(&path("dir")).unwrap();

        use ErrorKind::{AlreadyExists, IsADirectory, NotADirectory, NotFound};
        let open = |name: &str, opts| io_kind(disk.open(&path(name), opts));
        assert_eq!(open("none", read_only), Some(NotFound));
        assert_eq!(open("none/file", making), Some(NotFound));
        assert_eq!(open("file/below", making), Some(NotADirectory));
        assert_eq!(open("dir", read_only), Some(IsADirectory));
        assert_eq!(
            io_kind(disk.open(&DbPath::root(), making)),
            Some(IsADirectory)
        );
        assert_eq!(io_kind(disk.list(&path("none"))), Some(NotFound));
        assert_eq!(io_kind(disk.list(&path("file"))), Some(NotADirectory));
        assert_eq!(io_kind(disk.sync_dir(&path("none"))), Some(NotFound));
        assert_eq!(io_kind(disk.create_dir(&path("none/dir"))), Some(NotFound));
        assert_eq!(io_kind(disk.create_dir(&path("file"))), Some(AlreadyExists));
        assert_eq!(disk.create_dir(&path("dir")), Ok(()));
        assert_eq!(disk.create_dir(&DbPath::root()), Ok(()));
        let rename = |from: &str, to: &str| disk.rename(&path(from), &path(to));
        assert_eq!(io_kind(rename("none", "other")), Some(NotFound));
        assert_eq!(io_kind(rename("file", "none/other")), Some(NotFound));
        assert_eq!(io_kind(rename("file", "dir")), Some(IsADirectory));
        assert!(matches!(
            rename("dir", "other"),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(io_kind(disk.remove(&path("none"))), Some(NotFound));
        assert_eq!(io_kind(disk.remove(&path("dir"))), Some(IsADirectory));
    }

    #[test]
    fn a_list_holds_the_files_of_one_folder_in_order() {
        let (_sim, env) = quiet();
        env.disk.create_dir(&path("d")).unwrap();
        env.disk.create_dir(&path("d/sub")).unwrap();
        for name in ["d/b", "d/a.x", "d/A", "d/sub/c", "dd", "d.x"] {
            create(&env, name);
        }
        create(&env, "d/b").write_at(0, b"123").unwrap();
        let entry = |name: &str, len| DirEntry {
            name: name.into(),
            len,
        };
        let listed = env.disk.list(&path("d")).unwrap();
        assert_eq!(listed, [entry("A", 0), entry("a.x", 0), entry("b", 3)]);
        let root = env.disk.list(&DbPath::root()).unwrap();
        assert_eq!(root, [entry("d.x", 0), entry("dd", 0)]);
    }

    #[test]
    fn a_handle_follows_its_file_through_rename_and_removal() {
        let (_sim, env) = quiet();
        let old = create(&env, "old");
        let replaced = create(&env, "new");
        old.write_at(0, b"old").unwrap();
        replaced.write_at(0, b"replaced").unwrap();
        env.disk.rename(&path("old"), &path("new")).unwrap();
        env.disk.rename(&path("new"), &path("new")).unwrap();
        assert_eq!(contents(&env, "old"), None);
        assert_eq!(contents(&env, "new").unwrap(), b"old");
        old.write_at(3, b"er").unwrap();
        assert_eq!(contents(&env, "new").unwrap(), b"older");
        assert_eq!(read(&replaced, 0, 8).unwrap(), b"replaced");
        env.disk.remove(&path("new")).unwrap();
        assert_eq!(contents(&env, "new"), None);
        old.write_at(0, b"O").unwrap();
        assert_eq!(read(&old, 0, 5).unwrap(), b"Older");
    }

    #[test]
    fn reads_are_whole_and_writes_past_the_end_leave_zeros() {
        let (_sim, env) = quiet();
        let file = create(&env, "f");
        assert_eq!(file.len(), Ok(0));
        file.write_at(5, b"ab").unwrap();
        assert_eq!(env.disk.free_bytes(), Ok(UNLIMITED_BYTES - 7));
        assert_eq!(read(&file, 0, 7).unwrap(), b"\0\0\0\0\0ab");
        // Nothing written makes nothing longer.
        file.write_at(100, b"").unwrap();
        assert_eq!(file.len(), Ok(7));
        use ErrorKind::{FileTooLarge, UnexpectedEof};
        assert_eq!(io_kind(read(&file, 6, 2)), Some(UnexpectedEof));
        assert_eq!(io_kind(read(&file, u64::MAX, 1)), Some(UnexpectedEof));
        assert_eq!(read(&file, 100, 0).unwrap(), b"");
        file.truncate(3).unwrap();
        file.truncate(4).unwrap();
        assert_eq!(read(&file, 0, 4).unwrap(), [0; 4]);
        for offset in [MAX_FILE_BYTES, u64::MAX] {
            assert_eq!(io_kind(file.write_at(offset, b"x")), Some(FileTooLarge));
        }
        assert_eq!(io_kind(file.truncate(u64::MAX)), Some(FileTooLarge));
        let not_open_for_it = env.disk.open(&path("f"), OpenOpts::default()).unwrap();
        for refused in [
            not_open_for_it.write_at(0, b"x"),
            not_open_for_it.truncate(0),
        ] {
            assert!(matches!(refused, Err(Error::InvalidArgument(_))));
        }
        assert_eq!(not_open_for_it.sync_data(), Ok(()));
    }

    #[test]
    fn a_ticket_of_another_kind_of_file_is_refused() {
        let (_sim, env) = quiet();
        let file = create(&env, "f");
        let waited = file.wait(ReadTicket::new(Box::new(1u8)));
        assert!(matches!(waited, Err(Error::InvalidArgument(_))));
        // Dropping a ticket is safe.
        drop(file.submit_reads(vec![]).unwrap());
    }

    #[test]
    fn a_direct_file_takes_only_whole_aligned_pages() {
        let (_sim, env) = quiet();
        let opts = OpenOpts {
            create: true,
            write: true,
            direct: true,
        };
        let file = env.disk.open(&path("f"), opts).unwrap();
        let mut buf = AlignedBuf::zeroed(8192).unwrap();
        buf.fill(7);
        file.write_at(4096, &buf[..4096]).unwrap();
        assert_eq!(read(&file, 4096, 4096).unwrap(), [7; 4096]);
        let refused = |result| matches!(result, Err(Error::InvalidArgument(_)));
        assert!(refused(file.write_at(1, &buf[..4096])), "offset");
        assert!(refused(file.write_at(0, &buf[..100])), "length");
        assert!(refused(file.write_at(0, &buf[1..4097])), "address");
        assert!(refused(read(&file, 1, 4096).map(drop)), "offset");
        assert!(refused(read(&file, 0, 100).map(drop)), "length");
    }

    #[test]
    fn a_lock_is_held_until_it_is_dropped() {
        let (sim, env) = quiet();
        let held = env.disk.lock(&path("LOCK")).unwrap();
        assert_eq!(contents(&env, "LOCK"), Some(Vec::new()));
        let taken = || env.disk.lock(&path("LOCK")).map(drop);
        assert_eq!(taken(), Err(Error::AlreadyExists { what: "lock" }));
        // The lock is on the file, so another file under the name is free.
        env.disk.remove(&path("LOCK")).unwrap();
        assert_eq!(taken(), Ok(()));
        env.disk.sync_dir(&DbPath::root()).unwrap();
        let _again = env.disk.lock(&path("LOCK")).unwrap();
        drop(held);
        let after = sim.crash();
        assert!(after.env().disk.lock(&path("LOCK")).is_ok());
    }

    #[test]
    fn a_failed_sync_is_final_for_the_path_and_the_file() {
        let faults = Faults {
            sync_error_rate: 1.0,
            ..Faults::crashes()
        };
        let (sim, env) = with(faults);
        let file = create(&env, "f");
        file.write_at(0, b"never durable").unwrap();
        let failed = |path: &str| Err(Error::SyncFailed { path: path.into() });
        assert_eq!(file.sync_data(), failed("f"));
        sim.world().lock().faults.sync_error_rate = 0.0;
        assert_eq!(file.sync_data(), failed("f"));
        assert_eq!(create(&env, "f").sync_data(), failed("f"));
        // The same file under a new name, and a new file under the old one.
        env.disk.rename(&path("f"), &path("g")).unwrap();
        assert_eq!(create(&env, "g").sync_data(), failed("g"));
        assert_eq!(create(&env, "f").sync_data(), failed("f"));
        assert_eq!(create(&env, "other").sync_data(), Ok(()));
        // What was written before the failure can still be lost, however often it was "synced".
        env.disk.sync_dir(&DbPath::root()).unwrap();
        let lost =
            (0..50).any(|_| contents(&sim.crash().env(), "g") != Some(b"never durable".to_vec()));
        assert!(lost);
    }

    #[test]
    fn a_failed_folder_sync_is_final() {
        let faults = Faults {
            sync_error_rate: 1.0,
            ..Faults::crashes()
        };
        let (sim, env) = with(faults);
        env.disk.create_dir(&path("d")).unwrap();
        let failed = Err(Error::SyncFailed { path: "d".into() });
        assert_eq!(env.disk.sync_dir(&path("d")), failed);
        sim.world().lock().faults.sync_error_rate = 0.0;
        assert_eq!(env.disk.sync_dir(&path("d")), failed);
        assert_eq!(env.disk.sync_dir(&DbPath::root()), Ok(()));
    }

    #[test]
    fn a_read_error_is_an_io_error() {
        let faults = Faults {
            read_error_rate: 1.0,
            ..Faults::none()
        };
        let (_sim, env) = with(faults);
        let file = create(&env, "f");
        file.write_at(0, b"x").unwrap();
        assert_eq!(io_kind(read(&file, 0, 1)), Some(ErrorKind::Other));
    }

    #[test]
    fn a_bit_flip_changes_one_bit_of_the_answer_and_none_of_the_disk() {
        let faults = Faults {
            bit_flip_rate: 1.0,
            ..Faults::none()
        };
        let (sim, env) = with(faults);
        let file = create(&env, "f");
        file.write_at(0, &[0; 100]).unwrap();
        for _ in 0..20 {
            let bytes = read(&file, 0, 100).unwrap();
            assert_eq!(bytes.iter().map(|b| b.count_ones()).sum::<u32>(), 1);
        }
        sim.world().lock().faults.bit_flip_rate = 0.0;
        assert_eq!(read(&file, 0, 100).unwrap(), [0; 100]);
    }

    #[test]
    fn one_read_in_64_is_short() {
        let faults = Faults {
            short_reads: true,
            ..Faults::none()
        };
        let (_sim, env) = with(faults);
        let file = create(&env, "f");
        file.write_at(0, &[1; 16]).unwrap();
        let short = (0..6_400)
            .filter(|_| match read(&file, 0, 16) {
                Ok(bytes) => {
                    assert_eq!(bytes, [1; 16]);
                    false
                }
                error => {
                    assert_eq!(io_kind(error), Some(ErrorKind::UnexpectedEof));
                    true
                }
            })
            .count();
        assert!((60..140).contains(&short), "{short} of 6400 with seed 1");
    }

    #[test]
    fn a_full_disk_keeps_whole_sectors_and_says_what_is_free() {
        let faults = Faults {
            disk_full_at: Some(4_000),
            ..Faults::none()
        };
        // Over the seeds the failed write leaves nothing, a part, and all that fits.
        let mut left = BTreeSet::new();
        for seed in 0..100 {
            let sim = Sim::new(seed, faults);
            let env = sim.env();
            let file = create(&env, "f");
            file.write_at(0, &[1; 1_000]).unwrap();
            assert_eq!(env.disk.free_bytes(), Ok(3_000));
            let refused = file.write_at(1_000, &[2; 8_000]);
            assert_eq!(refused, Err(Error::DiskFull), "seed {seed}");
            let len = file.len().unwrap();
            assert!(
                len == 1_000 || (len <= 4_000 && len.is_multiple_of(SECTOR)),
                "seed {seed}: {len}"
            );
            assert_eq!(env.disk.free_bytes(), Ok(4_000 - len), "seed {seed}");
            left.insert(len);
            // Inside the file there is still room to write, and a cut makes room.
            file.write_at(0, &[3; 1_000]).unwrap();
            assert_eq!(file.truncate(4_001), Err(Error::DiskFull));
            file.truncate(4_000).unwrap();
            assert_eq!(env.disk.free_bytes(), Ok(0));
            assert_eq!(file.write_at(4_000, b"x"), Err(Error::DiskFull));
            env.disk.remove(&path("f")).unwrap();
            // The handle still holds the bytes.
            assert_eq!(env.disk.free_bytes(), Ok(0));
            drop(file);
            assert_eq!(env.disk.free_bytes(), Ok(4_000));
        }
        assert_eq!(left.first(), Some(&1_000));
        assert_eq!(left.last(), Some(&3_584));
    }

    #[test]
    fn a_power_cut_counts_only_the_calls_that_change_the_disk() {
        let (sim, env) = quiet();
        let disk = &env.disk;
        sim.cut_power_after(8);
        // The eight: two creations, a write, a truncate, both syncs, a rename and a removal.
        let file = create(&env, "f");
        disk.create_dir(&path("d")).unwrap();
        file.write_at(0, b"abc").unwrap();
        // None of these counts.
        disk.create_dir(&path("d")).unwrap();
        create(&env, "f").len().unwrap();
        disk.list(&DbPath::root()).unwrap();
        disk.free_bytes().unwrap();
        read(&file, 0, 3).unwrap();
        let empty = file.submit_reads(vec![]).unwrap();
        assert!(file.write_at(u64::MAX, b"x").is_err());
        assert!(disk.remove(&path("none")).is_err());
        file.truncate(1).unwrap();
        file.sync_data().unwrap();
        disk.sync_dir(&DbPath::root()).unwrap();
        disk.rename(&path("f"), &path("g")).unwrap();
        assert_eq!(read(&file, 0, 1).unwrap(), b"a");
        disk.remove(&path("g")).unwrap();

        let off = Some(Error::ShuttingDown);
        assert_eq!(file.wait(empty).err(), off);
        assert_eq!(file.submit_reads(vec![]).err(), off);
        assert_eq!(read(&file, 0, 1).err(), off);
        assert_eq!(file.len().err(), off);
        assert_eq!(file.write_at(0, b"x").err(), off);
        assert_eq!(file.truncate(0).err(), off);
        assert_eq!(file.sync_data().err(), off);
        assert_eq!(disk.open(&path("g"), OpenOpts::default()).err(), off);
        assert_eq!(disk.list(&DbPath::root()).err(), off);
        assert_eq!(disk.rename(&path("g"), &path("h")).err(), off);
        assert_eq!(disk.remove(&path("g")).err(), off);
        assert_eq!(disk.create_dir(&path("e")).err(), off);
        assert_eq!(disk.sync_dir(&DbPath::root()).err(), off);
        assert_eq!(disk.free_bytes().err(), off);
        assert_eq!(disk.lock(&path("LOCK")).err(), off);
        assert!(sim.trace().contains("\tpower-cut\t"));
    }

    #[test]
    fn the_trace_of_the_next_world_says_what_the_crash_lost() {
        let lost = (0..50).any(|seed| {
            let sim = Sim::new(seed, Faults::crashes());
            create(&sim.env(), "f").write_at(0, &[1; 2_000]).unwrap();
            let trace = sim.crash().trace();
            trace.contains("\tcrash-name\t") || trace.contains("\tcrash-write\t")
        });
        assert!(lost);
    }

    #[test]
    fn without_crash_faults_everything_written_survives() {
        let (sim, env) = quiet();
        env.disk.create_dir(&path("d")).unwrap();
        let file = create(&env, "d/f");
        file.write_at(0, &[1; 2_000]).unwrap();
        file.truncate(1_500).unwrap();
        env.disk.rename(&path("d/f"), &path("g")).unwrap();
        let after = sim.crash();
        assert_eq!(contents(&after.env(), "g"), Some(vec![1; 1_500]));
        assert_eq!(after.env().disk.list(&path("d")), Ok(vec![]));
    }

    #[test]
    fn a_file_in_a_folder_that_was_not_synced_into_its_parent_can_be_lost() {
        let mut outcomes = BTreeSet::new();
        for seed in 0..50 {
            let sim = Sim::new(seed, Faults::crashes());
            let env = sim.env();
            env.disk.create_dir(&path("d")).unwrap();
            let file = create(&env, "d/f");
            file.write_at(0, b"x").unwrap();
            file.sync_data().unwrap();
            env.disk.sync_dir(&path("d")).unwrap();
            let after = sim.crash();
            outcomes.insert(contents(&after.env(), "d/f"));
        }
        assert_eq!(outcomes, BTreeSet::from([None, Some(b"x".to_vec())]));
    }

    /// A rename into a synced folder makes the creation of the file durable too.
    #[test]
    fn a_folder_sync_keeps_the_earlier_changes_of_the_same_files() {
        for seed in 0..50 {
            let sim = Sim::new(seed, Faults::crashes());
            let env = sim.env();
            for dir in ["a", "b"] {
                env.disk.create_dir(&path(dir)).unwrap();
            }
            env.disk.sync_dir(&DbPath::root()).unwrap();
            create(&env, "b/target").write_at(0, b"old").unwrap();
            let tmp = create(&env, "a/tmp");
            tmp.write_at(0, b"new").unwrap();
            tmp.sync_data().unwrap();
            env.disk.rename(&path("a/tmp"), &path("b/target")).unwrap();
            env.disk.sync_dir(&path("b")).unwrap();
            let next = sim.crash();
            let after = next.env();
            assert_eq!(
                contents(&after, "b/target"),
                Some(b"new".to_vec()),
                "seed {seed}"
            );
            assert_eq!(contents(&after, "a/tmp"), None, "seed {seed}");
        }
    }
}
