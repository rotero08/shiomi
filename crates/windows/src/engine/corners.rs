//! Windows 11 makes the corners of every window round, and in the picture of a window they are missing. As long as we show
//! it big, a window of the game has square ones.
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};

use super::seen::{self, Id};

#[derive(Default)]
pub struct Corners(Vec<Id>);

impl Corners {
    /// From now on these have square corners, and all others have their own again.
    pub fn square(&mut self, windows: Vec<Id>) {
        for old in self.0.iter().filter(|old| !windows.contains(old)) {
            ask(*old, DWMWCP_DEFAULT);
        }
        for new in windows.iter().filter(|new| !self.0.contains(new)) {
            ask(*new, DWMWCP_DONOTROUND);
        }
        self.0 = windows;
    }
}

impl Drop for Corners {
    fn drop(&mut self) {
        self.square(Vec::new());
    }
}

/// Windows 10 does not know this. There all corners are square.
fn ask(window: Id, how: DWM_WINDOW_CORNER_PREFERENCE) {
    let (how, long) = (&raw const how, size_of_val(&how) as u32);
    _ = unsafe { DwmSetWindowAttribute(seen::handle(window), DWMWA_WINDOW_CORNER_PREFERENCE, how.cast(), long) };
}
