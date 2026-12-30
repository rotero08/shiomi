//! The player's mouse where our picture is a window of the X server. Then no desktop tells us what the mouse does over
//! our picture. So the X server has to: as long as we hold its mice, each of them goes its own way and tells us where
//! it is, and the pointer that the game sees stands still until we move it. `hand.rs` hears all that in the same words
//! as on a Wayland desktop.
//!
//! The mouse belongs to us as long as it is over our picture. Whether it is there, we work out ourselves: the X server
//! only knows the game's window there, because our own one has holes, see `window.rs`.
use std::time::{Duration, Instant};

use anyhow::Result;
use shiocore::Rect;
use smithay_client_toolkit::seat::pointer::{AxisScroll, BTN_LEFT, BTN_MIDDLE, BTN_RIGHT};
use x11rb::{
    NONE,
    protocol::{
        Event as XEvent,
        present::CompleteKind,
        xproto::{NotifyDetail, NotifyMode},
    },
};

use super::{
    Above,
    arrow::Arrow,
    desk::{Body, Desk, Gets, Kind, Shown, Way},
    family::Seen,
    hand::{Act, What},
    window::Pane,
};
use crate::{chatty, host::Host, pointer::Look, say};

/// While we do not hold the mice, we only hear that one was moved, and not where to. So often at most we ask.
const LOOKS: Duration = Duration::from_millis(10);
/// A new picture of ours takes the place of the old one. After this time it can be seen for certain.
const TAKES_OVER: Duration = Duration::from_millis(120);
/// When the mouse goes from one window to another one, it is over none of them for a moment.
const CROSSES: Duration = Duration::from_millis(3);
/// Another program holds the mouse, for example because its menu is open. After this time we try it again.
const HELD: Duration = Duration::from_millis(50);
/// A key that works everywhere also takes the whole keyboard, but only for a moment. After this time it is a tool or a menu.
const KEYS_TAKEN: Duration = Duration::from_millis(40);
/// While we have lent the mice, we look so often whether they are still needed, if nobody says so.
const LENT: Duration = Duration::from_secs(1);
/// So often our picture comes back to the top in this time. If the desktop always puts another window there, it wins.
const RAISES: (u32, Duration) = (8, Duration::from_secs(1));

#[derive(Default)]
pub struct Mice {
    /// The player's pointer, on the X server's screen.
    at: (f64, f64),
    /// One of the mice was really moved. So the place that is told next comes from the player.
    moved: bool,
    /// Under a Wayland desktop: the mouse is suddenly here, in another window than before. See `mouse_is_at`.
    doubt: Option<(f64, f64)>,
    /// Without Wayland: where we put mice ourselves. The X server tells each of these places too.
    put: Vec<(u16, (f64, f64))>,
    /// The mouse that was moved last, and where the others were left. All of them move the same pointer.
    last: Option<u16>,
    left: Vec<(u16, (f64, f64))>,
    /// Somebody asks soon where the pointer is, and has to ask once more after that.
    asks: bool,
    again: bool,
    /// Our picture is new, and the mouse can be over it already.
    new: bool,
    /// So often the mouse came to our picture.
    comings: u32,
    /// Without Wayland we draw the pointer ourselves.
    arrow: Option<Arrow>,
    raised: Option<(Instant, u32)>,
    /// Another program is in front, and our picture was put below it.
    low: bool,
    /// Another program took the whole keyboard, although the game is in front.
    keys_taken: Option<Instant>,
    /// It has the mice too. See `Above::lend_mice`.
    lent: bool,
}

impl Mice {
    pub fn new(desk: &Desk) -> Result<Self> {
        let arrow = match &desk.way {
            Way::Windows(windows) if windows.kind == Kind::Alone => Some(Arrow::new(windows.ways())?),
            _ => None,
        };
        Ok(Self { arrow, ..Self::default() })
    }
}

