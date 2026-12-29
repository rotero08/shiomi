//! Copy and paste between the game and the desktop. The content never comes to us: one side writes it directly to the
//! other one.
use std::os::fd::OwnedFd;

use smithay::wayland::selection::SelectionTarget;
use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer, receive_to_fd},
        data_source::{CopyPasteSource, DataSourceHandler},
    },
    reexports::client::{
        Connection, QueueHandle,
        globals::GlobalList,
        protocol::{
            wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_data_source::WlDataSource,
            wl_seat::WlSeat, wl_surface::WlSurface,
        },
    },
};

use crate::{say, state::State};

/// All names of plain text, the best one first. Programs do not agree on one.
const TEXT: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "TEXT", "STRING"];
/// So many kinds of one content are passed on, and names up to this length.
const MOST_KINDS: usize = 64;
const LONGEST_NAME: usize = 200;

pub struct Clipboard {
    manager: Option<DataDeviceManagerState>,
    device: Option<DataDevice>,
    /// Stands while the content on the desktop comes from the game.
    own: Option<CopyPasteSource>,
}

impl Clipboard {
    pub fn new(globals: &GlobalList, qh: &QueueHandle<State>) -> Self {
        Self { manager: DataDeviceManagerState::bind(globals, qh).ok(), device: None, own: None }
    }

    pub fn use_seat(&mut self, seat: &WlSeat, qh: &QueueHandle<State>) {
        if self.device.is_none() {
            self.device = self.manager.as_ref().map(|manager| manager.get_data_device(qh, seat));
        }
    }
}

fn is_text(kind: &str) -> bool {
    TEXT.contains(&kind)
}

/// What the game is offered. It knows text under one name only.
fn for_the_game(kinds: &[String]) -> Vec<String> {
    let text = kinds.iter().any(|kind| is_text(kind)).then(|| TEXT[0].to_owned());
    let others = kinds.iter().filter(|kind| !is_text(kind) && kind.contains('/') && kind.len() <= LONGEST_NAME);
    text.into_iter().chain(others.cloned()).take(MOST_KINDS).collect()
}

/// The name that the other program really offers.
fn real_name(kinds: &[String], wanted: &str) -> Option<String> {
    if !is_text(wanted) {
        return kinds.iter().find(|kind| *kind == wanted).cloned();
    }
    TEXT.iter().find(|text| kinds.iter().any(|kind| kind == *text)).map(|text| (*text).to_owned())
}

impl State {
    /// There is something new to paste on the desktop.
    fn desktop_copied(&mut self) {
        let clipboard = &self.own.clipboard;
        // The desktop tells us about our own offer too.
        if clipboard.own.is_some() {
            return;
        }
        let offer = clipboard.device.as_ref().and_then(|device| device.data().selection_offer());
        let kinds = offer.map(|offer| offer.with_mime_types(for_the_game)).filter(|kinds| !kinds.is_empty());
        if let Some(manager) = &mut self.windows.manager
            && let Err(e) = manager.new_selection(SelectionTarget::Clipboard, kinds)
        {
            say!("something to paste: {e}");
        }
    }

    /// The game wants to read what was copied on the desktop.
    pub fn paste(&mut self, kind: &str, to: OwnedFd) {
        let offer = self.own.clipboard.device.as_ref().and_then(|device| device.data().selection_offer());
        let Some(offer) = offer else { return };
        if let Some(name) = offer.with_mime_types(|kinds| real_name(kinds, kind)) {
            receive_to_fd(offer.inner(), name, to);
        }
    }

    /// The player copied something in the game. As on the desktop, only a program in front may do that.
    pub fn game_copied(&mut self, kinds: &[String]) {
        if !self.active || !kinds.iter().any(|kind| is_text(kind)) {
            return;
        }
        let serial = self.own.last_serial;
        let clipboard = &mut self.own.clipboard;
        if let (Some(manager), Some(device)) = (&clipboard.manager, &clipboard.device) {
            let source = manager.create_copy_paste_source(&self.own.qh, TEXT);
            source.set_selection(device, serial);
            clipboard.own = Some(source);
        }
    }

    pub fn game_copy_gone(&mut self) {
        self.own.clipboard.own = None;
    }
}

impl DataDeviceHandler for State {
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        self.desktop_copied();
    }
    // Files that are pulled into the window with the mouse. Not supported, the desktop shows that itself.
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64, _: &WlSurface) {}
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}
    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
}

impl DataOfferHandler for State {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}

impl DataSourceHandler for State {
    /// A program of the desktop wants to read what was copied in the game.
    fn send_request(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: String, to: WritePipe) {
        let handle = self.core.handle.clone();
        if let Some(manager) = &mut self.windows.manager
            && let Err(e) = manager.send_selection(SelectionTarget::Clipboard, TEXT[0].into(), to.into(), handle)
        {
            say!("something copied in the game: {e}");
        }
    }
    /// Something else was copied on the desktop.
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self.own.clipboard.own.as_ref().is_some_and(|own| own.inner() == source) {
            self.own.clipboard.own = None;
        }
    }
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: Option<String>) {}
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(kinds: &[&str]) -> Vec<String> {
        kinds.iter().map(|kind| (*kind).to_owned()).collect()
    }

    #[test]
    fn the_game_gets_text_under_one_name() {
        let all = list(&["TARGETS", "STRING", "text/html", "text/plain"]);
        assert_eq!(for_the_game(&all), ["text/plain;charset=utf-8", "text/html"]);
        assert!(for_the_game(&list(&["SAVE_TARGETS"])).is_empty());
        assert_eq!(for_the_game(&vec!["a/b".to_owned(); 1000]).len(), MOST_KINDS);
    }

    #[test]
    fn the_desktop_is_asked_for_a_name_that_it_offers() {
        let all = list(&["STRING", "text/plain", "image/png"]);
        assert_eq!(real_name(&all, "text/plain;charset=utf-8").as_deref(), Some("text/plain"));
        assert_eq!(real_name(&all, "image/png").as_deref(), Some("image/png"));
        assert_eq!(real_name(&all, "text/html"), None);
        assert_eq!(real_name(&list(&["image/png"]), "text/plain"), None);
    }
}
