//! Where Shiomi keeps its things.
use std::{fs, path::PathBuf};

use anyhow::{Context, Result};

use crate::system::places;

#[derive(Clone, Debug)]
pub struct Paths {
    /// Settings, games and filters.
    pub config: PathBuf,
    /// Pictures of the games for the lists, measured times, and the log.
    pub data: PathBuf,
    /// Sockets and small files that nobody needs after the computer was off. Only this person may look into it.
    pub run: PathBuf,
    /// The person's own folder.
    pub home: PathBuf,
}

impl Paths {
    pub fn create(&self) -> Result<()> {
        for folder in [&self.config, &self.data, &self.pictures()] {
            fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
        }
        places::private(&self.run)
    }

    pub fn kept(&self) -> PathBuf {
        self.config.join("shiomi.json")
    }
    pub fn times(&self) -> PathBuf {
        self.data.join("times.json")
    }
    pub fn log(&self) -> PathBuf {
        self.data.join("shiomi.log")
    }
    pub fn socket(&self) -> PathBuf {
        self.run.join("socket")
    }
    pub fn pictures(&self) -> PathBuf {
        self.data.join("pictures")
    }
    /// One picture of a game, for the lists.
    pub fn picture(&self, game: u64, which: Which) -> PathBuf {
        let name = match which {
            Which::First => "first",
            Which::Newest => "newest",
        };
        self.pictures().join(format!("{game}-{name}.png"))
    }

    /// The game's own icon.
    pub fn icon(&self, game: u64) -> PathBuf {
        self.pictures().join(format!("{game}-icon.png"))
    }

    /// Where the pictures go that the person takes, if they choose nothing else.
    pub fn taken(&self) -> PathBuf {
        places::pictures(&self.home).unwrap_or_else(|| self.home.join("Pictures")).join("Shiomi")
    }
}

/// The two pictures that are kept of each game: usually the title, and how it looked the last time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Which {
    First,
    #[default]
    Newest,
}

/// A name that is good for a file on every system.
pub fn file_name(text: &str) -> String {
    let good = |c: char| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c };
    let clean: String = text.chars().map(good).take(90).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches('.').trim();
    if clean.is_empty() { "game".into() } else { clean.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_games_become_names_of_files() {
        assert_eq!(file_name("Fate/stay night: \"HF\"?"), "Fate stay night HF");
        assert_eq!(file_name("ネコぱら vol.1"), "ネコぱら vol.1");
        assert_eq!(file_name(" ../.. "), "game");
        assert_eq!(file_name("\n"), "game");
    }
}