/// The X server counts places in parts of a dot, 65536 are a whole one.
fn place(x: i32, y: i32) -> (f64, f64) {
    (f64::from(x) / 65536.0, f64::from(y) / 65536.0)
}
fn dot((x, y): (f64, f64)) -> (i32, i32) {
    (x.floor() as i32, y.floor() as i32)
}
fn is_same(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0
}

/// The X server counts the wheel as buttons too.
fn meaning(button: u32, down: bool, time: u32) -> Option<What> {
    let step = |parts: i32| AxisScroll { value120: parts, discrete: parts.signum(), ..AxisScroll::default() };
    let button = match button {
        1 => BTN_LEFT,
        2 => BTN_MIDDLE,
        3 => BTN_RIGHT,
        side @ 8..=20 => side - 8 + 0x113,
        4..=7 if down => {
            let turn = step(if button % 2 == 0 { -120 } else { 120 });
            let (across, down) = if button < 6 { (step(0), turn) } else { (turn, step(0)) };
            return Some(What::Turns { across, down, time });
        }
        _ => return None,
    };
    Some(if down { What::Presses { button, time } } else { What::LetsGo { button, time } })
}

impl Above {
    /// What the X server says only because our picture is one of its windows. Gives back what is left for everybody else.
    pub fn heard_as_window(&mut self, event: XEvent) -> Option<XEvent> {
        if !self.desk.is_window() {
            return Some(event);
        }
        let ours = |window: u32| self.x.is_ours(window);
        match event {
            XEvent::ConfigureNotify(event) if ours(event.window) => {}
            XEvent::MapNotify(event) if ours(event.window) => {
                // A window that the desktop looks after comes later than we ask for it, and what was drawn before is lost.
                if event.window == self.x.top {
                    (self.core.changed, self.core.draw.again) = (true, true);
                }
            }
            XEvent::UnmapNotify(event) if ours(event.window) => {}
            XEvent::DestroyNotify(event) if ours(event.window) => {}
            XEvent::CirculateNotify(event) if ours(event.window) => {}
            XEvent::PresentCompleteNotify(event) if self.x.cover == event.window => {
                if event.kind == CompleteKind::NOTIFY_MSC {
                    self.next_is_wanted();
                    if std::mem::take(&mut self.mice.new) {
                        self.look_when_let_go();
                    }
                } else {
                    self.core.draw.seen(Duration::from_micros(event.ust));
                }
            }
            XEvent::XinputRawMotion(event) if self.x.is_mouse(event.deviceid) => self.mice.moved = true,
            XEvent::XinputMotion(event) if self.x.is_mouse(event.deviceid) => {
                self.mouse_is_at(event.deviceid, place(event.root_x, event.root_y), event.time);
            }
            XEvent::XinputButtonPress(event) if self.x.is_mouse(event.deviceid) => {
                self.button_was(event.detail, true, event.time);
            }
            XEvent::XinputButtonRelease(event) if self.x.is_mouse(event.deviceid) => {
                self.button_was(event.detail, false, event.time);
            }
            XEvent::XinputEnter(event) if self.x.is_mouse(event.deviceid) => {
                if event.event == self.x.root() && self.desk.kind() == Kind::Inner {
                    self.is_it_gone(true);
                }
            }
            // The mice are not ours, but one of them is over our window: beside the picture, or on the bar of a box.
            XEvent::EnterNotify(event) if ours(event.event) => self.look_for_player(),
            XEvent::LeaveNotify(event) if ours(event.event) => self.look_for_player(),
            XEvent::MotionNotify(event) if ours(event.event) => self.mouse_moves_somewhere(),
            XEvent::ButtonPress(event) if ours(event.event) => {
                self.button_without_hold(event.detail.into(), true, event.time);
            }
            XEvent::ButtonRelease(event) if ours(event.event) => {
                self.button_without_hold(event.detail.into(), false, event.time);
            }
            XEvent::LeaveNotify(event) if event.detail == NotifyDetail::INFERIOR => self.mouse_moves_somewhere(),
            XEvent::FocusOut(event) if event.mode == NotifyMode::GRAB => {
                self.mice.keys_taken = Some(Instant::now());
                self.after(KEYS_TAKEN, Self::lend_mice);
            }
            XEvent::FocusIn(event) if event.mode == NotifyMode::UNGRAB => self.keys_are_back(),
            XEvent::XinputRawMotion(_) => {
                self.mouse_moves_somewhere();
                self.moved_aside();
            }
            XEvent::XinputHierarchy(event) => {
                if self.x.is_about_mice(&event) {
                    self.mice_changed();
                }
            }
            other => return Some(other),
        }
        None
    }

