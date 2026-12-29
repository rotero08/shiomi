//! The desktop ends its programs with a signal when the person logs out.
use std::{thread, time::Duration};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use async_signal::{Signal, Signals};
use futures_lite::{StreamExt as _, future::block_on};

/// Tells when we have to end.
pub fn hear(tell: Sender<()>) -> Result<()> {
    let mut asked = Signals::new([Signal::Term, Signal::Int, Signal::Hup]).context("listen to signals")?;
    thread::Builder::new().name("the end".into()).spawn(move || {
        if block_on(asked.next()).is_some() {
            let _ = tell.send_blocking(());
            // Whatever hangs then, the desktop must not have to wait for us.
            thread::sleep(Duration::from_secs(5));
            std::process::exit(1);
        }
    })?;
    Ok(())
}
