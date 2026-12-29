//! Starts the engine's program and talks to it. The engine is a process of its own: when the program that started it
//! ends or crashes, the game goes on, and `join` finds it again.
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::Shutdown,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};

use crate::{
    system::{self, PROGRAM, Socket},
    talk::{self, Event, Keys, Options, Order},
    wish::Wish,
};

/// So long an engine may need for its first word.
const START_TIME: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 15 });
const PICTURE_TIME: Duration = Duration::from_secs(5);
/// When an engine broke, a new one takes over after so many milliseconds. The driver of a graphics card can need some
/// seconds until it works again.
const PAUSES: [u64; 4] = if cfg!(test) { [1, 1, 1, 1] } else { [50, 1000, 3000, 6000] };
/// So often in ten minutes. After that something is really wrong.
const MOST: usize = 6;
const LONG_AGO: Duration = Duration::from_secs(600);

/// Settings that send programs to the desktop's own Wayland server, and what leads them back to the X server of our
/// screen.
const BACK_TO_X11: [(&str, &str); 7] = [
    ("GDK_BACKEND", "x11"),
    ("QT_QPA_PLATFORM", "xcb"),
    ("SDL_VIDEODRIVER", "x11"),
    ("SDL_VIDEO_DRIVER", "x11"),
    ("CLUTTER_BACKEND", "x11"),
    ("ELECTRON_OZONE_PLATFORM_HINT", "x11"),
    ("PROTON_ENABLE_WAYLAND", "0"),
];

/// A game must not go to Wayland, or our screen stays empty. `is_set`: has its environment a setting of this name?
/// `Engine::environment` has this already for a game that gets the same environment as the engine. A game with another
/// one needs it too.
pub fn led_back(is_set: impl Fn(&str) -> bool) -> impl Iterator<Item = (String, String)> {
    let changed = BACK_TO_X11.into_iter().filter(move |(name, _)| is_set(name));
    changed.map(|(name, value)| (name.into(), value.into()))
}

/// A running engine with the small screen for one game.
pub struct Engine {
    folder: PathBuf,
    environment: BTreeMap<String, String>,
    line: Arc<Line>,
    /// Answers to `picture` go here instead of to the receiver of all events.
    pictures: Mutex<Receiver<(String, u32, u32)>>,
    count: AtomicU64,
}

/// The way to the engine, and what it was told. That is for a new one that has to take over.
struct Line {
    socket: Mutex<Socket>,
    told: Mutex<Told>,
}

#[derive(Default)]
struct Told {
    wish: Option<Wish>,
    keys: Option<Keys>,
    speed: bool,
    /// If it breaks, a new one takes over: it lies over a game that goes on without it, and nobody asked it to end.
    goes_on: bool,
}

/// An engine that answers.
struct Open {
    socket: Socket,
    lines: BufReader<Socket>,
    environment: BTreeMap<String, String>,
}

