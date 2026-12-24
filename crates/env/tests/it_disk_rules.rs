//! The rules of a disk, as the doc comments of `Disk` and `DiskFile` give them. [`rules`] uses
//! nothing but the `Env`, so that any disk can be put through it: the real one and the
//! simulator's. The other tests are about the real disk alone.
//!
//! `TEST_SEED=<n>` picks the order and the places of the reads, and the one seed of the
//! simulator. The default is 1.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::{Error, Result};
use env::{
    AlignedBuf, DbPath, DiskFile, Env, OpenOpts, ReadReq, ReadTicket, RealOptions, read_across,
    real_with,
};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const READ: OpenOpts = OpenOpts {
    create: false,
    write: false,
    direct: false,
};
const WRITE: OpenOpts = OpenOpts {
    create: false,
    write: true,
    direct: false,
};
const CREATE: OpenOpts = OpenOpts {
    create: true,
    write: true,
    direct: false,
};
const DIRECT: OpenOpts = OpenOpts {
    create: true,
    write: true,
    direct: true,
};

type File = Arc<dyn DiskFile>;

/// SplitMix64: the same seed gives the same reads.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

fn seed() -> u64 {
    std::env::var("TEST_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(1)
}

fn path(name: &str) -> DbPath {
    DbPath::new(name).unwrap()
}

fn assert_io<T>(result: Result<T>, kind: ErrorKind) {
    match result {
        Err(Error::Io { kind: found, .. }) if found == kind => {}
        Err(other) => panic!("expected Io {kind:?}, got {other:?}"),
        Ok(_) => panic!("expected Io {kind:?}, got success"),
    }
}

fn assert_invalid<T>(result: Result<T>) {
    match result {
        Err(Error::InvalidArgument(_)) => {}
        Err(other) => panic!("expected InvalidArgument, got {other:?}"),
        Ok(_) => panic!("expected InvalidArgument, got success"),
    }
}

fn read_at(offset: u64, len: usize) -> ReadReq {
    ReadReq {
        offset,
        buf: AlignedBuf::zeroed(len).unwrap(),
    }
}

/// The whole contents, read in one piece.
fn contents(file: &File) -> Vec<u8> {
    let len = file.len().unwrap() as usize;
    let done = file.read_many(vec![read_at(0, len)]).unwrap();
    done[0].buf.to_vec()
}

fn create(env: &Env, name: &str, bytes: &[u8]) -> File {
    let file = env.disk.open(&path(name), CREATE).unwrap();
    file.truncate(0).unwrap();
    file.write_at(0, bytes).unwrap();
    file
}

fn open(env: &Env, name: &str, opts: OpenOpts) -> Result<File> {
    env.disk.open(&path(name), opts)
}

fn names(env: &Env, dir: &str) -> Vec<(String, u64)> {
    let dir = if dir.is_empty() {
        DbPath::root()
    } else {
        path(dir)
    };
    let entries = env.disk.list(&dir).unwrap();
    entries.into_iter().map(|e| (e.name, e.len)).collect()
}

fn entry(name: &str, len: u64) -> (String, u64) {
    (name.to_owned(), len)
}

/// Every rule of `Disk` and `DiskFile` that can be seen without a crash or a broken device. The
/// data folder is empty when it starts.
fn rules(env: &Env) {
    let seed = seed();
    eprintln!("disk rules with TEST_SEED={seed}: set it to replay them");
    let mut random = Random(seed);

    folders(env);
    opening(env);
    listing(env);
    renaming_and_removing(env);
    bytes(env);
    ends_of_files(env);
    batches(env, &mut random);
    direct_files(env, &mut random);
    tickets(env);
    across(env, &mut random);
    locks(env);
    assert!(env.disk.free_bytes().unwrap() > 0);
}

fn folders(env: &Env) {
    let disk = &env.disk;
    disk.create_dir(&path("d")).unwrap();
    disk.create_dir(&path("d")).unwrap();
    disk.create_dir(&DbPath::root()).unwrap();
    assert_io(disk.create_dir(&path("no/such")), ErrorKind::NotFound);
    create(env, "d/file", b"x");
    assert_io(disk.create_dir(&path("d/file")), ErrorKind::AlreadyExists);
    disk.create_dir(&path("d/below")).unwrap();
    disk.sync_dir(&path("d/below")).unwrap();
    disk.sync_dir(&path("d")).unwrap();
    disk.sync_dir(&DbPath::root()).unwrap();
    // A sync of nothing must not pass for one.
    assert!(disk.sync_dir(&path("no")).is_err());
}

fn opening(env: &Env) {
    env.disk.create_dir(&path("open")).unwrap();
    assert_io(open(env, "open/f", READ), ErrorKind::NotFound);
    assert_io(open(env, "open/f", WRITE), ErrorKind::NotFound);
    assert_io(open(env, "open/no/f", CREATE), ErrorKind::NotFound);
    assert_io(open(env, "open/no/f", READ), ErrorKind::NotFound);

    let made = open(env, "open/f", CREATE).unwrap();
    assert_eq!(made.len().unwrap(), 0);
    made.write_at(0, b"kept").unwrap();
    // `create` on a file that exists keeps it.
    for opts in [CREATE, WRITE, READ] {
        assert_eq!(contents(&open(env, "open/f", opts).unwrap()), b"kept");
    }
    // `create` without `write` makes the file and only reads it.
    let only_create = OpenOpts {
        create: true,
        ..READ
    };
    let empty = open(env, "open/g", only_create).unwrap();
    assert_eq!(empty.len().unwrap(), 0);
    assert_invalid(empty.write_at(0, b"x"));

    let reader = open(env, "open/f", READ).unwrap();
    assert_invalid(reader.write_at(0, b"x"));
    assert_invalid(reader.truncate(0));
    assert_eq!(contents(&reader), b"kept");
}

fn listing(env: &Env) {
    env.disk.create_dir(&path("list")).unwrap();
    assert_eq!(names(env, "list"), []);
    for (name, len) in [("b", 2), ("c9", 0), ("a", 1), ("c10", 3), ("Z", 4)] {
        create(env, &format!("list/{name}"), &vec![0; len]);
    }
    env.disk.create_dir(&path("list/a-folder")).unwrap();
    create(env, "list/a-folder/inside", b"x");
    // Files only, sorted by the bytes of the name, so capitals come first. No two names here
    // differ only in case: the file system of a Mac takes those for one.
    let expected = [
        entry("Z", 4),
        entry("a", 1),
        entry("b", 2),
        entry("c10", 3),
        entry("c9", 0),
    ];
    assert_eq!(names(env, "list"), expected);
    assert!(names(env, "").iter().all(|(name, _)| name != "list"));
    assert_io(env.disk.list(&path("no")), ErrorKind::NotFound);
}

fn renaming_and_removing(env: &Env) {
    let disk = &env.disk;
    disk.create_dir(&path("names")).unwrap();
    disk.create_dir(&path("other")).unwrap();
    let moved = create(env, "names/a", b"AAA");
    let replaced = create(env, "names/b", b"BB");

    disk.rename(&path("names/a"), &path("names/b")).unwrap();
    disk.sync_dir(&path("names")).unwrap();
    assert_eq!(names(env, "names"), [entry("b", 3)]);
    assert_io(open(env, "names/a", READ), ErrorKind::NotFound);
    assert_eq!(contents(&open(env, "names/b", READ).unwrap()), b"AAA");
    // Each open handle stays with its file.
    moved.write_at(3, b"+").unwrap();
    assert_eq!(contents(&open(env, "names/b", READ).unwrap()), b"AAA+");
    assert_eq!(contents(&replaced), b"BB");

    disk.rename(&path("names/b"), &path("other/c")).unwrap();
    disk.sync_dir(&path("other")).unwrap();
    assert_eq!(names(env, "names"), []);
    assert_eq!(names(env, "other"), [entry("c", 4)]);
    assert_io(
        disk.rename(&path("names/b"), &path("names/d")),
        ErrorKind::NotFound,
    );

    disk.remove(&path("other/c")).unwrap();
    disk.sync_dir(&path("other")).unwrap();
    assert_eq!(names(env, "other"), []);
    assert_io(open(env, "other/c", READ), ErrorKind::NotFound);
    assert_io(disk.remove(&path("other/c")), ErrorKind::NotFound);
    // The handle keeps working.
    moved.write_at(0, b"Z").unwrap();
    moved.sync_data().unwrap();
    assert_eq!(contents(&moved), b"ZAA+");
}

fn bytes(env: &Env) {
    env.disk.create_dir(&path("bytes")).unwrap();
    let file = open(env, "bytes/f", CREATE).unwrap();
    assert_eq!(file.len().unwrap(), 0);
    file.write_at(0, b"0123456789").unwrap();
    file.sync_data().unwrap();
    assert_eq!(contents(&file), b"0123456789");
    file.write_at(3, b"abc").unwrap();
    assert_eq!(contents(&file), b"012abc6789");

    // Past the end: longer, with zeros in the gap.
    file.write_at(20, b"xy").unwrap();
    assert_eq!(file.len().unwrap(), 22);
    assert_eq!(contents(&file), b"012abc6789\0\0\0\0\0\0\0\0\0\0xy");

    file.truncate(4).unwrap();
    file.sync_data().unwrap();
    assert_eq!(contents(&file), b"012a");
    file.truncate(7).unwrap();
    assert_eq!(contents(&file), b"012a\0\0\0");

    // A write of many pages arrives whole.
    let large: Vec<u8> = (0..3_000_001u32).map(|i| (i % 251) as u8).collect();
    file.write_at(1, &large).unwrap();
    file.sync_data().unwrap();
    assert_eq!(file.len().unwrap(), 3_000_002);
    let done = file.read_many(vec![read_at(1, large.len())]).unwrap();
    assert!(*done[0].buf == *large);
}

fn ends_of_files(env: &Env) {
    env.disk.create_dir(&path("eof")).unwrap();
    let file = create(env, "eof/f", b"0123456789");
    let done = file.read_many(vec![read_at(6, 4)]).unwrap();
    assert_eq!(&*done[0].buf, b"6789");
    let past = [
        (6, 5),
        (10, 1),
        (11, 1),
        (1 << 40, 8),
        (i64::MAX as u64, 1),
        (u64::MAX - 1, 4),
        // Some systems read -1 as "from where the file stands".
        (u64::MAX, 1),
    ];
    for (offset, len) in past {
        let alone = file.read_many(vec![read_at(offset, len)]);
        assert_io(alone, ErrorKind::UnexpectedEof);
        // One read that is too long fails the whole call.
        let among = vec![read_at(0, 2), read_at(offset, len), read_at(2, 2)];
        assert_io(file.read_many(among), ErrorKind::UnexpectedEof);
    }
    assert_io(
        open(env, "eof/empty", CREATE)
            .unwrap()
            .read_many(vec![read_at(0, 1)]),
        ErrorKind::UnexpectedEof,
    );
    assert_eq!(contents(&file), b"0123456789");
}

/// Batches of 1 to 200 reads at random places, in shuffled order.
fn batches(env: &Env, random: &mut Random) {
    const LEN: usize = 100_000;
    env.disk.create_dir(&path("batch")).unwrap();
    let data: Vec<u8> = (0..LEN).map(|_| random.below(256) as u8).collect();
    let file = create(env, "batch/f", &data);
    assert!(file.read_many(Vec::new()).unwrap().is_empty());
    for count in 1..=200 {
        let mut asked: Vec<(u64, usize)> = (0..count)
            .map(|i| {
                let len = 1 + random.below(300);
                // One read in each stretch of the file, so that no two are alike.
                let stretch = (LEN - 300) / count;
                (((i * stretch) + random.below(stretch)) as u64, len)
            })
            .collect();
        random.shuffle(&mut asked);
        let reads = asked.iter().map(|(at, len)| read_at(*at, *len)).collect();
        let done = if count % 2 == 0 {
            file.read_many(reads).unwrap()
        } else {
            let ticket = file.submit_reads(reads).unwrap();
            file.wait(ticket).unwrap()
        };
        assert_eq!(done.len(), count);
        for (read, (at, len)) in done.iter().zip(&asked) {
            assert_eq!((read.offset, read.buf.len()), (*at, *len), "out of order");
            let at = *at as usize;
            assert!(*read.buf == data[at..at + len], "wrong bytes at {at}");
        }
    }
}

fn direct_files(env: &Env, random: &mut Random) {
    env.disk.create_dir(&path("direct")).unwrap();
    let file = open(env, "direct/f", DIRECT).unwrap();
    let mut block = AlignedBuf::zeroed(8192).unwrap();
    block.fill(7);
    // Each of offset, length and address alone.
    assert_invalid(file.write_at(1, &block[..4096]));
    assert_invalid(file.write_at(512, &block[..4096]));
    assert_invalid(file.write_at(0, &block[..4095]));
    assert_invalid(file.write_at(0, &block[..512]));
    assert_invalid(file.write_at(0, &block[1..4097]));
    assert_eq!(file.len().unwrap(), 0, "a refused write wrote");

    for i in 0..64 {
        block.fill(i);
        file.write_at(u64::from(i) * 4096, &block[..4096]).unwrap();
    }
    file.sync_data().unwrap();
    assert_eq!(file.len().unwrap(), 64 * 4096);

    for bad in [read_at(1, 4096), read_at(512, 4096), read_at(0, 100)] {
        assert_invalid(file.submit_reads(vec![read_at(0, 4096), bad]));
    }
    assert_invalid(file.read_many(vec![read_at(4096, 4095)]));

    for count in [1, 2, 64, 65, 200] {
        let mut pages: Vec<usize> = (0..count).map(|_| random.below(64)).collect();
        random.shuffle(&mut pages);
        let reads = pages
            .iter()
            .map(|page| read_at(*page as u64 * 4096, 4096))
            .collect();
        let done = file.read_many(reads).unwrap();
        for (read, page) in done.iter().zip(&pages) {
            assert!(read.buf.iter().all(|b| usize::from(*b) == *page));
        }
    }
    assert_io(
        file.read_many(vec![read_at(63 * 4096, 8192)]),
        ErrorKind::UnexpectedEof,
    );
    assert_io(
        file.read_many(vec![read_at(u64::MAX - 4095, 4096)]),
        ErrorKind::UnexpectedEof,
    );

    // The length of a direct file need not be a multiple of 4,096.
    file.truncate(5000).unwrap();
    assert_eq!(file.len().unwrap(), 5000);
    assert_io(
        file.read_many(vec![read_at(0, 8192)]),
        ErrorKind::UnexpectedEof,
    );
    assert_io(
        file.read_many(vec![read_at(4096, 4096)]),
        ErrorKind::UnexpectedEof,
    );
    let done = file.read_many(vec![read_at(0, 4096)]).unwrap();
    assert!(done[0].buf.iter().all(|b| *b == 0));

    // A handle that is not direct takes any offset.
    let buffered = open(env, "direct/f", READ).unwrap();
    let done = buffered.read_many(vec![read_at(4095, 2)]).unwrap();
    assert_eq!(&*done[0].buf, [0, 1]);
}

fn tickets(env: &Env) {
    env.disk.create_dir(&path("tickets")).unwrap();
    let data: Vec<u8> = (0..=255).collect();
    let file = create(env, "tickets/f", &data);
    let many = |count: usize| (0..count).map(|i| read_at(i as u64, 1)).collect();

    // Dropped without `wait`, also more often than any pool of rings is large.
    for _ in 0..50 {
        for count in [1, 2, 100] {
            drop(file.submit_reads(many(count)).unwrap());
        }
    }
    assert_eq!(contents(&file), data);

    // Many in flight at once, waited for in any order.
    let held: Vec<ReadTicket> = (0..80)
        .map(|i| file.submit_reads(many(1 + i % 3)).unwrap())
        .collect();
    for (i, ticket) in held.into_iter().enumerate().rev() {
        let done = file.wait(ticket).unwrap();
        assert_eq!(done.len(), 1 + i % 3);
        assert!(done.iter().all(|r| u64::from(r.buf[0]) == r.offset));
    }

    assert_invalid(file.wait(ReadTicket::new(Box::new(5u32))));
}

fn across(env: &Env, random: &mut Random) {
    env.disk.create_dir(&path("across")).unwrap();
    let files: Vec<File> = (0..5u8)
        .map(|i| create(env, &format!("across/{i}"), &[i; 100]))
        .collect();
    for count in [1, 2, 5, 40] {
        let asked: Vec<(usize, u64)> = (0..count)
            .map(|_| (random.below(5), random.below(99) as u64))
            .collect();
        let reads = asked
            .iter()
            .map(|(file, at)| (files[*file].clone(), read_at(*at, 1)))
            .collect();
        let done = read_across(reads).unwrap();
        assert_eq!(done.len(), count);
        for (read, (file, at)) in done.iter().zip(&asked) {
            assert_eq!((read.offset, usize::from(read.buf[0])), (*at, *file));
        }
    }
    // One read of each file, one of them past its end.
    let reads = (0..5)
        .map(|i| {
            let at = if i == 2 { 100 } else { 0 };
            (files[i].clone(), read_at(at, 1))
        })
        .collect();
    assert_io(read_across(reads), ErrorKind::UnexpectedEof);
    assert!(read_across(Vec::new()).unwrap().is_empty());
}

fn locks(env: &Env) {
    let disk = &env.disk;
    disk.create_dir(&path("lock")).unwrap();
    let held = disk.lock(&path("lock/LOCK")).unwrap();
    assert_eq!(names(env, "lock"), [entry("LOCK", 0)]);
    for _ in 0..2 {
        let second = disk.lock(&path("lock/LOCK")).map(drop);
        assert!(
            matches!(second, Err(Error::AlreadyExists { .. })),
            "{second:?}"
        );
    }
    let other = disk.lock(&path("lock/OTHER")).unwrap();
    drop(held);
    let again = disk.lock(&path("lock/LOCK")).unwrap();
    drop((again, other));

    // A file with contents is locked as it is.
    create(env, "lock/full", b"kept");
    drop(disk.lock(&path("lock/full")).unwrap());
    assert_eq!(contents(&open(env, "lock/full", READ).unwrap()), b"kept");
}

/// A data folder of its own for one test, removed afterwards.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "env-rules-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pread() -> RealOptions {
    RealOptions {
        force_pread: true,
        ..RealOptions::default()
    }
}

