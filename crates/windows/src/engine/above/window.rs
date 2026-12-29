//! The window form: our picture has a bar and edges as every window has them, and there the player moves it, pulls at it,
//! puts it away or closes it. The game's own window always stays hidden below it.
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use shiocore::{Event, Order, WindowSize, Wish, sizes};
use shiocore_engine::{
    bars::{Bar, Button},
    chatty,
    frame::{BUTTONS, Frame, Part, window_size},
    say,
};
use shiocore_filters::Tex;
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    Graphics::Gdi::{RDW_ALLCHILDREN, RDW_INVALIDATE, RedrawWindow},
    UI::{
        HiDpi::{GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext},
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetDoubleClickTime, VK_LBUTTON},
        WindowsAndMessaging::*,
    },
};

use super::Above;
use crate::engine::{
    border::{self, Goal},
    family::{self, Family},
    grown,
    layout::{self, Layout, Moved, fills},
    seen::{self, Id, Point, Seen},
    typing,
};

/// Two clicks on the bar are a double click if the second one comes so near.
const NEAR: i32 = 6;
/// The bar of our own window among the pictures of bars.
const OWN_BAR: u32 = 0;
/// A window of the game that needs longer to go to another place does not want to.
const MOVES: Duration = Duration::from_millis(300);
/// So many places are remembered that the game's window was asked to go to. A busy game goes there much later.
const ASKED: usize = 200;
/// As often as this it may be asked for the same place in this time. More often it only goes to and fro, and then it is
/// left alone for a while.
const SWINGS: usize = 4;
const REST: Duration = Duration::from_secs(1);
/// A game that comes back from its own full screen goes to its old place in several steps. So long that is not the player
/// who moves it.
const SETTLES: Duration = Duration::from_secs(1);
/// So long it is certain that the game does not hold the screen.
const FREE: Duration = Duration::from_millis(20);
/// While the player holds a button, nothing may move below it. So often we look whether it was let go.
const HELD: Duration = Duration::from_millis(100);

/// In full screen the game's own window sometimes has to go to another place. Which window, where it stood before, and
/// where we asked it to go. Both as `Seen::corner`.
pub(super) struct Home {
    id: Id,
    was: Point,
    now: Point,
}

/// What the player does with our own window right now.
pub(super) enum Drag {
    Button(Button),
    /// It follows the pointer. See `Moved::hold`.
    Window((f64, f64)),
    /// It is pulled at this side. How it was at the beginning, and where the pointer was.
    Edge((i32, i32), Frame, Point),
}

impl Above {
    // ---- the hand on our bar and edges ----

    pub(super) fn frame_pressed(&mut self, part: Part, at: Point) {
        let Some((frame, scale)) = self.layout.as_ref().and_then(|layout| Some((layout.frame?, layout.screen.scale)))
        else {
            return;
        };
        self.put_down();
        self.close_menus();
        let last = self.clicked.take();
        self.drag = match part {
            Part::Button(button) => Some(Drag::Button(button)),
            Part::Edge(across, down) => Some(Drag::Edge((across, down), frame, at)),
            Part::Title if last.is_some_and(|last| is_double(last, at)) => {
                self.click_bar(Button::Big);
                None
            }
            Part::Title => {
                self.clicked = Some((Instant::now(), at));
                let across = f64::from(at.0 - frame.outer.x) / f64::from(frame.outer.w.max(1));
                Some(Drag::Window((across, f64::from(at.1 - frame.outer.y) / scale)))
            }
        };
    }

    pub(super) fn frame_dragged(&mut self, at: Point) {
        let Some(layout) = self.layout.as_ref().filter(|layout| layout.frame.is_some()) else { return };
        match &self.drag {
            Some(Drag::Window(hold)) => {
                (self.moved.loose, self.moved.at, self.moved.hold) = (Some(self.wish.window), Some(at), Some(*hold));
            }
            Some(Drag::Edge(side, before, from)) => {
                let now = (before.picture.w, before.picture.h);
                let asked = (now.0 + (at.0 - from.0) * side.0, now.1 + (at.1 - from.1) * side.1);
                let size = self.allowed(layout, sizes::pulled((layout.area.w, layout.area.h), now, asked));
                let middle = before.pulled(*side, size);
                (self.moved.middle, self.moved.pulled) = (Some(middle), Some(size.0));
            }
            Some(Drag::Button(_)) | None => return,
        }
        self.changed = true;
    }

