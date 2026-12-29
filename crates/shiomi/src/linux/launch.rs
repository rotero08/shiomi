//! How a game is started: found out while it runs, and done again later.
use std::{
    collections::BTreeMap,
    fs,
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use shiomi_look::t;

use super::steam::number_in;
use crate::steam::{Found, Library, link};

/// One running program, as the system shows it.
#[derive(Clone, Debug, Default)]
struct Process {
    words: Vec<String>,
    environment: BTreeMap<String, String>,
    folder: Option<PathBuf>,
    /// It sees the same files as we do. In a box of its own its paths mean nothing outside.
    outside: bool,
}

/// Finds out what started the game that this process belongs to. None: nothing that we could do again.
pub fn find(process: u32) -> Option<Found> {
    let mut line = Vec::new();
    let mut id = process;
    // From the game up to the first program of all.
    while id > 1 && line.len() < 60 {
        let Some((process, parent)) = look(id) else { break };
        line.push(process);
        id = parent;
    }
    how(&line)
}

fn look(id: u32) -> Option<(Process, u32)> {
    let place = PathBuf::from(format!("/proc/{id}"));
    let texts = |name: &str| fs::read(place.join(name)).ok().map(|text| words(&text));
    let status = fs::read_to_string(place.join("status")).ok()?;
    let parent = status.lines().find_map(|line| line.strip_prefix("PPid:"))?.trim().parse().ok()?;
    let files = |of: &str| fs::metadata(format!("/proc/{of}/ns/mnt")).map(|about| about.ino()).ok();
    let environment = texts("environ").unwrap_or_default();
    let environment = environment.iter().filter_map(|line| line.split_once('='));
    let process = Process {
        words: texts("cmdline")?,
        environment: environment.map(|(name, value)| (name.to_owned(), value.to_owned())).collect(),
        folder: fs::read_link(place.join("cwd")).ok(),
        outside: files(&id.to_string()).is_some_and(|mine| Some(mine) == files("self")),
    };
    Some((process, parent))
}

/// The system puts a zero after every word. Wine shortens its own words later and leaves only zeros behind them.
fn words(text: &[u8]) -> Vec<String> {
    let end = text.iter().rposition(|byte| *byte != 0).map_or(0, |last| last + 1);
    let parts = text[..end].split(|byte| *byte == 0).map(|part| String::from_utf8_lossy(part).into_owned());
    parts.filter(|_| end > 0).collect()
}

/// Settings that decide how a Windows game runs. The rest comes from the desktop again.
const NEEDED: [&str; 9] =
    ["WINEPREFIX", "GAMEID", "PROTONPATH", "STORE", "LANG", "LC_ALL", "TZ", "WINEDLLOVERRIDES", "WINEARCH"];

fn how(line: &[Process]) -> Option<Found> {
    let game = line.first()?;
    // Steam starts its games through a helper that knows their number.
    for process in line {
        if process.words.iter().any(|word| word == "SteamLaunch") {
            let number = number_in(&process.words)?;
            return Some(Found { command: format!("xdg-open {}", link(number)), folder: None, library: None });
        }
    }
    let library = lutris(line);
    let umu = line.iter().rev().find_map(|process| {
        let at = process.words.iter().position(|word| file_of(word) == "umu-run")?;
        Some((process, process.words[at..].to_vec()))
    });
    let windows = game.words.first().is_some_and(|first| first.to_lowercase().ends_with(".exe"));
    let (process, words) = match umu {
        Some((process, mut words)) => {
            words[0] = "umu-run".into();
            (process, words)
        }
        None if windows => (game, [vec!["wine".to_owned()], game.words.clone()].concat()),
        None => (game, game.words.clone()),
    };
    if !process.outside || words.is_empty() {
        // In a box of its own, and only the program that started it can do that again.
        return library.map(|library| Found { library: Some(library), ..Found::default() });
    }
    let mut command = String::new();
    for name in NEEDED {
        if let Some(value) = process.environment.get(name)
            && std::env::var(name).ok().as_ref() != Some(value)
            && (windows || umu_runs(&words))
        {
            command.push_str(&format!("{name}={} ", quoted(value)));
        }
    }
    command.push_str(&words.iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" "));
    Some(Found { command, folder: process.folder.clone(), library })
}

