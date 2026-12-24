//! The record of one run (contracts A8), how it is written, and why it may not count.

use crate::runs::RunArgs;
use base::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The key of [`RunRecord::settings`] that says whether the run was a rehearsal. A record counts
/// for a gate only when it holds `false`.
pub const REHEARSAL: &str = "rehearsal";
/// A metric with fewer full runs than this does not count (contracts A8).
pub const GATE_RUNS: usize = 3;
/// Anything larger is not a result file or a facts file of ours.
const MAX_JSON_BYTES: u64 = 64 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunRecord {
    pub run: String,
    /// `YYYY-MM-DDTHH:MM:SSZ`.
    pub started_utc: String,
    pub commit: String,
    /// The tree held changes that no commit holds.
    pub dirty: bool,
    pub seed: u64,
    pub machine: Machine,
    pub systems: Vec<SystemInfo>,
    pub dataset: DatasetInfo,
    pub settings: BTreeMap<String, String>,
    pub metrics: Vec<Metric>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub name: String,
    pub system: String,
    pub unit: String,
    pub p50: Option<f64>,
    pub p99: Option<f64>,
    pub p999: Option<f64>,
    pub mean: Option<f64>,
    pub samples: u64,
    /// One value per full run: the p99 of that run for a latency, the value itself otherwise.
    pub runs: Vec<f64>,
}

/// What the machine is, as `lab/machine/facts.sh` writes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub label: String,
    pub cpu_model: String,
    pub sockets: u32,
    /// Physical cores, all sockets together.
    pub cores: u32,
    pub threads: u32,
    pub simd: Vec<String>,
    pub ram_bytes: u64,
    pub swap_bytes: u64,
    pub kernel: String,
    pub distro: String,
    /// `none` on a whole machine.
    pub virtualised: String,
    pub governor: String,
    /// `None` when the kernel does not say.
    pub turbo: Option<bool>,
    pub smt: bool,
    pub drives: Vec<Drive>,
    pub filesystem: String,
    pub mount_options: String,
    pub fio: Option<Fio>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drive {
    pub name: String,
    pub model: String,
    pub bytes: u64,
    pub scheduler: String,
}

/// The lab drive by itself: 4 KB random reads at queue depth 1.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fio {
    pub p50_us: f64,
    pub p99_us: f64,
    pub p999_us: f64,
    pub taken_utc: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemInfo {
    pub name: String,
    pub version: String,
    pub settings: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetInfo {
    pub name: String,
    pub source: String,
    pub rows: u64,
    pub raw_bytes: u64,
    pub scale: u64,
    pub sha256: Option<String>,
}

/// Which way a unit is good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Better {
    Lower,
    Higher,
}

impl Better {
    pub fn of(unit: &str) -> Result<Better> {
        match unit {
            "bytes" | "nanos" | "micros" | "seconds" => Ok(Better::Lower),
            "per_second" | "bytes_per_second" => Ok(Better::Higher),
            _ => Err(Error::InvalidArgument(format!("unknown unit `{unit}`"))),
        }
    }
}

impl RunRecord {
    /// A record of a run that starts now, with the commit and state of the repository that holds
    /// `args.out_dir`. The caller fills the systems, the dataset and the metrics.
    pub fn start(run: &str, args: &RunArgs) -> Result<RunRecord> {
        let git = git_state(&args.out_dir)?;
        let rehearsal = (REHEARSAL.to_owned(), args.rehearsal.to_string());
        Ok(RunRecord {
            run: run.to_owned(),
            started_utc: utc_now()?,
            commit: git.commit,
            dirty: git.dirty,
            seed: args.seed,
            machine: args.machine.clone(),
            systems: Vec::new(),
            dataset: DatasetInfo::default(),
            settings: BTreeMap::from([rehearsal]),
            metrics: Vec::new(),
            notes: Vec::new(),
        })
    }

    /// Writes the record into `dir`, which it creates, as the first free `<date>-<n>.json`, and
    /// returns that path. It never replaces a file. A number that JSON cannot hold (NaN or an
    /// infinity, which would be written as null) is `InvalidArgument`.
    pub fn write(&self, dir: &Path) -> Result<PathBuf> {
        self.check_finite()?;
        let date = self.date()?;
        let mut json = serde_json::to_vec_pretty(self)
            .map_err(|_| Error::InvalidArgument("the record does not fit JSON".into()))?;
        json.push(b'\n');
        create_dir_durably(dir)?;
        write_new(dir, date, &json)
    }

