//! What the program's cgroup says about its memory. Version 2 of cgroups only.

use base::{Error, Result};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Where the cgroup file system is mounted.
const MOUNT: &str = "/sys/fs/cgroup";
const OWN_GROUP: &str = "/proc/self/cgroup";

/// Bytes, and counts of out-of-memory events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CgroupUse {
    /// `None`: no limit.
    pub memory_max: Option<u64>,
    pub memory_swap_max: Option<u64>,
    pub memory_peak: u64,
    pub oom: u64,
    pub oom_kill: u64,
}

impl CgroupUse {
    /// Linux only. A file the group does not have, such as `memory.peak` before kernel 5.19, is
    /// `NotFound`.
    pub fn read() -> Result<CgroupUse> {
        if !cfg!(target_os = "linux") {
            return Err(Error::NotSupported("cgroups are read on Linux only"));
        }
        let own = text(Path::new(OWN_GROUP), OWN_GROUP)?;
        let group = group_dir(&own)?;
        from_texts(|file| text(&group.join(file), file))
    }
}

/// A file's text; `name` is what a missing one is called.
fn text(path: &Path, name: &'static str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Error::NotFound { what: name },
        kind => Error::Io {
            op: "read",
            path: path.display().to_string(),
            kind,
        },
    })
}

/// The folder of the group that `/proc/self/cgroup` names in its version 2 line, `0::<path>`.
fn group_dir(own: &str) -> Result<PathBuf> {
    let path = own.lines().find_map(|line| line.strip_prefix("0::"));
    let path = path.ok_or(Error::NotFound {
        what: "cgroup version 2 line",
    })?;
    let path = path.trim_start_matches('/');
    // Seen from a cgroup namespace, a group outside it starts with `..`, and no mounted folder
    // is its own.
    if path.split('/').any(|part| part == "..") {
        return Err(Error::NotFound {
            what: "cgroup below the mount",
        });
    }
    Ok(Path::new(MOUNT).join(path))
}

/// The group's figures, from the text of each of its files.
fn from_texts(read: impl Fn(&'static str) -> Result<String>) -> Result<CgroupUse> {
    let events = read("memory.events")?;
    let event = |name: &str| {
        let line = events.lines().find_map(|line| {
            let (key, value) = line.split_once(' ')?;
            (key == name).then_some(value)
        });
        number("memory.events", line.unwrap_or_default())
    };
    Ok(CgroupUse {
        memory_max: limit("memory.max", &read("memory.max")?)?,
        memory_swap_max: limit("memory.swap.max", &read("memory.swap.max")?)?,
        memory_peak: number("memory.peak", &read("memory.peak")?)?,
        oom: event("oom")?,
        oom_kill: event("oom_kill")?,
    })
}

/// A limit in bytes, or `max` for none.
fn limit(file: &str, text: &str) -> Result<Option<u64>> {
    match text.trim() {
        "max" => Ok(None),
        _ => number(file, text).map(Some),
    }
}

fn number(file: &str, text: &str) -> Result<u64> {
    text.trim().parse().map_err(|_| Error::Corrupt {
        what: "cgroup file",
        file: file.to_owned(),
        offset: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files of a group as a kernel writes them; a file that is not listed is missing.
    fn group(files: &'static [(&str, &str)]) -> Result<CgroupUse> {
        from_texts(|file| {
            let found = files.iter().find(|(name, _)| *name == file);
            let found = found.ok_or(Error::NotFound { what: file })?;
            Ok(found.1.to_owned())
        })
    }

    /// Ubuntu 22.04 with kernel 5.15, which has no `memory.peak`.
    const KERNEL_5_15: &[(&str, &str)] = &[
        ("memory.max", "max\n"),
        ("memory.swap.max", "max\n"),
        ("memory.events", "low 0\nhigh 0\nmax 0\noom 0\noom_kill 0\n"),
    ];

    /// Debian 12 with kernel 6.1, in a group of 64 MB with swap off.
    const KERNEL_6_1: &[(&str, &str)] = &[
        ("memory.max", "67108864\n"),
        ("memory.swap.max", "0\n"),
        ("memory.peak", "66846720\n"),
        (
            "memory.events",
            "low 0\nhigh 0\nmax 418\noom 2\noom_kill 1\n",
        ),
    ];

    /// Ubuntu 24.04 with kernel 6.8, in a group without a limit.
    const KERNEL_6_8: &[(&str, &str)] = &[
        ("memory.max", "max\n"),
        ("memory.swap.max", "max\n"),
        ("memory.peak", "2147483648\n"),
        (
            "memory.events",
            "low 0\nhigh 0\nmax 0\noom 0\noom_kill 3\noom_group_kill 7\n",
        ),
    ];

    #[test]
    fn the_files_of_three_kernels_are_read() {
        assert_eq!(
            group(KERNEL_5_15),
            Err(Error::NotFound {
                what: "memory.peak"
            })
        );
        assert_eq!(
            group(KERNEL_6_1).unwrap(),
            CgroupUse {
                memory_max: Some(64 << 20),
                memory_swap_max: Some(0),
                memory_peak: 66_846_720,
                oom: 2,
                oom_kill: 1,
            }
        );
        assert_eq!(
            group(KERNEL_6_8).unwrap(),
            CgroupUse {
                memory_max: None,
                memory_swap_max: None,
                memory_peak: 2 << 30,
                oom: 0,
                oom_kill: 3,
            }
        );
    }

    #[test]
    fn a_file_that_does_not_parse_is_corrupt() {
        for (file, broken) in [
            ("memory.max", ""),
            ("memory.swap.max", "-1\n"),
            ("memory.peak", "max\n"),
            ("memory.events", "oom 0\n"),
            ("memory.events", "oom x\noom_kill 0\n"),
        ] {
            let result = from_texts(|name| {
                let good = KERNEL_6_1.iter().find(|(found, _)| *found == name);
                let text = if name == file {
                    broken
                } else {
                    good.unwrap().1
                };
                Ok(text.to_owned())
            });
            let refused =
                matches!(&result, Err(Error::Corrupt { file: in_file, .. }) if in_file == file);
            assert!(refused, "{file} holding {broken:?}: {result:?}");
        }
    }

    #[test]
    fn the_group_comes_from_the_version_2_line() {
        let dir = |own: &str| group_dir(own).unwrap();
        assert_eq!(
            dir("0::/user.slice/user-1000.slice/session-3.scope\n"),
            Path::new("/sys/fs/cgroup/user.slice/user-1000.slice/session-3.scope")
        );
        // A hybrid machine lists its version 1 groups too.
        assert_eq!(
            dir("12:memory:/docker/abc\n1:name=systemd:/x\n0::/init.scope\n"),
            Path::new("/sys/fs/cgroup/init.scope")
        );
        // In a cgroup namespace the program's own group is the root.
        assert_eq!(dir("0::/\n"), Path::new("/sys/fs/cgroup"));
        for own in ["", "4:memory:/user.slice\n", "0::/../other.scope\n"] {
            let result = group_dir(own);
            assert!(
                matches!(result, Err(Error::NotFound { .. })),
                "{own:?}: {result:?}"
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn off_linux_there_is_nothing_to_read() {
        let result = CgroupUse::read();
        assert!(matches!(result, Err(Error::NotSupported(_))));
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
    fn on_linux_the_group_of_this_test_is_read() {
        // A group may lack a file: the root has no limit, and old kernels have no peak.
        match CgroupUse::read() {
            Ok(used) => assert!(used.memory_peak > 0, "{used:?}"),
            Err(Error::NotFound { .. }) => {}
            Err(error) => panic!("{error}"),
        }
    }
}
