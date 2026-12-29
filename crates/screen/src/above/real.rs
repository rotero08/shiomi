//! Decides when the real mouse goes into the game, and helps it over the moments when the X server does not know the
//! right place. There are two ways. The glass (`glass.rs`) is exact at every moment and moves nothing, but it only fits
//! a few sizes. For all others the game's window goes along with the mouse (`follow.rs`).
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use shiocore::{Event, Mouse, PointerSize, Rect};

use x11rb::protocol::xproto::ConfigureNotifyEvent;

use super::{
    Above, Layout,
    family::{self, Family, Seen},
    follow::{Corner, Note, Path},
    glass::{Fit, Glass},
};
use crate::{chatty, host::Host, say};

/// So often we look whether the desktop has seen the glass, and after so long we believe it.
const LOOK: Duration = Duration::from_millis(2);
const SEEN: Duration = Duration::from_millis(100);
/// After our surface is gone, the mouse is in the game's own window again so soon.
const COMES: Duration = Duration::from_millis(30);
/// So long after that the desktop needs until the mouse can go there.
const READY: Duration = Duration::from_millis(10);
/// After a held button a game shows its pointer again so soon.
const FREE: Duration = Duration::from_millis(200);
/// If the desktop has not put the game's window under the mouse after so long, it never does.
const STUCK: Duration = Duration::from_millis(500);
/// Without a step of the mouse for so long, everything about the last one is known.
const REST: Duration = Duration::from_millis(3);
/// A busy program hears of the new place of its window later than that. So we tell it once more after so long.
const AGAIN: Duration = Duration::from_millis(30);
/// What was told to the script in KWin can still move the game's window so long after it was told something else.
const LATE: Duration = Duration::from_millis(300);
/// So often we look whether the mouse has come onto the glass.
const LOOKS: u32 = 20;
/// The desktop may put the game's window somewhere else. So often in a row we ask again.
const ASKS: u32 = 5;
/// The game moved its pointer by itself so often while a button is held: it turns its view.
const JUMPS: u32 = 2;
/// If the player says that it does, once is enough, or so many steps of the mouse without it. The X server only counts
/// steps after the first time, and before that the view would jump when the way of the mouse changes.
const SURE: (u32, u32) = (1, 4);
/// A game that hides its pointer and does not put it back in so many steps of the mouse never does.
const RAW: u32 = 200;
/// After it hid its pointer it needs a moment to hold the mouse too.
const HOLDS: Duration = Duration::from_millis(5);
/// The game is remembered as one that does if it hid its pointer in so many turns, for so many steps of the mouse each.
const REMEMBERED: (u32, u32) = (3, 8);
/// A hand that clicks moves the mouse less than this meanwhile, in dots.
const PULLED: f64 = 6.0;
/// When both ways are possible, the glass takes over only so long after the last button. A click could be the first of
/// two, and the one that brought the game to the front is not over yet when we hear of that.
const CALM: Duration = Duration::from_millis(500);
/// So many moves of the game's window we remember. When the desktop is busy, the X server gets several at once.
const STANDS: usize = 8;
/// If another window was above the game's one so often although the game is in front, it wants to stay there.
const COVERED: u32 = 2;

#[derive(Default)]
pub struct Real {
    /// The game is a program of Linux, or we don't know it yet. Some of them hear no clicks that another program sends
    /// them, and it is dangerous to hold the mice for them, see `X::take_pointer`.
    pub native: bool,
    /// The game hides its pointer while a button is held, and does not put it back: it may listen to the raw mouse.
    pub raw: bool,
    glass: Option<Glass>,
    /// There can be no glass here, or it does not do what it should.
    fails: bool,
    /// We saw that it does.
    works: bool,
    /// The right glass for the picture. The game's window has to stand where it wants it. None: nobody needs one.
    pub fit: Option<Fit>,
    /// Where no glass fits: how the game's window goes along with the mouse.
    pub path: Option<Path>,
    /// What the script in KWin knows about that now, and what it knew before and until when.
    pub told: Option<Path>,
    last: Option<(Path, Instant)>,
    /// What it knows about a window that stands in a corner for the glass.
    corner: Option<Corner>,
    pub note: Note,
    /// The window cannot go along: the desktop does not let it, or the game itself puts it somewhere else. That counts
    /// as long as the game's window has this size.
    stuck: Option<(i32, i32)>,
    /// So often in a row somebody else moved it meanwhile.
    pushes: (u32, Option<Instant>),
    /// Where the game's windows stood when we heard of the last step of the mouse, and when that was. None: the game's
    /// pointer has been put right since then.
    before: Option<Vec<(u32, Rect)>>,
    /// And before each of their last moves, the oldest first.
    stands: VecDeque<Vec<(u32, Rect)>>,
    stepped: Option<Instant>,
    pub aims: bool,
    /// A menu was moved after the last step of the mouse, or the game's window moved with it. Its program may not
    /// know what lies under the pointer now.
    pub late: bool,
    /// Where the pointer stood when we asked for that, and the window under it. The oldest first. We wait for the echo of
    /// each one.
    asked_at: VecDeque<((i32, i32), u32)>,
    /// Nothing has moved since the newest of them.
    fresh: bool,
    /// See `rested_again`.
    again: bool,
    /// Since when the glass or the way is there, and since when the desktop knows it.
    lies: Option<Instant>,
    known: Option<Instant>,
    /// The mouse goes to it, and so into the game.
    pub given: bool,
    /// A button is held over it. The game showed its pointer when it was pressed.
    pub held: bool,
    shown: bool,
    /// The game's window where it was pressed. None: the X server was too slow, and gave it to nobody.
    holder: Option<u32>,
    /// How far the mouse was moved since then.
    pulled: f64,
    /// When the last button was pressed or let go, or the game came to the front.
    pub touched: Option<Instant>,
    /// How often another window was above the game's one since then.
    pub covered: u32,
    /// Where the X server's pointer should be after the player's steps meanwhile, and how often the game put it
    /// somewhere else.
    should: Option<(f64, f64)>,
    jumps: u32,
    /// So many steps the mouse made without a held button since the game hid its pointer.
    pub free: u32,
    /// The game is a program of Linux, and it holds the mouse while it shows no pointer. So it turns its view.
    pub holds: bool,
    /// So many steps the mouse made meanwhile, and in how many turns there were enough of them.
    steps: u32,
    drags: u32,
    /// The game turns its view right now, and the way of the mouse is as long as it is.
    pub turns: Option<Turns>,
    /// The mouse came onto the glass here, in dots of the whole screen, and has not moved since then.
    came: Option<(i32, i32)>,
    /// The game put its pointer somewhere else, to this dot of its window. When our surface has the mouse, it goes
    /// there too.
    pub back: Option<(i32, i32)>,
    /// The glass or the script has the game's window somewhere else now, but it belongs here.
    home: Option<Home>,
    /// Somebody else moved it, so it did not belong there any more. Since when?
    lost: Option<(Home, Instant)>,
    /// Dots of the X server for one of the desktop, and since when.
    times: (f64, Option<Instant>),
    asked: (u32, Option<Instant>),
}

