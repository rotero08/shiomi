//! What a program and the engine say to each other: one line of JSON for each message, over a socket in a private
//! folder.
use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    sizes::{self, Rect},
    wish::{Model, Wish},
};

/// Names of the files in the private folder.
pub const SOCKET: &str = "socket";
pub const START: &str = "start.json";
pub const LOG: &str = "engine.log";
/// The one of an engine that broke, before a new one took over.
pub const LOG_BEFORE: &str = "engine-before.log";
/// Why an engine does not start over a game that has just ended.
pub const GAME_IS_GONE: &str = "the game's window is gone";
/// So high is the upper edge of a picture, in dots of the desktop. At the top of the screen the pointer stops by
/// itself, in a window it has to be found.
const EDGE_OF_SCREEN: f64 = 2.0;
const EDGE_OF_WINDOW: f64 = 10.0;
/// No honest message is longer.
pub const LONGEST: u64 = 1 << 20;

/// What the engine has to know before it starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Private folder for this one start. It must exist. The socket and the log file lie in it.
    pub folder: PathBuf,
    /// For a game that runs on the desktop already: its window, from `windows()`. Our picture then lies over that
    /// window. None: a game is started afterwards, on a screen of its own.
    pub window: Option<u32>,
    /// Class (app id) of our window. Other programs find the game by it.
    pub class: String,
    /// Title of our window. None: always the title of the game's own window.
    pub title: Option<String>,
    pub wish: Wish,
    pub keys: Keys,
    /// How big the game believes its screen is. None: the usual size. `Event::Screen` tells what is better for a game.
    pub screen: Option<(u32, u32)>,
    /// For a game that runs already: did `Event::Turns` come for it before?
    pub turns: bool,
    /// The engine's program. None: beside this program, then in PATH.
    pub program: Option<PathBuf>,
    /// The graphics card that makes the picture bigger: its `id` from `cards()`. None: the one that the desktop uses.
    /// That one is also taken if this one is gone. A game with a screen of its own shows its pictures through this card
    /// too.
    pub card: Option<String>,
    /// More settings for the graphics driver. They count for the engine and the game's screen. The game gets its own
    /// from you.
    pub driver: BTreeMap<String, String>,
    /// The desktop's permission to bring our window to the front (XDG_ACTIVATION_TOKEN), if you have one.
    pub token: Option<String>,
}

/// A window on the desktop that can be enlarged while it runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenWindow {
    /// Its number, for `Options::window`.
    pub window: u32,
    /// It stays the same at every start of the same game, so settings can be found by it.
    pub class: String,
    pub title: String,
    /// The file of the program, if somebody may know it.
    pub program: Option<String>,
    /// Its process, for finding out how it was started.
    pub process: Option<u32>,
    pub w: i32,
    pub h: i32,
    /// It, or one of its boxes, has the keyboard right now.
    pub front: bool,
}

/// Keys that work while the game is in front, written like "Super+U". The game does not get them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    /// Makes the game big and normal again. The engine does it by itself and tells it as `Event::Wished`.
    pub on: Option<String>,
    /// Between full screen and window. The engine does it by itself too.
    pub full_screen: Option<String>,
    /// Keys that only you need. They come as `Event::Key`.
    pub others: Vec<String>,
}

/// From the program to the engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Wish(Wish),
    Keys(Keys),
    /// Writes the picture as plain RGBA dots into this file of the private folder. The answer is `Event::Picture`.
    Picture {
        shown: bool,
        file: String,
    },
    /// Makes our window small, as its button does.
    Minimise,
    /// Brings our window to the front, with the desktop's permission for it (an activation token).
    Front(String),
    /// Asks the game to close, as the X button of its window does.
    Close,
    /// Ends the engine at once. A game inside it ends too.
    Stop,
    /// Sends `Event::Speed` once a second, or stops doing it.
    Speed(bool),
    /// For tests and for reports of faults: the answer is `Event::Report`.
    Report,
}

