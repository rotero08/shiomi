//! The mouse over a game that already runs. The pointer that the player sees is the desktop's own one, and it is over
//! our picture, so the game would hear nothing of it. That is why we hold the pointer of the X server and always put
//! it where the player's pointer is in the picture. Buttons and the wheel are sent to the window that is there. The
//! keyboard never comes here, it goes to the game by itself.
//!
//! What the player does is told by the desktop, or by the X server if our picture is a window of it, see `mice.rs`.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use anyhow::Result;
use shiocore::{Mouse, PointerSize, Rect, WindowSize, sizes};
use smithay_client_toolkit::{
    reexports::{
        client::{
            Connection, QueueHandle,
            protocol::{wl_pointer::WlPointer, wl_seat::WlSeat},
        },
        protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape,
    },
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{AxisScroll, BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler},
    },
};

use super::{
    Above,
    corners::{Corners, Found, Means, Sent},
    desk::{Kind, Way},
    family::{Family, Under},
    turning::Turning,
};
use crate::{
    chatty,
    host::Host,
    pointer::{ARROW, Look, Sprite},
    say,
};
use shiocore_engine::{
    answers::Answers,
    bars::Button,
    frame::{Frame, Part, nearest_on_line},
};

/// So long a 3D game has to show its pointer again until we believe it. Some let it blink for one picture.
const SHOWN: Duration = Duration::from_millis(100);
/// After this time we ask the desktop once more to give the mouse to the game, and so often at most.
const ASK: Duration = Duration::from_millis(10);
const ASKS: u32 = 50;
/// No mouse goes so many dots at once. A pen does.
const JUMP: f64 = 150.0;
/// After the player's pointer left us, the X server hears where it went. That takes less than this.
const LEAVING: Duration = Duration::from_millis(3);
/// After we took the pointer of the X server, it needs 5 thousandths of a second until it shows that again. If the
/// player's mouse came into the game before that, it would be locked there for a moment.
const SHOWN_AGAIN: Duration = Duration::from_millis(8);
/// A game that turned its view with a held button shows its pointer again so soon after that.
const FREE: Duration = Duration::from_millis(200);
/// The player moves the mouse for so long and so far while the game hides its pointer and does not put it back.
const SILENT: (Duration, f64) = (Duration::from_millis(250), 60.0);
/// So often we look whether the game moved its pointer, while the X server would not tell us.
const LOOK: Duration = Duration::from_millis(100);
/// See `remind_of_hold`. More than once, because on a busy computer the mouse needs a moment to get there.
const REMINDED: [Duration; 3] = [Duration::from_millis(3), Duration::from_millis(30), Duration::from_millis(300)];
/// The desktop is asked again after this time to give us the mouse, then after twice that and so on, see `want_mouse`.
const WANTS: Duration = Duration::from_millis(4);
const WANTS_AGAIN: u32 = 5;
/// Our picture never waits longer than this before it goes away, see `tidies_up`.
const TIDIES: Duration = Duration::from_millis(100);
/// While the mouse goes straight into the game, we ask where it is after so long at most.
const ASIDE: Duration = Duration::from_millis(50);
/// On a dot that is ours in the middle of the game, the mouse rests if it is still there after this time.
const RESTS: Duration = Duration::from_millis(40);
/// So far from its line the pointer may be while it holds a corner of our window, in dots of the screen.
const BESIDE: f64 = 1.5;
/// Two clicks on the bar are a double click, if the second one comes so soon and so near.
const DOUBLE: (Duration, f64) = (Duration::from_millis(400), 6.0);

/// The player did this with the mouse.
#[derive(Clone, Debug)]
pub struct Act {
    /// On our surface, in dots of the desktop.
    pub at: (f64, f64),
    pub what: What,
}

/// All times are thousandths of a second on the clock of the desktop. Buttons have the numbers of Linux.
#[derive(Clone, Debug)]
pub enum What {
    /// The mouse is over our picture now. `serial`: a number for this coming.
    Comes {
        serial: u32,
    },
    Leaves,
    Moves {
        time: u32,
    },
    Presses {
        button: u32,
        time: u32,
    },
    LetsGo {
        button: u32,
        time: u32,
    },
    Turns {
        across: AxisScroll,
        down: AxisScroll,
        time: u32,
    },
}

impl From<&PointerEvent> for Act {
    fn from(event: &PointerEvent) -> Self {
        let what = match event.kind.clone() {
            PointerEventKind::Enter { serial } => What::Comes { serial },
            PointerEventKind::Leave { .. } => What::Leaves,
            PointerEventKind::Motion { time } => What::Moves { time },
            PointerEventKind::Press { time, button, .. } => What::Presses { button, time },
            PointerEventKind::Release { time, button, .. } => What::LetsGo { button, time },
            PointerEventKind::Axis { time, horizontal, vertical, .. } => {
                What::Turns { across: horizontal, down: vertical, time }
            }
        };
        Self { at: event.position, what }
    }
}

pub struct Hand {
    pub sprite: Sprite,
    seat: Option<WlSeat>,
    pub inside: bool,
    /// On our surface, in dots of the screen.
    pub at: (f64, f64),
    pressed: Option<Pressed>,
    /// A button was pressed while the game did not know yet where its window stands, see `knows.rs`. So it waits, and
    /// everything that the mouse did after it too.
    pub early: VecDeque<Act>,
    /// When the player let go of the last button while the game showed no pointer.
    let_go: Option<Instant>,
    /// What is left of a turn of the wheel that was no whole step yet, across and down. A whole step has 120 parts.
    rest: (i32, i32),
    drag: Option<Drag>,
    /// The X of a small box, or a button of our own bar, was pressed. It counts when the button is let go on it too.
    waiting: Option<Click>,
    /// The last click on our bar.
    clicked: Option<(Instant, (f64, f64))>,
    /// The game's pointer looks different now, and its picture must be read again.
    pub redrawn: bool,
    /// The game shows no pointer.
    pub hidden: bool,
    /// Whether the game turns its view by the mouse.
    pub answers: Answers,
    /// Where we asked the desktop to put the player's pointer. The movement that comes from that is not the player's.
    sent: Option<(f64, f64)>,
    /// The corners of the screen stay quiet in full screen. `passes`: the mouse is on one of the few dots that are ours
    /// for that, only for a moment, and belongs to the game.
    corners: Corners,
    passes: bool,
    /// So often it moved there.
    moves: u32,
    /// Where the pointer of the X server stood after our last move, as long as we have to look ourselves whether the
    /// game moved it.
    put: Option<(i32, i32)>,
    look_comes: bool,
    /// The mouse goes straight into the game's own window under our picture, because the game turns its view with it.
    pub through: bool,
    /// The game fills the screen by itself, and our picture lies exactly on its own one. So the mouse belongs to the
    /// game all the time, except on the bars that we draw for its boxes.
    pub straight: bool,
    /// Somebody soon looks where it is then.
    asks_aside: bool,
    /// How often we asked the desktop to do that, and when the last time, see `hand_over`.
    pub asked: (u32, Option<Instant>),
    /// The game does not hold its pointer, so it came out of the game's own window. It goes back to the middle.
    came_out: bool,
    /// Since when the game shows its pointer again meanwhile.
    shown: Option<Instant>,
    /// Somebody soon reads the pointer once more.
    reads_again: bool,
    /// When the pointer comes in the next time, it goes to the place where the game has its own.
    pub back: bool,
    /// Our picture wants to go away since then.
    pub leaves: Option<(Instant, Along)>,
    /// The mouse was in the game, and we want it back. So often we asked for it already.
    pub wants: Option<u32>,
}

/// While a button is held, everything goes to the window where the first one was pressed.
struct Pressed {
    buttons: Vec<u32>,
    /// The game's window, and the part of it that hears of the button.
    over: u32,
    to: u32,
    /// From the drawn window to the real one.
    shift: (i32, i32),
    /// The game turns its view as long as the button is held.
    turning: Option<Turning>,
    /// The game showed its pointer when the button was pressed.
    shown: bool,
    /// How far the player moved since the game hides it, and since when.
    silent: Option<(Instant, f64)>,
    /// Our window has no holes meanwhile, see `needs_no_holes`.
    whole: bool,
}

