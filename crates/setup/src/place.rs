//! Puts Shiomi on the computer, and takes it away.
use std::{
    env, fs, io,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM},
        Globalization::GetUserDefaultUILanguage,
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree},
            Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        },
        UI::{
            Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput},
            Shell::{
                FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT,
                SHGetKnownFolderPath,
            },
            WindowsAndMessaging::{
                AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IDCANCEL, IDRETRY, IDYES,
                MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_RETRYCANCEL,
                MB_SETFOREGROUND, MB_TOPMOST, MB_YESNOCANCEL, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW,
                SMTO_NORMAL, SendMessageTimeoutW, WM_ENDSESSION,
            },
        },
    },
    core::{GUID, HSTRING, PCWSTR, w},
};

use crate::{
    pack::{File, Pack, build_of},
    windows_list::{forget, write_entry, write_link},
};

const PROGRAM: &str = "shiomi.exe";
const REMOVER: &str = "remove.exe";
/// The program goes on when we end.
const DETACHED: u32 = 0x0000_0008;

pub fn main() -> ExitCode {
    let quiet = env::args_os().nth(1).is_some_and(|word| word == "--quiet");
    match run(quiet) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if !quiet {
                say(&format!("{e:#}"), MB_OK | MB_ICONERROR);
            }
            ExitCode::FAILURE
        }
    }
}

fn run(quiet: bool) -> Result<()> {
    let own = fs::read(env::current_exe()?).context("our own program")?;
    // Two quick clicks are two starts. The second one waits, and then finds everything done. Windows lets go of it at our end.
    let turn = unsafe { CreateMutexW(None, false, w!("Local\\shiomi-setup")) }?;
    unsafe { WaitForSingleObject(turn, 60_000) };
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let places = Places::new()?;
    match Pack::of(&own) {
        Some(pack) => put(&places, &pack, quiet),
        None if is_remover() => take_away(&places, quiet),
        None => bail!(t(
            "This file did not arrive whole. Please download it again.",
            "Este archivo no se ha descargado entero. Descárgalo otra vez."
        )),
    }
}

/// Only the program with this name takes something away. A download that stopped too early must not.
fn is_remover() -> bool {
    env::current_exe().is_ok_and(|own| own.file_name().is_some_and(|name| name.eq_ignore_ascii_case(REMOVER)))
}

fn t(english: &'static str, spanish: &'static str) -> &'static str {
    // The lower ten bits name the language, the others say from which country. 10 is Spanish.
    if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 10 { spanish } else { english }
}

fn say(text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // Nobody looks for a question behind a window.
    may_come_to_the_front();
    let kind = kind | MB_SETFOREGROUND | MB_TOPMOST;
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Shiomi"), kind) }
}

/// Windows only lets a program come to the front if it gave the last input, and also forgets the wish to be on top of all
/// others then (seen in Windows 11). An empty movement of the mouse is enough. The engine does the same.
fn may_come_to_the_front() {
    let mouse = MOUSEINPUT { dwFlags: MOUSEEVENTF_MOVE, ..Default::default() };
    let nothing = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: mouse } };
    unsafe { SendInput(&[nothing], size_of::<INPUT>() as i32) };
}

struct Places {
    /// Our programs. Only we put something in there.
    folder: PathBuf,
    link: PathBuf,
    /// What Shiomi itself writes: its settings, and pictures of the games for its lists.
    settings: PathBuf,
    data: PathBuf,
}

impl Places {
    fn new() -> Result<Self> {
        let local = known(&FOLDERID_LocalAppData)?;
        Ok(Self {
            folder: local.join("Programs").join("Shiomi"),
            link: known(&FOLDERID_Programs)?.join("Shiomi.lnk"),
            settings: known(&FOLDERID_RoamingAppData)?.join("Shiomi"),
            data: local.join("Shiomi"),
        })
    }
}

/// The person can have moved it to another disk, so only Windows knows it.
fn known(folder: &GUID) -> Result<PathBuf> {
    let text = unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) }.context("a folder of Windows")?;
    // SAFETY: Windows gave us this text, and we give it back once.
    let path = unsafe { text.to_string() };
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    Ok(PathBuf::from(path.context("a folder of Windows")?))
}

