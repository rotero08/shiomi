//! Where the game's windows are, and where our picture stands over them.
use std::time::{Duration, Instant};

use anyhow::Result;
use shiocore::{Event, Rect};
use shiocore_engine::{chatty, say};
use windows::Win32::{
    Foundation::HWND,
    System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState},
    UI::WindowsAndMessaging::{GetLastActivePopup, IsIconic, SW_RESTORE, ShowWindowAsync},
};

use super::Above;
use crate::engine::{
    door::Door,
    family::{self, Family},
    grown::grown,
    layout::{self, Cover, Layout},
    mouse::{self, Did, Map, Part},
    seen::{self, Id, Process, Seen},
    surface::Above as Over,
    taskbar::BARS,
    typing::{self, Line},
};

/// When a game changes its size, it often closes its window and opens a new one. So long our picture stays meanwhile.
const CHANGE: Duration = Duration::from_millis(300);
/// And so long after its last window a game may still come back, if its program runs on. So often we look for that.
const PATIENCE: Duration = Duration::from_secs(5);
const LOOKS: Duration = Duration::from_millis(100);
/// So long it is normal that no window at all is in front.
const NOBODY: Duration = Duration::from_millis(150);
/// So long the taskbar has time to go behind the game.
const STUBBORN: Duration = Duration::from_millis(400);
/// Between two tries to lie above another window.
const BREAK: Duration = Duration::from_millis(50);
/// So long our small window waits for its click.
const KNOCKS: Duration = Duration::from_millis(300);
/// So often a game that is as big as the screen is asked whether it holds the screen for itself.
const HOLDS: Duration = Duration::from_millis(500);
/// When the program that started us is gone, nobody can switch the picture off any more. It gets so long to come back.
const DESERTED: Duration = Duration::from_secs(10);

fn tell_covers(all: &[Seen], covers: &[Cover]) {
    if chatty() {
        let class = |id| all.iter().find(|window| window.id == id).map(|window| &window.class);
        let covers: Vec<_> = covers.iter().map(|cover| (class(cover.id), cover.place, cover.stays)).collect();
        say!("over our picture: {covers:?}");
    }
}

impl Above {
    /// Finds the game's windows again, and who has the keyboard.
    pub(super) fn look_around(&mut self) {
        let (all, front) = (seen::as_they_lie(&self.screens), self.find_front());
        let main = family::main(&all, self.game, self.process);
        if let Some(main) = main.filter(|main| main.id != self.game) {
            say!("another window has the game's picture now: {:#x}", main.id);
            if self.class != main.class {
                self.moved = Default::default();
            }
            (self.game, self.class, self.back) = (main.id, main.class.clone(), Some(Instant::now()));
            self.asked.clear();
        }
        let active = main.is_some_and(|main| self.has_keyboard(&all, main, front));
        let family = main.map(|main| Family::find(&all, main));
        self.changed |= self.active != active || self.family != family || self.front != front;
        // Our bar is darker while another program is in front.
        self.work.again |= self.active != active && self.layout.as_ref().is_some_and(|layout| layout.frame.is_some());
        self.game_was_moved(family.as_ref());
        if let Some(family) = &family {
            self.boxes_were_moved(family, front);
            self.tell_boxes(family);
        }
        (self.front, self.active, self.family) = (front, active, family);
        self.keys.hear(active);
        self.look_at_order(&all);
        self.look_for_line();
        self.look_for_holder();
    }

    /// Old games often take the whole screen for themselves. Then Windows shows them alone, also without our pointer. There
    /// is no sign for that, so as long as a game is as big as the screen we ask again and again.
    fn look_for_holder(&mut self) {
        let full = self.family.as_ref().is_some_and(|family| layout::covers(&family.main.frame, &self.screens));
        if !(self.holder.held || (full && self.active)) {
            return;
        }
        self.ask_who_holds();
        if !std::mem::replace(&mut self.holder.again, true) {
            self.after(HOLDS, |above| {
                above.holder.again = false;
                above.look_for_holder();
            });
        }
    }

    pub(super) fn ask_who_holds(&mut self) {
        if !std::mem::replace(&mut self.holder.asked, true) {
            self.taskbar.ask_who_holds();
        }
    }