    pub fn read(path: &Path) -> Result<RunRecord> {
        let bytes = read_capped(path, MAX_JSON_BYTES)?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Corrupt {
            what: "result file",
            file: path.display().to_string(),
            offset: offset_of(&bytes, e.line(), e.column()),
        })
    }

    /// Why this record may not count for a gate. Empty when nothing stands in the way.
    pub fn gate_problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.dirty {
            problems.push("the tree held changes that no commit holds".to_owned());
        }
        let short: Vec<String> = self
            .metrics
            .iter()
            .filter(|m| m.runs.len() < GATE_RUNS)
            .map(|m| format!("{} of {}", m.name, m.system))
            .collect();
        if !short.is_empty() {
            let short = short.join(", ");
            problems.push(format!("fewer than {GATE_RUNS} full runs in: {short}"));
        }
        let missing = self.machine.missing();
        if !missing.is_empty() {
            let missing = missing.join(", ");
            problems.push(format!("missing machine facts: {missing}"));
        }
        let virtualised = &self.machine.virtualised;
        if !virtualised.is_empty() && virtualised != "none" {
            problems.push(format!("a virtual machine: {virtualised}"));
        }
        match self.settings.get(REHEARSAL).map(String::as_str) {
            Some("false") => {}
            Some("true") => problems.push("a rehearsal".to_owned()),
            _ => problems.push("it does not say that it was not a rehearsal".to_owned()),
        }
        problems
    }

    fn check_finite(&self) -> Result<()> {
        for metric in &self.metrics {
            let numbers = [metric.p50, metric.p99, metric.p999, metric.mean];
            let mut numbers = numbers.into_iter().flatten().chain(metric.runs.clone());
            if numbers.any(|n| !n.is_finite()) {
                return Err(Error::InvalidArgument(format!(
                    "metric {} of {} holds a number that is not finite",
                    metric.name, metric.system
                )));
            }
        }
        if let Some(fio) = &self.machine.fio
            && [fio.p50_us, fio.p99_us, fio.p999_us]
                .iter()
                .any(|n| !n.is_finite())
        {
            return Err(Error::InvalidArgument(
                "the machine's fio result holds a number that is not finite".into(),
            ));
        }
        Ok(())
    }

    /// The day of `started_utc`, which names the result file.
    fn date(&self) -> Result<&str> {
        let shape = |date: &&str| {
            date.bytes().enumerate().all(|(at, byte)| match at {
                4 | 7 => byte == b'-',
                _ => byte.is_ascii_digit(),
            })
        };
        self.started_utc
            .get(..10)
            .filter(shape)
            .ok_or_else(|| Error::InvalidArgument("started_utc does not begin with a date".into()))
    }
}

impl Machine {
    /// Reads `lab/machine/facts.json`.
    pub fn read(path: &Path) -> Result<Machine> {
        let bytes = read_capped(path, MAX_JSON_BYTES)?;
        serde_json::from_slice(&bytes).map_err(|e| {
            Error::InvalidArgument(format!(
                "{} line {} column {}: {}",
                path.display(),
                e.line(),
                e.column(),
                safe_reason(&e.to_string())
            ))
        })
    }

    /// The facts that are not there. Swap may be none, and a kernel may not say about turbo.
    fn missing(&self) -> Vec<&'static str> {
        let drives_unknown = self.drives.is_empty()
            || self.drives.iter().any(|d| {
                d.name.is_empty() || d.model.is_empty() || d.bytes == 0 || d.scheduler.is_empty()
            });
        [
            ("label", self.label.is_empty()),
            ("cpu_model", self.cpu_model.is_empty()),
            ("sockets", self.sockets == 0),
            ("cores", self.cores == 0),
            ("threads", self.threads == 0),
            ("simd", self.simd.is_empty()),
            ("ram_bytes", self.ram_bytes == 0),
            ("kernel", self.kernel.is_empty()),
            ("distro", self.distro.is_empty()),
            ("virtualised", self.virtualised.is_empty()),
            ("governor", self.governor.is_empty()),
            ("drives", drives_unknown),
            ("filesystem", self.filesystem.is_empty()),
            ("mount_options", self.mount_options.is_empty()),
            ("fio", self.fio.is_none()),
        ]
        .into_iter()
        .filter_map(|(name, missing)| missing.then_some(name))
        .collect()
    }
}

