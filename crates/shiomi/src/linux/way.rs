//! A Linux desktop can show our windows in two ways. Where it is a Wayland one and lets programs draw above everything,
//! the bar over a game is such a layer. GNOME does not let us, and older desktops have no Wayland at all. There all our
//! windows are windows of the X server, where one can always lie over the others.
use std::{env, sync::OnceLock};

use anyhow::Result;
use gpui::{GraphicalEnvironment, WindowingRequest};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::{Event, WlRegistry},
};

/// The engine knows it too, see its `desk.rs`: take the second way although there is a first one.
const AS_WINDOW: &str = "SHIOCORE_AS_WINDOW";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Layers,
    X,
}

pub fn ours() -> Way {
    static WAY: OnceLock<Way> = OnceLock::new();
    *WAY.get_or_init(|| {
        let layers = env::var_os(AS_WINDOW).is_none() && has_layers().unwrap_or(false);
        // Without an X server there is only one way left.
        if layers || !has_x() { Way::Layers } else { Way::X }
    })
}

/// How GPUI shall show our windows.
pub fn windows() -> WindowingRequest {
    let all = GraphicalEnvironment::detect();
    WindowingRequest::Windowed(match ours() {
        Way::Layers => all,
        Way::X => GraphicalEnvironment { wayland_display: None, ..all },
    })
}

fn is_set(name: &str) -> bool {
    env::var_os(name).is_some_and(|value| !value.is_empty())
}
pub fn has_x() -> bool {
    is_set("DISPLAY")
}
/// Then the X server only hears the keyboard while one of its own windows is in front.
pub fn has_wayland() -> bool {
    is_set("WAYLAND_DISPLAY")
}

fn has_layers() -> Result<bool> {
    let (all, _) = registry_queue_init::<Nothing>(&Connection::connect_to_env()?)?;
    Ok(all.contents().with_list(|all| all.iter().any(|one| one.interface == "zwlr_layer_shell_v1")))
}

/// We only want to see the list.
struct Nothing;

impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(_: &mut Self, _: &WlRegistry, _: Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
