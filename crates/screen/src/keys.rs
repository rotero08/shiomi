//! The keyboard: from our window into the game, except for the keys that belong to us.
use std::time::Instant;

use shiocore::{Event, Keys};
use smithay::{
    backend::input::KeyState,
    input::keyboard::{FilterResult, KeyboardTarget, Keysym, KeysymHandle, Layout, ModifiersState, xkb},
    utils::SERIAL_COUNTER,
};
use smithay_client_toolkit::{
    reexports::client::{
        Connection, QueueHandle,
        protocol::{wl_keyboard::WlKeyboard, wl_surface::WlSurface},
    },
    seat::keyboard::{KeyEvent, KeyboardHandler, Keymap, Modifiers, RawModifiers, RepeatInfo},
};

use crate::{host::Host, say, state::State};

/// X counts the same keys from 8 on.
const X_COUNTS: u32 = 8;

#[derive(Default)]
pub struct Keyboard {
    pub outer: Option<WlKeyboard>,
    /// Keys that the game believes to be pressed.
    held: Vec<u32>,
    /// Pressed keys that belong to us.
    ours: Vec<u32>,
    own: Vec<(Combination, Action)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    On,
    FullScreen,
    /// Only the program that uses us knows what it means.
    Other(String),
}

/// A key together with others, like Super+U.
#[derive(Clone, Debug, PartialEq)]
struct Combination {
    ctrl: bool,
    alt: bool,
    shift: bool,
    logo: bool,
    key: Keysym,
}

impl Combination {
    fn read(text: &str) -> Option<Self> {
        let mut new = Self { ctrl: false, alt: false, shift: false, logo: false, key: Keysym::NoSymbol };
        for word in text.split('+').map(str::trim) {
            match word.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => new.ctrl = true,
                "alt" => new.alt = true,
                "shift" => new.shift = true,
                "super" | "meta" | "win" => new.logo = true,
                name if new.key == Keysym::NoSymbol => {
                    new.key = xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE)
                }
                _ => return None,
            }
        }
        (new.key != Keysym::NoSymbol).then_some(new)
    }

    fn fits(&self, held: &ModifiersState, key: &KeysymHandle<'_>) -> bool {
        let same = (self.ctrl, self.alt, self.shift, self.logo) == (held.ctrl, held.alt, held.shift, held.logo);
        // The letter without Shift, and the Latin one on keyboards with other letters.
        same && (key.raw_syms().contains(&self.key) || key.raw_latin_sym_or_raw_current_sym() == Some(self.key))
    }
}

impl Keyboard {
    pub fn set_own(&mut self, keys: &Keys) {
        let on = keys.on.iter().map(|text| (text, Action::On));
        let full = keys.full_screen.iter().map(|text| (text, Action::FullScreen));
        let others = keys.others.iter().map(|text| (text, Action::Other(text.clone())));
        self.own.clear();
        for (text, action) in on.chain(full).chain(others) {
            match Combination::read(text) {
                Some(keys) => self.own.push((keys, action)),
                None => say!("the key {text:?} is unknown"),
            }
        }
    }
}

impl State {
    fn key(&mut self, code: u32, state: KeyState, time: u32) {
        let keyboard = self.game.keyboard.clone();
        let serial = SERIAL_COUNTER.next_serial();
        let own = keyboard.input(self, (code + X_COUNTS).into(), state, serial, time, |state, held, key| {
            if state.keyboard.ours.contains(&code) {
                return FilterResult::Intercept(None);
            }
            match state.keyboard.own.iter().find(|(own, _)| own.fits(held, &key)) {
                Some((_, action)) => FilterResult::Intercept(Some(action.clone())),
                None => FilterResult::Forward,
            }
        });
        if own.is_some() && state == KeyState::Pressed {
            self.keyboard.ours.push(code);
        }
        if let Some(Some(action)) = own {
            self.act(action);
        }
    }

    fn press_key(&mut self, code: u32, time: u32) {
        self.key(code, KeyState::Pressed, time);
        if !self.keyboard.ours.contains(&code) && !self.keyboard.held.contains(&code) {
            self.keyboard.held.push(code);
        }
    }

    fn release_key(&mut self, code: u32, time: u32) {
        let known = |keys: &mut Vec<u32>| keys.iter().position(|key| *key == code).map(|n| keys.remove(n)).is_some();
        if self.keyboard.ours.contains(&code) {
            // The game did not hear about the press, so it does not hear about the end of it either.
            self.key(code, KeyState::Released, time);
            known(&mut self.keyboard.ours);
        } else if known(&mut self.keyboard.held) {
            self.key(code, KeyState::Released, time);
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::On => self.switch_on(),
            Action::FullScreen => self.switch_full_screen(),
            Action::Other(text) => self.core.tell(&Event::Key(text)),
        }
    }

