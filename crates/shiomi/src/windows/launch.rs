//! How a game is started on Windows: found out while it runs, and done again later.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use anyhow::{Context, Result, ensure};
use shiocore::programs::are_apart;
use shiomi_look::t;
use windows::{
    Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS},
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, FILETIME, HANDLE, UNICODE_STRING, WAIT_OBJECT_0},
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            Threading::{
                GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
            },
        },
        UI::{
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, PWSTR},
};

use crate::steam::{Found, link};

/// One running program.
#[derive(Clone, Debug, Default, PartialEq)]
struct Process {
    program: String,
    /// All that was typed to start it.
    typed: String,
    /// When it began, in the numbers of Windows.
    since: u64,
}

/// Finds out what started the game that this process belongs to. None: nothing that we could do again.
pub fn find(process: u32) -> Option<Found> {
    let parents = parents();
    let mut line = vec![look(process)?];
    let mut id = process;
    // From the game up, as long as it is a part of the game that started it.
    while let Some(parent) = parents.get(&id).filter(|_| line.len() < 10) {
        let Some(process) = look(*parent) else { break };
        // The parent can be gone already, and then its number may belong to somebody else.
        if process.since > line[line.len() - 1].since || !belongs(&line[0].program, &process.program) {
            break;
        }
        line.push(process);
        id = *parent;
    }
    how(&line, steam_number)
}

/// Programs of Windows start everything, so they say nothing.
fn belongs(game: &str, other: &str) -> bool {
    !are_apart(game, other) && !other.to_lowercase().contains("\\windows\\")
}

/// Asks a program with a list of games how it starts this one. Here none is known that needs that.
pub fn ask(_: &crate::steam::Library) -> Option<String> {
    None
}

pub fn library_of(_: &str) -> Option<crate::steam::Library> {
    None
}

/// The first one is the game, the last one is what started it.
fn how(line: &[Process], number: impl Fn(&Path) -> Option<u64>) -> Option<Found> {
    if let Some(number) = line.iter().find_map(|process| number(Path::new(&process.program))) {
        return Some(Found { command: link(number), folder: None, library: None });
    }
    let first = line.last()?;
    let words = split(&first.typed).1;
    let command = format!("\"{}\" {words}", first.program);
    let folder = Path::new(&first.program).parent().map(PathBuf::from);
    Some(Found { command: command.trim_end().into(), folder, library: None })
}

/// The number of a game that Steam put on this computer. Beside its folders Steam keeps one small file for each game.
fn steam_number(program: &Path) -> Option<u64> {
    let mut folders = program.ancestors();
    let is = |path: Option<&Path>, name: &str| {
        path.and_then(Path::file_name).is_some_and(|its| its.eq_ignore_ascii_case(name))
    };
    let game = folders.find(|path| is(path.parent(), "common") && is(path.ancestors().nth(2), "steamapps"))?;
    let name = game.file_name()?.to_string_lossy().to_lowercase();
    let files = fs::read_dir(game.ancestors().nth(2)?).ok()?.flatten().map(|file| file.path());
    let mut numbers: Vec<u64> = files
        .filter_map(|file| {
            let number = file.file_stem()?.to_str()?.strip_prefix("appmanifest_")?.parse().ok()?;
            let small = fs::metadata(&file).ok()?.len() < 1 << 20;
            let text = small.then(|| fs::read_to_string(&file).ok()).flatten()?;
            (folder_in(&text)?.to_lowercase() == name).then_some(number)
        })
        .collect();
    numbers.sort();
    numbers.first().copied()
}

/// `"installdir"   "Some Game"` in such a file.
fn folder_in(text: &str) -> Option<&str> {
    let line = text.lines().find_map(|line| line.trim().strip_prefix("\"installdir\""))?;
    line.trim().strip_prefix('"')?.strip_suffix('"')
}

// ---- what Windows says about running programs ----

fn parents() -> BTreeMap<u32, u32> {
    let mut all = BTreeMap::new();
    let Ok(list) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return all };
    let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(list, &mut one) };
    while more.is_ok() {
        all.insert(one.th32ProcessID, one.th32ParentProcessID);
        more = unsafe { Process32NextW(list, &mut one) };
    }
    _ = unsafe { CloseHandle(list) };
    all
}

fn look(id: u32) -> Option<Process> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.ok()?;
    let found = program_of(process).map(|program| Process {
        program,
        typed: typed_for(process).unwrap_or_default(),
        since: since(process),
    });
    _ = unsafe { CloseHandle(process) };
    found
}

fn program_of(process: HANDLE) -> Option<String> {
    let (mut text, mut long) = (vec![0u16; 4096], 4096);
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut long) }.ok()?;
    Some(String::from_utf16_lossy(text.get(..long as usize)?))
}

