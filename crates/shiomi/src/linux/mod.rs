//! What only Linux has. `windows` has the same parts under the same names, and everything else is the same on both.
pub mod about;
pub mod desktop;
pub mod ends;
pub mod keys;
mod keys_kde;
mod keys_x;
pub mod launch;
pub mod over;
pub mod places;
pub mod steam;
pub mod tray;
mod way;
mod x;

/// The line for the start options of a game in Steam, so that it asks us where it shall run.
pub use steam::line as line_for_steam;
pub use way::windows;

/// A second start talks over this to the first one. A file in a private folder is its name.
pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Socket};

/// Only here a game can run on a small screen of its own.
pub const MORE_HELP: &str = "

In the start options of a game in Steam, so that it can run on a small screen of its own:

  shiomi --steam %command%";

/// For somebody who pressed the key over something else.
pub const WHAT_CAN_BE_BIG: &str =
    "Shiomi can enlarge games from Windows and other programs of the X server. Click on the game first.";
/// What the small icon is good for.
pub const STAYS: &str = "Stay in the panel when this window is closed";
/// What is in our programs here.
pub const LICENCES: &str = "CuNNy: GPL-3.0-or-later. ArtCNN, Smithay and FSR 1 by AMD: MIT. GPUI: Apache-2.0. The letters, Sora: OFL-1.1. Lanczos and the small steps are our own. Shiomi itself: GPL-3.0-only.";

/// The icon that a window brings along, not much bigger than so many dots.
pub fn window_icon(window: u32, dots: u32) -> Option<shiocore::Picture> {
    let icon = x::server()?.icon(window, dots);
    icon.inspect_err(|e| log::info!("no icon for the list: {e:#}")).ok()
}

/// For somebody who types our name.
pub fn print(text: &str) {
    println!("{text}");
}

/// An AppImage starts every program under the name "AppRun", and the list of running programs would show that.
pub fn take_name() {
    let _ = std::fs::write("/proc/self/comm", "shiomi");
}

/// Nothing of us is there yet that could show it.
pub fn could_not_start(why: &str) {
    eprintln!("{why}");
}
