//! Where the player types. Windows shows its suggestions right below the line of text of the real window, and that window
//! lies hidden below our picture. So it goes to the place where its line ends exactly where the big line ends.
use shiocore::Rect;
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{GUI_INMOVESIZE, GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId},
};

use super::{
    family::Family,
    grown::grown,
    layout::{self, Cover},
    screens::Screen,
    seen::{self, Id, Point, Seen},
};

// All of these were measured in Windows 11, in dots of a desktop with 100 %.
/// So high is the window with the suggestions while the letters are not finished. When the line is so near to the lower edge
/// of the screen that it does not fit there, Windows puts it above the line.
const LIST: f64 = 263.0;
/// So much of it is empty at its top and at its bottom. What one sees begins exactly where the line ends.
const EMPTY: f64 = 18.0;
/// It begins so far before the letters.
const BEFORE: f64 = 34.0;
/// No list is wider or higher. The keyboard on the screen, which has the same kind of window, is.
const BIGGEST: f64 = 700.0;

/// So far to the side they may stand. Otherwise the window would have to move with every letter.
const ASIDE: f64 = 40.0;
/// Suggestions of other programs than Windows begin so near to the line.
const NEAR: f64 = 60.0;
/// An old window cannot stand at every dot. So much too high or too low is good enough.
const DOWN: i32 = 2;
/// The height of a line as long as nobody knows it, and what it can be.
const HIGH: f64 = 24.0;
const LINES: [f64; 2] = [6.0, 80.0];

/// A line of text that the player writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The window that has the keyboard.
    pub window: Id,
    pub place: Rect,
    /// Where that window begins, and where it began when the suggestions came to their place.
    corner: Point,
    then: Point,
    /// All of the window with the suggestions. None: nobody sees it.
    list: Option<Rect>,
}

/// Letters that are not finished yet stand in a small window of their own, above the text of the game.
pub fn is_letters(piece: &Seen) -> bool {
    piece.class == "MSCTFIME Composition"
}

/// Windows shows its suggestions in this window.
pub fn is_list(window: &Seen, screens: &[Screen]) -> bool {
    let kind = window.class == "ApplicationFrameWindow" && window.title.is_empty() && window.top;
    let scale = || layout::of(screens, &window.frame).map_or(1.0, |screen| screen.scale);
    kind && f64::from(window.frame.w.max(window.frame.h)) <= BIGGEST * scale()
}

/// What the thread of this window is doing.
fn thread_of(window: Id) -> Option<GUITHREADINFO> {
    let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(seen::handle(window), None), &mut about) }.ok()?;
    Some(about)
}

/// Windows is moving a window with the mouse there. It can go on with that for a moment after the button was let go.
pub fn is_pulled(window: Id) -> bool {
    thread_of(window).is_some_and(|about| about.flags.contains(GUI_INMOVESIZE))
}

/// The text cursor of this window.
fn cursor(window: Id, times: f64) -> Option<Rect> {
    let about = thread_of(window)?;
    let mut corner = POINT::default();
    if about.hwndCaret.is_invalid() || !unsafe { ClientToScreen(about.hwndCaret, &mut corner) }.as_bool() {
        return None;
    }
    let real = |own: i32| (f64::from(own) * times).round() as i32;
    let own = seen::rect(&about.rcCaret);
    let place = Rect::new(corner.x + real(own.x), corner.y + real(own.y), real(own.w).max(1), real(own.h));
    (place.h > 0).then_some(place)
}

/// A game that draws its letters itself tells nobody where they stand. But the list begins where the line ends, or it stands
/// above and ends where the line begins. `known`: where we took the line to be until now.
fn beside(list: &Rect, known: Option<&Line>, screen: &Screen) -> Rect {
    let dots = |long: f64| (long * screen.scale).round() as i32;
    let (top, bottom, high) = (list.y + dots(EMPTY), list.bottom() - dots(EMPTY), dots(HIGH));
    let line = |y: i32, end: i32| {
        // At the right end of the screen the list cannot follow the line.
        let known = known.filter(|_| list.right() + DOWN >= screen.place.right());
        Rect::new(known.map_or(list.x + dots(BEFORE), |known| known.place.x), y, 1, end - y)
    };
    let below = top + list.h <= screen.place.bottom();
    let new = if below { line(top - high, top) } else { line(bottom, bottom + high) };
    let Some((known, old)) = known.and_then(|known| Some((known, known.list?))) else { return new };
    // It only goes to its new place with the next letter.
    if old == *list {
        return known.place;
    }
    // It has more lines or fewer now. The end at the line of text is the one that stays.
    let by = known.corner.1 - known.then.1;
    if old.h != list.h && (list.bottom() - old.bottom() - by).abs() <= DOWN {
        return line(bottom, bottom + high);
    }
    // Or it goes from below the line to above it.
    let [least, most] = LINES.map(dots);
    let is_line = |high: i32| (least..=most).contains(&high);
    match (known.place.y, known.place.bottom()) {
        (y, _) if is_line(top - y) => line(y, top),
        (_, end) if is_line(end - bottom) => line(bottom, end),
        _ => new,
    }
}

