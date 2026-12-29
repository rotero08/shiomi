//! KDE opens something when the mouse is pushed into a corner of the screen. By default that is an overview of all
//! windows, in the upper left one. A game in its own full screen has peace from that, because then KWin switches its
//! corners off. But it only looks at the window that has the keyboard, and that is the small one of the game, not our
//! picture.
//!
//! A corner opens if the mouse touches its last dot twice, more than 75 thousandths of a second apart, and was never
//! far away meanwhile (`Edge::check` in `screenedge.cpp`). After each touch KWin puts the mouse back by one dot. That is
//! how we see that a corner does something at all. Then we ask KWin to put the mouse away and back again. It does both
//! before it draws the next picture, so nobody can see that, but it forgets the touch.
use std::collections::VecDeque;

use shiocore::Rect;

type At = (f64, f64);
type Dot = (i32, i32);

/// Far away begins at 30 dots for KWin, both directions together. From a corner the mouse goes so far into the picture,
const AWAY: i32 = 16;
/// and from an edge so far along it. There it stays on the black beside the game's picture.
const ALONG: i32 = 31;
/// So far from the edge the mouse comes back.
const BESIDE: i32 = 2;
/// KWin puts the mouse back by one dot, or by as many as the player has set.
const BACK: i32 = 8;
/// So many movements of ours can be on their way at once. More means that the desktop does not do what we ask for.
const MOST: usize = 32;

/// Everything here is in dots of the desktop, on our surface.
#[derive(Default)]
pub struct Corners {
    /// The last movement brought the mouse to this dot at the edge of the screen.
    touched: Option<Dot>,
    /// We asked for these movements, and will hear of them.
    asked: VecDeque<At>,
    /// When the player moved the mouse the last time, in thousandths of a second. Nothing: it just came to us.
    newest: Option<u32>,
    /// The mouse was sent on from this place in this corner, and what comes next shows whether KWin does something there.
    tried: Option<(usize, At)>,
    /// What the corners do on this desktop, on a screen of this size.
    does: (Dot, [Does; 4]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Does {
    #[default]
    NobodyKnows,
    Something,
    Nothing,
}

/// What we learned about a corner, and where the mouse has to go now.
#[derive(Debug, PartialEq)]
pub enum Found {
    /// It does nothing, so from now on it belongs to the game too, and the mouse goes back to where the player put it.
    Dead(At),
    Alive([At; 2]),
}

#[derive(Debug, PartialEq)]
pub enum Means {
    /// The player moved the mouse.
    Moved,
    /// The desktop did, and for the player it still is where it was.
    Nothing,
    /// The same, and now it has to be asked for these two movements.
    Shake([At; 2]),
}

/// Where the mouse goes from a dot that is ours in the middle of the game.
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// From a corner to these two places, at once.
    Now([At; 2]),
    /// The other dot is only in the way. A slow hand would stick there if it was sent anywhere. It goes on by itself,
    /// and only if it stays there it has to be put here.
    IfItRests(At),
}

impl Corners {
    /// The mouse is here now, says the desktop, since `time`. `size`: of the screen.
    pub fn moved(&mut self, at: At, time: u32, size: Dot) -> Means {
        // What the desktop does by itself carries the time of the movement before. A quick mouse makes several in a
        // thousandth of a second. But nobody moves by exactly one dot in both directions at once.
        let since = self.newest.map(|newest| newest.wrapping_sub(time) as i32);
        if let Some(touched) = self.touched.take()
            && since.is_none_or(|since| since > 0 || (since == 0 && is_corner(touched, size)))
            && (1..=BACK).any(|by| inwards(touched, size, by) == at)
        {
            let places = shake(touched, size);
            if self.asked.len() >= MOST {
                self.asked.clear();
            }
            self.asked.extend(places);
            return Means::Shake(places);
        }
        if since.is_none_or(|since| since >= 0)
            && let Some(n) = self.asked.iter().position(|asked| *asked == at)
        {
            self.asked.drain(..=n);
            return Means::Nothing;
        }
        self.touches(at, size);
        self.newest = Some(time);
        Means::Moved
    }

    /// The mouse comes to our surface from somewhere else.
    pub fn came(&mut self, at: At, size: Dot) {
        self.asked.clear();
        (self.newest, self.tried) = (None, None);
        self.touches(at, size);
    }

