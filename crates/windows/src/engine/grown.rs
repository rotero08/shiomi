//! Old programs do not know that the desktop is set to 150 %. Then Windows itself makes their windows bigger, and tells them
//! the mouse in their own dots. Only numbers here. The rules were measured with test programs, see `docs/WINDOWS.md`.
use shiocore::{
    Rect,
    find::Look,
    stretch::{At, Between, Mix, Span, Way},
};

use super::{
    layout,
    screens::Screen,
    seen::{Point, Seen},
};

/// Windows mixes the dots in the simplest way. But at 200 or 300 % each of them only becomes a block.
const LINES: Way = Way::new(Mix::Lines, At::Middle, false);
const BLOCKS: Way = Way::new(Mix::Repeat(Between::Next), At::Middle, false);

/// The window of such a program. The first number of two is for across, the second one for down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    /// So many dots of the desktop for one of its own.
    pub times: f64,
    /// Its inside as the program itself counts it.
    pub inside: Rect,
    /// Where Windows says that the inside begins. The mouse is counted from there.
    told: Point,
    /// Where it really begins. That can be one dot further, and also between two dots.
    begins: [f64; 2],
    /// So big each of its dots is drawn. Nearly the same as `times`, because Windows also rounds the size of the window.
    dot: [f64; 2],
}

impl Own {
    /// `outer`, `told`: the whole window and the corner of its inside, in dots of the desktop. `window`, `inside`: both as
    /// the program counts them. `framed`: Windows draws title and edge of it.
    pub fn new(times: f64, (outer, told): (&Rect, Point), (window, inside): (&Rect, Rect), framed: bool) -> Self {
        let one = |(corner, long): (i32, i32), (first, all): (i32, i32), (at, wide): (i32, i32)| {
            let (before, wide) = (f64::from(at - first), f64::from(wide.max(1)));
            // Windows draws the edge in dots of the screen, and the inside begins at the next whole dot after it.
            let whole = || ((before * times).ceil(), (wide * times).round().max(1.0) / wide);
            // Without that, everything is made bigger in one piece.
            let dot = f64::from(long.max(1)) / f64::from(all.max(1));
            let (before, dot) = if framed { whole() } else { (before * dot, dot) };
            (f64::from(corner) + before, dot)
        };
        let across = one((outer.x, outer.w), (window.x, window.w), (inside.x, inside.w));
        let down = one((outer.y, outer.h), (window.y, window.h), (inside.y, inside.h));
        Self { times, inside, told, begins: [across.0, down.0], dot: [across.1, down.1] }
    }

    /// Where such a window may be drawn some day. That is only good for working out places.
    pub fn plain(times: f64, inside: &Rect) -> Self {
        let (told, begins) = ((inside.x, inside.y), [inside.x.into(), inside.y.into()]);
        Self { times, inside: *inside, told, begins, dot: [times; 2] }
    }

    /// Where a part of the window is drawn, as the program counts it. Only the whole dots of the desktop.
    pub fn drawn(&self, part: &Rect) -> Rect {
        let one = |way: usize, from: i32, long: i32| {
            let at = |own: i32| self.begins[way] + f64::from(own) * self.dot[way];
            let (first, end) = ((at(from) - 0.01).ceil() as i32, (at(from + long) + 0.01).floor() as i32);
            (first, (end - first).max(0))
        };
        let (x, w) = one(0, part.x - self.inside.x, part.w);
        let (y, h) = one(1, part.y - self.inside.y, part.h);
        Rect::new(x, y, w, h)
    }

    /// Where the inside of another window of this program belongs, so that its dots lie on the dots of this one. Windows
    /// rounds the place of each window for itself, so one sees it up to a dot beside that.
    pub fn place_of(&self, other: &Self) -> Point {
        let one = |way: usize, dots: i32| (self.begins[way] + f64::from(dots) * self.dot[way]).round() as i32;
        (one(0, other.inside.x - self.inside.x), one(1, other.inside.y - self.inside.y))
    }
}

/// How Windows makes a window bigger, in one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grown {
    pub times: f64,
    /// These three as in `Own`.
    told: i32,
    begins: f64,
    dot: f64,
    /// The corner of its screen. From there Windows counts the mouse.
    screen: i32,
}

