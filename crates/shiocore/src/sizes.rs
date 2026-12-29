//! Where the picture stands and how big it is. Only numbers, the same on every system.
use serde::{Deserialize, Serialize};

use crate::wish::{Fill, Side, WindowSize, Wish};

/// A place in whole dots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x) && y >= f64::from(self.y) && x < f64::from(self.right()) && y < f64::from(self.bottom())
    }
    /// The dot in it that is nearest to this one.
    pub fn nearest(&self, (x, y): (i32, i32)) -> (i32, i32) {
        (x.min(self.right() - 1).max(self.x), y.min(self.bottom() - 1).max(self.y))
    }
    /// The part that both have. None: they do not touch.
    pub fn common(&self, other: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (w, h) = (self.right().min(other.right()) - x, self.bottom().min(other.bottom()) - y);
        (w > 0 && h > 0).then_some(Rect { x, y, w, h })
    }
    /// The smallest place that holds both.
    pub fn around(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect { x, y, w: self.right().max(other.right()) - x, h: self.bottom().max(other.bottom()) - y }
    }
    /// Moved into another place if it fits. Otherwise it begins where the other one begins.
    pub fn moved_into(&self, outer: &Rect) -> Rect {
        let one = |at: i32, long: i32, start: i32, room: i32| at.min(start + room - long).max(start);
        Rect { x: one(self.x, self.w, outer.x, outer.w), y: one(self.y, self.h, outer.y, outer.h), ..*self }
    }
    /// Moved to the middle of another place, but never out of it at the left and at the top.
    pub fn middle_of(&self, outer: &Rect) -> Rect {
        let (x, y) = (outer.x + (outer.w - self.w) / 2, outer.y + (outer.h - self.h) / 2);
        Rect { x, y, ..*self }.moved_into(outer)
    }
    pub fn middle(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    /// The number of dots in it.
    pub fn dots(&self) -> i64 {
        i64::from(self.w) * i64::from(self.h)
    }
}

type Size = (i32, i32);

/// Takes the edges away that the player does not want to see. Something always stays.
pub fn cut(area: Rect, wish: &Wish) -> Rect {
    if !wish.on {
        return area;
    }
    let one = |start: u32, end: u32, long: i32| {
        let (start, end) = (start.min(8192) as i32, end.min(8192) as i32);
        if start + end + 64 <= long { (start, long - start - end) } else { (0, long) }
    };
    let ((x, w), (y, h)) = (one(wish.cut.left, wish.cut.right, area.w), one(wish.cut.top, wish.cut.bottom, area.h));
    Rect::new(area.x + x, area.y + y, w, h)
}

/// Where the game's picture `own` stands in a window or screen with this much `room`. Everything in dots of the screen.
pub fn stand(own: Size, room: Size, wish: &Wish) -> Rect {
    let (own, room) = ((own.0.max(1), own.1.max(1)), (room.0.max(1), room.1.max(1)));
    let fits = (f64::from(room.0) / f64::from(own.0)).min(f64::from(room.1) / f64::from(own.1));
    let times = match wish.fill {
        // Never bigger than its own dots while we are off. A window that is too small still shows everything.
        _ if !wish.on => fits.min(1.0),
        Fill::WholeSteps if fits >= 1.0 => fits.floor(),
        Fill::Stretch if wish.full_screen => return Rect::new(0, 0, room.0, room.1),
        _ => fits,
    };
    let side = |own: i32, room: i32| ((f64::from(own) * times).round() as i32).clamp(1, room);
    let (w, h) = (side(own.0, room.0), side(own.1, room.1));
    // A window has the shape of the picture. One dot is missing sometimes, because sizes are whole numbers.
    let close = |size: i32, room: i32| if wish.on && wish.fill == Fill::Keep && room - size == 1 { room } else { size };
    let (w, h) = (close(w, room.0), close(h, room.1));
    let at = |size: i32, room: i32, side: Side| match side {
        Side::Start => 0,
        Side::Middle => (room - size) / 2,
        Side::End => room - size,
    };
    Rect::new(at(w, room.0, wish.place.across), at(h, room.1, wish.place.down), w, h)
}

/// How big the inside of a window is that shows the picture `own` on a screen with this much `room`. It never hangs out
/// of the screen: the game may believe in a bigger screen than the real one.
pub fn window(own: Size, room: Size, wish: &Wish) -> Size {
    let own = (own.0.max(1), own.1.max(1));
    let (w, h) = (f64::from(own.0), f64::from(own.1));
    let most = (f64::from(room.0) / w).min(f64::from(room.1) / h);
    let times = match wish.window {
        _ if !wish.on => 1.0,
        // Clearly bigger than the game, but the desktop around it stays in reach.
        WindowSize::Auto => (most * 0.85).max(1.0),
        WindowSize::Times(times) => f64::from(times).clamp(0.25, 16.0),
        WindowSize::Wide(wide) => f64::from(wide.clamp(64, 16384)) / w,
    };
    let times = if wish.on && wish.fill == Fill::WholeSteps { times.round().max(1.0) } else { times };
    let times = times.min(most.max(0.1));
    ((w * times).round() as i32, (h * times).round() as i32)
}

