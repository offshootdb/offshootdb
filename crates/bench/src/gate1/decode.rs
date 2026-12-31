//! How fast one thread decodes our hot blocks, and the same rows in Parquet (M04-S4).
//!
//! Both decode from memory into arrays, and both speeds are the same raw bytes over a time, so
//! their ratio is a ratio of times. Ours is [`OurTable::decode_all`]: every block's checksum, the
//! three internal columns and every column, long values too. Parquet is `decode_native` of every
//! profile, and the fastest counts, whichever was the smallest. The two take turns to go first.
//!
//! Neither side does work that the other skips: our reader checks that text is UTF-8, so Parquet
//! reads its text columns as strings, which it checks too.

use super::ours::OurTable;
use super::verdict::TARGET_FEATURES;
use super::{DatasetRun, Gathered, size};
use crate::measure::{self, Throughput};
use crate::report::OURS;
use crate::rivals::{self, Rival};
use base::{ColumnId, Error, Result};
use format::Temperature;
use std::time::Duration;

const METRIC: &str = "decode";
const UNIT: &str = "bytes_per_second";
const PARQUET: &str = "parquet";
const WARM_UP: Duration = Duration::from_secs(5);
const MIN_TIME: Duration = Duration::from_secs(10);

/// How long each system is run before it is timed, and then at least how long.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub warm_up: Duration,
    pub min_time: Duration,
}

/// Times the decoding of one dataset.
pub fn measure(run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
    equal_instructions()?;
    let lab = Timing {
        warm_up: WARM_UP,
        min_time: MIN_TIME,
    };
    measure_with(run, gathered, &lab)
}

/// [`measure`] with the times given, and without asking how the program was built.
pub fn measure_with(run: &DatasetRun<'_>, gathered: &mut Gathered, timing: &Timing) -> Result<()> {
    gathered.set(TARGET_FEATURES, &target_features());
    gathered.set("build_flags", BUILD_FLAGS);
    gathered.set(
        "decode_text",
        "our reader checks that text is UTF-8, so Parquet reads text columns as strings, which it \
         checks too",
    );
    let forced = std::env::var_os("KERNELS").is_some_and(|value| value == "scalar");
    let kernels = if forced {
        "the plain loops, as KERNELS asks"
    } else {
        "the widest this processor runs"
    };
    gathered.set("decode_our_kernels", kernels);
    gathered.set("decode_warm_up", &format!("{:?}", timing.warm_up));
    gathered.set("decode_min_time", &format!("{:?}", timing.min_time));

    let mut table = size::verified(run, gathered, Temperature::Hot)?;
    let files = write_parquet(run, &table)?;
    let columns: Vec<ColumnId> = table.schema().columns.iter().map(|c| c.id).collect();
    let same = Same {
        rows: table.rows(),
        raw_bytes: table.raw_bytes(),
    };

    let parquet_first = run.run.is_multiple_of(2);
    let first = if parquet_first { PARQUET } else { OURS };
    gathered.set(&format!("decode/run{}/first", run.run), first);
    let (ours, parquet) = if parquet_first {
        let parquet = fastest_parquet(run, gathered, timing, &files, &columns, &same)?;
        (our_speed(timing, &mut table, &same)?, parquet)
    } else {
        let ours = our_speed(timing, &mut table, &same)?;
        let parquet = fastest_parquet(run, gathered, timing, &files, &columns, &same)?;
        (ours, parquet)
    };
    gathered.add_value(METRIC, OURS, UNIT, ours);
    gathered.add_value(METRIC, PARQUET, UNIT, parquet);
    Ok(())
}

/// What the compiler was told for this build, as cargo hands it on.
pub const BUILD_FLAGS: &str = match option_env!("RUSTFLAGS") {
    Some(flags) => flags,
    None => "",
};

/// Where Linux says whether the microcode makes gather instructions slow (INTEL-SA-00828).
const GATHER: &str = "/sys/devices/system/cpu/vulnerabilities/gather_data_sampling";

/// Refuses a program that was built without AVX2 on a processor that has it. Our kernels choose
/// AVX2 while they run, and Arrow has only what the build allows.
///
/// Refuses one that uses gather instructions on a processor whose microcode makes them slow, too. Ours
/// use none, and Arrow takes them from the compiler wherever the build allows, so Parquet would be
/// slower than it can be.
pub fn equal_instructions() -> Result<()> {
    check_instructions(processor_has_avx2(), cfg!(target_feature = "avx2"))?;
    let gather = std::fs::read_to_string(GATHER).unwrap_or_default();
    check_gather(&gather, BUILD_FLAGS)
}

/// The part of [`equal_instructions`] about gather, for what Linux says and the flags of a build.
pub fn check_gather(linux_says: &str, flags: &str) -> Result<()> {
    if linux_says.starts_with("Mitigation") && !flags.contains("+prefer-no-gather") {
        return Err(Error::InvalidArgument(
            "set RUSTFLAGS=\"-C target-cpu=native -C target-feature=+prefer-no-gather\"".to_owned(),
        ));
    }
    Ok(())
}

