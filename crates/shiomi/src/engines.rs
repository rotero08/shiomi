//! Runs ShioCore for every game that is big, or was big a moment ago.
use std::{
    collections::{BTreeMap, HashMap, HashSet, hash_map::Entry},
    fs,
    path::PathBuf,
    sync::{Arc, mpsc::Receiver},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use gpui::{App, AppContext, AsyncApp, Context, Entity, Global, Task};
use shiocore::{
    Engine, Event, Front, Keys, Monitor, OpenWindow, Speed, View, WindowSize, Wish,
    programs::{are_apart, file_name, is_shared},
};
use shiomi_look::{known, t, tf};

use crate::{
    bar,
    kept::{Bar, Fits, Game, Options, OwnScreen, Start},
    keys,
    paths::Which,
    pictures,
    steam::{self, Found},
    store::{Known, change, keep, tell, tell_bad, why},
    system::{
        Socket, WHAT_CAN_BE_BIG, desktop,
        launch::{self, Started},
        places::private,
    },
};

/// So long the engine waits after a game became normal. Then it goes, and with it its memory.
const PATIENCE: Duration = Duration::from_secs(60);
/// A game that is made big at its start gets this long to show its real window first.
const SETTLED: Duration = Duration::from_millis(1200);
/// After a key or a click the picture gets this long to change. If it did not, we say why.
const CHANGED: Duration = Duration::from_millis(1200);
/// And after this time more the engine has looked at the game's picture for sure.
const FOUND: Duration = Duration::from_millis(2500);
/// This file beside an engine holds the number of its game, so that a new Shiomi finds out what it is for.
const WHOSE: &str = "game";
/// A game that was started here gets this long to show its window. Some of them have a little program in front.
const COMES: Duration = Duration::from_secs(600);
/// Smaller windows at the start are no games yet, but messages and little menus.
const SMALLEST: (i32, i32) = (320, 240);

/// An engine at work.
pub struct Run {
    pub game: u64,
    /// The engine follows all windows with this class.
    class: String,
    pub engine: Arc<Engine>,
    pub on: bool,
    pub view: View,
    pub speed: Option<Speed>,
    /// Why a lighter filter works than the chosen one.
    pub lighter: Option<String>,
    /// The person showed or hid the bar with the key, whatever the options say.
    pub bar: Option<bool>,
    /// The game was started by us, on a small screen of its own.
    pub own_screen: bool,
    /// It held the whole screen for itself the last time that somebody could have seen our picture. While a person reads
    /// that here, such a game is put away.
    pub held: bool,
    /// An engine from before a new start of Shiomi. Until its first view we don't know whether the game is big.
    unknown: bool,
    folder: PathBuf,
    sent: Wish,
    _hear: Task<()>,
    _rest: Task<()>,
}

#[derive(Default)]
pub struct Engines {
    runs: Vec<Run>,
    /// The games whose engine is just starting, and its folder if it lies over a game that runs already.
    starting: HashMap<u64, Option<PathBuf>>,
    /// The window in front. None: one that can't be made big.
    pub front: Option<OpenWindow>,
    /// Somebody has told us which one that is. This needs a moment after our start.
    knows_front: bool,
    /// What the person wanted before that.
    wanted: Option<fn(&mut App)>,
    /// All windows that can be made big.
    pub open: Vec<OpenWindow>,
    pub monitors: Vec<Monitor>,
    /// Games whose start was already seen, so that they are made big by themselves only once.
    seen: HashSet<(String, u32)>,
    /// Games that were started with our own button, and when. Their first window gets big as the person has chosen.
    begun: HashMap<u64, Instant>,
    /// Seconds until the window in front gets big.
    pub count: Option<u8>,
    number: u32,
    _count: Option<Task<()>>,
    _front: Option<Front>,
    quiet: Option<desktop::Quiet>,
}

struct Handle(Entity<Engines>);
impl Global for Handle {}

pub fn entity(cx: &App) -> Entity<Engines> {
    cx.global::<Handle>().0.clone()
}
pub fn get(cx: &App) -> &Engines {
    cx.global::<Handle>().0.read(cx)
}

impl Engines {
    pub fn run(&self, game: u64) -> Option<&Run> {
        self.runs.iter().find(|run| run.game == game)
    }
    /// Does a game run through us? It counts until it is closed, and at its normal size for as long as its engine waits
    /// (`PATIENCE`). After that we have nothing to do with the game any more.
    #[cfg(windows)]
    pub fn any_game(&self) -> bool {
        !self.starting.is_empty() || !self.runs.is_empty()
    }
    /// Was it started with our button, and is not big yet?
    fn was_begun(&self, game: u64) -> bool {
        self.begun.get(&game).is_some_and(|since| since.elapsed() < COMES)
    }
    /// The engine whose picture is in front.
    pub fn at_work(&self) -> Option<&Run> {
        self.runs.iter().find(|run| run.on && run.view.on && run.view.active)
    }
}

pub fn begin(cx: &mut App) {
    let engines = cx.new(|_| Engines::default());
    cx.set_global(Handle(engines));
    cx.observe(&cx.store_entity(), |_, cx| follow(cx)).detach();
    join_again(cx);
    look_at_old_commands(cx);
    cx.spawn(async move |cx| {
        let begun = cx.background_executor().spawn(async { shiocore::front(None) }).await;
        match begun {
            Ok((front, news)) => {
                let news = forward(news);
                cx.update(|cx| entity(cx).update(cx, |engines, _| engines._front = Some(front)));
                while let Ok(window) = news.recv().await {
                    cx.update(|cx| front_changed(window, cx));
                }
            }
            Err(e) => cx.update(|cx| tell_bad(cx, tf("The engine does not work here: {}", &[&why(&e)]))),
        }
    })
    .detach();
}

/// After a crash or a new start of Shiomi some engines may still be at work. They get to know us again.
fn join_again(cx: &mut App) {
    let Ok(folders) = fs::read_dir(&cx.store().paths.run) else { return };
    let ours = |name: &std::ffi::OsStr| name.to_string_lossy().starts_with("engine-");
    for folder in folders.flatten().filter(|entry| ours(&entry.file_name())).map(|entry| entry.path()) {
        let number = fs::read_to_string(folder.join(WHOSE)).ok().and_then(|text| text.trim().parse::<u64>().ok());
        let options = fs::read(folder.join(shiocore::talk::START)).ok();
        let options = options.and_then(|text| serde_json::from_slice::<shiocore::Options>(&text).ok());
        let game = number.filter(|id| cx.store().kept.game(*id).is_some());
        match (Engine::join(&folder), game, options) {
            (Ok((engine, events)), Some(id), Some(options)) => {
                log::info!("an engine from before is still at work");
                let own_screen = options.window.is_none();
                take_in(id, options.class, own_screen, folder, options.wish, engine, events, cx);
                with_quietly(id, cx, |run| run.unknown = true);
            }
            // Its game left the list. On a small screen of its own the game would end with the engine, so that one
            // stays.
            (Ok((engine, _)), _, options) => {
                if options.is_some_and(|options| options.window.is_some()) {
                    let _ = engine.stop();
                    let _ = fs::remove_dir_all(&folder);
                }
            }
            (Err(_), ..) => drop(fs::remove_dir_all(&folder)),
        }
    }
}

/// Everything ends in order when the app ends. The games go on.
pub fn stop_all(cx: &mut App) {
    entity(cx).update(cx, |engines, _| {
        for run in engines.runs.drain(..) {
            // A game on its own small screen would end with its engine, so that one stays.
            if !run.own_screen {
                let _ = run.engine.stop();
                let _ = fs::remove_dir_all(&run.folder);
            }
        }
        engines._front = None;
        engines.starting.drain().filter_map(|(_, folder)| folder).for_each(stop_early);
    });
}

/// This engine is on its way, but not in our hands yet. It would find out by itself that we are gone, only much later.
fn stop_early(folder: PathBuf) {
    for _ in 0..20 {
        if let Ok((engine, _)) = Engine::join(&folder) {
            let _ = engine.stop();
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = fs::remove_dir_all(&folder);
}

/// The library tells everything through a plain channel. Its thread waits there, and the app hears it as it likes.
fn forward<T: Send + 'static>(from: Receiver<T>) -> async_channel::Receiver<T> {
    let (tell, hear) = async_channel::unbounded();
    let forwarding = thread::Builder::new().name("news of an engine".into()).spawn(move || {
        for news in from {
            if tell.send_blocking(news).is_err() {
                return;
            }
        }
    });
    if let Err(e) = forwarding {
        log::error!("no thread for the engine: {e}");
    }
    hear
}

// ---- which window is in front ----

fn front_changed(window: Option<OpenWindow>, cx: &mut App) {
    let wanted = entity(cx).update(cx, |engines, cx| {
        engines.front = window.clone();
        engines.knows_front = true;
        cx.notify();
        engines.wanted.take()
    });
    look_again(cx);
    if let Some(wanted) = wanted {
        wanted(cx);
    }
    let Some(window) = window else { return };
    let game = cx.store().kept.find(&window).map(|game| (game.id, game.options.clone()));
    let mark = (window.class.clone(), window.process.unwrap_or(window.window));
    let new = entity(cx).update(cx, |engines, _| engines.seen.insert(mark));
    let Some((id, options)) = game.filter(|_| window.w >= SMALLEST.0 && window.h >= SMALLEST.1) else { return };
    if let Some(full) = full_at_start(&options, get(cx).was_begun(id), new) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SETTLED).await;
            cx.update(|cx| {
                let front = get(cx).front.clone().filter(|front| front.class == window.class);
                if let Some(front) = front
                    && run_of(&front, cx).is_none()
                {
                    make_big(front, Some(full), cx);
                }
            });
        })
        .detach();
    }
}