    pub(super) fn frame_let_go(&mut self, at: Point) {
        let part = self.layout.as_ref().and_then(|layout| layout.frame).and_then(|frame| frame.part(middle(at)));
        match self.drag.take() {
            Some(Drag::Button(button)) if part == Some(Part::Button(button)) => self.click_bar(button),
            Some(Drag::Edge(..)) => {
                if let Some(wide) = self.moved.pulled.take() {
                    self.player_wishes(|wish| wish.window = WindowSize::Wide(wide.max(1) as u32));
                    self.moved.loose = Some(self.wish.window);
                }
            }
            // The game may just be on its way to the other screen, and then our window gets another size in a moment.
            Some(Drag::Window(_)) if self.is_moving() => self.after(MOVES, |above| {
                if above.drag.is_none() {
                    above.put_down();
                }
            }),
            Some(Drag::Window(_)) => self.put_down(),
            _ => {}
        }
        self.changed = true;
    }

    /// Nobody holds our window any more. From now on its middle stays where it is.
    fn put_down(&mut self) {
        let Some((frame, scale)) = self.layout.as_ref().and_then(|layout| Some((layout.frame?, layout.screen.scale)))
        else {
            return;
        };
        if let Some((at, hold)) = self.moved.at.zip(self.moved.hold.take()) {
            self.moved.middle = Some(layout::in_hand(at, hold, (frame.outer.w, frame.outer.h), scale));
        }
    }

    /// The nearest size to this one that our window can have.
    fn allowed(&self, layout: &Layout, size: (i32, i32)) -> (i32, i32) {
        let Some(family) = &self.family else { return size };
        let wish = Wish { window: WindowSize::Wide(size.0.max(1) as u32), ..self.wish.clone() };
        let (own, screen) = ((layout.area.w, layout.area.h), &layout.screen);
        window_size(own, grown::size_to_hide(&family.main, &self.screens), screen.room, screen.scale, &wish)
    }

    fn click_bar(&mut self, button: Button) {
        match button {
            Button::Small => self.do_order(Order::Minimise),
            Button::Big => self.player_wishes(|wish| wish.full_screen = true),
            Button::Close => self.do_order(Order::Close),
        }
    }

    /// The player changed it here, so the program that uses us must hear about it.
    pub(super) fn player_wishes(&mut self, change: impl FnOnce(&mut Wish)) {
        let mut wish = self.wish.clone();
        change(&mut wish);
        if wish != self.wish {
            self.set_wish(wish.clone());
            self.ear.tell(&Event::Wished(wish));
        }
    }

    /// An open menu closes when the player clicks somewhere else. Of a click on our bar the game hears nothing.
    fn close_menus(&self) {
        if self.family.as_ref().is_some_and(|family| family.pieces.iter().any(family::is_menu)) {
            _ = unsafe { PostMessageW(Some(seen::handle(self.game)), WM_CANCELMODE, WPARAM(0), LPARAM(0)) };
        }
    }

    // ---- the bar ----

    pub(super) fn bar(&mut self, layout: &Layout) -> anyhow::Result<Option<Tex>> {
        let (Some(frame), Some(family)) = (&layout.frame, &self.family) else { return Ok(None) };
        let (title, scale) = (family.main.title.clone(), layout.screen.scale as f32);
        let bar = Bar { title, wide: frame.outer.w, scale, buttons: BUTTONS, dim: !self.active };
        let gpu = &self.work.filters.gpu;
        let picture = self.bars.get(OWN_BAR, bar, |rgba, size| gpu.picture_of(size, rgba).map(Rc::new))?;
        Ok(Some(picture.tex))
    }

    // ---- the game's own window ----

