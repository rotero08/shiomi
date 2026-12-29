//! Where everything stands: the big picture on the screen, the game's boxes on it, and the game's own window below. Only
//! numbers here, all in dots of the desktop.
use shiocore::{Rect, WindowSize, Wish, sizes};
use shiocore_engine::{
    bars::BAR,
    frame::{Frame, window_size},
};

use super::{
    below::{self, Free, kept},
    boxes::Boxes,
    family::Family,
    grown,
    screens::Screen,
    seen::{Id, Seen},
    typing::Line,
};

/// More windows over our picture than this do not count, when the game's own one looks for a place.
const COVERS: usize = 12;
/// So much of our bar always stays on the screen, for a desktop at 100 %. Its three buttons need 108 of them.
const HANDLE: f64 = 180.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub screen: Screen,
    /// What of the game's window is shown.
    pub area: Rect,
    /// Where the picture of that stands.
    pub place: Rect,
    /// What of that is on a screen, and not below the taskbar.
    pub seen: Option<Rect>,
    /// None: full screen.
    pub frame: Option<Frame>,
    /// All of our window. A box of the game can hang out of it.
    pub window: Rect,
    /// Where the game's own window has to stand.
    pub under: Rect,
    /// Where else its corner could be, across and down.
    pub free: [Free; 2],
    /// The boxes and menus of the game, the top one first, and where they are shown.
    pub pieces: Vec<(Id, Rect)>,
    /// The one of them that belongs into the picture itself, and where, counted from the corner of `area`.
    pub film: Option<(Id, Rect)>,
}

/// What the player did with our own window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    /// Its middle. None: over the middle of the game's window.
    pub middle: Option<(i32, i32)>,
    /// It may hang out of the screen as long as the player wants this size, because they put it there.
    pub loose: Option<WindowSize>,
    /// How wide its picture is while the player pulls at it.
    pub pulled: Option<i32>,
    /// Where the player holds it, or let it go. The screen of that place is the one for it.
    pub at: Option<(i32, i32)>,
    /// So they hold it: behind this part of its width, and so far below its top on a desktop at 100 %. On another screen it
    /// can get another size, and it has to stay in the hand.
    pub hold: Option<(f64, f64)>,
    /// The pointer could not go to this dot of the game, so its window has to stand somewhere else. Counted from the corner
    /// of its picture.
    pub needed: Option<(i32, i32)>,
    /// Where the boxes and menus of the game belong.
    pub boxes: Boxes,
}

/// A window of another program that lies over our picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cover {
    pub id: Id,
    /// All of it, also what was cut away or lets the mouse through. That changes without a sign to anybody.
    pub place: Rect,
    /// What of it took the mouse when we looked.
    pub pieces: Vec<Rect>,
    /// Every dot of it always takes the mouse. Otherwise somebody has to ask Windows about each one.
    pub whole: bool,
    /// It lies above all ordinary windows, also while the game is in front.
    pub stays: bool,
    /// Here Windows shows its suggestions while somebody types Japanese.
    pub list: bool,
}

impl Layout {
    /// None: there is no screen.
    pub fn new(family: &Family, screens: &[Screen], wish: &Wish, moved: &Moved) -> Option<Self> {
        let game = &family.main;
        let full = wish.full_screen || fills(game, screens);
        let named = wish.screen.as_ref().filter(|_| wish.full_screen);
        let named = named.and_then(|name| screens.iter().find(|screen| screen.about.name == *name));
        let held = moved.at.filter(|_| !full);
        let held = held.and_then(|(x, y)| screens.iter().find(|screen| screen.place.contains(x.into(), y.into())));
        let screen = named.or(held).or_else(|| of(screens, &game.frame))?.clone();
        let area = sizes::cut(family.area, wish);
        let least = grown::size_to_hide(game, screens);
        let frame = (!full).then(|| window(&game.frame, least, (area.w, area.h), (&screen, screens), wish, moved));
        let place = frame.map_or_else(
            || {
                let stand = sizes::stand((area.w, area.h), (screen.place.w, screen.place.h), wish);
                Rect { x: stand.x + screen.place.x, y: stand.y + screen.place.y, ..stand }
            },
            |frame| frame.picture,
        );
        // Windows can put the window of an old program so many dots beside the wished place.
        let beside = (least.0 - game.frame.w) / 2;
        let (under, free, seen) = match &frame {
            Some(frame) => {
                let touched = screens.iter().filter(|screen| screen.place.common(&frame.picture).is_some());
                let room = touched.fold(screen.room, |all, screen| all.around(&screen.room));
                let under = below::place(frame, &game.frame, &area, (&screen.room, &room), beside);
                (under, below::free(frame, &game.frame, &area, &room, beside), place.common(&room))
            }
            None => {
                let under = in_reach(game, &area, moved.needed, &screen, screens);
                (under, on_screen(game, &area, &screen.place), Some(place))
            }
        };
        let window = frame.map_or(screen.place, |frame| frame.outer);
        let film = family.film_in(&area);
        let mut layout = Self { screen, area, place, seen, frame, window, under, free, pieces: Vec::new(), film };
        let belongs = |piece: &Seen| {
            let is_film = family.film.is_some_and(|(id, _)| id == piece.id);
            let shown = moved.boxes.shown(piece.id).filter(|_| !is_film);
            shown.map_or_else(|| family.place(piece), |shown| family.place_at(piece, shown))
        };
        let places: Vec<_> = family.pieces.iter().map(belongs).collect();
        let places = layout.of_pieces(&places, family.film.is_some());
        layout.pieces = family.pieces.iter().map(|piece| piece.id).zip(places).collect();
        Some(layout)
    }