    /// The answer. It counts for the program in front, and that may be another one.
    pub(super) fn who_holds(&mut self, held: bool) {
        let held = held && (self.active || self.holder.held);
        let waited = std::mem::take(&mut self.holder.waits);
        if self.holder.held != held {
            say!("the game {} the whole screen for itself", if held { "has" } else { "no longer has" });
        }
        self.changed |= waited || self.holder.held != held;
        (self.holder.held, self.holder.asked, self.holder.free) = (held, false, (!held).then(Instant::now));
    }

    /// Where the player writes something.
    fn look_for_line(&mut self) {
        let family = self.family.as_ref().filter(|_| self.active);
        let find = |family| Line::find(self.front, family, &self.covers, &self.screens, self.wrote.as_ref());
        let line = family.and_then(find);
        self.changed |= self.line != line;
        if line.is_some() {
            self.wrote.clone_from(&line);
        }
        self.line = line;
    }

    fn tell_boxes(&self, family: &Family) {
        let ids = |family: &Family| family.pieces.iter().map(|piece| piece.id).collect::<Vec<_>>();
        if chatty() && self.family.as_ref().map(ids) != Some(ids(family)) {
            let boxes: Vec<_> = family.pieces.iter().map(|piece| (&piece.class, piece.frame)).collect();
            say!("the game's boxes: {boxes:?}");
        }
    }

    fn find_front(&mut self) -> Id {
        let (front, again) = self.fronts.look();
        if let Some(again) = again
            && !std::mem::replace(&mut self.asks, true)
        {
            self.after(again, |above| {
                above.asks = false;
                above.look |= above.find_front() != above.front;
            });
        }
        front
    }

    /// `front`: the window in front, or 0.
    fn has_keyboard(&mut self, all: &[Seen], main: &Seen, front: Id) -> bool {
        if front == 0 {
            // From one window to the next nobody has the keyboard for a moment. That is no reason to change anything.
            let since = *self.nobody.get_or_insert_with(Instant::now);
            self.after(NOBODY, |above| above.look |= above.nobody.is_some());
            return self.active && since.elapsed() < NOBODY;
        }
        self.nobody = None;
        match all.iter().find(|window| window.id == front) {
            Some(front) => family::belongs(all, front, main),
            // A new box has the keyboard before anybody can see it.
            None => seen::process_of(front) == main.process,
        }
    }

    /// Which windows lie above our picture? The game's own ones may not, and those of others may only not lie between it
    /// and the game.
    fn look_at_order(&mut self, all: &[Seen]) {
        let Some(family) = self.family.as_ref().filter(|_| self.surface.shown) else { return };
        let ours = self.surface.id();
        let place = |id| all.iter().position(|window| window.id == id);
        let Some(at) = place(ours) else { return };
        let top = all.iter().position(|window| family.has(window.id)).unwrap_or(at);
        let solid = |window: &&Seen| !window.glass && !window.small && window.frame.dots() > 0;
        let between = || all.get(at + 1..top).is_some_and(|some| some.iter().any(|window| solid(&window)));
        let wrong = top < at || (!self.on_top && between());
        // One that lets the mouse through can stop doing so at any time, as the bar of an app does when it appears.
        let others = all[..at].iter().filter(|window| !window.small && window.frame.dots() > 0);
        let others = others.filter(|window| !family.has(window.id) && window.process != std::process::id());
        let pieces = |window: &Seen| match grown(window, &self.screens) {
            _ if window.glass => Vec::new(),
            // When Windows makes a window bigger, it still counts the pieces of it in the old dots.
            Some(_) => vec![window.frame],
            None => seen::pieces(window),
        };
        let cover = |window: &Seen| Cover {
            id: window.id,
            place: window.frame,
            pieces: pieces(window),
            whole: window.deaf && !window.glass,
            stays: window.top,
            list: typing::is_list(window, &self.screens),
        };
        let covers: Vec<_> = others.map(cover).collect();
        if covers != self.covers {
            tell_covers(all, &covers);
            // The game's own window may have to go to another place.
            (self.covers, self.changed) = (covers, true);
        }
        // Each screen has a taskbar of its own, and those of the other screens may stay where they are.
        let covers_us = |window: &Seen| window.frame.common(&all[at].frame).is_some();
        let bar_above = all[..at].iter().any(|window| BARS.contains(&window.class.as_str()) && covers_us(window));
        self.look_at_taskbar(bar_above);
        if wrong && self.may_fight() {
            self.surface.order_changed();
        }
        self.show_surface();
    }

