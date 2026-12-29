//! Our own window over a game: the picture, a thin line around it and a bar on top. For the desktop it is no window at
//! all, only a part of a surface as big as the screen, so moving and pulling is our own work. Only numbers here, all
//! in dots of the screen and counted from its corner.
use shiocore::{Rect, Wish, sizes};

use crate::bars::{BAR, Button, CLOSE};

pub const BUTTONS: &[Button] = &[Button::Small, Button::Big, Button::Close];
/// The mouse catches an edge from so far away, and a corner from this far along the edge. For a desktop at 100 %.
const GRIP: f64 = 7.0;
const CORNER: f64 = 18.0;

type Size = (i32, i32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// With the bar and the line around it.
    pub outer: Rect,
    pub picture: Rect,
    /// Dots of the screen for one dot of the desktop.
    scale: f64,
}

/// What of our window is at one point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Title,
    Button(Button),
    /// To which side it is pulled: -1 is left or up, 1 is right or down.
    Edge(i32, i32),
}

/// The pointer while it holds a corner. The window keeps its shape, so the corner only goes along a line, and the pointer
/// stays on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    from: (f64, f64),
    way: (f64, f64),
    far: f64,
}

impl Hold {
    pub fn new(from: (i32, i32), way: (f64, f64)) -> Self {
        Self { from: (from.0.into(), from.1.into()), way, far: 0.0 }
    }
    /// The hand went on by this step. The answer is where the pointer is now.
    pub fn moved(&mut self, step: (i32, i32)) -> (i32, i32) {
        self.far += f64::from(step.0) * self.way.0 + f64::from(step.1) * self.way.1;
        let at = on_line(self.from, self.way, self.far);
        (at.0.round() as i32, at.1.round() as i32)
    }
}

/// The nearest point to this one on the line through `from`.
pub fn nearest_on_line(from: (f64, f64), way: (f64, f64), at: (f64, f64)) -> (f64, f64) {
    on_line(from, way, (at.0 - from.0) * way.0 + (at.1 - from.1) * way.1)
}
fn on_line(from: (f64, f64), way: (f64, f64), far: f64) -> (f64, f64) {
    (from.0 + way.0 * far, from.1 + way.1 * far)
}

fn bar(scale: f64) -> i32 {
    (f64::from(BAR) * scale).round() as i32
}
fn line(scale: f64) -> i32 {
    (scale.round() as i32).max(1)
}

/// So much bigger than its picture a window is.
fn around(scale: f64) -> Size {
    (2 * line(scale), bar(scale) + line(scale))
}

impl Frame {
    /// `picture`: how big it is. `middle`: where the middle of the window should be. `under`: the size of the game's
    /// own window with its frame. That one must always find a place under ours, inside of the `room` that the desktop
    /// has for windows, because the desktop does not let it hang out.
    pub fn new(picture: Size, middle: (i32, i32), under: Size, room: Rect, scale: f64) -> Self {
        let more = around(scale);
        let (w, h) = (picture.0 + more.0, picture.1 + more.1);
        let one = |middle: i32, long: i32, under: i32, start: i32, room: i32, out: bool| {
            let most = start + room - under;
            let least = if out { start - (long - under).max(0) } else { start };
            (middle - long / 2).min(most).max(least)
        };
        let x = one(middle.0, w, under.0, room.x, room.w, true);
        // The bar always stays in reach.
        let y = one(middle.1, h, under.1, room.y, room.h, false);
        Self::at(Rect::new(x, y, w, h), scale)
    }

    fn at(outer: Rect, scale: f64) -> Self {
        let (bar, line) = (bar(scale), line(scale));
        let picture = Rect::new(outer.x + line, outer.y + bar, outer.w - 2 * line, outer.h - bar - line);
        Self { outer, picture, scale }
    }

    /// How much room a picture has on the screen.
    pub fn room(room: Rect, scale: f64) -> Size {
        let more = around(scale);
        ((room.w - more.0).max(1), (room.h - more.1).max(1))
    }

    /// The picture may not be smaller than this, otherwise the game's own window would look out from under it.
    pub fn least(own: Size, under: Size, scale: f64) -> Size {
        let more = around(scale);
        let one = |under: i32, more: i32, own: i32| f64::from(under - more) / f64::from(own.max(1));
        let times = one(under.0, more.0, own.0).max(one(under.1, more.1, own.1));
        ((f64::from(own.0) * times).ceil() as i32, (f64::from(own.1) * times).ceil() as i32)
    }