enum Drag {
    /// Our window is moved. Where the pointer holds it, counted from its corner.
    Window((f64, f64)),
    /// It is pulled at this side. How it stood at the start, and where the pointer was.
    Edge((i32, i32), Frame, (f64, f64)),
    /// A small box of the game is moved, held at this place in dots of the game.
    Box(u32, (i32, i32)),
}

#[derive(Clone, Copy, PartialEq)]
enum Click {
    Box(u32),
    Bar(Button),
}

/// Our picture goes away. Does the mouse have to come along with the game's window?
#[derive(Clone, Copy, PartialEq)]
pub enum Along {
    /// No, it stays where it is.
    No,
    /// Yes, as soon as our surface has it.
    Soon,
    /// It is at its place already.
    Done,
}

impl Hand {
    pub fn new(sprite: Sprite) -> Self {
        Self {
            sprite,
            seat: None,
            inside: false,
            at: (0.0, 0.0),
            pressed: None,
            early: VecDeque::new(),
            let_go: None,
            rest: (0, 0),
            drag: None,
            waiting: None,
            clicked: None,
            redrawn: true,
            hidden: false,
            answers: Answers::default(),
            sent: None,
            corners: Corners::default(),
            passes: false,
            moves: 0,
            put: None,
            look_comes: false,
            through: false,
            straight: false,
            asks_aside: false,
            asked: (0, None),
            came_out: false,
            shown: None,
            reads_again: false,
            back: false,
            leaves: None,
            wants: None,
        }
    }

    /// Our window is moved or pulled right now.
    pub fn drags_window(&self) -> bool {
        matches!(self.drag, Some(Drag::Window(_) | Drag::Edge(..)))
    }

    /// So the game does not have it, and the pointer of the X server stays where it was.
    pub fn is_on_our_surface(&self) -> bool {
        self.inside || self.passes
    }
    /// A button was pressed over the picture, and the game has it.
    pub fn passes_click_on(&self) -> bool {
        self.pressed.is_some()
    }
    /// Our picture goes away, and the mouse is already where it belongs then.
    fn is_home(&self) -> bool {
        self.leaves.is_some_and(|(_, along)| along == Along::Done)
    }
    /// No button is held over our surface.
    pub fn is_free(&self) -> bool {
        self.drag.is_none() && self.pressed.is_none() && self.early.is_empty()
    }

    /// The buttons that the game believes to be pressed, as X counts them.
    fn held(&self) -> u16 {
        let bit = |button: &u32| match number(*button) {
            n @ 1..=5 => 0x80 << n,
            _ => 0,
        };
        self.pressed.as_ref().map_or(0, |pressed| pressed.buttons.iter().map(bit).sum())
    }
}

/// The number of a mouse button for X. Its numbers 4 to 7 are the wheel.
fn number(button: u32) -> u8 {
    match button {
        0x110 => 1,
        0x112 => 2,
        0x111 => 3,
        side @ 0x113..=0x120 => (side - 0x113 + 8) as u8,
        _ => 0,
    }
}

/// How many whole steps the wheel made. The rest is kept for the next time.
fn steps(rest: &mut i32, scroll: &AxisScroll) -> i32 {
    // Older desktops only count whole steps, and a touchpad counts none. For the X server 10 dots are one step.
    let parts = match (scroll.value120, scroll.discrete) {
        (0, 0) => (scroll.absolute * 12.0) as i32,
        (0, steps) => steps * 120,
        (parts, _) => parts,
    };
    // Turned back: what was left of the other direction does not count.
    if parts.signum() * rest.signum() < 0 {
        *rest = 0;
    }
    *rest += parts;
    let whole = *rest / 120;
    *rest -= whole * 120;
    whole
}

impl Above {
    /// The dot of the X server's screen under the pointer, as our picture shows it. `free`: also beside the picture.
    /// Otherwise that is the nearest dot at its edge.
    fn in_game(&self, free: bool) -> Option<(i32, i32)> {
        let layout = self.layout.as_ref()?;
        let (place, area) = (layout.place, layout.area);
        // The middle of the dot under the pointer counts, not its corner. So the pointer is never more than half a dot
        // of the game off.
        let at = (self.hand.at.0.floor() + 0.5, self.hand.at.1.floor() + 0.5);
        let at = if free {
            let one = |at: f64, start: i32, long: i32, own: i32| {
                (at - f64::from(start)) * f64::from(own) / f64::from(long.max(1))
            };
            (one(at.0, place.x, place.w, area.w), one(at.1, place.y, place.h, area.h))
        } else {
            sizes::into_game(&place, (area.w, area.h), at)
        };
        Some((at.0.floor() as i32 + area.x, at.1.floor() as i32 + area.y))
    }

    /// The way back: the middle of the dot of our surface that shows the middle of the game's dot. A corner would not
    /// do: the desktop rounds a little, and then it would be the dot beside it.
    fn on_surface(&self, (x, y): (i32, i32)) -> Option<(f64, f64)> {
        let layout = self.layout.as_ref()?;
        let middle = |at: i32, start: i32| f64::from(at - start) + 0.5;
        let at = (middle(x, layout.area.x), middle(y, layout.area.y));
        let at = sizes::out_of_game(&layout.place, (layout.area.w, layout.area.h), at);
        Some((at.0.floor() + 0.5, at.1.floor() + 0.5))
    }

    fn frame_part(&self) -> Option<Part> {
        self.layout.as_ref()?.frame?.part(self.hand.at)
    }

    /// The window of the game under the pointer, and the point in it on the X server's screen.
    fn window_under(&self) -> Option<(Under, (i32, i32))> {
        if self.frame_part().is_some() {
            return None;
        }
        let at = self.in_game(false)?;
        Some((self.family.as_ref()?.under(at)?, at))
    }

    // ---- moving ----

    /// Tells the game where the pointer is now.
    fn point(&mut self, time: u32) -> Result<()> {
        if self.hand.is_home() {
            // The player's pointer is not over that dot of our picture any more, but of the game's own window.
            return Ok(());
        }
        if self.hand.drag.is_some() {
            self.drag();
            return Ok(());
        }
        let kept = self.keep_pointer();
        if let Some(pressed) = &self.hand.pressed {
            let Some(at) = kept.or_else(|| self.in_game(true)) else { return Ok(()) };
            let (to, at) = (pressed.to, (at.0 + pressed.shift.0, at.1 + pressed.shift.1));
            self.put_pointer(at)?;
            let (_, over) = self.x.pointer()?;
            // Outside of its window the game would not hear about it any more.
            if !self.family.as_ref().is_some_and(|family| family.has(over)) {
                self.x.motion(to, at, self.hand.held(), time)?;
            }
            return Ok(());
        }
        match (kept, self.window_under()) {
            (Some(at), _) => self.put_pointer(at),
            (None, Some((Under::Window { id, shift, .. }, at))) => {
                self.put_pointer_over(id, (at.0 + shift.0, at.1 + shift.1), time)
            }
            _ => Ok(()),
        }
    }

    /// Some games do not let the pointer out of their window, or out of a part of it.
    pub fn place_that_keeps(&self) -> Option<Rect> {
        let family = self.family.as_ref()?;
        // In window mode the player wants to get out of our window, to the rest of the desktop.
        let counts = !family.kept_on_screen || self.core.wish.full_screen;
        // Otherwise a hidden pointer that is held belongs to a 3D game.
        let pointer = !self.hand.hidden || self.core.wish.mouse == Mouse::Pointer;
        family.kept.filter(|_| self.active && pointer && counts)
    }

    /// The player's own pointer is not held by such a game, so it is put back. The answer is the point where it is
    /// then.
    fn keep_pointer(&mut self) -> Option<(i32, i32)> {
        let (kept, at) = (self.place_that_keeps()?, self.in_game(true)?);
        let inside = kept.nearest(at);
        if inside == at {
            return None;
        }
        // Rounding must not start a circle.
        let (real, now) = (self.on_surface(inside)?, self.hand.at);
        if (real.0 - now.0).abs() > 1.5 || (real.1 - now.1).abs() > 1.5 {
            self.move_real_pointer(inside);
        }
        Some(inside)
    }