    /// In full screen the taskbar goes behind the game by itself. When it does not, our picture has to lie above everything.
    /// `above`: it lies above our picture now.
    fn look_at_taskbar(&mut self, above: bool) {
        let full = self.layout.as_ref().is_some_and(|layout| layout.frame.is_none());
        self.on_top &= self.active && full;
        if !(above && self.active && full) {
            self.stubborn = None;
        } else if let Some(since) = self.stubborn {
            self.on_top |= since.elapsed() >= STUBBORN;
        } else {
            self.stubborn = Some(Instant::now());
            self.taskbar.say_again();
            self.after(STUBBORN, |above| above.look |= above.stubborn.is_some());
        }
    }

    /// Another program may want to lie on top as much as we do. That must not go on without a break.
    fn may_fight(&mut self) -> bool {
        let early = self.raised.is_some_and(|at| at.elapsed() < BREAK);
        if early {
            self.after(BREAK, |above| above.look = true);
        } else {
            self.raised = Some(Instant::now());
        }
        !early
    }

    /// The mouse has to know where everything is.
    pub(super) fn tell_mouse(&mut self) {
        self.mouse.set(self.map());
    }
    fn map(&self) -> Map {
        let (Some(layout), Some(family)) = (self.layout.as_ref().filter(|_| self.surface.shown), &self.family) else {
            return Map::default();
        };
        let part = |window: &Seen, big, real| Part { id: window.id, big, real, grown: grown(window, &self.screens) };
        let real = |id| family.pieces.iter().find(|piece| piece.id == id);
        let piece = |(id, big): &(Id, Rect)| real(*id).map(|real| part(real, *big, real.frame));
        let game = part(&family.main, layout.place, layout.area);
        Map {
            ours: Some(layout.window),
            frame: layout.frame,
            active: self.active,
            moving: self.is_moving(),
            parts: layout.pieces.iter().filter_map(piece).chain([game]).collect(),
            covers: self.covers.clone(),
            screens: self.screens.iter().map(|screen| (screen.place, screen.scale)).collect(),
            edge: layout.upper_edge(),
            times: layout.times(),
            pointer: self.wish.pointer,
            mouse: self.wish.mouse,
        }
    }

    pub(super) fn mouse_did(&mut self, did: Did) {
        match did {
            Did::Edge(at) => self.ear.tell(&Event::Edge(at)),
            Did::WantsFront => self.wants_front(),
            Did::Blocked((x, y)) => {
                let corner = self.layout.as_ref().map(|layout| (layout.area.x, layout.area.y));
                self.moved.needed = corner.map(|corner| (x - corner.0, y - corner.1));
                // What covers it may have another shape by now.
                (self.look, self.changed) = (true, true);
            }
            Did::Again(button, down) => mouse::send(button, down),
            Did::Pressed(part, at) => self.frame_pressed(part, at),
            Did::Dragged(at) => self.frame_dragged(at),
            Did::LetGo(at) => self.frame_let_go(at),
        }
    }

    /// The player has pressed a button on our picture while something else is in front.
    fn wants_front(&mut self) {
        if self.bring_to_front() {
            return;
        }
        if self.door.is_none() {
            self.door = Door::new().inspect_err(|e| say!("no way to the front: {e:#}")).ok();
        }
        let next = self.top_window();
        let knocked = self.door.as_ref().is_some_and(|door| door.knock(next));
        say!("Windows did not want the game in front, so we knock: {knocked}");
        self.after(KNOCKS, |above| above.door.iter().for_each(Door::close));
    }

    /// A question of the game goes first, because the game itself hears nothing as long as that is open.
    fn top_window(&self) -> HWND {
        unsafe { GetLastActivePopup(seen::handle(self.game)) }
    }