/// The player pulls at a window that was `now` big, and the desktop proposes `asked`. The answer has the picture's
/// shape and follows the side that was pulled the most.
pub fn pulled(own: Size, now: Size, asked: Size) -> Size {
    let own = (f64::from(own.0.max(1)), f64::from(own.1.max(1)));
    let across = f64::from(asked.0) / f64::from(now.0.max(1));
    let down = f64::from(asked.1) / f64::from(now.1.max(1));
    let times = if (across - 1.0).abs() >= (down - 1.0).abs() {
        f64::from(asked.0.max(1)) / own.0
    } else {
        f64::from(asked.1.max(1)) / own.1
    };
    let times = times.max(160.0 / own.0);
    ((own.0 * times).round() as i32, (own.1 * times).round() as i32)
}

/// The same for a corner. Only the part of the way counts that goes along the diagonal, so nothing jumps while the hand
/// goes a bit more across or a bit more down.
pub fn pulled_corner(own: Size, now: Size, asked: Size) -> Size {
    let (w, h) = (f64::from(now.0.max(1)), f64::from(now.1.max(1)));
    let more = f64::from(asked.0 - now.0) * w + f64::from(asked.1 - now.1) * h;
    let times = 1.0 + more / (w * w + h * h);
    pulled(own, now, ((w * times).round() as i32, (h * times).round() as i32))
}

/// From a point in our window to the same point in the game's picture of the size `own`. `place` is where the picture
/// stands. Points beside the picture give the nearest dot at its edge, because a drag may leave the window.
pub fn into_game(place: &Rect, own: Size, (x, y): (f64, f64)) -> (f64, f64) {
    let one = |at: f64, start: i32, long: i32, own: i32| {
        let own = f64::from(own.max(1));
        // The game counts in steps of 1/256, so this is the last point that still lies on the last dot. Divided at the
        // end, because then a point right between two dots always counts for the second one.
        ((at - f64::from(start)) * own / f64::from(long.max(1))).clamp(0.0, own - 1.0 / 256.0)
    };
    (one(x, place.x, place.w, own.0), one(y, place.y, place.h, own.1))
}

