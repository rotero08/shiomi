//! ShioCore's program for Windows. It lies over a game that runs already and shows its picture bigger.
#[cfg(windows)]
mod engine;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    engine::main()
}

/// The whole folder can be built on Linux too, so something has to stand here.
#[cfg(not(windows))]
fn main() {
    eprintln!("This program is for Windows. On Linux it is shiocore-screen.");
}
