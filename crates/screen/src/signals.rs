//! A polite end. When the desktop ends our program, for example at the logout, the game's screen is closed in order.
//! Otherwise the files of its X server would stay in /tmp.
use std::{
    ffi::c_int,
    io::{Read, pipe},
    os::fd::IntoRawFd,
    sync::atomic::{AtomicI32, Ordering},
};

use anyhow::{Context, Result, anyhow, ensure};
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic};

use crate::{host::Host, say};

/// The end of a pipe that wakes the main loop.
static WAKE: AtomicI32 = AtomicI32::new(-1);

/// Here almost nothing is allowed, because the program can be in the middle of anything. One write to a pipe is.
extern "C" fn asked(_: c_int) {
    // SAFETY: `write` is allowed in a signal. The pipe is never closed, and one byte always comes from this fixed text.
    unsafe { libc::write(WAKE.load(Ordering::Relaxed), b"x".as_ptr().cast(), 1) };
}

pub fn listen<H: Host>(handle: &LoopHandle<'static, H>) -> Result<()> {
    let (reader, writer) = pipe().context("a pipe")?;
    WAKE.store(writer.into_raw_fd(), Ordering::Relaxed);
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: all zero is a valid empty `sigaction`, and `asked` only does what is allowed in a signal. Programs
        // that we start get the ordinary behaviour back by themselves.
        let done = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = asked as extern "C" fn(c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigaction(signal, &action, std::ptr::null_mut())
        };
        ensure!(done == 0, "signal {signal}");
    }
    let source = Generic::new(reader, Interest::READ, Mode::Level);
    handle
        .insert_source(source, |_, pipe, host| {
            // SAFETY: the pipe is not dropped here.
            let _ = unsafe { pipe.get_mut() }.read(&mut [0; 8]);
            say!("somebody asked us to end");
            host.finish(None);
            Ok(PostAction::Continue)
        })
        .map_err(|e| anyhow!("signals: {}", e.error))?;
    Ok(())
}