    /// Something changed under the pointer: a box opened, or the picture has another size. The next click must reach
    /// what the player sees, even if the mouse does not move before.
    pub fn point_again(&mut self) {
        if self.passes_mouse_on() && self.hand.is_free() {
            let time = self.time();
            self.tried("the pointer", |above| above.point(time));
        }
    }

    /// The window of ours, or a box of the game, follows the pointer.
    fn drag(&mut self) {
        let at = self.hand.at;
        match &self.hand.drag {
            Some(Drag::Window(hold)) => {
                let Some(frame) = self.layout.as_ref().and_then(|layout| layout.frame) else { return };
                let corner = ((at.0 - hold.0).round() as i32, (at.1 - hold.1).round() as i32);
                self.middle = Some(Rect::new(corner.0, corner.1, frame.outer.w, frame.outer.h).middle());
                self.loose = Some(self.core.wish.window);
            }
            Some(Drag::Edge(side, frame, from)) => {
                let (from, line) = (*from, frame.diagonal(*side));
                let on_line = line.map_or(at, |way| nearest_on_line(from, way, at));
                let Some(area) = self.layout.as_ref().map(|layout| layout.area) else { return };
                let now = (frame.picture.w, frame.picture.h);
                let more = |to: f64, from: f64, side: i32| (to - from).round() as i32 * side;
                let asked = (now.0 + more(on_line.0, from.0, side.0), now.1 + more(on_line.1, from.1, side.1));
                let size = self.allowed(sizes::pulled((area.w, area.h), now, asked));
                (self.middle, self.pulled) = (Some(frame.pulled(*side, size)), Some(size.0));
                // The pointer stays at the corner. Each time the desktop needs a moment for that, so not for less.
                if (on_line.0 - at.0).hypot(on_line.1 - at.1) > BESIDE {
                    self.send_real_pointer(on_line);
                }
            }
            Some(Drag::Box(id, hold)) => {
                let (id, Some(at)) = (*id, self.in_game(true)) else { return };
                let to = (at.0 - hold.0, at.1 - hold.1);
                if let Some(to) = self.family.as_ref().and_then(|family| family.moved(id, to)) {
                    self.tried("a box", |above| above.move_window(id, to));
                }
            }
            None => {}
        }
        self.core.changed = true;
    }

    // ---- buttons ----

    fn press(&mut self, button: u32, time: u32) -> Result<()> {
        if let Some(pressed) = &mut self.hand.pressed {
            let (to, shift) = (pressed.to, pressed.shift);
            let held = self.hand.held();
            if let Some(pressed) = &mut self.hand.pressed {
                pressed.buttons.push(button);
            }
            let Some(at) = self.pressed_at(shift)? else { return Ok(()) };
            return self.x.button(to, at, number(button), true, held, time);
        }
        if let Some(part) = self.frame_part() {
            self.come_to_front(None)?;
            if button == BTN_LEFT {
                self.press_frame(part);
            }
            return Ok(());
        }
        // Beside the picture there is no game.
        let Some((under, at)) = self.window_under().filter(|_| self.is_on_picture()) else {
            return self.come_to_front(None);
        };
        match under {
            Under::Bar { id, close } => {
                self.come_to_front(Some(id))?;
                let piece = self.family.as_ref().and_then(|family| family.pieces.iter().find(|piece| piece.id == id));
                if button != BTN_LEFT {
                } else if close {
                    self.hand.waiting = Some(Click::Box(id));
                } else if let Some(place) = piece.map(|piece| piece.place) {
                    self.hand.drag = Some(Drag::Box(id, (at.0 - place.x, at.1 - place.y)));
                }
                Ok(())
            }
            Under::Window { id, shift, free } => {
                self.come_to_front((!free).then_some(id))?;
                let at = (at.0 + shift.0, at.1 + shift.1);
                self.put_pointer_over(id, at, time)?;
                let to = self.x.innermost(id, at)?;
                self.x.button(to, at, number(button), true, 0, time)?;
                self.clicks.passed_on(id);
                let (buttons, shown) = (vec![button], !self.hand.hidden);
                let whole = self.x.is_really_pressed() && !self.is_in_hole();
                self.hand.pressed =
                    Some(Pressed { buttons, over: id, to, shift, turning: None, shown, silent: None, whole });
                self.set_holes(whole);
                Ok(())
            }
        }
    }

    /// The game would count this click from where its window stood before.
    fn comes_early(&mut self, act: &Act) -> bool {
        if !matches!(act.what, What::Presses { .. }) || self.hand.pressed.is_some() {
            return false;
        }
        match self.window_under().filter(|_| self.is_on_picture()) {
            Some((Under::Window { id, .. }, _)) => !self.knows_place(id),
            _ => false,
        }
    }
    /// Everything that waited for the game goes on, one after the other.
    pub fn early_ones_go_on(&mut self) {
        while let Some(act) = self.hand.early.pop_front() {
            if self.comes_early(&act) {
                self.hand.early.push_front(act);
                return;
            }
            self.hear_mouse(&act);
        }
    }
    /// The player did something over our picture.
    pub fn player_does(&mut self, act: Act) {
        if self.hand.early.is_empty() && !self.comes_early(&act) {
            self.hear_mouse(&act);
        } else {
            self.hand.early.push_back(act);
        }
    }
    /// After one or more of these.
    pub fn player_did(&mut self) {
        let hand = &self.hand;
        let free = hand.inside && hand.is_free();
        self.tell_edge(free.then_some(hand.at));
    }
    fn hear_mouse(&mut self, act: &Act) {
        if self.desk.shown.is_none() {
            return;
        }
        self.tried("the mouse", |above| above.mouse(act));
        if chatty() {
            say!("mouse {:?} at {:?}, in the game {:?}", act.what, act.at, self.in_game(true));
        }
    }

    fn is_on_picture(&self) -> bool {
        self.layout.as_ref().is_some_and(|layout| layout.place.contains(self.hand.at.0, self.hand.at.1))
    }

    /// As on the desktop, a click brings the window under it to the front. None: any window of the game is enough.
    fn come_to_front(&mut self, window: Option<u32>) -> Result<()> {
        let Some(family) = &self.family else { return Ok(()) };
        let window = window.or_else(|| (!self.active).then_some(family.main.id));
        match window.filter(|window| *window != self.front) {
            Some(window) => self.x.bring_to_front(window),
            None => Ok(()),
        }
    }

    fn press_frame(&mut self, part: Part) {
        let Some(frame) = self.layout.as_ref().and_then(|layout| layout.frame) else { return };
        let at = self.hand.at;
        match part {
            Part::Button(button) => self.hand.waiting = Some(Click::Bar(button)),
            Part::Edge(across, down) => self.hand.drag = Some(Drag::Edge((across, down), frame, at)),
            Part::Title => {
                let near = |old: (f64, f64)| (old.0 - at.0).abs() <= DOUBLE.1 && (old.1 - at.1).abs() <= DOUBLE.1;
                let last = self.hand.clicked.take();
                if last.is_some_and(|(time, place)| time.elapsed() < DOUBLE.0 && near(place)) {
                    self.click_bar(Button::Big);
                    return;
                }
                self.hand.clicked = Some((Instant::now(), at));
                let hold = (at.0 - f64::from(frame.outer.x), at.1 - f64::from(frame.outer.y));
                self.hand.drag = Some(Drag::Window(hold));
            }
        }
    }

    fn click_bar(&mut self, button: Button) {
        let Some(game) = self.family.as_ref().map(|family| family.main.id) else { return };
        match button {
            Button::Small => self.tried("the game", |above| above.x.make_small(game)),
            Button::Big => self.player_wishes(|wish| wish.full_screen = true),
            Button::Close => self.tried("the game", |above| above.x.close(game)),
        }
    }