/// Does a game that just came get big by itself, and in full screen? Who starts it here has "Window" or "Full screen"
/// right beside the button, so that counts. `new`: we have not seen this start before.
fn full_at_start(options: &Options, by_us: bool, new: bool) -> Option<bool> {
    match options.start {
        _ if by_us => Some(options.wish.full_screen),
        Start::Normal => None,
        start => new.then_some(start == Start::Full),
    }
}

/// Asks which windows are open now.
pub fn look_again(cx: &mut App) {
    cx.spawn(async move |cx| {
        let open = cx.background_executor().spawn(async { shiocore::windows(None) }).await;
        cx.update(|cx| {
            entity(cx).update(cx, |engines, cx| match open {
                Ok(open) => {
                    engines.open = open;
                    cx.notify();
                }
                Err(e) => log::warn!("the open windows: {e:#}"),
            })
        });
    })
    .detach();
}

/// The open window of a game.
pub fn window_of(game: &Game, cx: &App) -> Option<OpenWindow> {
    let kept = &cx.store().kept;
    get(cx).open.iter().find(|window| kept.find(window).is_some_and(|its| its.id == game.id)).cloned()
}

/// The engine that looks after this window already. It follows all windows of its game, also those that the list does
/// not know.
fn run_of<'a>(window: &OpenWindow, cx: &'a App) -> Option<&'a Run> {
    let kept = &cx.store().kept;
    let game = kept.find(window).map(|game| game.id);
    let runs = || get(cx).runs.iter().filter(|run| !run.own_screen && run.class == window.class);
    let part = |run: &&Run| {
        let files = kept.game(run.game).and_then(|game| game.program.as_deref()).zip(window.program.as_deref());
        !files.is_some_and(|(mine, its)| is_shared(&run.class, mine) && are_apart(mine, its))
    };
    runs().find(|run| Some(run.game) == game).or_else(|| runs().find(part))
}

