//! The real clock: wall time and monotonic time.

use crate::{Clock, Mono};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) struct RealClock {
    /// Where [`Mono`] counts from.
    start: Instant,
}

impl RealClock {
    pub(super) fn new() -> RealClock {
        RealClock {
            start: Instant::now(),
        }
    }
}

impl Clock for RealClock {
    fn wall_micros(&self) -> i64 {
        micros_since_1970(SystemTime::now())
    }

    fn mono(&self) -> Mono {
        // 584 years fit.
        Mono(u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }
}

/// Rounded down, before 1970 too: a moment just before it is -1, not 0.
fn micros_since_1970(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_micros()).unwrap_or(i64::MAX),
        Err(before) => {
            let micros = before.duration().as_nanos().div_ceil(1_000);
            i64::try_from(micros).map_or(i64::MIN, |micros| -micros)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn wall_time_is_negative_before_1970() {
        let ns = Duration::from_nanos;
        assert_eq!(micros_since_1970(UNIX_EPOCH), 0);
        assert_eq!(micros_since_1970(UNIX_EPOCH + ns(1_999)), 1);
        assert_eq!(micros_since_1970(UNIX_EPOCH - ns(1)), -1);
        assert_eq!(micros_since_1970(UNIX_EPOCH - ns(1_000)), -1);
        assert_eq!(micros_since_1970(UNIX_EPOCH - ns(1_001)), -2);
        let day = Duration::from_secs(86_400);
        assert_eq!(micros_since_1970(UNIX_EPOCH - day), -86_400_000_000);
    }

    #[test]
    fn wall_time_is_now_and_mono_never_goes_back() {
        let clock = RealClock::new();
        // Between 2026 and 2100.
        let wall = clock.wall_micros();
        assert!(
            (1_767_000_000_000_000..4_102_000_000_000_000).contains(&wall),
            "{wall}"
        );
        let mut last = clock.mono();
        for _ in 0..1_000 {
            let now = clock.mono();
            assert!(now >= last);
            last = now;
        }
        std::thread::sleep(Duration::from_millis(5));
        assert!(clock.mono().0 - last.0 >= 5_000_000);
    }
}
