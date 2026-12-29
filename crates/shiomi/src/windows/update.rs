//! New versions of Shiomi. They are fetched quietly while no game runs through us, and put in at the next start.
//!
//! On the website lies one small file, `latest`: a signature in the first line, and then the list of all files of the
//! newest version with their sums. Only what is different here is fetched, into a folder of its own. At the next start
//! the files change places, and the old ones stay beside them (`.old`) until the new version has said that it runs. If
//! it does not say so, the old ones come back.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use flate2::write::ZlibDecoder;
use gpui::{App, Global, SharedString};
use serde::{Deserialize, Serialize};
use shiomi_look::{Language, tf};
use windows::{
    Win32::{
        Foundation::SYSTEMTIME,
        Globalization::{ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx},
        UI::WindowsAndMessaging::AllowSetForegroundWindow,
    },
    core::{PCWSTR, w},
};

use super::{
    TAKES_OVER,
    sums::{Sum, from_hex, is_ours, to_hex},
    web::fetch,
};
use crate::{
    engines::{self, now},
    paths::Paths,
    store::Known,
};

/// Where the newest version lies. For tests `SHIOMI_UPDATES` names another place; the signature has to be right there too.
const PLACE: &str = "https://shiomi.delfost.workers.dev/windows";
/// Year, month, day, hour and minute of this version, as one number. Without it (built by hand) nothing is fetched.
const OWN: Option<&str> = option_env!("SHIOMI_BUILD");
/// The same number for `packaging/windows/update.py`, which looks for it in the finished program.
#[used]
static MARK: [u8; 26] = marked(OWN);
const PROGRAM: &str = "shiomi.exe";
const DAY: u64 = 24 * 60 * 60;
/// Nothing of us is bigger than this.
const BIGGEST: u64 = 200 << 20;

/// What the signature stands for.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct News {
    build: u64,
    files: Vec<Part>,
}

/// One file of the new version. It lies packed under the name of its sum.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Part {
    name: String,
    size: u64,
    sum: String,
}

/// What we remember about all this.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// When we looked the last time.
    looked: u64,
    /// This version did not run here. It is not tried again.
    bad: u64,
    /// This version was put in by us.
    came: u64,
}

/// The line about it in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Said {
    #[default]
    Nothing,
    Came(u64),
    /// Our own folder can't be changed by this person, as the one for programs that an administrator put there.
    CantWrite,
}
struct Line(Said);
impl Global for Line {}

/// The folders and files that belong to it.
struct Places {
    /// Where the running program lies.
    own: PathBuf,
    /// What was fetched. Its file `news` comes last, so then everything is there.
    new: PathBuf,
    state: PathBuf,
    /// The new version writes its number in here when it runs.
    runs: PathBuf,
}

impl Places {
    fn new(paths: &Paths) -> Result<Self> {
        let own = std::env::current_exe().context("our own program")?;
        let own = own.parent().context("our own folder")?.to_owned();
        Ok(Self::of(own, &paths.data))
    }
    fn of(own: PathBuf, data: &Path) -> Self {
        let file = |name: &str| data.join(name);
        Self { own, new: file("update"), state: file("update.json"), runs: file("update.runs") }
    }
    fn news(&self) -> PathBuf {
        self.new.join("news")
    }
    fn state(&self) -> State {
        let text = fs::read(&self.state).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }
    fn keep(&self, act: impl FnOnce(&mut State)) {
        let mut state = self.state();
        act(&mut state);
        let new = self.state.with_extension("new");
        let kept = serde_json::to_vec(&state).map_err(io::Error::other).and_then(|text| fs::write(&new, text));
        if let Err(e) = kept.and_then(|()| fs::rename(&new, &self.state)) {
            log::warn!("could not remember what happened with the new version: {e}");
        }
    }
    /// The new version that lies ready here.
    fn ready(&self) -> Option<News> {
        fs::read(self.news()).ok().and_then(|text| understood(&text).ok())
    }
}

