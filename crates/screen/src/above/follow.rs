//! The other way for the real mouse, for every picture that no glass (`glass.rs`) fits, and for our own window. The
//! game's own window goes along with the mouse below our picture, so that the dot that the player points at always lies
//! right under the pointer. Our surface lets the mouse through there, and the game gets it from the desktop itself.
//!
//! Only KWin can do it in time: its script (`above.js`) hears of a movement before the game does, and moves the window
//! then. We only tell it the numbers. The quickest way to do that is the name of a tiny window of ours: a script hears
//! when a window gets another name, about one thousandth of a second later.
use anyhow::Result;
use serde::Serialize;
use shiocore::Rect;

use super::x::X;

/// How the game's windows go along with the mouse. All places are in dots of the X server.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Path {
    /// The game's window, and its boxes. They all move together.
    pub windows: Vec<u32>,
    /// How big the game's window is. If it has another size already, it must not be moved: all of this is for the old one.
    size: [i32; 2],
    /// Our picture: its corner and its size.
    place: [f64; 2],
    long: [f64; 2],
    /// What it shows: how big that is in the game, and where it begins in the game's window.
    own: [i32; 2],
    cut: [i32; 2],
    /// Dots of the X server for one of the desktop.
    times: f64,
    /// Our picture covers the whole screen. So nothing that it covers may get the mouse, such as a panel.
    lift: bool,
    /// Where the window goes when all of this is over.
    pub home: [i32; 2],
    /// The game turns its view right now, or it has to read a click. Then its window has to stand still.
    stays: bool,
    /// And exactly here. None: where it is.
    at: Option<[i32; 2]>,
}

/// The game's window stands still in a corner, because the glass wants it there. The script in KWin brings it home if
/// our program dies meanwhile.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Corner {
    windows: [u32; 1],
    /// Where it stands now, in dots of the desktop. If it is somewhere else later, somebody else moved it.
    put: At,
    home: [i32; 2],
    times: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
struct At {
    x: f64,
    y: f64,
}

impl Corner {
    pub fn new(window: u32, at: (i32, i32), home: (i32, i32), times: f64) -> Self {
        let put = At { x: f64::from(at.0) / times, y: f64::from(at.1) / times };
        Self { windows: [window], put, home: [home.0, home.1], times }
    }
}

/// A dot on our picture, and the dot of the game that it shows.
fn on_picture(at: i32, start: f64, long: f64, own: i32) -> (i32, i32) {
    // Beside the picture the nearest dot of it counts. The script calculates in the same way.
    let (first, last) = ((start - 0.5).ceil() as i32, (start + long - 0.5).ceil() as i32 - 1);
    let at = at.min(last).max(first);
    let dot = ((f64::from(at) + 0.5 - start) * f64::from(own) / long).floor() as i32;
    (at, dot.min(own - 1).max(0))
}

impl Path {
    /// `picture`: ours. `area`: what it shows. `main`: the game's window. `times`: see above.
    pub fn new(picture: ([f64; 2], [f64; 2]), area: &Rect, main: &Rect, times: f64, lift: bool) -> Self {
        Self {
            windows: Vec::new(),
            size: [main.w, main.h],
            place: picture.0,
            long: picture.1.map(|long| long.max(1.0)),
            own: [area.w.max(1), area.h.max(1)],
            cut: [area.x - main.x, area.y - main.y],
            times,
            lift,
            home: [main.x, main.y],
            stays: false,
            at: None,
        }
    }

    /// The same, but the window stands still now, or goes along again.
    pub fn with(&self, stays: bool) -> Self {
        Self { stays, at: None, ..self.clone() }
    }
    /// It goes to this place, and stands still there.
    pub fn still_at(&self, at: (i32, i32)) -> Self {
        Self { stays: true, at: Some([at.0, at.1]), ..self.clone() }
    }

    pub fn stands_still(&self) -> bool {
        self.stays
    }

    fn one(&self, at: i32, n: usize) -> (i32, i32) {
        on_picture(at, self.place[n], self.long[n], self.own[n])
    }

    /// Where the game's window has to stand when the mouse is at this dot of the screen.
    pub fn stand(&self, mouse: (i32, i32)) -> (i32, i32) {
        let one = |at: i32, n: usize| {
            let (at, dot) = self.one(at, n);
            at - dot - self.cut[n]
        };
        (one(mouse.0, 0), one(mouse.1, 1))
    }

    /// The script knows the mouse only in whole dots of the desktop. So its window can stand so far beside.
    pub fn slack(&self) -> i32 {
        self.times.ceil() as i32
    }
    /// How far the window stands from where the script puts it when the mouse is at this dot of the screen.
    pub fn strays(&self, window: (i32, i32), mouse: (i32, i32)) -> i32 {
        let right = self.stand(mouse);
        (right.0 - window.0).abs().max((right.1 - window.1).abs())
    }

    /// The window stands here, and the mouse is at this dot of the screen. Where should the game see its pointer? None:
    /// the mouse is not over the picture.
    pub fn pointer(&self, window: (i32, i32), mouse: (i32, i32)) -> Option<(i32, i32)> {
        let one = |window: i32, mouse: i32, n: usize| {
            let (at, dot) = self.one(mouse, n);
            (at == mouse).then_some(window + self.cut[n] + dot)
        };
        Some((one(window.0, mouse.0, 0)?, one(window.1, mouse.1, 1)?))
    }

    /// The same, but if the mouse is beside the picture, the nearest dot counts.
    pub fn nearest(&self, window: (i32, i32), mouse: (i32, i32)) -> (i32, i32) {
        let one = |window: i32, mouse: i32, n: usize| window + self.cut[n] + self.one(mouse, n).1;
        (one(window.0, mouse.0, 0), one(window.1, mouse.1, 1))
    }

