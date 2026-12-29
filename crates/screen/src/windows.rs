//! The tiny window manager of the game's screen: which windows there are, their order and their places. The biggest
//! ordinary window is the game's picture. Everything else (questions, menus, settings) stands on top of it.
use std::{collections::BTreeMap, os::fd::OwnedFd, sync::mpsc, time::Duration};

use shiocore::Rect;
use shiocore_engine::bars::{BAR, CLOSE, with_bar};
use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    reexports::{calloop::channel, wayland_server::protocol::wl_surface::WlSurface},
    utils::{Logical, Rectangle},
    wayland::selection::SelectionTarget,
    xwayland::{
        X11Surface, X11Wm, XwmHandler,
        xwm::{Reorder, ResizeEdge, WmWindowProperty, WmWindowType, XwmId},
    },
};

use crate::{
    focus::{self, Answer, Ask, Line},
    host::Host,
    say,
    state::State,
};

/// Smaller windows are helpers of the game that nobody should see as its picture.
pub const SMALLEST: i32 = 64;
/// No honest window is bigger. The card could not show it either.
const BIGGEST: i32 = 8192;

#[derive(Default)]
pub struct Windows {
    pub manager: Option<X11Wm>,
    pub line: Option<Line>,
    ask: Option<mpsc::Sender<Ask>>,
    /// From the bottom to the top.
    pub all: Vec<X11Surface>,
    /// The game made its own window small. It wants to be asked back.
    pub small: Option<X11Surface>,
    /// For which window we know the icon.
    icon_of: Option<u32>,
}

/// One window as it is drawn.
pub struct Piece {
    pub window: X11Surface,
    pub surface: WlSurface,
    /// Without the title bar. Menus that hang out of the picture are moved into it, so this can differ from the
    /// window's own place.
    pub place: Rect,
    pub bar: bool,
}

pub enum Under {
    Window(Piece),
    /// The title bar of a small box. `close`: on its X.
    Bar {
        window: X11Surface,
        close: bool,
    },
}

pub fn rect(from: Rectangle<i32, Logical>) -> Rect {
    Rect::new(from.loc.x, from.loc.y, from.size.w, from.size.h)
}
fn place(from: Rect) -> Rectangle<i32, Logical> {
    Rectangle::new((from.x, from.y).into(), (from.w, from.h).into())
}

/// The game has drawn something into it.
pub fn has_picture(window: &X11Surface) -> bool {
    let drawn = |surface: WlSurface| with_renderer_surface_state(&surface, |state| state.buffer().is_some());
    window.wl_surface().and_then(drawn).unwrap_or(false)
}

impl Windows {
    /// The game's picture.
    pub fn main(&self) -> Option<&X11Surface> {
        let big = |window: &&X11Surface| {
            let size = window.geometry().size;
            window.is_mapped() && size.w > SMALLEST && size.h > SMALLEST
        };
        let dots = |window: &&X11Surface| (window.is_transient_for().is_none(), rect(window.geometry()).dots());
        let ordinary = self.all.iter().filter(|window| !window.is_override_redirect()).filter(big).max_by_key(dots);
        // Some games first show a picture without any window around it.
        ordinary.or_else(|| self.all.iter().filter(|window| !is_menu(window)).filter(big).max_by_key(dots))
    }

    /// The part of the game's screen that has to be seen: its picture, and boxes that are bigger than it.
    pub fn area(&self, main: &X11Surface) -> Rect {
        let area = rect(main.geometry());
        self.pieces(main).iter().filter(|piece| !piece.window.is_override_redirect()).fold(area, |area, piece| {
            let box_ = with_bar(piece.place, piece.bar);
            if box_.w > area.w || box_.h > area.h { area.around(&box_) } else { area }
        })
    }

    /// A small box gets a title bar from us, if the game wants one.
    fn wants_bar(&self, window: &X11Surface, main: &X11Surface) -> bool {
        window != main && !window.is_override_redirect() && !window.is_decorated() && !window.is_fullscreen()
    }

