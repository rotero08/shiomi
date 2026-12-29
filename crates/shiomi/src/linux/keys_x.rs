//! The X server gives a key to the first program that asks for it. Under a Wayland desktop it hears the keyboard only
//! while one of its own windows is in front. That is enough for us: a game that we can make big is such a window.
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use x11rb::{
    connection::{Connection as _, RequestConnection as _},
    cookie::VoidCookie,
    errors::ReplyError,
    protocol::{
        ErrorKind, Event,
        xinput::{self, ConnectionExt as _},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, GrabMode, Mapping, ModMask,
            Window,
        },
    },
    rust_connection::RustConnection,
};

use super::{
    keys::{self, Key},
    way,
};
use crate::{
    kept::Keys,
    keys::{Action, News, Works},
};

const SHIFT: u16 = 1;
const CAPS_LOCK: u16 = 2;
const CTRL: u16 = 4;

pub fn hear(orders: &mpsc::Receiver<Keys>, say: &Sender<News>) -> Result<()> {
    let keyboard = Arc::new(Keyboard::connect()?);
    let mut past_others = false;
    if !way::has_wayland() {
        keyboard.watch_front()?;
        past_others = keyboard.hear_past_others()?;
    }
    let (hears, pressed) = (keyboard.clone(), say.clone());
    thread::Builder::new().name("pressed keys".into()).spawn(move || {
        if let Err(e) = hears.listen(past_others, &pressed) {
            log::warn!("no keys any more: {e:#}");
        }
    })?;
    let works = if way::has_wayland() { Works::OverGames } else { Works::Always };
    let _ = say.send_blocking(News::Works(works));
    for keys in orders {
        for action in keyboard.take(keys)? {
            let _ = say.send_blocking(News::Taken(action, keys::others()));
        }
    }
    keyboard.take(Keys::none()).map(drop)
}

/// Whether another program has this key.
pub fn is_taken(text: &str) -> Result<bool> {
    let keys = Keys { big: text.to_owned(), ..Keys::none() };
    // The key is free again as soon as this connection ends.
    Ok(!Keyboard::connect()?.take(keys)?.is_empty())
}

struct Keyboard {
    conn: RustConnection,
    root: Window,
    /// Where every desktop writes down which window is in front.
    active: Atom,
    ours: Mutex<Ours>,
}

