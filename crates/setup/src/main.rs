//! The download for Windows. One double click puts Shiomi into the person's own part of the disk, where nobody has to be
//! asked for permission, writes it into the start menu, and opens it.
//!
//! All files hang packed at the end of this program (`packaging/windows/setup.py`). Without them it is the one that takes
//! Shiomi away again: it lies beside Shiomi as `remove.exe`, and Windows' settings start it.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg_attr(not(windows), allow(dead_code))]
mod pack;
#[cfg(windows)]
mod place;
#[cfg(windows)]
mod windows_list;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    place::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This one is only for Windows.");
}