/// The state of a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitState {
    pub commit: String,
    /// A tracked file has changed, or there is an untracked file outside `lab/results`.
    pub dirty: bool,
}

/// The state of the repository that holds `dir`, which need not exist yet.
pub fn git_state(dir: &Path) -> Result<GitState> {
    let root = repo_root(dir)?;
    let commit = git(&root, &["rev-parse", "--verify", "HEAD"])?;
    // Paths are relative to the root, one entry between two NUL bytes, `??` for untracked.
    let status = git(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    let dirty = status
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .any(|entry| !entry.starts_with(b"?? lab/results/"));
    Ok(GitState {
        commit: String::from_utf8_lossy(&commit).trim_end().to_owned(),
        dirty,
    })
}

/// The top folder of the repository that holds `dir`, which need not exist yet.
pub fn repo_root(dir: &Path) -> Result<PathBuf> {
    let dir = std::path::absolute(dir).map_err(|e| io_error("resolve", dir, &e))?;
    let existing = dir.ancestors().find(|a| a.is_dir()).unwrap_or(&dir);
    let top = git(existing, &["rev-parse", "--show-toplevel"])?;
    let top = String::from_utf8(top)
        .map_err(|_| Error::InvalidArgument("the repository's path is not UTF-8".into()))?;
    Ok(PathBuf::from(top.trim_end_matches('\n')))
}

/// What `git args...` prints in `dir`.
fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut command = Command::new("git");
    command.arg("--no-optional-locks").arg("-C").arg(dir);
    command.args(args).stderr(Stdio::null());
    // These would point git at another repository, as inside a git hook.
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        command.env_remove(name);
    }
    let output = command
        .output()
        .map_err(|e| io_error("run git in", dir, &e))?;
    if !output.status.success() {
        return Err(Error::InvalidArgument(format!(
            "git {} failed in {}: is it a repository with a commit?",
            args.first().unwrap_or(&""),
            dir.display()
        )));
    }
    Ok(output.stdout)
}

/// The time now, as `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn utc_now() -> Result<String> {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::InvalidArgument("the clock is set before 1970".into()))?;
    Ok(utc(since.as_secs()))
}

/// Seconds since 1970 as a date and time. The day is turned into a date as in Howard Hinnant's
/// "chrono-Compatible Low-Level Date Algorithms" (`civil_from_days`).
fn utc(seconds: u64) -> String {
    let day_seconds = seconds % 86_400;
    // Days since 1st March of year 0, where every 400 years hold 146,097 days.
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March.
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        day_seconds / 3_600,
        day_seconds / 60 % 60,
        day_seconds % 60
    )
}

pub(crate) fn io_error(op: &'static str, path: &Path, error: &std::io::Error) -> Error {
    Error::Io {
        op,
        path: path.display().to_string(),
        kind: error.kind(),
    }
}

/// A file's bytes, refused when there are more than `max`.
pub(crate) fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = fs::metadata(path).map_err(|e| io_error("read", path, &e))?;
    if !meta.is_file() || meta.len() > max {
        return Err(Error::InvalidArgument(format!(
            "{} is not a file of at most {max} bytes",
            path.display()
        )));
    }
    fs::read(path).map_err(|e| io_error("read", path, &e))
}

/// The part of a parser's message that names no value: which field, or what kind of fault.
pub(crate) fn safe_reason(message: &str) -> &str {
    let names_a_field = [
        "unknown field",
        "missing field",
        "duplicate",
        "unknown column type",
    ]
    .iter()
    .any(|start| message.starts_with(start));
    match message.lines().next() {
        Some(first) if names_a_field => first,
        _ => "bad syntax, or a value of the wrong type or form",
    }
}

/// The byte offset of a line and a column, both counted from 1.
pub(crate) fn offset_of(bytes: &[u8], line: usize, column: usize) -> u64 {
    let before: usize = bytes
        .split_inclusive(|byte| *byte == b'\n')
        .take(line.saturating_sub(1))
        .map(<[u8]>::len)
        .sum();
    (before + column.saturating_sub(1)).min(bytes.len()) as u64
}

