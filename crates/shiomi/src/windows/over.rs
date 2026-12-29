//! The window over a game. It is as big as the screen, but only the marked parts of it exist for Windows: nothing else of
//! it is drawn, and nothing else takes the mouse.
use std::{cell::RefCell, rc::Rc};

use crate::bar::marks;
use gpui::{App, Bounds, Pixels, Window, WindowKind, bounds, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shiocore::View;
use uuid::Uuid;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, RGN_OR, SetWindowRgn},
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub fn kind() -> WindowKind {
    WindowKind::PopUp
}

/// How the screen with this name is called in GPUI.
pub fn screen(name: &str) -> Uuid {
    let mut letters: Vec<u16> = name.encode_utf16().collect();
    // GPUI counts all 32 places that Windows has for a name.
    letters.resize(32, 0);
    let bytes: Vec<u8> = letters.iter().flat_map(|letter| letter.to_be_bytes()).collect();
    Uuid::new_v5(&Uuid::NAMESPACE_DNS, &bytes)
}

/// Where a window has to be that covers this screen. Here all screens lie beside each other in one big plane.
pub fn covers(screen: Bounds<Pixels>, _: Option<&str>) -> Bounds<Pixels> {
    screen
}

/// Where the game's picture stands in our window. The engine counts the dots of the screen.
pub fn picture(view: &View, window: &Window) -> Bounds<Pixels> {
    let one = |dots: i32| px(dots as f32 / window.scale_factor());
    let place = view.place;
    bounds(point(one(place.x), one(place.y)), size(one(place.w), one(place.h)))
}

pub fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// For a new window: until something is drawn, nothing of it is there. The keyboard always stays with the game.
pub fn begin(window: &Window, _: Option<&str>) {
    let Some(handle) = handle(window) else { return };
    unsafe {
        let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        SetWindowLongPtrW(handle, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        _ = SetWindowSubclass(handle, Some(stay_behind), 1, 0);
        SetWindowRgn(handle, Some(CreateRectRgn(0, 0, 0, 0)), false);
    }
    let_through(handle, true);
}

/// GPUI brings a window to the front that is clicked. Then the game would lose the keyboard.
unsafe extern "system" fn stay_behind(
    window: HWND,
    message: u32,
    word: WPARAM,
    more: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    unsafe { DefSubclassProc(window, message, word, more) }
}

/// A click beside an open menu can be ours, so that the game does not hear it.
pub fn can_catch_all() -> bool {
    true
}

/// While there is nothing to click on, the mouse goes through all of it.
fn let_through(handle: HWND, all: bool) {
    let through = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize;
    unsafe {
        let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        let wanted = if all { style | through } else { style & !through };
        if wanted != style {
            SetWindowLongPtrW(handle, GWL_EXSTYLE, wanted);
        }
    }
}

/// The marked parts of our window.
#[derive(Clone, Default)]
pub struct Shape(Rc<RefCell<Option<Pieces>>>);
/// Where something is drawn, and whether clicks are heard there.
type Pieces = (Vec<[i32; 4]>, bool);

impl Shape {
    /// Windows draws a window also while no part of it is there.
    pub fn wake(&self, _: &Window) {}

    /// `clicks`: where clicks are for us. `only_seen`: where else something of us is drawn.
    pub fn set(&self, window: &Window, _: &App, clicks: &[Bounds<Pixels>], only_seen: &[Bounds<Pixels>]) {
        let new = (marks(window, clicks, only_seen, true), clicks.is_empty());
        let mut told = self.0.borrow_mut();
        if told.as_ref() == Some(&new) {
            return;
        }
        if let Some(handle) = handle(window) {
            mark(handle, &new.0);
            let_through(handle, new.1);
        }
        *told = Some(new);
    }
}

fn mark(handle: HWND, parts: &[[i32; 4]]) {
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for [left, top, right, bottom] in parts {
            let part = CreateRectRgn(*left, *top, *right, *bottom);
            CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
            _ = DeleteObject(HGDIOBJ(part.0));
        }
        // From now on it belongs to Windows.
        SetWindowRgn(handle, Some(all), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_filled_up() {
        assert_eq!(screen(r"\\.\DISPLAY1"), screen("\\\\.\\DISPLAY1\0\0"));
        assert_ne!(screen(r"\\.\DISPLAY1"), screen(r"\\.\DISPLAY2"));
    }
}
