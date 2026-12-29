//! The windows on the desktop, as Windows itself tells about them.
use shiocore::Rect;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, E_ACCESSDENIED, FALSE, HANDLE, HWND, LPARAM, POINT, RECT, TRUE, WAIT_OBJECT_0, WPARAM,
        },
        Graphics::{
            Dwm::{
                DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_NCRENDERING_ENABLED, DWMWINDOWATTRIBUTE,
                DwmGetWindowAttribute,
            },
            Gdi::{ClientToScreen, CreateRectRgn, GetRegionData, GetRgnBox, GetWindowRgn, RGN_ERROR, RGNDATAHEADER},
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_PER_MONITOR_AWARE, GetAwarenessFromDpiAwarenessContext, GetDpiForWindow,
                GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Owned, PWSTR, w},
};

use super::{grown::Own, layout, screens::Screen};

/// Windows lays small windows far outside of every screen. One that comes back still stands there for a moment, although
/// it is not small any more.
const PARKED: i32 = -30_000;
/// So many pieces of a window are told one by one.
const PIECES: usize = 8;
/// So often we go through all windows, until nothing changed meanwhile.
const TRIES: usize = 3;

/// The number of a window. It fits into 32 bits on every Windows, that is a promise of Microsoft.
pub type Id = u32;
/// A place on the desktop.
pub type Point = (i32, i32);
/// How a window stands there: its corner as `Seen::corner`, and the scale as `Seen::drawn_for`. A new scale means a new size.
pub type Stand = (Point, Option<f64>);

/// One window of the desktop. All places are in dots of the desktop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub id: Id,
    pub process: u32,
    pub class: String,
    pub title: String,
    /// The inside, where a game draws.
    pub inside: Rect,
    /// The bar with menus above the inside, as old programs have it.
    pub menu: Option<Rect>,
    /// With its edge and title, but without its shadow. This is what a picture of the window shows.
    pub frame: Rect,
    /// Windows counts an invisible edge as a part of it. So far away from `frame` it begins.
    pub edge: (i32, i32),
    /// The window that it belongs to, or 0.
    pub owner: Id,
    /// It was made small, or is just coming back from that, so nobody sees it.
    pub small: bool,
    /// It was made as big as the screen has room.
    pub wide: bool,
    /// It lies above all ordinary windows.
    pub top: bool,
    /// It never shows up among the open programs.
    pub tool: bool,
    /// The mouse goes through it. Most of these are only shadows.
    pub glass: bool,
    /// It takes no click, for example because it waits for the answer to a question.
    pub deaf: bool,
    /// The one scale of the desktop that its program knows, 1.0 for an old one. None: the program knows how each screen is
    /// set, or all of them are set to what it knows.
    pub knows: Option<f64>,
    /// Where such a program thinks that all of its window begins, in its own dots.
    pub begins: Point,
    /// So Windows makes it bigger. None: it stands here as its program drew it. See `grown.rs`.
    pub own: Option<Own>,
}

impl Seen {
    /// Where the window begins for Windows, with the edge that nobody sees.
    pub fn corner(&self) -> Point {
        self.corner_at((self.frame.x, self.frame.y))
    }
    /// The same, if what one sees of the window began there.
    pub fn corner_at(&self, (x, y): Point) -> Point {
        (x + self.edge.0, y + self.edge.1)
    }
    /// The way back.
    pub fn frame_at(&self, (x, y): Point) -> Point {
        (x - self.edge.0, y - self.edge.1)
    }
    /// All of it, with the edge that nobody sees. There is none at the top.
    pub fn outer(&self) -> Rect {
        let (x, y) = self.corner();
        Rect::new(x, y, self.frame.w - 2 * self.edge.0, self.frame.h - self.edge.0)
    }
    pub fn stand(&self) -> Stand {
        (self.corner(), self.drawn_for())
    }
    /// So many dots of the desktop Windows makes out of one of its own.
    pub fn dot(&self) -> f64 {
        self.own.map_or(1.0, |own| own.times)
    }
    /// The scale of the screen for which Windows draws it. None: its program looks after that itself.
    pub fn drawn_for(&self) -> Option<f64> {
        self.knows.map(|knows| knows * self.dot())
    }
}

