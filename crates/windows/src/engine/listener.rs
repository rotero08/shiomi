//! A thread that only hears messages of Windows. The hooks of the mouse and of the windows need that: Windows calls them
//! while their thread waits for a message, and for nothing else beside it.
use std::{
    sync::mpsc,
    thread::{self, JoinHandle},
};

use anyhow::{Context, Result, anyhow};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT},
};

/// It ends when this is dropped.
pub struct Listener {
    thread: u32,
    ends: Option<JoinHandle<()>>,
}

impl Listener {
    /// `begin` runs in the new thread, and what it gives back is dropped there at the end. `listen` hears messages until
    /// `WM_QUIT` comes.
    pub fn new<T>(name: &str, begin: impl FnOnce() -> Result<T> + Send + 'static, listen: fn()) -> Result<Self> {
        let (tell, begun) = mpsc::channel();
        let work = move || {
            let done = begin();
            let (hooks, answer) = match done {
                Ok(hooks) => (Some(hooks), Ok(unsafe { GetCurrentThreadId() })),
                Err(e) => (None, Err(e)),
            };
            let _ = tell.send(answer);
            if hooks.is_some() {
                listen();
            }
        };
        let ends = thread::Builder::new().name(name.into()).spawn(work).context("a new thread")?;
        let thread = begun.recv().map_err(|_| anyhow!("the thread {name:?} ended at once"))??;
        Ok(Self { thread, ends: Some(ends) })
    }

    pub fn say(&self, what: u32) {
        _ = unsafe { PostThreadMessageW(self.thread, what, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.say(WM_QUIT);
        if let Some(ends) = self.ends.take() {
            let _ = ends.join();
        }
    }
}
