//! No click may reach a game of Wine before the game knows where its window stands, see `knows.rs`. And after a click the
//! window may not move until the game has read it. While we pass the mouse on, we wait with that ourselves. While the
//! game's window goes along with the real mouse, the X server holds the buttons for us.
//!
//! A slow game can need longer for that than the whole click. Then the mouse is somewhere else already, and the desktop
//! may have given it to another window. So we pass such a click on ourselves, each part of it at its own place.
use std::time::{Duration, Instant};

use x11rb::protocol::xproto::{ButtonPressEvent, ButtonReleaseEvent};

use super::{Above, family::Family, knows::Means};
use crate::{chatty, host::Host, say};

/// The script in KWin needs about two thousandths of a second to stop the game's window. We never wait longer than this.
const PLACED: Duration = Duration::from_millis(30);
/// A game that has not read a click after so long hangs. Then its window goes on.
const READS: Duration = Duration::from_millis(300);
/// The buttons that are held, in the words of the X server.
const BUTTONS: u16 = 0x1f00;

fn place_of(event: &ButtonPressEvent) -> (i32, i32) {
    (event.root_x.into(), event.root_y.into())
}

#[derive(Default)]
pub struct Clicks {
    /// The X server holds the next press of a button, see `guard_buttons`.
    guards: bool,
    click: Option<Click>,
    /// Where the game's window stood when the game read its messages the last time.
    read_at: Option<(i32, i32)>,
    /// We passed a click on to this window ourselves, and then its program has something to read. True: it was asked
    /// about that.
    passed: Option<(u32, Instant, bool)>,
}

/// A button that was pressed or let go over this window while the game's window goes along with the mouse. Until the
/// game has read that, its window stands still at this place.
struct Click {
    window: u32,
    at: (i32, i32),
    since: Instant,
    stage: Stage,
    /// The game was asked, after its window came to that place.
    asked: bool,
}

#[derive(Clone, Copy)]
enum Stage {
    /// The X server holds this press, and keeps everything back that comes after it. But the mice themselves tell us.
    /// `over`: the button was let go, and the mouse was moved so far after that. `alone`: no other one was pressed.
    Held { press: ButtonPressEvent, over: Option<(f64, f64)>, alone: bool },
    /// The button was let go before the game was ready, so the end of the click comes to us. `after`: as `over`.
    Ours { press: ButtonPressEvent, after: (f64, f64) },
    /// The game has it, and still has to read it.
    Sent,
}

impl Clicks {
    /// The game's window has to stand still now.
    pub fn wait(&self) -> bool {
        self.click.is_some()
    }
    /// A mouse says this while the X server holds a press: this button is up again.
    pub fn let_go(&mut self, button: u32) {
        if let Some(Click { stage: Stage::Held { press, over, .. }, .. }) = &mut self.click
            && u32::from(press.detail) == button
        {
            over.get_or_insert_default();
        }
    }
    /// Another button is down too.
    pub fn pressed_more(&mut self) {
        if let Some(Click { stage: Stage::Held { alone, .. }, .. }) = &mut self.click {
            *alone = false;
        }
    }
    /// It was moved.
    pub fn moved_on(&mut self, step: (f64, f64)) {
        if let Some(Click { stage: Stage::Held { over: Some(after), .. }, .. }) = &mut self.click {
            *after = (after.0 + step.0, after.1 + step.1);
        }
    }
    pub fn passed_on(&mut self, window: u32) {
        self.passed = Some((window, Instant::now(), false));
    }
}

impl Above {
    /// Has this window of the game read that it was moved? If not, it is asked. Its answer brings the next round of the
    /// main loop, and if none comes, a clock does.
    pub fn knows_place(&mut self, id: u32) -> bool {
        // Only Wine counts from there. The programs of Linux count from the window itself.
        if self.real.native {
            return true;
        }
        let means = self.knows.look(id, Instant::now());
        self.is_so(id, means)
    }
    /// Has this window of the game read everything since `Knows::starts_again`?
    fn has_read(&mut self, id: u32) -> bool {
        let means = self.knows.has_read(id, Instant::now());
        self.is_so(id, means)
    }
    fn is_so(&mut self, id: u32, means: Means) -> bool {
        match means {
            Means::Knows => return true,
            Means::Waits(left) => self.wake_in(left),
            Means::Asks(number) => {
                let x = &self.x;
                if !self.knows.may_ask(id, || x.can_be_asked(id).unwrap_or(false)) {
                    return true;
                }
                if chatty() {
                    say!("the window {id:#x} is asked question {number}");
                }
                self.tried("a question to the game", |above| above.x.ask(id, number));
            }
        }
        false
    }
    pub fn game_knows_place(&mut self) -> bool {
        self.family.as_ref().map(|family| family.main.id).is_none_or(|id| self.knows_place(id))
    }
    /// The same, but it is not asked.
    pub fn game_is_sure(&self) -> bool {
        let id = self.family.as_ref().map(|family| family.main.id);
        self.real.native || id.is_none_or(|id| self.knows.is_sure(id, Instant::now()))
    }

