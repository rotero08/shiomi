//! What is different between the systems: the engine's program, how it is started, and the socket to talk to it.
use std::process::Command;

/// The same lines go over the same kind of socket: a file in a private folder is its name. Windows has it since 2018,
/// but Rust's own words for it are not ready there.
#[cfg(unix)]
pub use std::os::unix::net::UnixStream as Socket;
#[cfg(windows)]
pub use uds_windows::UnixStream as Socket;

/// The engine's end of it. Here only the tests need one.
#[cfg(all(test, unix))]
pub use std::os::unix::net::UnixListener as Listener;
#[cfg(all(test, windows))]
pub use uds_windows::UnixListener as Listener;

/// Name of the engine's program.
#[cfg(unix)]
pub const PROGRAM: &str = "shiocore-screen";
#[cfg(windows)]
pub const PROGRAM: &str = "shiocore-windows.exe";

/// A game can run on a small screen inside our program. Windows has nothing like that, so there the picture always lies
/// over a window that is open already.
pub const OWN_SCREEN: bool = cfg!(unix);

/// Whether that is possible right now. That screen is a window, and it needs a desktop with Wayland.
pub fn has_own_screens() -> bool {
    OWN_SCREEN && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// Mesa, the software for AMD and Intel cards on Linux, lets a program name a card. But for a window on a Wayland desktop
/// it only listens to this setting. All others listen to what the program names.
pub fn card_setting(card: Option<&str>) -> Option<(&'static str, &str)> {
    card.filter(|_| cfg!(unix)).map(|card| ("DRI_PRIME", card))
}

/// For the engine: it goes on when the program that started it ends.
#[cfg(unix)]
pub fn apart(command: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    // Its own group, so that Ctrl+C in the terminal of the app does not end the game.
    command.process_group(0)
}
#[cfg(windows)]
pub fn apart(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    const NEW_GROUP: u32 = 0x0200;
    command.creation_flags(NO_WINDOW | NEW_GROUP)
}

/// For a small job of the engine's program.
#[cfg(unix)]
pub fn quietly(command: &mut Command) -> &mut Command {
    command
}
#[cfg(windows)]
pub fn quietly(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(NO_WINDOW)
}

/// Otherwise Windows opens a black window for the text of the program.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;
