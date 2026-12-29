//! Small favours from Windows: messages, and starting with the computer.
use std::env;

use anyhow::{Context, Result};
use gpui::{App, Rgba, SystemNotification, Window};
use shiomi_look::Paint;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM},
        Graphics::Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
        },
        System::Registry::{
            HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, PostMessageW, WM_NCACTIVATE},
    },
    core::{PCWSTR, w},
};

use super::over;
use crate::paths::Paths;

/// Windows holds messages back by itself while something fills the screen, and lets no program ask for more than that.
pub fn can_be_quiet() -> bool {
    false
}

/// A message on the desktop, for what happens while nobody looks at our window.
pub fn notify(title: &str, text: &str, cx: &App) {
    cx.show_system_notification(SystemNotification {
        // A new one takes the place of the last one.
        tag: "shiomi".into(),
        title: title.to_owned().into(),
        body: text.to_owned().into(),
        actions: Vec::new(),
    });
}

/// Windows draws the title bar in its own colours. Ours looks like the rest of the window.
pub fn colour_title(window: &Window, paint: &Paint) {
    let Some(handle) = over::handle(window) else { return };
    let set = |what: DWMWINDOWATTRIBUTE, value: u32| unsafe {
        DwmSetWindowAttribute(handle, what, std::ptr::from_ref(&value).cast(), 4)
    };
    let Rgba { r, g, b, .. } = paint.pane.into();
    let [r, g, b] = [r, g, b].map(|part| (part * 255.0).round() as u32);
    _ = set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!paint.light));
    if set(DWMWA_CAPTION_COLOR, r | g << 8 | b << 16).is_ok() {
        return;
    }
    // Windows 10 only knows dark and light, and it keeps the old bar on the screen until the window comes to the front or
    // leaves it. So it hears that both have happened. Posted, because we are in the middle of drawing the window.
    let front = unsafe { GetForegroundWindow() } == handle;
    for active in [!front, front] {
        _ = unsafe { PostMessageW(Some(handle), WM_NCACTIVATE, WPARAM(active.into()), LPARAM(0)) };
    }
}

/// See `can_be_quiet`.
pub struct Quiet;
impl Quiet {
    pub fn new() -> Self {
        Self
    }
}

/// Windows starts what stands in this list when the person logs in.
const LIST: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Here Windows remembers what of that the person has switched off in its own settings.
const MARKS: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("Shiomi");

pub fn starts_at_login(_: &Paths) -> bool {
    // The first number is odd when it is switched off.
    let off = written(MARKS, RRF_RT_REG_BINARY).is_some_and(|mark| mark.first().is_some_and(|first| first & 1 == 1));
    written(LIST, RRF_RT_REG_SZ).is_some() && !off
}

/// Starts Shiomi without its window when the person logs in, or no longer.
pub fn start_at_login(_: &Paths, wanted: bool) -> Result<()> {
    // The newest choice of the person counts, also when the other one was made in the settings of Windows.
    remove(MARKS)?;
    if wanted { write(&line()?) } else { remove(LIST) }
}

/// The folder with our programs can lie somewhere else now. Windows would start nothing then, without a word.
pub fn follow_folder() -> Result<()> {
    let line = line()?;
    match written(LIST, RRF_RT_REG_SZ) {
        Some(old) if old != line => write(&line),
        _ => Ok(()),
    }
}

/// How Windows shall start us, with the zero at its end.
fn line() -> Result<Vec<u16>> {
    let program = env::current_exe().context("our own program")?;
    Ok(format!("\"{}\" --hidden\0", program.display()).encode_utf16().collect())
}

/// What stands beside our name.
fn written(list: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u16>> {
    // Windows starts nothing with a line of more than 260 letters.
    let mut found = vec![0u16; 1024];
    let mut size = size_of_val(found.as_slice()) as u32;
    let into = Some(found.as_mut_ptr().cast());
    let done = unsafe { RegGetValueW(HKEY_CURRENT_USER, list, NAME, kind, None, into, Some(&mut size)) };
    done.ok().ok()?;
    found.truncate(size as usize / 2);
    Some(found)
}

fn write(line: &[u16]) -> Result<()> {
    let size = size_of_val(line) as u32;
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, LIST, NAME, REG_SZ.0, Some(line.as_ptr().cast()), size) };
    done.ok().context("the list of Windows")
}

fn remove(list: PCWSTR) -> Result<()> {
    let gone = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, list, NAME) };
    // Neither the value nor the whole list has to be there.
    if gone == ERROR_FILE_NOT_FOUND { Ok(()) } else { gone.ok().context("the list of Windows") }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Registry::REG_BINARY;

    use super::*;

    #[test]
    fn it_comes_and_goes() {
        let paths = super::super::places::ours().unwrap();
        // The person's own choice comes back.
        let before = starts_at_login(&paths);
        for wanted in [true, false, false] {
            start_at_login(&paths, wanted).unwrap();
            assert_eq!(starts_at_login(&paths), wanted);
        }
        // Nobody wanted it, so nothing is written.
        follow_folder().unwrap();
        assert!(!starts_at_login(&paths));
        // The folder was somewhere else at the last start.
        write(&"\"C:\\old\\shiomi.exe\" --hidden\0".encode_utf16().collect::<Vec<_>>()).unwrap();
        follow_folder().unwrap();
        assert_eq!(written(LIST, RRF_RT_REG_SZ), Some(line().unwrap()));
        // Switched off in the settings of Windows. It stays off until the person wants it here again.
        let off = [3u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        let set = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, MARKS, NAME, REG_BINARY.0, Some(off.as_ptr().cast()), off.len() as u32)
        };
        set.ok().unwrap();
        follow_folder().unwrap();
        assert!(!starts_at_login(&paths));
        for wanted in [true, before] {
            start_at_login(&paths, wanted).unwrap();
            assert_eq!(starts_at_login(&paths), wanted);
        }
    }
}