/// From the engine to the program.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// A game can be started now, with all of this in its environment: `DISPLAY`, what it needs for typing Japanese,
    /// and what keeps programs away from the desktop's own Wayland server.
    Ready {
        environment: BTreeMap<String, String>,
    },
    /// At the start and whenever any of it changes.
    View(View),
    /// The player changed it in our window, with a key or by pulling at it. Remember it for this game.
    Wished(Wish),
    /// The desktop's screens, at the start and whenever they change.
    Screens(Vec<Monitor>),
    /// One of `Keys::others` was pressed.
    Key(String),
    /// The pointer is at the upper edge of the big picture, or not any more. For a bar of yours that stays out of the
    /// way until somebody looks for it.
    Edge(bool),
    Picture {
        file: String,
        w: u32,
        h: u32,
    },
    /// The best size of the game's screen for its next start. Remember it for this game and give it as
    /// `Options::screen` then. None: the usual size.
    Screen(Option<(u32, u32)>),
    /// The game turns its view while a button is held, and for that it needs the real mouse. To learn that costs the
    /// first turn after each start. Remember it for this game and give it as `Options::turns` then.
    Turns,
    /// Another filter works than the one that was wished, with a plain reason. None: the wished one works again.
    Lighter(Option<String>),
    Speed(Speed),
    Report(serde_json::Value),
    /// The last message. None: everything ended as it should. Otherwise a plain English sentence.
    Ended(Option<String>),
}

/// One screen of the desktop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Monitor {
    /// The desktop's name for it, such as "DP-1". `Wish::screen` takes this one.
    pub name: String,
    /// For people: often the maker and the model.
    pub about: String,
    /// In dots.
    pub w: i32,
    pub h: i32,
    /// Pictures a second.
    pub rate: f64,
}

/// How the picture of the game stands on the desktop right now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    /// Our window is on the desktop. Before that the game has not drawn anything yet.
    pub open: bool,
    /// Where the game's picture stands inside our window, in dots of the screen. Without frame and black edges. A
    /// window does not know its own place under Wayland, so add the place of the inside of our window yourself. For a
    /// game that ran before, our window is as big as the screen, so there is nothing to add but the screen's own place.
    pub place: Rect,
    /// Inside of our window, in dots of the screen.
    pub window: (i32, i32),
    /// Dots of the screen for one dot of the desktop: 1.5 when the desktop is set to 150 %.
    pub scale: f64,
    /// The game's own picture, without what was cut off.
    pub own: (i32, i32),
    /// The game draws its picture this big and stretches it by itself, for example to the whole screen. We take that
    /// back, so the filter works with the small one. None: the game does not do that, or nobody has seen it yet.
    pub made_from: Option<(i32, i32)>,
    /// Where `own` begins in the game's window: what was cut off at the left and at the top.
    pub cut: (i32, i32),
    pub on: bool,
    pub full_screen: bool,
    /// The keyboard goes to the game.
    pub active: bool,
    /// The game holds the whole screen for itself ("exclusive full screen"), as old games on Windows can do it. Nobody
    /// could see a window of ours there, so none is `open` until the game gives the screen back.
    pub held: bool,
    pub title: String,
    /// The name of the desktop's screen that our picture is on. For a game that ran before (`Options::window`), and
    /// for every one in full screen, `place` counts from the corner of that screen.
    pub screen: Option<String>,
}

impl View {
    /// From a point inside our window, in dots of the desktop, to the same dot of the game's own window.
    pub fn into_game(&self, x: f64, y: f64) -> (f64, f64) {
        let at = sizes::into_game(&self.place, self.own, (x * self.scale(), y * self.scale()));
        (at.0 + f64::from(self.cut.0), at.1 + f64::from(self.cut.1))
    }
    /// The way back: from a dot of the game's own window to a point inside our window, in dots of the desktop.
    pub fn out_of_game(&self, x: f64, y: f64) -> (f64, f64) {
        let at = (x - f64::from(self.cut.0), y - f64::from(self.cut.1));
        let at = sizes::out_of_game(&self.place, self.own, at);
        (at.0 / self.scale(), at.1 / self.scale())
    }
    /// Where the game's picture stands on the desktop, in dots of the desktop: x, y, width and height. `corner`: where
    /// the inside of our window begins there. On KDE a script in KWin knows that (`clientGeometry`).
    pub fn on_desktop(&self, corner: (f64, f64)) -> (f64, f64, f64, f64) {
        let one = |dots: i32| f64::from(dots) / self.scale();
        (corner.0 + one(self.place.x), corner.1 + one(self.place.y), one(self.place.w), one(self.place.h))
    }
    /// Whether this point of our window, in dots of the screen, is where people look for a bar: at the very top of the
    /// screen, and in a window at the top of the picture.
    pub fn at_upper_edge(&self, x: f64, y: f64) -> bool {
        let far = y - if self.full_screen { 0.0 } else { f64::from(self.place.y) };
        let high = if self.full_screen { EDGE_OF_SCREEN } else { EDGE_OF_WINDOW };
        let beside = x - f64::from(self.place.x);
        (0.0..high * self.scale()).contains(&far) && (0.0..f64::from(self.place.w)).contains(&beside)
    }
    /// The size in which the game really draws its picture.
    pub fn drawn(&self) -> (i32, i32) {
        self.made_from.unwrap_or(self.own)
    }
    /// How many times bigger our picture is than that. Some games have black edges in their window beside the picture
    /// that they stretch, so the side without edges counts.
    pub fn times(&self) -> f64 {
        let (w, h) = self.drawn();
        let one = |long: i32, own: i32| f64::from(long) / f64::from(own.max(1));
        one(self.place.w, w).min(one(self.place.h, h))
    }
    /// Before our window is open there is no scale yet.
    fn scale(&self) -> f64 {
        if self.scale > 0.0 { self.scale } else { 1.0 }
    }
}

