//! Keys that work while a game is in front. KDE keeps them in a service of its own, see `keys_kde.rs`. On all other
//! desktops we ask the X server for them, see `keys_x.rs`.
use std::{sync::mpsc, thread, time::Duration};

use async_channel::Sender;
use shiomi_look::{t, tf};

use super::{keys_kde as kde, keys_x as x, launch};
use crate::{
    kept::Keys,
    keys::{News, Works, split},
};

/// What people here call the key between Ctrl and Alt.
pub const SUPER: &str = "Super";

/// On most desktops Super with only a letter belongs to the desktop itself. Keys with Ctrl are no good: many games skip
/// their text as long as it is held.
pub fn usual() -> Keys {
    let own = |keys: &str| keys.to_owned();
    if is_kde() {
        return Keys {
            big: own("Super+U"),
            full: own("Super+F"),
            bar: own("Super+Shift+B"),
            picture: own("Super+Shift+P"),
        };
    }
    Keys {
        big: own("Super+Shift+U"),
        full: own("Super+Shift+F"),
        bar: own("Super+Shift+B"),
        picture: own("Super+Shift+I"),
    }
}

pub fn is_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|names| names.split(':').any(|name| name == "KDE"))
}

/// What a person has to know about keys on this desktop.
pub fn hint(works: Works) -> Option<String> {
    let text = match works {
        Works::Always => return None,
        Works::OverGames => {
            "The keys work while the game is in front. If one does nothing then, the desktop uses it itself: choose another one, or give a key to the command “{}” in the settings of the desktop."
        }
        Works::Never => {
            "This desktop does not give keys to programs. In its own settings you can give a key to the command “{}”."
        }
    };
    Some(tf(text, &[&format!("{} --big", launch::own_command())]))
}

/// The thread that talks to the desktop.
pub struct Desk {
    tell: mpsc::Sender<Keys>,
    /// Tells when the thread has given all keys back.
    done: mpsc::Receiver<()>,
}

impl Desk {
    pub fn start(say: Sender<News>) -> Self {
        let (tell, orders) = mpsc::channel();
        let (end, done) = mpsc::channel();
        let started = thread::Builder::new().name("keys".into()).spawn(move || {
            let heard = if is_kde() { kde::hear(&orders, &say) } else { x::hear(&orders, &say) };
            if let Err(e) = heard {
                log::warn!("keys that work everywhere: {e:#}");
                let _ = say.send_blocking(News::Works(Works::Never));
            }
            let _ = end.send(());
        });
        if let Err(e) = started {
            log::error!("no thread for the keys: {e}");
        }
        Self { tell, done }
    }

    pub fn set(&self, keys: &Keys) {
        let _ = self.tell.send(keys.clone());
    }

    pub fn end(self) {
        // The thread notices that nobody talks to it any more.
        drop(self.tell);
        let _ = self.done.recv_timeout(Duration::from_millis(500));
    }
}

/// Whether a desktop can give us such a key.
pub fn is_known(text: &str) -> bool {
    read(text).is_some()
}

/// Who uses this key already, in words for people. Not on a thread that draws.
pub fn taken_by(text: &str) -> Option<String> {
    let ask = || if is_kde() { kde::user_of(text) } else { Ok(x::is_taken(text)?.then(others)) };
    ask().unwrap_or_else(|e| {
        log::warn!("who uses a key: {e:#}");
        None
    })
}
pub fn others() -> String {
    t("another program").to_owned()
}

// ---- how keys are written ----

/// A key that we write as "Super+Shift+U", taken apart.
pub struct Read<'a> {
    pub held: Vec<&'a str>,
    pub key: Key,
}

#[derive(Clone, Copy)]
pub enum Key {
    /// A letter, a number or another sign.
    Sign(char),
    F(u8),
    Named(&'static Named),
}

/// A key without a sign on it: the name that we write, its number for KDE and the one for the X server.
pub struct Named(&'static str, pub i32, pub u32);

const NAMED: [Named; 14] = [
    Named("Space", 0x20, 0x20),
    Named("Tab", 0x0100_0001, 0xff09),
    Named("Enter", 0x0100_0004, 0xff0d),
    Named("Insert", 0x0100_0006, 0xff63),
    Named("Delete", 0x0100_0007, 0xffff),
    Named("Pause", 0x0100_0008, 0xff13),
    Named("Home", 0x0100_0010, 0xff50),
    Named("End", 0x0100_0011, 0xff57),
    Named("Left", 0x0100_0012, 0xff51),
    Named("Up", 0x0100_0013, 0xff52),
    Named("Right", 0x0100_0014, 0xff53),
    Named("Down", 0x0100_0015, 0xff54),
    Named("PageUp", 0x0100_0016, 0xff55),
    Named("PageDown", 0x0100_0017, 0xff56),
];

pub fn read(text: &str) -> Option<Read<'_>> {
    static ALL: [Named; 14] = NAMED;
    let (held, key) = split(text);
    if !held.iter().all(|part| [SUPER, "Alt", "Ctrl", "Shift"].contains(part)) {
        return None;
    }
    let mut signs = key.chars();
    let one = signs.next().filter(|_| signs.next().is_none());
    let key = match (one, key.strip_prefix('F').and_then(|number| number.parse().ok())) {
        (Some(sign), _) if sign.is_ascii_graphic() => Key::Sign(sign),
        (None, Some(number @ 1..=35)) => Key::F(number),
        _ => Key::Named(ALL.iter().find(|named| named.0 == key)?),
    };
    Some(Read { held, key })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_keys_that_a_desktop_can_give_are_known() {
        for good in ["Super+U", "Ctrl+Alt+F12", "F35", "Alt+PageUp", "Ctrl++", "F", "Super+Shift+5"] {
            assert!(is_known(good), "{good}");
        }
        for wrong in ["", "Super+", "Foo+U", "Super+F99", "Super+F0", "Super+雪", "Super+Nothing"] {
            assert!(!is_known(wrong), "{wrong}");
        }
    }
}