/// The part of [`equal_instructions`] about AVX2, for a processor and a build that the caller describes.
pub fn check_instructions(processor_has_avx2: bool, built_with_avx2: bool) -> Result<()> {
    if processor_has_avx2 && !built_with_avx2 {
        return Err(Error::InvalidArgument(
            "set RUSTFLAGS=\"-C target-cpu=native\"".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
fn processor_has_avx2() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
}

#[cfg(not(target_arch = "x86_64"))]
fn processor_has_avx2() -> bool {
    false
}

/// The processor's family and the features this program was built for, of those that change how
/// fast a decoder is.
pub fn target_features() -> String {
    let mut built = Vec::new();
    macro_rules! features {
        ($($name:literal)*) => {
            $(if cfg!(target_feature = $name) {
                built.push($name);
            })*
        };
    }
    features!("sse2" "sse3" "ssse3" "sse4.1" "sse4.2" "popcnt" "pclmulqdq" "aes");
    features!("avx" "avx2" "fma" "bmi1" "bmi2" "lzcnt");
    features!("avx512f" "avx512bw" "avx512cd" "avx512dq" "avx512vl");
    features!("neon" "crc" "sha2" "sha3" "lse" "dotprod" "fp16" "sve" "sve2");
    format!("{}: {}", std::env::consts::ARCH, built.join(" "))
}

/// What both sides must decode.
struct Same {
    rows: u64,
    raw_bytes: u64,
}

/// A Parquet file of the rows, one for each profile.
type Files = Vec<(&'static str, Box<dyn Rival>)>;

fn write_parquet(run: &DatasetRun<'_>, table: &OurTable) -> Result<Files> {
    let profiles = rivals::profiles(PARQUET)?;
    let written = profiles.iter().map(|&profile| {
        let dir = run.work_dir.join(format!("decode-{profile}"));
        let mut file = rivals::open(PARQUET, &size::options(run, dir, profile))?;
        let mut rows = run.dataset.rows(run.seed, run.scale)?;
        file.load(table.schema(), &mut rows)?;
        file.settle()?;
        Ok((profile, file))
    });
    written.collect()
}

/// Raw bytes a second on this one thread, over one run.
fn timed(system: &str, timing: &Timing, op: &mut dyn FnMut() -> Result<u64>) -> Result<f64> {
    let cfg = Throughput {
        metric: METRIC.to_owned(),
        system: system.to_owned(),
        unit: UNIT.to_owned(),
        warm_up: timing.warm_up,
        min_time: timing.min_time,
        runs: 1,
    };
    let metric = measure::throughput(&cfg, op)?;
    let speed = metric.runs.first().copied();
    speed.ok_or_else(|| Error::InvalidArgument("a throughput without a run".to_owned()))
}

fn our_speed(timing: &Timing, table: &mut OurTable, same: &Same) -> Result<f64> {
    timed(OURS, timing, &mut || {
        let decoded = table.decode_all()?;
        if decoded != same.raw_bytes {
            return Err(Error::InvalidArgument(format!(
                "our table decoded {decoded} of {} raw bytes",
                same.raw_bytes
            )));
        }
        Ok(same.raw_bytes)
    })
}

/// The speed of the profile that decodes fastest. Each reader holds its whole file in memory, and
/// it goes before the next one comes.
fn fastest_parquet(
    run: &DatasetRun<'_>,
    gathered: &mut Gathered,
    timing: &Timing,
    files: &Files,
    columns: &[ColumnId],
    same: &Same,
) -> Result<f64> {
    let mut fastest: Option<(f64, &str)> = None;
    for (profile, file) in files {
        let mut reader = file.reader()?;
        let speed = timed(PARQUET, timing, &mut || {
            let rows = reader.decode_native(columns)?;
            if rows != same.rows {
                return Err(Error::InvalidArgument(format!(
                    "parquet decoded {rows} of {} rows",
                    same.rows
                )));
            }
            Ok(same.raw_bytes)
        })?;
        let batch = file.settings()?.remove("decode_native_batch_size");
        let batch = batch.as_deref().unwrap_or("unknown");
        gathered.set(
            &format!("decode/run{}/parquet/{profile}", run.run),
            &format!("{speed:.0} bytes a second in batches of {batch}"),
        );
        if fastest.is_none_or(|(best, _)| speed > best) {
            fastest = Some((speed, profile));
        }
    }
    let (speed, profile) =
        fastest.ok_or_else(|| Error::InvalidArgument("parquet has no profile".to_owned()))?;
    gathered.set(&format!("decode/run{}/parquet_fastest", run.run), profile);
    Ok(speed)
}