/// Measured over the last second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speed {
    /// Pictures that the game sent.
    pub sent: f32,
    /// Those that were really new.
    pub new: f32,
    /// Those that we drew.
    pub drawn: f32,
    /// Work of the graphics card for one picture, in milliseconds.
    pub work: f32,
    /// From the game's picture to ours, in milliseconds: what the engine adds. The middle of all pictures of the
    /// second.
    pub ours: f32,
    /// From the game's picture until it is on the screen.
    pub whole: f32,
    /// The trained model that drew the last picture. None: it was a plain filter.
    pub model: Option<Model>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_looked_for_at_the_top() {
        let place = Rect::new(240, 0, 1440, 1080);
        let mut view = View { place, scale: 1.5, full_screen: true, ..View::default() };
        assert!(view.at_upper_edge(900.0, 0.0) && view.at_upper_edge(900.0, 2.9));
        assert!(!view.at_upper_edge(900.0, 3.0) && !view.at_upper_edge(100.0, 0.0), "deeper, and in the black edge");
        view.place.y = 60;
        assert!(view.at_upper_edge(900.0, 0.0), "the screen ends above the black edge");
        view.full_screen = false;
        assert!(!view.at_upper_edge(900.0, 0.0) && view.at_upper_edge(900.0, 61.0) && !view.at_upper_edge(900.0, 76.0));
    }

    #[test]
    fn a_picture_is_measured_from_what_the_game_draws() {
        let mut view = View { place: Rect::new(24, 0, 1871, 1080), own: (1280, 739), ..View::default() };
        assert!((view.times() - 1.46).abs() < 0.01);
        // 4:3 on a wide screen, with black edges in the game's own window.
        (view.place, view.own, view.made_from) = (Rect::new(0, 0, 1920, 1080), (1920, 1080), Some((800, 600)));
        assert_eq!((view.drawn(), view.times()), ((800, 600), 1.8));
        assert_eq!(View::default().times(), 0.0);
    }

    #[test]
    fn messages_are_short_lines() {
        let text = serde_json::to_string(&Order::Picture { shown: true, file: "a".into() }).unwrap();
        assert_eq!(text, r#"{"picture":{"shown":true,"file":"a"}}"#);
        assert_eq!(serde_json::to_string(&Order::Close).unwrap(), r#""close""#);
        let event: Event = serde_json::from_str(r#"{"ready":{"environment":{"DISPLAY":":9"}}}"#).unwrap();
        assert_eq!(event, Event::Ready { environment: [("DISPLAY".into(), ":9".into())].into() });
    }

    #[test]
    fn a_view_turns_points_on_a_scaled_desktop() {
        let view =
            View { place: Rect::new(0, 0, 1920, 1080), scale: 1.5, own: (1280, 700), cut: (0, 20), ..View::default() };
        let at = view.into_game(640.0, 360.0);
        assert!((at.0 - 640.0).abs() < 0.01 && (at.1 - 370.0).abs() < 0.01, "{at:?}");
        let back = view.out_of_game(at.0, at.1);
        assert!((back.0 - 640.0).abs() < 0.01 && (back.1 - 360.0).abs() < 0.01, "{back:?}");
        assert_eq!(view.on_desktop((100.0, 50.0)), (100.0, 50.0, 1280.0, 720.0));
        assert_eq!(View::default().on_desktop((3.0, 4.0)), (3.0, 4.0, 0.0, 0.0));
    }
}
