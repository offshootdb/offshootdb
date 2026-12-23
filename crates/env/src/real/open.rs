//! Making the real [`Env`].

use super::clock::RealClock;
use super::disk_pread::{FOLDER_MODE, RealDisk, sync_folder};
use super::rng::OsRng;
use super::tasks::RealTasks;
use crate::Env;
use base::{Error, Result};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealOptions {
    /// Do not use `io_uring`, even where it works.
    pub force_pread: bool,
    /// Threads that read when `io_uring` is not used.
    pub read_threads: usize,
    /// Entries of one `io_uring` ring.
    pub ring_entries: u32,
    /// The stack of each background task's thread. 512 KB by default: the server's query workers
    /// are such tasks (contracts B11).
    pub task_stack_bytes: usize,
}

impl Default for RealOptions {
    fn default() -> RealOptions {
        RealOptions {
            force_pread: false,
            read_threads: 8,
            ring_entries: 64,
            task_stack_bytes: 512 << 10,
        }
    }
}

/// How the real [`Env`] came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealInfo {
    /// Whether reads go through `io_uring`.
    pub uring: bool,
    /// Why the system refused `io_uring`, when it did.
    pub uring_refused: Option<String>,
}

/// The real machine with the data folder at `root`.
pub fn real_with(root: &Path, opts: RealOptions) -> Result<(Env, RealInfo)> {
    // A later change of the working directory must not move the data folder.
    let root = std::path::absolute(root)
        .map_err(|e| Error::io("open data folder", &root.to_string_lossy(), &e))?;
    make_root(&root, sync_folder)?;

    let info = RealInfo {
        uring: false,
        uring_refused: None,
    };
    // Only Linux has `io_uring`, so only there can the report change.
    #[cfg(target_os = "linux")]
    let mut info = info;
    #[cfg(target_os = "linux")]
    let rings = if opts.force_pread {
        None
    } else {
        match super::disk_uring::Rings::probe(opts.ring_entries)? {
            Ok(rings) => {
                info.uring = true;
                Some(rings)
            }
            Err(reason) => {
                tracing::warn!(reason, "io_uring is refused: reading with threads");
                info.uring_refused = Some(reason);
                None
            }
        }
    };

    let disk = RealDisk::new(
        root,
        opts.read_threads,
        #[cfg(target_os = "linux")]
        rings,
    );
    let clock = Arc::new(RealClock::new());
    let env = Env {
        disk: Arc::new(disk),
        clock: clock.clone(),
        rng: Arc::new(OsRng),
        tasks: Arc::new(RealTasks::new(clock, opts.task_stack_bytes)),
    };
    Ok((env, info))
}

fn failed(path: &Path, errno: Errno) -> Error {
    Error::io(
        "open data folder",
        &path.to_string_lossy(),
        &std::io::Error::from(errno),
    )
}

/// Creates the data folder if it is missing, and makes its name durable. Nothing else can: the
/// folder that holds it is outside [`crate::Disk`].
fn make_root(root: &Path, sync: impl Fn(&File) -> rustix::io::Result<()>) -> Result<()> {
    let mut missing: Vec<&Path> = Vec::new();
    for folder in root.ancestors() {
        match rustix::fs::stat(folder) {
            Ok(_) => break,
            Err(Errno::NOENT) => missing.push(folder),
            Err(errno) => return Err(failed(folder, errno)),
        }
    }
    if missing.is_empty() {
        let meta = std::fs::metadata(root)
            .map_err(|e| Error::io("open data folder", &root.to_string_lossy(), &e))?;
        if !meta.is_dir() {
            return Err(failed(root, Errno::NOTDIR));
        }
        // It may have been made just now, by a start that stopped before the sync or by hand.
        return sync_name(root, &sync, false);
    }
    for folder in missing.into_iter().rev() {
        match rustix::fs::mkdir(folder, FOLDER_MODE) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(errno) => return Err(failed(folder, errno)),
        }
        if let Err(error) = sync_name(folder, &sync, true) {
            // Still empty. Taken away, so that the next start makes it and syncs it anew
            // instead of trusting a second sync of the same change.
            let _ = rustix::fs::rmdir(folder);
            return Err(error);
        }
    }
    Ok(())
}