    /// Everything that is drawn, from the top to the bottom.
    pub fn pieces(&self, main: &X11Surface) -> Vec<Piece> {
        let picture = rect(main.geometry());
        let piece = |window: &X11Surface| {
            let surface = window.wl_surface()?;
            let (own, bar) = (rect(window.geometry()), self.wants_bar(window, main));
            // Windows that the game keeps out of sight, like its helpers of one dot.
            if own.w < 2 || own.h < 2 || (window != main && !has_picture(window)) {
                return None;
            }
            let place = if window == main {
                own
            } else {
                let whole = with_bar(own, bar).moved_into(&picture);
                Rect { y: whole.y + own.h.abs_diff(whole.h) as i32, h: own.h, ..whole }
            };
            Some(Piece { window: window.clone(), surface, place, bar })
        };
        self.all.iter().rev().filter_map(piece).collect()
    }

    /// What is at this point of the game's screen.
    pub fn under(&self, (x, y): (f64, f64)) -> Option<Under> {
        self.pieces(self.main()?).into_iter().find_map(|piece| {
            if piece.place.contains(x, y) {
                return Some(Under::Window(piece));
            }
            let whole = with_bar(piece.place, piece.bar);
            whole
                .contains(x, y)
                .then(|| Under::Bar { close: x >= f64::from(whole.right() - CLOSE), window: piece.window })
        })
    }

    /// Brings a window to the front. Its boxes stay above it, and menus stay above everything.
    fn raise(&mut self, window: &X11Surface) {
        let Some(n) = self.all.iter().position(|other| other == window) else { return };
        let mut front = vec![self.all.remove(n)];
        let mut n = 0;
        while n < front.len() {
            let id = front[n].window_id();
            front.extend(self.all.extract_if(.., |other| other.is_transient_for() == Some(id)));
            n += 1;
        }
        self.all.extend(front);
        self.all.sort_by_key(|window| window.is_override_redirect());
        if let Some(manager) = &mut self.manager
            && let Err(e) = manager.update_stacking_order_upwards(self.all.iter())
        {
            say!("the order of the windows: {e}");
        }
    }

    /// The box that stands in front of this window, or the window itself.
    fn front_of(&self, window: &X11Surface) -> X11Surface {
        let id = window.window_id();
        let above = |other: &&X11Surface| {
            !other.is_override_redirect() && other.is_mapped() && other.is_transient_for() == Some(id)
        };
        match self.all.iter().rev().find(above) {
            Some(next) if next != window => next.clone(),
            _ => window.clone(),
        }
    }

    fn top(&self) -> Option<X11Surface> {
        let ordinary =
            |window: &&X11Surface| !window.is_override_redirect() && window.is_mapped() && window.geometry().size.w > 1;
        self.all.iter().rev().find(ordinary).cloned()
    }

    pub fn ask(&self, question: Ask) {
        if let Some(ask) = &self.ask {
            let _ = ask.send(question);
        }
    }

    fn forget(&mut self, window: &X11Surface) {
        self.all.retain(|other| other != window);
        if self.small.as_ref() == Some(window) {
            self.small = None;
        }
    }
}

/// Menus, hints and lists of suggestions never are the game's picture.
fn is_menu(window: &X11Surface) -> bool {
    use WmWindowType as Kind;
    let kinds = [Kind::Menu, Kind::DropdownMenu, Kind::PopupMenu, Kind::Tooltip, Kind::Notification];
    window.window_type().is_some_and(|kind| kinds.contains(&kind))
}

/// What a program needs to come to our screen. The game's screen is an X server, but many programs would look for the
/// desktop's own Wayland server first, even without its name. `is_set`: does the desktop have a setting of this name?
fn environment(display: &str, is_set: impl Fn(&str) -> bool) -> BTreeMap<String, String> {
    let always = [("DISPLAY", display), ("WAYLAND_DISPLAY", ""), ("XDG_SESSION_TYPE", "x11")];
    let always = always.into_iter().map(|(name, value)| (name.into(), value.into()));
    always.chain(shiocore::led_back(is_set)).collect()
}