/// The screen for which Windows draws this window. When it lies on two of them, that is not always the one with most of it.
fn screen_of<'a>(window: &Seen, screens: &'a [Screen]) -> Option<&'a Screen> {
    let same = |screen: &&Screen| window.drawn_for().is_none_or(|scale| scale == screen.scale);
    layout::most(screens.iter().filter(same), &window.frame).or_else(|| layout::of(screens, &window.frame))
}

/// Across and down. None: the program counts in the dots of the screen, as new ones do.
pub fn grown(window: &Seen, screens: &[Screen]) -> Option<[Grown; 2]> {
    let (own, screen) = (window.own?, screen_of(window, screens)?.place);
    let one = |way: usize, told, screen| {
        let (begins, dot) = (own.begins[way], own.dot[way]);
        Grown { times: own.times, told, begins, dot, screen }
    };
    Some([one(0, own.told.0, screen.x), one(1, own.told.1, screen.y)])
}

impl Grown {
    /// The dot of the program at this place of the desktop, counted from the corner of its screen.
    fn own(&self, at: i32) -> f64 {
        (f64::from(at - self.screen) / self.times).round()
    }
    /// The place that Windows takes for this dot.
    fn place(&self, own: f64) -> i32 {
        self.screen + (own * self.times).round() as i32
    }

    /// `seen`: a place in the picture of the window, also between two dots. The answer: where the mouse has to be, so that
    /// the program hears exactly the dot that one sees there.
    pub fn aim(&self, seen: f64) -> i32 {
        self.place(self.own(self.told) + ((seen - self.begins) / self.dot).floor())
    }
    /// The way back: where the middle of the dot is seen that the program hears when the mouse is there.
    pub fn middle(&self, at: i32) -> f64 {
        self.begins + (self.own(at) - self.own(self.told) + 0.5) * self.dot
    }

    /// The dots of the program that are seen in this part of the desktop. The first and the last one may be cut.
    fn span(&self, from: i32, long: i32) -> Span {
        let own = |at: i32| (f64::from(at) - self.begins) / self.dot;
        // A place between two dots is only a rounding mistake if it is that near.
        let (first, end) = ((own(from) + 0.01).floor(), (own(from + long) - 0.01).ceil());
        let small = (end - first).max(1.0);
        let start = self.begins - f64::from(from) + first * self.dot;
        Span { small: small as usize, big: long as usize, start, long: small * self.dot }
    }
}

/// What Windows did to the picture of such a window. `part`: the place on the desktop that the picture shows.
pub fn look([across, down]: [Grown; 2], part: &Rect) -> Look {
    let spans = [across.span(part.x, part.w), down.span(part.y, part.h)];
    let place = Rect { x: 0, y: 0, ..*part };
    let own = (spans[0].small as u32, spans[1].small as u32);
    let way = if across.times.fract() == 0.0 { BLOCKS } else { LINES };
    Look { place, own, way: Some((way, spans)), sure: true, room: place }
}

/// The nearest place where such a window can stand, because its program can only count whole dots. `to`: the corner of what
/// one sees of the window.
pub fn nearest(window: &Seen, screens: &[Screen], to: Point) -> Point {
    let Some([across, down]) = grown(window, screens) else { return to };
    let one = |grown: Grown, to: i32, edge: i32| grown.place(grown.own(to + edge)) - edge;
    (one(across, to.0, window.edge.0), one(down, to.1, window.edge.1))
}

/// So big our own window has to be, so that it surely hides this one. An old program's window can only stand at every second
/// dot or so, and then ours needs some room around it.
pub fn size_to_hide(window: &Seen, screens: &[Screen]) -> (i32, i32) {
    let step = grown(window, screens).map_or(0.0, |[across, _]| across.times);
    let more = 2 * (step / 2.0).ceil() as i32;
    (window.frame.w + more, window.frame.h + more)
}