    /// Asks the game's own window to stand where our picture hides it.
    pub(super) fn put_game_under(&mut self, family: &Family, layout: &Layout) {
        let game = &family.main;
        let way = |out: bool| border::way_under((family, layout), &self.screens, &self.wish, &self.moved, out);
        let goal = way(false);
        if goal.is_some() {
            self.good = layout.frame.map(|frame| (frame.outer.middle(), self.moved.at));
        } else if self.drag.is_some() {
            // Between two screens Windows does not let it stand everywhere. It waits until the player has gone on.
            return;
        } else if let Some((middle, at)) = self.good.take() {
            // They have let our window go just there, so that one goes back a bit.
            (self.moved.middle, self.moved.at, self.moved.hold) = (Some(middle), at, None);
            self.changed = true;
            return;
        }
        let Some(goal) = goal.or_else(|| way(true)) else { return };
        let (now, to) = (game.corner(), goal.to.0);
        if layout.frame.is_some() {
            self.home = None;
        }
        if game.stand() == goal.to {
            self.asked.clear();
        } else if self.asked.last() == Some(&to) {
            // It does not want to, or needs its time.
        } else if self.swings_to(to) {
            if !std::mem::replace(&mut self.rests, true) {
                say!("the game's window swings between {now:?} and {to:?}");
                self.after(REST, |above| (above.rests, above.changed) = (false, true));
            }
        } else if self.holds_a_button() {
            self.after(HELD, |above| above.changed = true);
        } else if self.is_free() {
            // Our own window stays where it is, or where the player will expect it after full screen.
            self.moved.middle.get_or_insert(layout.frame.map_or(game.frame, |frame| frame.outer).middle());
            if layout.frame.is_none() {
                let was = self.home.take().filter(|home| home.id == family.main.id).map_or(now, |home| home.was);
                self.home = Some(Home { id: family.main.id, was, now: to });
            }
            self.move_game(family, goal);
            if layout.frame.is_none() {
                // An old game never draws what hangs out of the screen. Now it can.
                let how = RDW_INVALIDATE | RDW_ALLCHILDREN;
                _ = unsafe { RedrawWindow(Some(seen::handle(family.main.id)), None, None, how) };
            }
        }
    }

    /// A game that holds the screen for itself has to stay where it is, and it takes the screen without a sign. So somebody
    /// asks before each move. The answer comes a moment later, and then everything is worked out once more.
    fn is_free(&mut self) -> bool {
        let free = self.holder.free.is_some_and(|since| since.elapsed() < FREE);
        if !free {
            self.holder.waits = true;
            self.ask_who_holds();
        }
        free
    }

    /// It was sent there again and again in a short time.
    fn swings_to(&mut self, to: Point) -> bool {
        self.swings.retain(|(at, _)| at.elapsed() < REST);
        self.swings.iter().filter(|(_, old)| *old == to).count() >= SWINGS
    }

    /// Nobody needs the game's own window at that other place any more. If it is still there, it goes back.
    pub(super) fn send_home(&mut self) {
        if self.holder.held {
            return;
        }
        let (Some(home), Some(family)) = (self.home.take(), self.family.clone()) else { return };
        let game = &family.main;
        if game.id == home.id && game.corner() == home.now {
            self.move_game(&family, border::way(game, &self.screens, game.frame_at(home.was)));
        }
    }

    /// Its boxes go along with it.
    fn move_game(&mut self, family: &Family, goal: Goal) {
        let to = goal.to.0;
        self.asked.truncate(ASKED);
        self.asked.push(to);
        self.swings.push((Instant::now(), to));
        let from = family.main.corner();
        if chatty() {
            say!("asks the game's window to go from {from:?} to {to:?}");
        }
        self.begins_to_move();
        move_window(&family.main, goal);
        for piece in family.pieces.iter().filter(|piece| !family::is_menu(piece)) {
            let goal = border::along(piece, &self.screens, (&family.main, &goal), self.moved.boxes.goes(piece.id));
            move_window(piece, goal);
            self.moved.boxes.went_along(piece.id, goal.to);
        }
    }

    /// In window form a menu or a box can hang out of our window, and then one would see the real one beside the big one.
    /// So it goes below its own big picture. And when the player writes something in it, to the place where the suggestions
    /// belong.
    pub(super) fn hide_boxes(&mut self, family: &Family, layout: &Layout) {
        if family.pieces.is_empty() {
            return;
        }
        // They go along with the game's window. What hangs out one knows only after that.
        if self.is_moving() && self.game_moves(family) {
            self.after(MOVES, |above| above.changed = true);
            return;
        }
        for (piece, (_, big)) in family.pieces.iter().zip(&layout.pieces) {
            // Both go along with the window in which they stand.
            if typing::is_letters(piece) || layout.film.is_some_and(|(film, _)| film == piece.id) {
                continue;
            }
            let frame = piece.frame;
            let line = self.line.as_ref().filter(|line| line.window == piece.id);
            let wished = line.map_or((frame.x, frame.y), |line| line.best(&frame, big, &layout.screen));
            let goal = border::way_into(piece, &self.screens, wished, big);
            let writes = line.is_some();
            let hidden = !writes && layout.hides(&frame, big, &self.screens);
            if hidden || piece.stand() == goal.to || !self.moved.boxes.may_hide(piece.id) {
                continue;
            }
            if self.pulls_at(piece) {
                self.after(HELD, |above| above.changed = true);
                return;
            }
            let same = goal.asks.filter(|_| piece.knows == family.main.knows);
            let goes = family.beside_at(piece, goal.to, same);
            self.moved.boxes.hidden(piece.id, goal.to, goes);
            self.begins_to_move();
            move_window(piece, goal);
            for letters in family.pieces.iter().filter(|other| writes && typing::is_letters(other)) {
                let (from, own) = (family.beside(piece), family.beside(letters));
                let by = (own.0 - from.0, own.1 - from.1);
                let goal = border::along(letters, &self.screens, (piece, &goal), by);
                move_window(letters, goal);
                self.moved.boxes.hidden(letters.id, goal.to, (goes.0 + by.0, goes.1 + by.1));
            }
        }
    }

