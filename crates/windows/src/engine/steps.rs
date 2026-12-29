//! A mouse makes steps, and Windows adds them to the place of the real pointer. A tablet or a remote desktop says places
//! of the screen instead, near the pointer that the player sees. The hook only hears where the pointer would go, so some
//! movements could be meant both ways.
//!
//! Windows knows more, but it only says so to a program that wants to hear every movement a second time, and that costs a
//! little each time. So we listen to that only for a moment, after a movement that raises a doubt.
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{Input::*, WindowsAndMessaging::*},
    },
    core::w,
};

use super::seen::Point;

/// Only a very quick mouse makes such a step at once.
const JUMP: i32 = 150;
/// So long we listen after the last doubt.
const LISTENS: Duration = Duration::from_secs(1);
/// If Windows says nothing for so long, the guess counts.
const SILENT: Duration = Duration::from_millis(50);
/// `MOUSE_MOVE_ABSOLUTE` of Windows: the numbers are a place.
const PLACE: u16 = 1;
/// How Windows calls a mouse among all devices: "generic desktop", "mouse".
const MOUSE: (u16, u16) = (1, 2);

pub struct Steps {
    /// The movements are places of the screen, and not steps.
    pub places: bool,
    /// Where the last movement wanted to go.
    pub last: Point,
    /// The first and the last movement of this time that raised a doubt. As long as it is there, we listen.
    doubt: Option<(Instant, Instant)>,
    /// Windows has answered since then.
    told: bool,
    /// Gets the messages. It is made with the first doubt.
    window: HWND,
}

impl Steps {
    pub fn new() -> Self {
        // Who sits at another computer sends places from the start.
        let places = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
        Self { places, last: (0, 0), doubt: None, told: false, window: HWND::default() }
    }

    /// Is `to` a place of the screen? Otherwise it is a step from the `real` pointer. `last`: where the movement before
    /// this one wanted to go. `at`: the pointer that the player sees.
    pub fn are_places(&mut self, now: Instant, to: Point, last: Point, real: Point, at: Point) -> bool {
        if self.doubt.is_some_and(|(_, last)| now - last > LISTENS) {
            (self.doubt, self.told) = (None, false);
            _ = self.listen(false);
        }
        let seems = seem_places(self.places, to, last, real, at);
        if seems == self.places {
            return self.places;
        }
        if self.doubt.is_none() {
            _ = self.listen(true);
        }
        let first = self.doubt.map_or(now, |(first, _)| first);
        self.doubt = Some((first, now));
        // What looks like a step is one almost always. But a very quick mouse can look like a tablet.
        if !self.told && (!seems || now - first > SILENT) {
            self.places = seems;
        }
        self.places
    }

    fn listen(&mut self, on: bool) -> Result<()> {
        if self.window.is_invalid() {
            let none = Default::default();
            let window = unsafe {
                CreateWindowExW(
                    none,
                    w!("STATIC"),
                    None,
                    Default::default(),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    None,
                    None,
                )
            };
            self.window = window.context("a window for messages")?;
        }
        let (how, to) = if on { (RIDEV_INPUTSINK, self.window) } else { (RIDEV_REMOVE, HWND::default()) };
        let mouse = RAWINPUTDEVICE { usUsagePage: MOUSE.0, usUsage: MOUSE.1, dwFlags: how, hwndTarget: to };
        unsafe { RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) }.context("raw input")
    }

    /// The answer of Windows, for each movement while we listen.
    pub fn told(&mut self, message: &MSG) {
        let mut raw = RAWINPUT::default();
        let (head, mut long) = (size_of::<RAWINPUTHEADER>() as u32, size_of::<RAWINPUT>() as u32);
        let (input, to) = (HRAWINPUT(message.lParam.0 as *mut _), Some((&raw mut raw).cast()));
        let got = unsafe { GetRawInputData(input, RID_INPUT, to, &mut long, head) };
        if self.doubt.is_none() || got == 0 || got == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
            return;
        }
        // SAFETY: the head says that it is a mouse.
        let mouse = unsafe { raw.data.mouse };
        let places = mouse.usFlags.0 & PLACE != 0;
        // A button and the wheel come without a movement.
        if places || (mouse.lLastX, mouse.lLastY) != (0, 0) {
            (self.places, self.told) = (places, true);
        }
    }
}

/// A guess. `before`: what it was until now, for when both are possible.
fn seem_places(before: bool, to: Point, last: Point, real: Point, at: Point) -> bool {
    let far = |a: Point, b: Point| (a.0 - b.0).abs().max((a.1 - b.1).abs());
    let (step, away) = (far(to, real), far(to, at));
    if step > JUMP && away.min(far(to, last)) * 4 < step {
        true
    } else if away > 8 && step * 4 < away {
        false
    } else {
        before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Point = (1500, 800);
    const REAL: Point = (1100, 640);

    #[test]
    fn a_tablet_says_places_and_a_mouse_makes_steps() {
        assert!(!seem_places(false, (1103, 641), (1102, 640), REAL, AT));
        assert!(!seem_places(false, (1220, 700), (1102, 640), REAL, AT), "a very quick mouse");
        assert!(seem_places(false, (1502, 799), (1490, 790), REAL, AT));
        // The first time a pen comes anywhere. From then on it is near the place where it was.
        assert!(seem_places(false, (300, 200), (302, 204), REAL, AT));
        assert!(!seem_places(true, (1101, 640), (1500, 800), REAL, AT), "the mouse again");
        // Both pointers are almost at the same place.
        assert!(seem_places(true, (504, 300), (502, 300), (500, 300), (503, 300)));
        assert!(!seem_places(false, (504, 300), (502, 300), (500, 300), (503, 300)));
    }

    fn steps(places: bool, told: bool, doubt: Instant) -> Steps {
        Steps { places, told, doubt: Some((doubt, doubt)), last: (0, 0), window: HWND::default() }
    }

    #[test]
    fn a_doubt_waits_for_what_windows_says() {
        let now = Instant::now();
        // A mouse that is so quick that its step ends near the pointer that the player sees.
        let mut mouse = steps(false, false, now);
        assert!(!mouse.are_places(now, (1480, 790), (1300, 700), REAL, AT));
        mouse.told = true;
        assert!(!mouse.are_places(now + SILENT * 2, (1480, 790), (1300, 700), REAL, AT), "Windows said that it is one");
        // Nobody answers.
        let mut tablet = steps(false, false, now);
        assert!(tablet.are_places(now + SILENT * 2, (1480, 790), (1490, 795), REAL, AT));
        // The other way round it goes at once.
        assert!(!steps(true, false, now).are_places(now, (1101, 640), AT, REAL, AT));
    }
}