    fn release(&mut self, button: u32, time: u32) -> Result<()> {
        if let Some(pressed) = &mut self.hand.pressed {
            // The game only hears about buttons whose press it heard.
            let Some(n) = pressed.buttons.iter().position(|old| *old == button) else { return Ok(()) };
            let (to, shift, turned, whole) = (pressed.to, pressed.shift, pressed.turning.is_some(), pressed.whole);
            self.clicks.passed_on(pressed.over);
            let (held, at) = (self.hand.held(), self.pressed_at(shift)?);
            let last = self.hand.pressed.as_mut().is_some_and(|pressed| {
                pressed.buttons.remove(n);
                pressed.buttons.is_empty()
            });
            if last {
                (self.hand.pressed, self.hand.let_go) = (None, self.hand.hidden.then(Instant::now));
            }
            if let Some(at) = at {
                self.x.button(to, at, number(button), false, held, time)?;
            }
            self.set_holes(last && whole);
            if let (Some(at), true, true) = (at, last, turned) {
                self.stopped_turning(at);
                return Ok(());
            }
            // Now the window that is really under the pointer counts again.
            return if last { self.point(time) } else { Ok(()) };
        }
        if button != BTN_LEFT {
            return Ok(());
        }
        let drag = self.hand.drag.take();
        if let (Some(Drag::Edge(..)), Some(wide)) = (&drag, self.pulled.take()) {
            self.player_wishes(|wish| wish.window = WindowSize::Wide(wide.max(1) as u32));
            self.loose = Some(self.core.wish.window);
        }
        if matches!(drag, Some(Drag::Window(_))) {
            self.dropped();
        }
        if drag.is_some() {
            self.core.changed = true;
            return Ok(());
        }
        let under = match (self.frame_part(), self.window_under()) {
            (Some(Part::Button(button)), _) => Some(Click::Bar(button)),
            (_, Some((Under::Bar { id, close: true }, _))) => Some(Click::Box(id)),
            _ => None,
        };
        match self.hand.waiting.take().filter(|waiting| under == Some(*waiting)) {
            Some(Click::Bar(button)) => self.click_bar(button),
            Some(Click::Box(id)) => self.x.close(id)?,
            None => {}
        }
        Ok(())
    }

    /// Where the game has its pointer while a button is held.
    fn pressed_at(&self, shift: (i32, i32)) -> Result<Option<(i32, i32)>> {
        if self.is_turning() {
            return Ok(Some(self.x.pointer()?.0));
        }
        Ok(self.in_game(true).map(|at| (at.0 + shift.0, at.1 + shift.1)))
    }

    /// No button may stay pressed in the game when the pointer is gone.
    fn release_buttons(&mut self) {
        let time = self.time();
        while let Some(button) = self.hand.pressed.as_ref().and_then(|pressed| pressed.buttons.last().copied()) {
            self.tried("a button", |above| above.release(button, time));
            // Also if the window is gone.
            if let Some(pressed) = &mut self.hand.pressed {
                pressed.buttons.retain(|old| *old != button);
            }
        }
        let whole = self.hand.pressed.take().is_some_and(|pressed| pressed.whole);
        self.set_holes(whole);
        (self.hand.drag, self.hand.waiting, self.pulled) = (None, None, None);
    }

    /// Our window has a hole where the game's own one lies. When the mouse goes over its edge, some desktops say that it
    /// came anew (Sway), and their X server then lets every button go. So there is no hole while a button is held that
    /// was pressed beside it. The game does not need one: a button of our second pointer stays with its window.
    pub fn needs_no_holes(&self) -> bool {
        self.hand.pressed.as_ref().is_some_and(|pressed| pressed.whole)
    }
    fn set_holes(&mut self, changed: bool) {
        if changed {
            self.set_regions();
            self.core.changed = true;
        }
    }

    fn wheel(&mut self, across: &AxisScroll, down: &AxisScroll, time: u32) -> Result<()> {
        let turns = (steps(&mut self.hand.rest.0, across), steps(&mut self.hand.rest.1, down));
        let Some((Under::Window { id, shift, .. }, at)) = self.window_under() else { return Ok(()) };
        if turns == (0, 0) {
            return Ok(());
        }
        let at = (at.0 + shift.0, at.1 + shift.1);
        let (to, held) = (self.x.innermost(id, at)?, self.hand.held());
        for (turns, back, forth) in [(turns.1, 4, 5), (turns.0, 6, 7)] {
            // No hand turns it further in one go.
            for _ in 0..turns.abs().min(50) {
                let button = if turns > 0 { forth } else { back };
                self.x.button(to, at, button, true, held, time)?;
                self.x.button(to, at, button, false, held, time)?;
            }
        }
        Ok(())
    }

    // ---- the game's own pointer ----

    /// Puts the pointer that the game sees to this place.
    fn put_pointer(&mut self, at: (i32, i32)) -> Result<()> {
        self.x.point(at)?;
        // Read again, because the X server lets no pointer leave its screens.
        self.hand.put = if self.must_look() { Some(self.x.pointer()?.0) } else { None };
        Ok(())
    }

    /// The same over this window. If the X server believes that another one is there, we tell it ourselves. Wine gives a
    /// click to the last window that heard of the pointer.
    fn put_pointer_over(&mut self, id: u32, at: (i32, i32), time: u32) -> Result<()> {
        self.put_pointer(at)?;
        if self.family.as_ref().is_some_and(|family| family.is_below(id)) {
            self.x.motion(self.x.innermost(id, at)?, at, 0, time)?;
        }
        Ok(())
    }

    /// The X server does not always tell us that the game moved the pointer (see `X::used_last`). And a game that hides
    /// it may turn its view: if we missed that, the view would spin. That is worth a question for each movement.
    fn must_look(&self) -> bool {
        self.passes_mouse_on() && self.hand.leaves.is_none() && (self.hand.hidden || !self.x.tells)
    }
    /// The mouse is on our surface, and the game hears of it from us.
    fn passes_mouse_on(&self) -> bool {
        self.hand.inside && !self.hand.through && !self.hand.straight && !self.real.given
    }

    /// The view turns with a held button. Meanwhile the game puts its pointer back all the time.
    fn is_turning(&self) -> bool {
        self.hand.pressed.as_ref().is_some_and(|pressed| pressed.turning.is_some())
    }

    /// Looks whether the game moved the pointer, and says it.
    fn look_for_pointer(&mut self) -> Result<bool> {
        if self.is_turning() {
            return Ok(false);
        }
        let Some(put) = self.hand.put.take().filter(|_| self.must_look()) else { return Ok(false) };
        let (now, _) = self.x.pointer()?;
        self.hand.put = Some(now);
        if now == put {
            return Ok(false);
        }
        self.game_moved_pointer(now);
        // The desktop moves the player's pointer a little later. A click before that belongs there already.
        if !self.is_turning() {
            self.hand.at = self.on_surface(now).unwrap_or(self.hand.at);
        }
        Ok(true)
    }

    /// The view does not turn any more. The pointer is where the game has it, as without us.
    fn stopped_turning(&mut self, at: (i32, i32)) {
        self.hand.answers.stopped();
        // Nobody looked where the game puts it while the view turned.
        self.hand.put = self.hand.put.map(|_| at);
        self.move_real_pointer(at);
        self.hand.at = self.on_surface(at).unwrap_or(self.hand.at);
    }

    /// The player moves the mouse while the game turns its view with a held button, see `turning.rs`. `from`: where the
    /// player's pointer was before.
    fn turn(&mut self, from: (f64, f64)) -> Result<bool> {
        if self.hand.pressed.is_none() || !self.hand.hidden {
            return Ok(false);
        }
        self.look_for_pointer()?;
        let (at, layout) = (self.hand.at, self.layout.as_ref());
        let times = layout.map_or(1.0, |layout| f64::from(layout.place.w) / f64::from(layout.area.w.max(1)));
        let Some(turning) = self.hand.pressed.as_mut().and_then(|pressed| pressed.turning.as_mut()) else {
            self.look_for_raw(from);
            return Ok(false);
        };
        let (step, back) = (turning.step(from, at, times), turning.back(at));
        if step != (0, 0) {
            let (now, _) = self.x.pointer()?;
            self.x.point((now.0 + step.0, now.1 + step.1))?;
        }
        if let Some(start) = back {
            self.move_pointer(start);
        }
        Ok(true)
    }