    /// The mouse has to know that before it happens, because a press in this moment would hit another dot. It waits then.
    fn begins_to_move(&mut self) {
        self.moves = Some(Instant::now());
        self.tell_mouse();
        self.after(MOVES, |_| {});
    }
    /// A window of the game is on its way to another place.
    pub(super) fn is_moving(&self) -> bool {
        let some = !self.asked.is_empty() || self.moved.boxes.are_moving();
        self.moves.is_some_and(|since| since.elapsed() < MOVES) && some
    }

    /// Finds out where the boxes are now. `front`: the window with the keyboard.
    pub(super) fn boxes_were_moved(&mut self, family: &Family, front: Id) {
        let moving = self.game_moves(family);
        let holds = family.pieces.iter().any(|piece| self.pulls_at(piece));
        // They may just have let it go.
        let pulled = std::mem::replace(&mut self.held, holds) || holds;
        self.moved.boxes.look(family, front, moving, pulled);
    }

    /// The game's own window is not yet where we sent it.
    fn game_moves(&self, family: &Family) -> bool {
        self.asked.last().is_some_and(|to| *to != family.main.corner())
    }

    /// The player presses a button over the game, not over our bar.
    fn holds_a_button(&self) -> bool {
        self.drag.is_none() && unsafe { GetAsyncKeyState(VK_LBUTTON.0.into()) } < 0
    }

    /// Perhaps they pull at this box of the game.
    fn pulls_at(&self, piece: &Seen) -> bool {
        self.holds_a_button() || typing::is_pulled(piece.id)
    }

    /// If somebody else moved the game's own window, for example with a key of Windows, our window follows it.
    pub(super) fn game_was_moved(&mut self, new: Option<&Family>) {
        let (Some(old), Some(new)) = (&self.family, new) else { return };
        let (old, new) = (&old.main, &new.main);
        // When a game takes its frame off, only the edge that nobody sees is gone. That is no movement.
        let (from, to) = (old.corner(), new.corner());
        // When Windows draws it for another screen than before, it may also put it to another place than we asked for.
        let ours = self.is_moving() && (old.frame.w, old.frame.h) != (new.frame.w, new.frame.h);
        let known = self.drag.is_some() || self.asked.contains(&to) || ours;
        // A window that was put away stands far outside for Windows. And a game that goes to full screen by itself comes
        // back later. In both cases its place is still the old one.
        let away = |game: &Seen| game.small || fills(game, &self.screens);
        if away(old) && !away(new) {
            self.back = Some(Instant::now());
        }
        let settles = self.back.is_some_and(|back| back.elapsed() < SETTLES);
        if chatty() && from != to {
            say!("the game's window went from {from:?} to {to:?}, asked for: {known}, settles: {settles}");
        }
        if old.id == new.id && from != to && !known && !settles && !away(old) && !away(new) {
            let boxes = std::mem::take(&mut self.moved.boxes);
            (self.moved, self.home, self.good) = (Moved { boxes, ..Moved::default() }, None, None);
        }
    }
}

fn is_double((time, place): (Instant, Point), at: Point) -> bool {
    let near = (place.0 - at.0).abs() <= NEAR && (place.1 - at.1).abs() <= NEAR;
    near && time.elapsed() < Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
}

fn middle(at: Point) -> (f64, f64) {
    (f64::from(at.0) + 0.5, f64::from(at.1) + 0.5)
}

/// We do not wait for it, because a busy game needs its time.
fn move_window(window: &Seen, Goal { to: (to, _), asks }: Goal) {
    let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let (window, (x, y)) = (seen::handle(window.id), asks.unwrap_or(to));
    unsafe {
        // Windows takes the numbers for dots of the program as long as this thread says that it knows as little.
        let before = asks.map(|_| SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window)));
        _ = SetWindowPos(window, None, x, y, 0, 0, how);
        before.map(|before| SetThreadDpiAwarenessContext(before));
    }
}