pub fn is_running(game: &Game, cx: &App) -> bool {
    get(cx).run(game.id).is_some_and(|run| run.own_screen) || window_of(game, cx).is_some()
}

// ---- big and normal again ----

/// What the key does: the game in front gets big, or normal again.
pub fn toggle_front(cx: &mut App) {
    if let Some(run) = get(cx).runs.iter().find(|run| run.own_screen && run.view.active) {
        let (game, on) = (run.game, !run.on);
        return set_on(game, on, cx);
    }
    match get(cx).front.clone() {
        Some(window) => toggle(window, None, cx),
        None if !get(cx).knows_front => wait_for_front(toggle_front, cx),
        None => desktop::notify(t("This window can't be made big"), t(WHAT_CAN_BE_BIG), cx),
    }
}

/// Does it as soon as we know which window is in front.
fn wait_for_front(then: fn(&mut App), cx: &mut App) {
    entity(cx).update(cx, |engines, _| engines.wanted = Some(then));
}

/// Between full screen and a window. A game that is normal gets big in full screen.
pub fn toggle_full(cx: &mut App) {
    let now = get(cx).runs.iter().find(|run| run.on && run.view.active).map(|run| run.game);
    match now {
        Some(game) => set_full(game, None, cx),
        None if !get(cx).knows_front => wait_for_front(toggle_full, cx),
        None => {
            if let Some(window) = get(cx).front.clone() {
                toggle(window, Some(true), cx)
            }
        }
    }
}

/// None: the other one.
pub fn set_full(game: u64, full: Option<bool>, cx: &mut App) {
    keep_full(game, full, cx);
    explain(game, cx);
}

fn keep_full(game: u64, full: Option<bool>, cx: &mut App) {
    keep(cx, |kept| {
        if let Some(game) = kept.game_mut(game) {
            let wish = &mut game.options.wish;
            wish.full_screen = full.unwrap_or(!wish.full_screen);
        }
    });
}

/// Sometimes a key or a click changes nothing that can be seen. Then the person hears why.
fn explain(id: u64, cx: &mut App) {
    let why = move |cx: &mut App| {
        let run = get(cx).run(id).filter(|run| run.on && !run.own_screen)?;
        nothing_new(&run.view, &cx.store().kept.game(id)?.options.wish)
    };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(CHANGED).await;
        // The engine needs some pictures until it knows whether a game stretches them by itself.
        if cx.update(why) == Some(Why::Fills) {
            cx.background_executor().timer(FOUND).await;
        }
        cx.update(|cx| {
            let Some(why) = why(cx) else { return };
            tell(cx, why.text());
            if get(cx).run(id).is_some_and(|run| run.held) {
                // Nobody sees that now. Windows keeps its own messages until the game is away.
                desktop::notify(t("The game could not be made big"), why.text(), cx);
            }
        });
    })
    .detach();
}

/// Why the picture looks as before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The game draws every dot of the screen by itself.
    Fills,
    /// The person wants a window, but the game covers the screen. Or it holds the screen for itself, so that nobody could
    /// see our picture at all.
    Covers,
}

impl Why {
    pub fn text(self) -> &'static str {
        t(match self {
            Self::Fills => {
                "This game fills the screen by itself, so nothing is left to enlarge. If its own options have a window, choose that first."
            }
            Self::Covers => "The game itself is in full screen. Choose the window in its own options first.",
        })
    }
}

fn nothing_new(view: &View, wish: &Wish) -> Option<Why> {
    if view.held {
        return Some(Why::Covers);
    }
    if !view.open || !view.full_screen {
        return None;
    }
    if wish.full_screen {
        return (view.times() < 1.05).then_some(Why::Fills);
    }
    let (w, h) =
        (view.own.0 + (wish.cut.left + wish.cut.right) as i32, view.own.1 + (wish.cut.top + wish.cut.bottom) as i32);
    let covers = w >= view.window.0 && h >= view.window.1;
    covers.then_some(Why::Covers)
}

fn toggle(window: OpenWindow, full: Option<bool>, cx: &mut App) {
    match run_of(&window, cx).map(|run| (run.game, run.on)) {
        Some((game, on)) => {
            if let (false, Some(full)) = (on, full) {
                keep_full(game, Some(full), cx);
            }
            set_on(game, !on, cx);
            if !on {
                explain(game, cx);
            }
        }
        None => {
            let game = make_big(window, full, cx);
            explain(game, cx);
        }
    }
}

/// What the main button of a game does while the game runs.
pub fn toggle_game(id: u64, cx: &mut App) {
    if let Some(on) = get(cx).run(id).map(|run| run.on) {
        set_on(id, !on, cx);
        if !on {
            bring(id, cx);
            explain(id, cx);
        }
        return;
    }
    let window = cx.store().kept.game(id).and_then(|game| window_of(game, cx));
    if let Some(window) = window {
        make_big(window, None, cx);
        bring(id, cx);
        explain(id, cx);
    }
}

