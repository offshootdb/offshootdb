//! Running fuzz targets on stable Rust (contracts A4).
//!
//! A crate calls [`quick`] from `tests/fuzz_quick.rs`, one test per target, named like the
//! target. The long runs are cargo-fuzz's, with the same corpus.

use crate::seeds::{TestRng, panic_message, replay_command, variable};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::Duration;

/// Inputs beyond the corpus.
const INPUTS: usize = 20_000;
const MAX_LEN: usize = 64 * 1024;
/// An input that runs longer than this is a hang.
const HANG: Duration = Duration::from_secs(10);
/// Earlier inputs kept to make new ones from.
const KEPT: usize = 256;

/// Runs a fuzz target on its corpus, `fuzz/corpus/<target>/`, and then on 20,000 inputs: half
/// random, mostly short and up to 64 KB, half changed copies of the corpus and earlier inputs.
/// The inputs are the same on every run.
///
/// An input on which `run` panics, or runs for over 10 seconds, is written to
/// `target/fuzz-failures/` and fails the test with the command that runs it again:
/// `FUZZ_INPUT=<path>` runs that one file. A hang ends the process, as its thread cannot be
/// stopped.
pub fn quick(target: &str, run: fn(&[u8])) {
    let root = workspace();
    let runner = Runner::start(target, &root, run);
    if let Some(path) = variable("FUZZ_INPUT") {
        let input = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("cannot read FUZZ_INPUT {path}: {error}"));
        runner.check(input.into(), Some(&path));
        return;
    }
    let mut pool = corpus(&root.join("fuzz/corpus").join(target));
    for input in &pool {
        runner.check(input.clone(), None);
    }
    let corpus = pool.len();
    let mut rng = TestRng::new(hash(target.as_bytes()));
    for i in 0..INPUTS {
        let input: Arc<[u8]> = if i % 2 == 0 || pool.is_empty() {
            random(&mut rng).into()
        } else {
            let mut bytes = rng.pick(&pool).to_vec();
            for _ in 0..1 + rng.below(4) {
                mutate(&mut rng, &mut bytes, &pool);
            }
            bytes.into()
        };
        runner.check(input.clone(), None);
        // The corpus stays; the newest inputs take turns in the places after it.
        if pool.len() < corpus + KEPT {
            pool.push(input);
        } else {
            pool[corpus + i % KEPT] = input;
        }
    }
}

/// The worker thread that runs the target while the test's thread watches the time.
struct Runner<'a> {
    target: &'a str,
    root: &'a Path,
    inputs: SyncSender<Arc<[u8]>>,
    /// `None` when the input passed, else the message of the panic.
    outcomes: Receiver<Option<String>>,
}

impl<'a> Runner<'a> {
    fn start(target: &'a str, root: &'a Path, run: fn(&[u8])) -> Runner<'a> {
        let (inputs, next) = mpsc::sync_channel::<Arc<[u8]>>(0);
        let (report, outcomes) = mpsc::channel();
        let worker = std::thread::Builder::new().name(format!("fuzz {target}"));
        worker
            .spawn(move || {
                for input in next {
                    let outcome = catch_unwind(AssertUnwindSafe(|| run(&input)));
                    let message = outcome.err().map(|p| panic_message(p.as_ref()));
                    if report.send(message).is_err() {
                        break;
                    }
                }
            })
            .expect("a thread for the fuzz target");
        Runner {
            target,
            root,
            inputs,
            outcomes,
        }
    }

    /// Runs one input and fails the test on a panic or a hang. `from` is the file it was read
    /// from, when it has one already.
    fn check(&self, input: Arc<[u8]>, from: Option<&str>) {
        let target = self.target;
        self.inputs
            .send(input.clone())
            .expect("the fuzz worker is waiting");
        match self.outcomes.recv_timeout(HANG) {
            Ok(None) => {}
            Ok(Some(message)) => {
                let how = self.how_to_replay(&input, from);
                panic!("fuzz target {target} panicked: {message}\n{how}");
            }
            Err(RecvTimeoutError::Timeout) => {
                let how = self.how_to_replay(&input, from);
                let report = format!(
                    "fuzz target {target}: a hang, an input of {} bytes ran for over {} seconds\n\
                     {how}\n",
                    input.len(),
                    HANG.as_secs()
                );
                // Past the test harness's capture, which ends with the process.
                let _ = std::io::Write::write_all(&mut std::io::stderr(), report.as_bytes());
                std::process::exit(101);
            }
            Err(RecvTimeoutError::Disconnected) => panic!("the fuzz worker of {target} is gone"),
        }
    }

    /// Writes the input where it can be replayed from, and says how.
    fn how_to_replay(&self, input: &[u8], from: Option<&str>) -> String {
        let path = match from {
            Some(path) => path.to_owned(),
            None => {
                let dir = self.root.join("target/fuzz-failures");
                let path = dir.join(format!("{}-{:016x}", self.target, hash(input)));
                let written =
                    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, input));
                if let Err(error) = written {
                    return format!("the input could not be written: {error}");
                }
                path.display().to_string()
            }
        };
        let command = replay_command("FUZZ_INPUT", &path);
        format!("input: {path}\n{command}")
    }
}

/// The folder that holds `fuzz/` and `target/`: the first one up from the crate with a
/// `fuzz/Cargo.toml`, or the crate's own.
fn workspace() -> PathBuf {
    let start = variable("CARGO_MANIFEST_DIR").unwrap_or_else(|| ".".into());
    let start = PathBuf::from(start);
    let found = start
        .ancestors()
        .find(|dir| dir.join("fuzz/Cargo.toml").is_file());
    found.map(Path::to_path_buf).unwrap_or(start)
}

