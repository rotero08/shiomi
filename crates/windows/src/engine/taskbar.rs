//! What we have to do with the desktop's own program ("explorer"). It can be busy or stuck, and then every question to it
//! takes as long. So a thread of its own talks to it, and nobody waits.
//!
//! The taskbar lies above all ordinary windows. For a window in full screen it goes out of the way by itself, but the
//! game's own one is small and hidden, so somebody has to tell it. As soon as another program is in front it comes back.
//!
//! It also knows when a game holds the whole screen for itself.
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use windows::Win32::{
    System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
    UI::Shell::{ITaskbarList2, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, TaskbarList},
};

use super::{
    post::{News, Post},
    seen::{self, Id},
};

/// The windows of the taskbars, one on each screen.
pub const BARS: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// At the end nobody waits longer for it.
const PATIENCE: Duration = Duration::from_millis(500);

enum Talk {
    /// The taskbar stays below this window while it is in front, or not any more.
    Room(Id, bool),
    /// Does a game hold the screen?
    Holds,
}

pub struct Taskbar {
    /// None: everything was said.
    tell: Option<Sender<Talk>>,
    /// Its other end is gone when the thread is.
    ends: Receiver<()>,
    /// The window that it makes room for, or 0.
    room_for: Id,
}

impl Taskbar {
    pub fn new(post: Post) -> Result<Self> {
        let ((tell, said), (alive, ends)) = (mpsc::channel(), mpsc::channel());
        let work = move || {
            pass_on(&said, &post);
            drop::<Sender<()>>(alive);
        };
        thread::Builder::new().name("taskbar".into()).spawn(work).context("a new thread")?;
        Ok(Self { tell: Some(tell), ends, room_for: 0 })
    }

    /// While this window is in front, the taskbar stays below it. 0: it lies above everything again.
    pub fn make_room(&mut self, window: Id) {
        let old = std::mem::replace(&mut self.room_for, window);
        if old != window {
            self.say(old, false);
            self.say(window, true);
        }
    }
    /// The game fills the screen itself. Windows sees that, makes room, and forgets what we said. To take our word back
    /// now would bring the taskbar over the game.
    pub fn forget(&mut self) {
        self.room_for = 0;
    }
    /// It did not hear us.
    pub fn say_again(&self) {
        self.say(self.room_for, true);
    }

    /// The answer comes as `News::Held`.
    pub fn ask_who_holds(&self) {
        if let Some(tell) = &self.tell {
            let _ = tell.send(Talk::Holds);
        }
    }

    fn say(&self, window: Id, on: bool) {
        if let (Some(tell), true) = (&self.tell, window != 0) {
            let _ = tell.send(Talk::Room(window, on));
        }
    }
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        self.make_room(0);
        self.tell = None;
        let _ = self.ends.recv_timeout(PATIENCE);
    }
}

fn pass_on(said: &Receiver<Talk>, post: &Post) {
    for talk in said {
        match talk {
            // Without it everything works too, only in another way.
            Talk::Room(window, on) => _ = unsafe { say(window, on) },
            Talk::Holds => _ = post.send(News::Held(is_held())),
        }
    }
}

/// Whether the program in front has the whole screen for itself, as old games with DirectX do it. Nobody sees anything
/// of other programs there.
fn is_held() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// Each time from the beginning: as long as a thread holds something of this kind, it has to read messages all the time.
/// Otherwise programs wait for it that tell something to all windows.
unsafe fn say(window: Id, on: bool) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let said = || {
            let list: ITaskbarList2 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            list.HrInit()?;
            list.MarkFullscreenWindow(seen::handle(window), on)
        };
        let said = said();
        CoUninitialize();
        said
    }
}