    /// The answer: Windows did it.
    pub(super) fn bring_to_front(&mut self) -> bool {
        let game = seen::handle(self.game);
        if unsafe { IsIconic(game) }.as_bool() {
            _ = unsafe { ShowWindowAsync(game, SW_RESTORE) };
        }
        self.look = true;
        mouse::bring_to_front(self.top_window())
    }

    /// Works out how everything stands, and puts our picture there.
    pub(super) fn refit(&mut self) -> Result<()> {
        let Some(family) = self.family.clone() else {
            self.nothing_to_see();
            return Ok(());
        };
        self.alone = None;
        if self.holder.held {
            // The game fills the screen itself, and the taskbar knows that.
            self.taskbar.forget();
        }
        if !self.wish.on || family.main.small || self.holder.held {
            self.hide();
            if !self.wish.on {
                self.send_home();
            }
            return Ok(());
        }
        let Some(mut layout) = Layout::new(&family, &self.screens, &self.wish, &self.moved) else { return Ok(()) };
        match self.line.clone() {
            Some(line) => {
                let help = |cover: &Cover| line.is_help(cover, layout.screen.scale);
                let covers: Vec<_> = self.covers.iter().filter(|cover| !help(cover)).cloned().collect();
                if line.window == family.main.id {
                    layout.line_up(&line, &family);
                }
                layout.go_beside(&covers, &family, self.moved.needed);
            }
            None if self.active => layout.go_beside(&self.covers, &family, self.moved.needed),
            None => {}
        }
        self.take_pictures_of(&family);
        let (all, parts) = layout.all();
        self.surface.stand(all, parts);
        self.put_game_under(&family, &layout);
        self.hide_boxes(&family, &layout);
        if self.odd.is_some()
            || self.layout.as_ref().is_none_or(|old| (old.area, old.film) != (layout.area, layout.film))
        {
            self.look_again();
        }
        if self.layout.as_ref() != Some(&layout) {
            self.work.again = true;
            self.layout = Some(layout);
        }
        self.show_surface();
        Ok(())
    }

    /// It lies right above the game, as every window lies among the others. So everything that the player always wants to
    /// have on top stays there. Only when the taskbar does not go away in full screen, it lies above everything.
    pub(super) fn show_surface(&mut self) {
        let (Some(family), Some(layout)) = (&self.family, &self.layout) else { return };
        let top = family.pieces.first().map_or(self.game, |piece| piece.id);
        let full = layout.frame.is_none();
        if layout::covers(&family.main.frame, &self.screens) {
            self.taskbar.forget();
        } else {
            self.taskbar.make_room(if full { self.game } else { 0 });
        }
        if self.surface.show(if self.on_top && full { Over::All } else { Over::Window(top) }) {
            self.mouse.rise();
            // Which windows of others lie over it now?
            self.look = true;
        }
    }

    pub(super) fn hide(&mut self) {
        self.surface.hide();
        self.taskbar.make_room(0);
        self.shown.clear();
        self.corners.square(Vec::new());
        self.work.forget_scenes();
        self.layout = None;
    }

    fn nothing_to_see(&mut self) {
        let since = *self.alone.get_or_insert_with(|| {
            say!("no window of the game is left");
            Instant::now()
        });
        if since.elapsed() >= PATIENCE || self.runs.as_ref().is_some_and(Process::is_over) {
            return self.finish(None);
        }
        if since.elapsed() >= CHANGE {
            self.hide();
        }
        self.after(LOOKS, |above| above.changed |= above.alone.is_some());
    }

    /// Nobody touches the mouse while a visual novel runs by itself. The screen stays on all the same.
    pub(super) fn stay_awake(&mut self) {
        let awake = self.wish.awake && self.active && (self.surface.shown || self.holder.held);
        if std::mem::replace(&mut self.awake, awake) != awake {
            let what = if awake { ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { Default::default() };
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | what) };
        }
    }

    pub(super) fn look_for_listeners(&mut self) {
        if !self.ear.is_alone() {
            self.deserted = None;
        } else if let Some(since) = self.deserted {
            if since.elapsed() >= DESERTED {
                say!("nobody listens any more");
                self.finish(None);
            }
        } else {
            self.deserted = Some(Instant::now());
            self.after(DESERTED + Duration::from_millis(1), |_| {});
        }
    }
}
