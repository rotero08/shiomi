//! The clock that Windows itself uses for its pictures. It never jumps.
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        Threading::{
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer, TIMER_ALL_ACCESS,
        },
    },
};

const SECOND: u128 = 1_000_000_000;

pub fn now() -> Duration {
    static RATE: OnceLock<i64> = OnceLock::new();
    let (mut rate, mut count) = (0, 0);
    // These two cannot fail since Windows XP.
    unsafe {
        let rate = *RATE.get_or_init(|| {
            _ = QueryPerformanceFrequency(&mut rate);
            rate.max(1)
        });
        _ = QueryPerformanceCounter(&mut count);
        Duration::from_nanos((count.max(0) as u128 * SECOND / rate as u128) as u64)
    }
}

/// Wakes the main loop at an exact moment. The usual clocks of Windows can be 15 thousandths of a second late.
pub struct Alarm(pub HANDLE);

impl Alarm {
    pub fn new() -> Result<Self> {
        let exact = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
        let made = unsafe { CreateWaitableTimerExW(None, None, exact, TIMER_ALL_ACCESS.0) };
        Ok(Self(made.context("this Windows is too old: no exact clock")?))
    }
    pub fn set(&self, at: Instant) {
        // Below zero means "from now on", in steps of 100 billionths of a second.
        let steps = (at.saturating_duration_since(Instant::now()).as_nanos() / 100).clamp(1, i64::MAX as u128);
        if let Err(e) = unsafe { SetWaitableTimer(self.0, &-(steps as i64), 0, None, None, false) } {
            crate::engine::say!("an alarm: {e}");
        }
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        _ = unsafe { CloseHandle(self.0) };
    }
}