/// A window, and where it belongs.
type Home = (u32, (i32, i32));

pub struct Turns {
    /// Where the player's mouse is on the whole screen, if nobody but the player moved it.
    mouse: (f64, f64),
    /// Since when the button is not held any more.
    over: Option<Instant>,
}

impl Real {
    /// `turns`: the game was remembered as one that listens to the raw mouse.
    pub fn new(turns: bool) -> Self {
        Self { native: true, raw: turns, ..Self::default() }
    }

    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "native": self.native, "raw": self.raw, "fits": self.fit.map(|fit| fit.at), "lies": self.lies.is_some(),
            "given": self.given, "turns": self.turns.is_some(), "works": self.works, "fails": self.fails,
            "along": self.told.is_some(), "stuck": self.stuck.is_some(), "home": self.home.map(|(_, at)| at),
        })
    }

    /// The game's window goes along with the mouse, so nobody else may move it.
    pub fn goes_along(&self) -> bool {
        self.told.is_some()
    }
    /// The player holds a button of the mouse, and the game hears it from the desktop itself.
    pub fn is_held(&self) -> bool {
        self.given && self.held
    }
    /// A button was pressed and not let go yet. Some lists open so that the chosen line lies under the pointer. If such
    /// a list moved now, letting go would choose another line.
    pub fn is_clicking(&self) -> bool {
        self.is_held() && self.pulled < PULLED
    }
    /// The mouse has not moved since then.
    pub fn is_held_still(&self) -> bool {
        self.is_held() && self.pulled == 0.0
    }
    /// The script in KWin could have put it there, and not the player.
    pub fn may_have_moved_it(&self, to: (i32, i32)) -> bool {
        let leads = |path: &Path| path.leads_to(to) || path.home == [to.0, to.1];
        let last = self.last.as_ref().filter(|(_, until)| until.elapsed() < LATE);
        self.told.as_ref().or(last.map(|(path, _)| path)).is_some_and(leads)
            || last.is_some_and(|(path, _)| leads(path))
    }
    /// The game's window has its old size again, for example after its own full screen, and stands where the script in
    /// KWin had put it before that. So it does not belong there. KWin and the game can both move it then, one after the
    /// other, so that also counts for the next moment.
    pub fn had_put_it(&mut self, old: &Rect, new: &Rect) -> bool {
        let other = (old.w, old.h) != (new.w, new.h);
        let Some((_, until)) = self.last.as_mut().filter(|(path, _)| other && path.leads_back_to(new)) else {
            return false;
        };
        *until = Instant::now();
        true
    }
}

