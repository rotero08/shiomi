//! Keys that work everywhere, also while a game is in front. How a system gives them to a program stands in its own
//! folder.
use gpui::{App, Global, Keystroke};
use shiomi_look::{known, tf};

use crate::{
    engines,
    kept::Keys,
    store::{Known, tell_bad},
    system::keys::{self as own, Desk},
};

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Big,
    Full,
    Bar,
    Picture,
}

impl Action {
    pub const ALL: [Action; 4] = [Self::Big, Self::Full, Self::Bar, Self::Picture];

    pub fn id(self) -> &'static str {
        match self {
            Self::Big => "big",
            Self::Full => "full",
            Self::Bar => "bar",
            Self::Picture => "picture",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Big => "Big, or back to normal",
            Self::Full => "Full screen or window",
            Self::Bar => "Show or hide the bar",
            Self::Picture => "Take a picture",
        }
    }
    pub fn of(self, keys: &Keys) -> &String {
        match self {
            Self::Big => &keys.big,
            Self::Full => &keys.full,
            Self::Bar => &keys.bar,
            Self::Picture => &keys.picture,
        }
    }
    pub fn of_mut(self, keys: &mut Keys) -> &mut String {
        match self {
            Self::Big => &mut keys.big,
            Self::Full => &mut keys.full,
            Self::Bar => &mut keys.bar,
            Self::Picture => &mut keys.picture,
        }
    }
    pub fn act(self, cx: &mut App) {
        log::info!("asked for: {}", self.id());
        match self {
            Self::Big => engines::toggle_front(cx),
            Self::Full => engines::toggle_full(cx),
            Self::Bar => engines::toggle_bar(cx),
            Self::Picture => engines::take_picture(cx),
        }
    }
}

#[derive(Default)]
struct All {
    /// None: they were given back already.
    desk: Option<Desk>,
    set: Option<Keys>,
    /// None: we do not know yet.
    works: Option<Works>,
    /// The person is choosing a new key now, so none of ours may answer to it.
    paused: bool,
}
impl Global for All {}

/// How well keys work on this desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Works {
    /// Whatever is in front.
    Always,
    /// Only while a game is in front, and the desktop takes its own ones first.
    OverGames,
    Never,
}

/// What a person has to know about them here. True: they do not work at all.
pub fn hint(cx: &App) -> Option<(String, bool)> {
    let works = cx.global::<All>().works?;
    Some((own::hint(works)?, works == Works::Never))
}

/// True: we hear them whatever is in front.
pub fn work_everywhere(cx: &App) -> bool {
    cx.try_global::<All>().is_some_and(|all| all.works == Some(Works::Always))
}

/// A game on its small screen heard one of ours, see `engines::keys_inside`.
pub fn pressed_inside(text: &str, cx: &mut App) {
    let keys = &cx.store().kept.settings.keys;
    if let Some(action) = Action::ALL.into_iter().find(|action| action.of(keys) == text) {
        action.act(cx);
    }
}

pub enum News {
    Pressed(Action),
    Works(Works),
    /// Another program has this key.
    Taken(Action, String),
}

pub fn begin(cx: &mut App) {
    let (say, news) = async_channel::unbounded();
    cx.set_global(All { desk: Some(Desk::start(say)), ..All::default() });
    cx.spawn(async move |cx| {
        while let Ok(news) = news.recv().await {
            cx.update(|cx| match news {
                News::Pressed(action) => action.act(cx),
                News::Works(works) => cx.global_mut::<All>().works = Some(works),
                News::Taken(action, by) => {
                    let keys = written(action.of(&cx.store().kept.settings.keys));
                    tell_bad(
                        cx,
                        tf("{} does not work, because {} uses it. Choose another key in the settings.", &[&keys, &by]),
                    );
                }
            });
        }
    })
    .detach();
    cx.observe(&cx.store_entity(), |_, cx| set(cx)).detach();
    set(cx);
}

/// While the person presses new keys, our own ones are silent. Otherwise the desktop would keep them for itself.
pub fn pause(paused: bool, cx: &mut App) {
    cx.global_mut::<All>().paused = paused;
    set(cx);
}

fn set(cx: &mut App) {
    let keys = if cx.global::<All>().paused { Keys::none() } else { cx.store().kept.settings.keys.clone() };
    let all = cx.global_mut::<All>();
    if all.set.as_ref() != Some(&keys) {
        if let Some(desk) = &all.desk {
            desk.set(&keys);
        }
        all.set = Some(keys);
        engines::new_keys(cx);
    }
}

