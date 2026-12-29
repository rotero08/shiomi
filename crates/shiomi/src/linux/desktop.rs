//! Small favours from the desktop: messages, silence during a game, a place in its menu, and starting with the computer.
use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
};

use anyhow::{Context, Result};
use gpui::{App, Window};
use shiomi_look::Paint;
use zbus::blocking::Connection;

use crate::paths::Paths;

/// The title bar belongs to the desktop, in the colours that the person chose there.
pub fn colour_title(_: &Window, _: &Paint) {}

/// Whether messages of other programs can wait while a game is big. Only KDE lets a program ask for that.
pub fn can_be_quiet() -> bool {
    super::keys::is_kde()
}

const PLACE: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";

/// A message on the desktop, for what happens while nobody looks at our window.
pub fn notify(title: &str, text: &str, _: &App) {
    let (title, text) = (title.to_owned(), text.to_owned());
    in_the_background("a message", move || {
        let nothing: Vec<&str> = Vec::new();
        let hints: std::collections::HashMap<&str, zbus::zvariant::Value> =
            [("desktop-entry", crate::ID.into())].into_iter().collect();
        let message = ("Shiomi", 0u32, crate::ID, title.as_str(), text.as_str(), nothing, hints, 7000i32);
        Connection::session()?.call_method(Some(NAME), PLACE, Some(NAME), "Notify", &message)?;
        Ok(())
    });
}

fn in_the_background(what: &'static str, work: impl FnOnce() -> Result<()> + Send + 'static) {
    let started = thread::Builder::new().name(what.into()).spawn(move || {
        if let Err(e) = work() {
            log::warn!("{what}: {e:#}");
        }
    });
    if let Err(e) = started {
        log::warn!("{what}: {e}");
    }
}

/// While this exists, messages of other programs wait. The desktop also ends it when our program is gone.
pub struct Quiet {
    _end: std::sync::mpsc::Sender<()>,
}

impl Quiet {
    pub fn new() -> Self {
        let (end, wait) = std::sync::mpsc::channel::<()>();
        in_the_background("silence for a game", move || {
            // The silence belongs to this connection and ends with it.
            let bus = Connection::session()?;
            let nothing: std::collections::HashMap<&str, zbus::zvariant::Value> = Default::default();
            let why = (crate::ID, "a game is played", nothing);
            let answer = bus.call_method(Some(NAME), PLACE, Some(NAME), "Inhibit", &why)?;
            let number: u32 = answer.body().deserialize()?;
            let _ = wait.recv();
            bus.call_method(Some(NAME), PLACE, Some(NAME), "UnInhibit", &number)?;
            Ok(())
        });
        Self { _end: end }
    }
}

/// Desktops start what stands here when the person logs in.
fn at_login(paths: &Paths) -> PathBuf {
    let config = paths.config.parent().unwrap_or(&paths.home);
    config.join("autostart").join(format!("{}.desktop", crate::ID))
}

pub fn starts_at_login(paths: &Paths) -> bool {
    at_login(paths).exists()
}

/// Starts Shiomi without its window when the person logs in, or no longer.
pub fn start_at_login(paths: &Paths, wanted: bool) -> Result<()> {
    put(&at_login(paths), wanted)
}

fn put(file: &Path, wanted: bool) -> Result<()> {
    if !wanted {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).context("the desktop's list"),
            _ => Ok(()),
        };
    }
    write(file, entry(&super::places::program()?.to_string_lossy()))
}

fn write(file: &Path, text: impl AsRef<[u8]>) -> Result<()> {
    if fs::read(file).is_ok_and(|old| old == text.as_ref()) {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    }
    fs::write(file, text).with_context(|| file.display().to_string())
}

fn entry(program: &str) -> String {
    let start = start_line(program);
    format!("[Desktop Entry]\nType=Application\nName=Shiomi\nIcon={}\n{start}\nTerminal=false\n", crate::ID)
}
fn start_line(program: &str) -> String {
    format!("Exec={} --hidden", quoted(program))
}

