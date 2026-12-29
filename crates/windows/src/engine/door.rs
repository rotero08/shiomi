//! Brings the game to the front when Windows says no. As long as the Start menu, the search, the volume or a message of
//! Windows itself is open, no program may do that, and a click that only our hook has heard closes none of them. But a
//! real click always counts. So a small window of ours, that nobody can see, comes under the pointer and gets one. Then
//! it is in front itself, and the one in front may give that place to another window.
use std::{cell::Cell, ptr::null_mut};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

use super::{mouse, seen};

const NAME: PCWSTR = w!("ShioCore door");
/// So big that a quick pointer is still over it when the click comes.
const SIZE: i32 = 64;

thread_local! {
    /// The window that shall come to the front.
    static NEXT: Cell<HWND> = const { Cell::new(HWND(null_mut())) };
}

pub struct Door(HWND);

unsafe extern "system" fn heard(window: HWND, what: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    match what {
        // For left-handed people it is the other button.
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => _ = unsafe { SetForegroundWindow(NEXT.get()) },
        // Not earlier: if the window in front goes away, Windows itself chooses the next one.
        WM_LBUTTONUP | WM_RBUTTONUP => _ = unsafe { ShowWindow(window, SW_HIDE) },
        // Nobody but the engine closes it.
        WM_CLOSE => {}
        _ => return unsafe { DefWindowProcW(window, what, a, b) },
    }
    LRESULT(0)
}

impl Door {
    pub fn new() -> Result<Self> {
        unsafe {
            let program: HINSTANCE = GetModuleHandleW(None)?.into();
            let class =
                WNDCLASSW { lpfnWndProc: Some(heard), hInstance: program, lpszClassName: NAME, ..Default::default() };
            // The second time it is there already, and that is fine.
            RegisterClassW(&class);
            let kind = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let window = CreateWindowExW(kind, NAME, NAME, WS_POPUP, 0, 0, SIZE, SIZE, None, None, Some(program), None);
            let window = window.context("no window")?;
            // As little as possible. With nothing at all clicks would fall through it.
            SetLayeredWindowAttributes(window, Default::default(), 1, LWA_ALPHA)?;
            Ok(Self(window))
        }
    }

    /// False: something else lies under the pointer, and that must not be clicked. After `true` it has to be closed soon,
    /// in case that the click never comes.
    pub fn knock(&self, next: HWND) -> bool {
        NEXT.set(next);
        let at = mouse::position();
        let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let (x, y) = (at.0 - SIZE / 2, at.1 - SIZE / 2);
        let stands = unsafe { SetWindowPos(self.0, Some(HWND_TOPMOST), x, y, SIZE, SIZE, how) }.is_ok();
        let free = stands && seen::at(at) == seen::id(self.0);
        if free {
            mouse::knock()
        } else {
            self.close()
        }
        free
    }

    pub fn close(&self) {
        _ = unsafe { ShowWindow(self.0, SW_HIDE) };
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        _ = unsafe { DestroyWindow(self.0) };
    }
}