// ---- putting it there

fn put(places: &Places, pack: &Pack, quiet: bool) -> Result<()> {
    let program = places.folder.join(PROGRAM);
    // Somebody who finds the download again and starts it gets no older version than the one that came by itself.
    let there = fs::read(&program).ok().and_then(|program| build_of(&program));
    if there.is_none_or(|there| there < pack.build) || !places.folder.join("shiocore-windows.exe").is_file() {
        let mut files = pack.files().map_err(|_| {
            anyhow!(t(
                "This file is damaged. Please download it again.",
                "Este archivo está dañado. Descárgalo otra vez."
            ))
        })?;
        if !no_game_runs(&places.data.join("run"), quiet)? {
            return Ok(());
        }
        files.push(File { name: REMOVER.into(), content: pack.alone.to_vec() });
        end_running(&places.folder)?;
        let copied = change(&places.folder, &files);
        copied.context(t("Shiomi could not be installed", "No se ha podido instalar Shiomi"))?;
        let size = files.iter().map(|file| file.content.len() as u64).sum();
        write_entry(&places.folder, &program, &places.folder.join(REMOVER), size)?;
    }
    write_link(&places.link, &program).context(t("The start menu", "El menú Inicio"))?;
    if quiet {
        return Ok(());
    }
    let mut app = Command::new(&program);
    // Whoever started us from a script waits for our end, and not for the one of Shiomi.
    app.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let started = app.current_dir(&places.folder).creation_flags(DETACHED).spawn();
    let app = started.context(t("Shiomi could not start", "Shiomi no se ha podido abrir"))?;
    // The person started us, so Shiomi may come to the front in our place.
    may_come_to_the_front();
    _ = unsafe { AllowSetForegroundWindow(app.id()) };
    Ok(())
}

/// First everything is written beside the old files, and then they change places. Windows lets a program that still runs
/// get another name, but not go away.
fn change(folder: &Path, files: &[File]) -> Result<()> {
    let beside = |file: &File, word: &str| folder.join(format!("{}{word}", file.name));
    for file in files {
        let new = beside(file, ".new");
        fs::create_dir_all(new.parent().context("a strange name")?)?;
        fs::write(&new, &file.content).with_context(|| new.display().to_string())?;
    }
    for file in files {
        let (to, old) = (folder.join(&file.name), beside(file, ".old"));
        if to.exists() {
            _ = fs::remove_file(&old);
            moved(&to, &old).with_context(|| to.display().to_string())?;
        }
        moved(&beside(file, ".new"), &to).with_context(|| to.display().to_string())?;
        // One that still runs stays until the next time.
        _ = fs::remove_file(&old);
    }
    Ok(())
}