    /// The window stands somewhere on this way. Otherwise somebody else moved it.
    pub fn leads_to(&self, (x, y): (i32, i32)) -> bool {
        let (first, last) = (self.stand((i32::MIN / 2, i32::MIN / 2)), self.stand((i32::MAX / 2, i32::MAX / 2)));
        let between = |at: i32, a: i32, b: i32| (a.min(b)..=a.max(b)).contains(&at);
        between(x, first.0, last.0) && between(y, first.1, last.1)
    }
    /// The same, and it is as big as it was then.
    pub fn leads_back_to(&self, window: &Rect) -> bool {
        self.size == [window.w, window.h] && self.leads_to((window.x, window.y))
    }
}

/// What the tiny window is called. The script in KWin knows it by this name.
fn name() -> String {
    format!("shiocore-note-{}", std::process::id())
}

/// Tells the script in KWin how the game's windows go along, or that this is over.
#[derive(Default)]
pub struct Note {
    window: Option<u32>,
    /// See `nudge`.
    dot: Option<u32>,
}

impl Note {
    /// A `Path` or a `Corner`.
    pub fn write(&mut self, x: &X, what: Option<&impl Serialize>) -> Result<()> {
        let words = what.map(serde_json::to_string).transpose()?.unwrap_or_else(|| "nothing".into());
        match self.window {
            Some(window) => x.name_window(window, &words, &name())?,
            None if what.is_some() => self.window = Some(x.tiny_window(&words, &name())?),
            None => {}
        }
        x.flush()
    }

    /// The desktop only looks whose mouse it is when the mouse moves or a new window comes. So a new window comes, a
    /// single dot beside the screen.
    pub fn nudge(&mut self, x: &X) -> Result<()> {
        if let Some(old) = self.dot.take() {
            x.take_away(old)?;
        }
        self.dot = Some(x.tiny_window("", "")?);
        x.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shiocore::sizes;

    /// A game of 640x480 in full screen, with black edges.
    fn path() -> Path {
        let (area, main) = (Rect::new(500, 319, 640, 480), Rect::new(500, 300, 640, 499));
        Path::new(([240.0, 0.0], [1440.0, 1080.0]), &area, &main, 1.0, true)
    }

    #[test]
    fn the_pointer_is_always_over_the_dot_that_the_picture_shows() {
        let (path, place) = (path(), Rect::new(240, 0, 1440, 1080));
        for x in 240..1680 {
            let y = (x * 7) % 1080;
            let window = path.stand((x, y));
            let shown = sizes::into_game(&place, (640, 480), (f64::from(x) + 0.5, f64::from(y) + 0.5));
            let dot = (x - window.0, y - window.1 - 19);
            assert_eq!(dot, (shown.0.floor() as i32, shown.1.floor() as i32), "at {x}, {y}");
            assert_eq!(path.pointer(window, (x, y)), Some((x, y)));
            assert!(path.leads_to(window));
        }
    }

    #[test]
    fn the_window_never_looks_out_from_under_the_picture() {
        let path = path();
        for mouse in [(-50, -50), (0, 0), (240, 0), (900, 500), (1679, 1079), (5000, 5000)] {
            let (x, y) = path.stand(mouse);
            assert!(x >= 240 && x + 640 <= 1680 && y >= -19 && y + 499 <= 1080, "{mouse:?}: {x}, {y}");
        }
        assert_eq!(path.pointer((240, 0), (100, 100)), None);
        assert!(!path.leads_to((100, 100)) && !path.leads_to((1041, 0)));
    }

    #[test]
    fn a_window_that_stands_a_dot_beside_it_gets_the_right_pointer_too() {
        let path = path();
        // The script only knows the mouse in whole dots, and can round it up.
        let (x, y) = path.stand((901, 500));
        let dot = |window: i32, at: i32| at - window;
        let right = path.pointer((x, y), (900, 500)).unwrap();
        assert_eq!(dot(x, right.0), dot(path.stand((900, 500)).0, 900));
    }

    #[test]
    fn a_click_that_ended_beside_the_picture_gets_its_nearest_dot() {
        let (path, window) = (path(), (500, 281));
        assert_eq!(path.nearest(window, (900, 500)), path.pointer(window, (900, 500)).unwrap());
        assert_eq!(path.nearest(window, (100, 500)), path.pointer(window, (240, 500)).unwrap());
        assert_eq!(path.nearest(window, (5000, 5000)), (500 + 639, 281 + 19 + 479));
    }

    #[test]
    fn a_window_only_fits_to_one_place_of_the_mouse() {
        let path = path();
        let window = path.stand((1300, 800));
        assert_eq!(path.strays(window, (1300, 800)), 0);
        assert!(path.strays(window, (1301, 801)) <= path.slack());
        assert!(path.strays(window, (1310, 800)) > path.slack() && path.strays(window, (900, 700)) > 100);
    }

    #[test]
    fn a_window_that_stands_still_is_on_the_same_way() {
        let (moves, stands) = (path(), path().with(true));
        assert!(stands.stands_still() && !moves.stands_still() && stands != moves);
        assert_eq!(stands.with(false), moves);
        let there = moves.still_at((300, 20));
        assert!(there.stands_still() && there != stands && there.with(true) == stands && there.with(false) == moves);
    }

    #[test]
    fn the_script_gets_all_numbers() {
        let mut path = path();
        path.windows = vec![7, 9];
        let words: serde_json::Value = serde_json::from_str(&serde_json::to_string(&path).unwrap()).unwrap();
        assert_eq!(words["windows"], serde_json::json!([7, 9]));
        assert_eq!(words["cut"], serde_json::json!([0, 19]));
        assert_eq!((words["times"].as_f64(), words["lift"].as_bool()), (Some(1.0), Some(true)));
    }
}
