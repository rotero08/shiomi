//! The keyboard goes to one window of the game. The X focus is set directly, never through "nobody", because Wine
//! switches its own active window at the same moment and would end up without one.
use std::{borrow::Cow, sync::mpsc, thread};

use anyhow::{Context, Result};
use smithay::{
    backend::input::KeyState,
    input::{
        Seat,
        keyboard::{KeyboardTarget, KeysymHandle, ModifiersState},
    },
    reexports::{
        calloop::channel::Sender,
        wayland_server::protocol::wl_surface::WlSurface,
        x11rb::{
            connection::Connection,
            protocol::{
                res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
                xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, InputFocus},
            },
            rust_connection::RustConnection,
        },
    },
    utils::{IsAlive, Serial},
    wayland::seat::WaylandFocus,
    xwayland::{X11Surface, xwm::WmInputModel},
};

use crate::state::State;

/// Our own line to the X server of the game, beside the one of the window manager. Only for requests without an answer.
pub struct Line {
    conn: RustConnection,
    protocols: u32,
    take: u32,
}

impl Line {
    fn new(display: &str) -> Result<Self> {
        let (conn, _) = RustConnection::connect(Some(display))?;
        let protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        let take = conn.intern_atom(false, b"WM_TAKE_FOCUS")?.reply()?.atom;
        Ok(Self { conn, protocols, take })
    }

    /// 0: nobody gets the keyboard. `knows`: the window understands the message about it.
    pub fn focus(&self, window: u32, knows: bool) {
        let _ = self.conn.set_input_focus(InputFocus::NONE, window, 0u32);
        // Wine only believes this message, a changed focus alone is not enough for it. But a small program of Linux
        // that does not know it may take it for "close", because that comes in the same way.
        if knows {
            let take = ClientMessageEvent::new(32, window, self.protocols, [self.take, 0, 0, 0, 0]);
            let _ = self.conn.send_event(false, window, EventMask::NO_EVENT, take);
        }
        let _ = self.conn.flush();
        // Only errors about windows that are gone already. They must not pile up.
        while let Ok(Some(_)) = self.conn.poll_for_event() {}
    }
}

/// Questions to the X server whose answers take a moment. They run on their own thread, because the X server waits for
/// our main thread now and then.
pub enum Ask {
    Icon(u32),
    /// Which programs still use the game's screen?
    Programs,
}

pub enum Answer {
    /// Our line stands. With it comes what a game needs in its environment for typing Japanese.
    Line(Box<Line>, Option<(String, String)>),
    /// Square pictures as RGBA with their size.
    Icon(u32, Vec<(u32, Vec<u8>)>),
    Programs(Vec<u32>),
}

pub fn ask_thread(display: String, answers: Sender<Answer>) -> Result<mpsc::Sender<Ask>> {
    let (ask, asked) = mpsc::channel();
    thread::Builder::new().name("questions to X".into()).spawn(move || {
        if let Err(e) = answer(&display, &asked, &answers) {
            crate::say!("questions to X: {e:#}");
        }
    })?;
    Ok(ask)
}

fn answer(display: &str, asked: &mpsc::Receiver<Ask>, answers: &Sender<Answer>) -> Result<()> {
    // The program for typing is invited first, so that it is there before the game looks for it.
    let typing = crate::typing::invite(display);
    answers.send(Answer::Line(Box::new(Line::new(display)?), typing)).ok().context("the program ends")?;
    let (conn, _) = RustConnection::connect(Some(display))?;
    let icon = conn.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
    while let Ok(question) = asked.recv() {
        let answer = match question {
            // A window can be gone at any time, that is not a fault.
            Ask::Icon(window) => Answer::Icon(window, read_icon(&conn, window, icon).unwrap_or_default()),
            Ask::Programs => Answer::Programs(programs(&conn)?),
        };
        if answers.send(answer).is_err() {
            break;
        }
    }
    Ok(())
}