/// Gives the keys back, so that other programs can have them.
pub fn end(cx: &mut App) {
    if let Some(desk) = cx.global_mut::<All>().desk.take() {
        desk.end();
    }
}

// ---- how keys are written ----

/// Keys that are no letter, by the name that we write and the name in GPUI.
const NAMED: [(&str, &str); 14] = [
    ("Space", "space"),
    ("Tab", "tab"),
    ("Enter", "enter"),
    ("Insert", "insert"),
    ("Delete", "delete"),
    ("Pause", "pause"),
    ("Home", "home"),
    ("End", "end"),
    ("Left", "left"),
    ("Up", "up"),
    ("Right", "right"),
    ("Down", "down"),
    ("PageUp", "pageup"),
    ("PageDown", "pagedown"),
];

/// "Super+Shift+U" as the keys that are held and the last one. "Ctrl++" ends with the plus key.
pub fn split(text: &str) -> (Vec<&str>, &str) {
    let (held, key) = match text.strip_suffix('+') {
        Some(held) if held.is_empty() || held.ends_with('+') => (held, "+"),
        _ => text.rsplit_once('+').unwrap_or(("", text)),
    };
    (held.split('+').filter(|part| !part.is_empty()).collect(), key)
}

/// What a person pressed, as we write it. An error says in words why it can't be used.
pub fn read(pressed: &Keystroke) -> Result<String, &'static str> {
    let held = &pressed.modifiers;
    let key = pressed.key.as_str();
    let named = NAMED.iter().find(|(_, name)| *name == key).map(|(name, _)| (*name).to_owned());
    let is_f = key.strip_prefix('f').is_some_and(|number| number.parse::<u8>().is_ok());
    let text = named.unwrap_or_else(|| key.to_uppercase());
    let mut all: Vec<&str> = Vec::new();
    for (held, name) in [(held.platform, "Super"), (held.control, "Ctrl"), (held.alt, "Alt"), (held.shift, "Shift")] {
        if held {
            all.push(name);
        }
    }
    all.push(&text);
    let text = all.join("+");
    if !(held.platform || held.control || held.alt || is_f) {
        return Err("Use Super, Ctrl or Alt together with another key.");
    }
    if !own::is_known(&text) {
        return Err("This key can't be used.");
    }
    Ok(text)
}

/// The parts of a key as the person reads them on the keyboard: "Mayús" for "Shift".
pub fn parts(text: &str) -> Vec<String> {
    let (held, key) = split(text);
    let name = |part: &str| known(if part == "Super" { own::SUPER } else { part });
    held.into_iter().chain([key]).filter(|part| !part.is_empty()).map(name).collect()
}

/// All of them in one word, for a sentence.
pub fn written(text: &str) -> String {
    parts(text).join("+")
}

/// Whether only Super, Ctrl, Alt or Shift is held so far.
pub fn is_unfinished(pressed: &Keystroke) -> bool {
    ["", "shift", "control", "ctrl", "alt", "altgr", "platform", "super", "meta", "function", "fn"]
        .contains(&pressed.key.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_for_people() {
        assert_eq!(parts("Super+Shift+B"), [own::SUPER, "Shift", "B"]);
        assert_eq!((parts("Ctrl++"), parts("F7")), (vec!["Ctrl".to_owned(), "+".into()], vec!["F7".into()]));
        assert_eq!(written("Alt+U"), "Alt+U");
        assert_eq!((split("Ctrl++"), split("+"), split("")), ((vec!["Ctrl"], "+"), (vec![], "+"), (vec![], "")));
        assert_eq!(split("Super+"), (vec!["Super"], ""));
    }

    #[test]
    fn the_usual_keys_are_good_ones() {
        for action in Action::ALL {
            let keys = action.of(&Keys::default()).clone();
            assert!(own::is_known(&keys), "{keys}");
        }
    }

    #[test]
    fn pressed_keys_are_written_the_same_way() {
        let pressed = |text: &'static str| Keystroke::parse(text).unwrap();
        assert_eq!(read(&pressed("super-u")), Ok("Super+U".into()));
        assert_eq!(read(&pressed("ctrl-alt-shift-pageup")), Ok("Ctrl+Alt+Shift+PageUp".into()));
        assert_eq!(read(&pressed("f9")), Ok("F9".into()));
        assert!(read(&pressed("u")).is_err() && read(&pressed("shift-u")).is_err());
    }
}