    // ---- where the player's pointer is ----

    /// One of the mice that we hold is here now.
    fn mouse_is_at(&mut self, mouse: u16, at: (f64, f64), time: u32) {
        if let Some(n) = self.mice.put.iter().position(|(which, to)| *which == mouse && is_same(*to, at)) {
            // We did that.
            self.mice.put.remove(n);
            return;
        }
        let doubt = self.mice.doubt.take();
        if !std::mem::take(&mut self.mice.moved) {
            // Our own window has holes where those of the game stand. When the mouse crosses the edge of a hole, the
            // desktop first says where it is now, and then that it was moved. So we wait for that for a moment.
            if self.desk.kind() == Kind::Inner && self.hole_at(at) != self.hole_at(self.mice.at) {
                self.mice.doubt = Some(at);
                self.after(CROSSES, |above| {
                    if let Some(at) = above.mice.doubt.take() {
                        above.game_put_mouse(at);
                    }
                });
                return;
            }
            return self.game_put_mouse(at);
        }
        if chatty() && doubt.is_some() {
            say!("the mouse crossed the edge of a window");
        }
        if self.mice.put.iter().any(|(which, _)| *which == mouse) {
            // This is from before we put it somewhere else.
            return;
        }
        self.mice.at = self.with_other_mice(mouse, at);
        self.tell_place(time);
    }

    /// The X server moves a pointer in the name of the mouse that was used last. We hold that one, so it did not reach
    /// the pointer that the game sees.
    fn game_put_mouse(&mut self, at: (f64, f64)) {
        if is_same(at, self.mice.at) {
            return;
        }
        if chatty() {
            say!("the game puts its pointer to {at:?}, the player's one is at {:?}", self.mice.at);
        }
        self.game_moves_pointer(dot(at));
        // Under a Wayland desktop the mouse tells its real place again with the next movement.
        if self.desk.kind() == Kind::Alone {
            self.put_mice(self.mice.at);
        } else if self.hand.hidden {
            self.tried("the pointer", |above| above.x.end_turning());
        }
    }

    /// Without Wayland each mouse that we hold has a place of its own. But the player has only one pointer, and whatever
    /// mouse is moved, it goes on from where it is.
    fn with_other_mice(&mut self, mouse: u16, at: (f64, f64)) -> (f64, f64) {
        if self.desk.kind() != Kind::Alone || self.mice.last.is_none_or(|last| last == mouse) {
            self.mice.last = Some(mouse);
            return at;
        }
        let from = self.mice.at;
        self.mice.left.extend(self.mice.last.replace(mouse).map(|last| (last, from)));
        let was = self.mice.left.iter().rposition(|(which, _)| *which == mouse).map(|n| self.mice.left.remove(n).1);
        let was = was.unwrap_or(from);
        let to = (from.0 + at.0 - was.0, from.1 + at.1 - was.1);
        if !is_same(to, at) {
            self.put_mouse(mouse, to);
        }
        to
    }