    /// A window that always lies on top takes the mouse from everything below it, also from the game's own window. So that
    /// one goes to a place where the player can click on every dot of the game that they see. `needed`: if there is no such
    /// place, at least this dot has to be free, counted from the corner of the game's picture.
    pub fn go_beside(&mut self, covers: &[Cover], family: &Family, needed: Option<(i32, i32)>) {
        // All others go below our picture in a moment.
        let covers: Vec<_> =
            covers.iter().filter(|cover| cover.stays).flat_map(|cover| &cover.pieces).copied().collect();
        let (from, area) = (family.main.frame, family.area);
        // A part of the big picture in dots of the game, counted from the corner of its picture. A menu bar can be cut off.
        let dots = |part: &Rect| shifted((self.area.x - area.x, self.area.y - area.y), self.to_game(part));
        // What the player sees of the game needs the mouse.
        let Some(seen) = self.seen.map(|seen| dots(&seen)) else { return };
        let part = Rect { x: area.x + self.under.x - from.x, y: area.y + self.under.y - from.y, ..area };
        // What these windows hide of the big picture. Nobody clicks there.
        let unseen: Vec<_> = covers.iter().filter_map(|cover| cover.common(&self.place)).map(|it| dots(&it)).collect();
        // `more`: as if each cover was so much bigger on all sides.
        let covered = |by: (i32, i32), more: i32| -> i64 {
            let game = shifted(by, part);
            let needed = shifted((game.x, game.y), seen);
            let wide = |cover: &Rect| Rect::new(cover.x - more, cover.y - more, cover.w + 2 * more, cover.h + 2 * more);
            let lost = covers.iter().filter_map(|cover| wide(cover).common(&needed)).map(|lost| {
                let lost = Rect { x: lost.x - game.x, y: lost.y - game.y, ..lost };
                let both = unseen.iter().filter_map(|unseen| unseen.common(&lost));
                (lost.dots() - both.map(|both| both.dots()).sum::<i64>()).max(0)
            });
            lost.sum()
        };
        let blocked = |by: (i32, i32)| {
            let at = needed.map(|(x, y)| (f64::from(part.x + by.0 + x), f64::from(part.y + by.1 + y)));
            at.is_some_and(|(x, y)| covers.iter().any(|cover| cover.contains(x, y)))
        };
        let before = (blocked((0, 0)), covered((0, 0), 0));
        // One that is as big as it can be stays where it is.
        if before.1 == 0 || family.main.wide || self.window == self.under {
            return;
        }
        // Either to one end of the free places, or just beside one of the covers. Windows puts an old window a dot or two
        // beside the wished place, so there it needs that much more room.
        let near = covers.iter().take(COVERS);
        let screen = std::slice::from_ref(&self.screen);
        let more = (grown::size_to_hide(&family.main, screen).0 - from.w) / 2;
        // Whoever goes for very little never comes to rest there, because from the new place the way back looks better.
        // A place where nothing at all is lost is always worth it.
        let little: i64 = if more > 0 { near.clone().map(|cover| 3 * i64::from(cover.w + cover.h)).sum() } else { 0 };
        let across = near.clone().flat_map(|cover| [cover.right() + more - part.x, cover.x - more - part.right()]);
        let down = near.flat_map(|cover| [cover.bottom() + more - part.y, cover.y - more - part.bottom()]);
        let ways = |(first, last): Free, now: i32, beside: Vec<i32>| {
            let inside = move |by: &i32| (first - now..=last - now).contains(by);
            [first - now, last - now].into_iter().chain(beside).filter(inside).chain([0]).collect::<Vec<_>>()
        };
        let across = ways(self.free[0], self.under.x, across.collect());
        let down = ways(self.free[1], self.under.y, down.collect());
        let all = across.iter().flat_map(|x| down.iter().map(|y| (*x, *y)));
        let best = all.min_by_key(|by| (blocked(*by), covered(*by, more), by.0.abs() + by.1.abs()));
        let worth = |by: (i32, i32)| {
            let lost = covered(by, more);
            (blocked(by), if lost == 0 { 0 } else { lost + little }) < before
        };
        if let Some(best) = best.filter(|best| worth(*best)) {
            self.under = shifted(best, self.under);
        }
    }

    /// The player writes something in the game's own window. So that one goes where the suggestions belong.
    pub fn line_up(&mut self, line: &Line, family: &Family) {
        if family.main.wide || self.window == self.under {
            return;
        }
        let (from, area) = (family.main.frame, family.area);
        let (x, y) = line.best(&area, &self.place, &self.screen);
        let to = (x - area.x + from.x, y - area.y + from.y);
        self.under = Rect { x: kept(to.0, self.free[0]), y: kept(to.1, self.free[1]), ..from };
    }

    /// A part of the big picture in the dots of the game, only the whole ones.
    fn to_game(&self, part: &Rect) -> Rect {
        let one = |at: i32, big: (i32, i32), own: i32| f64::from(at - big.0) * f64::from(own) / f64::from(big.1.max(1));
        let across = |at: i32| one(at, (self.place.x, self.place.w), self.area.w);
        let down = |at: i32| one(at, (self.place.y, self.place.h), self.area.h);
        let (x, y) = (across(part.x).ceil() as i32, down(part.y).ceil() as i32);
        let (right, bottom) = (across(part.right()).floor() as i32, down(part.bottom()).floor() as i32);
        Rect::new(x, y, (right - x).max(0), (bottom - y).max(0))
    }

