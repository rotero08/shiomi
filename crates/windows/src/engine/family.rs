//! Which windows belong to the game, and which of them are boxes and menus over its picture.
use shiocore::Rect;

use super::seen::{Id, Point, Seen, Stand};

/// Smaller windows are helpers of a program and no games.
const SMALLEST: i32 = 120;
/// A window without an edge that covers at least this part of the game's picture is a film.
const FILM: i64 = 4;
/// Parts of Windows itself: the desktop, the taskbar and what comes out of them.
const SHELL: [&str; 7] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "ForegroundStaging",
];

/// So far a box stands from the corner of the game's window, in the dots of the program. Both as `Seen::corner`.
pub type Beside = (f64, f64);

#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// The window with the game's picture.
    pub main: Seen,
    /// What of it is shown: its inside, and an old menu bar above that. In dots of the desktop.
    pub area: Rect,
    /// Boxes and menus over it, the top one first.
    pub pieces: Vec<Seen>,
    /// The one of them that is no box: some games show their films in a window of its own. The film belongs into the
    /// game's picture, so that the same filter works on both. And its place there, in dots of the desktop.
    pub film: Option<(Id, Rect)>,
}

impl Family {
    /// `all`: every window of the desktop, the top one first.
    pub fn find(all: &[Seen], main: &Seen) -> Self {
        // What lies below the game's picture is hidden without us too.
        let above = all.iter().take_while(|window| window.id != main.id);
        let pieces: Vec<_> = above.filter(|window| is_piece(all, window, main)).cloned().collect();
        let area = main.menu.map_or(main.inside, |menu| menu.around(&main.inside));
        // A picture of the window has nothing beyond its frame, and waiting for more would never end.
        let area = area.common(&main.frame).unwrap_or(area);
        // A box below it would be hidden by the film, and in the picture that can not be told apart any more.
        let film = pieces.last().and_then(|lowest| film(lowest, main, &area));
        Self { main: main.clone(), area, pieces, film }
    }

    /// The film, and its place in this part of the desktop, counted from the corner of that.
    pub fn film_in(&self, part: &Rect) -> Option<(Id, Rect)> {
        self.film.map(|(id, place)| (id, Rect { x: place.x - part.x, y: place.y - part.y, ..place }))
    }

    /// Where one of its pieces is seen on the desktop.
    pub fn place(&self, piece: &Seen) -> Rect {
        let film = self.film.filter(|(id, _)| *id == piece.id);
        film.map_or_else(|| self.place_at(piece, self.beside(piece)), |(_, place)| place)
    }

    /// The same, if it stood there.
    pub fn place_at(&self, piece: &Seen, (x, y): Beside) -> Rect {
        let game = &self.main;
        // Near the border of two screens Windows can draw a box for the other one, in another size than the game.
        let times = game.drawn_for().zip(piece.drawn_for()).map_or(1.0, |(big, small)| big / small);
        let one = |corner: i32, beside: f64, edge: i32| {
            corner + (beside * game.dot() - f64::from(edge) * times).round() as i32
        };
        let long = |long: i32| (f64::from(long) * times).round() as i32;
        let corner = game.corner();
        let (x, y) = (one(corner.0, x, piece.edge.0), one(corner.1, y, piece.edge.1));
        Rect { x, y, w: long(piece.frame.w), h: long(piece.frame.h) }
    }

    pub fn beside(&self, piece: &Seen) -> Beside {
        self.beside_at(piece, piece.stand(), Some(piece.begins))
    }
    /// The same, if it stood there. `begins`: where that is in its own dots, if somebody knows it.
    pub fn beside_at(&self, piece: &Seen, (at, scale): Stand, begins: Option<Point>) -> Beside {
        let game = &self.main;
        let one = |at: i32, from: i32, dot: f64| f64::from(at - from) / dot;
        let (at, from, dot) = match begins {
            Some(begins) if scale != game.drawn_for() && piece.knows == game.knows => (begins, game.begins, 1.0),
            _ => (at, game.corner(), game.dot()),
        };
        (one(at.0, from.0, dot), one(at.1, from.1, dot))
    }

    pub fn has(&self, id: Id) -> bool {
        self.main.id == id || self.pieces.iter().any(|piece| piece.id == id)
    }
}

/// The window with the game's picture. If it is gone, the program may have opened another one, for example after a change
/// of its settings.
pub fn main(all: &[Seen], game: Id, process: u32) -> Option<&Seen> {
    let another = || {
        let ordinary = all.iter().filter(|window| window.process == process && stands_alone(window) && !window.small);
        ordinary.max_by_key(|window| window.inside.dots())
    };
    all.iter().find(|window| window.id == game).or_else(another)
}

/// Is it the game's own window, or one of its boxes?
pub fn belongs(all: &[Seen], window: &Seen, main: &Seen) -> bool {
    window.id == main.id || window.process == main.process || owners(all, window).any(|owner| owner == main.id)
}

/// The windows that this one hangs on, one after the other.
fn owners(all: &[Seen], window: &Seen) -> impl Iterator<Item = Id> {
    let next = |id: &Id| all.iter().find(|window| window.id == *id).map(|window| window.owner).filter(|id| *id != 0);
    // Nobody can build a longer row by accident.
    std::iter::successors(Some(window.owner).filter(|id| *id != 0), next).take(20)
}

pub fn is_menu(piece: &Seen) -> bool {
    piece.class == "#32768"
}

/// No edge, no title, and nothing of it hangs out of the game's picture. The answer: the window and its place there.
fn film(piece: &Seen, main: &Seen, area: &Rect) -> Option<(Id, Rect)> {
    let seen = (piece.frame.x, piece.frame.y);
    let (x, y) = main.own.zip(piece.own).map_or(seen, |(main, film)| main.place_of(&film));
    let place = Rect { x, y, ..piece.frame };
    let bare = piece.frame == piece.inside && !is_menu(piece) && piece.drawn_for() == main.drawn_for();
    let film = bare && place.common(area) == Some(place) && place.dots() * FILM >= area.dots();
    film.then_some((piece.id, place))
}

