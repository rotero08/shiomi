//! Lies over a game that already runs, as Magpie does it. The game keeps its window, its keyboard and everything else.
//! We take the picture of that window and show it big right above it. If this program ends, whatever the reason, Windows
//! takes our picture away and the game simply goes on.
mod picture;
mod places;
mod talks;
mod window;

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::Receiver,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use shiocore::{Event, Filter, Fit, Monitor, Options, View, Wish, talk};
use shiocore_engine::{bars::Bars, eye::Eye, rhythm::Rhythm, say, work::Work};
use shiocore_filters::{Filters, Kept};
use windows::{
    Graphics::DirectX::Direct3D11::IDirect3DDevice,
    Win32::{
        Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
        System::Threading::INFINITE,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
};

use self::{
    picture::Shown,
    window::{Drag, Home},
};
use super::{
    broken, capture,
    clock::Alarm,
    corners::Corners,
    door::Door,
    ear::Ear,
    family::Family,
    graphics,
    keys::{Action, Own},
    layout::{Cover, Layout, Moved},
    mouse::Mouse,
    post::{News, Post},
    screens::{self, Screen},
    seen::{self, Id, Process, Seen},
    signs::Signs,
    surface::{self, Surface},
    taskbar::Taskbar,
    typing::Line,
    watch::{Front, Watch},
};

/// Windows keeps the programs of an administrator away from all others.
const OUT_OF_REACH: &str = "This game runs as administrator, and Windows lets nobody else reach it. Start it as an ordinary program, or start this one as administrator too.";
/// So many faults of our own are survived.
const FAULTS: u32 = 20;

/// What the windows of the desktop did since we looked.
struct Heard {
    any: AtomicBool,
    /// The one that is coming to the front, or 0.
    front: AtomicU32,
}

/// What we know about a game that holds the whole screen for itself.
#[derive(Default)]
struct Holder {
    /// It does. Then nobody could see a picture of ours.
    held: bool,
    /// When we heard the last time that it does not.
    free: Option<Instant>,
    /// We asked, and the answer comes soon.
    asked: bool,
    /// We ask again after a while.
    again: bool,
    /// Something has to wait for the answer.
    waits: bool,
}

/// Something that has to be done at the right moment.
type Then = fn(&mut Above);

pub struct Above {
    options: Options,
    wish: Wish,
    work: Work<Kept>,
    eye: Eye,
    ear: Ear,
    post: Post,
    news: Receiver<News>,
    alarm: Alarm,
    signs: Signs<Then>,
    surface: Surface,
    mouse: Mouse,
    /// For the moments when Windows does not let the game come to the front. Most of the time nobody needs it.
    door: Option<Door>,
    device: IDirect3DDevice,
    /// The pictures of the game's windows. Empty while we are off.
    shown: HashMap<Id, Shown>,
    /// Since when the game's window has another size than its picture.
    odd: Option<Instant>,
    _watch: Watch,
    /// The windows of the desktop changed since we looked.
    heard: Arc<Heard>,
    screens: Vec<Screen>,
    /// The window with the game's picture, its class, its process and the file of that. A game that opens a new window for
    /// its full screen gives it the same class.
    game: Id,
    class: String,
    process: u32,
    program: Option<String>,
    runs: Option<Process>,
    family: Option<Family>,
    /// The window that has the keyboard.
    front: Id,
    fronts: Front,
    /// We ask Windows for it again soon.
    asks: bool,
    /// That is one of the game.
    active: bool,
    /// Since when no window has it.
    nobody: Option<Instant>,
    layout: Option<Layout>,
    moved: Moved,
    /// When the game's window came back from the game's own full screen, or a new one came.
    back: Option<Instant>,
    /// What the player does with our own window right now.
    drag: Option<Drag>,
    /// The last place where our window hid the game's own one: its middle, and `Moved::at`.
    good: Option<(seen::Point, Option<seen::Point>)>,
    /// The last click on our bar, and where.
    clicked: Option<(Instant, (i32, i32))>,
    /// Where the game's own window was asked to go, and is not yet.
    asked: Vec<(i32, i32)>,
    /// The same with the time, and whether it is left alone for a while because it went to and fro.
    swings: Vec<(Instant, seen::Point)>,
    rests: bool,
    /// Where it belongs when we are off.
    home: Option<Home>,
    /// When a window of the game was asked to go somewhere the last time.
    moves: Option<Instant>,
    /// The player held a button over the game when we looked the last time.
    held: bool,
    bars: Bars<Rc<Kept>>,
    keys: Own,
    holder: Holder,
    taskbar: Taskbar,
    /// Since when it is asked to stay below our picture, and still lies above it.
    stubborn: Option<Instant>,
    /// It did not go away, so our picture lies above everything as long as the game is in front.
    on_top: bool,
    /// What the player writes right now, and the last line that they wrote.
    line: Option<Line>,
    wrote: Option<Line>,
    /// Windows of other programs that lie over our picture.
    covers: Vec<Cover>,
    corners: Corners,
    /// The screen is not switched off meanwhile.
    awake: bool,
    /// When our picture had to come above another window the last time.
    raised: Option<Instant>,
    /// The windows may stand differently now.
    look: bool,
    /// The sizes and places have to be worked out again.
    changed: bool,
    /// What the listening programs know.
    told: View,
    told_screens: Vec<Monitor>,
    speed_comes: bool,
    clocks: Vec<(Instant, Then)>,
    /// The next round comes then, even if nothing happens.
    wakes_at: Option<Instant>,
    /// Since when the game has no window.
    alone: Option<Instant>,
    /// Since when nobody listens to us.
    deserted: Option<Instant>,
    rhythm: Rhythm,
    /// The last fault, so that the same one does not fill the log.
    fault: String,
    over: Option<Option<String>>,
}

/// Counts in real dots of the screens, also when the desktop is set to 150 %.
pub fn count_real_dots() {
    _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub fn run(options: Options) -> Result<()> {
    ensure!(options.folder.is_dir(), "the folder {} does not exist", options.folder.display());
    count_real_dots();
    let game = options.window.context("no window was named")?;
    let game = seen::look(seen::handle(game), &screens::all()).context(talk::GAME_IS_GONE)?;
    say!("over the window {:#x} of the class {:?}: {:?}", game.id, game.class, game.inside);
    ensure!(!seen::is_out_of_reach(game.id), OUT_OF_REACH);
    capture::check()?;
    let mut above = Above::new(options, &game)?;
    above.keys.set(&above.options.keys);
    above.screens_changed();
    above.look_around();
    above.ear.open(above.options.folder.join(talk::SOCKET), above.post.clone())?;
    let why = above.turn();
    above.hide();
    above.tell_mouse();
    above.send_home();
    above.say_goodbye(why);
    Ok(())
}

impl Above {
    fn new(options: Options, game: &Seen) -> Result<Self> {
        let gpu = graphics::gpu(options.card.as_deref())?;
        say!("the graphics card: {}", gpu.about().replace('\n', ", "));
        let (post, news) = Post::new()?;
        let (loading, loaded, saw) = (gpu.for_loading()?, post.clone(), post.clone());
        let heard = Arc::new(Heard { any: true.into(), front: 0.into() });
        let (theirs, wakes) = (heard.clone(), post.clone());
        // While a window is moved, Windows tells every step. Only the first one since our last look has to wake us.
        let watch = Watch::new(game.process, move |front| {
            if let Some(front) = front {
                theirs.front.store(front, Ordering::Release);
            }
            if !theirs.any.swap(true, Ordering::AcqRel) {
                wakes.wake();
            }
        })?;
        Ok(Self {
            surface: Surface::new(&gpu)?,
            signs: Signs::new(&gpu)?,
            mouse: Mouse::new(post.clone())?,
            door: None,
            taskbar: Taskbar::new(post.clone())?,
            device: capture::device(&gpu.device)?,
            work: Work::new(Filters::new(gpu), || Ok((loading, ())), move |what| loaded.send(News::Loaded(what)))?,
            eye: Eye::new(move |answer| {
                saw.send(News::Saw(answer.into()));
            }),
            ear: Ear::default(),
            post,
            news,
            alarm: Alarm::new()?,
            shown: HashMap::new(),
            odd: None,
            _watch: watch,
            heard,
            screens: Vec::new(),
            game: game.id,
            class: game.class.clone(),
            process: game.process,
            program: seen::file_of(game.process),
            runs: Process::open(game.process),
            family: None,
            front: 0,
            fronts: Front::default(),
            asks: false,
            active: false,
            nobody: None,
            layout: None,
            moved: Moved::default(),
            back: None,
            drag: None,
            good: None,
            clicked: None,
            asked: Vec::new(),
            swings: Vec::new(),
            rests: false,
            home: None,
            moves: None,
            held: false,
            bars: Bars::default(),
            keys: Own::default(),
            holder: Holder::default(),
            stubborn: None,
            on_top: false,
            line: None,
            wrote: None,
            covers: Vec::new(),
            corners: Corners::default(),
            awake: false,
            raised: None,
            look: true,
            changed: true,
            told: View::default(),
            told_screens: Vec::new(),
            speed_comes: false,
            clocks: Vec::new(),
            wakes_at: None,
            alone: None,
            deserted: None,
            rhythm: Rhythm::default(),
            fault: String::new(),
            over: None,
            wish: options.wish.clone(),
            options,
        })
    }

    // ---- the main loop ----

    /// Runs until the end. A fault of ours must not leave the player with half a picture, so it is caught and we go on.
    /// The answer is why it ended, None: as it should.
    fn turn(&mut self) -> Option<String> {
        let mut faults = 0;
        while self.over.is_none() {
            let round = catch_unwind(AssertUnwindSafe(|| {
                self.wait();
                self.settle();
            }));
            if round.is_err() {
                faults += 1;
                say!("a fault in the program, number {faults}");
                // Most likely it came from drawing. A plain picture needs the least.
                self.wish.filter = Filter::fit(Fit::Lanczos);
                if faults >= FAULTS {
                    self.finish(Some("The picture program has too many faults.".into()));
                }
            }
        }
        self.over.take().flatten()
    }

    fn finish(&mut self, why: Option<String>) {
        self.over.get_or_insert(why);
    }

    /// Sleeps until something happens, and then hears everything that is there.
    fn wait(&mut self) {
        if let Some(at) = self.clocks.iter().map(|(at, _)| *at).chain(self.wakes_at.take()).min() {
            self.alarm.set(at);
        }
        let mut bells = vec![self.post.bell(), self.signs.bell.0, self.alarm.0];
        if self.surface.waiting.is_some() {
            bells.push(self.surface.bell);
        }
        let mut wait = if self.changed || self.look { 0 } else { INFINITE };
        loop {
            // SAFETY: all of these stay open as long as we live.
            let woke = unsafe { MsgWaitForMultipleObjectsEx(Some(&bells), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            wait = 0;
            match (woke.0 - WAIT_OBJECT_0.0) as usize {
                3 if bells.len() == 4 => {
                    bells.pop();
                    self.picture_wanted();
                }
                n if n == bells.len() => read_messages().into_iter().for_each(|key| self.key_pressed(key)),
                // Whose bell that was, everybody finds out below.
                n if n < bells.len() => {}
                _ => {
                    if woke == WAIT_FAILED {
                        say!("waiting: {}", windows::core::Error::from_thread());
                        thread::sleep(Duration::from_millis(5));
                    }
                    break;
                }
            }
        }
        while let Some(then) = self.signs.next() {
            then(self);
        }
        while let Ok(news) = self.news.try_recv() {
            self.hear(news);
        }
        let now = Instant::now();
        for (_, then) in self.clocks.extract_if(.., |(at, _)| *at <= now).collect::<Vec<_>>() {
            then(self);
        }
    }

    fn hear(&mut self, news: News) {
        match news {
            News::Picture(window) => self.picture_came(window),
            News::Loaded(what) => self.work.loaded(what),
            News::Saw(answer) => self.stretching_seen(*answer),
            News::Joined(number, way) => {
                self.ear.join(number, way);
                self.greet(number);
            }
            News::Order(from, order) => self.obey(order, from),
            News::Left(number) => self.ear.leave(number),
            News::Mouse(did) => self.mouse_did(did),
            News::Held(held) => self.who_holds(held),
        }
    }

    /// After every round of news: brings everything into order once, however many there were.
    fn settle(&mut self) {
        if let Err(why) = unsafe { self.work.filters.gpu.device.GetDeviceRemovedReason() } {
            broken::card_is_gone(&why);
        }
        self.look |= self.heard.any.swap(false, Ordering::AcqRel);
        let next = self.heard.front.swap(0, Ordering::AcqRel);
        if next != 0 {
            self.fronts.comes(next);
        }
        if surface::screens_changed() {
            self.screens_changed();
        }
        if std::mem::take(&mut self.look) {
            self.look_around();
        }
        if std::mem::take(&mut self.changed) {
            self.tried("our picture", Self::refit);
        }
        self.tell_mouse();
        self.look_for_listeners();
        self.work_on_picture();
        self.tell_view();
        self.stay_awake();
    }

    fn after(&mut self, time: Duration, then: Then) {
        self.clocks.push((Instant::now() + time, then));
    }

    /// If it is too early, the loop turns once more then.
    fn is_time(&mut self, at: Instant) -> bool {
        let early = at > Instant::now();
        if early {
            self.wakes_at = Some(self.wakes_at.map_or(at, |other| other.min(at)));
        }
        !early
    }

    /// Windows can be gone at any time, so something that fails is no reason to stop.
    fn tried(&mut self, what: &str, work: impl FnOnce(&mut Self) -> Result<()>) {
        if let Err(e) = work(self) {
            let fault = format!("{what}: {e:#}");
            if self.fault != fault {
                say!("{fault}");
                self.fault = fault;
            }
        }
    }

    fn key_pressed(&mut self, number: usize) {
        match self.keys.action(number) {
            Some(Action::On) => self.player_wishes(|wish| wish.on = !wish.on),
            Some(Action::FullScreen) => {
                self.player_wishes(|wish| (wish.on, wish.full_screen) = (true, !wish.on || !wish.full_screen));
            }
            Some(Action::Other(text)) => self.ear.tell(&Event::Key(text)),
            None => {}
        }
    }

    fn screens_changed(&mut self) {
        self.screens = screens::all();
        (self.changed, self.look) = (true, true);
        self.tell_screens();
    }
}

/// The answer: the numbers of our keys that were pressed.
fn read_messages() -> Vec<usize> {
    let (mut keys, mut message) = (Vec::new(), MSG::default());
    // SAFETY: the plain way of every program with windows.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_HOTKEY {
                keys.push(message.wParam.0);
            }
            DispatchMessageW(&message);
        }
    }
    keys
}