/// Lutris gives its games far more than what stands in their command: other programs around it, settings, and it cleans up
/// when they end. So only Lutris can start them again as they were.
fn lutris(line: &[Process]) -> Option<Library> {
    const TITLE: &str = "lutris-wrapper: ";
    let (at, name) = line.iter().enumerate().find_map(|(at, process)| {
        let titled = process.words.first().and_then(|word| word.strip_prefix(TITLE));
        // Without a small library of Python it can't give itself that title.
        let plain = || {
            let wrapper = process.words.iter().position(|word| file_of(word) == "lutris-wrapper")?;
            process.words.get(wrapper + 1).map(String::as_str)
        };
        Some((at, titled.or_else(plain)?.trim().to_owned()))
    })?;
    let boxed = line[at].environment.get("FLATPAK_ID").is_some_and(|id| id == "net.lutris.Lutris");
    let program = if boxed { "flatpak run net.lutris.Lutris" } else { "lutris" };
    let told = |word: &String| word.strip_prefix("lutris:rungameid/")?.parse().ok();
    let number = line[at..].iter().flat_map(|process| &process.words).find_map(told);
    Some(Library { program: program.into(), name, number })
}

/// Which game of Lutris has this start command, by the files that Lutris keeps about its games.
pub fn library_of(command: &str) -> Option<Library> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let (own, boxed) = ("lutris", "flatpak run net.lutris.Lutris");
    let places = [
        (".local/share/lutris/games", own),
        (".config/lutris/games", own),
        (".var/app/net.lutris.Lutris/data/lutris/games", boxed),
        (".var/app/net.lutris.Lutris/config/lutris/games", boxed),
    ];
    places.into_iter().find_map(|(folder, program)| {
        std::fs::read_dir(home.join(folder)).ok()?.flatten().find_map(|file| {
            let name = name_in_file(&file.path())?;
            let small = file.metadata().ok()?.len() < 1 << 20;
            let text = small.then(|| std::fs::read_to_string(file.path()).ok()).flatten()?;
            is_started_by(&text, command).then(|| Library { program: program.into(), name, number: None })
        })
    })
}
/// "a-game-1785541869.yml": the short name, and when it was written.
fn name_in_file(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str().filter(|_| file.extension().is_some_and(|end| end == "yml"))?;
    let (name, moment) = stem.rsplit_once('-')?;
    moment.bytes().all(|sign| sign.is_ascii_digit()).then(|| name.into())
}
/// Whether this file of Lutris says the same program with the same words after it.
fn is_started_by(text: &str, command: &str) -> bool {
    let value = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix("  ")?.strip_prefix(name)?.strip_prefix(": "))?;
        Some(line.trim().trim_matches(['\'', '"']).to_owned())
    };
    let Some(program) = value("exe").filter(|program| !program.is_empty()) else { return false };
    let line = match value("args") {
        Some(words) => format!("{} {words}", quoted(&program)),
        None => quoted(&program),
    };
    command.ends_with(&line)
}

/// Asks the program that started a game how it does that. This takes about a second. None: it does not know the game.
pub fn ask(library: &Library) -> Option<String> {
    let mut words = library.program.split(' ');
    let mut asking = Command::new(words.next()?);
    asking.args(words).args(["--list-games", "--json"]).env("LUTRIS_SKIP_INIT", "1");
    for name in OF_OUR_IMAGE {
        asking.env_remove(name);
    }
    let said = asking.stdin(Stdio::null()).stderr(Stdio::null()).output();
    let said = said.inspect_err(|e| log::warn!("{} does not answer: {e}", library.program)).ok()?.stdout;
    let number = number_of(&String::from_utf8_lossy(&said), library)?;
    Some(format!("env LUTRIS_SKIP_INIT=1 {} lutris:rungameid/{number}", library.program))
}

/// The number of a game in Lutris' list.
fn number_of(list: &str, library: &Library) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct One {
        id: Id,
        name: String,
        #[serde(default)]
        slug: String,
    }
    /// Lutris 0.5.23 writes its numbers as text.
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Id {
        Number(u64),
        Text(String),
    }
    // It may say something else before.
    let read = serde_json::from_str::<Vec<One>>(&list[list.find('[').unwrap_or(0)..]);
    let Ok(list) = read.inspect_err(|e| log::warn!("the list of {} can't be read: {e}", library.program)) else {
        return library.number;
    };
    let same = || {
        let named = |one: &&One| one.name.trim() == library.name || one.slug == library.name;
        list.iter().filter(named).filter_map(|one| match &one.id {
            Id::Number(number) => Some(*number),
            Id::Text(text) => text.parse().ok(),
        })
    };
    same().find(|id| Some(*id) == library.number).or_else(|| same().next())
}