fn is_piece(all: &[Seen], window: &Seen, main: &Seen) -> bool {
    !window.small && !window.glass && window.frame.dots() > 1 && belongs(all, window, main)
}

/// An ordinary window that somebody could want to make bigger.
pub fn stands_alone(window: &Seen) -> bool {
    let big = window.small || (window.inside.w >= SMALLEST && window.inside.h >= SMALLEST);
    big && !window.tool && !window.glass && window.owner == 0 && !SHELL.contains(&window.class.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::grown;

    fn window(id: Id, process: u32, owner: Id, inside: Rect) -> Seen {
        Seen { id, process, owner, inside, frame: inside, ..Seen::default() }
    }

    #[test]
    fn boxes_of_the_game_are_found_and_others_are_not() {
        let big = Rect::new(100, 100, 1280, 720);
        let game = window(1, 7, 0, big);
        let question = window(2, 7, 1, Rect::new(600, 400, 300, 150));
        let help = window(3, 8, 2, Rect::new(620, 420, 200, 100));
        let stranger = window(4, 9, 0, Rect::new(0, 0, 500, 500));
        let below = window(5, 7, 0, Rect::new(50, 50, 300, 300));
        let shadow = Seen { glass: true, ..window(6, 7, 0, Rect::new(600, 400, 310, 160)) };
        let all = [help, question, shadow, stranger, game.clone(), below];
        let family = Family::find(&all, &game);
        assert_eq!(family.pieces.iter().map(|piece| piece.id).collect::<Vec<_>>(), [3, 2]);
        assert_eq!(family.area, big);
        assert!(family.has(1) && family.has(3) && !family.has(4));
    }

    #[test]
    fn an_old_menu_bar_is_a_part_of_the_picture() {
        let menu = Some(Rect::new(100, 80, 1280, 19));
        let frame = Rect::new(99, 50, 1282, 771);
        let game = Seen { menu, frame, ..window(1, 7, 0, Rect::new(100, 100, 1280, 720)) };
        assert_eq!(Family::find(&[], &game).area, Rect::new(100, 80, 1280, 740));
        // Whatever Windows says, nothing beyond the frame can be shown.
        let strange = Seen { menu: Some(Rect::new(105, 85, 1280, 19)), ..game };
        assert_eq!(Family::find(&[], &strange).area, Rect::new(100, 85, 1281, 735));
    }

    #[test]
    fn a_film_in_its_own_window_belongs_to_the_picture() {
        let big = Rect::new(100, 100, 1280, 720);
        let game = window(1, 7, 0, big);
        let film = window(2, 7, 1, Rect::new(120, 130, 1000, 600));
        let question = window(3, 7, 1, Rect::new(600, 400, 300, 150));
        let film_of = |all: &[Seen]| Family::find(all, &game).film_in(&big);
        assert_eq!(film_of(&[question.clone(), film.clone(), game.clone()]), Some((2, Rect::new(20, 30, 1000, 600))));
        // With a box below it, with an edge, too small, or not all of it inside: these are drawn as boxes.
        assert_eq!(film_of(&[film.clone(), question.clone(), game.clone()]), None);
        assert_eq!(film_of(&[Seen { frame: Rect::new(119, 100, 1002, 631), ..film.clone() }, game.clone()]), None);
        assert_eq!(film_of(&[question, game.clone()]), None);
        assert_eq!(film_of(&[window(2, 7, 1, Rect::new(600, 130, 1000, 600)), game.clone()]), None);
        assert_eq!(film_of(&[Seen { class: "#32768".into(), ..film }, game.clone()]), None);
    }

    #[test]
    fn a_box_drawn_for_the_other_screen_is_shown_as_big_as_the_game() {
        // The game at 150 % and its question at 100 %, 300 and 200 of their own dots beside its corner.
        let game = Seen { begins: (100, 100), ..window(1, 7, 0, Rect::new(2000, 300, 1440, 810)) };
        let game = grown::old(game, 1.5);
        let question = Seen { begins: (400, 300), edge: (-7, 0), ..window(2, 7, 1, Rect::new(1700, 600, 194, 152)) };
        let question = grown::old(question, 1.0);
        let family = Family::find(&[question.clone(), game.clone()], &game);
        assert_eq!(family.place(&question), Rect::new(2000 + 450 + 11, 300 + 300, 291, 228));
        assert_eq!(family.beside(&question), (300.0, 200.0));
        // For the same screen it is just where it stands.
        let same = grown::old(Seen { edge: (0, 0), ..question }, 1.5);
        assert_eq!(family.place(&same), same.frame);
    }

    #[test]
    fn a_game_may_open_another_window() {
        let (old, new) = (Rect::new(0, 0, 800, 600), Rect::new(0, 0, 1280, 720));
        let all =
            [window(2, 7, 0, new), window(3, 9, 0, new), window(4, 7, 0, old), window(5, 7, 0, Rect::new(0, 0, 9, 9))];
        assert_eq!(main(&all, 1, 7).map(|window| window.id), Some(2));
        assert_eq!(main(&all, 4, 7).map(|window| window.id), Some(4), "as long as it is there");
        assert_eq!(main(&all, 1, 5), None);
    }

    #[test]
    fn windows_that_own_each_other_do_no_harm() {
        let place = Rect::new(0, 0, 300, 300);
        let all = [window(1, 1, 2, place), window(2, 2, 1, place)];
        assert!(!belongs(&all, &all[0], &window(9, 9, 0, place)));
    }
}