    /// While we do not hold the mice, somebody has to ask where the pointer is.
    fn mouse_moves_somewhere(&mut self) {
        if self.x.holds_pointer().is_some() {
            return;
        }
        if std::mem::replace(&mut self.mice.asks, true) {
            self.mice.again = true;
            return;
        }
        // As long as a button is held, the mouse stays with the window where it was pressed.
        if !self.x.is_button_held().unwrap_or(false) {
            self.look_for_player();
        }
        self.after(LOOKS, |above| {
            above.mice.asks = false;
            if std::mem::take(&mut above.mice.again) {
                above.mouse_moves_somewhere();
            }
        });
    }
    /// Is the player's pointer over our picture?
    pub fn look_for_player(&mut self) {
        if self.x.holds_pointer().is_some() || self.desk.shown.is_none() || self.mice.lent {
            return;
        }
        let Ok(((x, y), over)) = self.x.pointer() else { return };
        // The pointer of the X server stays where it was when the player's one goes to a window of Wayland.
        if self.desk.kind() == Kind::Inner && over == NONE {
            return self.mouse_is_gone();
        }
        self.mice.at = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let time = self.time();
        self.tell_place(time);
    }

    /// The player holds a button that somebody else heard: the title bar of the desktop, or the game itself. If we took the
    /// mice now, nobody there would hear that it is let go. The desktop would drag the window on, and the game would
    /// believe in a held button.
    pub fn is_pressed_elsewhere(&self) -> bool {
        let ours = self.x.holds_pointer().is_some() || !self.hand.is_free();
        self.desk.is_window() && !ours && self.x.is_button_held().unwrap_or(false)
    }
    /// Our picture came while the mouse stood still. A button that is held right then was not meant for it.
    fn look_when_let_go(&mut self) {
        if self.is_pressed_elsewhere() {
            self.after(LOOKS, Self::look_when_let_go);
        } else {
            self.look_for_player();
        }
    }

    pub fn is_in_hole(&self) -> bool {
        self.hole_at(self.mice.at).is_some()
    }
    /// In which hole of our window this place is.
    fn hole_at(&self, at: (f64, f64)) -> Option<usize> {
        let shown = self.desk.shown.as_ref()?;
        let (corner, holes) = (shown.screen.corner, &shown.regions.as_ref()?.holes);
        let at = (at.0 - f64::from(corner.0), at.1 - f64::from(corner.1));
        holes.iter().position(|hole| hole.contains(at.0, at.1))
    }

    /// Tells the hand what the place of the pointer means for our picture.
    fn tell_place(&mut self, time: u32) {
        let Some((at, ours)) = self.place_on_ours() else { return };
        let ours = ours && !self.is_under_other();
        self.show_arrow();
        let what = match (ours, self.hand.inside) {
            // Under a Wayland desktop the X server only shows a pointer after one of its mice was really moved.
            (true, false) if self.desk.kind() == Kind::Inner && !self.x.used_last().unwrap_or(false) => return,
            (true, false) => {
                self.mice.comings = self.mice.comings.wrapping_add(1);
                What::Comes { serial: self.mice.comings }
            }
            (false, false) => return,
            // As long as a button is held, the mouse stays with the window where it was pressed.
            (false, true) if self.hand.is_free() => What::Leaves,
            _ => What::Moves { time },
        };
        let comes = matches!(what, What::Comes { .. });
        self.player_does(Act { at, what });
        self.player_did();
        let held = self.x.holds_pointer().is_some() || self.hand.straight || self.hand.through;
        if comes && self.hand.inside && !held {
            // Another program has the mice.
            self.hand.inside = false;
            self.after(HELD, Self::look_for_player);
        }
    }
    /// The player's pointer, counted from the corner of our picture. Does our picture want it there?
    fn place_on_ours(&self) -> Option<((f64, f64), bool)> {
        let shown = self.desk.shown.as_ref()?;
        let (corner, size) = (shown.screen.corner, shown.size);
        let at = (self.mice.at.0 - f64::from(corner.0), self.mice.at.1 - f64::from(corner.1));
        let on_screen = Rect::new(0, 0, size.0, size.1).contains(at.0, at.1);
        let gets = shown.regions.as_ref().and_then(|regions| regions.at(at));
        Some((at, on_screen && gets == Some(Gets::We)))
    }