fn since(process: HANDLE) -> u64 {
    let mut times = [FILETIME::default(); 4];
    let [begun, ended, inside, outside] = &mut times;
    _ = unsafe { GetProcessTimes(process, begun, ended, inside, outside) };
    u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime)
}

/// Windows hands this out since version 8.1, to everybody who may know that the program runs. So nobody has to look into
/// the memory of a game.
fn typed_for(process: HANDLE) -> Option<String> {
    const TYPED: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    // Numbers of eight bytes, so that the head at its beginning lies as it must.
    let mut answer = vec![0u64; 9000];
    let size = size_of_val(&answer[..]) as u32;
    let mut used = 0;
    let done = unsafe { NtQueryInformationProcess(process, TYPED, answer.as_mut_ptr().cast(), size, &mut used) };
    done.ok().ok()?;
    let head = size_of::<UNICODE_STRING>();
    // SAFETY: Windows wrote its head there, and the buffer is big enough for one.
    let long = usize::from(unsafe { answer.as_ptr().cast::<UNICODE_STRING>().read() }.Length);
    // The letters stand right behind the head. The length comes from Windows, but the buffer is ours.
    let bytes: Vec<u8> = answer.iter().flat_map(|eight| eight.to_ne_bytes()).skip(head).take(long).collect();
    let letters: Vec<u16> = bytes.as_chunks().0.iter().map(|two| u16::from_ne_bytes(*two)).collect();
    Some(String::from_utf16_lossy(&letters))
}

// ---- starting one ----

/// The program at the beginning of a line, and the rest of it.
fn split(line: &str) -> (&str, &str) {
    let line = line.trim();
    let (program, rest) = match line.strip_prefix('"') {
        Some(line) => line.split_once('"').unwrap_or((line, "")),
        None => line.split_once(char::is_whitespace).unwrap_or((line, "")),
    };
    (program, rest.trim())
}

/// Something that only Windows can open: a link, or an app of its shop.
fn is_link(line: &str) -> bool {
    line.contains("://") || line.starts_with("shell:")
}

/// What has to be opened, and what it is told.
fn read(command: &str) -> (&str, &str) {
    let line = command.trim();
    // A person may have written a path with spaces without the marks around it.
    if is_link(line) || Path::new(line).is_file() { (line, "") } else { split(line) }
}

/// A first guess for a game that was chosen by its file.
pub fn command_for(file: &Path) -> String {
    format!("\"{}\"", file.display())
}

/// A start command at work.
pub struct Started(mpsc::Receiver<bool>);

/// Starts a game. It goes on when Shiomi ends. Windows itself asks the person first when a game needs more rights.
pub fn start(command: &str, folder: Option<&Path>, _: &BTreeMap<String, String>) -> Result<Started> {
    let (file, words) = read(command);
    ensure!(!file.is_empty(), "{}", t("there is no start command yet"));
    let beside = Path::new(file).parent().filter(|folder| folder.is_dir()).map(Path::to_owned);
    let folder = folder.filter(|folder| folder.is_dir()).map(Path::to_owned).or(beside);
    let (file, words) = (HSTRING::from(file), HSTRING::from(words));
    let folder = folder.map(|folder| HSTRING::from(folder.as_os_str())).unwrap_or_default();
    let (tell, hear) = mpsc::channel();
    // Windows can wait here for an answer of the person, and it wants to hand out messages meanwhile.
    let work = thread::Builder::new().name("a start command".into()).spawn(move || {
        let may_wait = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
        let failed = open_and_look(&file, &words, &folder);
        if may_wait {
            unsafe { CoUninitialize() };
        }
        _ = tell.send(failed.unwrap_or_else(|e| {
            log::warn!("a start command: {e:#}");
            true
        }));
    });
    work.context("no thread for a start command")?;
    Ok(Started(hear))
}

/// The answer is whether it broke at once.
fn open_and_look(file: &HSTRING, words: &HSTRING, folder: &HSTRING) -> Result<bool> {
    let mut wish = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(words.as_ptr()),
        lpDirectory: if folder.is_empty() { PCWSTR::null() } else { PCWSTR(folder.as_ptr()) },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut wish) } {
        // The person said no to more rights for this game. They know that.
        return if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) { Ok(false) } else { Err(e.into()) };
    }
    // A link has no program of its own.
    if wish.hProcess.is_invalid() {
        return Ok(false);
    }
    let mut end = 0;
    let ended = unsafe { WaitForSingleObject(wish.hProcess, 8000) } == WAIT_OBJECT_0;
    _ = unsafe { GetExitCodeProcess(wish.hProcess, &mut end) };
    _ = unsafe { CloseHandle(wish.hProcess) };
    Ok(ended && is_broken(end))
}

