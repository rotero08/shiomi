//! The way to the main thread. Other threads put their news here and wake it up.
use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};

use anyhow::Result;
use shiocore::Order;
use shiocore_engine::{eye::Answer, work::Loaded};
use uds_windows::UnixStream;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::Threading::{CreateEventW, SetEvent},
};

use super::{mouse::Did, seen::Id};

pub enum News {
    /// A window of the game has a new picture.
    Picture(Id),
    /// A filter was loaded.
    Loaded(Loaded),
    /// Somebody looked at the picture, to see whether the game stretches it.
    Saw(Box<Answer>),
    /// A program connected, and this is the way to it.
    Joined(u64, UnixStream),
    Order(u64, Order),
    Left(u64),
    Mouse(Did),
    /// Whether the program in front holds the whole screen for itself.
    Held(bool),
}

/// Something that Windows can wait for. It is quiet again as soon as one has heard it.
pub struct Bell(pub HANDLE);

// SAFETY: any thread may use the number of an event.
unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}

impl Bell {
    pub fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, None) }?))
    }
    pub fn ring(&self) {
        _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Bell {
    fn drop(&mut self) {
        _ = unsafe { CloseHandle(self.0) };
    }
}

#[derive(Clone)]
pub struct Post {
    way: Sender<News>,
    bell: Arc<Bell>,
}

impl Post {
    pub fn new() -> Result<(Self, Receiver<News>)> {
        let (way, news) = mpsc::channel();
        Ok((Self { way, bell: Arc::new(Bell::new()?) }, news))
    }
    pub fn bell(&self) -> HANDLE {
        self.bell.0
    }
    /// Only wakes the main thread up. What for, it finds out by itself.
    pub fn wake(&self) {
        self.bell.ring();
    }
    /// False: nobody is there any more.
    pub fn send(&self, news: News) -> bool {
        let there = self.way.send(news).is_ok();
        self.bell.ring();
        there
    }
}