pub fn handle(id: Id) -> HWND {
    HWND(id as usize as *mut _)
}
pub fn id(window: HWND) -> Id {
    window.0 as usize as u32
}
pub fn rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn text(read: impl Fn(&mut [u16]) -> i32) -> String {
    let mut place = [0u16; 512];
    let long = read(&mut place).clamp(0, 512) as usize;
    String::from_utf16_lossy(&place[..long])
}

/// One value that the desktop's own drawer knows about a window.
fn asked<T: Default>(window: HWND, what: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut answer = T::default();
    let place = std::ptr::from_mut(&mut answer).cast();
    unsafe { DwmGetWindowAttribute(window, what, place, size_of::<T>() as u32) }.ok().map(|()| answer)
}

fn inside(window: HWND) -> Rect {
    let (mut corner, mut size) = (POINT::default(), RECT::default());
    unsafe {
        _ = GetClientRect(window, &mut size);
        _ = ClientToScreen(window, &mut corner);
    }
    Rect::new(corner.x, corner.y, size.right, size.bottom)
}

/// The bar with menus that Windows draws above the inside.
fn menu(window: HWND, inside: &Rect) -> Option<Rect> {
    let mut about = MENUBARINFO { cbSize: size_of::<MENUBARINFO>() as u32, ..Default::default() };
    unsafe {
        if GetMenu(window).is_invalid() {
            return None;
        }
        GetMenuBarInfo(window, OBJID_MENU, 0, &mut about).ok()?;
    }
    Some(rect(&about.rcBar)).filter(|bar| bar.dots() > 0).map(|bar| bar_above(inside, bar))
}

/// Windows tells the place of the bar wrong when the program is an old one: 5 dots too far to the right and down with WHITE
/// ALBUM2. Its height is right, and it always stands above the inside, with a line of one dot between them.
fn bar_above(inside: &Rect, told: Rect) -> Rect {
    let fits = told.bottom() <= inside.y && told.x <= inside.x && told.right() >= inside.right();
    if fits { told } else { Rect { y: inside.y - told.h - 1, h: told.h, ..*inside } }
}

fn outer(window: HWND) -> Rect {
    let mut outer = RECT::default();
    _ = unsafe { GetWindowRect(window, &mut outer) };
    rect(&outer)
}

/// A window whose program knows only one scale of the desktop.
struct Old {
    knows: f64,
    begins: Point,
    own: Option<Own>,
    menu: Option<Rect>,
}

/// None: it stands on the desktop as its program drew it, and always will.
fn old(window: HWND, real: &Rect, told: Point, screens: &[Screen]) -> Option<Old> {
    unsafe {
        let (how, knows) = (GetWindowDpiAwarenessContext(window), f64::from(GetDpiForWindow(window).max(1)) / 96.0);
        let new = || GetAwarenessFromDpiAwarenessContext(how) == DPI_AWARENESS_PER_MONITOR_AWARE;
        if screens.iter().all(|screen| screen.scale == knows) || new() {
            return None;
        }
        // As long as this thread says that it knows as little as the program, Windows tells it the same.
        let before = SetThreadDpiAwarenessContext(how);
        let (all, inside) = (outer(window), inside(window));
        let menu = menu(window, &inside);
        SetThreadDpiAwarenessContext(before);
        // While the desktop changes, one of the two can still be the old one.
        let fits = |own: i32, real: i32, times: f64| (f64::from(own) * times - f64::from(real)).abs() < 2.0;
        let fits = |times: &f64| fits(all.w, real.w, *times) && fits(all.h, real.h, *times);
        // At the border of two screens it can be drawn for the other one. But a very small window fits to each of them.
        let near = layout::of(screens, real).into_iter().chain(screens);
        let times = near.map(|screen| screen.scale / knows).filter(|times| (0.25..=8.0).contains(times)).find(fits)?;
        let begins = (all.x, all.y);
        if times == 1.0 {
            let menu = menu.map(|menu| Rect { x: menu.x + told.0 - inside.x, y: menu.y + told.1 - inside.y, ..menu });
            return Some(Old { knows, begins, own: None, menu });
        }
        let framed = asked::<BOOL>(window, DWMWA_NCRENDERING_ENABLED).is_some_and(BOOL::as_bool);
        let own = Own::new(times, (real, told), (&all, inside), framed);
        Some(Old { knows, begins, own: Some(own), menu: menu.map(|menu| own.drawn(&menu)) })
    }
}