const fn marked(own: Option<&str>) -> [u8; 26] {
    let mut mark = *b"shiomi-build:............;";
    let Some(own) = own else { return mark };
    assert!(own.len() == 12, "SHIOMI_BUILD has to be a date like 202612301405");
    let mut at = 0;
    while at < 12 {
        mark[13 + at] = own.as_bytes()[at];
        at += 1;
    }
    mark
}

fn own() -> Option<u64> {
    OWN?.parse().ok()
}

/// Steam brings new versions by itself, and would take ours for damage.
fn from_steam(folder: &Path) -> bool {
    folder.components().any(|part| part.as_os_str().eq_ignore_ascii_case("steamapps"))
}

/// Is this a Shiomi that can update itself? Then the settings have a line for it.
pub fn is_ours_to_do() -> bool {
    own().is_some() && std::env::current_exe().is_ok_and(|program| !from_steam(&program))
}

/// Only what is signed with our key is read at all.
fn understood(text: &[u8]) -> Result<News> {
    let end = text.iter().position(|byte| *byte == b'\n').context("no signature")?;
    let signature = std::str::from_utf8(&text[..end]).ok().and_then(from_hex).context("no signature")?;
    let list = &text[end + 1..];
    is_ours(list, &signature)?;
    let news: News = serde_json::from_slice(list).context("the list of the new version")?;
    checked(&news)?;
    Ok(news)
}

fn checked(news: &News) -> Result<()> {
    ensure!(news.files.iter().any(|part| part.name == PROGRAM), "the list has no program");
    for part in &news.files {
        let mut names = Path::new(&part.name).components();
        ensure!(!part.name.is_empty() && names.all(|name| matches!(name, Component::Normal(_))), "a strange name");
        ensure!(from_hex(&part.sum).is_some_and(|sum| sum.len() == 32), "a strange sum");
        ensure!(part.size <= BIGGEST, "{} is too big", part.name);
    }
    Ok(())
}

impl Part {
    fn is(&self, file: &Path) -> bool {
        let right = fs::metadata(file).is_ok_and(|about| about.len() == self.size);
        right && sum_of(file).is_ok_and(|sum| sum.eq_ignore_ascii_case(&self.sum))
    }
}

fn sum_of(file: &Path) -> Result<String> {
    let (mut file, mut piece, mut sum) = (File::open(file)?, vec![0; 64 * 1024], Sum::new()?);
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(to_hex(&sum.done()?)),
            got => sum.add(&piece[..got])?,
        }
    }
}

/// `shiomi.exe` becomes `shiomi.exe.old`.
fn beside(file: &Path, word: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(word);
    name.into()
}

// ---- fetching