    /// The game hid its pointer when the button was pressed, and it does not put it back. So perhaps it listens to the
    /// raw mouse. We cannot send that, but it hears it when the mouse is its own, see `real.rs`.
    fn look_for_raw(&mut self, from: (f64, f64)) {
        let at = self.hand.at;
        let Some(pressed) = self.hand.pressed.as_mut().filter(|pressed| pressed.shown && !self.real.raw) else {
            return;
        };
        let (since, far) = pressed.silent.get_or_insert((Instant::now(), 0.0));
        *far += (at.0 - from.0).hypot(at.1 - from.1);
        if since.elapsed() >= SILENT.0 && *far >= SILENT.1 {
            say!("the game may listen to the raw mouse");
            (self.real.raw, self.core.changed) = (true, true);
        }
    }

    /// The game can also move it while nothing else happens. If nobody would tell us, we look again and again.
    pub fn keep_looking(&mut self) {
        self.tried("the pointer", |above| above.look_for_pointer().map(drop));
        let alone = self.hand.put.is_some() && !self.x.tells;
        if alone && !std::mem::replace(&mut self.hand.look_comes, true) {
            self.after(LOOK, |above| above.hand.look_comes = false);
        }
    }

    /// The X server says that the game moves the pointer. It only says it, because we hold its mice. So it is our work
    /// to really do it.
    pub fn game_moves_pointer(&mut self, at: (i32, i32)) {
        if self.hand.inside && !self.hand.through {
            self.tried("the pointer", |above| above.put_pointer(at));
        }
        self.game_moved_pointer(at);
    }

    /// The pointer that the game sees is here now, and we did not move it. It must not be put here once more: the game
    /// would hear of two movements at the same moment, and Wine can leave the second one lying until the next one.
    fn game_moved_pointer(&mut self, at: (i32, i32)) {
        self.hand.answers.game_moved(Instant::now(), at);
        if self.hand.through || !self.hand.inside {
            return;
        }
        // While a button is held, that is right for every game. Otherwise the parts of a dot would get lost each time.
        let picture = self.game_on_surface().filter(|_| self.hand.hidden);
        if let (Some(picture), Some(pressed)) = (picture, &mut self.hand.pressed) {
            pressed.turning.get_or_insert_with(|| Turning::new(picture));
            return;
        }
        self.move_real_pointer(at);
    }

    /// Moves the player's own pointer over this dot of the game. Not while our picture goes away: then it gets its place
    /// from `bring_mouse_home` and from nobody else. A game that holds its pointer keeps it in its window, so when that
    /// goes home, the X server may have to push the pointer, and it looks as if the game had moved it.
    fn move_real_pointer(&mut self, at: (i32, i32)) {
        if let Some(at) = self.on_surface(at).filter(|_| self.hand.leaves.is_none()) {
            self.send_real_pointer(at);
        }
    }
    fn send_real_pointer(&mut self, at: (f64, f64)) {
        self.move_pointer(at);
        // The X server tells nothing after it, and nobody has to wait for that.
        self.hand.sent = self.hand.sprite.pointer.is_some().then_some(at);
    }
    /// The same without any thought about who else moves it. `at`: on our surface, in dots of the screen.
    fn move_pointer(&mut self, at: (f64, f64)) {
        let scale = self.desk.shown.as_ref().map_or(1.0, |shown| shown.scale);
        self.move_pointer_on_desktop((at.0 / scale, at.1 / scale));
    }
    /// In dots of the desktop.
    fn move_pointer_on_desktop(&mut self, at: (f64, f64)) {
        match self.desk.kind() {
            Kind::Surface => self.desk.move_pointer(&self.hand.sprite, at),
            Kind::Alone => self.put_player_at(at),
            Kind::Inner => {}
        }
    }

    /// The desktop says that the pointer is here now. Did the player do that?
    fn is_players_move(&mut self, at: (f64, f64)) -> bool {
        // The desktop counts in small parts of a dot.
        let same = |sent: (f64, f64)| (sent.0 - at.0).abs() < 0.1 && (sent.1 - at.1).abs() < 0.1;
        !self.hand.sent.take().is_some_and(same)
    }

    /// In full screen the corners of the desktop do nothing, see `corners.rs`. In our own window, and while another
    /// program is in front, they do what they always do. The answer is the size of the screen.
    fn keeps_corners_quiet(&self) -> Option<(i32, i32)> {
        let full = self.active && self.layout.as_ref().is_some_and(|layout| layout.frame.is_none());
        // The others look at the pointer of the X server for that, or do nothing while a window fills the screen.
        let looks = self.desk.kind() == Kind::Surface && self.desk.moves_pointer();
        self.desk.shown.as_ref().filter(|_| full && looks).map(|shown| shown.size)
    }
    /// These few dots are ours also where the mouse belongs to the game.
    pub fn own_corners(&self) -> Vec<Rect> {
        let size = self.keeps_corners_quiet().filter(|_| self.real.given);
        size.map(|size| self.hand.corners.ours(size)).unwrap_or_default()
    }

    /// The mouse is here now, in dots of the desktop. True: the player did not do that, the desktop did, because the
    /// player pushed it into a corner.
    fn corner_put_it_back(&mut self, at: (f64, f64), time: u32) -> bool {
        let Some(size) = self.keeps_corners_quiet() else { return false };
        let means = self.hand.corners.moved(at, time, size);
        if let Means::Shake(places) = &means {
            self.shake_pointer(places);
        }
        means != Means::Moved
    }

    /// The mouse came to our surface. True: only because it was pushed into a corner, and it goes back to the game.
    fn came_into_corner(&mut self, at: (f64, f64)) -> bool {
        self.hand.passes = false;
        let Some(size) = self.keeps_corners_quiet() else { return false };
        self.hand.corners.came(at, size);
        let games = self.real.given && self.hand.leaves.is_none() && !self.is_on_ours();
        let Some(sent) = self.hand.corners.sent_on(at, size).filter(|_| games) else { return false };
        self.hand.passes = true;
        self.mouse_was_taken();
        match sent {
            Sent::Now(places) => self.send_on(&places),
            Sent::IfItRests(beside) => self.send_on_later(beside),
        }
        true
    }
    /// The same, but it was on our surface before: on the black beside the picture.
    fn went_into_corner(&mut self, at: (f64, f64)) -> bool {
        let ours = self.own_corners().iter().any(|dots| dots.contains(at.0, at.1));
        if !ours || !self.hand.is_free() || self.is_on_ours() {
            return false;
        }
        self.pointer_left();
        self.came_into_corner(at)
    }
    /// The mouse goes on by itself, or it rests here.
    fn send_on_later(&mut self, beside: (f64, f64)) {
        let (serial, moves) = (self.hand.sprite.serial, self.hand.moves);
        self.after(RESTS, move |above| {
            if !above.hand.passes || above.hand.sprite.serial != serial {
                return;
            }
            if above.hand.moves == moves { above.send_on(&[beside]) } else { above.send_on_later(beside) }
        });
    }
    fn send_on(&mut self, places: &[(f64, f64)]) {
        let scale = self.desk.shown.as_ref().map_or(1.0, |shown| shown.scale);
        if let Some(last) = places.last() {
            self.hand.at = (last.0 * scale, last.1 * scale);
        }
        self.shake_pointer(places);
    }

    /// While the mouse is on such a dot or sent on from a corner, it is here now.
    fn passes_corner(&mut self, at: (f64, f64)) {
        self.hand.moves = self.hand.moves.wrapping_add(1);
        match self.keeps_corners_quiet().and_then(|size| self.hand.corners.finds(at, size)) {
            Some(Found::Dead(corner)) => {
                say!("the corner at {corner:?} does nothing, and belongs to the game now");
                self.set_regions();
                self.desk.commit();
                // The desktop only looks whose the mouse is when it moves.
                self.send_on(&[corner]);
            }
            Some(Found::Alive(places)) => self.send_on(&places),
            None => {}
        }
    }
    /// It does not only pass: the player clicks right here, or turns the wheel. Then it is ours like everywhere else.
    fn stops_passing(&mut self) -> Result<()> {
        self.hand.passes = false;
        self.hand.sprite.moved();
        let time = self.time();
        self.pointer_came(time)
    }
    fn shake_pointer(&mut self, places: &[(f64, f64)]) {
        for place in places {
            self.move_pointer_on_desktop(*place);
        }
    }

