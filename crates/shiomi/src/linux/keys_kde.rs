//! KDE keeps keys that work everywhere in a service of its own, and tells us when one is pressed.
use std::{sync::mpsc, thread};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use shiomi_look::t;
use zbus::blocking::{Connection, MessageIterator};

use super::keys::{self, Key};
use crate::{
    kept::Keys,
    keys::{Action, News, Works},
};

const SERVICE: &str = "org.kde.kglobalaccel";
const PLACE: &str = "/kglobalaccel";
const FACE: &str = "org.kde.KGlobalAccel";
/// The key works now, and our own settings decide, not older ones of the desktop.
const NOW: u32 = 2 | 4;

/// KDE knows an action by four texts: our name, the name of the action, and both of them for people.
fn full_name(action: Action) -> Vec<String> {
    [crate::ID, action.id(), "Shiomi", t(action.name())].map(str::to_owned).to_vec()
}

fn ask<B: serde::Serialize + zbus::zvariant::DynamicType>(
    bus: &Connection,
    what: &str,
    body: &B,
) -> Result<zbus::Message> {
    bus.call_method(Some(SERVICE), PLACE, Some(FACE), what, body).with_context(|| what.to_owned())
}

pub fn hear(orders: &mpsc::Receiver<Keys>, say: &Sender<News>) -> Result<()> {
    let bus = Connection::session().context("the desktop's messages")?;
    for action in Action::ALL {
        ask(&bus, "doRegister", &(full_name(action),)).context("this desktop keeps no keys for programs")?;
    }
    let place = ask(&bus, "getComponent", &(crate::ID,))?;
    let place: zbus::zvariant::OwnedObjectPath = place.body().deserialize()?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.kde.kglobalaccel.Component")?
        .member("globalShortcutPressed")?
        .path(place)?
        .build();
    let presses = MessageIterator::for_match_rule(rule, &bus, Some(16)).context("listening for keys")?;
    let pressed = say.clone();
    thread::Builder::new().name("pressed keys".into()).spawn(move || {
        for message in presses.map_while(Result::ok) {
            let Ok((_, id, _)) = message.body().deserialize::<(String, String, i64)>() else { continue };
            let action = Action::ALL.into_iter().find(|action| action.id() == id);
            if action.is_some_and(|action| pressed.send_blocking(News::Pressed(action)).is_err()) {
                return;
            }
        }
    })?;
    let _ = say.send_blocking(News::Works(Works::Always));
    for keys in orders {
        for action in Action::ALL {
            let text = action.of(&keys);
            let wanted: Vec<(Vec<i32>,)> = code(text).map(|code| (vec![code, 0, 0, 0],)).into_iter().collect();
            let answer = ask(&bus, "setShortcutKeys", &(full_name(action), &wanted, NOW))?;
            let got: Vec<(Vec<i32>,)> = answer.body().deserialize().unwrap_or_default();
            if !wanted.is_empty() && !got.iter().any(|(keys,)| keys.first() == wanted[0].0.first()) {
                let by = user_on(&bus, text)?.unwrap_or_else(keys::others);
                let _ = say.send_blocking(News::Taken(action, by));
            }
        }
    }
    for action in Action::ALL {
        ask(&bus, "setInactive", &(full_name(action),))?;
    }
    Ok(())
}

/// One entry in KDE's list: names of the action, of its program and of its group, and its keys.
type Entry = (String, String, String, String, String, String, Vec<i32>, Vec<i32>);

/// Who uses this key already, in words for people.
pub fn user_of(text: &str) -> Result<Option<String>> {
    user_on(&Connection::session()?, text)
}
fn user_on(bus: &Connection, text: &str) -> Result<Option<String>> {
    let Some(code) = code(text) else { return Ok(None) };
    let question = ((vec![code, 0, 0, 0],), (0i32,));
    let answer = ask(bus, "globalShortcutsByKey", &question)?;
    let all: Vec<Entry> = answer.body().deserialize()?;
    let other = all.into_iter().find(|entry| entry.2 != crate::ID);
    Ok(other.map(|(_, action, _, program, ..)| format!("{program}: {action}")))
}

/// "Super+U" as the number that KDE uses.
fn code(text: &str) -> Option<i32> {
    let read = keys::read(text)?;
    let held = read.held.iter().map(|part| match *part {
        "Alt" => 0x0800_0000,
        "Ctrl" => 0x0400_0000,
        "Shift" => 0x0200_0000,
        _ => 0x1000_0000,
    });
    let key = match read.key {
        Key::Sign(sign) => sign.to_ascii_uppercase() as i32,
        Key::F(number) => 0x0100_002f + i32::from(number),
        Key::Named(named) => named.1,
    };
    Some(held.fold(key, |code, held| code | held))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_the_numbers_of_kde() {
        assert_eq!(code("Super+U"), Some(0x1000_0055));
        assert_eq!(code("Super+Shift+B"), Some(0x1200_0042));
        assert_eq!(code("Ctrl+Alt+F12"), Some(0x0D00_003B));
        assert_eq!(code("Alt+PageUp"), Some(0x0900_0016));
        assert_eq!(code("Ctrl++"), Some(0x0400_002B));
        assert_eq!(code("Super+"), None);
    }
}