impl State {
    /// The window manager stands. Now our own lines to the X server.
    pub fn x_ready(&mut self, manager: X11Wm, display: String) {
        self.windows.manager = Some(manager);
        self.core.environment = environment(&display, |name| std::env::var_os(name).is_some());
        let (answers, all) = channel::channel();
        let listening = self.core.handle.insert_source(all, |event, _, state| {
            if let channel::Event::Msg(answer) = event {
                state.answered(answer);
            }
        });
        match focus::ask_thread(display, answers) {
            Ok(ask) if listening.is_ok() => self.windows.ask = Some(ask),
            _ => self.finish(Some("The game's screen could not be started.".into())),
        }
    }

    fn answered(&mut self, answer: Answer) {
        match answer {
            Answer::Line(line, typing) => {
                self.windows.line = Some(*line);
                self.core.environment.extend(typing);
                self.game_can_start();
            }
            Answer::Icon(window, pictures) => {
                if self.windows.icon_of == Some(window) && !pictures.is_empty() {
                    self.own.set_icon(&pictures);
                }
            }
            Answer::Programs(all) => self.programs_counted(&all),
        }
    }

    /// The icon of the game's window for ours. It is only asked for once.
    pub fn take_icon(&mut self, main: &X11Surface) {
        let id = main.window_id();
        if self.windows.icon_of != Some(id) {
            self.windows.icon_of = Some(id);
            self.windows.ask(Ask::Icon(id));
        }
    }

    /// Gives the keyboard to a window of the game.
    pub fn focus(&mut self, window: Option<X11Surface>) {
        let keyboard = self.game.keyboard.clone();
        if keyboard.current_focus().map(|focus| focus.0) == window {
            return;
        }
        for other in self.windows.all.iter().filter(|other| !other.is_override_redirect()) {
            let _ = other.set_activated(Some(other) == window.as_ref());
        }
        let nobody = window.is_none();
        keyboard.set_focus(self, window.map(focus::Focus), smithay::utils::SERIAL_COUNTER.next_serial());
        if nobody && let Some(line) = &self.windows.line {
            line.focus(0, false);
        }
    }

    pub fn focus_top(&mut self) {
        let top = self.windows.top();
        self.focus(top);
    }

    /// The player clicked on it.
    pub fn bring_to_front(&mut self, window: &X11Surface) {
        self.windows.raise(window);
        let front = self.windows.front_of(window);
        self.focus(Some(front));
        self.core.changed = true;
        self.core.draw.fresh = true;
    }

    /// Asks the game to close, as the X of its own window does. Wine shows the game's own question then.
    pub fn close_game(&mut self) {
        say!("the game is asked to close");
        self.wake_game();
        let asked = self.windows.main().cloned().or_else(|| self.windows.top());
        match asked {
            Some(window) => drop(window.close()),
            None => self.finish(None),
        }
    }

    /// The game made itself small. When the player comes back to our window, the game has to come back too.
    pub fn wake_game(&mut self) {
        if let Some(window) = self.windows.small.take() {
            let _ = window.set_mapped(true);
            self.core.changed = true;
        }
    }

    /// The game's screen must have room for its window, otherwise Wine makes the window smaller.
    fn make_room(&mut self, w: i32, h: i32) {
        let (old_w, old_h) = self.game.screen();
        if (w > old_w || h > old_h) && w <= BIGGEST && h <= BIGGEST {
            self.game.set_screen((w.max(old_w), h.max(old_h)), self.game.rate());
        }
    }

    fn is_main(&self, window: &X11Surface) -> bool {
        self.windows.main() == Some(window)
    }

    fn gone(&mut self, window: &X11Surface) {
        self.windows.forget(window);
        if self.active {
            self.focus_top();
        }
        self.core.changed = true;
        self.core.draw.fresh = true;
    }
}

