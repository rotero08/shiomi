//! Steam starts its games by itself. With one line in the start options of a game it asks us first (`LINE`), and puts
//! its own command where `%command%` stands. Our program then asks the running Shiomi where the game shall run, tells
//! the game, and becomes that command. Whatever goes wrong, the game starts as always.
use std::{
    env,
    ffi::OsString,
    io::{ErrorKind, Read as _, Write as _},
    net::Shutdown,
    os::unix::{net::UnixStream, process::CommandExt as _},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, ensure};

use crate::{
    kept::{Kept, OwnScreen},
    single::Wanted,
    steam::{Place, number_of},
};

/// The word that Steam's line begins with, after the name of our program.
pub const WORD: &str = "--steam";
/// The engine has to start before Shiomi can answer.
const ANSWER: Duration = Duration::from_secs(15);
/// A Shiomi that was not running yet needs so long to listen, at most.
const BEGIN: Duration = Duration::from_secs(10);
/// Programs that the person added to Steam have numbers from this one on. Steam's links want them in a longer form.
const ADDED: u64 = 1 << 31;

/// The line for the start options of a game in Steam.
pub fn line() -> Option<String> {
    Some(format!("{} {WORD} %command%", super::launch::own_command()))
}

/// The number of a game in Steam's own command for it. Its links know the game by the same one.
pub fn number_in(words: &[impl AsRef<str>]) -> Option<u64> {
    let mut words = words.iter().map(AsRef::as_ref).skip_while(|word| *word != "SteamLaunch");
    let number: u64 = words.find_map(|word| word.strip_prefix("AppId="))?.parse().ok()?;
    Some(if number >= ADDED && number <= u32::MAX.into() { number << 32 | 1 << 25 } else { number })
}

/// Becomes the game. This only comes back if that was not possible.
pub fn become_game(words: &[OsString]) -> Result<()> {
    let (program, rest) = words.split_first().context("this belongs into the start options of a game in Steam")?;
    let mut place = place_for(words).unwrap_or_else(|e| {
        eprintln!("Shiomi: the game starts on the desktop. {e:#}");
        Place::new()
    });
    // The start options may send this game to Wayland, and the engine does not know that.
    if !place.is_empty() {
        place.extend(shiocore::led_back(|name| env::var_os(name).is_some()));
    }
    let mut game = Command::new(program);
    for name in super::launch::OF_OUR_IMAGE {
        game.env_remove(name);
    }
    let error = game.args(rest).envs(place).exec();
    Err(error).with_context(|| format!("{} could not be started", program.display()))
}