impl Line {
    /// The line in the window with the keyboard. None: nobody writes there, or nobody knows where. `known`: the last one that
    /// was there.
    pub fn find(
        front: Id,
        family: &Family,
        covers: &[Cover],
        screens: &[Screen],
        known: Option<&Self>,
    ) -> Option<Self> {
        let window = family.pieces.iter().chain([&family.main]).find(|window| window.id == front);
        let letters = family.pieces.iter().find(|piece| is_letters(piece)).map(|piece| piece.frame);
        // An old program counts in its own dots.
        let times = window.and_then(|window| grown(window, screens)).map_or(1.0, |[across, _]| across.times);
        let told = letters.or_else(|| cursor(front, times));
        let list = covers.iter().find(|cover| cover.list).map(|cover| cover.place);
        let corner = window.map_or((0, 0), |window| (window.frame.x, window.frame.y));
        Self::new((front, corner), told, list, screens, known)
    }

    /// `told`: where the game says that it is.
    fn new(
        (window, corner): (Id, Point),
        told: Option<Rect>,
        list: Option<Rect>,
        screens: &[Screen],
        known: Option<&Self>,
    ) -> Option<Self> {
        let known = known.filter(|known| known.window == window).map(|known| known.moved_to(corner));
        let beside = |list: &Rect| layout::of(screens, list).map(|screen| beside(list, known.as_ref(), screen));
        let place = told.or_else(|| list.as_ref().and_then(beside))?;
        let then = known.filter(|known| known.list == list).map_or(corner, |known| known.then);
        Some(Self { window, place, corner, then, list })
    }

    /// The same line after its window went there.
    fn moved_to(&self, corner: Point) -> Self {
        let (x, y) = (corner.0 - self.corner.0, corner.1 - self.corner.1);
        let place = Rect { x: self.place.x + x, y: self.place.y + y, ..self.place };
        Self { place, corner, ..self.clone() }
    }

    /// Where the real window has to begin, so that the suggestions stand right at the big line. `real`: where it is now,
    /// `big`: where we show it.
    pub fn best(&self, real: &Rect, big: &Rect, screen: &Screen) -> Point {
        let shown = |at: i32, real: (i32, i32), big: (i32, i32)| {
            let far = f64::from(at - real.0) * f64::from(big.1) / f64::from(real.1.max(1));
            big.0 + far.round() as i32
        };
        let down = |at| shown(at, (real.y, real.h), (big.y, big.h));
        let (begin, end) = (down(self.place.y), down(self.place.bottom()));
        // The list fits below a line that ends here. If the big one ends a little lower, the list hides a little of it.
        let list = self.list.map_or((LIST * screen.scale).round() as i32, |list| list.h);
        let end = end.min(screen.place.bottom() - list - DOWN);
        let below = end - self.place.h >= begin;
        let y = real.y + if below { end - self.place.bottom() } else { begin - self.place.y };
        let x = real.x + shown(self.place.x, (real.x, real.w), (big.x, big.w)) - self.place.x;
        let good = f64::from((x - real.x).abs()) <= ASIDE * screen.scale && (y - real.y).abs() <= DOWN;
        if good { (real.x, real.y) } else { (x, y) }
    }

