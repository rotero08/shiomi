//! The pointer that the player sees while the real one stays in the game's own window. It is a small window of its own:
//! when only the mouse moves, nothing of the big picture has to be drawn again.
use std::ptr;

use anyhow::{Context, Result, ensure};
use shiocore::{Pointer as Wanted, PointerSize};
use shiocore_engine::{
    dots::{Dots, to_shared},
    say,
};
use windows::Win32::{
    Foundation::{COLORREF, HWND, POINT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

use super::surface::make_window;

/// No honest pointer is bigger.
const BIGGEST: i32 = 512;

pub struct Pointer {
    window: HWND,
    /// The pointer of the game, by its number, and what it looks like. None: nobody can read it.
    game: Option<(isize, Option<Dots>)>,
    /// What the window shows now: the number, and how many times bigger.
    worn: Option<(isize, f64, bool)>,
    /// From the corner of the window to the dot that points.
    hot: (i32, i32),
    at: (i32, i32),
    shown: bool,
}

/// What Windows says about its pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub number: isize,
    /// A program hides it. That we do so too does not count here.
    pub hidden: bool,
}

pub fn now() -> Now {
    let mut about = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // Without an answer it looks as before.
    let known = unsafe { GetCursorInfo(&mut about) }.is_ok();
    Now { number: about.hCursor.0 as isize, hidden: known && about.flags.0 & CURSOR_SHOWING.0 == 0 }
}

impl Pointer {
    pub fn new() -> Result<Self> {
        Ok(Self { window: make_window(None)?, game: None, worn: None, hot: (0, 0), at: (0, 0), shown: false })
    }

    /// `times`: how many times bigger the game's picture is.
    pub fn wear(&mut self, number: isize, wanted: &Wanted, times: f64) {
        let times = match wanted.size {
            PointerSize::Desktop => 1.0,
            PointerSize::Picture => times,
            PointerSize::Times(times) => f64::from(times),
        };
        let times = times.clamp(0.25, 8.0);
        if self.worn == Some((number, times, wanted.smooth)) {
            return;
        }
        if self.game.as_ref().is_none_or(|(known, _)| *known != number) {
            let dots = read(HCURSOR(number as *mut _));
            self.game = Some((number, dots.map_err(|e| say!("a pointer that nobody can read: {e:#}")).ok()));
        }
        self.worn = Some((number, times, wanted.smooth));
        // One that nobody can read is still better as an arrow than as nothing.
        let arrow = || read(unsafe { LoadCursorW(None, IDC_ARROW) }.ok()?).ok();
        let Some(dots) = self.game.as_ref().and_then(|(_, dots)| dots.clone()).or_else(arrow) else { return };
        let long = |dots: i32| ((f64::from(dots) * times).round() as i32).clamp(1, BIGGEST * 2);
        let size = (long(dots.w), long(dots.h));
        // The dot that points is the middle of a bigger dot now.
        let hot = |at: i32| ((f64::from(at) + 0.5) * times) as i32;
        self.hot = (hot(dots.hot.0), hot(dots.hot.1));
        if let Err(e) = self.draw(size, &dots.scaled(size, wanted.smooth)) {
            say!("the pointer: {e:#}");
        }
    }

    fn corner(&self) -> POINT {
        POINT { x: self.at.0 - self.hot.0, y: self.at.1 - self.hot.1 }
    }

    fn draw(&self, (w, h): (i32, i32), dots: &[[u8; 4]]) -> Result<()> {
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let about = plain(w, h);
            let mut place = ptr::null_mut();
            let picture = CreateDIBSection(Some(memory), &about, DIB_RGB_COLORS, &mut place, None, 0);
            let done = picture.context("no room").and_then(|picture| {
                // SAFETY: it has room for exactly so many dots.
                ptr::copy_nonoverlapping(dots.as_ptr(), place.cast(), (w * h) as usize);
                let old = SelectObject(memory, picture.into());
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                };
                let (to, size, from) = (self.corner(), SIZE { cx: w, cy: h }, POINT::default());
                let done = UpdateLayeredWindow(
                    self.window,
                    Some(screen),
                    Some(&to),
                    Some(&size),
                    Some(memory),
                    Some(&from),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(memory, old);
                _ = DeleteObject(picture.into());
                Ok(done?)
            });
            _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            done
        }
    }

    /// Where the player points.
    pub fn stand(&mut self, at: (i32, i32)) {
        if self.at == at {
            return;
        }
        self.at = at;
        if self.shown {
            let (to, quiet) = (self.corner(), SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            _ = unsafe { SetWindowPos(self.window, None, to.x, to.y, 0, 0, quiet | SWP_NOSENDCHANGING) };
        }
    }

    /// Shows it above everything, or hides it.
    pub fn show(&mut self, shown: bool) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if shown { self.rise() } else { _ = unsafe { ShowWindow(self.window, SW_HIDE) } }
    }
    /// Our picture may lie above it now.
    pub fn rise(&self) {
        if self.shown {
            let (to, quiet) = (self.corner(), SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
            _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), to.x, to.y, 0, 0, quiet) };
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        _ = unsafe { DestroyWindow(self.window) };
    }
}