    /// Where the game's own window has to stand, so that nobody sees it.
    pub fn hides(&self, under: Size, room: Rect) -> Rect {
        let middle = Rect::new(0, 0, under.0, under.1).middle_of(&self.outer);
        if under.0 <= room.w && under.1 <= room.h { middle.moved_into(&room) } else { middle }
    }

    pub fn bar(&self) -> Rect {
        Rect { h: bar(self.scale), ..self.outer }
    }

    /// The window and the narrow edge around it where the mouse can pull.
    pub fn reach(&self) -> Rect {
        let (by, Rect { x, y, w, h }) = ((GRIP * self.scale).round() as i32, self.outer);
        Rect::new(x - by, y - by, w + 2 * by, h + 2 * by)
    }

    /// None: the picture, or nothing of ours.
    pub fn part(&self, (x, y): (f64, f64)) -> Option<Part> {
        if self.picture.contains(x, y) || !self.reach().contains(x, y) {
            return None;
        }
        let bar = self.bar();
        // The outermost dots of the bar pull, the rest moves the window.
        let inside = Rect { x: bar.x + line(self.scale), w: bar.w - 2 * line(self.scale), ..bar };
        if inside.contains(x, y) {
            let button = f64::from(CLOSE) * self.scale;
            let from_right = (f64::from(bar.right()) - x) / button;
            return Some(BUTTONS.iter().rev().nth(from_right as usize).map_or(Part::Title, |b| Part::Button(*b)));
        }
        let corner = CORNER * self.scale;
        let side = |at: f64, start: i32, end: i32| {
            if at < f64::from(start) + corner {
                -1
            } else if at >= f64::from(end) - corner {
                1
            } else {
                0
            }
        };
        let (across, down) = (side(x, self.outer.x, self.outer.right()), side(y, self.outer.y, self.outer.bottom()));
        // Along a long edge only that edge is pulled.
        let on_side = x < f64::from(self.outer.x + line(self.scale)) || x >= f64::from(self.picture.right());
        Some(match (across, down) {
            (0, down) => Part::Edge(0, down),
            (across, 0) if on_side => Part::Edge(across, 0),
            both => Part::Edge(both.0, both.1),
        })
    }

    /// The line along which this corner goes when the picture keeps its shape, as a step of one dot. None: a side.
    pub fn diagonal(&self, (across, down): (i32, i32)) -> Option<(f64, f64)> {
        let (w, h) = (f64::from(self.picture.w.max(1)), f64::from(self.picture.h.max(1)));
        let long = w.hypot(h);
        (across != 0 && down != 0).then(|| (w / long * f64::from(across), h / long * f64::from(down)))
    }

    /// The middle of the window when its picture gets this size, while the player pulls at this side. The other side
    /// stays where it is.
    pub fn pulled(&self, (across, down): (i32, i32), picture: Size) -> (i32, i32) {
        let more = around(self.scale);
        let one = |start: i32, end: i32, long: i32, side: i32| match side {
            1 => start + long / 2,
            -1 => end - long + long / 2,
            _ => (start + end) / 2,
        };
        let (w, h) = (picture.0 + more.0, picture.1 + more.1);
        let outer = &self.outer;
        // Pulled at one side, the window also grows across. It does that to the right and down, as others do.
        (
            one(outer.x, outer.right(), w, if across == 0 { 1 } else { across }),
            one(outer.y, outer.bottom(), h, if down == 0 { 1 } else { down }),
        )
    }
}

