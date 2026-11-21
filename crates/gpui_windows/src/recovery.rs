//! How GPUI keeps trying to recover from a lost device. It has nothing of GPUI in it, so its schedule can be tested
//! without a GPU.

use std::time::{Duration, Instant};

use anyhow::Result;

/// How long GPUI keeps trying to recover from a lost device before it gives up. A driver that is resetting can take
/// seconds to come back, and a recovery that gives up early kills the app.
const RECOVERY_LIMIT: Duration = Duration::from_secs(30);
/// The wait before the second attempt. Each wait after it is twice the one before, up to `LONGEST_RETRY_DELAY`.
const FIRST_RETRY_DELAY: Duration = Duration::from_millis(100);
const LONGEST_RETRY_DELAY: Duration = Duration::from_secs(1);

/// How long to wait before the next attempt, or `None` when `elapsed` has used up the recovery limit. The last wait is
/// cut short so that the last attempt comes at the limit and not after it.
fn retry_delay(
    elapsed: Duration,
    previous_delay: Option<Duration>,
) -> Option<(Duration, Duration)> {
    let left = RECOVERY_LIMIT
        .checked_sub(elapsed)
        .filter(|left| !left.is_zero())?;
    let delay = previous_delay.map_or(FIRST_RETRY_DELAY, |previous| {
        (previous * 2).min(LONGEST_RETRY_DELAY)
    });
    Some((delay.min(left), delay))
}

/// Runs `attempt` until it succeeds, or until `RECOVERY_LIMIT` has passed since the first attempt began. Waits 100 ms
/// before the second attempt and doubles the wait up to one second. Logs every failed attempt, so that a recovery that
/// takes long can be followed in the log, and returns the last error when it gives up. It gives up at once, whatever
/// the time, when `stopped` says that nobody wants the recovery any more.
///
/// An attempt must be the whole of what recovery needs, so that a later attempt starts from nothing the earlier one
/// left half done.
pub(crate) fn recover_from_device_lost<T>(
    stopped: impl Fn() -> bool,
    mut attempt: impl FnMut() -> Result<T>,
) -> Result<T> {
    let started = Instant::now();
    let mut previous_delay = None;
    for number in 1_u32.. {
        let error = match attempt() {
            Ok(recovered) => return Ok(recovered),
            Err(error) => error,
        };
        let elapsed = started.elapsed();
        log::error!("device loss recovery: attempt {number} failed after {elapsed:.1?}: {error:#}");
        if stopped() {
            return Err(error.context("the recovery from a lost device was stopped"));
        }
        let Some((wait, delay)) = retry_delay(elapsed, previous_delay) else {
            return Err(error.context(format!(
                "gave up recovering from a lost device after {number} attempts over {elapsed:.1?}"
            )));
        };
        std::thread::sleep(wait);
        previous_delay = Some(delay);
    }
    unreachable!("the loop only ends by returning")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn the_waits_start_at_100_ms_double_and_stop_doubling_at_one_second() {
        let mut previous = None;
        let mut waits = Vec::new();
        for _ in 0..8 {
            let (wait, delay) = retry_delay(MS(0), previous).expect("time is left");
            waits.push(wait);
            previous = Some(delay);
        }
        assert_eq!(
            waits,
            [
                MS(100),
                MS(200),
                MS(400),
                MS(800),
                MS(1000),
                MS(1000),
                MS(1000),
                MS(1000)
            ]
        );
    }

    #[test]
    fn the_last_wait_ends_at_the_limit_and_nothing_follows_it() {
        let (wait, _) = retry_delay(RECOVERY_LIMIT - MS(300), Some(LONGEST_RETRY_DELAY)).unwrap();
        assert_eq!(wait, MS(300), "cut short to reach the limit, not pass it");
        assert_eq!(retry_delay(RECOVERY_LIMIT, Some(LONGEST_RETRY_DELAY)), None);
        assert_eq!(retry_delay(RECOVERY_LIMIT + MS(1), None), None);
        assert!(retry_delay(RECOVERY_LIMIT - MS(1), None).is_some());
    }

    #[test]
    fn a_recovery_that_works_on_the_third_attempt_stops_there() {
        let mut attempts = 0;
        let recovered = recover_from_device_lost(
            || false,
            || {
                attempts += 1;
                if attempts < 3 {
                    anyhow::bail!("not yet")
                }
                Ok(attempts)
            },
        );
        assert_eq!(recovered.unwrap(), 3);
    }

    #[test]
    fn a_stopped_recovery_gives_up_after_the_attempt_it_is_in() {
        let mut attempts = 0;
        let result: Result<()> = recover_from_device_lost(
            || true,
            || {
                attempts += 1;
                anyhow::bail!("never")
            },
        );
        assert_eq!(attempts, 1);
        assert!(format!("{:#}", result.unwrap_err()).contains("was stopped"));
    }
}
