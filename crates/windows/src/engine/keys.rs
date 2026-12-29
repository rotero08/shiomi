//! Keys that work while the game is in front. Windows hears them for us, and nobody else gets them. Our window never has
//! the keyboard, so this is the only way for them.
use shiocore::Keys;
use shiocore_engine::say;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What one of our keys does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    On,
    FullScreen,
    /// Only the program that uses us knows what it means.
    Other(String),
}

/// Keys with a name. The names are those that Linux uses too, and the ones that stand on most keyboards.
const NAMED: [(&str, VIRTUAL_KEY); 38] = [
    ("space", VK_SPACE),
    ("return", VK_RETURN),
    ("enter", VK_RETURN),
    ("escape", VK_ESCAPE),
    ("esc", VK_ESCAPE),
    ("tab", VK_TAB),
    ("backspace", VK_BACK),
    ("insert", VK_INSERT),
    ("ins", VK_INSERT),
    ("delete", VK_DELETE),
    ("del", VK_DELETE),
    ("home", VK_HOME),
    ("end", VK_END),
    ("page_up", VK_PRIOR),
    ("pageup", VK_PRIOR),
    ("prior", VK_PRIOR),
    ("page_down", VK_NEXT),
    ("pagedown", VK_NEXT),
    ("next", VK_NEXT),
    ("left", VK_LEFT),
    ("right", VK_RIGHT),
    ("up", VK_UP),
    ("down", VK_DOWN),
    ("pause", VK_PAUSE),
    ("print", VK_SNAPSHOT),
    ("scroll_lock", VK_SCROLL),
    ("kp_add", VK_ADD),
    ("kp_subtract", VK_SUBTRACT),
    ("kp_multiply", VK_MULTIPLY),
    ("kp_divide", VK_DIVIDE),
    ("kp_decimal", VK_DECIMAL),
    ("plus", VK_OEM_PLUS),
    ("equal", VK_OEM_PLUS),
    ("minus", VK_OEM_MINUS),
    ("comma", VK_OEM_COMMA),
    ("period", VK_OEM_PERIOD),
    ("grave", VK_OEM_3),
    ("menu", VK_APPS),
];

/// A key together with others, like Win+Shift+U.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Combination {
    with: HOT_KEY_MODIFIERS,
    key: VIRTUAL_KEY,
}

impl Combination {
    fn read(text: &str) -> Option<Self> {
        let (mut with, mut key) = (HOT_KEY_MODIFIERS(0), None);
        for word in text.split('+').map(|word| word.trim().to_ascii_lowercase()) {
            match word.as_str() {
                "ctrl" | "control" => with |= MOD_CONTROL,
                "alt" => with |= MOD_ALT,
                "shift" => with |= MOD_SHIFT,
                "super" | "meta" | "win" => with |= MOD_WIN,
                name if key.is_none() => key = Some(named(name)?),
                _ => return None,
            }
        }
        key.map(|key| Self { with, key })
    }
}

fn named(name: &str) -> Option<VIRTUAL_KEY> {
    let number = |after: &str| name.strip_prefix(after).and_then(|number| number.parse::<u16>().ok());
    match name.as_bytes() {
        // Windows calls letters and digits by their own number.
        [one] if one.is_ascii_alphanumeric() => return Some(VIRTUAL_KEY(one.to_ascii_uppercase().into())),
        _ => {}
    }
    if let Some(n @ 1..=24) = number("f") {
        return Some(VIRTUAL_KEY(VK_F1.0 + n - 1));
    }
    if let Some(n @ 0..=9) = number("kp_") {
        return Some(VIRTUAL_KEY(VK_NUMPAD0.0 + n));
    }
    NAMED.iter().find(|(known, _)| *known == name).map(|(_, key)| *key)
}

/// The keys that belong to us. They have to be used on one and the same thread, the one that hears `WM_HOTKEY`.
#[derive(Default)]
pub struct Own {
    all: Vec<(String, Combination, Action)>,
    heard: bool,
}

impl Own {
    pub fn set(&mut self, keys: &Keys) {
        let on = keys.on.iter().map(|text| (text, Action::On));
        let full = keys.full_screen.iter().map(|text| (text, Action::FullScreen));
        let others = keys.others.iter().map(|text| (text, Action::Other(text.clone())));
        let heard = self.heard;
        self.hear(false);
        self.all.clear();
        for (text, action) in on.chain(full).chain(others) {
            match Combination::read(text) {
                Some(keys) => self.all.push((text.clone(), keys, action)),
                None => say!("the key {text:?} is unknown"),
            }
        }
        self.hear(heard);
    }

    /// Only while the game is in front: for every other program these are ordinary keys.
    pub fn hear(&mut self, on: bool) {
        if std::mem::replace(&mut self.heard, on) == on {
            return;
        }
        for (number, (text, keys, _)) in (0..).zip(&self.all) {
            if !on {
                _ = unsafe { UnregisterHotKey(None, number) };
            } else if let Err(e) = unsafe { RegisterHotKey(None, number, keys.with | MOD_NOREPEAT, keys.key.0.into()) }
            {
                say!("the key {text:?} belongs to Windows or to another program: {e}");
            }
        }
    }

    /// `number`: what `WM_HOTKEY` said.
    pub fn action(&self, number: usize) -> Option<Action> {
        self.all.get(number).map(|(_, _, action)| action.clone())
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        self.hear(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_people_write_them() {
        let read = |text| Combination::read(text).map(|keys| (keys.with, keys.key));
        assert_eq!(read("Super+U"), Some((MOD_WIN, VK_U)));
        assert_eq!(read("ctrl + Alt+ shift+F11"), Some((MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_F11)));
        assert_eq!(read("F24"), Some((HOT_KEY_MODIFIERS(0), VK_F24)));
        assert_eq!(read("Win+Page_Up"), Some((MOD_WIN, VK_PRIOR)));
        assert_eq!(read("KP_7"), Some((HOT_KEY_MODIFIERS(0), VK_NUMPAD7)));
        for bad in ["", "Super", "Super+U+I", "Super+nonsense", "F25", "F0", "ü"] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
