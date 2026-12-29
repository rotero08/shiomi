//! Windows gives a key to the program that asks for it first, and then nobody else hears it.
use std::{sync::mpsc, thread, time::Duration};

use async_channel::Sender;
use shiomi_look::t;
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY, WM_USER,
        },
    },
};

use crate::{
    kept::Keys,
    keys::{Action, News, Works, split},
};

/// What people here call the key between Ctrl and Alt.
pub const SUPER: &str = "Win";

/// Letters together with only the Windows key belong to Windows itself, and so does Win+Shift+P.
pub fn usual() -> Keys {
    let own = |keys: &str| keys.to_owned();
    Keys {
        big: own("Super+Shift+U"),
        full: own("Super+Shift+F"),
        bar: own("Super+Shift+B"),
        picture: own("Super+Shift+I"),
    }
}

/// They always work here.
pub fn hint(_: Works) -> Option<String> {
    None
}

/// Something new is in the channel.
const LOOK: u32 = WM_APP;

/// The thread that hears the keys.
pub struct Desk {
    tell: mpsc::Sender<Keys>,
    thread: u32,
    /// Tells when the thread has given all keys back.
    done: mpsc::Receiver<()>,
}

impl Desk {
    pub fn start(say: Sender<News>) -> Self {
        let (tell, orders) = mpsc::channel();
        let (ready, number) = mpsc::channel();
        let (end, done) = mpsc::channel();
        let started = thread::Builder::new().name("keys".into()).spawn(move || {
            // Only from its first question on a thread can get messages.
            _ = unsafe { PeekMessageW(&mut MSG::default(), None, WM_USER, WM_USER, PM_NOREMOVE) };
            _ = ready.send(unsafe { GetCurrentThreadId() });
            hear(&orders, &say);
            _ = end.send(());
        });
        if let Err(e) = started {
            log::error!("no thread for the keys: {e}");
        }
        Self { tell, thread: number.recv().unwrap_or(0), done }
    }

    pub fn set(&self, keys: &Keys) {
        _ = self.tell.send(keys.clone());
        self.wake();
    }

    pub fn end(self) {
        // The thread notices that nobody talks to it any more.
        let thread = self.thread;
        drop(self.tell);
        _ = unsafe { PostThreadMessageW(thread, LOOK, WPARAM(0), LPARAM(0)) };
        _ = self.done.recv_timeout(Duration::from_millis(500));
    }

    fn wake(&self) {
        _ = unsafe { PostThreadMessageW(self.thread, LOOK, WPARAM(0), LPARAM(0)) };
    }
}

fn hear(orders: &mpsc::Receiver<Keys>, say: &Sender<News>) {
    let mut message = MSG::default();
    _ = say.send_blocking(News::Works(Works::Always));
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        match message.message {
            WM_HOTKEY => {
                if let Some(action) = Action::ALL.get(message.wParam.0) {
                    _ = say.send_blocking(News::Pressed(*action));
                }
            }
            LOOK => loop {
                match orders.try_recv() {
                    Ok(keys) => take(&keys, say),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return give_back(),
                }
            },
            _ => {}
        }
    }
}

fn take(keys: &Keys, say: &Sender<News>) {
    give_back();
    for (number, action) in (0..).zip(Action::ALL) {
        let text = action.of(keys);
        if !text.is_empty() && !ask_for(number, text) {
            _ = say.send_blocking(News::Taken(action, t(OTHERS).to_owned()));
        }
    }
}

fn give_back() {
    for (number, _) in (0..).zip(Action::ALL) {
        _ = unsafe { UnregisterHotKey(None, number) };
    }
}

/// Nobody can find out who has a key.
const OTHERS: &str = "Windows or another program";

fn ask_for(number: i32, text: &str) -> bool {
    code(text)
        .is_some_and(|(held, key)| unsafe { RegisterHotKey(None, number, held | MOD_NOREPEAT, key.0.into()) }.is_ok())
}