fn run_rules(opts: RealOptions, expect_uring: bool) {
    let dir = TempDir::new();
    let (env, info) = real_with(&dir.0, opts).unwrap();
    assert_eq!(info.uring, expect_uring, "{info:?}");
    rules(&env);
}

#[cfg(feature = "sim")]
#[test]
fn the_rules_hold_on_the_simulator() {
    testkit::for_each_sim(20, |_| env::Faults::none(), |sim, _| rules(&sim.env()));
}

#[test]
fn the_rules_hold_with_pread() {
    run_rules(pread(), false);
}

#[test]
fn the_rules_hold_with_one_read_thread_and_with_none() {
    for read_threads in [1, 0] {
        run_rules(
            RealOptions {
                read_threads,
                ..pread()
            },
            false,
        );
    }
}

#[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
#[test]
fn the_rules_hold_with_io_uring() {
    run_rules(RealOptions::default(), true);
}

#[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
#[test]
fn the_rules_hold_with_small_rings() {
    for ring_entries in [1, 3] {
        run_rules(
            RealOptions {
                ring_entries,
                ..RealOptions::default()
            },
            true,
        );
    }
}

/// Both ways of reading this machine has.
fn both() -> Vec<RealOptions> {
    let mut all = vec![pread()];
    if cfg!(target_os = "linux") {
        all.push(RealOptions::default());
    }
    all
}