    /// Another program has put a window above our picture that no desktop looks after, for example the bar of Shiomi or a
    /// message. Does the mouse hit it? Such a window can be much bigger than the part of it that takes the mouse, and
    /// only the X server knows that part.
    fn is_under_other(&self) -> bool {
        let (family, at) = (self.family.as_ref(), self.mice.at);
        let other = |window: &&Seen| {
            let of_game = family.is_some_and(|family| family.has(window.id));
            window.free && !of_game && window.place.contains(at.0, at.1) && self.x.is_over_ours(window)
        };
        let mut others = self.all.iter().filter(other).peekable();
        if others.peek().is_none() {
            return false;
        }
        let hit = match self.x.holds_pointer() {
            Some(_) => self.x.under_mouse(self.mice.last),
            None => self.x.pointer().map(|(_, window)| window),
        };
        hit.is_ok_and(|hit| others.any(|window| window.id == hit || window.outer == hit))
    }

    /// Under a Wayland desktop: the mouse went out of a window of the X server. Did it come into another one?
    fn is_it_gone(&mut self, first: bool) {
        if !self.hand.inside || self.x.under_mice().is_ok_and(|window| window != NONE) {
            return;
        }
        // Xwayland crashes if a program moves its hidden pointer now while we hold the mice, see `X::take_pointer`.
        let hurry = self.real.native && self.hand.hidden;
        if first && !hurry {
            self.after(CROSSES, |above| above.is_it_gone(false));
        } else {
            self.mouse_is_gone();
        }
    }
    fn mouse_is_gone(&mut self) {
        if let Some((at, _)) = self.place_on_ours().filter(|_| self.hand.inside) {
            self.player_does(Act { at, what: What::Leaves });
            self.player_did();
        }
    }

    // ---- buttons ----

    fn button_was(&mut self, button: u32, down: bool, time: u32) {
        let Some((at, what)) = self.place_on_ours().map(|(at, _)| at).zip(meaning(button, down, time)) else { return };
        if self.hand.inside {
            self.player_does(Act { at, what });
            self.player_did();
        }
    }
    fn button_without_hold(&mut self, button: u32, down: bool, time: u32) {
        self.look_for_player();
        // Otherwise the mouse itself tells it.
        if self.x.holds_pointer().is_none() {
            self.button_was(button, down, time);
        }
    }

    // ---- lending the mice ----

    /// A screenshot tool or a menu takes the keyboard and the pointer of the X server. But as long as we hold the mice, that
    /// pointer stands where the game has it, and not where the player sees one. So the tool would draw its box somewhere
    /// else. A game takes the keyboard for its own window, and then the X server says nothing.
    fn lend_mice(&mut self) {
        let waited = self.mice.keys_taken.is_some_and(|since| since.elapsed() >= KEYS_TAKEN);
        if self.mice.lent || !waited {
            return;
        }
        say!("another program wants the keyboard and the mouse");
        self.mice.lent = true;
        self.pointer_gone();
        self.after(LENT, Self::are_mice_needed);
    }
    /// The game's window can be gone or behind meanwhile, and then nobody tells us that it is over.
    fn are_mice_needed(&mut self) {
        if !self.mice.lent {
            return;
        }
        if self.x.are_keys_held().unwrap_or(false) {
            self.after(LENT, Self::are_mice_needed);
        } else {
            self.keys_are_back();
        }
    }
    fn keys_are_back(&mut self) {
        self.mice.keys_taken = None;
        if std::mem::take(&mut self.mice.lent) {
            self.look_when_let_go();
        }
    }

    // ---- holding the mice ----