fn umu_runs(words: &[String]) -> bool {
    words.first().is_some_and(|first| first == "umu-run")
}

fn file_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How our own program is called in a terminal. Not every folder is one where the shell looks.
pub fn own_command() -> String {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&folders).any(|folder| folder.join("shiomi").is_file());
    let here = super::places::program().ok().filter(|_| !found);
    here.map_or_else(|| "shiomi".into(), |file| quoted(&file.to_string_lossy()))
}

/// So that the shell takes it as one word.
pub fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
    if !word.is_empty() && word.chars().all(plain) { word.into() } else { format!("'{}'", word.replace('\'', "'\\''")) }
}

/// A first guess for a game that was chosen by its file.
pub fn command_for(file: &Path) -> String {
    let word = quoted(&file.to_string_lossy());
    if !file.extension().is_some_and(|end| end.eq_ignore_ascii_case("exe")) {
        return word;
    }
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let there = |name: &str| std::env::split_paths(&folders).any(|folder| folder.join(name).is_file());
    format!("{} {word}", if there("umu-run") { "umu-run" } else { "wine" })
}

/// An AppImage gets these when it starts. They are about us, and would only confuse another program.
pub const OF_OUR_IMAGE: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

/// A start command at work.
pub struct Started(Child);

/// Starts a game. It goes on when Shiomi ends.
pub fn start(command: &str, folder: Option<&Path>, environment: &BTreeMap<String, String>) -> Result<Started> {
    ensure!(!command.trim().is_empty(), "{}", t("there is no start command yet"));
    let mut shell = Command::new("sh");
    for name in OF_OUR_IMAGE {
        shell.env_remove(name);
    }
    shell.arg("-c").arg(command).envs(environment).process_group(0);
    shell.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
        shell.current_dir(folder);
    }
    shell.spawn().map(Started).context("the shell could not be started")
}

impl Started {
    /// Waits for its end. True: it failed so soon that no game can have been there.
    pub fn failed_at_once(mut self) -> bool {
        let begun = std::time::Instant::now();
        let good = self.0.wait().is_ok_and(|end| end.success());
        !good && begun.elapsed().as_secs() < 8
    }
}