    fn touches(&mut self, at: At, size: Dot) {
        let dot = round(at);
        self.touched = (way(dot, size) != (0, 0)).then_some(dot);
    }

    /// Where the mouse belongs to the game itself, we would hear nothing of all that. So these few dots stay ours: the
    /// corners of the screen that do something, and one more dot for each, where the mouse is put for that moment.
    pub fn ours(&self, size: Dot) -> Vec<Rect> {
        (0..4).filter(|n| self.does(*n, size) != Does::Nothing).flat_map(|n| around(n, size)).collect()
    }

    fn does(&self, n: usize, size: Dot) -> Does {
        if self.does.0 == size { self.does.1[n] } else { Does::NobodyKnows }
    }

    fn learn(&mut self, n: usize, does: Does, size: Dot) {
        if self.does.0 != size {
            self.does = (size, Default::default());
        }
        self.does.1[n] = does;
    }

    /// The mouse came to one of these dots. Where it is sent to, the game has it again.
    pub fn sent_on(&mut self, at: At, size: Dot) -> Option<Sent> {
        let mut all = (0..4).flat_map(|n| around(n, size).map(|dots| (n, dots)));
        let place = all.position(|(_, dots)| dots.contains(at.0, at.1))?;
        let (n, near) = (place / 2, place % 2 == 0);
        let corner = corners(size)[n];
        let (dx, dy) = way(corner, size);
        self.tried = (round(at) == corner).then_some((n, at));
        Some(match self.tried {
            // Perhaps it does nothing. Then the player wants to be exactly here, and nobody should see a difference.
            Some(_) if self.does(n, size) == Does::NobodyKnows => Sent::Now([shake(corner, size)[0], at]),
            _ if near => Sent::Now(shake(corner, size)),
            _ => Sent::IfItRests((at.0 + f64::from(dx), at.1 + f64::from(dy))),
        })
    }

    /// While it is on this way, the mouse is here now. If KWin does something in that corner, it put the mouse back
    /// before it did what we asked for.
    pub fn finds(&mut self, at: At, size: Dot) -> Option<Found> {
        let (n, came) = self.tried?;
        let (corner, knew) = (corners(size)[n], self.does(n, size));
        let places = shake(corner, size);
        if at == places[0] {
            self.tried = None;
            self.learn(n, Does::Nothing, size);
            return Some(Found::Dead(came));
        }
        if !(1..=BACK).any(|by| inwards(corner, size, by) == at) {
            // The player still pushes, or went on by a dot.
            return None;
        }
        self.tried = None;
        self.learn(n, Does::Something, size);
        (knew == Does::NobodyKnows).then_some(Found::Alive(places))
    }
}

fn corners((w, h): Dot) -> [Dot; 4] {
    [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)]
}

fn is_corner(dot: Dot, size: Dot) -> bool {
    let (dx, dy) = way(dot, size);
    dx != 0 && dy != 0
}

/// The dots in this corner, and the one where the mouse is put for a moment.
fn around(n: usize, size: Dot) -> [Rect; 2] {
    let corner = corners(size)[n];
    let (dx, dy) = way(corner, size);
    let first = |at: i32, way: i32| if way > 0 { at } else { at + 1 - BESIDE };
    let away = (corner.0 + dx * AWAY, corner.1 + dy * AWAY);
    [Rect::new(first(corner.0, dx), first(corner.1, dy), BESIDE, BESIDE), Rect::new(away.0, away.1, 1, 1)]
}

/// Away from a dot at the edge and back, but not quite.
fn shake(touched: Dot, size: Dot) -> [At; 2] {
    let back = inwards(touched, size, BESIDE);
    let along = |at: i32, long: i32| f64::from(if at + ALONG < long - BESIDE { at + ALONG } else { at - ALONG });
    let away = match way(touched, size) {
        (0, _) => (along(touched.0, size.0), back.1),
        (_, 0) => (back.0, along(touched.1, size.1)),
        _ => inwards(touched, size, AWAY),
    };
    [away, back]
}

/// So many dots further inside.
fn inwards(from: Dot, size: Dot, by: i32) -> At {
    let (dx, dy) = way(from, size);
    (f64::from(from.0 + dx * by), f64::from(from.1 + dy * by))
}