/// Dots of four bytes, the top row first.
fn plain(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn read(cursor: HCURSOR) -> Result<Dots> {
    let mut about = ICONINFO::default();
    unsafe { GetIconInfo(cursor.into(), &mut about) }?;
    let done = picture(&about);
    unsafe {
        _ = DeleteObject(about.hbmMask.into());
        _ = DeleteObject(about.hbmColor.into());
    }
    done
}

fn picture(about: &ICONINFO) -> Result<Dots> {
    let (w, h, mask) = bits(about.hbmMask)?;
    let hot = (about.xHotspot as i32, about.yHotspot as i32);
    if about.hbmColor.is_invalid() {
        // Two pictures in black and white, one below the other.
        let (what, colour) = mask.split_at(mask.len() / 2);
        let dots = what.iter().zip(colour).map(|(what, colour)| two_colours(what[0] > 0, colour[0] > 0)).collect();
        return Ok(Dots { w, h: h / 2, hot, dots: outlined(dots, w) });
    }
    let (wide, high, colours) = bits(about.hbmColor)?;
    ensure!((wide, high) == (w, h), "a pointer with two sizes");
    let see_through = colours.iter().any(|dot| dot[3] > 0);
    let dots = colours.iter().zip(&mask).map(|(&[b, g, r, a], mask)| match (see_through, mask[0] > 0) {
        (true, _) => Some([r, g, b, a]),
        (false, false) => Some([r, g, b, 255]),
        // A dot that turns the colours below it around. Black is as if it was not there.
        (false, true) if [r, g, b] == [0; 3] => Some([0; 4]),
        (false, true) => None,
    });
    Ok(Dots { w, h, hot, dots: outlined(dots.collect(), w) })
}

/// None: the dot turns the colours below it around.
fn two_colours(clear: bool, white: bool) -> Option<[u8; 4]> {
    match (clear, white) {
        (false, false) => Some([0, 0, 0, 255]),
        (false, true) => Some([255; 4]),
        (true, false) => Some([0; 4]),
        (true, true) => None,
    }
}

/// Our small window can't turn colours around. So such dots get black, with a white line around them that can be seen on
/// dark pictures. The thin line for text looks like that.
fn outlined(dots: Vec<Option<[u8; 4]>>, w: i32) -> Vec<[u8; 4]> {
    let turns = |x: i32, y: i32| {
        let inside = x >= 0 && x < w && y >= 0;
        inside && dots.get((y * w + x) as usize).is_some_and(Option::is_none)
    };
    let one = |(n, dot): (usize, &Option<[u8; 4]>)| {
        let (x, y) = (n as i32 % w.max(1), n as i32 / w.max(1));
        let beside = || (-1..=1).any(|down| (-1..=1).any(|across| turns(x + across, y + down)));
        match dot {
            None => to_shared([0, 0, 0, 255]),
            Some([_, _, _, 0]) if beside() => to_shared([255, 255, 255, 200]),
            Some(dot) => to_shared(*dot),
        }
    };
    dots.iter().enumerate().map(one).collect()
}

/// The dots of a picture of Windows: blue, green, red and how solid each one is.
fn bits(picture: HBITMAP) -> Result<(i32, i32, Vec<[u8; 4]>)> {
    let mut about = BITMAP::default();
    let place = ptr::from_mut(&mut about).cast();
    let read = unsafe { GetObjectW(picture.into(), size_of::<BITMAP>() as i32, Some(place)) };
    let (w, h) = (about.bmWidth, about.bmHeight.abs());
    ensure!(read > 0 && w > 0 && h > 0 && w <= BIGGEST && h <= BIGGEST * 2, "a pointer of {w}x{h} dots");
    let mut dots = vec![[0; 4]; (w * h) as usize];
    let rows = unsafe {
        let screen = GetDC(None);
        let to = Some(dots.as_mut_ptr().cast());
        let rows = GetDIBits(screen, picture, 0, h as u32, to, &mut plain(w, h), DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        rows
    };
    ensure!(rows == h, "only {rows} rows of {h}");
    Ok((w, h, dots))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_for_text_gets_a_white_edge() {
        let clear = Some([0; 4]);
        let line = [clear, clear, clear, clear, clear, clear, None, clear, clear, clear];
        let dots = outlined(line.to_vec(), 5);
        assert_eq!(dots[6], [0, 0, 0, 255]);
        assert_eq!((dots[0], dots[1], dots[2]), ([200; 4], [200; 4], [200; 4]));
        assert_eq!((dots[3], dots[8]), ([0; 4], [0; 4]));
        assert_eq!(two_colours(true, true), None);
        assert_eq!(two_colours(false, true), Some([255; 4]));
    }
}