    /// Everything of ours on the desktop, and the parts of that. No parts: it is one piece.
    pub fn all(&self) -> (Rect, Vec<Rect>) {
        let places = || self.pieces.iter().map(|(_, place)| *place);
        let all = places().fold(self.window, |all, place| all.around(&place));
        let parts = if all == self.window { Vec::new() } else { places().chain([self.window]).collect() };
        (all, parts)
    }

    /// Does our picture hide a box that really stands at `real`, and can the pointer reach all of it? `big`: where we show
    /// it.
    pub fn hides(&self, real: &Rect, big: &Rect, screens: &[Screen]) -> bool {
        let dots = |part: Option<Rect>| part.map_or(0, |part| part.dots());
        let hidden = |seen: Rect| {
            let (one, two) = (seen.common(&self.window), seen.common(big));
            let both = one.zip(two).and_then(|(one, two)| one.common(&two));
            dots(one) + dots(two) - dots(both) == seen.dots()
        };
        let mut on_screen = screens.iter().filter_map(|screen| screen.place.common(real));
        on_screen.all(hidden) && screens.iter().any(|screen| screen.place.common(real) == Some(*real))
    }

    /// So many times bigger than in the game's window everything is.
    pub fn times(&self) -> f64 {
        let one = |long: i32, own: i32| f64::from(long) / f64::from(own.max(1));
        one(self.place.w, self.area.w).min(one(self.place.h, self.area.h))
    }

    /// Where people look for a bar: at the very top of the screen, and in a window at the top of the picture. The same
    /// place as in `View::at_upper_edge`.
    pub fn upper_edge(&self) -> Rect {
        let (y, high) = if self.frame.is_none() { (self.screen.place.y, 2.0) } else { (self.place.y, 10.0) };
        Rect { y, h: (high * self.screen.scale).round() as i32, ..self.place }
    }

    /// Where the boxes of the game are shown, the top one first: at the same place of the picture and as many times bigger,
    /// as long as the screen has room for that. `film`: the lowest one is a film. That is a part of the picture, and it may
    /// hang out of the screen as that does.
    fn of_pieces(&self, real: &[Rect], film: bool) -> Vec<Rect> {
        // From the lowest one up: how far each had to move to stay on the screen, and where it is shown.
        let mut done: Vec<(&Rect, (i32, i32), Rect)> = Vec::new();
        for (n, real) in real.iter().rev().enumerate() {
            // What lies on another box goes along with that one: half typed letters, a list that opens, another question.
            let below = done.iter().rev().find(|(below, ..)| below.common(real).is_some());
            let (by, own) = (below.map_or((0, 0), |(_, by, _)| *by), self.of_piece(real));
            let big = if film && n == 0 { own } else { shifted(by, own).moved_into(&self.screen.place) };
            done.push((real, (big.x - own.x, big.y - own.y), big));
        }
        done.into_iter().rev().map(|(.., big)| big).collect()
    }

    /// The same for one of them, wherever that is.
    fn of_piece(&self, real: &Rect) -> Rect {
        let room = &self.screen.place;
        let fits = |long: i32, real: i32| f64::from(long) / f64::from(real.max(1));
        let times = self.times().min(fits(room.w, real.w)).min(fits(room.h, real.h));
        let long = |real: i32| ((f64::from(real) * times).round() as i32).max(1);
        let one = |at: i32, own: (i32, i32), big: (i32, i32)| {
            f64::from(big.0) + (f64::from(at) - f64::from(own.0)) * f64::from(big.1) / f64::from(own.1.max(1))
        };
        let (x, y) = (
            one(real.x, (self.area.x, self.area.w), (self.place.x, self.place.w)),
            one(real.y, (self.area.y, self.area.h), (self.place.y, self.place.h)),
        );
        Rect::new(x.round() as i32, y.round() as i32, long(real.w), long(real.h))
    }
}

fn shifted((x, y): (i32, i32), rect: Rect) -> Rect {
    Rect { x: rect.x + x, y: rect.y + y, ..rect }
}

/// Where the middle of our window is, if the player holds it like that. `size`: of all of it.
pub fn in_hand((x, y): (i32, i32), (across, down): (f64, f64), (w, h): (i32, i32), scale: f64) -> (i32, i32) {
    let corner = (x - (across * f64::from(w)).round() as i32, y - (down * scale).round() as i32);
    (corner.0 + w / 2, corner.1 + h / 2)
}