/// Plain RGBA dots, row by row from the top.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Engine {
    /// Starts the engine. When this returns, a game can be started with `environment()`, or the picture lies over the
    /// window of `Options::window` already. An error is a plain reason why it cannot work here. Then the game runs
    /// without the engine.
    pub fn start(options: &Options) -> Result<(Engine, Receiver<Event>)> {
        Self::new(&options.folder, launch(options)?)
    }

    /// Finds an engine that already runs, for example after a restart of the app.
    pub fn join(folder: &Path) -> Result<(Engine, Receiver<Event>)> {
        Self::new(folder, open(folder)?)
    }

    fn new(folder: &Path, open: Open) -> Result<(Engine, Receiver<Event>)> {
        let goes_on = read_start(folder).is_ok_and(|options| options.window.is_some());
        let line = Line { socket: Mutex::new(open.socket), told: Mutex::new(Told { goes_on, ..Told::default() }) };
        let line = Arc::new(line);
        let (events, all) = mpsc::channel();
        let (picture, pictures) = mpsc::channel();
        let (theirs, place) = (line.clone(), folder.to_owned());
        let hear = move || listen(open.lines, &theirs, &place, &events, &picture);
        thread::Builder::new().name("engine events".into()).spawn(hear)?;
        let engine = Engine {
            folder: folder.to_owned(),
            environment: open.environment,
            line,
            pictures: Mutex::new(pictures),
            count: AtomicU64::new(0),
        };
        Ok((engine, all))
    }

    /// Give all of this to the game, in place of the same names of your own environment. `DISPLAY` is the game's
    /// screen. The rest is for typing Japanese and keeps programs away from the desktop's own Wayland server.
    pub fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }
    /// `DISPLAY` alone, for a program that builds a wall around the game.
    pub fn display(&self) -> &str {
        self.environment.get("DISPLAY").map_or("", String::as_str)
    }
    pub fn wish(&self, wish: &Wish) -> Result<()> {
        self.send(&Order::Wish(wish.clone()))
    }
    pub fn keys(&self, keys: &Keys) -> Result<()> {
        self.send(&Order::Keys(keys.clone()))
    }
    /// Makes our window small, as its button does.
    pub fn minimise(&self) -> Result<()> {
        self.send(&Order::Minimise)
    }
    /// Brings our window to the front, with the desktop's permission for it (an activation token).
    pub fn front(&self, token: &str) -> Result<()> {
        self.send(&Order::Front(token.into()))
    }
    /// Asks the game to close, as the X button of its window does.
    pub fn close(&self) -> Result<()> {
        self.send(&Order::Close)
    }
    /// Ends the engine at once. A game on a screen of its own ends too, one that ran before goes on.
    pub fn stop(&self) -> Result<()> {
        self.send(&Order::Stop)
    }
    /// Once a second `Event::Speed`, or no longer.
    pub fn speed(&self, on: bool) -> Result<()> {
        self.send(&Order::Speed(on))
    }

    /// The game's own picture without the pointer, or with `shown` the picture as it stands in our window. This waits
    /// for the graphics card, so do not call it on a thread that draws.
    pub fn picture(&self, shown: bool) -> Result<Picture> {
        let answers = self.pictures.lock().unwrap_or_else(|e| e.into_inner());
        let file = format!("picture-{}-{}", std::process::id(), self.count.fetch_add(1, Ordering::Relaxed));
        self.send(&Order::Picture { shown, file: file.clone() })?;
        let end = Instant::now() + PICTURE_TIME;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let (name, w, h) = answers.recv_timeout(left).context("the engine sent no picture")?;
            // An answer to an older question that came too late.
            if name != file {
                continue;
            }
            ensure!(w > 0 && h > 0, "the game has no picture yet");
            let path = self.folder.join(&file);
            let rgba = fs::read(&path).context("the picture");
            let _ = fs::remove_file(&path);
            let rgba = rgba?;
            ensure!(rgba.len() as u64 == u64::from(w) * u64::from(h) * 4, "the picture has the wrong size");
            return Ok(Picture { w, h, rgba });
        }
    }

    fn send(&self, order: &Order) -> Result<()> {
        let mut told = lock(&self.line.told);
        match order {
            Order::Wish(wish) => told.wish = Some(wish.clone()),
            Order::Keys(keys) => told.keys = Some(keys.clone()),
            Order::Speed(on) => told.speed = *on,
            Order::Stop => told.goes_on = false,
            _ => {}
        }
        let sent = write(&mut lock(&self.line.socket), order);
        // When the engine just broke, the new one gets these at its start.
        let kept = matches!(order, Order::Wish(_) | Order::Keys(_) | Order::Speed(_));
        if kept && told.goes_on { Ok(()) } else { sent }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Nobody would hear of a new one.
        lock(&self.line.told).goes_on = false;
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn write(socket: &mut Socket, order: &Order) -> Result<()> {
    let mut line = serde_json::to_vec(order)?;
    line.push(b'\n');
    socket.write_all(&line).context("the engine does not answer")
}

fn read_start(folder: &Path) -> Result<Options> {
    let text = fs::read(folder.join(talk::START)).context("the start file")?;
    let options: Options = serde_json::from_slice(&text).context("the start file")?;
    Ok(Options { folder: folder.to_owned(), ..options })
}

/// Starts the program and waits until it answers.
fn launch(options: &Options) -> Result<Open> {
    ensure!(options.folder.is_dir(), "the folder {} does not exist", options.folder.display());
    let own = options.window.is_none();
    ensure!(!own || system::OWN_SCREEN, "a game can't have a screen of its own on this system");
    ensure!(!own || system::has_own_screens(), "a screen of its own for a game needs a desktop with Wayland");
    let _ = fs::remove_file(options.folder.join(talk::SOCKET));
    fs::write(options.folder.join(talk::START), serde_json::to_vec(options)?).context("the start file")?;
    let log = fs::File::create(options.folder.join(talk::LOG)).context("the log file")?;
    let program = options.program.clone().unwrap_or_else(find_program);
    let mut command = Command::new(&program);
    command
        .arg(if options.window.is_some() { "above" } else { "inside" })
        .arg(&options.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .envs(system::card_setting(options.card.as_deref()))
        .envs(&options.driver)
        .envs(options.token.as_ref().map(|token| ("XDG_ACTIVATION_TOKEN", token)));
    let mut child =
        system::apart(&mut command).spawn().with_context(|| format!("{} could not be started", program.display()))?;
    let end = Instant::now() + START_TIME;
    let result = loop {
        if let Ok(open) = open(&options.folder) {
            break Ok(open);
        }
        if let Some(status) = child.try_wait()? {
            break Err(anyhow::anyhow!("{}", why(&options.folder, &format!("the engine ended at once ({status})"))));
        }
        if Instant::now() > end {
            let _ = child.kill();
            break Err(anyhow::anyhow!("{}", why(&options.folder, "the engine did not get ready")));
        }
        thread::sleep(Duration::from_millis(15));
    };
    wait_for(child);
    result
}

/// Talks to an engine that runs.
fn open(folder: &Path) -> Result<Open> {
    let socket = Socket::connect(folder.join(talk::SOCKET)).context("no engine runs here")?;
    // The limit is only for the first word. On Windows each copy of a socket has a limit of its own.
    let reader = socket.try_clone()?;
    reader.set_read_timeout(Some(START_TIME))?;
    let mut lines = BufReader::new(reader);
    let first = read(&mut lines)?.context("the engine ended")?;
    let Event::Ready { environment } = first else { bail!("the engine said something unexpected first") };
    lines.get_ref().set_read_timeout(None)?;
    Ok(Open { socket, lines, environment })
}

/// Beside our own program first, so that an app always uses the engine it came with.
pub fn find_program() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|own| Some(own.parent()?.join(PROGRAM)));
    beside.filter(|path| path.is_file()).unwrap_or_else(|| PROGRAM.into())
}