/// The game comes to the front as soon as its engine is there. The person clicked in our window, so that one is in
/// front now.
fn bring(id: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        for _ in 0..40 {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            let there = cx.update(|cx| {
                let run = get(cx).run(id).filter(|run| run.view.open);
                run.map(|run| run.engine.front("")).is_some()
            });
            if there {
                return;
            }
        }
    })
    .detach();
}

pub fn set_on(game: u64, on: bool, cx: &mut App) {
    if !on {
        // How it looks now is its newest picture.
        remember_picture(game, Duration::ZERO, cx);
    }
    entity(cx).update(cx, |engines, cx| {
        let Some(run) = engines.runs.iter_mut().find(|run| run.game == game) else { return };
        run.on = on;
        run.bar = None;
        run._rest =
            if on || run.own_screen { Task::ready(()) } else { cx.spawn(async move |_, cx| rest(game, cx).await) };
        cx.notify();
    });
    if on {
        remember_picture(game, Duration::from_millis(1500), cx);
        explain(game, cx);
    }
    follow(cx);
}

async fn rest(game: u64, cx: &mut AsyncApp) {
    cx.background_executor().timer(PATIENCE).await;
    cx.update(|cx| {
        if let Some(run) = get(cx).run(game).filter(|run| !run.on) {
            log::info!("the engine is not needed any more");
            let _ = run.engine.stop();
        }
    });
}

/// Starts an engine over a window that is open. The answer is its game.
fn make_big(window: OpenWindow, full: Option<bool>, cx: &mut App) -> u64 {
    let game = game_of(&window, cx);
    if let Some(full) = full {
        keep_full(game, Some(full), cx);
    }
    let options = shiocore::Options {
        window: Some(window.window),
        class: window.class.clone(),
        wish: wish_of(game, true, cx),
        card: cx.store().kept.game(game).and_then(|game| game.options.card.clone()),
        turns: cx.store().kept.game(game).is_some_and(|game| game.turns),
        ..shiocore::Options::default()
    };
    start(game, options, None, cx);
    game
}

/// The game of this window. A new one is added to the list, with the options for new games.
pub fn game_of(window: &OpenWindow, cx: &mut App) -> u64 {
    let found = window.process.and_then(launch::find);
    if let Some((id, fits)) = cx.store().kept.find(window).map(|game| (game.id, game.fits(window))) {
        ask_library(id, found.as_ref(), cx);
        keep(cx, |kept| {
            if let Some(game) = kept.game_mut(id) {
                meet_again(game, window, fits, found);
            }
        });
        learn_icon(id, window, cx);
        return id;
    }
    let program = window.program.as_deref().map(file_name).unwrap_or_default();
    let name = [window.title.trim(), program, window.class.as_str()].into_iter().find(|name| !name.is_empty());
    let mut game = Game {
        name: name.unwrap_or(t("A game without a name")).to_owned(),
        class: window.class.clone(),
        program: window.program.clone(),
        command: found.as_ref().map(|found| found.command.clone()).unwrap_or_default(),
        folder: found.as_ref().and_then(|found| found.folder.clone()),
        own: Some((window.w, window.h)),
        played: now(),
        ..Game::default()
    };
    let mut id = 0;
    keep(cx, |kept| {
        id = kept.new_id();
        (game.id, game.options) = (id, kept.new.clone());
        kept.games.push(game);
    });
    ask_library(id, found.as_ref(), cx);
    learn_icon(id, window, cx);
    id
}
fn learn_icon(game: u64, window: &OpenWindow, cx: &mut App) {
    if let Some(game) = cx.store().kept.game(game).cloned() {
        pictures::learn_icon(&game, window.window, cx);
    }
}

/// Older versions of Shiomi only remembered the inner command of a game from Lutris, and that is not enough for all games.
fn look_at_old_commands(cx: &mut App) {
    if !cx.store().kept.was_old {
        return;
    }
    let games = cx.store().kept.games.iter().map(|game| (game.id, game.command.clone())).collect::<Vec<_>>();
    let looking = cx.background_executor().spawn(async move {
        let found = |(id, command): (u64, String)| {
            let library = launch::library_of(&command)?;
            Some((id, Found { command, folder: None, library: Some(library) }))
        };
        games.into_iter().filter_map(found).collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        for (id, found) in looking.await {
            cx.update(|cx| ask_library(id, Some(&found), cx));
        }
    })
    .detach();
}

/// Another program with a list of its own started this game, for example Lutris. A moment later we know how to ask it for
/// that again. A command that the person wrote stays.
fn ask_library(game: u64, found: Option<&Found>, cx: &mut App) {
    let Some(Found { command: plain, library: Some(library), .. }) = found.cloned() else { return };
    let is_plain = move |game: &Game| game.command.trim().is_empty() || game.command == plain;
    if !cx.store().kept.game(game).is_some_and(&is_plain) {
        return;
    }
    let asking = cx.background_executor().spawn(async move { launch::ask(&library) });
    cx.spawn(async move |cx| {
        let Some(command) = asking.await else { return };
        cx.update(|cx| {
            keep(cx, |kept| {
                if let Some(game) = kept.game_mut(game).filter(|game| is_plain(game)) {
                    (game.command, game.folder) = (command, None);
                }
            })
        });
    })
    .detach();
}

/// What we learn about a game from its window: its class, and where it lies when it was moved.
fn meet_again(game: &mut Game, window: &OpenWindow, fits: Fits, found: Option<Found>) {
    if game.class.is_empty() {
        game.class = window.class.clone();
    }
    if fits != Fits::Moved {
        return;
    }
    let old = game.program.take().unwrap_or_default();
    game.program = window.program.clone();
    let folder = old.strip_suffix(file_name(&old)).unwrap_or_default();
    // A command without the old folder may still be good, for example one that Steam understands.
    if let Some(found) = found.filter(|_| !folder.is_empty() && game.command.contains(folder)) {
        (game.command, game.folder) = (found.command, found.folder);
    }
}