fn read_icon(conn: &RustConnection, window: u32, icon: u32) -> Result<Vec<(u32, Vec<u8>)>> {
    // Four sizes up to 256 dots are enough, everything behind that is not read.
    let reply = conn.get_property(false, window, icon, AtomEnum::CARDINAL, 0, 4 * 256 * 256)?.reply()?;
    Ok(icons(&reply.value32().context("no icon")?.collect::<Vec<_>>()))
}

/// The list of icons as X keeps it: width, height, then the dots as ARGB, and the next one. Only square ones are used.
fn icons(mut numbers: &[u32]) -> Vec<(u32, Vec<u8>)> {
    let mut all: Vec<(u32, Vec<u8>)> = Vec::new();
    while let [w, h, rest @ ..] = numbers {
        let (w, h) = (*w as usize, *h as usize);
        if w == 0 || h == 0 || w > 1024 || h > 1024 || rest.len() < w * h {
            break;
        }
        let (dots, next) = rest.split_at(w * h);
        numbers = next;
        if w == h && w <= 256 && !all.iter().any(|(side, _)| *side == w as u32) {
            let rgba = dots.iter().flat_map(|dot| {
                let [a, r, g, b] = dot.to_be_bytes();
                [r, g, b, a]
            });
            all.push((w as u32, rgba.collect()));
        }
    }
    all
}

/// The process numbers of all programs that are connected, 0 for those that cannot be known.
fn programs(conn: &RustConnection) -> Result<Vec<u32>> {
    let clients = conn.res_query_clients()?.reply()?.clients;
    let mut all = Vec::new();
    for client in clients {
        let spec = ClientIdSpec { client: client.resource_base, mask: ClientIdMask::LOCAL_CLIENT_PID };
        let ids = conn.res_query_client_ids(&[spec])?.reply();
        let pid = ids.ok().and_then(|ids| ids.ids.first().and_then(|id| id.value.first().copied()));
        all.push(pid.unwrap_or(0));
    }
    Ok(all)
}

/// The window that gets the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub struct Focus(pub X11Surface);

impl IsAlive for Focus {
    fn alive(&self) -> bool {
        self.0.alive()
    }
}
impl WaylandFocus for Focus {
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        self.0.wl_surface().map(Cow::Owned)
    }
}
impl KeyboardTarget<State> for Focus {
    fn enter(&self, seat: &Seat<State>, state: &mut State, keys: Vec<KeysymHandle<'_>>, serial: Serial) {
        if let Some(line) = &state.windows.line {
            let knows = matches!(self.0.input_model(), WmInputModel::LocallyActive | WmInputModel::GloballyActive);
            line.focus(self.0.window_id(), knows);
        }
        if let Some(surface) = self.0.wl_surface() {
            KeyboardTarget::enter(&surface, seat, state, keys, serial);
        }
    }
    fn leave(&self, seat: &Seat<State>, state: &mut State, serial: Serial) {
        if let Some(surface) = self.0.wl_surface() {
            KeyboardTarget::leave(&surface, seat, state, serial);
        }
    }
    fn key(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        key: KeysymHandle<'_>,
        on: KeyState,
        serial: Serial,
        time: u32,
    ) {
        if let Some(surface) = self.0.wl_surface() {
            KeyboardTarget::key(&surface, seat, state, key, on, serial, time);
        }
    }
    fn modifiers(&self, seat: &Seat<State>, state: &mut State, modifiers: ModifiersState, serial: Serial) {
        if let Some(surface) = self.0.wl_surface() {
            KeyboardTarget::modifiers(&surface, seat, state, modifiers, serial);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_read_and_broken_ones_are_not() {
        let mut list = vec![1, 1, 0x80112233, 2, 1, 5, 6, 2, 2];
        list.extend([0xff000001; 4]);
        let all = icons(&list);
        assert_eq!(all.len(), 2, "the one that is not square is left out");
        assert_eq!(all[0], (1, vec![0x11, 0x22, 0x33, 0x80]));
        assert_eq!(all[1].0, 2);
        assert!(icons(&[4, 4, 1, 2, 3]).is_empty());
        assert!(icons(&[u32::MAX, u32::MAX, 1]).is_empty());
        assert!(icons(&[]).is_empty() && icons(&[7]).is_empty());
    }
}