/// The engine writes its reason as the last line of its log.
fn why(folder: &Path, otherwise: &str) -> String {
    let log = fs::read_to_string(folder.join(talk::LOG)).unwrap_or_default();
    let reason = log.lines().rev().find_map(|line| line.split_once("cannot work: ").map(|(_, why)| why.to_owned()));
    reason.unwrap_or_else(|| otherwise.to_owned())
}

/// Collects the ended program, otherwise it stays in the list of processes as a dead entry.
fn wait_for(mut child: Child) {
    let _ = thread::Builder::new().name("engine end".into()).spawn(move || child.wait());
}

fn read(lines: &mut BufReader<Socket>) -> Result<Option<Event>> {
    let mut line = String::new();
    if lines.take(talk::LONGEST).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    serde_json::from_str(&line).context("a message of the engine").map(Some)
}

fn listen(
    mut lines: BufReader<Socket>,
    line: &Line,
    folder: &Path,
    events: &Sender<Event>,
    pictures: &Sender<(String, u32, u32)>,
) {
    let mut before = Vec::new();
    loop {
        let event = match read(&mut lines) {
            Ok(Some(event)) => event,
            // A message of a newer engine that we do not know.
            Err(e) if e.downcast_ref::<std::io::Error>().is_none() => continue,
            Ok(None) | Err(_) => match take_over(line, folder, &mut before) {
                Ok(new) => {
                    lines = new;
                    continue;
                }
                Err(why) => {
                    lock(&line.told).goes_on = false;
                    let _ = events.send(Event::Ended(why));
                    return;
                }
            },
        };
        if let Event::Wished(wish) = &event {
            lock(&line.told).wish = Some(wish.clone());
        }
        let last = matches!(event, Event::Ended(_));
        if last {
            // The engine waits for this sign that everybody heard its last words.
            let _ = lock(&line.socket).shutdown(Shutdown::Both);
        }
        let gone = match event {
            Event::Picture { file, w, h } => pictures.send((file, w, h)).is_err(),
            event => events.send(event).is_err(),
        };
        if gone || last {
            return;
        }
    }
}