/// For tests: the same window, if its program does not know that the desktop is set to this. Its inside is where Windows says.
#[cfg(test)]
pub fn old(window: Seen, scale: f64) -> Seen {
    let own = |real: &Rect| {
        let [x, y, w, h] = [real.x, real.y, real.w, real.h].map(|real| (f64::from(real) / scale).round() as i32);
        Rect::new(x, y, w, h)
    };
    let (outer, told) = (window.outer(), (window.inside.x, window.inside.y));
    let new = Own::new(scale, (&outer, told), (&own(&outer), own(&window.inside)), true);
    let inside = new.drawn(&new.inside);
    let menu = window.menu.map(|menu| Rect { y: menu.y + inside.y - told.1, ..menu });
    Seen { inside, menu, knows: Some(1.0), own: (scale != 1.0).then_some(new), ..window }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(scale: f64) -> [Screen; 1] {
        [Screen { place: Rect::new(0, 0, 1920, 1080), scale, ..Screen::default() }]
    }
    fn window(x: i32, y: i32, scale: f64) -> Seen {
        let inside = Rect::new(x + 10, y + 64, 1600, 900);
        old(Seen { frame: Rect::new(x + 9, y, 1602, 965), inside, edge: (-9, 0), ..Seen::default() }, scale)
    }

    /// The picture of a test program begins where it was measured, for windows with and without an edge of Windows.
    #[test]
    fn its_picture_begins_where_windows_draws_it() {
        type Four = (i32, i32, i32, i32);
        // The scale, the edge, the window and its inside as we hear it, and both as the program hears it. Then where the
        // inside really begins, and how big it is there.
        type Case = (f64, bool, (Four, Point), (Four, Four), (f64, f64), (f64, f64));
        let (menu, line, bare, sunk) = ((717, 480), (703, 423), (701, 421), (721, 464));
        let inside = |x, y| (x, y, bare.0, bare.1);
        let measured: [Case; 14] = [
            (
                1.5,
                true,
                ((150, 90, 1076, 720), (162, 167)),
                ((100, 60, menu.0, menu.1), inside(108, 111)),
                (162.0, 167.0),
                (1052.0, 632.0),
            ),
            (
                1.5,
                true,
                ((152, 92, 1076, 720), (164, 168)),
                ((101, 61, menu.0, menu.1), inside(109, 112)),
                (164.0, 169.0),
                (1052.0, 632.0),
            ),
            (
                1.5,
                true,
                ((153, 93, 1076, 720), (165, 170)),
                ((102, 62, menu.0, menu.1), inside(110, 113)),
                (165.0, 170.0),
                (1052.0, 632.0),
            ),
            (
                1.25,
                true,
                ((151, 91, 896, 600), (161, 155)),
                ((121, 73, menu.0, menu.1), inside(129, 124)),
                (161.0, 155.0),
                (876.0, 526.0),
            ),
            (
                1.25,
                true,
                ((153, 93, 896, 600), (163, 156)),
                ((122, 74, menu.0, menu.1), inside(130, 125)),
                (163.0, 157.0),
                (876.0, 526.0),
            ),
            (
                1.25,
                true,
                ((151, 91, 901, 580), (164, 133)),
                ((121, 73, sunk.0, sunk.1), inside(131, 106)),
                (164.0, 133.0),
                (876.0, 526.0),
            ),
            (
                1.75,
                true,
                ((151, 89, 1255, 840), (165, 179)),
                ((86, 51, menu.0, menu.1), inside(94, 102)),
                (165.0, 179.0),
                (1227.0, 737.0),
            ),
            (
                1.75,
                true,
                ((151, 91, 1255, 840), (165, 180)),
                ((86, 52, menu.0, menu.1), inside(94, 103)),
                (165.0, 181.0),
                (1227.0, 737.0),
            ),
            (
                2.25,
                true,
                ((151, 90, 1613, 1080), (169, 205)),
                ((67, 40, menu.0, menu.1), inside(75, 91)),
                (169.0, 205.0),
                (1577.0, 947.0),
            ),
            (
                2.5,
                true,
                ((153, 93, 1793, 1200), (173, 220)),
                ((61, 37, menu.0, menu.1), inside(69, 88)),
                (173.0, 221.0),
                (1753.0, 1053.0),
            ),
            (
                1.5,
                false,
                ((152, 92, 1055, 635), (153, 93)),
                ((101, 61, line.0, line.1), inside(102, 62)),
                (153.5, 93.5),
                (1052.0, 632.0),
            ),
            (
                1.25,
                false,
                ((151, 91, 879, 529), (153, 93)),
                ((121, 73, line.0, line.1), inside(122, 74)),
                (152.25, 92.25),
                (876.5, 526.5),
            ),
            (
                1.5,
                false,
                ((152, 92, 1052, 632), (152, 92)),
                ((101, 61, bare.0, bare.1), inside(101, 61)),
                (152.0, 92.0),
                (1052.0, 632.0),
            ),
            (
                1.25,
                false,
                ((153, 93, 876, 526), (153, 93)),
                ((122, 74, bare.0, bare.1), inside(122, 74)),
                (153.0, 93.0),
                (876.0, 526.0),
            ),
        ];
        let rect = |(x, y, w, h): Four| Rect::new(x, y, w, h);
        for (scale, framed, (outer, told), (window, inside), begins, size) in measured {
            let own = Own::new(scale, (&rect(outer), told), (&rect(window), rect(inside)), framed);
            let long = [own.dot[0] * f64::from(inside.2), own.dot[1] * f64::from(inside.3)];
            let near = |one: f64, other: f64| (one - other).abs() < 0.05;
            assert!(near(own.begins[0], begins.0) && near(own.begins[1], begins.1), "{outer:?} at {scale}: {own:?}");
            assert!((long[0] - size.0).abs() < 0.5 && (long[1] - size.1).abs() < 0.5, "{outer:?} at {scale}: {long:?}");
            // Nothing of its edge is taken for a part of the picture.
            let drawn = own.drawn(&own.inside);
            assert!(f64::from(drawn.x) > begins.0 - 0.1 && f64::from(drawn.right()) < begins.0 + long[0] + 0.1);
        }
    }

    /// Where a window really stood in the test Windows after somebody asked for a place, both with the invisible edge.
    #[test]
    fn a_window_stands_where_windows_puts_it() {
        let measured = [
            (1.25, [(134, 134), (136, 136), (137, 138), (138, 138), (139, 139), (77, 78), (12, 13), (33, 33)]),
            (1.5, [(134, 134), (136, 137), (138, 138), (139, 140), (76, 77), (79, 80), (12, 12), (33, 33)]),
        ];
        for (scale, places) in measured {
            for (asked, stood) in places {
                let to = nearest(&window(100, 100, scale), &screen(scale), (asked + 9, asked));
                assert_eq!(to, (stood + 9, stood), "asked for {asked} at {scale}");
            }
        }
        assert_eq!(nearest(&window(100, 100, 1.0), &screen(1.0), (137, 78)), (137, 78));
    }

    /// Its picture is stretched from the corner of its inside, and the menu bar above that is part of it.
    #[test]
    fn its_picture_can_be_taken_back() {
        let both = grown(&window(125, 75, 1.25), &screen(1.25)).unwrap();
        let whole = look(both, &Rect::new(135, 114, 1600, 925));
        assert_eq!((whole.own, whole.content()), ((1280, 740), (1600, 925)));
        assert_eq!(whole.way, Some((LINES, [Span::new(1280, 1600), Span::new(740, 925)])));
        // At 200 % nothing is mixed.
        let twice = look(grown(&window(100, 100, 2.0), &screen(2.0)).unwrap(), &Rect::new(110, 164, 1600, 900));
        assert_eq!((twice.own, twice.way.unwrap().0), ((800, 450), BLOCKS));
        // The player has cut something off, in the middle of a dot.
        let cut = look(both, &Rect::new(137, 114, 1590, 925));
        let across = cut.way.unwrap().1[0];
        assert_eq!((across.small, across.big, across.start, across.long), (1273, 1590, -0.75, 1591.25));
    }

    /// What the test program heard for each dot of the screen, from the corner of its inside.
    #[test]
    fn the_mouse_is_counted_as_windows_does() {
        let measured = [
            (1.25, 144, [0, 1, 2, 3, 3, 4, 5, 6, 7, 7, 8, 9, 10, 11, 11]),
            (1.25, 148, [0, 1, 2, 3, 4, 4, 5, 6, 7, 8, 8, 9, 10, 11, 12]),
            (1.5, 147, [0, 1, 1, 2, 3, 3, 4, 5, 5, 6, 7, 7, 8, 9, 9]),
        ];
        for (scale, inside, heard) in measured {
            let [across, _] = grown(&window(inside - 10, 75, scale), &screen(scale)).unwrap();
            for (at, dot) in (inside..).zip(heard) {
                assert_eq!(across.own(at) - across.own(inside), f64::from(dot), "{at} at {scale}");
                // The middle of this dot is seen inside of it, and from there the way leads to the same dot.
                let middle = across.middle(at);
                assert_eq!(across.own(across.aim(middle)), across.own(at));
            }
        }
    }

    #[test]
    fn new_programs_count_as_the_screen() {
        assert_eq!(grown(&window(100, 100, 1.0), &screen(1.5)), None);
        assert_eq!(grown(&window(100, 100, 1.5), &[]), None);
    }
}
