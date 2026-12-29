//! A small script in KWin, KDE's part that arranges all windows. It keeps our picture right above the game.
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail, ensure};

use crate::say;

const SCRIPT: &str = include_str!("above.js");
/// What our scripts are called, before the number of our program.
const NAME: &str = "shiocore-";
/// Since this version a script can say which window stands above which one.
const NEEDED: (u32, u32) = (6, 5);
const SCRIPTING: &str = "org.kde.kwin.Scripting";

pub struct Kwin {
    folder: PathBuf,
    class: String,
    /// Names of programs with the same class that are no part of the game.
    others: BTreeSet<String>,
    script: Script,
}

/// A script in KWin and its file. The file shows others that the script is there.
struct Script {
    name: String,
    file: PathBuf,
}

impl Kwin {
    /// `class`: of the game's windows. `others`: names of windows that have it too, but don't belong to the game.
    pub fn begin(class: &str, others: BTreeSet<String>) -> Result<Self> {
        let version = version()?;
        ensure!(version >= NEEDED, "KWin {}.{} is too old, {}.{} is needed", version.0, version.1, NEEDED.0, NEEDED.1);
        let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").context("no XDG_RUNTIME_DIR")?);
        sweep(&folder);
        let script = Script::begin(&folder, format!("{NAME}{}", std::process::id()), class, &others)?;
        Ok(Self { folder, class: class.into(), others, script })
    }

    /// The windows with these names don't belong to the game. A script can't be told anything, so a new one takes over.
    pub fn let_go(&mut self, others: BTreeSet<String>) -> Result<()> {
        if others.is_subset(&self.others) {
            return Ok(());
        }
        // Remembered also after a fault, otherwise we would try it again and again.
        self.others.extend(others);
        let name = format!("{NAME}{}-{}", std::process::id(), self.others.len());
        self.script = Script::begin(&self.folder, name, &self.class, &self.others)?;
        Ok(())
    }
}

impl Script {
    fn begin(folder: &Path, name: String, class: &str, others: &BTreeSet<String>) -> Result<Self> {
        let file = folder.join(format!("{name}.js"));
        let others = others.iter().map(|other| text(other)).collect::<Vec<_>>().join(", ");
        let (pid, class, app) = (std::process::id(), text(&class.to_lowercase()), text(&app()));
        let head = format!("const PID = {pid}, CLASS = {class}, OTHERS = [{others}], APP = {app};\n");
        fs::write(&file, head + SCRIPT).context("the script for KWin")?;
        // Dropped after an error, it takes the script away again.
        let script = Self { name, file };
        script.run()?;
        Ok(script)
    }

    /// KWin numbers a script by how many are loaded. After some program took one of its scripts away, two of them can
    /// get the same number, and then only the older one hears that it shall run.
    fn run(&self) -> Result<()> {
        let taken = numbers(&call("/Scripting", "org.freedesktop.DBus.Introspectable", &["Introspect"])?);
        let number = match self.load()? {
            Some(number) => number,
            None => {
                // An engine with our number was killed long ago, and its script is still there.
                call("/Scripting", SCRIPTING, &["unloadScript", "s", &self.name])?;
                self.load()?.context("KWin took no script")?
            }
        };
        if taken.contains(&number) {
            // Tells everyone who does not run yet to begin. KWin itself does it after each change of its settings.
            call("/Scripting", SCRIPTING, &["start"])?;
        } else {
            call(&format!("/Scripting/Script{number}"), "org.kde.kwin.Script", &["run"])?;
        }
        Ok(())
    }

    /// The number that KWin gives. None: there is one with this name already.
    fn load(&self) -> Result<Option<u32>> {
        let path = self.file.to_str().context("the folder has a strange name")?;
        let answer = call("/Scripting", SCRIPTING, &["loadScript", "ss", path, &self.name])?;
        let number: i64 = answer.strip_prefix("i ").and_then(|n| n.parse().ok()).context("KWin took no script")?;
        Ok(number.try_into().ok())
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        take_away(&self.name, &self.file);
    }
}