    /// The real mouse is in the game, and the game's window goes along with it.
    pub fn goes_along(&self) -> bool {
        self.real.given && self.real.told.is_some()
    }
    /// While the game's window goes along with the mouse, the real mouse is in it, and nobody passes its buttons on. So
    /// the X server holds each press until the window stands still and the game knows where. When the mouse rests, that
    /// is so already.
    pub fn guard_buttons(&mut self) {
        let along = self.goes_along();
        // Asked now, the game has answered long before the next click. While the mouse moves, that would be no use. But
        // while a button is held we want to know when the game reads, see `button_let_go`.
        if self.desk.shown.is_some() && (self.real.held || !(along && self.real.aims)) {
            self.game_knows_place();
        }
        let wanted = along && !self.real.native;
        if std::mem::replace(&mut self.clicks.guards, wanted) != wanted {
            if chatty() {
                say!("the X server holds buttons: {wanted}");
            }
            self.tried("the buttons", |above| above.x.hold_buttons(wanted));
        }
    }

    /// The X server holds a button that was pressed over one of its windows, right now. The game's window can be further
    /// already, or go on with the mouse. But this click belongs to where it stood at the last step before it.
    pub fn button_is_held(&mut self, press: &ButtonPressEvent) {
        if chatty() {
            say!("the X server holds a button over the window {:#x}", press.child);
        }
        self.tried("the mice", |above| above.x.listen_to_mice(true));
        let at = self.stood_at().unwrap_or_default();
        self.stand_still(press.child, at, Stage::Held { press: *press, over: None, alone: true });
    }
    /// The game hears that from the X server at once. It counts it from where its window stood when it read its
    /// messages the last time, if the window stands there again when it reads them the next time.
    pub fn button_let_go(&mut self) {
        if let Some(click @ Click { stage: Stage::Sent, .. }) = &mut self.clicks.click {
            // It stands still already, and has to do that until the game has read this too.
            (click.since, click.asked) = (Instant::now(), false);
            return;
        }
        let Some((id, at)) = self.family.as_ref().map(|family| family.main.id).zip(self.clicks.read_at) else { return };
        let moves = self.goes_along() && !self.real.native && self.real.turns.is_none();
        if moves && self.clicks.click.is_none() && !self.game_is_sure() {
            self.stand_still(id, at, Stage::Sent);
        }
    }
    /// Until the game has read a click over this window.
    fn stand_still(&mut self, window: u32, at: (i32, i32), stage: Stage) {
        self.clicks.click = Some(Click { window, at, since: Instant::now(), stage, asked: false });
        if let Some(path) = self.real.told.as_ref().filter(|_| self.real.given) {
            self.tell_script(Some(path.still_at(at)));
        }
    }