/// How big the picture in our window is. It has the size that the player wants, but always hides the game's own window.
pub fn window_size(own: Size, under: Size, room: Rect, scale: f64, wish: &Wish) -> Size {
    let room = Frame::room(room, scale);
    let (size, least) = (sizes::window(own, room, wish), Frame::least(own, under, scale));
    // Our line around the picture hides a dot of the game's window too. But a picture that is a dot smaller than the
    // game's own one is only less sharp.
    let fits = own.0 <= room.0 && own.1 <= room.1;
    let least = if fits && least.0 < own.0 { own } else { least };
    if size.0 < least.0 || size.1 < least.1 { least } else { size }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Rect = Rect::new(0, 0, 1920, 1036);
    const GAME: Size = (1280, 750);

    #[test]
    fn the_game_always_finds_a_place_under_our_window() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for middle in [(960, 500), (-3000, -3000), (5000, 5000), (0, 900)] {
                for picture in [(1280, 725), (1536, 864), (1800, 1012)] {
                    let frame = Frame::new(picture, middle, GAME, ROOM, scale);
                    let under = frame.hides(GAME, ROOM);
                    let case = format!("{scale} {middle:?} {picture:?}: {frame:?} over {under:?}");
                    assert_eq!(under.common(&ROOM), Some(under), "{case}");
                    assert!(frame.bar().y >= 0 && frame.bar().bottom() <= ROOM.bottom(), "{case}");
                    assert_eq!((frame.picture.w, frame.picture.h), picture, "{case}");
                    if frame.outer.h >= GAME.1 {
                        assert_eq!(under.common(&frame.outer), Some(under), "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_smallest_picture_still_covers_the_game() {
        for scale in [1.0, 1.5] {
            let least = Frame::least((1280, 720), GAME, scale);
            let frame = Frame::new(least, (900, 500), GAME, ROOM, scale);
            assert!(frame.outer.w >= GAME.0 && frame.outer.h >= GAME.1, "{frame:?}");
            assert!(least.0 <= 1290 && least.1 <= 726, "not much bigger than the game: {least:?}");
        }
    }

    #[test]
    fn a_game_as_big_as_the_screen_stands_at_its_corner() {
        let under = (1920, 1110);
        let frame = Frame::new((1920, 1080), (960, 500), under, ROOM, 1.0);
        assert_eq!(frame.outer.y, 0);
        assert!(frame.outer.x <= 0 && frame.outer.right() >= 1920, "{frame:?}");
    }

    #[test]
    fn every_part_is_found() {
        let frame = Frame::new((1536, 864), (960, 500), GAME, ROOM, 1.0);
        let Rect { x, y, .. } = frame.outer;
        let (right, bottom) = (frame.outer.right(), frame.outer.bottom());
        let part = |x: i32, y: i32| frame.part((f64::from(x) + 0.5, f64::from(y) + 0.5));
        assert_eq!(part(x + 300, y + 10), Some(Part::Title));
        assert_eq!(part(x + 300, y), Some(Part::Title));
        assert_eq!(part(right - 10, y + 10), Some(Part::Button(Button::Close)));
        assert_eq!(part(right - 50, y + 10), Some(Part::Button(Button::Big)));
        assert_eq!(part(right - 90, y + 10), Some(Part::Button(Button::Small)));
        assert_eq!(part(x + 300, y + 300), None, "the picture");
        assert_eq!(part(x - 20, y + 300), None, "outside");
        assert_eq!(part(x - 3, y + 300), Some(Part::Edge(-1, 0)));
        assert_eq!(part(right + 3, y + 300), Some(Part::Edge(1, 0)));
        assert_eq!(part(x + 300, y - 3), Some(Part::Edge(0, -1)));
        assert_eq!(part(x + 300, bottom + 3), Some(Part::Edge(0, 1)));
        assert_eq!(part(x - 3, y - 3), Some(Part::Edge(-1, -1)));
        assert_eq!(part(right + 3, bottom + 3), Some(Part::Edge(1, 1)));
        assert_eq!(part(x + 5, bottom + 3), Some(Part::Edge(-1, 1)));
        assert_eq!(part(right + 3, bottom - 5), Some(Part::Edge(1, 1)));
    }

    #[test]
    fn a_corner_goes_along_the_diagonal() {
        let frame = Frame::new((1600, 900), (960, 500), GAME, ROOM, 1.0);
        assert_eq!((frame.diagonal((1, 0)), frame.diagonal((0, -1))), (None, None));
        let way = frame.diagonal((-1, 1)).unwrap();
        assert!(way.0 < 0.0 && way.1 > 0.0 && (way.0.hypot(way.1) - 1.0).abs() < 1e-9);
        // The hand goes straight to the right, and only the part of it along the line counts.
        let mut hold = Hold::new((100, 100), frame.diagonal((1, 1)).unwrap());
        let ends: Vec<_> = (0..4).map(|_| hold.moved((100, 0))).collect();
        assert_eq!(ends, [(176, 143), (252, 185), (328, 228), (404, 271)]);
        // Many small steps go as far as a big one.
        let mut slow = Hold::new((100, 100), frame.diagonal((1, 1)).unwrap());
        assert_eq!((0..400).map(|_| slow.moved((1, 0))).last(), Some((404, 271)));
    }

    #[test]
    fn the_other_side_stays_while_one_is_pulled() {
        let frame = Frame::new((1536, 864), (960, 500), GAME, ROOM, 1.0);
        let new = |side| Frame::new((1600, 900), frame.pulled(side, (1600, 900)), GAME, ROOM, 1.0).outer;
        let (old, down, up) = (frame.outer, new((1, 1)), new((-1, -1)));
        assert_eq!((down.x, down.y), (old.x, old.y));
        assert_eq!((up.right(), up.bottom()), (old.right(), old.bottom()));
        assert_eq!((new((1, 0)).x, new((1, 0)).y), (old.x, old.y));
    }
}