fn take_away(name: &str, file: &Path) {
    if let Err(e) = call("/Scripting", SCRIPTING, &["unloadScript", "s", name]) {
        say!("the script in KWin stays: {e:#}");
    }
    let _ = fs::remove_file(file);
}

/// If an engine was killed, its script is still in KWin. The next engine takes it away.
fn sweep(folder: &Path) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    for file in files.map(|file| file.path()).filter(|file| file.extension().is_some_and(|kind| kind == "js")) {
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let number = name.strip_prefix(NAME).and_then(|name| name.split('-').next()?.parse::<u32>().ok());
        if number.is_some_and(|number| !Path::new(&format!("/proc/{number}")).exists()) {
            take_away(&name, &file);
        }
    }
}

/// The name of the program that uses us, in small letters. After a crash its new start has the same name.
fn app() -> String {
    let file = fs::read_link(format!("/proc/{}/exe", std::os::unix::process::parent_id())).unwrap_or_default();
    file.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// `busctl` is a part of systemd, and every KDE desktop has it.
fn call(object: &str, face: &str, what: &[&str]) -> Result<String> {
    let mut command = Command::new("busctl");
    command.args(["--user", "--timeout=2", "call", "org.kde.KWin", object, face]).args(what);
    let answer = command.stdin(Stdio::null()).output().context("busctl")?;
    if !answer.status.success() {
        bail!("KWin: {}", String::from_utf8_lossy(&answer.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&answer.stdout).trim().to_owned())
}

fn version() -> Result<(u32, u32)> {
    let answer = Command::new("kwin_wayland").arg("--version").stdin(Stdio::null()).output();
    let answer = answer.context("the desktop is not KDE")?;
    number(&String::from_utf8_lossy(&answer.stdout)).context("KWin does not say its version")
}

/// From "kwin 6.8.4" to 6 and 8.
fn number(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.split_whitespace().nth(1)?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The numbers that scripts have now, from what KWin tells about itself.
fn numbers(description: &str) -> BTreeSet<u32> {
    let digits = |text: &str| text.split(|letter: char| !letter.is_ascii_digit()).next()?.parse().ok();
    description.split("\"Script").skip(1).filter_map(digits).collect()
}

/// Text for a script. It comes from the game, so nothing in it may end the text early.
fn text(from: &str) -> String {
    let letter = |unit: u16| match char::from_u32(unit.into()) {
        Some(plain) if plain.is_ascii_alphanumeric() || " _.-".contains(plain) => plain.to_string(),
        _ => format!("\\u{unit:04x}"),
    };
    format!("\"{}\"", from.encode_utf16().map(letter).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read() {
        assert_eq!(number("kwin 6.8.4\n"), Some((6, 8)));
        assert_eq!(number("kwin 6.10.80 (dev)"), Some((6, 10)));
        assert_eq!(number("kwin"), None);
        assert_eq!(number(""), None);
    }

    #[test]
    fn numbers_of_scripts_are_read() {
        let told = r#"s "<node>\n  <interface name=\"org.kde.kwin.Scripting\">\n  <node name=\"Script0\"/>\n  <node name=\"Script12\"/>\n</node>\n""#;
        assert_eq!(numbers(told), BTreeSet::from([0, 12]));
        assert!(numbers("").is_empty());
        assert!(numbers("\"Scripting\"").is_empty());
    }

    #[test]
    fn no_text_of_a_game_leaves_its_quotes() {
        assert_eq!(text("steam_app_7"), "\"steam_app_7\"");
        assert_eq!(text("a\"; quit(); \\"), "\"a\\u0022\\u003b quit\\u0028\\u0029\\u003b \\u005c\"");
        assert_eq!(text("雪\u{2028}😀"), "\"\\u96ea\\u2028\\ud83d\\ude00\"");
    }
}