pub fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map(|time| time.as_secs()).unwrap_or_default()
}

fn wish_of(game: u64, on: bool, cx: &App) -> Wish {
    let store = cx.store();
    let options = store.kept.game(game).map(|game| game.options.clone()).unwrap_or_default();
    Wish { awake: store.kept.settings.awake, ..store.kept.wish(&options, on) }
}

/// Starts a game as its options say: on the desktop as always, or on a small screen of its own.
pub fn play(id: u64, cx: &mut App) {
    let Some(game) = cx.store().kept.game(id).cloned() else { return };
    if game.command.trim().is_empty() {
        change(cx, |store, cx| store.unfold("start", cx));
        let text = "Shiomi does not know yet how this game starts. Write it below, or start the game as always.";
        return tell_bad(cx, t(text));
    }
    if wants_own_screen(&game) && !steam::is_from_steam(&game.command) {
        return start_inside(&game, Inside::Start(Box::new(game.clone())), cx);
    }
    tell(cx, tf("{} starts …", &[&game.name]));
    entity(cx).update(cx, |engines, _| engines.begun.insert(id, Instant::now()));
    let begun = launch::start(&game.command, game.folder.as_deref(), &BTreeMap::new());
    keep(cx, |kept| {
        if let Some(game) = kept.game_mut(id) {
            game.played = now();
        }
    });
    match begun {
        Ok(started) => watch(id, started, cx),
        Err(e) => tell_bad(cx, tf("The game could not be started: {}", &[&why(&e)])),
    }
}

/// The person may have chosen that on another desktop.
fn wants_own_screen(game: &Game) -> bool {
    game.options.screen != OwnScreen::Desktop && shiocore::has_own_screens()
}

/// Waits for the end of a start command, and tells when it was wrong.
fn watch(game: u64, started: Started, cx: &mut App) {
    let (say, hear) = async_channel::bounded(1);
    // A thread of its own, because the game may run for hours.
    let waiting = thread::Builder::new().name("a start command".into()).spawn(move || {
        let _ = say.send_blocking(started.failed_at_once());
    });
    if let Err(e) = waiting {
        log::error!("no thread for a start command: {e}");
    }
    cx.spawn(async move |cx| {
        if hear.recv().await == Ok(true) {
            cx.update(|cx| {
                // A small screen that waits for this game would wait for nothing.
                if let Some(run) = get(cx).run(game).filter(|run| run.own_screen && !run.view.open) {
                    let _ = run.engine.stop();
                }
                change(cx, |store, cx| store.unfold("start", cx));
                tell_bad(cx, t("The start command ended with a fault. Look at it below, in “Start”."));
            });
        }
    })
    .detach();
}

/// Steam starts this game, and its start options ask us where it shall run.
pub fn for_steam(number: u64, asking: Socket, cx: &mut App) {
    let game = cx.store().kept.games.iter().find(|game| steam::number_of(&game.command) == Some(number));
    let game = game.filter(|game| wants_own_screen(game)).cloned();
    let run = game.as_ref().and_then(|game| get(cx).run(game.id));
    let place = match (game, run) {
        (Some(game), None) => return start_inside(&game, Inside::Tell(asking), cx),
        // The first start came to nothing, or this is a second program of the same game.
        (_, Some(run)) if run.own_screen => run.engine.environment().clone(),
        _ => steam::Place::new(),
    };
    if let Err(e) = steam::answer(&asking, &place) {
        log::warn!("a game of Steam: {e:#}");
    }
}

/// How a game comes onto its small screen.
enum Inside {
    /// Its command is done, with what the engine says.
    Start(Box<Game>),
    /// It is on its way already, and waits here to hear that.
    Tell(Socket),
}

/// A game gets a small screen of its own.
fn start_inside(game: &Game, inside: Inside, cx: &mut App) {
    // Steam also asks us about games that were not started here.
    let by_us = matches!(inside, Inside::Start(_)) || get(cx).was_begun(game.id);
    let full = full_at_start(&game.options, by_us, true);
    let mut wish = wish_of(game.id, full.is_some(), cx);
    wish.full_screen = full.unwrap_or(wish.full_screen);
    let options = shiocore::Options {
        class: if game.class.is_empty() { crate::ID.to_owned() } else { game.class.clone() },
        wish,
        keys: keys_inside(cx),
        screen: match game.options.screen {
            OwnScreen::Size(w, h) => Some((w, h)),
            _ => game.screen,
        },
        card: game.options.card.clone(),
        ..shiocore::Options::default()
    };
    start(game.id, options, Some(inside), cx);
}

/// The keys that the window of a small screen listens to by itself.
fn keys_inside(cx: &App) -> Keys {
    let keys = &cx.store().kept.settings.keys;
    let given = |keys: &String| Some(keys.clone()).filter(|keys| !keys.is_empty());
    // Where we only hear keys while a window of the X server is in front, that window has to tell us about the others.
    let others = if keys::work_everywhere(cx) { Vec::new() } else { vec![&keys.bar, &keys.picture] };
    let others = others.into_iter().filter_map(given).collect();
    Keys { on: given(&keys.big), full_screen: given(&keys.full), others }
}