fn quoted(program: &str) -> String {
    // Inside quotes these four have a meaning of their own.
    let mut quoted = String::new();
    for c in program.chars() {
        // The file itself takes away one more backslash, so there are always two.
        match c {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => quoted.extend([r"\\", c.encode_utf8(&mut [0; 4])]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    format!("\"{quoted}\"")
}

/// What a package puts into the folders of the desktop.
const MENU: &str = include_str!("../../desktop/io.github.shiorin.Shiomi.desktop");
const ICONS: [(&str, &[u8]); 3] = [
    ("scalable/apps/io.github.shiorin.Shiomi.svg", include_bytes!("../../icons/io.github.shiorin.Shiomi.svg")),
    (
        "scalable/apps/io.github.shiorin.Shiomi-tray.svg",
        include_bytes!("../../icons/io.github.shiorin.Shiomi-tray.svg"),
    ),
    // For menus that draw no SVG.
    ("128x128/apps/io.github.shiorin.Shiomi.png", include_bytes!("../../icons/linux/128.png")),
];
/// Stands in an entry that we made ourselves.
const OURS: &str = "X-Shiomi-Unpacked=true";

/// Who only unpacked our folder, or has the AppImage, finds Shiomi in the menu too, and its window has our icon. And when the folder was moved,
/// the desktop has to look for us in the new one.
pub fn follow_folder() -> Result<()> {
    let program = super::places::program()?;
    let paths = super::places::ours()?;
    // Steam makes such an entry itself.
    let alone = env::var_os("SteamAppId").is_none();
    follow(&paths, &program.to_string_lossy(), &system_folders(), alone)
}

fn follow(paths: &Paths, program: &str, system: &[PathBuf], alone: bool) -> Result<()> {
    let login = at_login(paths);
    if let Ok(old) = fs::read_to_string(&login) {
        // Only this line. The desktop may have noted something of its own there, for example that it is switched off.
        let new = |line: &str| if line.starts_with("Exec=") { start_line(program) } else { line.to_owned() };
        write(&login, old.lines().map(|line| new(line) + "\n").collect::<String>())?;
    }
    let (data, name) = (own_folder(paths), format!("applications/{}.desktop", crate::ID));
    let menu = data.join(&name);
    if system.iter().any(|folder| folder.join(&name).is_file()) {
        // The one of a package. An old one of ours would hide it.
        if fs::read_to_string(&menu).is_ok_and(|old| old.contains(OURS)) {
            fs::remove_file(&menu).context("our old entry in the menu")?;
        }
        return Ok(());
    }
    if !alone {
        return Ok(());
    }
    // Before the entry: a menu that sees that one looks for the icon at once.
    for (name, icon) in ICONS {
        write(&data.join("icons/hicolor").join(name), icon)?;
    }
    let mut text = menu_entry(program);
    if others_show(&menu, program) {
        // Ours stays, because our windows get their icon through it. But the menu shows only the other one.
        text = text.replacen(OURS, &format!("{OURS}\nNoDisplay=true"), 1);
    }
    write(&menu, &text)
}

/// Programs that look after AppImages make an entry for them too, under another name.
fn others_show(ours: &Path, program: &str) -> bool {
    let all = ours.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten();
    let mut others = all.map(|file| file.path()).filter(|file| file != ours);
    others.any(|file| {
        let is_entry = file.extension().is_some_and(|end| end == "desktop");
        is_entry && fs::read_to_string(file).is_ok_and(|text| starts(&text, program))
    })
}

fn starts(entry: &str, program: &str) -> bool {
    entry.lines().any(|line| line.starts_with("Exec=") && (line.contains(program) || line.contains(&quoted(program))))
}

fn menu_entry(program: &str) -> String {
    // With `TryExec` the desktop shows it only as long as the program is there. So nobody has to remove it.
    let there = program.replace('\\', r"\\");
    let text = MENU.replace("\nExec=shiomi", &format!("\nExec={}", quoted(program)));
    text.replacen("\nExec=", &format!("\n{OURS}\nTryExec={there}\nExec="), 1)
}

/// Where a desktop looks for menus and icons: the person's own folder, and those of the system.
fn own_folder(paths: &Paths) -> PathBuf {
    paths.data.parent().unwrap_or(&paths.home).to_owned()
}
fn system_folders() -> Vec<PathBuf> {
    let all = env::var_os("XDG_DATA_DIRS").filter(|all| !all.is_empty());
    let all = all.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    env::split_paths(&all).chain(super::places::of_flatpak()).collect()
}

/// Whether the desktop finds this file, for example an icon.
pub fn has(file: &str) -> bool {
    let own = super::places::ours().ok().map(|paths| own_folder(&paths));
    system_folders().into_iter().chain(own).any(|folder| folder.join(file).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strange_folders_are_written_so_that_the_desktop_understands_them() {
        assert!(entry("/usr/bin/shiomi").contains("\nExec=\"/usr/bin/shiomi\" --hidden\n"));
        assert!(entry("/a b/100%/$x").contains("\nExec=\"/a b/100%%/\\\\$x\" --hidden\n"));
    }

    #[test]
    fn an_unpacked_folder_gets_a_place_in_the_menu() {
        let home = env::temp_dir().join(format!("shiomi-menu-{}", std::process::id()));
        let of = |name: &str| home.join(name).join("shiomi");
        let paths = Paths { config: of("config"), data: of("data"), run: of("run"), home: home.clone() };
        let menu = home.join("data/applications/io.github.shiorin.Shiomi.desktop");
        let read = |file: &Path| fs::read_to_string(file).unwrap();
        follow(&paths, "/a b/shiomi", &[], false).unwrap();
        assert!(!menu.exists(), "Steam makes its own");
        follow(&paths, "/a b/shiomi", &[], true).unwrap();
        for line in ["TryExec=/a b/shiomi", r#"Exec="/a b/shiomi""#, r#"Exec="/a b/shiomi" --big"#] {
            assert!(read(&menu).lines().any(|one| one == line), "{line}");
        }
        assert!(home.join("data/icons/hicolor/scalable/apps/io.github.shiorin.Shiomi-tray.svg").is_file());

        let other = menu.with_file_name("other.desktop");
        write(&other, "[Desktop Entry]\nExec=env A=1 \"/a b/shiomi\" %U\n").unwrap();
        follow(&paths, "/a b/shiomi", &[], true).unwrap();
        assert!(read(&menu).contains("\nNoDisplay=true\n"), "not twice in the menu");
        fs::remove_file(&other).unwrap();
        follow(&paths, "/a b/shiomi", &[], true).unwrap();
        assert!(!read(&menu).contains("NoDisplay"));

        let login = at_login(&paths);
        write(&login, &(entry("/a b/shiomi") + "Hidden=true\n")).unwrap();
        follow(&paths, "/c/shiomi", &[], true).unwrap();
        assert!(read(&menu).contains("\nTryExec=/c/shiomi\n"));
        assert_eq!(read(&login), entry("/c/shiomi") + "Hidden=true\n");

        let system = home.join("system");
        write(&system.join("applications/io.github.shiorin.Shiomi.desktop"), MENU).unwrap();
        follow(&paths, "/usr/bin/shiomi", &[system], true).unwrap();
        assert!(!menu.exists(), "it would hide the one of the package");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn it_comes_and_goes() {
        let file = std::env::temp_dir().join(format!("shiomi-login-{}/x.desktop", std::process::id()));
        put(&file, true).unwrap();
        assert!(file.exists());
        put(&file, false).unwrap();
        put(&file, false).unwrap();
        assert!(!file.exists());
        fs::remove_dir(file.parent().unwrap()).unwrap();
    }
}
