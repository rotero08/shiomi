//! Only one Shiomi runs at a time. A second start gives its wish to the first one and ends.
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};

use anyhow::{Context as _, Result};
use gpui::App;
use serde::{Deserialize, Serialize};

use crate::{
    engines,
    keys::Action,
    main_window,
    system::{Listener, Socket},
};

/// What a start is meant for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wanted {
    /// Shows the window.
    #[default]
    Window,
    /// Only works in the background. The desktop does this when the person logs in.
    Hidden,
    /// These four do what the keys do, for desktops where we can't have keys of our own.
    Big,
    Full,
    Bar,
    Picture,
    /// Steam starts the game with this number, and that start waits for an answer: where it shall run (see `steam.rs`).
    Steam(u64),
}

pub const HELP: &str = "Shiomi: makes the games that you play bigger and sharper

  shiomi             opens the window
  shiomi --hidden    waits in the background, for the start with the computer
  shiomi --big       the game in front gets big, or normal again
  shiomi --full      full screen or window
  shiomi --bar       shows or hides the bar
  shiomi --picture   takes a picture";

impl Wanted {
    pub fn of(word: Option<&str>) -> Option<Self> {
        Some(match word {
            None => Self::Window,
            Some("--hidden") => Self::Hidden,
            Some("--big") => Self::Big,
            Some("--full") => Self::Full,
            Some("--bar") => Self::Bar,
            Some("--picture") => Self::Picture,
            Some(_) => return None,
        })
    }

    pub fn act(self, cx: &mut App) {
        match self {
            Self::Window => main_window::to_front(cx),
            Self::Hidden => {}
            Self::Big => Action::Big.act(cx),
            Self::Full => Action::Full.act(cx),
            Self::Bar => Action::Bar.act(cx),
            Self::Picture => Action::Picture.act(cx),
            Self::Steam(_) => {}
        }
    }
}

/// Gives the wish to a Shiomi that is running already. `false` when there is none.
pub fn hand_over(socket: &Path, wanted: Wanted) -> bool {
    let send = || -> Result<()> {
        let mut to = Socket::connect(socket)?;
        to.set_write_timeout(Some(Duration::from_secs(3)))?;
        Ok(to.write_all(&serde_json::to_vec(&wanted)?)?)
    };
    send().is_ok()
}

/// Waits for later starts.
pub fn listen(socket: &Path, cx: &mut App) -> Result<()> {
    // Nobody answered on it, so it is left over from a crash.
    let _ = std::fs::remove_file(socket);
    let listener = Listener::bind(socket).with_context(|| format!("listen on {}", socket.display()))?;
    let (tell, hear) = async_channel::unbounded();
    std::thread::Builder::new().name("other starts".into()).spawn(move || {
        for from in listener.incoming().flatten() {
            let _ = from.set_read_timeout(Some(Duration::from_secs(3)));
            let mut said = Vec::new();
            if (&from).take(1000).read_to_end(&mut said).is_err() {
                continue;
            }
            if let Ok(wanted) = serde_json::from_slice::<Wanted>(&said)
                && tell.send_blocking((wanted, from)).is_err()
            {
                return;
            }
        }
    })?;
    cx.spawn(async move |cx| {
        while let Ok((wanted, from)) = hear.recv().await {
            cx.update(|cx| match wanted {
                Wanted::Steam(number) => engines::for_steam(number, from, cx),
                _ => wanted.act(cx),
            });
        }
    })
    .detach();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_one_hears_the_second() {
        let socket = std::env::temp_dir().join(format!("shiomi-single-{}", std::process::id()));
        assert!(!hand_over(&socket, Wanted::Big));
        let listener = Listener::bind(&socket).unwrap();
        assert!(hand_over(&socket, Wanted::Big));
        let mut said = String::new();
        listener.accept().unwrap().0.read_to_string(&mut said).unwrap();
        std::fs::remove_file(&socket).unwrap();
        assert_eq!(serde_json::from_str::<Wanted>(&said).unwrap(), Wanted::Big);
        assert_eq!(Wanted::of(Some("--big")), Some(Wanted::Big));
        assert_eq!(Wanted::of(Some("--no")), None);
    }
}