/// The person chose other keys.
pub fn new_keys(cx: &App) {
    let keys = keys_inside(cx);
    for run in get(cx).runs.iter().filter(|run| run.own_screen) {
        if let Err(e) = run.engine.keys(&keys) {
            log::warn!("new keys for a game that runs: {e:#}");
        }
    }
}

fn start(id: u64, mut options: shiocore::Options, inside: Option<Inside>, cx: &mut App) {
    let class = options.class.clone();
    let own_screen = inside.is_some();
    let run = cx.store().paths.run.clone();
    let folder = entity(cx).update(cx, |engines, _| {
        engines.begun.remove(&id);
        // It is on its way already. The key was pressed twice.
        let Entry::Vacant(starting) = engines.starting.entry(id) else { return None };
        engines.number += 1;
        let folder = run.join(format!("engine-{}-{}", std::process::id(), engines.number));
        starting.insert((!own_screen).then(|| folder.clone()));
        Some(folder)
    });
    let Some(folder) = folder else { return };
    options.folder = folder.clone();
    let sent = options.wish.clone();
    let work = cx.background_executor().spawn(async move {
        private(&options.folder)?;
        fs::write(options.folder.join(WHOSE), id.to_string())?;
        let begun = Engine::start(&options);
        if begun.is_err() {
            let _ = fs::remove_dir_all(&options.folder);
        }
        let (engine, events) = begun?;
        let given = engine.environment();
        let started = match inside {
            Some(Inside::Start(game)) => Some(launch::start(&game.command, game.folder.as_deref(), given)),
            Some(Inside::Tell(game)) => steam::answer(&game, given).err().map(Err),
            None => None,
        };
        // Without a game the screen would wait for nothing.
        let started = started.transpose().context("the game").inspect_err(|_| drop(engine.stop()))?;
        Ok((engine, events, started))
    });
    cx.spawn(async move |cx| {
        let begun: Result<(Engine, Receiver<Event>, Option<Started>)> = work.await;
        cx.update(|cx| {
            entity(cx).update(cx, |engines, _| engines.starting.remove(&id));
            match begun {
                Ok((engine, events, started)) => {
                    if let Some(started) = started {
                        watch(id, started, cx);
                    }
                    take_in(id, class, own_screen, folder, sent, engine, events, cx);
                    keep(cx, |kept| {
                        if let Some(game) = kept.game_mut(id) {
                            game.played = now();
                        }
                    });
                    remember_picture(id, Duration::from_millis(1500), cx);
                }
                Err(e) => {
                    let why = why(&e);
                    desktop::notify(t("The game could not be made big"), &why, cx);
                    tell_bad(cx, tf("The game could not be made big: {}", &[&why]));
                }
            }
        });
    })
    .detach();
}

/// From now on this engine is ours.
#[allow(clippy::too_many_arguments)]
fn take_in(
    game: u64,
    class: String,
    own_screen: bool,
    folder: PathBuf,
    sent: Wish,
    engine: Engine,
    events: Receiver<Event>,
    cx: &mut App,
) {
    let events = forward(events);
    let run = Run {
        game,
        class,
        engine: Arc::new(engine),
        on: sent.on,
        view: View::default(),
        speed: None,
        lighter: None,
        bar: None,
        own_screen,
        held: false,
        unknown: false,
        folder,
        sent,
        _hear: cx.spawn(async move |cx| hear(game, events, cx).await),
        _rest: Task::ready(()),
    };
    entity(cx).update(cx, |engines, cx| {
        engines.runs.push(run);
        cx.notify();
    });
    follow(cx);
}

// ---- while it works ----

async fn hear(game: u64, events: async_channel::Receiver<Event>, cx: &mut AsyncApp) {
    while let Ok(event) = events.recv().await {
        if let Event::Ended(why) = event {
            return cx.update(|cx| ended(game, why, cx));
        }
        cx.update(|cx| take(game, event, cx));
    }
    cx.update(|cx| ended(game, Some(t("The engine stopped by itself.").into()), cx));
}

/// Changes one engine's entry.
fn with(game: u64, cx: &mut App, act: impl FnOnce(&mut Run, &mut Context<Engines>)) {
    entity(cx).update(cx, |engines, cx| {
        if let Some(run) = engines.runs.iter_mut().find(|run| run.game == game) {
            act(run, cx);
            cx.notify();
        }
    })
}

fn take(id: u64, event: Event, cx: &mut App) {
    match event {
        Event::View(view) => {
            let (on, own, times) = (view.on && view.open, view.drawn(), view.times());
            let window = !view.full_screen;
            let mut learned = false;
            with(id, cx, |run, _| {
                learned = std::mem::take(&mut run.unknown);
                if learned {
                    run.on = view.on;
                }
                run.held = view.held || (run.held && !view.open);
                run.view = view;
            });
            if learned {
                follow(cx);
            }
            if on && own.0 > 0 {
                keep(cx, |kept| {
                    if let Some(game) = kept.game_mut(id) {
                        let cut = game.options.wish.cut;
                        let whole = |dots: i32, a: u32, b: u32| dots + (a + b) as i32;
                        game.own = Some((whole(own.0, cut.left, cut.right), whole(own.1, cut.top, cut.bottom)));
                        if window && game.options.wish.window == WindowSize::Auto {
                            game.times = Some(times);
                        }
                    }
                });
            }
            be_quiet(cx);
        }
        Event::Wished(wish) => {
            with(id, cx, |run, _| {
                run.on = wish.on;
                run.sent = wish.clone();
            });
            keep(cx, |kept| {
                if let Some(game) = kept.game_mut(id) {
                    (game.options.wish.full_screen, game.options.wish.window) = (wish.full_screen, wish.window);
                    // What was heard while the person pulled at the window was not the usual size.
                    game.times = game.times.filter(|_| wish.window == WindowSize::Auto);
                }
            });
        }
        Event::Screens(monitors) => entity(cx).update(cx, |engines, cx| {
            engines.monitors = monitors;
            cx.notify();
        }),
        Event::Screen(size) => keep(cx, |kept| {
            if let Some(game) = kept.game_mut(id) {
                game.screen = size;
            }
        }),
        Event::Turns => keep(cx, |kept| {
            if let Some(game) = kept.game_mut(id) {
                game.turns = true;
            }
        }),
        Event::Lighter(why) => with(id, cx, |run, _| run.lighter = why),
        Event::Speed(speed) => with(id, cx, |run, _| run.speed = Some(speed)),
        Event::Edge(near) => bar::at_edge(near, cx),
        Event::Key(text) => keys::pressed_inside(&text, cx),
        Event::Ready { .. } | Event::Picture { .. } | Event::Report(_) | Event::Ended(_) => {}
    }
}