/// The way from this dot into the screen, across and down. (0, 0): it is not at the edge.
fn way((x, y): Dot, (w, h): Dot) -> (i32, i32) {
    let one = |at: i32, long: i32| i32::from(at <= 0) - i32::from(at >= long - 1);
    (one(x, w), one(y, h))
}

/// KWin counts this dot when it looks for corners.
fn round(at: At) -> Dot {
    (at.0.round() as i32, at.1.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Dot = (1920, 1080);
    const SHAKE: [At; 2] = [(16.0, 16.0), (2.0, 2.0)];

    #[test]
    fn a_corner_that_puts_the_mouse_back_is_shaken() {
        let mut corners = Corners::default();
        assert_eq!(corners.moved((3.5, 2.25), 100, SIZE), Means::Moved);
        assert_eq!(corners.moved((0.0, 0.0), 108, SIZE), Means::Moved, "the player is in the corner");
        assert_eq!(corners.moved((1.0, 1.0), 100, SIZE), Means::Shake(SHAKE));
        // The player goes on pushing before the desktop has done that.
        assert_eq!(corners.moved((0.0, 0.0), 116, SIZE), Means::Moved);
        assert_eq!(corners.moved((1.0, 1.0), 116, SIZE), Means::Shake(SHAKE), "a quick mouse has the same time");
        for at in [SHAKE, SHAKE].concat() {
            assert_eq!(corners.moved(at, 108, SIZE), Means::Nothing, "the game never hears of that");
        }
        corners.came((0.0, 0.0), SIZE);
        assert_eq!(corners.moved((1.0, 1.0), 108, SIZE), Means::Shake(SHAKE), "it came right into the corner");
    }

    #[test]
    fn our_own_movements_are_not_the_players() {
        let mut corners = Corners::default();
        for n in 0..100 {
            // The clock starts again at 0 now and then.
            let now = (u32::MAX - 50).wrapping_add(n * 8);
            let before = now.wrapping_sub(8);
            assert_eq!(corners.moved((1919.0, 1079.0), now, SIZE), Means::Moved);
            let Means::Shake([away, back]) = corners.moved((1918.0, 1078.0), before, SIZE) else { panic!("not seen") };
            assert_eq!((away, back), ((1903.0, 1063.0), (1917.0, 1077.0)));
            for at in [away, back] {
                assert_eq!(corners.moved(at, before, SIZE), Means::Nothing);
            }
        }
        assert!(corners.asked.is_empty());
        assert_eq!(corners.moved((1917.0, 1077.0), 2000, SIZE), Means::Moved, "the player goes away");
    }

    #[test]
    fn a_slow_hand_is_not_the_desktop() {
        let mut corners = Corners::default();
        for (from, to) in [((1919.0, 540.0), (1918.0, 540.0)), ((960.0, 0.0), (960.0, 1.0)), ((0.0, 0.0), (1.0, 1.0))] {
            corners.moved((900.0, 500.0), 1000, SIZE);
            assert_eq!(corners.moved(from, 1008, SIZE), Means::Moved);
            assert_eq!(corners.moved(to, 1016, SIZE), Means::Moved, "one dot back from {from:?}");
        }
    }

    #[test]
    fn at_an_edge_the_mouse_goes_along_it() {
        let mut corners = Corners::default();
        corners.moved((900.4, 0.0), 50, SIZE);
        assert_eq!(corners.moved((900.0, 1.0), 42, SIZE), Means::Shake([(931.0, 2.0), (900.0, 2.0)]));
        corners.came((1919.0, 1060.0), SIZE);
        assert_eq!(corners.moved((1918.0, 1060.0), 42, SIZE), Means::Shake([(1917.0, 1029.0), (1917.0, 1060.0)]));
        corners.came((0.0, 500.0), SIZE);
        assert_eq!(corners.moved((1.0, 501.0), 42, SIZE), Means::Moved, "KWin only puts it back straight");
        for (x, y) in (0..1920).map(|x| (x, 1079)).chain((0..1080).map(|y| (0, y))) {
            let [away, back] = shake((x, y), SIZE);
            let far = (away.0 - f64::from(x)).abs() + (away.1 - f64::from(y)).abs();
            assert!(far > 30.0 && way(round(away), SIZE) == (0, 0) && way(round(back), SIZE) == (0, 0), "{x} {y}");
        }
    }

    #[test]
    fn a_corner_that_does_nothing_is_left_alone() {
        let mut corners = Corners::default();
        let places =
            [(1919.0, 0.0), (1919.0, 0.0), (1916.5, 1.0), (1919.0, 0.4), (1917.2, 2.0), (0.0, 0.0), (900.0, 500.0)];
        for (time, at) in (0..).step_by(8).zip(places) {
            assert_eq!(corners.moved(at, time, SIZE), Means::Moved, "{at:?}");
        }
    }

    #[test]
    fn a_desktop_that_does_not_listen_costs_nothing() {
        let mut corners = Corners::default();
        for n in 1..1000 {
            corners.moved((f64::from(n), 0.0), n * 8, SIZE);
            corners.moved((f64::from(n), 1.0), n * 8 - 8, SIZE);
            assert!(corners.asked.len() <= MOST);
        }
    }

    #[test]
    fn far_enough_for_kwin_and_back_in_the_game() {
        let mut all = Corners::default();
        for (n, corner) in corners(SIZE).into_iter().enumerate() {
            let at = (f64::from(corner.0), f64::from(corner.1));
            all.learn(n, Does::Something, SIZE);
            let Some(Sent::Now([away, back])) = all.sent_on(at, SIZE) else { panic!("a corner is ours") };
            assert!((away.0 - at.0).abs() + (away.1 - at.1).abs() > 30.0, "{away:?}");
            assert!(around(n, SIZE)[1].contains(away.0, away.1), "it stays ours there");
            assert_eq!(all.sent_on(back, SIZE), None, "the game has it again");
            let Some(Sent::IfItRests(beside)) = all.sent_on(away, SIZE) else { panic!("that dot is ours too") };
            assert_eq!(all.sent_on(beside, SIZE), None);
        }
        assert_eq!(all.sent_on((1.9, 1.9), SIZE), all.sent_on((0.0, 0.0), SIZE));
        assert_eq!((all.sent_on((900.0, 0.0), SIZE), all.sent_on((3.0, 0.0), SIZE)), (None, None));
        assert_eq!(all.ours(SIZE).iter().map(|place| place.w * place.h).sum::<i32>(), 20, "nobody misses so few dots");
    }

    #[test]
    fn a_dead_corner_belongs_to_the_game() {
        let mut all = Corners::default();
        let sent = |all: &mut Corners, from: At| match all.sent_on(from, SIZE) {
            Some(Sent::Now(places)) => places,
            other => panic!("{other:?}"),
        };
        // KWin puts it back first: this one does something.
        all.came((0.0, 0.0), SIZE);
        let [away, back] = sent(&mut all, (0.0, 0.0));
        assert_eq!((away, back), (SHAKE[0], (0.0, 0.0)), "perhaps the player wants to be exactly there");
        assert_eq!(all.finds((1.0, 1.0), SIZE), Some(Found::Alive(SHAKE)));
        for at in [away, back, (1.0, 1.0), away] {
            assert_eq!(all.finds(at, SIZE), None, "that comes from before");
        }
        assert_eq!(sent(&mut all, (0.0, 0.0)), SHAKE, "now we know it, and it goes quicker");
        assert_eq!((all.finds((1.0, 1.0), SIZE), all.finds(away, SIZE)), (None, None));
        // It only came near.
        let [away, _] = sent(&mut all, (1918.0, 1.0));
        assert_eq!(all.finds(away, SIZE), None);
        assert_eq!(all.ours(SIZE).len(), 8);
        let [away, back] = sent(&mut all, (1919.0, 0.2));
        assert_eq!(back, (1919.0, 0.2));
        assert_eq!(all.finds((1919.0, 0.0), SIZE), None, "the player still pushes");
        assert_eq!(all.finds(away, SIZE), Some(Found::Dead(back)));
        assert_eq!(all.ours(SIZE), [0, 2, 3].map(|n| around(n, SIZE)).concat());
        // The player switched that one off.
        sent(&mut all, (0.0, 0.0));
        assert_eq!(all.finds(SHAKE[0], SIZE), Some(Found::Dead((0.0, 0.0))));
        assert_eq!(all.ours((2560, 1440)).len(), 8, "another screen");
    }
}