    /// Reads the picture of the pointer over the game.
    pub fn read_pointer(&mut self) {
        if !std::mem::take(&mut self.hand.redrawn) {
            return;
        }
        // The mice are not held for a program of Linux. So as long as the mouse is over our own surface, the X server
        // believes that it is over nothing, and the pointer that it shows is not the game's.
        if self.real.native && self.hand.inside && !self.pointer_over_game() {
            return;
        }
        let was = self.hand.hidden;
        match self.x.pointer_picture() {
            Ok(picture) => {
                self.hand.hidden = picture.is_none();
                self.hand.sprite.set_picture(picture);
            }
            // The X server does not show the pointer of a program that is gone. Then it is not the game's own either.
            Err(_) => {
                self.hand.hidden = false;
                self.hand.sprite.set_picture(None);
            }
        }
        if self.hand.hidden != was {
            self.hand.answers.pointer_changed();
        }
        if !self.hand.hidden {
            (self.real.free, self.real.holds) = (0, false);
        } else if !was {
            self.look_for_hold_soon();
        }
        if !self.hand.hidden && self.hand.pressed.as_mut().is_some_and(|pressed| pressed.turning.take().is_some()) {
            self.tried("the pointer", |above| above.x.pointer().map(|(at, _)| above.stopped_turning(at)));
        }
        // Only the look over the game itself says that it shows its pointer again. While the player's pointer is
        // somewhere else on the desktop, the X server believes that it is over nothing.
        let visible = self.hand.through && !self.hand.hidden;
        let over_game = visible && self.pointer_over_game();
        self.hand.shown = over_game.then(Instant::now);
        if over_game {
            self.wake_in(SHOWN + Duration::from_millis(10));
        } else if visible && !std::mem::replace(&mut self.hand.reads_again, true) {
            // When it comes back to the game and looks the same there, nobody tells us.
            self.after(LOOK, |above| (above.hand.reads_again, above.hand.redrawn) = (false, true));
        }
    }
    pub fn pointer_over_game(&self) -> bool {
        let over = self.x.pointer().map_or(0, |(_, over)| over);
        self.family.as_ref().is_some_and(|family| family.has_pointer(over))
    }

    /// Does the game turn its view by the mouse? Then it holds its hidden pointer, or puts it back again and again.
    pub fn turns_view(&self) -> bool {
        let Some(family) = &self.family else { return false };
        let (answers, now) = (&self.hand.answers, Instant::now());
        let held = || family.kept.is_some() && (!family.kept_on_screen || answers.stays_hidden(now));
        self.hand.hidden
            && match self.core.wish.mouse {
                Mouse::Auto => held() || self.real.holds || answers.turns(now),
                Mouse::Pointer => false,
                Mouse::View => true,
            }
    }

    /// Our picture of a game that fills the screen by itself has every dot where the game has it too. Then nobody has
    /// to pass the mouse on. But we cannot hide or enlarge a pointer that is not over our own surface.
    fn goes_straight(&self) -> bool {
        let (Some(layout), Some(family)) = (&self.layout, &self.family) else { return false };
        let pointer = &self.core.wish.pointer;
        let same_size = match pointer.size {
            PointerSize::Desktop | PointerSize::Picture => true,
            PointerSize::Times(times) => (times - 1.0).abs() < 0.01,
        };
        let same_place = layout.frame.is_none() && layout.grid.onto_surface(layout.area) == layout.place;
        let free = self.hand.is_free();
        same_place && family.stands_right() && same_size && pointer.hide_after.is_none() && (self.hand.straight || free)
    }

    /// Lets the mouse straight into the game, or takes it back.
    pub fn go_straight(&mut self) {
        let straight = self.goes_straight();
        if straight == self.hand.straight || (straight && !self.frees_pointer()) {
            return;
        }
        (self.hand.straight, self.hand.through, self.hand.shown, self.hand.asked) = (straight, false, None, (0, None));
        say!("the mouse belongs to the game itself: {straight}");
        if !straight {
            self.hold_pointer_again();
        }
        // Where our picture is a window, we need that all the time, see `mice.rs`.
        let listens = straight || (self.desk.is_window() && self.desk.shown.is_some());
        self.tried("the pointer", |above| above.x.listen_to_mouse(listens));
        self.set_regions();
        self.desk.commit();
    }

    /// Gives back the pointer of the X server, because the mouse should go into the game itself. False: not yet.
    pub fn frees_pointer(&mut self) -> bool {
        let left = self.x.holds_pointer().map_or(Duration::ZERO, |time| SHOWN_AGAIN.saturating_sub(time));
        if left.is_zero() {
            self.give_pointer_back(true);
        } else {
            self.wake_in(left);
        }
        left.is_zero()
    }

    /// While the mouse is over our picture, only we may move the pointer that the game sees. Where the mouse goes into
    /// the game itself, only our bars and the black edges are ours, and the game sees no pointer there.
    fn hold_pointer(&mut self) -> Result<()> {
        if self.hand.straight || self.real.given {
            return Ok(());
        }
        match self.desk.kind() {
            Kind::Surface if self.real.native => Ok(()),
            Kind::Surface => self.x.take_pointer(),
            Kind::Inner | Kind::Alone => self.take_mice(),
        }
    }
    pub fn hold_pointer_again(&mut self) {
        if self.hand.inside {
            self.tried("the pointer", Self::hold_pointer);
        }
    }

    /// The mouse moved over the game itself. Our own bar at the upper edge still has to know when it comes there.
    pub fn moved_aside(&mut self) {
        let aside = self.hand.straight || self.real.given;
        if !aside || std::mem::replace(&mut self.hand.asks_aside, true) {
            return;
        }
        self.after(ASIDE, |above| {
            above.hand.asks_aside = false;
            above.look_aside();
        });
    }
    fn look_aside(&mut self) {
        if self.hand.inside || !(self.hand.straight || self.real.given) {
            return;
        }
        let Ok((at, over)) = self.x.pointer() else { return };
        let over = self.family.as_ref().is_some_and(|family| family.has_pointer(over));
        let at = self.on_surface(at).filter(|_| over);
        if self.tell_edge(at) {
            // Nobody tells us when it goes from there to something that is not the game's.
            self.moved_aside();
        }
    }

    /// The pointer is over a bar that we draw for a box of the game, or beside the picture.
    fn is_on_ours(&self) -> bool {
        !self.is_on_picture() || matches!(self.window_under(), Some((Under::Bar { .. }, _)))
    }

    /// 3D games hide the pointer, hold it, and turn the view by its steps. Those steps only come from the real mouse
    /// over the game's own window. So then our surface lets the mouse through, until the pointer is shown again.
    pub fn let_through(&mut self) {
        if self.hand.leaves.is_some() {
            return;
        }
        self.go_straight();
        self.change_way();
        if self.hand.straight || self.real.given {
            return self.hand_over();
        }
        let hand = &self.hand;
        let wanted = if hand.through {
            let turns = hand.shown.is_none_or(|since| since.elapsed() < SHOWN);
            self.desk.shown.is_some() && turns && self.core.wish.mouse != Mouse::Pointer
        } else {
            // As long as a button is held over our picture, the desktop gives the mouse to nobody else.
            let free = hand.is_free();
            hand.inside && self.active && free && self.turns_view() && self.own_window().is_some()
        };
        // A game that turned its view with a held button is not done yet at this moment.
        let left = hand.let_go.map_or(Duration::ZERO, |time| FREE.saturating_sub(time.elapsed()));
        if wanted && !hand.through && !left.is_zero() {
            return self.wake_in(left);
        }
        if wanted != self.hand.through {
            if wanted {
                self.release_buttons();
                self.give_pointer_back(true);
                self.lift_glass();
            }
            self.hand.back = !wanted;
            self.set_through(wanted);
            if !wanted {
                // The pointer comes to us now, and not only when the player moves it. So it is at once where the game
                // has its own.
                self.want_mouse();
            }
        }
        self.hand_over();
    }