/// The engine broke, or the driver of the graphics card took it along. A game that ran before it goes on, so a new engine
/// can lie over it. `before`: when that happened the last times. An error is what `Event::Ended` says.
fn take_over(line: &Line, folder: &Path, before: &mut Vec<Instant>) -> Result<BufReader<Socket>, Option<String>> {
    let mut why = String::from("The picture program stopped unexpectedly.");
    before.retain(|at| at.elapsed() < LONG_AGO);
    let _ = fs::rename(folder.join(talk::LOG), folder.join(talk::LOG_BEFORE));
    for pause in PAUSES {
        if !lock(&line.told).goes_on || before.len() >= MOST {
            break;
        }
        thread::sleep(Duration::from_millis(pause));
        before.push(Instant::now());
        match again(line, folder) {
            Ok(lines) => return Ok(lines),
            // The game ended at the same moment, and with that everything is as it should be.
            Err(e) if e.to_string() == talk::GAME_IS_GONE => return Err(None),
            Err(e) => why = format!("The picture program stopped unexpectedly, and a new one could not start: {e:#}"),
        }
    }
    Err(Some(why))
}

fn again(line: &Line, folder: &Path) -> Result<BufReader<Socket>> {
    let mut options = read_start(folder)?;
    {
        let told = lock(&line.told);
        options.wish = told.wish.clone().unwrap_or(options.wish);
        options.keys = told.keys.clone().unwrap_or(options.keys);
        // The desktop's permission counts only once.
        options.token = None;
    }
    let mut open = launch(&options)?;
    // Whoever sends something waits here until the new engine can hear it.
    let told = lock(&line.told);
    for order in [
        told.wish.clone().filter(|wish| *wish != options.wish).map(Order::Wish),
        told.keys.clone().filter(|keys| *keys != options.keys).map(Order::Keys),
        told.speed.then_some(Order::Speed(true)),
        (!told.goes_on).then_some(Order::Stop),
    ] {
        order.map(|order| write(&mut open.socket, &order)).transpose()?;
    }
    *lock(&line.socket) = open.socket;
    Ok(open.lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the played engine behaves.
    const PLAYS: &str = "SHIOCORE_TEST_ENGINE";
    const WAIT: Duration = Duration::from_secs(20);

    /// The tests below start this same program as the engine: `program above FOLDER`, or `inside`. Then this test runs in it,
    /// because its name has that word.
    #[test]
    fn above_and_inside_are_played_here() {
        let Ok(plays) = std::env::var(PLAYS) else { return };
        let folder = PathBuf::from(std::env::args().nth(2).unwrap());
        let options = read_start(&folder).unwrap();
        let starts = fs::read_to_string(folder.join("starts")).unwrap_or_default();
        fs::write(folder.join("starts"), starts.clone() + "x").unwrap();
        if plays == "the game ends too" && !starts.is_empty() {
            // Not with `eprintln`, because a test keeps that for itself.
            writeln!(std::io::stderr(), "[    0.001] cannot work: {}", talk::GAME_IS_GONE).unwrap();
            std::process::exit(1);
        }
        let door = system::Listener::bind(folder.join(talk::SOCKET)).unwrap();
        let (mut way, _) = door.accept().unwrap();
        let mut say = {
            let mut way = way.try_clone().unwrap();
            move |event: &Event| way.write_all((serde_json::to_string(event).unwrap() + "\n").as_bytes()).unwrap()
        };
        say(&Event::Ready { environment: BTreeMap::new() });
        say(&Event::Wished(options.wish));
        if plays == "breaks always" {
            // Windows throws away what nobody has read when a program ends.
            thread::sleep(Duration::from_millis(50));
            std::process::exit(3);
        }
        for line in BufReader::new(&mut way).lines() {
            match serde_json::from_str(&line.unwrap()).unwrap() {
                Order::Wish(wish) => say(&Event::Wished(wish)),
                Order::Close => std::process::exit(3),
                Order::Stop => {
                    say(&Event::Ended(None));
                    std::process::exit(0);
                }
                _ => {}
            }
        }
    }

    fn options(plays: &str) -> Options {
        let folder = format!("shiocore-{}-{}", std::process::id(), plays.replace(' ', "-"));
        let folder = std::env::temp_dir().join(folder);
        fs::create_dir_all(&folder).unwrap();
        let driver = BTreeMap::from([(PLAYS.into(), plays.into())]);
        Options { folder, window: Some(7), program: std::env::current_exe().ok(), driver, ..Options::default() }
    }
    fn next(events: &Receiver<Event>) -> Event {
        events.recv_timeout(WAIT).unwrap()
    }
    /// How often the engine was started.
    fn starts(options: &Options) -> usize {
        let starts = fs::read_to_string(options.folder.join("starts")).unwrap();
        fs::remove_dir_all(&options.folder).unwrap();
        starts.len()
    }

    #[test]
    fn a_new_engine_takes_over_and_knows_the_last_wish() {
        let options = options("breaks when it closes");
        let (engine, events) = Engine::start(&options).unwrap();
        assert_eq!(next(&events), Event::Wished(options.wish.clone()));
        let wish = Wish { on: true, sharpness: 0.7, ..Wish::default() };
        engine.wish(&wish).unwrap();
        assert_eq!(next(&events), Event::Wished(wish.clone()));
        engine.close().unwrap();
        assert_eq!(next(&events), Event::Wished(wish), "this comes from the new one");
        let wish = Wish { full_screen: true, ..Wish::default() };
        engine.wish(&wish).unwrap();
        assert_eq!(next(&events), Event::Wished(wish), "and it hears us");
        engine.stop().unwrap();
        assert_eq!(next(&events), Event::Ended(None));
        assert!(options.folder.join(talk::LOG_BEFORE).is_file());
        assert_eq!(starts(&options), 2);
    }

    #[test]
    fn an_engine_that_is_quiet_for_long_is_not_broken() {
        let options = options("has nothing to say");
        let (engine, events) = Engine::start(&options).unwrap();
        assert_eq!(next(&events), Event::Wished(Wish::default()));
        assert!(events.recv_timeout(START_TIME + Duration::from_millis(500)).is_err(), "nothing happened");
        engine.stop().unwrap();
        assert_eq!(next(&events), Event::Ended(None));
        assert_eq!(starts(&options), 1);
    }

    #[test]
    fn an_engine_that_breaks_always_is_given_up() {
        let options = options("breaks always");
        let (_engine, events) = Engine::start(&options).unwrap();
        let ended = loop {
            if let Event::Ended(why) = next(&events) {
                break why;
            }
        };
        assert!(ended.is_some());
        assert_eq!(starts(&options), 1 + MOST);
    }

    #[test]
    fn a_game_that_ends_together_with_the_engine_is_no_fault() {
        let options = options("the game ends too");
        let (engine, events) = Engine::start(&options).unwrap();
        assert_eq!(next(&events), Event::Wished(Wish::default()));
        engine.close().unwrap();
        assert_eq!(next(&events), Event::Ended(None));
        assert_eq!(starts(&options), 2);
    }

    #[test]
    fn a_game_on_a_screen_of_its_own_is_gone_together_with_the_engine() {
        let options = Options { window: None, ..options("has the game in it") };
        if !system::OWN_SCREEN {
            return assert!(Engine::start(&options).is_err());
        }
        let (engine, events) = Engine::start(&options).unwrap();
        assert_eq!(next(&events), Event::Wished(Wish::default()));
        engine.close().unwrap();
        assert!(matches!(next(&events), Event::Ended(Some(_))));
        assert_eq!(starts(&options), 1);
    }
}