fn ended(game: u64, why: Option<String>, cx: &mut App) {
    let run = entity(cx).update(cx, |engines, cx| {
        cx.notify();
        let at = engines.runs.iter().position(|run| run.game == game)?;
        Some(engines.runs.remove(at))
    });
    if let Some(run) = run {
        let _ = fs::remove_dir_all(&run.folder);
    }
    if let Some(why) = why {
        log::error!("the engine ended: {why}");
        let why = known(&why);
        desktop::notify(t("Shiomi's picture went away"), &why, cx);
        tell_bad(cx, tf("The engine ended: {}", &[&why]));
    }
    be_quiet(cx);
    look_again(cx);
}

/// A game leaves the list. Its window stays as it is.
pub fn forget(id: u64, cx: &mut App) {
    if let Some(run) = get(cx).run(id).filter(|run| !run.own_screen) {
        let _ = run.engine.stop();
    }
    let paths = cx.store().paths.clone();
    for which in [Which::First, Which::Newest] {
        let _ = fs::remove_file(paths.picture(id, which));
    }
    let _ = fs::remove_file(paths.icon(id));
    pictures::changed(id, cx);
    keep(cx, |kept| kept.games.retain(|game| game.id != id));
}

/// Tells every engine what changed in the options of its game, and whether anybody sees its numbers.
pub fn follow(cx: &mut App) {
    let new: Vec<(u64, Wish, bool)> = {
        let numbers = |run: &Run| {
            let options = cx.store().kept.game(run.game).map(|game| &game.options);
            options.is_some_and(|options| options.numbers) || bar::is_seen(run, cx)
        };
        let engines = get(cx);
        let known = engines.runs.iter().filter(|run| !run.unknown);
        known.map(|run| (run.game, wish_of(run.game, run.on, cx), numbers(run))).collect()
    };
    for (game, wish, numbers) in new {
        with_quietly(game, cx, |run| {
            if run.sent != wish {
                if let Err(e) = run.engine.wish(&wish) {
                    log::warn!("the engine did not hear the new options: {e:#}");
                }
                run.sent = wish;
            }
            if numbers != run.speed.is_some() {
                let _ = run.engine.speed(numbers);
                run.speed = numbers.then(Speed::default);
            }
        });
    }
}

/// Without a new drawing of everything.
fn with_quietly(game: u64, cx: &mut App, act: impl FnOnce(&mut Run)) {
    entity(cx).update(cx, |engines, _| {
        if let Some(run) = engines.runs.iter_mut().find(|run| run.game == game) {
            act(run)
        }
    })
}

/// While a game is big and in front, other programs' messages wait, if the person likes that.
fn be_quiet(cx: &mut App) {
    let wanted = desktop::can_be_quiet() && cx.store().kept.settings.quiet && get(cx).at_work().is_some();
    entity(cx).update(cx, |engines, _| {
        if !wanted {
            engines.quiet = None;
        } else if engines.quiet.is_none() {
            engines.quiet = Some(desktop::Quiet::new());
        }
    });
}

/// Shows or hides the bar, whatever the options say.
pub fn toggle_bar(cx: &mut App) {
    let Some(run) = get(cx).at_work() else { return };
    let (game, seen, always) = (run.game, bar::is_seen(run, cx), bar::usual(run, cx) == Bar::Always);
    // When this is what its options say anyway, they count again.
    let wanted = Some(!seen).filter(|seen| *seen != always);
    bar::put_away(cx);
    with(game, cx, |run, _| run.bar = wanted);
}

/// The button for people without a key: the window that is in front after some seconds gets big.
pub fn count_down(cx: &mut App) {
    let wait = cx.store().kept.settings.wait;
    entity(cx).update(cx, |engines, cx| {
        cx.notify();
        if engines.count.take().is_some() {
            engines._count = None;
            return;
        }
        engines.count = Some(wait);
        engines._count = Some(cx.spawn(async move |me, cx| {
            for left in (0..wait).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = me.update(cx, |engines, cx| {
                    engines.count = Some(left).filter(|left| *left > 0);
                    cx.notify();
                });
            }
            cx.update(toggle_front);
        }));
    });
}

// ---- pictures ----