    pub fn take_mice(&mut self) -> Result<()> {
        if self.x.holds_pointer().is_some() {
            return Ok(());
        }
        self.x.take_mice()?;
        // SDL 3 only knows a pointer that was there before the click.
        let game = self.family.as_ref().map(|family| family.main.id).filter(|_| self.real.native);
        if game.is_some_and(|game| self.x.is_deaf(game).unwrap_or(false)) {
            self.tried("the second pointer", |above| above.x.add_second());
        }
        (self.mice.moved, self.mice.doubt, self.mice.last) = (false, None, None);
        self.mice.put.clear();
        self.mice.left.clear();
        if self.desk.kind() == Kind::Alone {
            self.x.show_pointer(false)?;
            self.put_mice(self.mice.at);
        }
        self.hand.sprite.dress_again();
        Ok(())
    }

    /// `stays`: the pointer of the X server stays where the game has it. Otherwise it goes to where the player sees it.
    pub fn give_mice_back(&mut self, stays: bool) {
        if self.x.holds_pointer().is_none() {
            return;
        }
        let there = self.desk.kind() == Kind::Alone || self.x.under_mice().is_ok_and(|window| window != NONE);
        let to = (!stays && there).then(|| dot(self.mice.at));
        self.tried("the mice", |above| above.x.give_mice_back(to));
        self.tried("the pointer", |above| {
            above.mice.arrow.as_mut().map_or(Ok(()), Arrow::hide)?;
            above.x.show_pointer(true)
        });
    }

    /// A mouse was put in or pulled out.
    fn mice_changed(&mut self) {
        self.tried("the mice", |above| above.x.find_mice());
        if self.x.holds_pointer().is_some() && self.desk.kind() == Kind::Alone {
            (self.mice.last, self.mice.moved) = (None, false);
            self.mice.put.clear();
            self.mice.left.clear();
            self.put_mice(self.mice.at);
        }
    }

    /// Moves the player's own pointer. `at`: on our picture.
    pub fn put_player_at(&mut self, at: (f64, f64)) {
        let Some(corner) = self.desk.shown.as_ref().map(|shown| shown.screen.corner) else { return };
        self.mice.at = (at.0 + f64::from(corner.0), at.1 + f64::from(corner.1));
        if self.x.holds_pointer().is_some() {
            self.put_mice(self.mice.at);
            self.mice.left.clear();
            // Nobody will tell it.
            self.hand.at = at;
            self.show_arrow();
        } else {
            let at = dot(self.mice.at);
            self.tried("the pointer", |above| above.x.point(at));
        }
    }
    fn put_mice(&mut self, at: (f64, f64)) {
        for mouse in self.x.mice().to_vec() {
            self.put_mouse(mouse, at);
        }
    }
    fn put_mouse(&mut self, mouse: u16, at: (f64, f64)) {
        self.mice.put.push((mouse, at));
        self.tried("a mouse", |above| above.x.put_mouse(mouse, at));
    }

    // ---- what can be seen ----

    /// The player's pointer looks like this now. `times` and `scale`: as in `Sprite::wear`. Under a Wayland desktop it
    /// always has the look that the game gives it, see `X::take_mice`.
    pub fn wear(&mut self, look: Look, times: f64, scale: f64) {
        let held = self.x.holds_pointer().is_some();
        let Some(arrow) = self.mice.arrow.as_mut().filter(|_| held) else { return };
        let Some(look) = self.hand.sprite.new_look(look) else { return };
        let picture = match look {
            Look::Picture => self.hand.sprite.sized(&self.core.wish.pointer, times, scale),
            Look::Shape(_) => Some(arrow.usual().clone()),
            Look::Nothing | Look::Unknown => None,
        };
        let worn = arrow.wear(picture.as_ref());
        self.tried("the look of the pointer", |_| worn);
        self.show_arrow();
    }
    fn show_arrow(&mut self) {
        if self.x.holds_pointer().is_none() {
            return;
        }
        let at = dot(self.mice.at);
        self.tried("the pointer", |above| above.mice.arrow.as_mut().map_or(Ok(()), |arrow| arrow.stand_at(at)));
    }