/// Nothing new goes in while a game runs through Shiomi: its picture would go away in the middle of the game. `false`: the
/// person leaves it for another time.
fn no_game_runs(run: &Path, quiet: bool) -> Result<bool> {
    while a_game_runs(run) {
        let text = t(
            "A game is running through Shiomi.\n\nClose the game first, and then choose Retry. Until then nothing changes.",
            "Hay un juego abierto con Shiomi.\n\nCierra primero el juego y elige después Reintentar. Hasta entonces no cambia \
             nada.",
        );
        if quiet {
            bail!(text);
        }
        if say(text, MB_RETRYCANCEL | MB_ICONINFORMATION) != IDRETRY {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A scanner looks at new files, and a program that just ended lets go of its file a moment later. Until then Windows does
/// not let anybody move it, so this tries again for a short while.
fn moved(from: &Path, to: &Path) -> std::io::Result<()> {
    const IN_USE: [i32; 2] = [5, 32];
    let begun = Instant::now();
    loop {
        match fs::rename(from, to) {
            Err(e)
                if e.raw_os_error().is_some_and(|code| IN_USE.contains(&code))
                    && begun.elapsed() < Duration::from_secs(3) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// Every game has an engine with a folder of its own. A folder alone can be left over from a crash, but only an engine that
/// is at work holds its log open.
fn a_game_runs(run: &Path) -> bool {
    const IN_USE: i32 = 32;
    let at_work = |folder: fs::DirEntry| {
        let log = fs::OpenOptions::new().read(true).share_mode(0).open(folder.path().join("engine.log"));
        folder.file_name().to_string_lossy().starts_with("engine-")
            && log.is_err_and(|e| e.raw_os_error() == Some(IN_USE))
    };
    fs::read_dir(run).is_ok_and(|all| all.flatten().any(at_work))
}

/// Asks a Shiomi that runs to end, as Windows does it when the person logs out. The games go on.
fn end_running(folder: &Path) -> Result<()> {
    let begun = Instant::now();
    while let Ok(window) = unsafe { FindWindowW(w!("shiomi-end"), PCWSTR::null()) } {
        if begun.elapsed() > Duration::from_secs(20) {
            bail!(t(
                "Shiomi is still open. Close it with its icon beside the clock, and start this again.",
                "Shiomi sigue abierto. Ciérralo con su icono junto al reloj y vuelve a abrir este archivo."
            ));
        }
        ask_to_end(window);
    }
    // The picture over a game ends a moment later than the app.
    let engine = folder.join("shiocore-windows.exe");
    while engine.exists() && fs::OpenOptions::new().write(true).open(&engine).is_err() {
        if begun.elapsed() > Duration::from_secs(25) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn ask_to_end(window: HWND) {
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
    let program = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, owner) };
    unsafe { SendMessageTimeoutW(window, WM_ENDSESSION, WPARAM(1), LPARAM(0), SMTO_NORMAL, 1000, None) };
    // Otherwise it has ended already, or it belongs to an administrator.
    if let Ok(program) = program {
        let ended = unsafe { WaitForSingleObject(program, 8000) } == WAIT_OBJECT_0;
        _ = unsafe { CloseHandle(program) };
        if ended {
            return;
        }
    }
    std::thread::sleep(Duration::from_millis(500));
}

// ---- taking it away

fn take_away(places: &Places, quiet: bool) -> Result<()> {
    let question = t(
        "Shiomi will be removed from this computer.\n\nAlso delete your settings and the list of your games? The pictures \
         that you took stay in any case.",
        "Se va a quitar Shiomi de este ordenador.\n\n¿Borrar también tus ajustes y la lista de tus juegos? Las capturas \
         que has hecho se quedan en cualquier caso.",
    );
    let all = !quiet
        && match say(question, MB_YESNOCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2) {
            IDCANCEL => return Ok(()),
            answer => answer == IDYES,
        };
    end_running(&places.folder)?;
    step_out(&places.folder);
    _ = fs::remove_file(&places.link);
    gone(&places.folder).with_context(|| places.folder.display().to_string())?;
    // A new version that was fetched and never used is of no use to anybody.
    let mut rest = vec![places.data.join("update"), places.data.join("run")];
    if all {
        rest.extend([places.data.clone(), places.settings.clone()]);
    }
    for folder in rest {
        gone(&folder).with_context(|| folder.display().to_string())?;
    }
    forget();
    Ok(())
}

fn gone(folder: &Path) -> io::Result<()> {
    let begun = Instant::now();
    loop {
        match fs::remove_dir_all(folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            // The scanner of Windows may still look at one of them.
            Err(e) if begun.elapsed() > Duration::from_secs(5) => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
            Ok(()) => return Ok(()),
        }
    }
}

/// We run out of the folder that shall go away. A running program can't be deleted, but it can move to the folder for
/// things that nobody needs. Windows clears that one by itself.
fn step_out(folder: &Path) {
    let own = env::current_exe().unwrap_or_default();
    if own.starts_with(folder) {
        // Nobody may stand in a folder that goes away.
        _ = env::set_current_dir(env::temp_dir());
        _ = fs::rename(&own, env::temp_dir().join(format!("shiomi-removed-{}.exe", std::process::id())));
    }
}