/// Every file of a corpus folder, in the order of the names. A missing folder is empty.
fn corpus(dir: &Path) -> Vec<Arc<[u8]>> {
    let fail = |error: std::io::Error| -> ! { panic!("cannot read {}: {error}", dir.display()) };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => fail(error),
    };
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| entry.unwrap_or_else(|error| fail(error)).path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| {
            std::fs::read(path)
                .unwrap_or_else(|error| fail(error))
                .into()
        })
        .collect()
}

/// FNV-1a, 64 bits (Fowler, Noll and Vo): names a failing input, and seeds a target.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}

/// Random bytes, mostly few of them.
fn random(rng: &mut TestRng) -> Vec<u8> {
    let most = match rng.below(100) {
        0..=69 => 64,
        70..=89 => 1024,
        90..=98 => 8 * 1024,
        _ => MAX_LEN,
    };
    let len = rng.index(most + 1);
    rng.bytes(len)
}

/// One change: a flipped bit, a cut, a repeat, a splice with another input or a length field.
fn mutate(rng: &mut TestRng, bytes: &mut Vec<u8>, pool: &[Arc<[u8]>]) {
    let len = bytes.len();
    // With nothing to change, only a splice adds bytes.
    let kind = if len == 0 { 3 } else { rng.below(5) };
    match kind {
        0 => bytes[rng.index(len)] ^= 1 << rng.below(8),
        1 => {
            let start = rng.index(len);
            let end = start + 1 + rng.index(len - start);
            bytes.drain(start..end);
        }
        2 => {
            let start = rng.index(len);
            let end = start + 1 + rng.index((len - start).min(256));
            let again = bytes[start..end].repeat(1 + rng.index(8));
            bytes.splice(end..end, again);
        }
        3 => {
            let other = rng.pick(pool);
            bytes.truncate(rng.index(len + 1));
            bytes.extend_from_slice(&other[rng.index(other.len() + 1)..]);
        }
        _ => {
            // A length field of 1, 2, 4 or 8 bytes: 0, 1, the largest positive or all ones.
            let width = 1 << rng.below(4);
            if width > len {
                return;
            }
            let ones = u64::MAX >> (64 - 8 * width);
            let value = *rng.pick(&[0, 1, ones >> 1, ones]);
            let big_endian = rng.chance(0.5);
            let field = if big_endian {
                value.to_be_bytes()[8 - width..].to_vec()
            } else {
                value.to_le_bytes()[..width].to_vec()
            };
            let at = rng.index(len - width + 1);
            bytes[at..at + width].copy_from_slice(&field);
        }
    }
    bytes.truncate(MAX_LEN);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_fnv_1a() {
        assert_eq!(hash(b""), 0xCBF2_9CE4_8422_2325);
        assert_eq!(hash(b"a"), 0xAF63_DC4C_8601_EC8C);
        assert_eq!(hash(b"foobar"), 0x8594_4171_F739_67E8);
    }

    #[test]
    fn random_inputs_are_mostly_short_and_reach_64_kb() {
        let mut rng = TestRng::new(1);
        let lengths: Vec<usize> = (0..10_000).map(|_| random(&mut rng).len()).collect();
        let short = lengths.iter().filter(|&&len| len <= 64).count();
        assert!((6_500..7_500).contains(&short), "{short}");
        assert!(lengths.contains(&0));
        let longest = lengths.iter().max().copied().unwrap_or(0);
        assert!((32 * 1024..=MAX_LEN).contains(&longest), "{longest}");
    }

    #[test]
    fn every_kind_of_change_is_made() {
        let mut rng = TestRng::new(1);
        let input: Vec<u8> = (0..32).collect();
        let pool: Vec<Arc<[u8]>> = vec![vec![0xEE; 16].into()];
        let (mut flip, mut cut, mut repeat, mut splice) = (false, false, false, false);
        let mut fields = [false; 4];
        for _ in 0..20_000 {
            let mut bytes = input.clone();
            mutate(&mut rng, &mut bytes, &pool);
            let changed: Vec<usize> = (0..bytes.len().min(32))
                .filter(|&i| bytes[i] != input[i])
                .collect();
            let same_length = bytes.len() == 32;
            flip |= same_length
                && changed.len() == 1
                && (bytes[changed[0]] ^ input[changed[0]]).count_ones() == 1;
            cut |= bytes.len() < 32 && bytes.iter().all(|b| input.contains(b));
            repeat |= bytes.len() > 32 && bytes.iter().all(|b| input.contains(b));
            splice |= bytes.contains(&0xEE);
            if same_length {
                // Eight bytes of one value can only be a whole length field.
                fields[0] |= bytes.windows(8).any(|w| w == [0; 8]);
                fields[1] |= bytes.windows(8).any(|w| w == [0, 0, 0, 0, 0, 0, 0, 1]);
                fields[2] |= bytes
                    .windows(8)
                    .any(|w| w == [0x7F, 255, 255, 255, 255, 255, 255, 255]);
                fields[3] |= bytes.windows(8).any(|w| w == [0xFF; 8]);
            }
        }
        assert_eq!(
            (flip, cut, repeat, splice, fields),
            (true, true, true, true, [true; 4])
        );
    }

    #[test]
    fn changes_keep_within_64_kb_and_take_empty_inputs() {
        let mut rng = TestRng::new(1);
        let pool: Vec<Arc<[u8]>> = vec![vec![1; MAX_LEN].into(), Vec::new().into()];
        let mut bytes = Vec::new();
        let mut longest = 0;
        for _ in 0..2_000 {
            mutate(&mut rng, &mut bytes, &pool);
            longest = longest.max(bytes.len());
            assert!(bytes.len() <= MAX_LEN);
        }
        assert!(longest > 1_000);
    }
}