/// Our own window: its size and its place. `under`: at least so big it has to be. `own`: the size of the game's picture.
/// `screen`: the one where it belongs.
fn window(
    game: &Rect,
    under: (i32, i32),
    own: (i32, i32),
    (screen, screens): (&Screen, &[Screen]),
    wish: &Wish,
    moved: &Moved,
) -> Frame {
    let (room, scale) = (screen.room, screen.scale);
    let pulled = moved.pulled.map(|wide| Wish { window: WindowSize::Wide(wide.max(1) as u32), ..wish.clone() });
    let size = window_size(own, under, room, scale, pulled.as_ref().unwrap_or(wish));
    // The player can put it nearly everywhere, as every other window. A bit of its bar stays in reach, on one of the screens.
    let handle = ((HANDLE * scale) as i32, (f64::from(BAR) * scale).ceil() as i32);
    let Rect { w, h, .. } = Frame::new(size, (0, 0), handle, room, scale).outer;
    let frame = |middle: (i32, i32)| {
        let bar = middle.1 - h / 2 + handle.1 / 2;
        let beside = screens.iter().filter(|screen| (screen.room.y..screen.room.bottom()).contains(&bar));
        let all = beside.fold(room, |all, screen| all.around(&screen.room));
        Frame::new(size, middle, handle, Rect { x: all.x, w: all.w, ..room }, scale)
    };
    let held = moved.at.zip(moved.hold).map(|(at, hold)| in_hand(at, hold, (w, h), scale));
    let new = frame(held.or(moved.middle).unwrap_or_else(|| game.middle()));
    let loose = pulled.is_some() || moved.loose == Some(wish.window);
    if loose { new } else { frame(new.outer.moved_into(&room).middle()) }
}

/// A pointer cannot leave the screen, so in full screen all of the game's picture has to be on it. Everything else of its
/// window may hang out. On a laptop with 150 % an old game with a menu bar is a bit higher than the screen. Then either its
/// upper or its lower end is on it, depending on the dot that is `needed`.
fn in_reach(game: &Seen, area: &Rect, needed: Option<(i32, i32)>, screen: &Screen, screens: &[Screen]) -> Rect {
    let there = |area: &Rect| screens.iter().any(|screen| area.common(&screen.place) == Some(*area));
    if game.wide || there(area) {
        return game.frame;
    }
    let to = game.frame.moved_into(&of(screens, &game.frame).unwrap_or(screen).room);
    let moved = Rect { x: area.x + to.x - game.frame.x, y: area.y + to.y - game.frame.y, ..*area };
    let place = of(screens, &moved).unwrap_or(screen).place;
    let mut inside = if there(&moved) { moved } else { moved.moved_into(&place) };
    // Usually its lower end, where the buttons are. The upper one is only the bar with menus.
    let (x, y) = needed.unwrap_or((0, i32::MAX));
    if area.w > place.w && x >= place.w {
        inside.x = place.right() - area.w;
    }
    if area.h > place.h && y >= place.h {
        inside.y = place.bottom() - area.h;
    }
    Rect { x: to.x + inside.x - moved.x, y: to.y + inside.y - moved.y, ..to }
}
/// All places where that is so.
fn on_screen(game: &Seen, area: &Rect, place: &Rect) -> [Free; 2] {
    let (x, y) = (area.x - game.frame.x, area.y - game.frame.y);
    [(place.x - x, place.right() - area.w - x), (place.y - y, place.bottom() - area.h - y)]
}

/// A game that is as big as it can be. A window of ours could not hide it. Only its size counts: one that is bigger than the
/// screen does not cover all of it at every place, and it may have to go to another one.
pub fn fills(game: &Seen, screens: &[Screen]) -> bool {
    // Windows can still draw it for another screen, bigger than it will be here.
    let less = of(screens, &game.frame).zip(game.drawn_for()).map_or(1.0, |(here, now)| (here.scale / now).min(1.0));
    let long = |long: i32| (f64::from(long) * less).round() as i32;
    let there = Rect { w: long(game.frame.w), h: long(game.frame.h), ..game.frame };
    game.wide || is_as_big(&game.frame, screens) && is_as_big(&there, screens)
}
/// A window that stands there is at least as big as its screen.
pub fn is_as_big(frame: &Rect, screens: &[Screen]) -> bool {
    let Rect { w, h, .. } = *frame;
    let as_big = |place: &Rect| w > place.w || h > place.h || (w, h) == (place.w, place.h);
    covers(frame, screens) || of(screens, frame).is_some_and(|screen| as_big(&screen.place))
}
/// It lies over all of a screen, also over the taskbar.
pub fn covers(frame: &Rect, screens: &[Screen]) -> bool {
    screens.iter().any(|screen| frame.common(&screen.place) == Some(screen.place))
}