    /// Our picture is a new window.
    pub fn window_is_new(&mut self) {
        let Some(pane) = self.pane().map(|pane| (pane.id, pane.top())) else { return };
        (self.x.cover, self.x.top) = pane;
        (self.mice.new, self.mice.low) = (true, false);
        (self.core.changed, self.core.draw.again) = (true, true);
        self.after(TAKES_OVER, |above| above.desk.old = None);
        self.tried("the mouse", |above| above.x.listen_to_mouse(true));
    }
    fn pane(&self) -> Option<&Pane> {
        match &self.desk.shown.as_ref()?.body {
            Body::Pane(pane) => Some(pane),
            Body::Layer(_) => None,
        }
    }

    /// A window that comes to the front lies above all others then, also above our picture. But as long as the game is in
    /// front, ours belongs above it and everything that the desktop looks after. The others have to be seen, for example
    /// a box that asks for the password.
    pub fn stay_on_top(&mut self) {
        if self.pane().is_none_or(Pane::is_looked_after) {
            return;
        }
        let place = if self.active { self.place_on_top() } else { self.place_behind() };
        let Some(over) = place else { return };
        self.mice.low = !self.active;
        let (since, times) =
            self.mice.raised.filter(|(since, _)| since.elapsed() < RAISES.1).unwrap_or((Instant::now(), 0));
        self.mice.raised = Some((since, times + 1));
        if times >= RAISES.0 {
            return self.after(RAISES.1, |above| above.look = true);
        }
        if chatty() {
            say!("our picture has to lie above {over:x?}");
        }
        self.tried("our picture", |above| {
            let low = above.mice.low;
            if let Some(Shown { body: Body::Pane(pane), .. }) = &mut above.desk.shown {
                pane.raise(over, low)?;
            }
            above.mice.arrow.as_ref().map_or(Ok(()), Arrow::raise)
        });
    }

    /// The game is in front: which window our picture has to be put above. The second None: all of them.
    fn place_on_top(&self) -> Option<Option<u32>> {
        let family = self.family.as_ref()?;
        if self.mice.low {
            return Some(None);
        }
        let covers = |window: &&Seen| (!window.free || family.has(window.id)) && self.x.is_over_ours(window);
        self.all.iter().rfind(covers).map(|window| Some(window.outer))
    }
    /// Another program is in front: then our picture belongs right above the game, and below everything that lies there.
    /// None: that is so already.
    fn place_behind(&self) -> Option<Option<u32>> {
        let family = self.family.as_ref().filter(|_| self.is_away())?;
        let top = self.all.iter().rposition(|window| family.has(window.id))?;
        let covered = |window: &Seen| !window.small && !self.x.is_over_ours(window);
        let wrong = self.x.is_over_ours(&self.all[top]) || self.all[top + 1..].iter().any(covered);
        wrong.then_some(Some(self.all[top].outer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_of_the_x_server_get_the_numbers_of_linux() {
        let of = |button| match meaning(button, true, 0) {
            Some(What::Presses { button, .. }) => Some(button),
            _ => None,
        };
        assert_eq!([1, 2, 3, 8, 9].map(of), [Some(0x110), Some(0x112), Some(0x111), Some(0x113), Some(0x114)]);
        assert_eq!([0, 4, 7, 200].map(of), [None; 4]);
    }

    #[test]
    fn the_wheel_turns_in_four_ways() {
        let turn = |button| match meaning(button, true, 0) {
            Some(What::Turns { across, down, .. }) => Some((across.value120, down.value120)),
            _ => None,
        };
        assert_eq!([4, 5, 6, 7].map(turn), [Some((0, -120)), Some((0, 120)), Some((-120, 0)), Some((120, 0))]);
        assert!(meaning(4, false, 0).is_none(), "the end of a step is no step");
    }

    #[test]
    fn places_are_read_in_parts_of_a_dot() {
        assert_eq!(place(100 << 16 | 1 << 15, -3 << 16), (100.5, -3.0));
        assert_eq!(dot((100.9, -0.5)), (100, -1));
        assert!(is_same((5.5, 7.0), (5.0, 7.9)) && !is_same((5.0, 7.0), (6.0, 7.0)));
    }
}