/// The way back: from a point in the game's picture to our window.
pub fn out_of_game(place: &Rect, own: Size, (x, y): (f64, f64)) -> (f64, f64) {
    let one =
        |at: f64, start: i32, long: i32, own: i32| f64::from(start) + at / f64::from(own.max(1)) * f64::from(long);
    (one(x, place.x, place.w, own.0), one(y, place.y, place.h, own.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wish::{Edges, Place};

    fn on() -> Wish {
        Wish { on: true, ..Wish::default() }
    }

    #[test]
    fn places_are_moved_into_others() {
        const PICTURE: Rect = Rect::new(0, 0, 1280, 720);
        assert_eq!(Rect::new(1200, 700, 200, 300).moved_into(&PICTURE), Rect::new(1080, 420, 200, 300));
        assert_eq!(Rect::new(-20, 5, 200, 300).moved_into(&PICTURE), Rect::new(0, 5, 200, 300));
        assert_eq!(Rect::new(50, 5, 2000, 900).moved_into(&PICTURE), Rect::new(0, 0, 2000, 900));
        assert_eq!(Rect::new(0, 0, 300, 100).middle_of(&PICTURE), Rect::new(490, 310, 300, 100));
        assert_eq!(Rect::new(9, 9, 1500, 100).middle_of(&PICTURE), Rect::new(0, 310, 1500, 100));
    }

    #[test]
    fn edges_are_cut_off_but_never_everything() {
        let area = Rect::new(0, 0, 1280, 739);
        let wish = Wish { cut: Edges { top: 19, ..Edges::default() }, ..on() };
        assert_eq!(cut(area, &wish), Rect::new(0, 19, 1280, 720));
        assert_eq!(cut(area, &Wish { on: false, ..wish.clone() }), area);
        let wish = Wish { cut: Edges { top: u32::MAX, left: 9, ..Edges::default() }, ..wish };
        assert_eq!(cut(area, &wish), Rect::new(9, 0, 1271, 739));
    }

    #[test]
    fn a_picture_with_other_proportions_gets_black_edges() {
        assert_eq!(stand((1280, 720), (1920, 1080), &on()), Rect::new(0, 0, 1920, 1080));
        assert_eq!(stand((1280, 960), (1920, 1080), &on()), Rect::new(240, 0, 1440, 1080));
        assert_eq!(stand((1280, 739), (1920, 1080), &on()), Rect::new(24, 0, 1871, 1080));
    }

    #[test]
    fn off_is_dot_for_dot() {
        let off = Wish::default();
        assert_eq!(stand((1280, 720), (1280, 720), &off), Rect::new(0, 0, 1280, 720));
        assert_eq!(stand((1280, 720), (1920, 1080), &off), Rect::new(320, 180, 1280, 720));
        assert_eq!(window((1280, 739), (1920, 1080), &off), (1280, 739));
        // Only a game that is bigger than the real screen gets smaller.
        assert_eq!(window((2560, 1440), (1920, 1052), &off), (1870, 1052));
    }

    #[test]
    fn whole_steps_and_stretch() {
        let steps = Wish { fill: Fill::WholeSteps, ..on() };
        assert_eq!(stand((320, 240), (1920, 1080), &steps), Rect::new(320, 60, 1280, 960));
        assert_eq!(stand((2560, 1440), (1920, 1080), &steps).w, 1920);
        let stretch = Wish { fill: Fill::Stretch, ..on() };
        assert_eq!(stand((1280, 960), (1920, 1080), &stretch), Rect::new(0, 0, 1920, 1080));
    }

    #[test]
    fn nine_places() {
        let mut wish = Wish { place: Place { across: Side::Start, down: Side::Middle }, ..on() };
        assert_eq!(stand((1280, 960), (1920, 1080), &wish).x, 0);
        wish.place.across = Side::End;
        assert_eq!(stand((1280, 960), (1920, 1080), &wish).x, 480);
    }

    #[test]
    fn windows_keep_the_shape_and_stay_on_the_screen() {
        assert_eq!(window((1280, 720), (1920, 1080), &Wish { window: WindowSize::Times(1.5), ..on() }), (1920, 1080));
        assert_eq!(window((1280, 720), (1920, 1080), &Wish { window: WindowSize::Times(4.0), ..on() }), (1920, 1080));
        assert_eq!(window((1280, 720), (1920, 1080), &Wish { window: WindowSize::Wide(1600), ..on() }), (1600, 900));
        let (w, h) = window((1280, 720), (1920, 1080), &on());
        assert!(w == 1632 && h == 918, "{w}x{h}");
        // The game is nearly as big as the screen already.
        assert_eq!(window((1920, 1080), (1920, 1080), &on()), (1920, 1080));
    }

    #[test]
    fn a_corner_does_not_jump_between_across_and_down() {
        let size = |asked| pulled_corner((1280, 720), (1280, 720), asked);
        assert_eq!(size((1600, 900)), (1600, 900));
        assert_eq!(size((1280, 720)), (1280, 720));
        let (one, other) = (size((1400, 790)), size((1402, 786)));
        assert!((one.0 - other.0).abs() <= 2, "{one:?} {other:?}");
        assert!(size((1600, 720)).0 > 1500 && size((-5000, -5000)).0 == 160);
    }

    #[test]
    fn pulling_one_side_moves_the_other_too() {
        assert_eq!(pulled((1280, 720), (1280, 720), (1600, 720)), (1600, 900));
        assert_eq!(pulled((1280, 720), (1280, 720), (1280, 900)), (1600, 900));
        assert_eq!(pulled((1280, 720), (1280, 720), (10, 720)).0, 160);
    }

    #[test]
    fn points_go_there_and_back() {
        let (own, place) = ((1280, 739), Rect::new(24, 0, 1871, 1080));
        for (x, y) in [(24.0, 0.0), (960.5, 540.25), (1894.0, 1079.0)] {
            let there = into_game(&place, own, (x, y));
            let back = out_of_game(&place, own, there);
            assert!((back.0 - x).abs() < 0.01 && (back.1 - y).abs() < 0.01, "{x} {y} became {back:?}");
        }
        assert_eq!(into_game(&place, own, (-500.0, 5000.0)), (0.0, 739.0 - 1.0 / 256.0));
    }

    #[test]
    fn strange_sizes_never_break_anything() {
        for own in [(0, 0), (1, 1), (-5, 3), (i32::from(u16::MAX), 1)] {
            for room in [(0, 0), (1, 5000), (1920, 1080)] {
                let place = stand(own, room, &on());
                assert!(place.w >= 1 && place.h >= 1);
                window(own, room, &on());
                pulled(own, room, (0, 0));
                into_game(&place, own, (3.0, 3.0));
            }
        }
    }
}