/// The keys that we have now.
struct Ours {
    wanted: Keys,
    given: Vec<Given>,
    /// What can be switched on beside them, like the numbers of the keyboard. That makes no difference to us.
    locks: u16,
    /// The window in front has them too, see `follow_front`.
    front: Option<Window>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Given {
    key: u8,
    held: u16,
    action: Action,
}

impl Keyboard {
    fn connect() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None).context("no X server")?;
        let root = conn.setup().roots.get(screen).context("no screen")?.root;
        let active = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
        let ours = Mutex::new(Ours { wanted: Keys::none(), given: Vec::new(), locks: 0, front: None });
        Ok(Self { conn, root, active, ours })
    }

    /// Xfce can open its menu with Super alone too, and then nobody else is asked for any key as long as Super is held. What
    /// the keyboard itself reports still comes to us. Only our own four keys are looked for in it, nothing else is kept.
    /// False: this X server is too old for that.
    fn hear_past_others(&self) -> Result<bool> {
        if self.conn.extension_information(xinput::X11_EXTENSION_NAME)?.is_none() {
            return Ok(false);
        }
        let has = self.conn.xinput_xi_query_version(2, 1)?.reply()?;
        if (has.major_version, has.minor_version) < (2, 1) {
            return Ok(false);
        }
        let mask = vec![xinput::XIEventMask::RAW_KEY_PRESS];
        let keyboards = xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask };
        self.conn.xinput_xi_select_events(self.root, &[keyboards])?.check()?;
        Ok(true)
    }

    fn watch_front(&self) -> Result<()> {
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        self.conn.change_window_attributes(self.root, &watch)?;
        self.follow_front()
    }

    /// Cinnamon opens its menu with Super alone. As long as this key is held, it hears all others first, and what it hands
    /// on goes past everybody who asked at the screen. Only who asked at the window in front still gets it.
    fn follow_front(&self) -> Result<()> {
        let front = self.conn.get_property(false, self.root, self.active, AtomEnum::WINDOW, 0, 1)?.reply()?;
        let front = front.value32().and_then(|mut all| all.next()).filter(|window| *window != 0);
        let mut ours = self.ours.lock().unwrap_or_else(PoisonError::into_inner);
        if front != ours.front {
            self.leave_front(&ours)?;
            ours.front = front;
            self.ask_front(&ours)?;
            self.conn.flush()?;
        }
        Ok(())
    }

    /// The window may be gone already, or its own program wants the key. Then there is nothing to do.
    fn ask_front(&self, ours: &Ours) -> Result<()> {
        let Some(window) = ours.front else { return Ok(()) };
        for given in &ours.given {
            self.grab(window, *given, ours.locks)?.into_iter().for_each(VoidCookie::ignore_error);
        }
        Ok(())
    }
    fn leave_front(&self, ours: &Ours) -> Result<()> {
        let Some(window) = ours.front else { return Ok(()) };
        ours.given.iter().try_for_each(|given| self.give_back(window, *given, ours.locks))
    }

    /// Gives back the old keys and asks for these. The answer: those that another program has.
    fn take(&self, keys: Keys) -> Result<Vec<Action>> {
        let mut ours = self.ours.lock().unwrap_or_else(PoisonError::into_inner);
        self.leave_front(&ours)?;
        for given in std::mem::take(&mut ours.given) {
            self.give_back(self.root, given, ours.locks)?;
        }
        let table = Table::read(&self.conn)?;
        ours.locks = table.locks();
        let mut taken = Vec::new();
        for action in Action::ALL {
            let Some((key, held)) = keys::read(action.of(&keys)).and_then(|read| table.find(&read)) else { continue };
            let given = Given { key, held, action };
            if self.ask_for(given, ours.locks)? {
                ours.given.push(given);
            } else {
                self.give_back(self.root, given, ours.locks)?;
                taken.push(action);
            }
        }
        self.ask_front(&ours)?;
        ours.wanted = keys;
        self.conn.flush()?;
        Ok(taken)
    }

    fn grab(&self, window: Window, given: Given, locks: u16) -> Result<Vec<VoidCookie<'_, RustConnection>>> {
        let ask = |lock: u16| {
            let held = ModMask::from(given.held | lock);
            Ok(self.conn.grab_key(false, window, held, given.key, GrabMode::ASYNC, GrabMode::ASYNC)?)
        };
        parts_of(locks).into_iter().map(ask).collect()
    }
    fn ask_for(&self, given: Given, locks: u16) -> Result<bool> {
        let mut free = true;
        for answer in self.grab(self.root, given, locks)? {
            match answer.check() {
                Err(ReplyError::X11Error(e)) if e.error_kind == ErrorKind::Access => free = false,
                answer => answer?,
            }
        }
        Ok(free)
    }
    fn give_back(&self, window: Window, given: Given, locks: u16) -> Result<()> {
        for lock in parts_of(locks) {
            self.conn.ungrab_key(given.key, window, ModMask::from(given.held | lock))?.ignore_error();
        }
        Ok(())
    }

    /// `past_others`: the keyboard itself tells us each key. What we asked for comes beside it, but only so that the game
    /// does not get it.
    fn listen(&self, past_others: bool, say: &Sender<News>) -> Result<()> {
        // A key that stays down is told again and again, each time as if it had come up at the same moment.
        let (mut down, mut up) = (None, None);
        loop {
            let pressed = match self.conn.wait_for_event()? {
                Event::XinputRawKeyPress(event) => match u8::try_from(event.detail) {
                    Ok(key) if self.may_be_ours(key) => {
                        let held = self.conn.query_pointer(self.root)?.reply()?.mask;
                        self.action(key, held.into())
                    }
                    _ => None,
                },
                Event::KeyPress(event) if !past_others => {
                    let again = down == Some(event.detail) || up == Some((event.detail, event.time));
                    down = Some(event.detail);
                    self.action(event.detail, event.state.into()).filter(|_| !again)
                }
                Event::KeyRelease(event) => {
                    (down, up) = (None, Some((event.detail, event.time)));
                    None
                }
                Event::PropertyNotify(event) if event.atom == self.active => {
                    self.follow_front()?;
                    None
                }
                // Another keyboard, or another language on it. The signs may be on other keys now.
                Event::MappingNotify(event) if event.request != Mapping::POINTER => {
                    let wanted = self.ours.lock().unwrap_or_else(PoisonError::into_inner).wanted.clone();
                    self.take(wanted)?;
                    None
                }
                _ => None,
            };
            if pressed.is_some_and(|action| say.send_blocking(News::Pressed(action)).is_err()) {
                return Ok(());
            }
        }
    }
    fn may_be_ours(&self, key: u8) -> bool {
        self.ours.lock().unwrap_or_else(PoisonError::into_inner).given.iter().any(|given| given.key == key)
    }
    fn action(&self, key: u8, state: u16) -> Option<Action> {
        let ours = self.ours.lock().unwrap_or_else(PoisonError::into_inner);
        let held = state & 0xff & !ours.locks;
        ours.given.iter().find(|given| given.key == key && given.held == held).map(|given| given.action)
    }
}

/// None of these bits, each of them, and all that can be on together.
fn parts_of(bits: u16) -> BTreeSet<u16> {
    (0..=bits).filter(|part| part & !bits == 0).collect()
}