fn place_for(words: &[OsString]) -> Result<Place> {
    let words: Vec<_> = words.iter().map(|word| word.to_string_lossy()).collect();
    let (number, paths) = (number_in(&words).context("Steam did not say which game this is")?, super::places::ours()?);
    if !paths.kept().exists() || !wants_own_screen(&Kept::read(&paths.kept())?, number) {
        return Ok(Place::new());
    }
    let mut until = None;
    loop {
        match UnixStream::connect(paths.socket()) {
            Ok(to) => return ask(to, number),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {}
            Err(e) => return Err(e).context("Shiomi does not answer"),
        }
        match until {
            Some(until) => ensure!(Instant::now() < until, "Shiomi did not start"),
            None => {
                begin_shiomi()?;
                until = Some(Instant::now() + BEGIN);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn wants_own_screen(kept: &Kept, number: u64) -> bool {
    let game = kept.games.iter().find(|game| number_of(&game.command) == Some(number));
    game.is_some_and(|game| game.options.screen != OwnScreen::Desktop)
}

fn ask(mut shiomi: UnixStream, number: u64) -> Result<Place> {
    shiomi.write_all(&serde_json::to_vec(&Wanted::Steam(number))?)?;
    shiomi.shutdown(Shutdown::Write)?;
    shiomi.set_read_timeout(Some(ANSWER))?;
    let mut said = Vec::new();
    shiomi.take(1 << 20).read_to_end(&mut said).context("Shiomi took too long")?;
    serde_json::from_slice(&said).map_err(|_| anyhow!("Shiomi could not make a screen for it"))
}
/// Starts Shiomi in the background. It must not become a part of the game: Steam would believe that the game still
/// runs, and end it together with the game. So a shell starts it and is gone before Steam's own helper begins to count.
fn begin_shiomi() -> Result<()> {
    let mut shell = Command::new("sh");
    shell.args(["-c", "\"$0\" --hidden &"]).arg(super::places::program()?).process_group(0);
    shell.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    shell.env_clear().envs(env::vars_os().filter(|(name, _)| is_of_the_desktop(&name.to_string_lossy())));
    // Steam puts its own old programs before the others, and keeps the true list here.
    if let Some(folders) = env::var_os("SYSTEM_PATH") {
        shell.env("PATH", folders);
    }
    ensure!(shell.status().context("start Shiomi")?.success(), "Shiomi could not be started");
    Ok(())
}
/// Everything else is meant for this one game, and Shiomi would give it to other games later.
fn is_of_the_desktop(name: &str) -> bool {
    let whole = ["HOME", "USER", "LOGNAME", "SHELL", "PATH", "TZ", "DISPLAY", "XAUTHORITY", "XMODIFIERS"];
    let start = [
        "LANG", "LC_", "XDG_", "DBUS_", "WAYLAND_", "DESKTOP_", "KDE_", "QT_", "GTK_", "XCURSOR_", "GBM_", "__EGL_",
        "__GLX_",
    ];
    whole.contains(&name) || start.iter().any(|start| name.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kept::Game, steam::*};

    #[test]
    fn the_number_is_found_in_the_command() {
        let words =
            ["/s/steam-launch-wrapper", "--", "/s/reaper", "SteamLaunch", "AppId=333600", "--", "/p/proton", "run"];
        assert_eq!(number_in(&words), Some(333600));
        assert_eq!(number_in(&["./game", "AppId=5"]), None, "not from Steam");
        // A program that the person added.
        let added = number_in(&["reaper", "SteamLaunch", "AppId=3456789012"]).unwrap();
        assert_eq!((added >> 32, added & 0xffff_ffff), (3456789012, 0x0200_0000));
        assert_eq!(options_of(added), "steam://gameproperties/3456789012");
        assert_eq!(options_of(333600), "steam://gameproperties/333600");
        assert_eq!(number_of(&format!("xdg-open {}", link(added))), Some(added));
        assert_eq!(number_of("umu-run a.exe"), None);
    }

    #[test]
    fn only_games_with_a_screen_of_their_own_ask() {
        let mut kept = Kept::default();
        kept.games.push(Game { command: "xdg-open steam://rungameid/7".into(), ..Game::default() });
        assert!(!wants_own_screen(&kept, 7));
        kept.games[0].options.screen = OwnScreen::Found;
        assert!(wants_own_screen(&kept, 7) && !wants_own_screen(&kept, 77));
    }

    #[test]
    fn an_answer_comes_back() {
        let place = Place::from([("DISPLAY".into(), ":9".into())]);
        let (game, shiomi) = UnixStream::pair().unwrap();
        let asking = std::thread::spawn(move || ask(game, 7));
        let mut said = String::new();
        (&shiomi).read_to_string(&mut said).unwrap();
        assert_eq!(serde_json::from_str::<Wanted>(&said).unwrap(), Wanted::Steam(7));
        answer(&shiomi, &place).unwrap();
        drop(shiomi);
        assert_eq!(asking.join().unwrap().unwrap(), place);
        let (game, shiomi) = UnixStream::pair().unwrap();
        drop(shiomi);
        assert!(ask(game, 7).is_err(), "nobody there: it starts on the desktop");
    }
}