/// Syncs the folder that holds `folder`. With `required`, a parent that may not be read is an
/// error; without it the folder was there before, and is its maker's to keep.
fn sync_name(
    folder: &Path,
    sync: &impl Fn(&File) -> rustix::io::Result<()>,
    required: bool,
) -> Result<()> {
    let Some(parent) = folder.parent().map(PathBuf::from) else {
        return Ok(());
    };
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let opened = rustix::io::retry_on_intr(|| rustix::fs::open(&parent, flags, Mode::empty()));
    let parent_file = match opened {
        Ok(fd) => File::from(fd),
        Err(Errno::ACCESS | Errno::PERM) if !required => {
            tracing::warn!(
                "the folder above the data folder may not be read: its entry is not synced"
            );
            return Ok(());
        }
        Err(errno) => return Err(failed(&parent, errno)),
    };
    sync(&parent_file).map_err(|errno| {
        tracing::error!(error = %errno, "syncing the folder above the data folder failed");
        Error::SyncFailed {
            path: parent.to_string_lossy().into_owned(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::disk_pread::scratch::Dir;
    use super::*;
    use std::cell::RefCell;
    use std::os::unix::fs::MetadataExt;

    /// The server's query workers are tasks of this `Env`, and contracts B11 gives them 512 KB.
    #[test]
    fn a_task_gets_the_stack_of_a_query_worker() {
        assert_eq!(RealOptions::default().task_stack_bytes, 512 << 10);
    }

    fn inode(path: &Path) -> u64 {
        std::fs::metadata(path).unwrap().ino()
    }

    #[test]
    fn every_folder_that_is_made_has_its_parent_synced() {
        let dir = Dir::new();
        let root = dir.0.join("a/b/c");
        let synced = RefCell::new(Vec::new());
        let sync = |parent: &File| {
            synced.borrow_mut().push(parent.metadata().unwrap().ino());
            Ok(())
        };
        make_root(&root, sync).unwrap();
        let parents = [dir.0.clone(), dir.0.join("a"), dir.0.join("a/b")];
        assert_eq!(*synced.borrow(), parents.map(|p| inode(&p)));

        synced.borrow_mut().clear();
        make_root(&root, sync).unwrap();
        assert_eq!(*synced.borrow(), [inode(&dir.0.join("a/b"))]);
    }

    #[test]
    fn a_folder_whose_name_cannot_be_synced_is_not_left_behind() {
        let dir = Dir::new();
        let root = dir.0.join("data");
        let result = make_root(&root, |_| Err(Errno::IO));
        assert!(
            matches!(result, Err(Error::SyncFailed { .. })),
            "{result:?}"
        );
        assert!(!root.exists());
        // One that was there is left alone, and the failure is still an error.
        std::fs::create_dir(&root).unwrap();
        assert!(make_root(&root, |_| Err(Errno::IO)).is_err());
        assert!(root.exists());
    }

    #[test]
    fn a_data_folder_that_is_a_file_is_an_error() {
        let dir = Dir::new();
        let root = dir.0.join("data");
        std::fs::write(&root, b"").unwrap();
        for root in [root.clone(), root.join("below")] {
            assert!(real_with(&root, RealOptions::default()).is_err());
        }
    }

    #[test]
    fn forcing_pread_leaves_the_ring_alone() {
        let dir = Dir::new();
        let opts = RealOptions {
            force_pread: true,
            ..RealOptions::default()
        };
        let (_, info) = real_with(&dir.0.join("new"), opts).unwrap();
        assert_eq!(
            info,
            RealInfo {
                uring: false,
                uring_refused: None
            }
        );
    }

    #[test]
    fn the_report_says_whether_the_ring_is_used() {
        let dir = Dir::new();
        let (_, info) = real_with(&dir.0, RealOptions::default()).unwrap();
        assert_eq!(info.uring, cfg!(target_os = "linux"), "{info:?}");
        assert_eq!(info.uring_refused, None);
        // A ring that cannot be built is reported, not fatal.
        let opts = RealOptions {
            ring_entries: 1 << 24,
            ..RealOptions::default()
        };
        let (_, info) = real_with(&dir.0, opts).unwrap();
        assert!(!info.uring);
        assert_eq!(info.uring_refused.is_some(), cfg!(target_os = "linux"));
    }
}
