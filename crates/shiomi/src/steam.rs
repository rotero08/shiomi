//! Games that Steam starts. They have a number, and its links know them by that.
use std::{collections::BTreeMap, io::Write as _, path::PathBuf, time::Duration};

use anyhow::{Context as _, Result};

use crate::system::Socket;

/// What starts a game, as one would type it, and the folder where that is typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub command: String,
    pub folder: Option<PathBuf>,
    /// The program that really started it. It knows more about the game than its command says, but asking takes a moment.
    pub library: Option<Library>,
}

/// A program with a list of games of its own, for example Lutris.
#[derive(Clone, Debug, PartialEq)]
pub struct Library {
    /// How it is called itself.
    pub program: String,
    /// The name of the game in its list, or the short one that its files have.
    pub name: String,
    /// The number of the game that it was told to start. When it was open already, that may have been another one.
    pub number: Option<u64>,
}

/// What a game needs in its environment to find its screen. Empty: it runs on the desktop.
pub type Place = BTreeMap<String, String>;

/// Steam starts its games by itself, also when we ask for it. They only get a screen from us if they ask.
pub fn is_from_steam(command: &str) -> bool {
    command.contains("steam://")
}

pub fn link(number: u64) -> String {
    format!("steam://rungameid/{number}")
}
/// The number in a start command of ours.
pub fn number_of(command: &str) -> Option<u64> {
    let digits = command.split("steam://rungameid/").nth(1)?;
    digits.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}
/// Opens the options of a game in Steam.
pub fn options_of(number: u64) -> String {
    format!("steam://gameproperties/{}", if number > u32::MAX.into() { number >> 32 } else { number })
}

/// Tells a game that asks where it shall run. Without an answer it starts on the desktop.
pub fn answer(mut game: &Socket, place: &Place) -> Result<()> {
    game.set_write_timeout(Some(Duration::from_secs(3)))?;
    game.write_all(&serde_json::to_vec(place)?).context("tell the game where it runs")
}