    /// Are these the suggestions for it? They may cover the real window.
    pub fn is_help(&self, cover: &Cover, scale: f64) -> bool {
        let near = (NEAR * scale).round() as i32;
        let place = &self.place;
        let around = Rect::new(place.x - near, place.y - near, place.w + 2 * near, place.h + 2 * near);
        cover.list || (cover.stays && cover.place.common(&around).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop() -> Screen {
        let place = Rect::new(0, 0, 1920, 1080);
        Screen { place, room: Rect { h: 1032, ..place }, scale: 1.0, ..Screen::default() }
    }
    fn line(place: Rect) -> Line {
        Line { window: 1, place, corner: (0, 0), then: (0, 0), list: None }
    }
    /// Where a dot of the real window is shown.
    fn shown(at: (i32, i32), real: &Rect, big: &Rect) -> (i32, i32) {
        let one = |at: i32, real: (i32, i32), big: (i32, i32)| {
            big.0 + (f64::from(at - real.0) * f64::from(big.1) / f64::from(real.1)).round() as i32
        };
        (one(at.0, (real.x, real.w), (big.x, big.w)), one(at.1, (real.y, real.h), (big.y, big.h)))
    }
    /// Where Windows 11 puts a list of this height for a line of text, as it was measured.
    fn windows(line: &Rect, high: i32, screen: &Screen) -> Rect {
        let dots = |long: f64| (long * screen.scale).round() as i32;
        let wide = dots(185.0);
        let x = (line.x - dots(34.0)).min(screen.place.right() - 1 - wide).max(screen.place.x);
        let below = line.bottom() + high <= screen.place.bottom();
        let y = if below { line.bottom() - dots(18.0) } else { line.y + dots(18.0) - high };
        Rect::new(x, y, wide, high)
    }

    #[test]
    fn both_lines_end_at_the_same_place() {
        let screen = desktop();
        let (real, big) = (Rect::new(207, 200, 406, 153), Rect::new(900, 300, 593, 223));
        for (x, y) in [(3, 40), (25, 65), (200, 65), (390, 120)] {
            let line = line(Rect::new(real.x + x, real.y + y, 1, 18));
            let to = line.best(&real, &big, &screen);
            let end = shown((line.place.x, line.place.bottom()), &real, &big);
            let now = (line.place.x + to.0 - real.x, line.place.bottom() + to.1 - real.y);
            assert!((now.0 - end.0).abs() <= 1 && (now.1 - end.1).abs() <= 1, "{now:?} {end:?}");
            // The real window stays hidden below the big one.
            let moved = Rect { x: to.0, y: to.1, ..real };
            assert_eq!(moved.common(&big), Some(moved));
            // Standing there it does not move again, also not after two more letters.
            let after = Line { place: Rect { x: now.0 + 32, y: to.1 + y, ..line.place }, ..line };
            assert_eq!(after.best(&moved, &big, &screen), to);
        }
    }

    #[test]
    fn near_the_lower_edge_the_suggestions_stand_above_the_line() {
        let (real, big) = (Rect::new(207, 200, 406, 153), Rect::new(900, 800, 593, 223));
        let mut line = line(Rect::new(230, 265, 1, 18));
        let (begin, end) = (shown((230, 265), &real, &big).1, shown((230, 283), &real, &big).1);
        let line_at = |line: &Line| line.place.y + line.best(&real, &big, &desktop()).1 - real.y;
        assert_eq!(line_at(&line), begin);
        // A short list fits below it.
        line.list = Some(Rect::new(0, 0, 185, 120));
        assert_eq!(line_at(&line) + line.place.h, end);
    }

    #[test]
    fn suggestions_are_no_strange_window() {
        let line = line(Rect::new(230, 265, 50, 20));
        let cover = |place, list| Cover { place, pieces: vec![place], stays: true, list, ..Cover::default() };
        assert!(line.is_help(&cover(Rect::new(198, 267, 185, 263), false), 1.0));
        assert!(!line.is_help(&cover(Rect::new(1420, 740, 480, 270), false), 1.0));
        // Those of Windows can still stand where the line was before.
        assert!(line.is_help(&cover(Rect::new(1420, 740, 185, 263), true), 1.0));
    }

    /// Some games draw everything themselves. Then only the list says where the line is, and it goes to its new place only
    /// with the next letter.
    #[test]
    fn the_list_comes_to_the_big_line_of_a_game_that_tells_nothing() {
        for scale in [1.0, 1.5] {
            let screen = Screen { scale, ..desktop() };
            let real = |own: i32| (f64::from(own) * scale).round() as i32;
            for (own, corner) in [((960, 540), (400, 200)), ((800, 450), (0, 0)), ((640, 480), (700, 380))] {
                let size = (real(own.0), real(own.1));
                let times = (1920.0 / f64::from(size.0)).min(1080.0 / f64::from(size.1));
                let big = (f64::from(size.0) * times, f64::from(size.1) * times);
                let big = Rect::new(((1920.0 - big.0) / 2.0) as i32, 0, big.0 as i32, big.1 as i32);
                for (x, y) in (10..own.0 - 40).step_by(90).flat_map(|x| (4..own.1 - 30).step_by(6).map(move |y| (x, y)))
                {
                    let high = real(18);
                    let place = |at: Point| Rect::new(at.0 + real(x), at.1 + real(y), 1, high);
                    let (mut at, mut known, mut steps) = (corner, None, 0);
                    // Letter by letter. The number of suggestions changes meanwhile.
                    for lines in [5, 5, 3, 4, 5, 5, 5] {
                        let list = windows(&place(at), real(103 + 32 * lines), &screen);
                        // One look after the letter, and one after each step of the window.
                        for _ in 0..4 {
                            let line =
                                Line::new((1, at), None, Some(list), std::slice::from_ref(&screen), known.as_ref());
                            let line = line.unwrap();
                            let to = line.best(&Rect::new(at.0, at.1, size.0, size.1), &big, &screen);
                            known = Some(line);
                            steps = if to == at { steps } else { steps + 1 };
                            at = to;
                        }
                    }
                    let game = Rect::new(at.0, at.1, size.0, size.1);
                    let line = place(at);
                    let list = windows(&line, real(263), &screen);
                    let (begin, end) = (shown((0, line.y), &game, &big).1, shown((0, line.bottom()), &game, &big).1);
                    let (top, bottom) = (list.y + real(18), list.bottom() - real(18));
                    let away = if list.middle().1 > line.middle().1 { top - end } else { begin - bottom };
                    // Close to the limit there is not enough room for it on either side of the big line.
                    let little = (end - begin) - line.h + 3;
                    assert!(
                        (-little..=3).contains(&away) && steps <= 5,
                        "{scale} {own:?} {x} {y}: {away}, {steps} steps"
                    );
                }
            }
        }
    }
}