    pub fn set_through(&mut self, through: bool) {
        (self.hand.through, self.hand.shown, self.hand.asked, self.hand.wants) = (through, None, (0, None), None);
        say!("the mouse goes straight into the game: {through}");
        self.set_regions();
        self.desk.commit();
        if through {
            self.remind_of_hold();
        }
    }

    /// A game that turns its view holds the mouse in its window. But the X server forgets that as soon as the mouse is
    /// somewhere else, as it was over our surface. Then it would run out at the edges, and steps would get lost.
    pub fn remind_of_hold(&self) {
        for wait in REMINDED {
            self.after(wait, |above| {
                if above.hand.through || above.desk.shown.is_none() {
                    above.remind_now();
                }
            });
        }
    }
    pub fn remind_now(&mut self) {
        if let Some(window) = self.family.as_ref().filter(|_| self.hand.hidden).map(Family::holder) {
            self.tried("the hold of the mouse", |above| above.x.look_at_hold(window));
        }
    }

    /// Our picture wants to go away. Before that the game's window goes back to its own place, as long as nobody can see
    /// it. A mouse that turns the game's view would stay behind then, and nobody would know, because the game hides it:
    /// steps would get lost, and a click would hit another program. So our surface takes the mouse for a moment and
    /// brings it along. True: not done yet.
    pub fn tidies_up(&mut self) -> bool {
        let Some((since, along)) = self.hand.leaves.or_else(|| self.begin_to_leave()) else { return false };
        if since.elapsed() >= TIDIES {
            return false;
        }
        if !self.click_is_read() {
            return true;
        }
        let waits = along == Along::Soon;
        if !waits {
            self.forget_ways();
        }
        // A click right after this has to find it there.
        waits || self.way_home().is_some() || !self.game_knows_place()
    }
    fn begin_to_leave(&mut self) -> Option<(Instant, Along)> {
        self.desk.shown.as_ref()?;
        // The game took its pointer a moment ago, and the mouse is still over our surface or on its way there.
        let turns_soon = !self.hand.through && self.active && self.turns_view();
        let ours = turns_soon && (self.hand.inside || self.hand.wants.is_some());
        let mouse = ours || (self.hand.through && self.way_home().is_some());
        self.hand.leaves = Some((Instant::now(), if mouse { Along::Soon } else { Along::No }));
        if mouse && self.hand.through {
            self.set_through(false);
            self.want_mouse();
        } else if mouse && self.hand.inside {
            self.tried("the mouse", Self::bring_mouse_home);
        }
        self.after(TIDIES + Duration::from_millis(1), |above| above.core.changed = true);
        self.hand.leaves
    }
    /// Our surface has the mouse now.
    fn bring_mouse_home(&mut self) -> Result<()> {
        let (dot, _) = self.x.pointer()?;
        let (Some(own), Some(layout)) = (self.own_window(), &self.layout) else { return Ok(()) };
        let (dx, dy) = self.way_home().unwrap_or((0, 0));
        let (x, y) = own.nearest(dot);
        let (x, y) = layout.grid.onto_surface(Rect::new(x + dx, y + dy, 1, 1)).middle();
        self.send_real_pointer((f64::from(x) + 0.5, f64::from(y) + 0.5));
        self.hand.leaves = self.hand.leaves.map(|(since, _)| (since, Along::Done));
        self.core.changed = true;
        Ok(())
    }

    /// The mouse was in the game itself until now, and our surface wants it.
    pub fn want_mouse(&mut self) {
        if self.desk.is_window() {
            return self.look_for_player();
        }
        self.hand.wants = Some(0);
        self.desk.ask_when_done();
    }
    /// The desktop has heard of that. But it only counts when our newest picture is finished on the graphics card, and
    /// nobody tells us when. So we ask again and again until the mouse is here. It can also be on another screen.
    pub fn desktop_is_done(&mut self) {
        let gives = self.hand.inside && self.goes_along();
        if self.kwin.is_none() || !(gives || self.hand.wants.is_some()) {
            return;
        }
        self.tried("the mouse", |above| above.real.note.nudge(&above.x));
        let Some(times) = self.hand.wants else { return };
        self.hand.wants = (times < WANTS_AGAIN).then_some(times + 1);
        self.after(WANTS * 2u32.pow(times), move |above| {
            if above.hand.wants == Some(times + 1) {
                above.desk.ask_when_done();
            }
        });
    }

    /// The desktop only looks whose pointer it is when the pointer moves. So we move it, to the place in the game's own
    /// window where the game has it already: the game sees no movement. Until the desktop did that, the game can still
    /// move its pointer by itself, so we do it again and again.
    /// A game whose window goes along with the mouse has it at the right dot already. If we moved the mouse there, we
    /// would take back a step that the player makes at the same moment. With the glass that cannot be helped: the X
    /// server only counts in its small screen when the mouse moves.
    fn hand_over(&mut self) {
        let (times, last) = self.hand.asked;
        let waits = last.is_some_and(|last| last.elapsed() < ASK);
        let aside = self.hand.straight || self.real.given;
        let wanted = self.hand.through || (aside && !self.is_on_ours());
        if !wanted || !self.hand.inside || waits || times >= ASKS {
            return;
        }
        let at = if aside {
            Some(self.hand.at)
        } else {
            let middle = self.own_window().map(|window| window.middle()).filter(|_| self.hand.came_out);
            middle.or_else(|| self.x.pointer().ok().map(|(at, _)| at)).and_then(|at| self.in_own_window(at))
        };
        if self.goes_along() {
            self.desk.ask_when_done();
        } else if let Some(at) = at {
            self.move_pointer(at);
        }
        self.hand.asked = (times + 1, Some(Instant::now()));
        self.wake_in(ASK);
    }

    /// The part of the game's own window that lies below our picture. None: that window is somewhere else.
    fn own_window(&self) -> Option<Rect> {
        self.family.as_ref()?.main.place.common(&self.layout.as_ref()?.grid.part)
    }

    /// The place of this dot of the game in its own window, on our surface.
    fn in_own_window(&self, at: (i32, i32)) -> Option<(f64, f64)> {
        let (grid, (x, y)) = (self.layout.as_ref()?.grid, self.own_window()?.nearest(at));
        let (x, y) = grid.onto_surface(Rect::new(x, y, 1, 1)).middle();
        Some((f64::from(x) + 0.5, f64::from(y) + 0.5))
    }

    // ---- its look ----

    /// Hides the pointer after a while without a move, if the player wants that.
    pub fn pointer_to_sleep(&mut self) -> Option<Duration> {
        self.hand.inside.then(|| self.hand.sprite.time_to_sleep(&self.core.wish.pointer)).flatten()
    }

    /// Gives the player's pointer the look that belongs to the place where it is.
    pub fn dress_pointer(&mut self) {
        self.read_pointer();
        if !self.hand.inside {
            return;
        }
        let Some(layout) = &self.layout else { return };
        let times = f64::from(layout.place.w) / f64::from(layout.area.w.max(1));
        let on_picture = layout.place.contains(self.hand.at.0, self.hand.at.1);
        let over_window = matches!(self.window_under(), Some((Under::Window { .. }, _)));
        let edge = match (&self.hand.drag, self.frame_part()) {
            (Some(Drag::Edge(side, ..)), _) => Some(*side),
            (None, Some(Part::Edge(across, down))) => Some((across, down)),
            _ => None,
        };
        let look = match edge {
            Some(side) => Look::Shape(arrow(side)),
            _ if self.hand.pressed.is_none() && !(on_picture && over_window) => ARROW,
            _ if self.hand.hidden => Look::Nothing,
            _ if self.hand.sprite.has_picture() => Look::Picture,
            _ => ARROW,
        };
        let scale = self.desk.shown.as_ref().map_or(1.0, |shown| shown.scale);
        match &mut self.desk.way {
            Way::Surfaces(surfaces) => {
                self.hand.sprite.wear(look, &mut surfaces.pool, &self.core.wish.pointer, times, scale);
            }
            Way::Windows(_) => self.wear(look, times, scale),
        }
    }

