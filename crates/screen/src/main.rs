//! ShioCore's program for Linux. It gives a game its own small screen (a Wayland server with its own Xwayland) and
//! shows that screen big in one ordinary window. Or it lies over a game that already runs on the desktop.
mod above;
mod beat;
mod cards;
mod clipboard;
mod draw;
mod ear;
mod eye;
mod focus;
mod game;
mod graphics;
mod host;
mod keys;
mod mouse;
mod notes;
mod own;
mod pointer;
mod signals;
mod size;
mod state;
mod typing;
mod windows;

use std::path::Path;

use anyhow::{Context, Result, bail};
use shiocore::{Options, talk};
pub(crate) use shiocore_engine::{chatty, say};
use shiocore_filters::{Filters, check, picture};

const HELP: &str = "shiocore-screen: makes the picture of a game bigger and sharper while it is played

  shiocore-screen inside FOLDER       for programs: reads FOLDER/start.json and listens on FOLDER/socket
  shiocore-screen above FOLDER        the same, but over a window that is open already
  shiocore-screen windows             lists the windows for that
  shiocore-screen front               tells which of them is in front, until its input ends
  shiocore-screen picture IN.ppm OUT.ppm WIDTHxHEIGHT [FILTER as JSON] [SHARPNESS]    enlarges one saved picture
  shiocore-screen check               tries every filter on this computer, without a window

For the library: cards, measure [CARD], enlarge. For itself: tidy";

/// Bigger pieces of memory than this go back to the system as soon as nobody needs them, and leave no hole in ours.
/// NVIDIA's driver has a list that gets longer with every picture (see `notes.rs`). Each time it moved to a bigger
/// place, the old one stayed behind: 20 MB and more in an hour of film.
const BIG_PIECE: i32 = 128 * 1024;

fn main() -> Result<()> {
    shiocore_engine::since();
    #[cfg(target_env = "gnu")]
    // SAFETY: it changes one number of the C library, before anybody else works with memory.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, BIG_PIECE)
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |n: usize| args.get(n).map(String::as_str);
    match word(0) {
        Some("inside") => work(word(1), state::run),
        Some("above") => work(word(1), above::run),
        Some("windows") => {
            println!("{}", serde_json::to_string(&above::list()?)?);
            Ok(())
        }
        Some("front") => above::watch(),
        Some(above::HELPER) => above::tidy(word(1).unwrap_or_default()),
        Some("check") => on_card(None, check::all),
        Some("picture") => on_card(None, |filters| picture::one(filters, &args[1..])),
        Some("cards") => {
            println!("{}", serde_json::to_string(&cards::all()?)?);
            Ok(())
        }
        Some("measure") => on_card(word(1), check::measure),
        Some("enlarge") => on_card(None, |filters| picture::enlarge(filters, &args[1..])),
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

/// For work without a window. None: the card that games get.
fn on_card(card: Option<&str>, work: impl FnOnce(Filters) -> Result<()>) -> Result<()> {
    let context = graphics::for_work(card)?;
    work(graphics::filters(&context)?)
}

/// The library reads the reason from the log, so it has to stand there in this form.
fn work(folder: Option<&str>, way: fn(Options) -> Result<()>) -> Result<()> {
    let folder = Path::new(folder.context("needed: the folder")?);
    let result = read_options(folder).and_then(way);
    if let Err(e) = &result {
        say!("cannot work: {e:#}");
    }
    leave(result.is_ok())
}

/// Ends at once, without the last tidying of the graphics driver. That is not safe while the thread that loads filters
/// still uses the driver: once the engine crashed there, after all its work was done.
fn leave(well: bool) -> ! {
    // SAFETY: nothing of ours is open any more. The rest of it, for example memory, the system takes back by itself.
    unsafe { libc::_exit(if well { 0 } else { 1 }) }
}

fn read_options(folder: &Path) -> Result<Options> {
    let text = std::fs::read(folder.join(talk::START)).context("the start file")?;
    let options: Options = serde_json::from_slice(&text).context("the start file")?;
    Ok(Options { folder: folder.to_owned(), ..options })
}
