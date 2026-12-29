//! Hears from Windows when something changes on the desktop: another window comes to the front, one of the game opens a
//! box, moves or goes away. Nobody has to look again and again.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use anyhow::Result;
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::*,
    },
};

use super::{
    listener::Listener,
    seen::{self, Id},
};

/// Hears that something changed, and which window came to the front.
type Tell = Box<dyn Fn(Option<Id>)>;

thread_local! {
    static TELL: RefCell<Option<Tell>> = const { RefCell::new(None) };
}

unsafe extern "system" fn hear(_: HWINEVENTHOOK, what: u32, window: HWND, part: i32, child: i32, _: u32, _: u32) {
    let menu = (EVENT_SYSTEM_MENUPOPUPSTART..=EVENT_SYSTEM_MENUPOPUPEND).contains(&what);
    let itself = part == OBJID_WINDOW.0 && child == CHILDID_SELF as i32;
    // A button inside of a window is a window too. One that is gone already belongs to nobody.
    let whole = || {
        let root = unsafe { GetAncestor(window, GA_ROOT) };
        root == window || root.is_invalid()
    };
    // The text cursor in one of them.
    let cursor = part == OBJID_CARET.0;
    // One window came above another one. That is told by the desktop, in which they all stand.
    let order = || what == EVENT_OBJECT_REORDER && window == unsafe { GetDesktopWindow() };
    if menu || cursor || order() || (itself && whole()) {
        let front = (what == EVENT_SYSTEM_FOREGROUND).then(|| seen::id(window));
        TELL.with_borrow(|tell| tell.iter().for_each(|tell| tell(front)));
    }
}

/// A busy program can need so long until it is really in front. The first look after that comes soon, the next ones later
/// and later.
const LATE: Duration = Duration::from_secs(1);
const SOON: Duration = Duration::from_millis(4);

/// Knows which window is in front. Windows tells us a little too early that another one comes there: for some moments it
/// still names the old one, and after that it says nothing more.
#[derive(Default)]
pub struct Front {
    next: Option<(Id, Instant)>,
}

impl Front {
    pub fn comes(&mut self, window: Id) {
        self.next = Some((window, Instant::now()));
    }
    /// The window in front, or 0, and how long to wait until the next look.
    pub fn look(&mut self) -> (Id, Option<Duration>) {
        let front = seen::front();
        self.next = self.next.filter(|(next, since)| *next != front && since.elapsed() < LATE);
        (front, self.next.map(|(_, since)| SOON.max(since.elapsed() / 4)))
    }
}

/// Ends when it is dropped.
pub struct Watch {
    _thread: Listener,
}

impl Watch {
    /// `process`: the one of the game. Only of this one everything is told. `tell`: a window came, went, moved or changed
    /// its place in the order. It is called for every single step of a movement. When another window comes to the front it
    /// gets that one, for `Front::comes`.
    pub fn new(process: u32, tell: impl Fn(Option<Id>) + Send + 'static) -> Result<Self> {
        let begin = move || {
            TELL.set(Some(Box::new(tell)));
            Ok(Hooks::new(process))
        };
        Ok(Self { _thread: Listener::new("windows", begin, listen)? })
    }
}

fn listen() {
    let mut message = MSG::default();
    // SAFETY: the plain way of every program with windows.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        unsafe { DispatchMessageW(&message) };
    }
}

struct Hooks(Vec<HWINEVENTHOOK>);

impl Hooks {
    fn new(process: u32) -> Self {
        let kinds = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0),
            (EVENT_SYSTEM_MENUPOPUPSTART, EVENT_SYSTEM_MENUPOPUPEND, process),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER, 0),
            // Also when its title changes.
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, process),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, 0),
        ];
        let how = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hook = |(from, to, process)| unsafe { SetWinEventHook(from, to, None, Some(hear), process, 0, how) };
        Self(kinds.into_iter().map(hook).filter(|hook| !hook.is_invalid()).collect())
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in self.0.drain(..) {
            _ = unsafe { UnhookWinEvent(hook) };
        }
        TELL.set(None);
    }
}
