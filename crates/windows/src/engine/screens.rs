//! The screens of the desktop.
use shiocore::{Monitor, Rect};
use shiocore_filters::text;
use windows::{
    Win32::{
        Foundation::{LPARAM, RECT, TRUE},
        Graphics::Gdi::*,
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    },
    core::{BOOL, PCWSTR},
};

use super::seen::rect;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub about: Monitor,
    pub place: Rect,
    /// What the taskbar leaves free.
    pub room: Rect,
    /// Dots for one dot of the desktop: 1.5 when it is set to 150 %.
    pub scale: f64,
}

pub fn all() -> Vec<Screen> {
    unsafe extern "system" fn one(screen: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        // SAFETY: this is the list below, and it is only used while `EnumDisplayMonitors` runs.
        let all = unsafe { &mut *(all.0 as *mut Vec<Screen>) };
        all.extend(look(screen));
        TRUE
    }
    let mut all: Vec<Screen> = Vec::new();
    _ = unsafe { EnumDisplayMonitors(None, None, Some(one), LPARAM(std::ptr::from_mut(&mut all) as isize)) };
    all
}

fn look(screen: HMONITOR) -> Option<Screen> {
    let mut about = MONITORINFOEXW::default();
    about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(screen, (&raw mut about).cast()) }.ok().ok()?;
    let (mut across, mut down) = (96, 96);
    _ = unsafe { GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut across, &mut down) };
    let place = rect(&about.monitorInfo.rcMonitor);
    let name = PCWSTR(about.szDevice.as_ptr());
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let known = unsafe { EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode) }.as_bool();
    // 0 and 1 mean "what the hardware does by itself".
    let rate = Some(f64::from(mode.dmDisplayFrequency)).filter(|rate| known && *rate > 1.0).unwrap_or(60.0);
    let about = Monitor { name: text(&about.szDevice), about: model(name), w: place.w, h: place.h, rate };
    Some(Screen { about, place, room: room(screen), scale: f64::from(across.max(96)) / 96.0 })
}

fn room(screen: HMONITOR) -> Rect {
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    _ = unsafe { GetMonitorInfoW(screen, &mut about) };
    rect(&about.rcWork)
}

/// What stands on the screen's case, more or less.
fn model(name: PCWSTR) -> String {
    let mut about = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let known = unsafe { EnumDisplayDevicesW(name, 0, &mut about, 0) }.as_bool();
    if known { text(&about.DeviceString) } else { String::new() }
}