/// Keeps a picture of the game for the lists. The first one stays, the newest one changes.
fn remember_picture(game: u64, later: Duration, cx: &mut App) {
    let Some(engine) = get(cx).run(game).filter(|run| run.on).map(|run| run.engine.clone()) else { return };
    let paths = cx.store().paths.clone();
    let (first, newest) = (paths.picture(game, Which::First), paths.picture(game, Which::Newest));
    // Asked before anything else is told to the engine, otherwise the picture may be gone already.
    let asked = later.is_zero().then(|| {
        let engine = engine.clone();
        cx.background_executor().spawn(async move { engine.picture(false) })
    });
    cx.spawn(async move |cx| {
        let picture = match asked {
            Some(asked) => asked.await,
            None => {
                cx.background_executor().timer(later).await;
                cx.background_executor().spawn(async move { engine.picture(false) }).await
            }
        };
        let work = cx.background_executor().spawn(async move {
            let picture = picture?;
            if !first.exists() {
                pictures::save(&picture, &first)?;
            }
            pictures::save(&picture, &newest)
        });
        match work.await {
            Ok(()) => cx.update(|cx| pictures::changed(game, cx)),
            Err(e) => log::warn!("the picture for the list: {e:#}"),
        }
    })
    .detach();
}

/// Saves a picture for the person, of the game that is in front.
pub fn take_picture(cx: &mut App) {
    let engines = get(cx);
    let Some(run) = engines.at_work().or(engines.runs.iter().find(|run| run.on)) else { return };
    let (engine, title, id) = (run.engine.clone(), run.view.title.clone(), run.game);
    let store = cx.store();
    let settings = &store.kept.settings;
    let name = store.kept.game(id).map(|game| game.name.clone()).unwrap_or_default();
    let (folder, pattern, seen) = (store.folder(), settings.picture_name.clone(), settings.seen);
    let work = cx.background_executor().spawn(async move {
        let picture = engine.picture(seen)?;
        let file = pictures::name(&folder, &pattern, &name, &title)?;
        pictures::save(&picture, &file)?;
        Ok::<_, anyhow::Error>(file)
    });
    cx.spawn(async move |cx| {
        let file = work.await;
        cx.update(|cx| match file {
            Ok(file) => {
                let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                change(cx, |store, cx| store.say(tf("Picture saved: {}", &[&name]).into(), false, cx));
            }
            Err(e) => tell_bad(cx, tf("The picture could not be saved: {}", &[&why(&e)])),
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_without_any_effect_is_explained() {
        let view = |own, place: (i32, i32), full_screen| View {
            open: true,
            on: true,
            full_screen,
            own,
            place: shiocore::Rect::new(0, 0, place.0, place.1),
            window: (1920, 1080),
            ..View::default()
        };
        let why = |view: &View, full_screen| nothing_new(view, &Wish { on: true, full_screen, ..Wish::default() });
        let small = view((1280, 720), (1920, 1080), true);
        assert_eq!(why(&small, true), None);
        assert_eq!(why(&small, false), None);
        let filling = view((1920, 1080), (1920, 1080), true);
        assert_eq!(why(&filling, true), Some(Why::Fills));
        assert_eq!(why(&filling, false), Some(Why::Covers));
        // It fills the screen with a small picture, and we make that one sharper.
        let stretched = View { made_from: Some((1280, 720)), ..filling };
        assert_eq!(why(&stretched, true), None);
        assert_eq!(why(&stretched, false), Some(Why::Covers));
        // Maximised: as wide as the screen, only its title bar is gone.
        assert_eq!(why(&view((1920, 1052), (1920, 1052), true), true), Some(Why::Fills));
        assert_eq!(why(&view((1280, 720), (1600, 900), false), false), None);
        assert_eq!(why(&View::default(), true), None);
        // Old games can take the whole screen for themselves.
        assert_eq!(why(&View { held: true, ..View::default() }, true), Some(Why::Covers));
    }

    #[test]
    fn a_game_that_is_started_here_opens_as_chosen() {
        let options =
            |start, full_screen| Options { start, wish: Wish { full_screen, ..Wish::default() }, ..Options::default() };
        for start in [Start::Normal, Start::Full, Start::Window] {
            assert_eq!(full_at_start(&options(start, true), true, true), Some(true));
            assert_eq!(
                full_at_start(&options(start, false), true, false),
                Some(false),
                "also with a little window before"
            );
        }
        // Started somewhere else, only its own option counts.
        assert_eq!(full_at_start(&options(Start::Normal, true), false, true), None);
        assert_eq!(full_at_start(&options(Start::Full, false), false, true), Some(true));
        assert_eq!(full_at_start(&options(Start::Window, true), false, true), Some(false));
        assert_eq!(full_at_start(&options(Start::Full, false), false, false), None, "only once");
    }

    #[test]
    fn a_moved_game_is_learned_again() {
        let window = OpenWindow {
            class: "steam_app_default".into(),
            program: Some("/new/a.exe".into()),
            ..OpenWindow::default()
        };
        let found = || Some(Found { command: "umu-run /new/a.exe".into(), folder: Some("/new".into()), library: None });
        let old = Game {
            program: Some("/old/a.exe".into()),
            command: "umu-run /old/a.exe".into(),
            folder: Some("/old".into()),
            ..Game::default()
        };
        let mut game = old.clone();
        meet_again(&mut game, &window, Fits::File, found());
        assert_eq!((game.class.as_str(), &game.command), ("steam_app_default", &old.command), "only the class is new");
        meet_again(&mut game, &window, Fits::Moved, found());
        assert_eq!((game.program.as_deref(), game.command.as_str()), (Some("/new/a.exe"), "umu-run /new/a.exe"));
        let mut steam = Game { command: "xdg-open steam://rungameid/7".into(), ..old };
        meet_again(&mut steam, &window, Fits::Moved, found());
        assert_eq!(steam.command, "xdg-open steam://rungameid/7", "Steam knows itself where it is");
    }
}