/// The screen that has most of this place, or the first one.
pub fn of<'a>(screens: &'a [Screen], place: &Rect) -> Option<&'a Screen> {
    most(screens.iter(), place)
}
/// The same for some of them.
pub fn most<'a>(screens: impl DoubleEndedIterator<Item = &'a Screen>, place: &Rect) -> Option<&'a Screen> {
    screens.rev().max_by_key(|screen| screen.place.common(place).map_or(0, |common| common.dots()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::seen::Seen;

    fn screen(name: &str, place: Rect) -> Screen {
        let mut screen = Screen { place, room: Rect { h: place.h - 48, ..place }, scale: 1.0, ..Screen::default() };
        screen.about.name = name.into();
        screen
    }
    fn game(inside: Rect) -> Family {
        let frame = Rect { y: inside.y - 31, h: inside.h + 32, x: inside.x - 1, w: inside.w + 2 };
        Family { main: Seen { inside, frame, ..Seen::default() }, area: inside, pieces: Vec::new(), film: None }
    }
    fn wish(full_screen: bool) -> Wish {
        Wish { on: true, full_screen, ..Wish::default() }
    }

    #[test]
    fn full_screen_is_the_screen_of_the_game_or_the_wished_one() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080)), screen("two", Rect::new(1920, 0, 2560, 1440))];
        let family = game(Rect::new(2000, 100, 1280, 720));
        let layout = Layout::new(&family, &screens, &wish(true), &Moved::default()).unwrap();
        assert_eq!((layout.window, layout.place), (screens[1].place, screens[1].place));
        let wish = Wish { screen: Some("one".into()), ..wish(true) };
        let layout = Layout::new(&family, &screens, &wish, &Moved::default()).unwrap();
        assert_eq!((layout.place, layout.times()), (Rect::new(0, 0, 1920, 1080), 1.5));
        assert_eq!(Layout::new(&family, &[], &wish, &Moved::default()), None);
    }

    #[test]
    fn our_window_covers_the_games_own_one() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let family = game(Rect::new(300, 200, 1280, 720));
        let layout = Layout::new(&family, &screens, &wish(false), &Moved::default()).unwrap();
        assert_eq!(layout.window.common(&family.main.frame), Some(family.main.frame), "{layout:?}");
        assert_eq!(layout.window.common(&screens[0].room), Some(layout.window));
        assert!(layout.times() > 1.1);
    }

    /// Windows can put the window of an old program only at every second dot or so. Ours still hides all of it.
    #[test]
    fn our_window_hides_an_old_game_on_a_desktop_with_150_percent() {
        for (scale, own) in [(1.25, (1600, 900)), (1.5, (1920, 1080)), (2.0, (1280, 720))] {
            let screens = [Screen { scale, ..screen("one", Rect::new(0, 0, 2560, 1440)) }];
            let mut family = game(Rect::new(300, 200, own.0, own.1));
            family.main = grown::old(family.main, scale);
            let small = Wish { window: WindowSize::Wide(1), ..wish(false) };
            for (x, y) in (0..2560).step_by(7).flat_map(|x| (0..1440).step_by(11).map(move |y| (x, y))) {
                let moved = Moved { middle: Some((x, y)), loose: Some(small.window), ..Moved::default() };
                let layout = Layout::new(&family, &screens, &small, &moved).unwrap();
                let (x, y) = grown::nearest(&family.main, &screens, (layout.under.x, layout.under.y));
                let stands = Rect { x, y, ..layout.under };
                assert_eq!(stands.common(&layout.window), Some(stands), "at {scale}: {layout:?}");
            }
        }
    }

    /// On the way to a screen with 150 % our window gets bigger, and it would slip out of the hand that holds its bar.
    #[test]
    fn our_window_stays_in_the_hand_when_it_gets_bigger() {
        let screens = [
            screen("one", Rect::new(0, 0, 1920, 1080)),
            Screen { scale: 1.5, ..screen("two", Rect::new(1920, 0, 2560, 1440)) },
        ];
        let family = game(Rect::new(300, 200, 1280, 720));
        for (across, down) in [(0.1, 12.0), (0.5, 20.0), (0.9, 3.0)] {
            for at in [(1700, 300), (1919, 300), (1920, 300), (3000, 400)] {
                let moved = Moved {
                    at: Some(at),
                    hold: Some((across, down)),
                    loose: Some(WindowSize::Auto),
                    ..Moved::default()
                };
                let layout = Layout::new(&family, &screens, &wish(false), &moved).unwrap();
                let (outer, scale) = (layout.frame.unwrap().outer, if at.0 < 1920 { 1.0 } else { 1.5 });
                assert_eq!(layout.screen.scale, scale);
                assert_eq!(at.0 - outer.x, (across * f64::from(outer.w)).round() as i32, "{at:?} {outer:?}");
                assert_eq!(at.1 - outer.y, (down * scale).round() as i32, "{at:?} {outer:?}");
                // And when it is let go, it stays there.
                let middle = Some(in_hand(at, (across, down), (outer.w, outer.h), scale));
                let after = Layout::new(&family, &screens, &wish(false), &Moved { middle, hold: None, ..moved });
                assert_eq!(after.unwrap().frame, layout.frame);
            }
        }
    }

    #[test]
    fn the_player_puts_our_window_anywhere() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080)), screen("two", Rect::new(1920, 0, 2560, 1440))];
        let family = game(Rect::new(300, 200, 1280, 720));
        let new = |moved: &Moved| Layout::new(&family, &screens, &wish(false), moved).unwrap();
        let hidden = |layout: &Layout| layout.under.common(&layout.window) == Some(layout.under);
        let loose = Moved { loose: Some(WindowSize::Auto), ..Moved::default() };
        let left = new(&Moved { middle: Some((100, 500)), ..loose.clone() });
        assert!(left.window.middle() == (100, 500) && hidden(&left), "{left:?}");
        let inside = new(&Moved { middle: Some((100, 500)), ..Moved::default() });
        assert_eq!(inside.window.x, 0);
        // The pointer that holds it went to the other screen, and the game goes there too.
        let other = new(&Moved { middle: Some((3000, 700)), at: Some((3000, 300)), ..loose });
        assert_eq!((other.screen.about.name.as_str(), hidden(&other)), ("two", true));
        assert!(other.under.x >= 1920);
    }

    /// Wherever the player drags our window: its bar stays in reach, nobody sees the game's own window, and the pointer can
    /// go to every dot of the game that the player sees.
    #[test]
    fn our_window_can_hang_out_of_the_screen() {
        let place = Rect::new(0, 0, 1920, 1080);
        for (scale, own) in [(1.0, (1280, 720)), (1.25, (1600, 925)), (1.5, (1500, 860)), (1.0, (1800, 960))] {
            let room = Rect { h: 1080 - (48.0 * scale) as i32, ..place };
            let screens = [Screen { scale, room, ..screen("one", place) }];
            let mut family = game(Rect::new(150, 60, own.0, own.1));
            family.main = grown::old(family.main, scale);
            let sizes = [WindowSize::Wide(1), WindowSize::Auto, WindowSize::Wide(3000)];
            let places = (-2000..4000).step_by(173).flat_map(|x| (-900..2500).step_by(131).map(move |y| (x, y)));
            for (at, size) in places.flat_map(|at| sizes.map(|size| (at, size))) {
                let moved = Moved { middle: Some(at), loose: Some(size), ..Moved::default() };
                let wish_of = |window| Wish { window, ..wish(false) };
                let layout = Layout::new(&family, &screens, &wish_of(size), &moved).unwrap();
                let (x, y) = grown::nearest(&family.main, &screens, (layout.under.x, layout.under.y));
                let stands = Rect { x, y, ..layout.under };
                assert_eq!(stands.common(&layout.window), Some(stands), "{scale} {own:?}: {layout:?}");
                // The taskbar covers what hangs below the screen, and the game does not run away from it.
                let bar = Rect { y: room.h, h: 1080 - room.h, ..place };
                let bar = Cover { place: bar, pieces: vec![bar], whole: true, stays: true, ..Cover::default() };
                let inside = Rect::new(x + 1, y + 31, own.0, own.1);
                let mut there = Family { main: grown::old(game(inside).main, scale), ..game(inside) };
                for step in 0.. {
                    let mut next = Layout::new(&there, &screens, &wish_of(size), &moved).unwrap();
                    next.go_beside(std::slice::from_ref(&bar), &there, None);
                    let (x, y) = grown::nearest(&there.main, &screens, (next.under.x, next.under.y));
                    if (x, y) == (there.main.frame.x, there.main.frame.y) {
                        break;
                    }
                    assert!(step < 3, "{scale} {own:?} {at:?} {size:?}: {next:?}");
                    let inside = Rect::new(x + 1, y + 31, own.0, own.1);
                    there = Family { main: grown::old(game(inside).main, scale), ..game(inside) };
                }
                assert_eq!(there.main.frame.common(&layout.window), Some(there.main.frame), "{layout:?}");
                let title = layout.frame.unwrap().bar().common(&room).unwrap();
                assert!(title.w >= 180 && title.h >= 28, "{title:?}");
                let Some(seen) = layout.place.common(&room) else { continue };
                let real = |at: i32, big: i32, long: i32, own: i32| (at - big) * own / long;
                for (at, wide) in [(seen.x, seen.y), (seen.right() - 1, seen.bottom() - 1)].map(|at| (at, layout.place))
                {
                    let x = stands.x + 1 + real(at.0, wide.x, wide.w, own.0);
                    let y = stands.y + 31 + real(at.1, wide.y, wide.h, own.1);
                    // The game's own title is 3 dots higher than our bar.
                    let near = Rect { x: -1, y: -1, w: room.w + 2, h: room.h + 4 };
                    assert!(near.contains(x.into(), y.into()), "{scale} {own:?}: {at:?} is at {x} {y}, {layout:?}");
                }
            }
        }
    }

    /// A small window at the lower right corner of a desktop with 125 %, as the note of Shiomi. An old game nearly fills it.
    #[test]
    fn a_free_place_is_taken_also_for_a_few_dots() {
        let place = Rect::new(0, 0, 1920, 1080);
        let screens = [Screen { scale: 1.25, room: Rect { h: 1020, ..place }, ..screen("one", place) }];
        let mut family = old_game((134, 54), 1.25);
        let covers = [Rect::new(560, 0, 800, 60), Rect::new(1660, 990, 240, 70)];
        let covers =
            covers.map(|place| Cover { place, pieces: vec![place], whole: true, stays: true, ..Cover::default() });
        for step in 0..3 {
            let mut layout = Layout::new(&family, &screens, &wish(true), &Moved::default()).unwrap();
            layout.go_beside(&covers, &family, None);
            let to = grown::nearest(&family.main, &screens, (layout.under.x, layout.under.y));
            let now = (family.main.frame.x, family.main.frame.y);
            assert_eq!(step > 0, to == now, "one step, and then it rests: {to:?}");
            family = old_game(to, 1.25);
        }
        assert!(covers.iter().all(|cover| cover.place.common(&family.area).is_none()), "{:?}", family.area);
    }

    #[test]
    fn a_small_step_does_not_move_the_game() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let family = game(Rect::new(300, 200, 1280, 720));
        let new =
            |x| Layout::new(&family, &screens, &wish(false), &Moved { middle: Some((x, 540)), ..Moved::default() });
        let middle = family.main.frame.middle().0;
        assert_eq!(new(middle + 20).unwrap().under, family.main.frame);
        assert_ne!(new(middle - 90).unwrap().under, family.main.frame);
    }

    #[test]
    fn all_of_a_game_can_be_reached() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        // It hangs out of the screen at the right and at the bottom.
        let layout = Layout::new(&game(Rect::new(1000, 700, 1280, 720)), &screens, &wish(true), &Moved::default());
        let under = layout.unwrap().under;
        assert_eq!(under.common(&screens[0].room), Some(under));
        // Too high for the room above the taskbar: its title may hang out, its picture may not.
        let high = Layout::new(&game(Rect::new(100, 60, 1400, 1075)), &screens, &wish(true), &Moved::default());
        assert_eq!(high.unwrap().under.y + 31, 5);
        // An old game with a menu bar on a desktop with 150 %. The pointer can go to each dot, but not to all at once.
        let old = game(Rect::new(0, 0, 1920, 1110));
        let reaches = |needed: Option<(i32, i32)>, dot: i32| {
            let moved = Moved { needed, ..Moved::default() };
            let under = Layout::new(&old, &screens, &wish(true), &moved).unwrap().under;
            (0..1080).contains(&(under.y + 31 + dot))
        };
        assert!(reaches(None, 1109) && reaches(None, 30) && !reaches(None, 29));
        assert!((0..1110).all(|dot| reaches(Some((700, dot)), dot)));
        // A game that fills the screen stays where it is, also when a window was wanted.
        let full = Seen { frame: screens[0].place, inside: screens[0].place, ..Seen::default() };
        let full = Family { area: full.inside, main: full, pieces: Vec::new(), film: None };
        let layout = Layout::new(&full, &screens, &wish(false), &Moved::default()).unwrap();
        assert_eq!((layout.frame, layout.under), (None, screens[0].place));
    }

    #[test]
    fn the_games_window_goes_beside_a_window_that_lies_on_top() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let family = game(Rect::new(300, 200, 1280, 720));
        let under = |full, stays, place| {
            let mut layout = Layout::new(&family, &screens, &wish(full), &Moved::default()).unwrap();
            layout.go_beside(
                &[Cover { id: 9, place, pieces: vec![place], whole: true, stays, list: false }],
                &family,
                None,
            );
            (layout.under, layout.window)
        };
        let part = |under: Rect| Rect::new(under.x + 1, under.y + 31, 1280, 720);
        // A small video at the lower right corner of the screen.
        let video = Rect::new(1400, 780, 480, 270);
        let (to, _) = under(true, true, video);
        assert_eq!((part(to).common(&video), part(to)), (None, Rect::new(300, 60, 1280, 720)), "the shortest way");
        let (to, ours) = under(false, true, Rect::new(250, 400, 100, 150));
        assert_eq!((part(to).x, to.common(&ours)), (350, Some(to)), "and our window still hides it");
        assert_eq!(under(true, false, video).0, family.main.frame, "an ordinary one goes below our picture");
        // It hides the same dots in the picture, nothing is over it, or there is no room beside it.
        let corner = Rect::new(0, 0, 330, 260);
        for place in [corner, Rect::new(1600, 100, 200, 100), screens[0].place] {
            assert_eq!(under(true, true, place).0, family.main.frame);
        }
    }

    /// An old game's window as it stands in Windows: it counts in its own dots, and Windows rounds the place of its frame, of
    /// its inside and of its menu bar each by itself. `at`: the wished corner of the frame.
    fn old_game(at: (i32, i32), scale: f64) -> Family {
        let real = |own: i32| (f64::from(own) * scale).round() as i32;
        let own = |real: i32| (f64::from(real) / scale).round() as i32;
        let edge = -(real(8) - 1);
        let (x, y) = (own(at.0 + edge), own(at.1));
        let inside = Rect::new(real(x + 8), real(y + 51), real(1280), real(720));
        let menu = Rect { y: inside.y - real(20), h: real(20) - 1, ..inside };
        let frame = Rect::new(real(x) - edge, real(y), real(1280) + 2, real(720) + inside.y - real(y) + 1);
        let main = Seen { frame, inside, menu: Some(menu), edge: (edge, 0), ..Seen::default() };
        Family::find(&[], &grown::old(main, scale))
    }

    /// Every look at the desktop asks again where the game's window should stand. That has to come to rest, also when Windows
    /// puts an old window a dot or two beside the wished place.
    #[test]
    fn the_games_window_comes_to_rest() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let screens = [Screen { scale, ..screen("one", Rect::new(0, 0, 2560, 1440)) }];
            let covers = [Rect::new(1420, 740, 480, 270), Rect::new(0, 200, 260, 500), Rect::new(900, 600, 160, 120)];
            let all = covers.into_iter().flat_map(|cover| (0..12).map(move |step| (cover, step)));
            for ((place, step), needed) in all.flat_map(|one| [None, Some((640, 300))].map(|needed| (one, needed))) {
                let mut family = old_game((161, 90), scale);
                let small = Wish { window: WindowSize::Wide(1), ..wish(false) };
                let moved = Moved { middle: Some((1122 + step, 668 + step)), ..Moved::default() };
                let mut stood = Vec::new();
                loop {
                    let mut layout = Layout::new(&family, &screens, &small, &moved).unwrap();
                    let cover = Cover { id: 9, place, pieces: vec![place], whole: true, stays: true, list: false };
                    layout.go_beside(&[cover], &family, needed);
                    let to = grown::nearest(&family.main, &screens, (layout.under.x, layout.under.y));
                    if to == (family.main.frame.x, family.main.frame.y) {
                        break;
                    }
                    stood.push(to);
                    assert!(stood.len() < 6, "at {scale}, {step} further, {place:?}, {needed:?}: {stood:?}");
                    family = old_game(to, scale);
                }
            }
        }
    }

    /// One that is bigger than the screen covers all of it at one place and not at the next.
    #[test]
    fn a_window_bigger_than_the_screen_comes_to_rest() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let bar = Rect::new(0, 1032, 1920, 48);
        let starts = [700, 1057, 1200].into_iter().flat_map(|high| (-60..60).step_by(7).map(move |y| (high, y)));
        for ((high, y), full) in starts.flat_map(|start| [true, false].map(|full| (start, full))) {
            // With its edge it is always a little wider than the screen.
            let mut family = game(Rect::new(0, y, 1920, high));
            for step in 0.. {
                let mut layout = Layout::new(&family, &screens, &wish(full), &Moved::default()).unwrap();
                assert_eq!(layout.frame, None, "no window of ours could hide it");
                let cover = Cover { id: 9, place: bar, pieces: vec![bar], whole: true, stays: true, list: false };
                layout.go_beside(&[cover], &family, None);
                if layout.under == family.main.frame {
                    break;
                }
                assert!(step < 3, "{high} high, first at {y}: {:?}", layout.under);
                family = game(Rect { x: layout.under.x + 1, y: layout.under.y + 31, ..family.area });
            }
        }
    }

    #[test]
    fn the_dot_under_the_pointer_is_never_covered() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let mut family = game(Rect::new(300, 200, 1280, 720));
        // In the middle of the screen there is no way around it.
        let place = Rect::new(860, 440, 200, 200);
        let words = Cover { id: 9, place, pieces: vec![place], whole: true, stays: true, list: false };
        let mut last = family.main.frame;
        for dot in [(600, 300), (300, 100), (900, 600), (700, 400), (561, 241)] {
            let mut layout = Layout::new(&family, &screens, &wish(true), &Moved::default()).unwrap();
            layout.go_beside(std::slice::from_ref(&words), &family, Some(dot));
            let by = (layout.under.x - last.x, layout.under.y - last.y);
            family = game(Rect { x: family.area.x + by.0, y: family.area.y + by.1, ..family.area });
            last = layout.under;
            let at = (f64::from(family.area.x + dot.0), f64::from(family.area.y + dot.1));
            assert!(!words.place.contains(at.0, at.1), "{dot:?} is really at {at:?}");
            assert_eq!(family.area.common(&screens[0].place), Some(family.area));
        }
    }

    #[test]
    fn a_menu_that_hangs_out_is_hidden_below_its_big_picture() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let mut family = game(Rect::new(300, 200, 1280, 720));
        let real = Rect::new(1500, 900, 148, 100);
        family.pieces = vec![Seen { id: 5, frame: real, inside: real, ..Seen::default() }];
        let small = Wish { window: WindowSize::Wide(1300), ..wish(false) };
        let layout = Layout::new(&family, &screens, &small, &Moved::default()).unwrap();
        let big = layout.pieces[0].1;
        let (all, parts) = layout.all();
        assert_eq!((all.common(&big), parts.len()), (Some(big), 2));
        assert!(!layout.hides(&real, &big, &screens), "{real:?} {big:?} {:?}", layout.window);
        let to = real.moved_into(&big);
        assert!(layout.hides(&to, &big, &screens));
        assert!(
            !layout.hides(&Rect::new(1800, 100, 148, 100), &Rect::new(1700, 90, 220, 150), &screens),
            "off the screen"
        );
        // It is still shown at the same place.
        let mut boxes = Boxes::default();
        boxes.look(&family, 0, false, false);
        let goal = ((to.x, to.y), None);
        boxes.hidden(5, goal, family.beside_at(&family.pieces[0], goal, None));
        family.pieces[0].frame = to;
        boxes.look(&family, 0, false, false);
        let after = Layout::new(&family, &screens, &small, &Moved { boxes, ..Moved::default() }).unwrap();
        assert_eq!(after.pieces, layout.pieces);
    }

    #[test]
    fn boxes_stand_where_they_belong_and_stay_on_the_screen() {
        let screens = [screen("one", Rect::new(0, 0, 1920, 1080))];
        let layout = Layout::new(&game(Rect::new(100, 50, 1280, 720)), &screens, &wish(true), &Moved::default());
        let layout = layout.unwrap();
        let place = |real: Rect| layout.of_pieces(&[real], false)[0];
        assert_eq!(place(Rect::new(140, 90, 200, 100)), Rect::new(60, 60, 300, 150));
        assert_eq!(place(Rect::new(1300, 700, 200, 100)), Rect::new(1620, 930, 300, 150), "half outside");
        let big = place(Rect::new(100, 50, 1000, 900));
        assert_eq!((big.h, big.y), (1080, 0), "as big as the screen can show: {big:?}");
        // Letters in a box that had to move, a menu beside it, and the box itself.
        let all = [Rect::new(1320, 740, 40, 20), Rect::new(1100, 740, 100, 40), Rect::new(1300, 700, 200, 100)];
        let all = layout.of_pieces(&all, false);
        assert_eq!(all[0], Rect::new(1650, 990, 60, 30), "30 to the right and 60 below its corner");
        assert_eq!(all[1..], [Rect::new(1500, 1020, 150, 60), Rect::new(1620, 930, 300, 150)]);
        // A film goes out of the screen together with the picture.
        let film = Rect::new(1300, 700, 200, 100);
        assert_eq!(layout.of_pieces(&[film], true), [Rect::new(1800, 975, 300, 150)]);
    }
}