#[test]
fn many_threads_read_at_once() {
    for opts in both() {
        let dir = TempDir::new();
        let (env, _) = real_with(&dir.0, opts).unwrap();
        let data: Vec<u8> = (0..65_536u32).map(|i| (i % 253) as u8).collect();
        let files = [create(&env, "a", &data), create(&env, "b", &data)];
        std::thread::scope(|scope| {
            for thread in 0..16u64 {
                let (files, data) = (&files, &data);
                scope.spawn(move || {
                    let mut random = Random(seed() ^ thread);
                    for round in 0..200 {
                        let asked: Vec<usize> = (0..1 + round % 9)
                            .map(|_| random.below(data.len() - 64))
                            .collect();
                        let reads = asked
                            .iter()
                            .enumerate()
                            .map(|(i, at)| (files[i % 2].clone(), read_at(*at as u64, 64)));
                        let done = read_across(reads.collect()).unwrap();
                        for (read, at) in done.iter().zip(&asked) {
                            assert!(*read.buf == data[*at..at + 64], "wrong bytes at {at}");
                        }
                    }
                });
            }
        });
    }
}

#[test]
fn what_is_written_is_in_the_file_on_disk() {
    let dir = TempDir::new();
    let (env, _) = real_with(&dir.0, RealOptions::default()).unwrap();
    env.disk.create_dir(&path("seg")).unwrap();
    create(&env, "seg/1", b"on the disk").sync_data().unwrap();
    env.disk.sync_dir(&path("seg")).unwrap();
    let found = std::fs::read(dir.0.join(Path::new("seg/1"))).unwrap();
    assert_eq!(found, b"on the disk");
}

/// Run by the test below in a process of its own, which finds the folder in this variable.
const CHILD_DIR: &str = "ENV_RULES_LOCK_DIR";

#[test]
fn a_lock_holds_against_another_process() {
    if let Some(dir) = std::env::var_os(CHILD_DIR) {
        // The child: say by the exit code whether the lock was free.
        let (env, _) = real_with(Path::new(&dir), pread()).unwrap();
        let code = match env.disk.lock(&path("LOCK")) {
            Ok(_) => 10,
            Err(Error::AlreadyExists { .. }) => 11,
            Err(_) => 12,
        };
        std::process::exit(code);
    }
    let dir = TempDir::new();
    let (env, _) = real_with(&dir.0, pread()).unwrap();
    let child = || {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["a_lock_holds_against_another_process", "--exact"])
            .env(CHILD_DIR, &dir.0)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        status.code()
    };
    let held = env.disk.lock(&path("LOCK")).unwrap();
    assert_eq!(child(), Some(11), "another process got the lock");
    drop(held);
    assert_eq!(child(), Some(10), "the lock was not released");
}