impl XwmHandler for State {
    fn xwm_state(&mut self, _: XwmId) -> &mut X11Wm {
        self.windows.manager.as_mut().expect("it calls us itself")
    }
    fn new_window(&mut self, _: XwmId, _: X11Surface) {}
    fn new_override_redirect_window(&mut self, _: XwmId, _: X11Surface) {}

    fn map_window_request(&mut self, _: XwmId, window: X11Surface) {
        let mut own = rect(window.geometry());
        (own.w, own.h) = (own.w.clamp(1, BIGGEST), own.h.clamp(1, BIGGEST));
        let main = self.windows.main().map(|main| rect(main.geometry()));
        let biggest = window.is_transient_for().is_none() && main.is_none_or(|main| own.dots() > main.dots());
        match main {
            // The game's picture stands in the corner, so that menus have room at the right and at the bottom.
            _ if biggest => {
                (own.x, own.y) = (0, 0);
                self.make_room(own.w, own.h);
            }
            Some(main) => {
                let bar = !window.is_decorated();
                let whole = with_bar(own, bar).middle_of(&main);
                own = Rect { y: whole.y + if bar { BAR } else { 0 }, h: own.h, ..whole };
            }
            None => {}
        }
        if let Err(e) = window.configure(place(own)).and_then(|()| window.set_mapped(true)) {
            say!("a window could not be shown: {e}");
        }
        self.windows.forget(&window);
        self.windows.all.push(window.clone());
        self.windows.raise(&window);
        self.core.changed = true;
    }
    fn map_window_notify(&mut self, _: XwmId, window: X11Surface) {
        // Only now: the X server gives the keyboard to nobody who is not on the screen.
        if self.active && window.geometry().size.w > 1 {
            let front = self.windows.front_of(&window);
            self.focus(Some(front));
        }
        self.core.changed = true;
    }
    fn mapped_override_redirect_window(&mut self, _: XwmId, window: X11Surface) {
        self.windows.forget(&window);
        self.windows.all.push(window);
        self.core.changed = true;
        self.core.draw.fresh = true;
    }
    fn unmapped_window(&mut self, _: XwmId, window: X11Surface) {
        if self.windows.small.as_ref() == Some(&window) {
            return;
        }
        if !window.is_override_redirect() {
            let _ = window.set_mapped(false);
        }
        self.gone(&window);
    }
    fn destroyed_window(&mut self, _: XwmId, window: X11Surface) {
        self.gone(&window);
    }

    fn configure_request(
        &mut self,
        _: XwmId,
        window: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _: Option<Reorder>,
    ) {
        let mut own = rect(window.geometry());
        let size = |new: Option<u32>, old: i32| new.map_or(old, |new| new.clamp(1, BIGGEST as u32) as i32);
        (own.w, own.h) = (size(w, own.w), size(h, own.h));
        if self.is_main(&window) {
            (own.x, own.y) = (0, 0);
            self.make_room(own.w, own.h);
        } else {
            let far = 4 * BIGGEST;
            (own.x, own.y) = (x.unwrap_or(own.x).clamp(-far, far), y.unwrap_or(own.y).clamp(-far, far));
            if let Some(main) = self.windows.main().filter(|_| window.is_mapped()) {
                let bar = self.windows.wants_bar(&window, main);
                let whole = with_bar(own, bar).moved_into(&rect(main.geometry()));
                own = Rect { y: whole.y + if bar { BAR } else { 0 }, h: own.h, ..whole };
            }
        }
        let _ = window.configure(place(own));
        self.core.changed = true;
    }
    fn configure_notify(&mut self, _: XwmId, _: X11Surface, _: Rectangle<i32, Logical>, _: Option<u32>) {
        self.core.changed = true;
        self.core.draw.fresh = true;
    }
    fn property_notify(&mut self, _: XwmId, window: X11Surface, property: WmWindowProperty) {
        if matches!(property, WmWindowProperty::Title | WmWindowProperty::MotifHints | WmWindowProperty::TransientFor) {
            self.core.changed = true;
            self.core.draw.fresh |= !self.is_main(&window);
        }
    }