/// Many games end with any number at all. These ones come from Windows: a file is missing, or the program crashed.
fn is_broken(end: u32) -> bool {
    end >> 28 == 0xC
}

impl Started {
    /// Waits for its beginning. True: it failed so soon that no game can have been there.
    pub fn failed_at_once(self) -> bool {
        self.0.recv().unwrap_or(false)
    }
}

/// Opens a link with the program that the person uses for it.
pub fn open(link: &str) -> Result<()> {
    start(link, None, &BTreeMap::new()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(program: &str, typed: &str) -> Process {
        Process { program: program.into(), typed: typed.into(), since: 0 }
    }

    #[test]
    fn a_line_is_a_program_and_its_words() {
        assert_eq!(split("\"C:\\a b\\game.exe\" -x \"y z\""), ("C:\\a b\\game.exe", "-x \"y z\""));
        assert_eq!(split("  C:\\game.exe  "), ("C:\\game.exe", ""));
        assert_eq!(split("\"C:\\never closed.exe"), ("C:\\never closed.exe", ""));
        assert_eq!(split(""), ("", ""));
        assert_eq!(read("steam://rungameid/7"), ("steam://rungameid/7", ""));
        let here = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert_eq!((read(&here), read(&command_for(Path::new(&here)))), ((here.as_str(), ""), (here.as_str(), "")));
    }

    #[test]
    fn the_command_is_what_started_the_game() {
        let nowhere = |_: &Path| None;
        let game = process("D:\\vn\\Snow\\bin\\game.exe", "game.exe -lang ja");
        let found = how(std::slice::from_ref(&game), nowhere).unwrap();
        assert_eq!(found.command, "\"D:\\vn\\Snow\\bin\\game.exe\" -lang ja");
        assert_eq!(found.folder, Some("D:\\vn\\Snow\\bin".into()));
        let start = process("D:\\vn\\Snow\\Start.exe", "\"D:\\vn\\Snow\\Start.exe\"");
        assert_eq!(how(&[game.clone(), start], nowhere).unwrap().command, "\"D:\\vn\\Snow\\Start.exe\"");
        assert_eq!(
            how(&[game], |_| Some(7)),
            Some(Found { command: "steam://rungameid/7".into(), folder: None, library: None })
        );
        assert_eq!(how(&[], nowhere), None);
        assert!(belongs("D:\\vn\\Snow\\game.exe", "D:\\vn\\Snow\\Start.exe"));
        assert!(!belongs("D:\\vn\\Snow\\game.exe", "C:\\Windows\\explorer.exe"));
        assert!(!belongs("D:\\vn\\Snow\\game.exe", "D:\\tools\\Player.exe"));
    }

    #[test]
    fn steam_knows_its_games_by_a_number() {
        let base = std::env::temp_dir().join(format!("shiomi-steam-{}", std::process::id()));
        let apps = base.join("SteamApps");
        fs::create_dir_all(apps.join("common").join("Some Game").join("bin")).unwrap();
        let file = |name: &str| format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"7\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n");
        fs::write(apps.join("appmanifest_12.acf"), file("Another")).unwrap();
        fs::write(apps.join("appmanifest_333600.acf"), file("some game")).unwrap();
        fs::write(apps.join("appmanifest_x.acf"), file("Some Game")).unwrap();
        let number = |path: &str| steam_number(&apps.join("common").join(path));
        let found = [number("Some Game\\bin\\a.exe"), number("Some Game\\a.exe"), number("Gone\\a.exe")];
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(found, [Some(333600), Some(333600), None]);
        assert_eq!(steam_number(Path::new("C:\\games\\a.exe")), None);
    }

    #[test]
    fn our_own_start_is_found() {
        let found = find(std::process::id()).unwrap();
        assert!(found.command.contains("shiomi"), "{}", found.command);
        assert!(!typed_for_us().is_empty());
    }
    fn typed_for_us() -> String {
        look(std::process::id()).unwrap().typed
    }

    #[test]
    fn a_wrong_command_is_noticed() {
        let nothing = BTreeMap::new();
        assert!(start("C:\\not\\there.exe -x", None, &nothing).unwrap().failed_at_once());
        assert!(!start("cmd.exe /c exit 3", None, &nothing).unwrap().failed_at_once(), "a game may end like that");
        assert!(start(" ", None, &nothing).is_err());
        assert!(is_broken(0xC000_0135) && !is_broken(1) && !is_broken(u32::MAX), "-1 is no fault of Windows");
    }
}