fn far(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

impl Above {
    // ---- is it needed, and does it fit ----

    /// Looks for a way for the real mouse. If the game does not need it, or there is none, the mouse is passed on.
    pub fn find_way(&mut self, layout: &Layout, home: (i32, i32)) {
        let there = self.real.fit.is_some() || self.real.path.is_some();
        if there && self.active && self.pointer_waits() && self.layout.as_ref() == Some(layout) {
            return;
        }
        // In full screen a picture that is not bigger lies exactly on the game, see `Hand::straight`.
        let same = layout.frame.is_none() && layout.grid.onto_surface(layout.area) == layout.place;
        let wanted = self.needs_real_mouse() && !same;
        self.real.fit = if wanted && self.is_on_top(layout) && self.is_calm() { self.fit_glass(layout) } else { None };
        self.real.path = if wanted && self.real.fit.is_none() { self.find_path(layout, home) } else { None };
    }

    /// The glass covers the whole screen, so it must not be there while another program is in front. And the X server
    /// gives the mouse to whatever is above the game's window, also if our picture hides that.
    fn is_on_top(&mut self, layout: &Layout) -> bool {
        let Some(family) = self.family.as_ref().filter(|_| self.active && layout.frame.is_none()) else { return false };
        if family::is_covered(&self.all, family, &layout.area) {
            self.real.covered += 1;
            self.tried("the game", |above| above.x.bring_to_front(above.front));
            return false;
        }
        self.real.covered < COVERED
    }
    fn is_calm(&mut self) -> bool {
        let touched = self.real.touched.filter(|_| self.real.goes_along());
        let left = touched.map_or(Duration::ZERO, |time| CALM.saturating_sub(time.elapsed()));
        if !left.is_zero() {
            self.after(left, |above| above.core.changed = true);
        }
        left.is_zero()
    }

    /// Everything changes its place right now, and the numbers from before would send the game's window somewhere else.
    pub fn find_no_way(&mut self) {
        (self.real.fit, self.real.path) = (None, None);
    }

    fn needs_real_mouse(&self) -> bool {
        let wish = &self.core.wish;
        // We cannot hide or enlarge a pointer that is not over our own surface.
        let plain = wish.pointer.hide_after.is_none() && wish.pointer.size == PointerSize::Desktop;
        let turns = wish.mouse == Mouse::View || (self.real.raw && wish.mouse == Mouse::Auto);
        self.kwin.is_some() && (self.real.native || (plain && turns))
    }

    /// The right glass for this picture. None: it would not be exact.
    fn fit_glass(&mut self, layout: &Layout) -> Option<Fit> {
        let grid = layout.grid;
        // The X server plays small screens only on its first one.
        let first = (grid.part.x, grid.part.y) == (0, 0);
        if !first || layout.frame.is_some() || self.real.fails {
            return None;
        }
        if self.real.glass.is_none() {
            match Glass::new() {
                Ok(glass) => self.real.glass = Some(glass),
                Err(e) => return self.no_glass(&format!("{e:#}")),
            }
        }
        let one = |at: i32| (f64::from(at) / grid.times).round() as i32;
        let Rect { x, y, w, h } = layout.place;
        let (place, own) = (Rect::new(one(x), one(y), one(w), one(h)), (layout.area.w, layout.area.h));
        let fit = Fit::find(self.real.glass.as_ref()?.sizes(), (grid.part.w, grid.part.h), place, own)?;
        // A game that is in full screen by itself must not be moved.
        let full = self.family.as_ref().is_some_and(|family| family.main.full);
        (!full || fit.at == (layout.area.x, layout.area.y)).then_some(fit)
    }

    fn no_glass(&mut self, why: &str) -> Option<Fit> {
        say!("the real mouse cannot come into this game: {why}");
        (self.real.fails, self.core.changed) = (true, true);
        None
    }

    fn find_path(&self, layout: &Layout, home: (i32, i32)) -> Option<Path> {
        let family = self.family.as_ref()?;
        let (grid, main, place) = (&layout.grid, &family.main, &layout.place);
        // A game that is in full screen by itself must not be moved.
        if self.real.stuck == Some((main.place.w, main.place.h)) || main.full {
            return None;
        }
        let one = |at: i32| f64::from(at) / grid.times;
        let corner = [one(place.x) + f64::from(grid.part.x), one(place.y) + f64::from(grid.part.y)];
        let lift = layout.frame.is_none() && self.active;
        let picture = (corner, [one(place.w), one(place.h)]);
        let mut path = Path::new(picture, &layout.area, &main.place, self.real.times.0, lift);
        let boxes = family.pieces.iter().filter(|piece| !piece.free).map(|piece| piece.id);
        path.windows = [main.id].into_iter().chain(boxes).collect();
        path.home = [home.0, home.1];
        Some(path)
    }

    /// The game's window goes to the corner that the glass wants. Our picture hides all of it there too.
    pub fn put_game_in_corner(&mut self, id: u32, now: (i32, i32), to: (i32, i32)) {
        let corner = self.real.home.map(|(_, home)| Corner::new(id, to, home, self.real.times.0));
        if self.real.corner != corner {
            self.tried("the way home", |above| above.real.note.write(&above.x, corner.as_ref()));
            self.real.corner = corner;
        }
        if now == to || self.asked.insert(id, to) == Some(to) {
            return;
        }
        let (times, last) = self.real.asked;
        let again = last.is_some_and(|last| last.elapsed() < Duration::from_secs(1));
        self.real.asked = (if again { times + 1 } else { 0 }, Some(Instant::now()));
        if self.real.asked.0 > ASKS {
            self.no_glass("the desktop does not leave its window in the corner");
            return;
        }
        self.tried("the game's window", |above| above.x.move_exactly(id, to));
    }

    // ---- where the game's window belongs meanwhile ----

    /// The game's window as it stands without the glass and the script. A game that is in full screen by itself has the
    /// right place already, and it goes home when that is over.
    pub fn at_home(&self, main: &Seen) -> Seen {
        let at = self.real.home.filter(|(id, _)| *id == main.id && !main.full).map(|(_, at)| at);
        let (x, y) = at.unwrap_or((main.place.x, main.place.y));
        Seen { place: Rect { x, y, ..main.place }, ..main.clone() }
    }
    pub fn remember_home(&mut self, main: &Seen, home: (i32, i32)) {
        if main.full {
            return;
        }
        let away = self.real.fit.is_some() || self.real.path.is_some() || self.real.goes_along();
        self.real.home = (away || (main.place.x, main.place.y) != home).then_some((main.id, home));
        if self.real.fit.is_none() {
            self.real.asked = (0, None);
        }
    }
    /// `times`: dots of the X server for one of the desktop. When the player changes that, the desktop moves all
    /// windows on the X server's screen, and for itself they stay where they are.
    pub fn scale_home(&mut self, times: f64) {
        let old = self.real.times.0;
        if old == times {
            return;
        }
        self.real.times = (times, (old > 0.0).then(Instant::now));
        // We can hear of the moved window first, and believe that the player did it.
        let lost = self.real.lost.take().filter(|(_, since)| since.elapsed() < LATE).map(|(home, _)| home);
        self.real.home = lost.or(self.real.home);
        if let Some((_, at)) = self.real.home.as_mut().filter(|_| old > 0.0) {
            let one = |at: i32| (f64::from(at) * times / old).round() as i32;
            *at = (one(at.0), one(at.1));
        }
    }
    pub fn was_just_scaled(&self) -> bool {
        self.real.times.1.is_some_and(|since| since.elapsed() < LATE)
    }
    /// How far the game's window is away from its own place. None: it stands there, or nobody has to bring it back.
    pub fn way_home(&self) -> Option<(i32, i32)> {
        let main = self.family.as_ref().map(|family| &family.main).filter(|main| !main.full)?;
        let (_, at) = self.real.home.filter(|(id, _)| *id == main.id)?;
        Some((at.0 - main.place.x, at.1 - main.place.y)).filter(|way| *way != (0, 0))
    }
    /// Our picture goes away.
    pub fn bring_game_home(&mut self) {
        let main = self.family.as_ref().map(|family| &family.main);
        let (Some((id, at)), false) = (self.real.home, main.is_some_and(|main| main.full)) else { return };
        if main.is_some_and(|main| main.id == id && (main.place.x, main.place.y) == at) {
            return self.forget_home();
        }
        if self.asked.insert(id, at) != Some(at) {
            self.tried("the game's window", |above| above.x.move_exactly(id, at));
        }
    }
    /// Somebody else moved it, so it belongs there.
    pub fn forget_home(&mut self) {
        let old = self.real.lost.filter(|(_, since)| since.elapsed() < LATE);
        self.real.lost = old.or(self.real.home.map(|home| (home, Instant::now())));
        self.real.home = None;
    }

    /// The same, but it was going along with the mouse. A player does that once. Wine does it each time when a game
    /// asked for a smaller screen, because it rounds all places to the dots of that one.
    pub fn was_pushed(&mut self) {
        if self.real.told.is_none() {
            return;
        }
        let (times, last) = self.real.pushes;
        let again = last.is_some_and(|last| last.elapsed() < Duration::from_secs(1));
        self.real.pushes = (if again { times + 1 } else { 1 }, Some(Instant::now()));
        if self.real.pushes.0 >= ASKS {
            self.no_path("the game puts it somewhere else");
        }
    }
    fn no_path(&mut self, why: &str) {
        say!("the game's window cannot go along with the mouse: {why}");
        self.real.stuck = self.family.as_ref().map(|family| (family.main.place.w, family.main.place.h));
        (self.real.pushes, self.core.changed) = ((0, None), true);
    }

    // ---- opening the way, and giving the mouse to it ----

    pub fn change_way(&mut self) {
        if self.real.is_held() {
            // The desktop gives the mouse to nobody else now.
            return self.look_whether_it_turns();
        }
        if !self.has_turned() {
            return;
        }
        if self.real.given && self.real.told.is_some() && self.turns_view() && self.pointer_over_game() {
            return self.let_it_turn();
        }
        self.change_glass();
        self.change_path();
        let give = self.may_give_mouse() && self.is_ready() && (self.real.given || self.frees_pointer());
        if give != self.real.given {
            self.give_mouse(give);
        }
    }

    fn change_glass(&mut self) {
        let wanted = self.real.fit.filter(|fit| {
            let stands = self.layout.as_ref().is_some_and(|layout| (layout.area.x, layout.area.y) == fit.at);
            self.active && stands && !self.hand.through
        });
        if self.real.glass.as_ref().and_then(Glass::laid) != wanted {
            self.lift_glass();
            if let Some(fit) = wanted {
                self.lay_glass(fit);
            }
        }
    }

    /// The game shows no pointer now, or our surface has not put the player's one back to its place yet. If the game
    /// turns its view, it would take every move of its window for a step of the mouse. So nothing may move meanwhile.
    /// And while we pass a click on, Wine counts its place from where the window stood when it heard of that last.
    fn pointer_waits(&self) -> bool {
        let back = self.hand.back || self.real.back.is_some();
        self.hand.hidden || self.hand.through || back || self.keeps_pointer() || self.hand.passes_click_on()
    }
    /// The game does not let its pointer out of a place. Wine remembers that place on the screen, and so it would be
    /// wrong as soon as the game's window moves.
    fn keeps_pointer(&self) -> bool {
        !self.real.native && self.family.as_ref().is_some_and(Family::keeps_pointer)
    }

    /// While we pass the mouse on, the game's window is at home. Only if the pointer waits, it stays where it is.
    fn change_path(&mut self) {
        let may = self.may_give_mouse();
        if self.clicks.wait() && self.real.given && may {
            return;
        }
        let told = self.real.told.as_ref().filter(|_| self.pointer_waits());
        let wanted = self.real.path.as_ref().map(|path| path.with(!may));
        let wanted = wanted.filter(|path| may || told.is_some_and(|told| told.with(true) == *path));
        if self.real.told != wanted && self.click_is_read() {
            if self.real.given && !may {
                self.give_mouse(false);
            }
            self.tell_script(wanted);
        }
    }

    /// The game begins to turn its view, and the mouse is in its window already. It stays there, so no step gets lost.
    fn let_it_turn(&mut self) {
        self.let_button_go();
        self.tell_script(self.real.told.as_ref().map(|path| path.with(true)));
        (self.real.given, self.real.back) = (false, None);
        self.tried("the mouse", |above| above.x.listen_to_mouse(false));
        self.set_through(true);
    }
    pub fn tell_script(&mut self, path: Option<Path>) {
        if chatty() {
            say!("the script is told: {path:?}");
        }
        if self.real.told.is_none() && path.is_some() {
            say!("the game's window goes along with the mouse");
        }
        if path.is_none() {
            (self.real.lies, self.real.known) = (None, None);
        } else if !self.real.given && self.real.told.as_ref().is_none_or(Path::stands_still) {
            // It is on its way to the mouse.
            (self.real.lies, self.real.known) = (Some(Instant::now()), None);
        }
        if let Some(path) = self.real.told.as_ref().filter(|_| path.is_none()) {
            // The script brings it there, and after that it can go somewhere else.
            self.asked.insert(path.windows[0], (path.home[0], path.home[1]));
            self.core.changed = true;
        }
        self.tried("the way of the game's window", |above| above.real.note.write(&above.x, path.as_ref()));
        self.real.corner = None;
        let old = std::mem::replace(&mut self.real.told, path);
        self.real.last = old.map(|path| (path, Instant::now())).or(self.real.last.take());
    }

    fn lay_glass(&mut self, fit: Fit) {
        match self.real.glass.as_mut().map(|glass| glass.lay(fit)) {
            Some(Ok(())) => self.real.lies = Some(Instant::now()),
            Some(Err(e)) => drop(self.no_glass(&format!("{e:#}"))),
            None => {}
        }
    }
    /// Closes the way, whichever it is. If the mouse is on it, that belongs to our surface again.
    pub fn close_way(&mut self) {
        self.lift_glass();
        if self.real.told.is_some() {
            if self.real.given {
                self.give_mouse(false);
            }
            self.real.turns = None;
            self.tell_script(None);
        }
    }
    pub fn lift_glass(&mut self) {
        if self.real.lies.is_none() || self.real.told.is_some() {
            return;
        }
        if self.real.given {
            self.give_mouse(false);
        }
        (self.real.lies, self.real.known, self.real.turns) = (None, None, None);
        self.tried("the glass", |above| above.real.glass.as_mut().map_or(Ok(()), Glass::lift));
    }
    /// Our picture goes away, or the screens are different now.
    pub fn forget_ways(&mut self) {
        self.close_way();
        (self.real.glass, self.real.fit, self.real.path, self.real.back) = (None, None, None, None);
        // When the window has to go to the corner the next time, that is no sign that the desktop does not leave it there.
        self.real.asked = (0, None);
        self.bring_game_home();
    }
    /// The script in KWin brings the game's window back, but only as long as it is there itself.
    pub fn wait_for_home(&mut self) {
        let Some((path, until)) = &self.real.last else { return };
        let home = (path.home[0], path.home[1]);
        while until.elapsed() < SEEN && self.x.place(path.windows[0]).is_ok_and(|place| (place.x, place.y) != home) {
            std::thread::sleep(LOOK);
        }
    }

    /// The last thing that we do: the mouse is back in the game now, see `remind_of_hold`.
    pub fn leave_mouse_there(&mut self) {
        let since = Instant::now();
        while self.hand.hidden && since.elapsed() < COMES {
            if self.pointer_over_game() {
                self.remind_now();
                break;
            }
            std::thread::sleep(LOOK);
        }
    }

    /// The desktop has put the glass at its place between the other windows, or the game's window under the mouse.
    /// Before that a click would go to somebody else.
    fn is_ready(&mut self) -> bool {
        let Some(since) = self.real.lies else { return false };
        if self.real.known.is_none() {
            let known = match &self.real.told {
                Some(path) => self.is_under_mouse(path, since),
                None => since.elapsed() > SEEN || self.real.glass.as_ref().is_some_and(Glass::is_known),
            };
            if !known && self.real.told.is_some() && since.elapsed() > STUCK {
                self.no_path("the desktop does not let it");
                return false;
            }
            if !known {
                self.wake_in(LOOK);
                return false;
            }
            self.real.known = Some(Instant::now());
        }
        let wait = if self.real.told.is_some() { Duration::ZERO } else { READY };
        let left = self.real.known.map_or(wait, |known| wait.saturating_sub(known.elapsed()));
        if !left.is_zero() {
            self.wake_in(left);
            return false;
        }
        // The glass only takes a click to the right place if the game knows that its window stands in the corner.
        self.real.given || self.real.told.is_some() || self.game_knows_place()
    }

    fn is_under_mouse(&self, path: &Path, since: Instant) -> bool {
        let (Some(family), Some(layout)) = (&self.family, &self.layout) else { return false };
        // While the mouse is somewhere else, nobody tells us where.
        if !self.hand.inside {
            return since.elapsed() > READY;
        }
        let mouse = layout.grid.onto_x((self.hand.at.0 as i32, self.hand.at.1 as i32));
        far(path.stand(mouse), (family.main.place.x, family.main.place.y)) <= 2
    }

    /// Everything stands so that each click goes to the window that the player sees there.
    fn may_give_mouse(&self) -> bool {
        let (Some(layout), Some(family)) = (&self.layout, &self.family) else { return false };
        // A game that hides its pointer without a held button is the business of `let_through`.
        let shown = self.real.native || !self.hand.hidden;
        // Dropped on another screen, the game's window has to get there first.
        let waits = self.hand.through || self.hand.back || self.real.back.is_some();
        let free = self.hand.is_free() && !waits && self.sent.is_none();
        let clear =
            if self.real.path.is_some() { self.is_path_clear(family) } else { self.is_glass_clear(layout, family) };
        free && shown && clear && family.stands_right() && !self.turns_view()
    }
    /// For the X server nothing lies above the game's windows.
    fn is_glass_clear(&self, layout: &Layout, family: &Family) -> bool {
        let area = layout.area;
        // The desktop holds the pointer only for the window in front, and the glass never is that.
        let held = family.kept.is_none_or(|kept| self.parts.len() < 2 && kept.common(&area) == Some(area));
        held && !family::is_covered(&self.all, family, &area)
    }
    /// For the desktop they lie right below our picture.
    fn is_path_clear(&self, family: &Family) -> bool {
        // Between a game and its box there could be another program.
        let clear = family.pieces.is_empty() || (self.active && !family::is_covered(&self.all, family, &family.area()));
        clear && !self.keeps_pointer()
    }

    fn give_mouse(&mut self, on: bool) {
        say!("the real mouse goes into the game: {on}");
        (self.real.given, self.real.held, self.real.came, self.hand.asked) = (on, false, None, (0, None));
        self.hand.wants = None;
        self.tried("the mouse", |above| above.x.listen_to_mouse(on));
        self.set_regions();
        self.desk.commit();
        if on {
            self.look_for_hold_soon();
        } else {
            self.let_button_go();
            self.guard_buttons();
            self.hold_pointer_again();
            // A game that hides its pointer now put it somewhere else, and starts to turn its view from there.
            if self.hand.hidden && !self.real.native && self.pointer_over_game() {
                self.real.back = self.dot_of_pointer().or(self.real.back);
            }
            self.want_mouse();
        }
    }

    /// Where the game has its pointer, counted from the corner of its window. That stays right when the window moves.
    /// None: it is not in there.
    fn dot_of_pointer(&self) -> Option<(i32, i32)> {
        let place = self.family.as_ref()?.main.place;
        let (at, _) = self.x.pointer().ok()?;
        place.contains(at.0.into(), at.1.into()).then_some((at.0 - place.x, at.1 - place.y))
    }
    /// The way back.
    pub fn place_of_dot(&self, (x, y): (i32, i32)) -> (i32, i32) {
        self.family.as_ref().map_or((x, y), |family| (x + family.main.place.x, y + family.main.place.y))
    }

    // ---- while a button is held ----

    /// A button was pressed or let go over the glass.
    pub fn button_changed(&mut self, pressed: bool) {
        if !self.real.given {
            return;
        }
        let was = std::mem::replace(&mut self.real.held, self.x.holds_button().unwrap_or(false));
        self.real.touched = Some(Instant::now());
        // The pointer was not put right in time. The next click must not go wrong too.
        if self.real.before.is_some() {
            self.rest_soon();
        }
        if was && !self.real.held {
            self.remember_turns();
            self.button_let_go();
        }
        if !pressed || was {
            // Everything that waited for it.
            self.core.changed = true;
            return;
        }
        (self.real.shown, self.real.should) = (!self.hand.hidden, None);
        (self.real.jumps, self.real.steps, self.real.pulled) = (0, 0, 0.0);
        // As on the desktop, a click brings the window under it to the front.
        let over = self.x.pointer().map_or(0, |(_, over)| over);
        self.real.holder = Some(over).filter(|over| self.family.as_ref().is_some_and(|family| family.has(*over)));
        if over != self.front && self.family.as_ref().is_some_and(|family| family.has_managed(over)) {
            self.tried("a window", |above| above.x.bring_to_front(over));
        }
    }

    /// Without that the first turn would be lost again after the next start. One turn alone can also be a novel that hid
    /// its pointer by chance.
    fn remember_turns(&mut self) {
        let turned = self.real.raw && std::mem::take(&mut self.real.steps) >= REMEMBERED.1;
        self.real.drags += u32::from(turned);
        if turned && self.real.drags == REMEMBERED.0 && !self.core.options.turns {
            self.core.tell(&Event::Turns);
        }
    }

    /// The game hides its pointer while a button is held. If it turns its view, the steps of the mouse count, and they
    /// must not become shorter. But it can also draw something under a pointer of its own, and then the place counts.
    fn look_whether_it_turns(&mut self) {
        if let Some(turns) = &mut self.real.turns {
            turns.over = None;
            if !self.hand.hidden && self.has_turned() && self.real.told.is_some() {
                self.tell_script(self.real.told.as_ref().map(|path| path.with(false)));
            }
            return;
        }
        let told = self.core.wish.mouse == Mouse::View && (self.real.jumps >= SURE.0 || self.real.steps >= SURE.1);
        // Programs of Linux hold the mouse for that and listen to its raw steps, and below the glass those are shorter
        // too. Nobody can ask for it while a button is held.
        let below = self.real.native && self.real.told.is_none() && self.core.wish.mouse != Mouse::Pointer;
        let surely = self.keeps_pointer() || self.real.jumps >= JUMPS || told || below;
        if !self.hand.hidden || !self.real.shown || !surely {
            return;
        }
        let Ok((at, _)) = self.x.pointer() else { return };
        let mouse = if let Some(path) = &self.real.told {
            self.tell_script(Some(path.with(true)));
            (f64::from(at.0), f64::from(at.1))
        } else if let (Some(fit), Some(glass)) = (self.real.fit, &self.real.glass) {
            if let Err(e) = glass.shorten(false) {
                say!("the steps of the mouse stay short: {e:#}");
            }
            fit.on_screen(at)
        } else {
            return;
        };
        self.real.turns = Some(Turns { mouse, over: None });
    }

    /// The button is not held any more, or the game shows its pointer again meanwhile. Many show it a little later than
    /// that, and put it back to where it was before. The answer: nothing has to be waited for.
    fn has_turned(&mut self) -> bool {
        let Some(turns) = &mut self.real.turns else { return true };
        let left = FREE.saturating_sub(turns.over.get_or_insert_with(Instant::now).elapsed());
        if self.hand.hidden && !left.is_zero() {
            self.wake_in(left);
            return false;
        }
        let mouse = (turns.mouse.0 as i32, turns.mouse.1 as i32);
        self.real.turns = None;
        let glass = self.real.glass.as_ref().filter(|_| self.real.told.is_none());
        if let Some(Err(e)) = glass.map(|glass| glass.shorten(true)) {
            self.no_glass(&format!("{e:#}"));
            return true;
        }
        let Ok((at, _)) = self.x.pointer() else { return true };
        // If the game put it somewhere else, the player's one belongs there too. Only our own surface can move it.
        self.real.back = self.dot_of_pointer().filter(|_| far(at, mouse) > 4);
        if self.real.back.is_none() {
            self.mouse_came(at);
        }
        true
    }

    // ---- moving ----

    /// The mouse came onto the glass, here on the whole screen. At this moment the X server forgets to make its way
    /// shorter, and only does it with the next movement. A click before that would be at a wrong place.
    pub fn mouse_came(&mut self, at: (i32, i32)) {
        if self.real.told.is_some() {
            return self.stepped();
        }
        let Some(fit) = self.real.fit.filter(|_| self.real.given && self.real.turns.is_none()) else { return };
        self.real.came = Some(at);
        if chatty() {
            let (now, picture) = (self.x.pointer().ok(), self.x.shows_pointer());
            say!("the mouse came onto the glass at {at:?}, the pointer is at {now:?}, a picture of it: {picture:?}");
        }
        let still = self.x.pointer().is_ok_and(|(now, _)| now == at);
        // If the game shows no pointer, the X server would hold the player's one after this.
        if still && self.x.shows_pointer().unwrap_or(false) {
            self.tried("the pointer", |above| above.x.point(fit.on_x(at)));
        }
    }

    /// It was on our surface until now, so nobody tells us when it is there.
    pub fn mouse_went_through(&mut self, looks: u32) {
        let Some(layout) = self.layout.as_ref().filter(|_| self.real.given && !self.hand.inside) else { return };
        if self.real.told.is_some() {
            // If the X server has told us already, we know exactly where the window stood when it came. Now it can stand
            // somewhere else.
            if self.real.before.is_none() {
                self.stepped();
            } else if !self.real.aims {
                self.rest_soon();
            }
            return;
        }
        let at = layout.grid.onto_x((self.hand.at.0 as i32, self.hand.at.1 as i32));
        match self.x.pointer() {
            Ok((now, _)) if far(now, at) <= 1 => self.mouse_came(now),
            _ if looks < LOOKS => {
                self.after(Duration::from_millis(1), move |above| above.mouse_went_through(looks + 1))
            }
            _ => {}
        }
    }

    /// The player moved the mouse over the game by this step, as the X server counts it.
    pub fn mouse_moved(&mut self, step: (f64, f64)) {
        if !self.real.given {
            return;
        }
        self.hand.answers.player_moved(Instant::now());
        let screen = self.layout.as_ref().map_or(Rect::default(), |layout| layout.grid.part);
        if let Some(turns) = &mut self.real.turns {
            let one = |at: f64, start: i32, long: i32| at.clamp(f64::from(start), f64::from(start + long.max(1) - 1));
            let mouse = (turns.mouse.0 + step.0, turns.mouse.1 + step.1);
            turns.mouse = (one(mouse.0, screen.x, screen.w), one(mouse.1, screen.y, screen.h));
            self.real.steps += 1;
            return;
        }
        if self.real.held {
            // The game has its pointer where the mouse is now, and not where it put it before.
            self.real.back = None;
            let clicked = self.real.is_clicking();
            self.real.pulled += step.0.abs() + step.1.abs();
            self.core.changed |= clicked && !self.real.is_clicking();
        }
        if self.may_turn() {
            self.look_for_jump(step, screen);
        } else if let Some(came) = self.real.came.take().filter(|_| !self.real.works) {
            self.look_whether_glass_works(came);
        }
        if self.real.told.is_some() {
            self.stepped();
        }
    }

    /// The game shows no pointer. A program of Linux can also turn its view without a held button. Then it puts its
    /// pointer back, or it holds the mouse and listens to its raw steps. After so many steps without any of that it only
    /// draws its own pointer, and nobody has to look any more.
    fn may_turn(&mut self) -> bool {
        if !self.hand.hidden {
            self.real.should = None;
            return false;
        }
        if self.real.held {
            return self.real.shown;
        }
        self.real.free += 1;
        let looks = self.real.native && self.real.free < RAW;
        if looks && self.real.free.is_power_of_two() {
            self.look_for_hold();
        }
        looks
    }

    /// Does this program of Linux hold the mouse, although no button is held and it shows no pointer? Then it turns its
    /// view, and the mouse has to go straight into its window.
    fn look_for_hold(&mut self) {
        let may = self.real.native && self.real.given && self.hand.hidden && !self.real.held && !self.real.holds;
        if may && self.x.is_pointer_held().unwrap_or(false) {
            (self.real.holds, self.core.changed) = (true, true);
        }
    }
    /// Our picture comes now, and the mouse is still in the game itself.
    pub fn look_for_first_hold(&mut self) {
        self.read_pointer();
        if self.real.native && self.hand.hidden && self.pointer_over_game() {
            self.real.holds = self.x.is_pointer_held().unwrap_or(false);
        }
    }
    /// It hid its pointer just now, or got the mouse. Known before the first step, no step is too short.
    pub fn look_for_hold_soon(&self) {
        if self.real.native {
            self.after(HOLDS, Self::look_for_hold);
        }
    }

    /// The game shows no pointer. Does it put it somewhere else again and again?
    fn look_for_jump(&mut self, (x, y): (f64, f64), screen: Rect) {
        let Ok((now, _)) = self.x.pointer() else { return };
        // At the edge of the screen it stands still, although the mouse goes on.
        let edge = |at: (i32, i32)| self.real.fit.map_or(at, |fit| fit.on_x(at));
        let (first, last) = (edge((screen.x, screen.y)), edge((screen.right() - 1, screen.bottom() - 1)));
        let one = |at: f64, step: f64, first: i32, last: i32| (at + step).min(last.into()).max(first.into());
        let here = (f64::from(now.0), f64::from(now.1));
        let should = self.real.should.map_or(here, |at| (one(at.0, x, first.0, last.0), one(at.1, y, first.1, last.1)));
        // The steps are added up, because each one can be smaller than a dot.
        let jumped = (should.0 - here.0).abs().max((should.1 - here.1).abs()) > 3.0;
        self.real.jumps += u32::from(jumped);
        self.real.should = Some(if jumped { here } else { should });
        self.real.steps += 1;
        if jumped && !self.real.held {
            // Then the mouse has to go straight into its window, see `let_through`. No step may become shorter.
            self.hand.answers.game_moved(Instant::now(), now);
        }
    }

    /// The mouse came onto the glass here, and moved now for the first time.
    fn look_whether_glass_works(&mut self, came: (i32, i32)) {
        let Some(fit) = self.real.fit else { return };
        let (short, Ok((now, _))) = (fit.on_x(came), self.x.pointer()) else { return };
        let clear = far(short, came) > 40 && far(now, short).min(far(now, came)) < 10;
        self.real.works = clear && far(now, short) < far(now, came);
        if clear && !self.real.works {
            self.no_glass("the X server does not play a small screen");
        }
    }

    // ---- while the game's window goes along ----

    /// Did only the script in KWin move the game's window? Then everything on our picture stays as it is, and nobody
    /// has to look around.
    pub fn went_along(&mut self, event: &ConfigureNotifyEvent) -> bool {
        let to = Rect::new(event.x.into(), event.y.into(), event.width.into(), event.height.into());
        let ours = self.sent.is_none() && self.real.may_have_moved_it((to.x, to.y));
        let (Some(family), Some(layout)) = (&mut self.family, &mut self.layout) else { return false };
        let (now, stood) = (family.main.place, family.stand());
        if event.window != family.main.id {
            let known = family.came_to(event.window, &to) && self.real.told.is_some();
            if chatty() {
                say!("the window {:#x} is at {}, {} now, ours: {known}", event.window, to.x, to.y);
            }
            self.remember_stand(stood);
            return known;
        }
        if (to.w, to.h) != (now.w, now.h) || !ours {
            return false;
        }
        let step = (to.x - now.x, to.y - now.y);
        if chatty() {
            say!("the game's window went along by {step:?} to {}, {}", to.x, to.y);
        }
        let (left, menu) = (family.go_along(step), family.has_menu());
        (layout.area.x, layout.area.y) = (layout.area.x + step.0, layout.area.y + step.1);
        self.remember_stand(stood);
        // Wine counts the place of the pointer before it knows the new one of its window.
        self.real.late |= menu || step != (0, 0);
        for (window, to) in left {
            // The desktop does not look after these, so its script cannot move them.
            self.tried("a menu", |above| above.x.move_to(window, to));
        }
        if self.hand.through {
            // The mouse may only go to where it stands.
            self.set_regions();
            self.desk.commit();
        } else if self.real.told.is_some() {
            self.real.known = self.real.known.or(Some(Instant::now()));
        } else {
            // It came home, and the rest of us has to know that.
            self.look = true;
        }
        true
    }

    /// The game's window was seen here. If the script in KWin has put it there and the message about that is still on
    /// its way, its menus have to come too.
    pub fn take_menus_along(&mut self, id: u32, to: &Rect) {
        let ours = self.sent.is_none() && self.real.may_have_moved_it((to.x, to.y));
        let same =
            |family: &&Family| family.main.id == id && (family.main.place.w, family.main.place.h) == (to.w, to.h);
        let Some(family) = self.family.as_ref().filter(same).filter(|_| ours) else { return };
        let (left, stood) = (family.take_along(&mut self.all, to), family.stand());
        if (to.x, to.y) != (family.main.place.x, family.main.place.y) {
            self.remember_stand(stood);
        }
        for (window, to) in left {
            self.tried("a menu", |above| above.x.move_to(window, to));
            self.real.late = true;
        }
    }

    /// The game's windows only go along because the mouse moved. But the X server does not say so when the pointer
    /// goes from one of them to another by that, and it can have counted from where that one stood before.
    fn remember_stand(&mut self, stood: Vec<(u32, Rect)>) {
        // As long as the mouse is on our own bar, the pointer of the X server stays where it is.
        if self.real.given && !self.hand.is_on_our_surface() {
            self.real.before.get_or_insert_with(|| stood.clone());
            self.rest_soon();
        }
        self.real.stands.push_back(stood);
        if self.real.stands.len() > STANDS {
            self.real.stands.pop_front();
        }
    }

    /// Where the game's window stood when the X server counted the place that its pointer has now. The window can be
    /// further already, and the pointer is put right only when the mouse rests.
    pub fn stood_at(&self) -> Option<(i32, i32)> {
        let main = &self.family.as_ref()?.main;
        let before = self.real.before.as_ref().and_then(|stood| stood.iter().find(|(id, _)| *id == main.id));
        let place = before.map_or(main.place, |(_, place)| *place);
        Some((place.x, place.y))
    }

    /// The mouse went from the game to a dot of ours. Whatever we asked about its place until now does not count.
    pub fn mouse_was_taken(&mut self) {
        (self.real.before, self.real.fresh) = (None, false);
    }

    /// The X server heard of a step of the mouse.
    fn stepped(&mut self) {
        if chatty() {
            say!("the mouse made a step, the pointer is at {:?}", self.x.pointer().ok());
        }
        self.real.before = self.family.as_ref().map(Family::stand);
        self.rest_soon();
    }
    /// We moved a menu, and the mouse stood still.
    pub fn menu_was_moved(&mut self) {
        self.real.late = true;
        self.rest_soon();
    }
    /// When nothing has moved for a moment, everything is put right.
    pub fn rest_soon(&mut self) {
        self.real.fresh = false;
        self.real.stepped = Some(Instant::now());
        if !std::mem::replace(&mut self.real.aims, true) {
            self.after(REST, Self::rested_mouse);
        }
    }
    fn rested_mouse(&mut self) {
        let left = self.real.stepped.map_or(Duration::ZERO, |time| REST.saturating_sub(time.elapsed()));
        if left.is_zero() {
            self.real.aims = false;
            if self.real.late && !std::mem::replace(&mut self.real.again, true) {
                self.after(AGAIN, Self::rested_again);
            }
            self.tried("the pointer", Self::aim);
            // A menu moves later than the rest, and until now the desktop only knew its old place.
            if self.real.given && self.family.as_ref().is_some_and(Family::has_menu) {
                self.tried("the mouse", |above| above.real.note.nudge(&above.x));
            }
        } else {
            self.after(left, Self::rested_mouse);
        }
    }
    /// The game may have counted with the old place of its window until now, and nobody else would tell it.
    fn rested_again(&mut self) {
        let left = self.real.stepped.map_or(Duration::ZERO, |time| AGAIN.saturating_sub(time.elapsed()));
        if left.is_zero() {
            (self.real.again, self.real.late) = (false, true);
            self.tried("the pointer", Self::aim);
        } else {
            self.after(left, Self::rested_again);
        }
    }

    /// The mouse stands still. Now the game's pointer can be a dot or two beside the right one: the X server can hear
    /// of a step before the window moves, and the script knows the mouse only in whole dots.
    fn aim(&mut self) -> anyhow::Result<()> {
        // As long as the mouse is on our own bar, the game does not have it.
        let has_mouse = self.real.given && !self.hand.is_on_our_surface() && !self.clicks.wait();
        if !has_mouse || (self.real.before.is_none() && !self.real.late) {
            return Ok(());
        }
        let answer = self.x.pointer_with_echo()?;
        self.real.asked_at.push_back(answer);
        self.real.fresh = true;
        Ok(())
    }
    /// Now we know everything that the X server knew when it told us where the pointer is. If something has moved
    /// meanwhile, we come here again later.
    pub fn heard_echo(&mut self) {
        let Some((at, over)) = self.real.asked_at.pop_front() else { return };
        if self.real.fresh && self.real.asked_at.is_empty() && !self.hand.is_on_our_surface() {
            self.tried("the pointer", |above| above.put_right(at, over));
        } else if chatty() {
            say!("the pointer was at {at:?}, but something has moved since then");
        }
    }

    /// `at`: the pointer of the X server, over this window.
    fn put_right(&mut self, at: (i32, i32), over: u32) -> anyhow::Result<()> {
        let late = std::mem::take(&mut self.real.late);
        let (Some(family), true, None) = (&self.family, self.real.given, &self.real.turns) else { return Ok(()) };
        let other = family::is_in_front(&self.all, family, over);
        if other && self.is_there(at) {
            if chatty() {
                say!("the pointer stays at {at:?}, over another program");
            }
            self.real.before = None;
            return Ok(());
        }
        let right = self.right_place(at);
        let Some(right) = right.or((late && !other).then_some(at)) else {
            if chatty() {
                let waits = self.real.before.is_some();
                say!("the pointer stays at {at:?} over {over:#x}, the window is still on its way: {waits}");
            }
            return Ok(());
        };
        if chatty() {
            say!("the pointer is put from {at:?} to {right:?}");
        }
        if self.x.shows_pointer()? {
            // Also if it is there already. Many programs only look what lies under it when it moves.
            return self.x.point_from(at, right);
        }
        // Without a pointer that can be seen the X server would hold the player's one after that. So the window moves.
        let Some(family) = self.family.as_ref().filter(|family| family.pieces.is_empty()) else { return Ok(()) };
        let (id, now) = (family.main.id, (family.main.place.x, family.main.place.y));
        if right != at && far(right, at) <= 3 {
            self.x.move_exactly(id, (now.0 + at.0 - right.0, now.1 + at.1 - right.1))?;
        }
        Ok(())
    }

    /// The X server believes that the mouse is over another program that lies before our picture. If that is true, its
    /// pointer there is none of our business, and the script has put the game's window where it belongs with the mouse
    /// at this place. But if the mouse just came back from there, the X server counted from where the window stood
    /// before.
    fn is_there(&self, at: (i32, i32)) -> bool {
        let (Some(path), Some(family)) = (&self.real.told, &self.family) else { return true };
        path.strays((family.main.place.x, family.main.place.y), at) <= path.slack()
    }

    /// Where the pointer should be instead of here. None: it is right, or nobody can know that yet.
    fn right_place(&mut self, at: (i32, i32)) -> Option<(i32, i32)> {
        let (before, path, family) = (self.real.before.as_ref()?, self.real.told.as_ref()?, self.family.as_ref()?);
        let now = (family.main.place.x, family.main.place.y);
        // The X server counted from where the window under the mouse stood at that moment. That can be an older place
        // than the one we knew when we heard of it. But only the right one fits to where the script has put the window.
        let (current, older) = (family.stand(), self.real.stands.iter().rev());
        let holder = self.real.holder.filter(|_| self.real.held);
        let mice = [before, &current].into_iter().chain(older).map(|stood| family.place_of_mouse(stood, at, holder));
        // If none fits, the window is still on its way.
        let mouse = { mice }.find(|mouse| path.strays(now, *mouse) <= path.slack())?;
        self.real.before = None;
        path.pointer(now, mouse).filter(|right| *right != at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_ends_when_the_mouse_is_pulled() {
        let real = |given, held, pulled| Real { given, held, pulled, ..Real::default() };
        assert!(real(true, true, 3.0).is_clicking());
        assert!(real(true, true, PULLED).is_held() && !real(true, true, PULLED).is_clicking());
        assert!(!real(true, false, 0.0).is_held() && !real(false, true, 0.0).is_held());
    }

    #[test]
    fn only_the_script_can_have_put_it_there() {
        let (area, long) = (Rect::new(500, 300, 640, 480), ([240.0, 0.0], [1440.0, 1080.0]));
        let mut path = Path::new(long, &area, &area, 1.0, true);
        path.home = [500, 300];
        let (home, there) = ((500, 300), path.stand((900, 700)));
        let mut real = Real { told: Some(path.clone()), ..Real::default() };
        assert!(real.may_have_moved_it(home) && real.may_have_moved_it(there));
        assert!(!real.may_have_moved_it((3000, 10)));
        (real.told, real.last) = (None, Some((path, Instant::now())));
        assert!(real.may_have_moved_it(there), "the last message can come a little later");
        real.last = real.last.and_then(|(path, now)| Some((path, now.checked_sub(LATE)?)));
        assert!(!real.may_have_moved_it(there) && !Real::default().may_have_moved_it(home));
        // Much later the game comes back from its own full screen.
        let (full, back) = (Rect::new(0, 0, 1920, 1080), Rect::new(there.0, there.1, area.w, area.h));
        assert!(!Real::default().had_put_it(&full, &back));
        assert!(!real.had_put_it(&area, &back), "it did not change its size, so somebody moved it");
        assert!(!real.had_put_it(&full, &Rect { w: area.w + 9, ..back }), "nobody knows this size");
        assert!(!real.may_have_moved_it(home));
        assert!(real.had_put_it(&full, &back) && real.may_have_moved_it(home), "KWin can move it once more");
    }
}