/// Everything about one window. None: nobody can see it.
pub fn look(window: HWND, screens: &[Screen]) -> Option<Seen> {
    unsafe {
        // A window can be there and still be hidden, for example on another desktop of the player.
        if !IsWindowVisible(window).as_bool() || asked::<u32>(window, DWMWA_CLOAKED).is_some_and(|why| why != 0) {
            return None;
        }
        let outer = outer(window);
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let frame = asked::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).map_or(outer, |frame| rect(&frame));
        let told = inside(window);
        let old = old(window, &outer, (told.x, told.y), screens);
        let own = old.as_ref().and_then(|old| old.own);
        let inside = own.map_or(told, |own| own.drawn(&own.inside));
        let menu = old.as_ref().map_or_else(|| menu(window, &told), |old| old.menu);
        Some(Seen {
            id: id(window),
            process: process_of(id(window)),
            class: text(|to| GetClassNameW(window, to)),
            title: text(|to| GetWindowTextW(window, to)),
            inside,
            menu,
            edge: (outer.x - frame.x, outer.y - frame.y),
            frame,
            owner: GetWindow(window, GW_OWNER).map(id).unwrap_or(0),
            small: IsIconic(window).as_bool() || frame.x < PARKED,
            wide: IsZoomed(window).as_bool(),
            top: style & WS_EX_TOPMOST.0 != 0,
            tool: style & WS_EX_TOOLWINDOW.0 != 0,
            glass: style & WS_EX_TRANSPARENT.0 != 0,
            deaf: GetWindowLongW(window, GWL_STYLE) as u32 & WS_DISABLED.0 != 0,
            knows: old.as_ref().map(|old| old.knows),
            begins: old.map(|old| old.begins).unwrap_or_default(),
            own,
        })
    }
}

/// Goes through all windows from the top one to the lowest, until `each` says that it is enough.
fn each(mut each: impl FnMut(HWND) -> bool) {
    unsafe extern "system" fn one<F: FnMut(HWND) -> bool>(window: HWND, more: LPARAM) -> BOOL {
        // SAFETY: this is the function below, and it is only called while `EnumWindows` runs.
        let each = unsafe { &mut *(more.0 as *mut F) };
        if each(window) { TRUE } else { FALSE }
    }
    fn go<F: FnMut(HWND) -> bool>(each: &mut F) {
        // It also counts as a fault when we stop early.
        _ = unsafe { EnumWindows(Some(one::<F>), LPARAM(std::ptr::from_mut(each) as isize)) };
    }
    go(&mut each);
}

/// All windows that somebody can see, the top one first.
pub fn all(screens: &[Screen]) -> Vec<Seen> {
    let mut found = Vec::new();
    each(|window| {
        found.extend(look(window, screens));
        true
    });
    found
}

/// The same as they really lie on each other, and with those that Windows keeps out of its list: notes in the corner, the
/// display of the volume, the suggestions while somebody types Japanese. Letters that are only half typed stand at the end
/// of its list, although they lie on top.
pub fn as_they_lie(screens: &[Screen]) -> Vec<Seen> {
    let mut listed = Vec::new();
    each(|window| {
        listed.push(window);
        true
    });
    let seen = |window: &&HWND| unsafe { IsWindowVisible(**window) }.as_bool();
    let whole = |row: &Vec<HWND>| listed.iter().filter(seen).all(|window| row.contains(window));
    // The next sign of Windows comes soon, so its own list is good enough for once.
    let row = (0..TRIES).map(|_| row()).find(whole).unwrap_or(listed);
    row.into_iter().filter_map(|window| look(window, screens)).collect()
}

