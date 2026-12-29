//! ShioCore: makes the picture of a game bigger and sharper while it is played, in full screen and in a window. This
//! library is the part that a program uses. It starts the engine (its own process), tells it what the player wants and
//! hears what happens.
//!
//! ```no_run
//! # fn main() -> anyhow::Result<()> {
//! use shiocore::{Engine, Options, Wish};
//! let options = Options { folder: "/run/user/1000/my-game".into(), class: "my-game".into(), ..Options::default() };
//! let (engine, events) = Engine::start(&options)?;
//! std::process::Command::new("the-game").envs(engine.environment()).spawn()?;
//! engine.wish(&Wish { on: true, ..Wish::default() })?;
//! for event in events {
//!     println!("{event:?}");
//! }
//! # Ok(())
//! # }
//! ```
//!
//! What is different between Linux and Windows stands in `system`, and nowhere else.
mod engine;
pub mod find;
mod jobs;
pub mod programs;
pub mod sizes;
pub mod stretch;
mod system;
pub mod talk;
pub mod wish;

pub use engine::{Engine, Picture, led_back};
pub use jobs::{Card, Front, Measured, cards, enlarge, front, measure, windows};
pub use sizes::Rect;
pub use system::{OWN_SCREEN, PROGRAM, has_own_screens};
pub use talk::{Event, Keys, Monitor, OpenWindow, Options, Order, Speed, View};
pub use wish::{
    Colours, Edges, Fill, Filter, Fit, Model, Mouse, Place, Pointer, PointerSize, Side, Step, WindowSize, Wish,
};