/// Who uses this key already, in words for people. Not on a thread that draws.
pub fn taken_by(text: &str) -> Option<String> {
    // Any number that is not one of ours.
    const TRY: i32 = 99;
    if !ask_for(TRY, text) {
        return Some(t(OTHERS).to_owned());
    }
    _ = unsafe { UnregisterHotKey(None, TRY) };
    None
}

/// Whether Windows can give us such a key.
pub fn is_known(text: &str) -> bool {
    code(text).is_some()
}

/// Keys that are no letter, by the name that we write.
const NAMED: [(&str, VIRTUAL_KEY); 14] = [
    ("Space", VK_SPACE),
    ("Tab", VK_TAB),
    ("Enter", VK_RETURN),
    ("Insert", VK_INSERT),
    ("Delete", VK_DELETE),
    ("Pause", VK_PAUSE),
    ("Home", VK_HOME),
    ("End", VK_END),
    ("Left", VK_LEFT),
    ("Up", VK_UP),
    ("Right", VK_RIGHT),
    ("Down", VK_DOWN),
    ("PageUp", VK_PRIOR),
    ("PageDown", VK_NEXT),
];

/// "Super+U" as Windows wants it.
fn code(text: &str) -> Option<(HOT_KEY_MODIFIERS, VIRTUAL_KEY)> {
    let (held, key) = split(text);
    let mut with = HOT_KEY_MODIFIERS(0);
    for part in held {
        with |= match part {
            "Super" => MOD_WIN,
            "Alt" => MOD_ALT,
            "Ctrl" => MOD_CONTROL,
            "Shift" => MOD_SHIFT,
            _ => return None,
        };
    }
    let mut letters = key.chars();
    let one = letters.next().filter(|_| letters.next().is_none());
    let key = match one {
        Some(letter) if letter.is_ascii_alphanumeric() => VIRTUAL_KEY(letter.to_ascii_uppercase() as u16),
        // Where all others are depends on the keyboard of this country.
        Some(letter) => on_this_keyboard(letter)?,
        None => match key.strip_prefix('F').and_then(|number| number.parse::<u16>().ok()) {
            Some(number @ 1..=24) => VIRTUAL_KEY(VK_F1.0 + number - 1),
            Some(_) => return None,
            None => NAMED.iter().find(|(name, _)| *name == key)?.1,
        },
    };
    Some((with, key))
}

fn on_this_keyboard(letter: char) -> Option<VIRTUAL_KEY> {
    let letter = letter.to_lowercase().next()?;
    let [letter] = letter.encode_utf16(&mut [0; 2])[..] else { return None };
    let found = unsafe { VkKeyScanW(letter) };
    // The upper half says what else has to be held for it.
    (found != -1).then_some(VIRTUAL_KEY((found & 0xff) as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_the_numbers_of_windows() {
        assert_eq!(code("Super+Shift+U"), Some((MOD_WIN | MOD_SHIFT, VK_U)));
        assert_eq!(code("Ctrl+Alt+F12"), Some((MOD_CONTROL | MOD_ALT, VK_F12)));
        assert_eq!(code("Alt+PageUp"), Some((MOD_ALT, VK_PRIOR)));
        assert!(code("Ctrl++").is_some(), "every keyboard has a plus");
        for wrong in ["", "Super+", "Foo+U", "Super+F99", "Super+雪"] {
            assert_eq!(code(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_key_can_only_be_had_once() {
        let rare = "Ctrl+Alt+Shift+F23";
        assert_eq!(taken_by(rare), None);
        assert!(ask_for(1, rare));
        // Another thread is like another program.
        let by = thread::spawn(move || taken_by(rare)).join().unwrap();
        _ = unsafe { UnregisterHotKey(None, 1) };
        assert_eq!((by.as_deref(), taken_by(rare)), (Some(OTHERS), None));
    }
}
