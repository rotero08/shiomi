//! Everything that is only for Windows.
mod above;
mod below;
mod border;
mod boxes;
mod broken;
mod capture;
mod cards;
mod clock;
mod corners;
mod door;
mod ear;
mod family;
mod graphics;
mod grown;
mod keys;
mod layout;
mod listener;
mod mouse;
mod pointer;
mod post;
mod screens;
mod seen;
mod signs;
mod steps;
mod surface;
mod taskbar;
mod turning;
mod typing;
mod watch;
mod windows;

use std::path::Path;

use anyhow::{Context, Result, bail};
use shiocore::{Options, talk};
use shiocore_engine::say;
use shiocore_filters::{Filters, check, picture};

const HELP: &str = "shiocore-windows: makes the picture of a game bigger and sharper while it is played

  shiocore-windows above FOLDER       for programs: reads FOLDER/start.json and listens on FOLDER/socket
  shiocore-windows windows            lists the windows that can be made bigger
  shiocore-windows front              tells which of them is in front, until its input ends
  shiocore-windows picture IN.ppm OUT.ppm WIDTHxHEIGHT [FILTER as JSON] [SHARPNESS]    enlarges one saved picture
  shiocore-windows check               tries every filter on this computer, without a window

For the library: cards, measure [CARD], enlarge";

pub fn main() -> Result<()> {
    shiocore_engine::since();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |n: usize| args.get(n).map(String::as_str);
    match word(0) {
        Some("above") => work(word(1)),
        Some("windows") => {
            println!("{}", serde_json::to_string(&windows::all())?);
            Ok(())
        }
        Some("front") => windows::watch(),
        Some("check") => check::all(filters(None)?),
        Some("picture") => picture::one(filters(None)?, &args[1..]),
        Some("cards") => {
            println!("{}", serde_json::to_string(&cards::all()?)?);
            Ok(())
        }
        Some("measure") => check::measure(filters(word(1))?),
        Some("enlarge") => picture::enlarge(filters(None)?, &args[1..]),
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

/// The library reads the reason from the log, so it has to stand there in this form.
fn work(folder: Option<&str>) -> Result<()> {
    broken::end_at_once();
    let folder = Path::new(folder.context("needed: the folder")?);
    let result = read_options(folder).and_then(above::run);
    if let Err(e) = &result {
        say!("cannot work: {e:#}");
    }
    // At once, without waiting for the thread that loads filters. Nothing of ours is open any more.
    std::process::exit(if result.is_ok() { 0 } else { 1 })
}

fn read_options(folder: &Path) -> Result<Options> {
    let text = std::fs::read(folder.join(talk::START)).context("the start file")?;
    let options: Options = serde_json::from_slice(&text).context("the start file")?;
    Ok(Options { folder: folder.to_owned(), ..options })
}

/// For work without a window. None: the card that games get.
fn filters(card: Option<&str>) -> Result<Filters> {
    Ok(Filters::new(graphics::gpu(card)?))
}
