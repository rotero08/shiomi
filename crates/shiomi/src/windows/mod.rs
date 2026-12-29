//! What only Windows has. `linux` has the same parts under the same names, and everything else is the same on both.
pub mod about;
pub mod desktop;
pub mod ends;
pub mod keys;
pub mod launch;
pub mod over;
pub mod places;
mod sums;
pub mod tray;
pub mod update;
mod web;

use std::{
    fs::File,
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use shiocore::PROGRAM;
use shiomi_look::{Language, set_language, tf};
use windows::{
    Win32::{
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
    core::{HSTRING, w},
};

/// A second start talks over this to the first one. A file in a private folder is its name.
pub use uds_windows::{UnixListener as Listener, UnixStream as Socket};

pub const MORE_HELP: &str = "";
/// For somebody who pressed the key over something else.
pub const WHAT_CAN_BE_BIG: &str =
    "Click on the game first. The desktop and the windows of Windows itself stay as they are.";
/// What the small icon is good for.
pub const STAYS: &str = "Stay beside the clock when this window is closed";
/// What is in our programs here.
pub const LICENCES: &str = "CuNNy: GPL-3.0-or-later. ArtCNN and FSR 1 by AMD: MIT. GPUI: Apache-2.0. The letters, Sora: OFL-1.1. Lanczos and the small steps are our own. Shiomi itself: GPL-3.0-only.";

/// Here every game runs on the desktop, so Steam needs no line from us.
pub fn line_for_steam() -> Option<String> {
    None
}

/// Every game here is a program with its icon inside.
pub fn window_icon(_: u32, _: u32) -> Option<shiocore::Picture> {
    None
}

/// For somebody who types our name. A program with windows has to ask for the place where that was typed.
pub fn print(text: &str) {
    _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    println!("{text}");
}

/// Somebody who starts us right out of the packed file gets only this one program out of it, and no game could ever get
/// big.
pub fn all_there() -> Result<()> {
    let own = std::env::current_exe().context("our own program")?;
    if own.with_file_name(PROGRAM).is_file() {
        return Ok(());
    }
    // Nobody was asked for a language yet.
    set_language(Language::default());
    bail!(tf(
        "the file {} is missing. Install Shiomi again, or unpack the whole folder and start it from there.",
        &[&PROGRAM]
    ))
}

/// An old version that starts the new one keeps its turn meanwhile, and tells it so with this word.
const TAKES_OVER: &str = "SHIOMI_TAKES_OVER";

/// Two quick clicks are two starts. The second one waits here until the first one can be talked to: this turn ends when
/// the file is dropped.
pub fn my_turn(run: &Path) -> Option<File> {
    if std::env::var_os(TAKES_OVER).is_some() {
        // SAFETY: this is the very beginning, nothing else of us runs yet. The games that we start shall not get it.
        unsafe { std::env::remove_var(TAKES_OVER) };
        return None;
    }
    let turn = File::create(run.join("start.lock")).ok()?;
    let begun = Instant::now();
    while turn.try_lock().is_err() {
        // Longer than a new version may need. Whoever still has the turn then hangs.
        if begun.elapsed() > Duration::from_secs(80) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Some(turn)
}

/// Nothing of us is there yet that could show it.
pub fn could_not_start(why: &str) {
    _ = unsafe { MessageBoxW(None, &HSTRING::from(why), w!("Shiomi"), MB_OK | MB_ICONERROR) };
}