    /// All clicks that waited, if the game knows enough now.
    pub fn clicks_go_on(&mut self) {
        self.early_ones_go_on();
        let Some(&Click { window, at, since, stage, asked }) = self.clicks.click.as_ref() else { return };
        let held = matches!(stage, Stage::Held { .. });
        let left = READS.saturating_sub(since.elapsed());
        if matches!(stage, Stage::Ours { .. }) && !left.is_zero() {
            // Its end comes in a moment.
            return self.wake_in(left);
        }
        let is_there = |family: &Family| family.has(window);
        let stands = |family: &Family| (family.main.place.x, family.main.place.y) == at;
        let games = self.family.as_ref().is_some_and(is_there);
        let left = PLACED.saturating_sub(since.elapsed());
        if games && !left.is_zero() && !self.family.as_ref().is_some_and(stands) {
            return self.wake_in(left);
        }
        if games && !asked && !(held && self.knows.is_sure(window, Instant::now())) {
            self.knows.starts_again(window);
            self.clicks.click = Some(Click { window, at, since, stage, asked: true });
        }
        if games && !(if held { self.knows_place(window) } else { self.has_read(window) }) {
            return;
        }
        if held {
            self.let_button_go();
            return self.clicks_go_on();
        }
        if games && self.waits_for_its_end(at) {
            return;
        }
        self.clicks.click = None;
        if let Some(path) = self.real.told.as_ref().filter(|_| self.real.given && self.real.turns.is_none()) {
            self.tell_script(Some(path.with(false)));
            self.real.late = true;
            self.rest_soon();
        }
        // Somebody else may have wanted to move the window meanwhile, see `click_is_read` and `change_path`.
        self.core.changed = true;
    }
    /// The mouse rests, its button is down, and the window does not stand where it belongs: the click came just after a
    /// quick movement. If the window went there now, the X server would count the end of the click from a wrong place
    /// until everything is put right. But nothing has to move before the mouse does.
    fn waits_for_its_end(&self, at: (i32, i32)) -> bool {
        let Some(path) = self.real.told.as_ref().filter(|_| self.real.turns.is_none()) else { return false };
        let beside = |mouse| path.strays(at, mouse) > path.slack();
        self.real.is_held_still() && self.x.pointer().is_ok_and(|(mouse, _)| beside(mouse))
    }
    /// The game gets the press now. Also when the mouse goes somewhere else, or its way ends: nothing waits for ever.
    pub fn let_button_go(&mut self) {
        let Some(click) = &mut self.clicks.click else { return };
        let Stage::Held { press, over, alone } = click.stage else { return };
        // It is over already? With a second button in it, that is too much for us. The X server knows how to do it. And
        // the windows of other programs are none of our business.
        let games = self.family.as_ref().is_some_and(|family| family.has(click.window));
        let over = over.filter(|_| alone && games);
        if chatty() {
            say!("the button goes on after {:?}, let go already: {}", click.since.elapsed(), over.is_some());
        }
        (click.asked, click.stage) = (false, over.map_or(Stage::Sent, |after| Stage::Ours { press, after }));
        if over.is_some() {
            click.since = Instant::now();
        }
        self.tried("a button", |above| {
            above.x.listen_to_mice(false).and_then(|()| above.x.let_button_go(over.is_some()))
        });
    }
    /// The click was over before the game was ready for it. Here is its end, and we pass all of it on.
    pub fn click_is_ours(&mut self, end: &ButtonReleaseEvent) {
        let Some(click) = &mut self.clicks.click else { return };
        let (window, at, Stage::Ours { press, after }) = (click.window, click.at, click.stage) else { return };
        click.stage = Stage::Sent;
        let (first, now) = (place_of(&press), place_of(end));
        // The window stood still since the press. So if the mouse was moved meanwhile, this is its real place. But it is
        // the newest one, and not the one from when the button was let go.
        let then = (now.0 - after.0.round() as i32, now.1 - after.1.round() as i32);
        let path = self.real.told.as_ref().filter(|_| now != first);
        let last = path.map_or(now, |path| path.nearest(at, then));
        let to = self.x.innermost(window, first).unwrap_or(window);
        if chatty() {
            say!("the click is passed on to {to:#x}, from {first:?} to {last:?}");
        }
        self.tried("a click", |above| {
            above.x.button(to, first, press.detail, true, 0, press.time)?;
            above.x.button(to, last, press.detail, false, u16::from(end.state) & BUTTONS, end.time)
        });
        // The pointer of the X server says nothing about buttons that we hold ourselves.
        self.button_changed(false);
    }
    /// The game answered a question.
    pub fn game_answered(&mut self, window: u32, number: u32) {
        self.knows.answered(window, number, Instant::now());
        if let Some(main) = self.family.as_ref().map(|family| &family.main).filter(|main| main.id == window) {
            self.clicks.read_at = Some((main.place.x, main.place.y));
        }
        // Its window waited for that, see `click_is_read`.
        self.core.changed |= self.clicks.passed.is_some();
    }
    /// The game's window wants to go somewhere else. Has the game read the last click that we passed on? If not, it would
    /// count that from the new place.
    pub fn click_is_read(&mut self) -> bool {
        if self.clicks.wait() {
            return false;
        }
        let Some((window, since, asked)) = self.clicks.passed else { return true };
        let games = !self.real.native && self.family.as_ref().is_some_and(|family| family.has(window));
        if games && since.elapsed() < READS {
            if !asked {
                self.knows.starts_again(window);
                self.clicks.passed = Some((window, since, true));
            }
            if !self.has_read(window) {
                self.wake_in(READS.saturating_sub(since.elapsed()));
                return false;
            }
        }
        self.clicks.passed = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_says_when_a_click_is_over() {
        let press = ButtonPressEvent { detail: 1, ..Default::default() };
        let stage = Stage::Held { press, over: None, alone: true };
        let click = Click { window: 7, at: (0, 0), since: Instant::now(), stage, asked: false };
        let mut clicks = Clicks { click: Some(click), ..Clicks::default() };
        let over = |clicks: &Clicks| match clicks.click.as_ref().map(|click| click.stage) {
            Some(Stage::Held { over, alone, .. }) => over.filter(|_| alone),
            _ => panic!("the X server still holds it"),
        };
        clicks.moved_on((3.0, 1.0));
        clicks.let_go(3);
        assert_eq!(over(&clicks), None, "it was moved while the button is held, and another button was let go");
        clicks.let_go(1);
        assert_eq!(over(&clicks), Some((0.0, 0.0)));
        clicks.moved_on((2.0, -1.5));
        clicks.moved_on((1.0, 0.5));
        clicks.let_go(1);
        assert_eq!(over(&clicks), Some((3.0, -1.0)));
        clicks.pressed_more();
        assert_eq!(over(&clicks), None, "that is no plain click");
    }
}