/// A file that never gets bigger than it said it would be.
struct Limited {
    file: File,
    left: u64,
}
impl Write for Limited {
    fn write(&mut self, piece: &[u8]) -> io::Result<usize> {
        self.left = self.left.checked_sub(piece.len() as u64).ok_or_else(|| io::Error::other("bigger than it said"))?;
        self.file.write_all(piece)?;
        Ok(piece.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn unpacked(file: &Path, size: u64, fill: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let mut unpack = ZlibDecoder::new(Limited { file: File::create(file)?, left: size });
    fill(&mut unpack)?;
    unpack.finish()?.file.sync_all()?;
    Ok(())
}

/// Looks for a new version and fetches it. `Said::CantWrite`: there is one, but it can't be put in.
fn look(places: &Places, own: u64, from: &str, stop: &AtomicBool) -> Result<Said> {
    let mut text = Vec::new();
    fetch(&format!("{from}/latest"), 256 * 1024, stop, &mut text)?;
    let news = understood(&text)?;
    if news.build <= own || news.build == places.state().bad {
        return Ok(Said::Nothing);
    }
    let other: Vec<&Part> = news.files.iter().filter(|part| !part.is(&places.own.join(&part.name))).collect();
    let try_out = places.own.join("shiomi.try");
    if fs::write(&try_out, b"").and_then(|()| fs::remove_file(&try_out)).is_err() {
        return Ok(Said::CantWrite);
    }
    if places.ready().is_some_and(|ready| ready.build == news.build) {
        return Ok(Said::Nothing);
    }
    fs::create_dir_all(&places.new)?;
    // What an older version has left there. What was fetched before a pause stays.
    for old in fs::read_dir(&places.new)?.flatten() {
        if !other.iter().any(|part| old.file_name() == *part.sum) {
            fs::remove_file(old.path())?;
        }
    }
    for part in &other {
        let file = places.new.join(&part.sum);
        if part.is(&file) {
            continue;
        }
        let address = format!("{from}/files/{}", part.sum);
        unpacked(&file, part.size, |to| fetch(&address, part.size + 64 * 1024, stop, to))
            .with_context(|| format!("fetch {}", part.name))?;
        ensure!(part.is(&file), "{} arrived damaged", part.name);
    }
    let ready = places.new.join("news.part");
    fs::write(&ready, &text)?;
    fs::rename(&ready, places.news())?;
    log::info!("version {} is ready for the next start, {} files are new", news.build, other.len());
    Ok(Said::Nothing)
}

// ---- putting it in

/// A new version that lies ready takes over: `true`, then this start has nothing left to do.
pub fn takes_over(paths: &Paths) -> bool {
    let (Some(own), Ok(places)) = (own().filter(|_| is_ours_to_do()), Places::new(paths)) else { return false };
    let newer = |news: &News| news.build > own && news.build != places.state().bad;
    let Some(news) = places.ready().filter(newer) else { return false };
    // After a crash of the app a game may still run through us. Its engine belongs to this version.
    if engine_is_left(&paths.run) {
        return false;
    }
    let put = put_in(&places, &news);
    // When a file can't be put in, that is not the fault of the new version. It is fetched again another day.
    let its_fault = put.is_ok();
    let Err(e) = put.and_then(|()| start(&places, &news)) else { return true };
    log::warn!("version {} does not run here, the old one goes on: {e:#}", news.build);
    put_back(&places, &news);
    if its_fault {
        places.keep(|state| state.bad = news.build);
    }
    _ = fs::remove_dir_all(&places.new);
    false
}

fn engine_is_left(run: &Path) -> bool {
    let engine = |entry: fs::DirEntry| entry.file_name().to_string_lossy().starts_with("engine-");
    fs::read_dir(run).is_ok_and(|all| all.flatten().any(engine))
}

/// The files change places. Windows lets a running program get another name, but not go away.
fn put_in(places: &Places, news: &News) -> Result<()> {
    // The program itself is the last one: until then the old one is whole and can start.
    let mut parts: Vec<&Part> = news.files.iter().filter(|part| !part.is(&places.own.join(&part.name))).collect();
    parts.sort_by_key(|part| part.name == PROGRAM);
    for part in &parts {
        let (from, to) = (places.new.join(&part.sum), beside(&places.own.join(&part.name), ".new"));
        ensure!(part.is(&from), "{} is damaged", part.name);
        fs::create_dir_all(to.parent().context("a strange name")?)?;
        fs::copy(&from, &to).with_context(|| format!("copy {}", part.name))?;
    }
    for part in &parts {
        let file = places.own.join(&part.name);
        let old = beside(&file, ".old");
        if file.exists() {
            _ = fs::remove_file(&old);
            moved(&file, &old).with_context(|| format!("put {} aside", part.name))?;
        }
        moved(&beside(&file, ".new"), &file).with_context(|| format!("put in {}", part.name))?;
    }
    Ok(())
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

fn put_back(places: &Places, news: &News) {
    for part in &news.files {
        let file = places.own.join(&part.name);
        let (old, new) = (beside(&file, ".old"), beside(&file, ".new"));
        _ = fs::remove_file(new);
        if !old.exists() {
            continue;
        }
        _ = fs::remove_file(&file);
        if let Err(e) = moved(&old, &file) {
            log::error!("{} of the old version could not come back: {e}", part.name);
        }
    }
}

/// Starts the new version and waits until it says that it runs.
fn start(places: &Places, news: &News) -> Result<()> {
    /// It lives on when we end.
    const DETACHED: u32 = 0x0000_0008;
    _ = fs::remove_file(&places.runs);
    let words = std::env::args_os().skip(1);
    let mut new =
        Command::new(places.own.join(PROGRAM)).args(words).env(TAKES_OVER, "1").creation_flags(DETACHED).spawn()?;
    // The person started us, so the new one may come to the front in our place.
    _ = unsafe { AllowSetForegroundWindow(new.id()) };
    let begun = Instant::now();
    let why = loop {
        if fs::read_to_string(&places.runs).is_ok_and(|text| text == news.build.to_string()) {
            return Ok(());
        }
        if let Some(code) = new.try_wait()? {
            break format!("it ended at once: {code}");
        }
        if begun.elapsed() > Duration::from_secs(60) {
            break "it says nothing".into();
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    _ = new.kill();
    _ = new.wait();
    bail!(why)
}

/// The new version says that it runs, and clears away what is not needed any more.
fn says_it_runs(places: &Places, own: u64) {
    if places.ready().is_some_and(|news| news.build == own) {
        places.keep(|state| state.came = own);
        if let Err(e) = fs::write(&places.runs, own.to_string()) {
            log::warn!("could not say that the new version runs: {e}");
        }
    }
}

fn clear(places: &Places, own: u64) {
    if let Some(news) = places.ready().filter(|news| news.build <= own) {
        let left = |part: &&Part| {
            let old = beside(&places.own.join(&part.name), ".old");
            old.exists() && fs::remove_file(old).is_err()
        };
        // An engine of the old version may still be at work. Then it is the turn of the next start.
        if news.files.iter().filter(left).count() == 0 {
            _ = fs::remove_dir_all(&places.new);
            _ = fs::remove_file(&places.runs);
        }
    }
}

// ---- in the running app

fn came(places: &Places, own: u64) -> Said {
    if places.state().came == own { Said::Came(own) } else { Said::Nothing }
}

/// Looks once a day, as long as the person wants it.
pub fn begin(cx: &mut App) {
    let (Some(own), Ok(places)) = (own().filter(|_| is_ours_to_do()), Places::new(&cx.store().paths)) else { return };
    let places = Arc::new(places);
    let from = std::env::var("SHIOMI_UPDATES").unwrap_or_else(|_| PLACE.into());
    cx.set_global(Line(came(&places, own)));
    cx.spawn(async move |cx| {
        let wait = |seconds| cx.background_executor().timer(Duration::from_secs(seconds));
        // A version that breaks when its window opens has not run.
        wait(2).await;
        says_it_runs(&places, own);
        cx.update(|cx| cx.set_global(Line(came(&places, own))));
        wait(20).await;
        cx.background_executor()
            .spawn({
                let places = places.clone();
                async move { clear(&places, own) }
            })
            .await;
        loop {
            let due = |cx: &mut App| {
                let since = now().abs_diff(places.state().looked);
                cx.store().kept.settings.update && since >= DAY && !engines::get(cx).any_game()
            };
            if !cx.update(due) {
                wait(60).await;
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let work = cx.background_executor().spawn({
                let (places, from, stop) = (places.clone(), from.clone(), stop.clone());
                async move { look(&places, own, &from, &stop) }
            });
            // A game that begins meanwhile needs the way to the internet and the computer for itself.
            let watch = cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if cx.update(|cx| engines::get(cx).any_game() || !cx.store().kept.settings.update) {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
            });
            let how = work.await;
            drop(watch);
            match how {
                Ok(said) => {
                    places.keep(|state| state.looked = now());
                    if said != Said::Nothing {
                        cx.update(|cx| cx.set_global(Line(said)));
                    }
                }
                Err(e) => {
                    log::info!("no new version this time: {e:#}");
                    wait(15 * 60).await;
                }
            }
        }
    })
    .detach();
}

/// The person switched it on or off.
pub fn changed(on: bool, cx: &mut App) {
    let Ok(places) = Places::new(&cx.store().paths) else { return };
    // Nothing that was fetched before may come in now, except this version itself, which still clears up.
    if !on && places.ready().is_some_and(|news| Some(news.build) > own()) {
        _ = fs::remove_dir_all(&places.new);
    }
}

/// What stands below the switch.
pub fn line(cx: &App) -> Option<SharedString> {
    match cx.try_global::<Line>()?.0 {
        Said::Nothing => None,
        Said::Came(build) => {
            Some(tf("Updated to the version of {}.", &[&date(build, cx.store().kept.settings.language)]).into())
        }
        Said::CantWrite => Some(
            shiomi_look::t("There is a new version, but Shiomi can’t change its own folder. Put the folder somewhere else, or download it again.").into(),
        ),
    }
}

/// `202612301405` as a person writes it.
fn date(build: u64, language: Language) -> String {
    let part = |by: u64, most: u64| (build / by % most) as u16;
    let day = SYSTEMTIME {
        wYear: part(100_000_000, 10_000),
        wMonth: part(1_000_000, 100),
        wDay: part(10_000, 100),
        ..Default::default()
    };
    let (place, form) = match language {
        Language::English => (w!("en-GB"), w!("d MMMM yyyy")),
        Language::Spanish => (w!("es-ES"), w!("d 'de' MMMM 'de' yyyy")),
    };
    let mut text = [0; 80];
    let long = unsafe {
        GetDateFormatEx(place, ENUM_DATE_FORMATS_FLAGS(0), Some(&day), form, Some(&mut text), PCWSTR::null())
    };
    String::from_utf16_lossy(&text[..(long as usize).saturating_sub(1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with an old version, and a new one that lies ready.
    fn ready(name: &str) -> (Places, News) {
        let all = std::env::temp_dir().join(format!("shiomi-update-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&all);
        let places = Places::of(all.join("own"), &all.join("data"));
        fs::create_dir_all(&places.own).unwrap();
        fs::create_dir_all(&places.new).unwrap();
        for (name, text) in [(PROGRAM, "old app"), ("engine.exe", "old engine"), ("READ ME.txt", "the same")] {
            fs::write(places.own.join(name), text).unwrap();
        }
        let part = |(name, text): (&str, &str)| {
            let sum = to_hex(&super::super::sums::of(text.as_bytes()).unwrap());
            fs::write(places.new.join(&sum), text).unwrap();
            Part { name: name.into(), size: text.len() as u64, sum }
        };
        let texts = [
            (PROGRAM, "new app"),
            ("engine.exe", "new engine"),
            ("READ ME.txt", "the same"),
            ("licences/new.txt", "one more"),
        ];
        let news = News { build: 2, files: texts.map(part).into() };
        (places, news)
    }
    fn text(places: &Places, name: &str) -> String {
        fs::read_to_string(places.own.join(name)).unwrap_or_else(|_| "none".into())
    }
    /// A scanner has the program open for a moment, in a way that lets nobody move it.
    #[test]
    fn a_file_that_is_held_for_a_moment_is_put_in_too() {
        use std::os::windows::fs::OpenOptionsExt;
        let (places, news) = ready("held");
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(places.own.join(PROGRAM)).unwrap();
        let scanner = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        put_in(&places, &news).unwrap();
        scanner.join().unwrap();
        assert_eq!(text(&places, PROGRAM), "new app");
        away(&places);
    }

    fn away(places: &Places) {
        fs::remove_dir_all(places.own.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_new_files_come_in_and_the_old_ones_come_back() {
        let (places, news) = ready("swap");
        put_in(&places, &news).unwrap();
        assert_eq!((text(&places, PROGRAM), text(&places, "engine.exe")), ("new app".into(), "new engine".into()));
        assert_eq!(
            (text(&places, "licences/new.txt"), text(&places, "shiomi.exe.old")),
            ("one more".into(), "old app".into())
        );
        assert!(!places.own.join("READ ME.txt.old").exists(), "what is the same stays where it is");
        put_back(&places, &news);
        assert_eq!((text(&places, PROGRAM), text(&places, "engine.exe")), ("old app".into(), "old engine".into()));
        assert!(!places.own.join("shiomi.exe.old").exists());
        away(&places);
    }

    #[test]
    fn a_stop_in_the_middle_can_be_undone() {
        let (places, news) = ready("middle");
        // The computer went off after the engine and before the program.
        put_in(&places, &news).unwrap();
        fs::remove_file(places.own.join(PROGRAM)).unwrap();
        fs::rename(places.own.join("shiomi.exe.old"), places.own.join(PROGRAM)).unwrap();
        put_in(&places, &news).unwrap();
        assert_eq!((text(&places, PROGRAM), text(&places, "engine.exe.old")), ("new app".into(), "old engine".into()));
        put_back(&places, &news);
        assert_eq!((text(&places, PROGRAM), text(&places, "engine.exe")), ("old app".into(), "old engine".into()));
        away(&places);
    }

    #[test]
    fn a_damaged_file_changes_nothing() {
        let (places, news) = ready("damaged");
        fs::write(places.new.join(&news.files[1].sum), "bad engine").unwrap();
        assert!(put_in(&places, &news).is_err());
        put_back(&places, &news);
        assert_eq!((text(&places, PROGRAM), text(&places, "engine.exe")), ("old app".into(), "old engine".into()));
        assert!(!places.own.join("shiomi.exe.new").exists());
        away(&places);
    }

    #[test]
    fn strange_lists_are_not_taken() {
        let (places, news) = ready("strange");
        away(&places);
        checked(&news).unwrap();
        for name in ["", "../x", "C:\\x", "/x", "a/../../x", "."] {
            let mut strange = news.clone();
            strange.files[1].name = name.into();
            assert!(checked(&strange).is_err(), "{name}");
        }
        assert!(checked(&News { build: 3, files: Vec::new() }).is_err());
        assert!(understood(b"").is_err() && understood(b"00\n{}").is_err());
        let list = serde_json::to_vec(&news).unwrap();
        assert!(understood(&[b"ab".repeat(64), b"\n".to_vec(), list].concat()).is_err(), "nobody signed it");
    }

    #[test]
    fn packed_files_come_out_whole_and_never_too_big() {
        let file = std::env::temp_dir().join(format!("shiomi-packed-{}", std::process::id()));
        let mut pack = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        pack.write_all(&[7; 100_000]).unwrap();
        let packed = pack.finish().unwrap();
        unpacked(&file, 100_000, |to| Ok(to.write_all(&packed)?)).unwrap();
        assert_eq!(fs::read(&file).unwrap(), [7; 100_000]);
        assert!(unpacked(&file, 99_999, |to| Ok(to.write_all(&packed)?)).is_err());
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn dates_are_written_as_people_do() {
        assert_eq!(date(202612301405, Language::English), "30 December 2026");
        assert_eq!(date(202601020000, Language::Spanish), "2 de enero de 2026");
        assert!(from_steam(Path::new(r"D:\Games\SteamApps\common\Shiomi\shiomi.exe")));
        assert!(!from_steam(Path::new(r"C:\Users\a\Downloads\Shiomi\shiomi.exe")));
        assert_eq!(&marked(Some("202612301405")), b"shiomi-build:202612301405;");
    }
}
