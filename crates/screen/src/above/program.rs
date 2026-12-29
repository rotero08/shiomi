//! What the system knows about the programs behind the windows.
use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

/// Wine's driver for the X server. Its file is called winex11.so, and older ones winex11.drv.so.
const DRIVER: &[u8] = b"/winex11.";

/// Every program is asked only once, because the windows are looked at very often.
#[derive(Default)]
pub struct Programs(HashMap<u32, Known>);

#[derive(Clone, Default)]
struct Known {
    file: Option<String>,
    wine: Option<u64>,
    of_wine: bool,
}

impl Programs {
    pub fn file(&mut self, process: u32) -> Option<String> {
        self.know(process).file.clone()
    }
    pub fn wine(&mut self, process: u32) -> Option<u64> {
        self.know(process).wine
    }
    /// Wine itself makes the windows of this program.
    pub fn is_of_wine(&mut self, process: u32) -> bool {
        self.know(process).of_wine
    }
    fn know(&mut self, process: u32) -> &Known {
        let ask = || Known { file: file_of(process), wine: wine_of(process), of_wine: is_of_wine(process) };
        self.0.entry(process).or_insert_with(ask)
    }
    /// The others have no window any more. Later a new program can have the same number.
    pub fn forget_all_but(&mut self, there: impl Fn(u32) -> bool) {
        self.0.retain(|process, _| there(*process));
    }
}

/// The file of a program. For Windows programs that is the .exe, not Wine itself.
pub fn file_of(process: u32) -> Option<String> {
    let place = place_of(process);
    let words = fs::read(place.join("cmdline")).unwrap_or_default();
    let first = String::from_utf8_lossy(words.split(|byte| *byte == 0).next().unwrap_or_default()).into_owned();
    if !first.to_lowercase().ends_with(".exe") {
        return Some(fs::read_link(place.join("exe")).ok()?.to_string_lossy().into_owned());
    }
    let wine = || setting(process, "WINEPREFIX").or_else(|| Some(setting(process, "HOME")?.join(".wine")));
    let found = outside(&first, fs::read_link(place.join("cwd")).ok(), wine);
    Some(found.map_or(first, |file| file.to_string_lossy().into_owned()))
}

/// Where a file of Windows lies on this computer. Many games have the same place on their own drive C, but not outside.
fn outside(path: &str, folder: Option<PathBuf>, wine: impl Fn() -> Option<PathBuf>) -> Option<PathBuf> {
    let path = path.replace('\\', "/");
    let drive = path.split_once(":/").filter(|(drive, _)| drive.len() == 1);
    match drive.map(|(drive, rest)| (drive.to_lowercase(), rest)) {
        Some((drive, rest)) if drive == "z" => {
            let file = Path::new("/").join(rest);
            Some(fs::canonicalize(&file).unwrap_or(file))
        }
        Some((drive, rest)) => fs::canonicalize(wine()?.join("dosdevices").join(drive + ":").join(rest)).ok(),
        None => fs::canonicalize(folder?.join(path)).ok(),
    }
}

/// Which Windows folder a program runs in, as one number. Programs in different boxes can have the same path for
/// different folders, so the box counts too. None: it is no program of Windows.
fn wine_of(process: u32) -> Option<u64> {
    let mut sum = DefaultHasher::new();
    (setting(process, "WINEPREFIX")?, fs::read_link(place_of(process).join("ns/pid")).ok()).hash(&mut sum);
    Some(sum.finish())
}

/// The part of Wine that makes windows is loaded into the program. The name of its file would not do: programs written
/// for .NET end with .exe too, and on Linux they make their windows by themselves.
fn is_of_wine(process: u32) -> bool {
    let loaded = fs::read(place_of(process).join("maps")).unwrap_or_default();
    loaded.windows(DRIVER.len()).any(|name| name == DRIVER)
}

/// A folder that stands in the environment of a program.
fn setting(process: u32, name: &str) -> Option<PathBuf> {
    let all = fs::read(place_of(process).join("environ")).ok()?;
    let value = all.split(|byte| *byte == 0).find_map(|line| line.strip_prefix(name.as_bytes())?.strip_prefix(b"="))?;
    Some(PathBuf::from(std::ffi::OsString::from_vec(value.to_vec()))).filter(|value| !value.as_os_str().is_empty())
}

fn place_of(process: u32) -> PathBuf {
    PathBuf::from(format!("/proc/{process}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_windows_are_found_outside() {
        let base = std::env::temp_dir().join(format!("shiocore-test-{}", std::process::id()));
        let (wine, games) = (base.join("wine"), base.join("wine/drive_c/games"));
        fs::create_dir_all(&games).unwrap();
        fs::create_dir_all(wine.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", wine.join("dosdevices/c:")).unwrap();
        fs::write(games.join("a.exe"), "").unwrap();
        let real = fs::canonicalize(games.join("a.exe")).unwrap();
        let find = |path: &str| outside(path, Some(games.clone()), || Some(wine.clone()));
        assert_eq!(find("C:\\games\\a.exe").as_ref(), Some(&real));
        assert_eq!(find("a.exe").as_ref(), Some(&real), "beside the folder where it works");
        assert_eq!(find(&format!("Z:{}", real.display())).as_ref(), Some(&real));
        assert_eq!(find("z:\\nowhere\\b.exe"), Some("/nowhere/b.exe".into()), "another box has other files");
        assert_eq!(find("D:\\a.exe"), None);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn our_own_file_is_known() {
        let file = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let mut programs = Programs::default();
        assert_eq!(programs.file(std::process::id()), Some(file));
        programs.forget_all_but(|_| false);
        assert!(programs.0.is_empty());
        assert_eq!(file_of(u32::MAX), None);
    }
}