/// All windows one below the other. They can change their order between two steps, and then some are missing.
fn row() -> Vec<HWND> {
    let mut row: Vec<HWND> = Vec::new();
    while let Ok(next) = unsafe { FindWindowExW(None, row.last().copied(), None, None) }
        && !row.contains(&next)
    {
        row.push(next);
    }
    row
}

/// The places where a window really is. Some are as big as the screen, and nearly all of it was cut away.
pub fn pieces(window: &Seen) -> Vec<Rect> {
    let (x, y) = window.corner();
    let place =
        |piece: RECT| Rect::new(x + piece.left, y + piece.top, piece.right - piece.left, piece.bottom - piece.top);
    left_of(handle(window.id)).map_or_else(|| vec![window.frame], |left| left.into_iter().map(place).collect())
}

/// What is left of a window, counted from its corner. When these are too many pieces, it is the place around all of them.
/// None: nothing was cut away.
fn left_of(window: HWND) -> Option<Vec<RECT>> {
    /// As Windows writes it.
    #[repr(C)]
    #[derive(Default)]
    struct Left {
        head: RGNDATAHEADER,
        pieces: [RECT; PIECES],
    }
    let (mut left, mut around) = (Left::default(), RECT::default());
    unsafe {
        let region = Owned::new(CreateRectRgn(0, 0, 0, 0));
        if GetWindowRgn(window, *region) == RGN_ERROR {
            return None;
        }
        if GetRegionData(*region, size_of::<Left>() as u32, Some(std::ptr::from_mut(&mut left).cast())) > 0 {
            return Some(left.pieces.into_iter().take(left.head.nCount as usize).collect());
        }
        (GetRgnBox(*region, &mut around) != RGN_ERROR).then(|| vec![around])
    }
}

/// The window that hears a click there.
pub fn at((x, y): (i32, i32)) -> Id {
    id(unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) })
}

/// The file of a program. None: Windows does not tell us, for example because it is an administrator.
pub fn file_of(process: u32) -> Option<String> {
    unsafe {
        let open = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let (mut place, mut long) = ([0u16; 1024], 1024u32);
        let done = QueryFullProcessImageNameW(open, PROCESS_NAME_WIN32, PWSTR(place.as_mut_ptr()), &mut long);
        _ = CloseHandle(open);
        done.ok().map(|()| String::from_utf16_lossy(&place[..long as usize]))
    }
}

/// A program that runs. As long as somebody has this, Windows gives its number to no other one.
pub struct Process(HANDLE);

impl Process {
    /// None: Windows does not let us look at it.
    pub fn open(number: u32) -> Option<Self> {
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, number) }.ok().map(Self)
    }
    pub fn is_over(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        _ = unsafe { CloseHandle(self.0) };
    }
}

/// The process of a window, or 0 if it is gone.
pub fn process_of(window: Id) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(handle(window), Some(&mut process)) };
    process
}

/// A program of an administrator hears nothing from ordinary ones. This message means nothing to anybody, so it does no
/// harm where it arrives.
pub fn is_out_of_reach(window: Id) -> bool {
    let sent = unsafe {
        let nothing = RegisterWindowMessageW(w!("ShioCore: can you hear this?"));
        PostMessageW(Some(handle(window)), nothing, WPARAM(0), LPARAM(0))
    };
    sent.is_err_and(|e| e.code() == E_ACCESSDENIED)
}

/// The window that has the keyboard.
pub fn front() -> Id {
    id(unsafe { GetForegroundWindow() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_bar_stands_right_above_the_inside() {
        // Told by Windows for the test game, and for WHITE ALBUM2.
        let (right, wrong) = (Rect::new(108, 91, 1280, 19), Rect::new(325, 151, 1280, 19));
        assert_eq!(bar_above(&Rect::new(108, 111, 1280, 720), right), right);
        assert_eq!(bar_above(&Rect::new(320, 166, 1280, 720), wrong), Rect::new(320, 146, 1280, 19));
    }
}