/// Opens a link with the program that the person uses for it.
pub fn open(link: &str) -> Result<()> {
    start(&format!("xdg-open {}", quoted(link)), None, &BTreeMap::new()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_words_of_wine_are_dropped() {
        assert_eq!(words(b"a.exe\0-x\0\0\0\0"), ["a.exe", "-x"]);
        assert_eq!(words(b"a\0\0b\0"), ["a", "", "b"], "an empty word in the middle was meant");
        assert!(words(b"\0\0").is_empty() && words(b"").is_empty());
    }

    fn process(words: &[&str], environment: &[(&str, &str)]) -> Process {
        let owned = |text: &&str| (*text).to_owned();
        Process {
            words: words.iter().map(owned).collect(),
            environment: environment.iter().map(|(name, value)| (owned(name), owned(value))).collect(),
            folder: Some("/games/a".into()),
            outside: true,
        }
    }
    fn command(line: &[Process]) -> Option<String> {
        how(line).map(|found| found.command)
    }

    #[test]
    fn steam_starts_its_own_games() {
        let game = process(&["Z:\\games\\a.exe"], &[]);
        let helper = process(&["/x/reaper", "SteamLaunch", "AppId=333600", "--", "/x/proton", "run"], &[]);
        assert_eq!(command(&[game, helper]).unwrap(), "xdg-open steam://rungameid/333600");
    }

    #[test]
    fn umu_is_found_above_the_game() {
        let game = process(&["Z:\\games\\a.exe"], &[]);
        let umu = process(
            &["/usr/bin/python3", "/usr/bin/umu-run", "/games/it's a/a.exe", "-w"],
            &[("WINEPREFIX", "/home/x/my games"), ("GAMEID", "umu-1"), ("SECRET", "no")],
        );
        let shell = process(&["/usr/bin/bash"], &[]);
        let expected = "WINEPREFIX='/home/x/my games' GAMEID=umu-1 umu-run '/games/it'\\''s a/a.exe' -w";
        assert_eq!(command(&[game.clone(), umu.clone(), shell]).unwrap(), expected);
        assert_eq!(command(&[game, Process { outside: false, ..umu }]), None, "in a box of its own");
    }

    #[test]
    fn wine_and_programs_of_linux() {
        let wine = process(&["C:\\a b\\game.exe", "x"], &[("WINEPREFIX", "/p")]);
        assert_eq!(command(&[wine]).unwrap(), "WINEPREFIX=/p wine 'C:\\a b\\game.exe' x");
        let linux = process(&["./game", "--big"], &[("LANG", "ja_JP.UTF-8")]);
        assert_eq!(
            how(&[linux]).unwrap(),
            Found { command: "./game --big".into(), folder: Some("/games/a".into()), library: None }
        );
        assert_eq!(command(&[]), None);
    }

    #[test]
    fn lutris_starts_its_own_games() {
        let game = process(&["Z:\\games\\a.exe"], &[]);
        let umu = process(&["/usr/bin/python3", "/usr/bin/umu-run", "/p/cmd.exe", "/k", "/p/start.bat"], &[]);
        let wrapper = process(&["lutris-wrapper: A Game"], &[]);
        let own = process(&["/usr/bin/python3", "/usr/bin/lutris", "lutris:rungameid/3"], &[]);
        let found = how(&[game.clone(), umu.clone(), wrapper.clone(), own]).unwrap();
        assert_eq!(found.command, "umu-run /p/cmd.exe /k /p/start.bat", "until Lutris has answered");
        let library = found.library.unwrap();
        assert_eq!(library, Library { program: "lutris".into(), name: "A Game".into(), number: Some(3) });
        // It was open already, and then another game was started in its window.
        let list = r#"[{"id": 3, "slug": "b", "name": "B"}, {"id": 7, "slug": "a-game", "name": "A Game"}]"#;
        assert_eq!(number_of(list, &library), Some(7));
        let as_text = r#"[{"id": "7", "slug": "a-game", "name": "A Game", "year": null, "playtimeSeconds": 2.5}]"#;
        assert_eq!(number_of(as_text, &library), Some(7), "as Lutris 0.5.23 writes it");
        let twice = r#"noise [{"id": 1, "name": "A Game"}, {"id": 3, "name": "A Game"}]"#;
        assert_eq!((number_of("", &library), number_of("[]", &library)), (Some(3), None));
        assert_eq!(number_of(&twice[6..], &library), Some(3));
        let short = Library { name: "a-game".into(), ..library.clone() };
        assert_eq!(number_of(list, &short), Some(7));
        let plain = process(&["/usr/bin/python3", "/usr/share/lutris/bin/lutris-wrapper", "A Game", "0", "0"], &[]);
        assert_eq!(how(&[game.clone(), umu.clone(), plain]).unwrap().library.unwrap().number, None);
        let boxed =
            Process { outside: false, ..process(&["lutris-wrapper: A"], &[("FLATPAK_ID", "net.lutris.Lutris")]) };
        let found = how(&[game, Process { outside: false, ..umu }, boxed]).unwrap();
        assert_eq!(
            (found.command.as_str(), found.library.unwrap().program.as_str()),
            ("", "flatpak run net.lutris.Lutris")
        );
    }

    #[test]
    fn a_game_of_lutris_is_known_by_its_file() {
        assert_eq!(name_in_file(Path::new("/x/a-game-1785541869.yml")).as_deref(), Some("a-game"));
        assert_eq!((name_in_file(Path::new("/x/a-game.yml")), name_in_file(Path::new("/x/a-1.txt"))), (None, None));
        let text = "game:\n  args: /k /p/start.bat\n  exe: '/p q/cmd.exe'\nwine:\n  version: 9\n";
        assert!(is_started_by(text, "TZ=Asia/Tokyo umu-run '/p q/cmd.exe' /k /p/start.bat"));
        assert!(!is_started_by(text, "umu-run '/p q/cmd.exe' /k /p/other.bat"));
        assert!(!is_started_by("game:\n  exe:\n", "umu-run a") && !is_started_by("", ""));
    }

    #[test]
    fn our_own_start_is_found() {
        let found = find(std::process::id()).unwrap();
        assert!(found.command.contains("shiomi"), "{}", found.command);
        assert_eq!(found.folder, std::env::current_dir().ok());
    }

    #[test]
    fn a_wrong_command_is_noticed() {
        let nothing = BTreeMap::new();
        assert!(start("exit 3", None, &nothing).unwrap().failed_at_once());
        assert!(!start("A=1 true", Some(Path::new("/")), &nothing).unwrap().failed_at_once());
        assert!(start(" ", None, &nothing).is_err());
    }
}