    /// The keyboard comes to our window or goes away.
    pub fn set_active(&mut self, on: bool) {
        self.active = on;
        self.core.changed = true;
        if on {
            self.wake_game();
            self.focus_top();
            return;
        }
        let time = self.time();
        for code in std::mem::take(&mut self.keyboard.held) {
            self.key(code, KeyState::Released, time);
        }
        for code in std::mem::take(&mut self.keyboard.ours) {
            self.keyboard.ours.push(code);
            self.key(code, KeyState::Released, time);
            self.keyboard.ours.clear();
        }
        // A game in full screen makes itself small when it loses the keyboard. Our window can stand beside others, so
        // that would only be in the way.
        if !self.game_is_full() {
            self.focus(None);
        }
    }

    /// Caps Lock, Num Lock and the layout may have changed while the player was somewhere else.
    fn follow_locks(&mut self, outer: &Modifiers, layout: u32) {
        let keyboard = self.game.keyboard.clone();
        let mut own = keyboard.modifier_state();
        if (own.caps_lock, own.num_lock) != (outer.caps_lock, outer.num_lock) {
            (own.caps_lock, own.num_lock) = (outer.caps_lock, outer.num_lock);
            keyboard.set_modifier_state(own);
            if let Some(focus) = keyboard.current_focus() {
                let seat = self.game.seat.clone();
                focus.modifiers(&seat, self, keyboard.modifier_state(), SERIAL_COUNTER.next_serial());
            }
        }
        if keyboard.modifier_state().serialized.layout_effective != layout {
            keyboard.with_xkb_state(self, |mut state| state.set_layout(Layout(layout)));
        }
    }
}

impl KeyboardHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
        pressed: &[u32],
        _: &[Keysym],
    ) {
        use smithay_client_toolkit::shell::WaylandSurface;
        if self.own.shown.as_ref().is_some_and(|shown| shown.window.wl_surface() == surface) {
            // Keys that were pressed before, for example Ctrl for skipping text. Nobody has the keyboard yet, so the
            // game sees them as held and not as new.
            let time = self.time();
            for code in pressed {
                self.press_key(*code, time);
            }
            self.set_active(true);
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {
        self.set_active(false);
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, serial: u32, event: KeyEvent) {
        self.touched = Some(Instant::now());
        self.own.last_serial = serial;
        self.press_key(event.raw_code, event.time);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.release_key(event.raw_code, event.time);
    }
    /// Only from desktops that repeat keys themselves. The others tell the rate, and the game's X server does it.
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        if self.keyboard.held.contains(&event.raw_code) {
            self.key(event.raw_code, KeyState::Released, event.time);
            self.key(event.raw_code, KeyState::Pressed, event.time);
        }
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        layout: u32,
    ) {
        self.follow_locks(&modifiers, layout);
    }
    fn update_repeat_info(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, info: RepeatInfo) {
        let (rate, delay) = match info {
            RepeatInfo::Repeat { rate, delay } => (rate.get() as i32, delay as i32),
            RepeatInfo::Disable => (0, 400),
        };
        self.game.keyboard.change_repeat_info(rate, delay);
    }
    fn update_keymap(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, keymap: Keymap<'_>) {
        let keyboard = self.game.keyboard.clone();
        if let Err(e) = keyboard.set_keymap_from_string(self, keymap.as_string()) {
            say!("the desktop's keyboard layout could not be taken over: {e:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_people_write_them() {
        let read = Combination::read("Super+U").unwrap();
        assert!(read.logo && !read.ctrl && !read.alt && !read.shift && read.key == Keysym::u);
        let read = Combination::read("ctrl + Alt+ shift+F11").unwrap();
        assert!(read.ctrl && read.alt && read.shift && !read.logo && read.key == Keysym::F11);
        for bad in ["", "Super", "Super+U+I", "Super+nonsense"] {
            assert_eq!(Combination::read(bad), None, "{bad}");
        }
    }

    #[test]
    fn unknown_keys_are_left_out() {
        let mut keyboard = Keyboard::default();
        let keys = Keys { on: Some("Super+U".into()), full_screen: Some("nonsense".into()), others: vec!["F9".into()] };
        keyboard.set_own(&keys);
        assert_eq!(keyboard.own.len(), 2);
        assert_eq!(keyboard.own[1].1, Action::Other("F9".into()));
    }
}