pub(crate) fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)
        .and_then(|handle| handle.sync_all())
        .map_err(|_| Error::SyncFailed {
            path: dir.display().to_string(),
        })
}

/// Creates `dir` and whatever is missing above it, and syncs the names it made.
pub(crate) fn create_dir_durably(dir: &Path) -> Result<()> {
    let dir = std::path::absolute(dir).map_err(|e| io_error("resolve", dir, &e))?;
    let made: Vec<&Path> = dir.ancestors().take_while(|a| !a.is_dir()).collect();
    fs::create_dir_all(&dir).map_err(|e| io_error("create", &dir, &e))?;
    for parent in made.iter().rev().filter_map(|new| new.parent()) {
        sync_dir(parent)?;
    }
    Ok(())
}

/// A synced file of a new name in `dir`, holding `bytes`. No result file or state file ends like
/// it, so one left behind by a stop is never read.
pub(crate) fn write_temp(dir: &Path, bytes: &[u8]) -> Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".tmp-{}-{number}", std::process::id()));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_error("create", &path, &e)),
        };
        if let Err(e) = file.write_all(bytes) {
            let _ = fs::remove_file(&path);
            return Err(io_error("write", &path, &e));
        }
        if file.sync_all().is_err() {
            let _ = fs::remove_file(&path);
            return Err(Error::SyncFailed {
                path: path.display().to_string(),
            });
        }
        return Ok(path);
    }
}

/// Writes `bytes` whole under the first free `<stem>-<n>.json` of `dir`. A hard link fails when
/// the name is taken, so no file is ever replaced, even with two writers.
pub(crate) fn write_new(dir: &Path, stem: &str, bytes: &[u8]) -> Result<PathBuf> {
    let temp = write_temp(dir, bytes)?;
    let mut linked = None;
    for number in 1..=u32::MAX {
        let path = dir.join(format!("{stem}-{number}.json"));
        match fs::hard_link(&temp, &path) {
            Ok(()) => linked = Some(Ok(path)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => linked = Some(Err(io_error("link", &path, &e))),
        }
        break;
    }
    // The file is written or it is not; a temporary name left behind changes neither.
    let _ = fs::remove_file(&temp);
    let path = linked.unwrap_or(Err(Error::AlreadyExists {
        what: "result file of that name",
    }))?;
    sync_dir(dir)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_turns_seconds_into_dates() {
        for (seconds, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (86_399, "1970-01-01T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_798_070_400 + 45_296, "2026-12-24T12:34:56Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc(seconds), text, "{seconds}");
        }
    }

    #[test]
    fn utc_now_has_the_shape_of_a_date() {
        let now = utc_now().unwrap();
        assert_eq!(now.len(), 20, "{now}");
        assert!(now.starts_with("20") && now.ends_with('Z'), "{now}");
    }

    #[test]
    fn offset_of_counts_lines_and_columns_from_one() {
        let text = b"ab\ncd\ne";
        assert_eq!(offset_of(text, 1, 1), 0);
        assert_eq!(offset_of(text, 2, 2), 4);
        assert_eq!(offset_of(text, 3, 1), 6);
        assert_eq!(offset_of(text, 9, 9), 7);
    }

    #[test]
    fn a_parser_message_with_a_value_is_not_passed_on() {
        assert_eq!(safe_reason("unknown field `x`"), "unknown field `x`");
        let typed = safe_reason("invalid type: string \"secret\", expected u64");
        assert!(!typed.contains("secret"), "{typed}");
    }

    #[test]
    fn better_knows_every_unit_of_the_records() {
        for unit in ["bytes", "nanos", "micros", "seconds"] {
            assert_eq!(Better::of(unit).unwrap(), Better::Lower, "{unit}");
        }
        for unit in ["per_second", "bytes_per_second"] {
            assert_eq!(Better::of(unit).unwrap(), Better::Higher, "{unit}");
        }
        for unit in ["", "ns", "Bytes", "rows"] {
            assert!(
                matches!(Better::of(unit), Err(Error::InvalidArgument(_))),
                "{unit}"
            );
        }
    }
}