/// What stands on the keys of this keyboard.
struct Table {
    /// The number of the first key.
    first: u8,
    /// For each key as many signs as this: alone, with Shift, and then those of the next language.
    wide: usize,
    signs: Vec<u32>,
    /// The keys that count as Shift, CapsLock, Ctrl and five others.
    holds: Vec<Vec<u8>>,
}

impl Table {
    fn read(conn: &RustConnection) -> Result<Self> {
        let (first, last) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let all = conn.get_keyboard_mapping(first, last.saturating_sub(first).saturating_add(1))?;
        let holds = conn.get_modifier_mapping()?.reply()?;
        let (all, each) = (all.reply()?, usize::from(holds.keycodes_per_modifier()).max(1));
        Ok(Self {
            first,
            wide: usize::from(all.keysyms_per_keycode).max(1),
            signs: all.keysyms,
            holds: holds.keycodes.chunks(each).map(<[u8]>::to_vec).collect(),
        })
    }

    /// The bit that is on while a key with one of these signs is held.
    fn bit(&self, signs: [u32; 2]) -> Option<u16> {
        let has = |key: &u8| {
            let at = usize::from(key.checked_sub(self.first)?) * self.wide;
            self.signs.get(at..at + self.wide)?.iter().find(|sign| signs.contains(sign))
        };
        let at = self.holds.iter().take(8).position(|keys| keys.iter().any(|key| has(key).is_some()))?;
        Some(1 << at)
    }
    /// CapsLock and the lights beside it: NumLock and ScrollLock.
    fn locks(&self) -> u16 {
        CAPS_LOCK | self.bit([0xff7f; 2]).unwrap_or(0) | self.bit([0xff14; 2]).unwrap_or(0)
    }

    /// The number of this key, and the bits of what is held.
    fn find(&self, read: &keys::Read) -> Option<(u8, u16)> {
        let sign = match read.key {
            // The small letter: that is what the key says without Shift.
            Key::Sign(sign) => u32::from(sign.to_ascii_lowercase()),
            Key::F(number) => 0xffbd + u32::from(number),
            Key::Named(named) => named.2,
        };
        let on_level = |level: usize| {
            let at = self.signs.chunks(self.wide).position(|key| key.get(level) == Some(&sign))?;
            Some((self.first.checked_add(at.try_into().ok()?)?, if level % 2 == 1 { SHIFT } else { 0 }))
        };
        let (key, shift) = (0..self.wide).find_map(on_level).or_else(|| Some((usual_place(sign)?, 0)))?;
        let held = read.held.iter().map(|part| match *part {
            "Shift" => SHIFT,
            "Ctrl" => CTRL,
            "Alt" => self.bit([0xffe9, 0xffea]).unwrap_or(1 << 3),
            _ => self.bit([0xffeb, 0xffec]).unwrap_or(1 << 6),
        });
        Some((key, held.fold(shift, |all, held| all | held)))
    }
}

/// On a keyboard that has only Russian or Greek letters, a letter is the key where most keyboards have it.
fn usual_place(sign: u32) -> Option<u8> {
    let sign = char::from_u32(sign)?;
    let rows = [(10, "1234567890"), (24, "qwertyuiop"), (38, "asdfghjkl"), (52, "zxcvbnm")];
    rows.iter().find_map(|(first, row)| Some(first + row.chars().position(|one| one == sign)? as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A keyboard with three keys: Super, U and the plus sign above the equals sign.
    fn table(letter: u32) -> Table {
        let mut holds = vec![Vec::new(); 8];
        (holds[4], holds[6]) = (vec![0, 11], vec![0, 8]);
        Table { first: 8, wide: 2, signs: vec![0xffeb, 0, letter, 0x55, 0x3d, 0x2b, 0xff7f, 0], holds }
    }

    #[test]
    fn keys_are_found_on_the_keyboard() {
        let (table, russian) = (table(0x75), table(0x6c7));
        let find = |table: &Table, text| table.find(&keys::read(text).unwrap());
        assert_eq!(find(&table, "Super+Shift+U"), Some((9, 0x41)));
        assert_eq!(find(&table, "Ctrl+="), Some((10, CTRL)));
        assert_eq!(find(&table, "Ctrl++"), Some((10, CTRL | SHIFT)), "nobody gets this sign without Shift");
        assert_eq!(find(&table, "Alt+PageUp"), None, "this keyboard has none");
        assert_eq!(find(&russian, "Super+U"), Some((30, 0x40)), "where most keyboards have it");
        assert_eq!(table.locks(), CAPS_LOCK | 0x10);
    }

    #[test]
    fn a_key_counts_whatever_is_switched_on() {
        assert_eq!(parts_of(0x12).into_iter().collect::<Vec<_>>(), [0, 2, 0x10, 0x12]);
        assert_eq!(parts_of(0).len(), 1);
    }
}
