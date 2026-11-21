//! Kratos test hooks, not a GPUI change Kratos would send upstream: they let a test make GPUI's own device-loss
//! recovery run, and fail, on a healthy GPU, so that the recovery can be tested without resetting the real one.
//!
//! Nothing sets these environment variables by default, and each is read once.
//!
//! * `GPUI_TEST_LOSE_DEVICE_AFTER_MS=<ms>`: that long after the vsync thread starts, GPUI behaves as if its device
//!   was lost, once. It sets the `invalidate_devices` flag the vsync thread already honours.
//! * `GPUI_TEST_FAIL_DEVICE_CREATIONS=<n>`: from that moment on, the next `n` attempts to create the DirectX devices
//!   fail, as they do while a driver is still coming back.
//! * `GPUI_TEST_FAIL_RENDERER_REBUILDS=<n>`: from that moment on, the next `n` rebuilds of a window's renderer fail,
//!   at the point where a real failure leaves the renderer without its resources.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::{Result, bail};

const LOSE_AFTER: &str = "GPUI_TEST_LOSE_DEVICE_AFTER_MS";
const FAIL_DEVICE_CREATIONS: &str = "GPUI_TEST_FAIL_DEVICE_CREATIONS";
const FAIL_RENDERER_REBUILDS: &str = "GPUI_TEST_FAIL_RENDERER_REBUILDS";

static DEVICE_CREATIONS_TO_FAIL: AtomicU32 = AtomicU32::new(0);
static RENDERER_REBUILDS_TO_FAIL: AtomicU32 = AtomicU32::new(0);

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

/// How long after the vsync thread starts the device should be made to look lost, if a test asked for that.
pub(crate) fn lose_device_after() -> Option<Duration> {
    static AFTER: OnceLock<Option<Duration>> = OnceLock::new();
    *AFTER.get_or_init(|| number(LOSE_AFTER).map(Duration::from_millis))
}

/// Called when the loss is made to happen: from here on, the failures a test asked for are due.
pub(crate) fn arm_failures() {
    let count = |name| number(name).unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    DEVICE_CREATIONS_TO_FAIL.store(count(FAIL_DEVICE_CREATIONS), Ordering::Relaxed);
    RENDERER_REBUILDS_TO_FAIL.store(count(FAIL_RENDERER_REBUILDS), Ordering::Relaxed);
}

fn take(counter: &AtomicU32) -> Option<u32> {
    counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
            left.checked_sub(1)
        })
        .ok()
        .map(|before| before - 1)
}

/// The failure a hook makes. It is logged here as well as returned, because a test reads the log to see that the hook
/// fired, and not every caller of the failing operation logs what it got.
fn injected(message: String) -> Result<()> {
    log::warn!("{message}");
    bail!(message)
}

/// Fails the way creating the devices fails while the driver is not back, while a test wants it to.
pub(crate) fn fail_device_creation() -> Result<()> {
    match take(&DEVICE_CREATIONS_TO_FAIL) {
        Some(left) => injected(format!(
            "injected device creation failure ({FAIL_DEVICE_CREATIONS}), {left} left"
        )),
        None => Ok(()),
    }
}

/// Fails a window renderer's rebuild while a test wants it to.
pub(crate) fn fail_renderer_rebuild() -> Result<()> {
    match take(&RENDERER_REBUILDS_TO_FAIL) {
        Some(left) => injected(format!(
            "injected renderer rebuild failure ({FAIL_RENDERER_REBUILDS}), {left} left"
        )),
        None => Ok(()),
    }
}