    // ---- coming and going ----

    fn pointer_came(&mut self, time: u32) -> Result<()> {
        self.hand.inside = true;
        if let Some((_, along)) = self.hand.leaves {
            return if along == Along::Soon { self.bring_mouse_home() } else { Ok(()) };
        }
        let turns = self.active && self.hand.hidden && self.core.wish.mouse == Mouse::View;
        if self.hand.through && turns {
            // It has to turn on and on, and the player said that this is one of those games.
            (self.hand.came_out, self.hand.asked) = (true, (0, None));
            return Ok(());
        }
        let (was, _) = self.x.pointer()?;
        self.hold_pointer()?;
        // The game's window may have waited for this.
        self.core.changed |= self.hand.through || self.hand.back || self.real.back.is_some();
        if self.hand.through {
            // It came out of the game's own window. So the game does not hold it, and the mouse is ours again.
            self.set_through(false);
        } else if std::mem::take(&mut self.hand.back) {
            self.go_on_from(was);
        } else if let Some(dot) = self.real.back.take() {
            let at = self.place_of_dot(dot);
            self.move_real_pointer(at);
            self.hand.at = self.on_surface(at).unwrap_or(self.hand.at);
        }
        self.point(time)
    }

    /// The mouse was over the game's own window until now, and the game has its pointer at this place. The player's
    /// pointer goes on from there, with the movement that brought it to us. But a pen jumps, and then its place counts.
    fn go_on_from(&mut self, was: (i32, i32)) {
        let (Some(own), Some(at)) = (self.in_own_window(was), self.on_surface(was)) else { return };
        let step = (self.hand.at.0 - own.0, self.hand.at.1 - own.1);
        if step.0.abs().max(step.1.abs()) < JUMP {
            self.hand.at = (at.0 + step.0, at.1 + step.1);
            self.send_real_pointer(self.hand.at);
        }
    }

    /// It is somewhere else on the desktop now.
    fn pointer_left(&mut self) {
        self.release_buttons();
        (self.hand.inside, self.hand.came_out) = (false, false);
        self.hand.redrawn |= self.real.native;
        self.after(LEAVING, |above| {
            if !above.hand.inside {
                above.pointer_gone();
            }
        });
    }

    /// We do not want it any more.
    pub fn pointer_gone(&mut self) {
        for act in std::mem::take(&mut self.hand.early) {
            self.hear_mouse(&act);
        }
        self.release_buttons();
        (self.hand.inside, self.hand.wants) = (false, None);
        self.give_pointer_back(false);
        self.mouse_went_through(0);
    }
    /// `stays`: the mouse belongs to the game itself now, so its pointer has to stay where it is.
    pub fn give_pointer_back(&mut self, stays: bool) {
        if self.desk.is_window() {
            return self.give_mice_back(stays);
        }
        let fit = self.real.fit.filter(|_| self.real.given);
        self.tried("the pointer", |above| above.x.give_pointer_back(|at| fit.map_or(at, |fit| fit.on_x(at))));
    }

    fn mouse(&mut self, act: &Act) -> Result<()> {
        let scale = self.desk.shown.as_ref().map_or(1.0, |shown| shown.scale);
        let at = (act.at.0 * scale, act.at.1 * scale);
        if self.hand.passes && matches!(act.what, What::Presses { .. } | What::Turns { .. }) {
            self.stops_passing()?;
        }
        match &act.what {
            What::Comes { serial } => {
                self.hand.at = at;
                if let Some(times @ 2..) = self.hand.wants.take() {
                    say!("the desktop had to be asked {times} times for the mouse");
                }
                self.hand.sprite.came(*serial);
                if self.came_into_corner(act.at) {
                    return Ok(());
                }
                self.hand.sprite.moved();
                let time = self.time();
                self.pointer_came(time)
            }
            What::Leaves if std::mem::take(&mut self.hand.passes) => {
                self.mouse_went_through(0);
                Ok(())
            }
            _ if self.hand.passes => {
                self.passes_corner(act.at);
                Ok(())
            }
            What::Leaves => {
                self.pointer_left();
                Ok(())
            }
            // The desktop did not give the mouse to the game yet, so we go on asking.
            What::Moves { .. } if self.hand.through => {
                self.hand.asked.0 = 0;
                Ok(())
            }
            What::Moves { .. } if self.hand.is_home() => {
                self.hand.at = at;
                Ok(())
            }
            What::Moves { time } if self.corner_put_it_back(act.at, *time) => Ok(()),
            What::Moves { time } => {
                let from = std::mem::replace(&mut self.hand.at, at);
                if self.went_into_corner(act.at) {
                    return Ok(());
                }
                // The desktop did not give it to the game yet, or it is on the bar of a box.
                if self.hand.straight || self.real.given {
                    self.hand.asked.0 = 0;
                    return self.point(*time);
                }
                self.hold_pointer()?;
                if self.is_players_move(at) {
                    self.hand.answers.player_moved(Instant::now());
                }
                self.hand.sprite.moved();
                if self.turn(from)? {
                    return Ok(());
                }
                // The game put it somewhere else, so this movement started at the wrong place.
                if self.look_for_pointer()? {
                    return Ok(());
                }
                self.point(*time)
            }
            What::Presses { button, time } => {
                self.look_for_pointer()?;
                self.press(*button, *time)
            }
            What::LetsGo { button, time } => self.release(*button, *time),
            What::Turns { across, down, time } => self.wheel(across, down, *time),
        }
    }
}

/// The desktop's own pictures for pulling at a window.
fn arrow(side: (i32, i32)) -> Shape {
    match side {
        (0, _) => Shape::NsResize,
        (_, 0) => Shape::EwResize,
        (across, down) if across == down => Shape::NwseResize,
        _ => Shape::NeswResize,
    }
}

impl PointerHandler for Above {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        for event in events {
            // It can still be about a surface that is gone already.
            if self.desk.shown.as_ref().is_some_and(|shown| shown.is_surface(&event.surface)) {
                self.player_does(event.into());
            }
        }
        self.player_did();
    }
}

impl SeatHandler for Above {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.surfaces().seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, what: Capability) {
        if what == Capability::Pointer && self.hand.sprite.pointer.is_none() {
            match self.surfaces().seats.get_pointer(qh, &seat) {
                Ok(pointer) => {
                    self.hand.sprite.take(pointer, qh);
                    self.hand.seat = Some(seat);
                }
                Err(e) => say!("the mouse: {e}"),
            }
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat, what: Capability) {
        if what == Capability::Pointer && self.hand.seat.as_ref() == Some(&seat) {
            self.pointer_gone();
            self.hand.sprite.lose();
            self.hand.seat = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_have_the_numbers_of_x() {
        assert_eq!([0x110, 0x111, 0x112, 0x113, 0x114].map(number), [1, 3, 2, 8, 9]);
        assert_eq!(number(7), 0);
    }

    #[test]
    fn small_turns_of_the_wheel_are_added_up() {
        let turn = |value120, absolute| AxisScroll { value120, absolute, ..AxisScroll::default() };
        let mut rest = 0;
        let all: Vec<i32> = [30, 30, 60, 120, -120].map(|parts| steps(&mut rest, &turn(parts, 0.0))).to_vec();
        assert_eq!(all, [0, 0, 1, 1, -1]);
        assert_eq!(steps(&mut rest, &turn(60, 0.0)), 0);
        assert_eq!(steps(&mut rest, &turn(-119, 0.0)), 0, "the other way starts again");
        rest = 0;
        let pad: i32 = (0..10).map(|_| steps(&mut rest, &turn(0, 5.0))).sum();
        assert_eq!(pad, 5, "fifty dots of a touchpad");
        rest = 0;
        assert_eq!(steps(&mut rest, &AxisScroll { discrete: -2, ..AxisScroll::default() }), -2);
    }
}