    fn fullscreen_request(&mut self, _: XwmId, window: X11Surface) {
        let own = rect(window.geometry());
        self.make_room(own.w, own.h);
        let (w, h) = self.game.screen();
        let _ = window.set_fullscreen(true);
        let _ = window.configure(place(Rect::new(0, 0, w, h)));
        say!("the game goes to full screen, it was {}x{}", own.w, own.h);
        self.game_full_screen(&window, true);
    }
    fn unfullscreen_request(&mut self, _: XwmId, window: X11Surface) {
        let _ = window.set_fullscreen(false);
        say!("the game leaves full screen");
        self.game_full_screen(&window, false);
    }
    fn maximize_request(&mut self, _: XwmId, window: X11Surface) {
        let (w, h) = self.game.screen();
        let _ = window.set_maximized(true);
        let _ = window.configure(place(Rect::new(0, 0, w, h)));
        self.core.changed = true;
    }
    fn unmaximize_request(&mut self, _: XwmId, window: X11Surface) {
        let _ = window.set_maximized(false);
        self.core.changed = true;
    }
    fn minimize_request(&mut self, _: XwmId, window: X11Surface) {
        if self.is_main(&window) {
            say!("the game makes itself small");
            // Wine believes it only when the window manager really does it.
            let _ = window.set_mapped(false);
            self.windows.small = Some(window);
            self.own.make_small();
        }
    }
    fn unminimize_request(&mut self, _: XwmId, _: X11Surface) {
        self.wake_game();
    }

    fn resize_request(&mut self, _: XwmId, _: X11Surface, _: u32, _: ResizeEdge) {}
    fn move_request(&mut self, _: XwmId, window: X11Surface, _: u32) {
        // Some games have their own title bar and want to be moved with it.
        if self.is_main(&window) {
            self.move_own_window();
        } else {
            self.start_dragging(window);
        }
    }
    fn active_window_request(&mut self, _: XwmId, window: X11Surface) {
        if self.active && window.is_mapped() && !window.is_override_redirect() {
            self.bring_to_front(&window);
        }
    }

    // As on the desktop, only a program in front may read what was copied.
    fn allow_selection_access(&mut self, _: XwmId, from: SelectionTarget) -> bool {
        from == SelectionTarget::Clipboard && self.active
    }
    fn send_selection(&mut self, _: XwmId, _: SelectionTarget, kind: String, to: OwnedFd) {
        self.paste(&kind, to);
    }
    fn new_selection(&mut self, _: XwmId, from: SelectionTarget, kinds: Vec<String>) {
        if from == SelectionTarget::Clipboard {
            self.game_copied(&kinds);
        }
    }
    fn cleared_selection(&mut self, _: XwmId, from: SelectionTarget) {
        if from == SelectionTarget::Clipboard {
            self.game_copy_gone();
        }
    }

    fn disconnected(&mut self, _: XwmId) {
        self.windows.manager = None;
        self.finish(Some("The game's screen stopped unexpectedly.".into()));
    }
}

/// How long nothing of the game may be seen before our window goes away too.
pub const PATIENCE: Duration = Duration::from_millis(1500);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_led_to_our_screen_only() {
        let plain = environment(":7", |_| false);
        let right = [("DISPLAY", ":7"), ("WAYLAND_DISPLAY", ""), ("XDG_SESSION_TYPE", "x11")];
        assert!(plain.iter().map(|(name, value)| (name.as_str(), value.as_str())).eq(right));
        let stubborn = environment(":7", |name| name == "SDL_VIDEODRIVER");
        assert_eq!((stubborn.len(), stubborn["SDL_VIDEODRIVER"].as_str()), (4, "x11"));
    }
}
