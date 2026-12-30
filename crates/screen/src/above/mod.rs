//! Lies over a game that already runs on the desktop, as Magpie does it on Windows. The game keeps its window, its
//! keyboard and everything else. We take the picture of that window, show it big right above it, and pass the mouse on.
//! If this program ends, whatever the reason, the desktop takes our picture away and the game simply goes on.
mod arrow;
mod clicks;
mod corners;
mod desk;
mod family;
mod follow;
mod glass;
mod hand;
mod knows;
mod kwin;
mod mice;
mod pictures;
mod program;
mod ready;
mod real;
mod second;
mod surface;
mod turning;
mod window;
mod x;

use std::{
    collections::{BTreeSet, HashMap},
    io::{self, Write as _},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use serde_json::json;
use shiocore::{Monitor, OpenWindow, Options, Order, Rect, View, WindowSize, Wish, programs, sizes, talk};
use shiocore_engine::{
    bars::{self, BAR, Bar},
    frame::{BUTTONS, Frame, window_size},
    rhythm::Rhythm,
};
use smithay::{
    backend::renderer::{Frame as _, Texture, gles::GlesTexture},
    reexports::calloop::{EventLoop, RegistrationToken, channel},
    utils::{Rectangle, Transform},
};
use x11rb::protocol::{
    Event as XEvent,
    xproto::{NotifyDetail, NotifyMode},
};

pub use self::second::{HELPER, tidy};
use self::{
    clicks::Clicks,
    desk::{Desk, Gets, Kind, Regions, Screen},
    family::{Family, Seen},
    hand::Hand,
    knows::Knows,
    kwin::Kwin,
    mice::Mice,
    pictures::Pictures,
    program::{Programs, file_of},
    ready::Borrowed,
    real::Real,
    x::X,
};
use crate::{
    cards, chatty,
    draw::{as_tex, draw_bar},
    graphics::Canvas,
    host::{Core, Host},
    say, signals,
};

/// Why we do not lie over a program of Linux on such a desktop, for example niri.
const NO_MOUSE: &str =
    "here the mouse cannot reach a game made for Linux that is open already, but on a small screen of its own it can";
/// After its sign the X server needs a moment until the picture of an old game is complete, see `Drawn`.
const COMPLETE: Duration = Duration::from_millis(1);
/// When nothing new came for so long, we look once more. So a picture that came too early never stays. The second one is
/// for pictures of which we know that they were finished. A slow film shall not cause that work with each picture.
const REST: (Duration, Duration) = (Duration::from_millis(30), Duration::from_millis(200));
/// Some games close their window and open another one at once. So long the last picture stays.
const CHANGE: Duration = Duration::from_millis(200);
/// And so long after its last window a game may still come back.
const PATIENCE: Duration = Duration::from_secs(5);
/// When the program that started us is gone, nobody can switch the picture off any more. It gets so long to come back.
const DESERTED: Duration = Duration::from_secs(10);
/// The keyboard is nowhere for a moment when a box opens or closes. Only after this time another program is in front.
const AWAY: Duration = Duration::from_millis(80);
/// While our picture waits for a button to be let go, we look so often.
const PRESSED: Duration = Duration::from_millis(10);
/// The bar of our own window among those of the boxes. No window has this number.
const OWN_BAR: u32 = 0;

type Size = (i32, i32);

pub struct Above {
    pub core: Core<Above>,
    x: X,
    pictures: Pictures,
    /// Something new was drawn into these windows, and nobody has asked yet when it is finished.
    news: BTreeSet<u32>,
    asked_at: Instant,
    /// The ways on which the answers come. None: we are off.
    listening: Option<Vec<RegistrationToken>>,
    /// Somebody looks soon for answers that never came.
    lost_comes: bool,
    /// The game's picture that the card reads for the next scene.
    borrowed: Option<Borrowed>,
    desk: Desk,
    hand: Hand,
    /// Only used where our picture is a window of the X server.
    mice: Mice,
    real: Real,
    knows: Knows,
    clicks: Clicks,
    /// None: the desktop is not KDE, or an old one. Then only full screen works, and only while the game is in front.
    kwin: Option<Kwin>,
    /// The desktop can say where the game's window stands, see `X::knows_places`.
    knows_places: bool,
    /// Of the game's windows.
    class: String,
    /// The window with the game's picture.
    game: u32,
    /// The file of its program.
    file: Option<String>,
    /// Windows of the same class that were there at the start.
    passed: Vec<u32>,
    all: Vec<Seen>,
    family: Option<Family>,
    /// The window that has the keyboard.
    front: u32,
    active: bool,
    away: Option<Instant>,
    /// The X server's own names and places for the screens, and the room for windows on them.
    parts: Vec<x::Part>,
    room: Option<Rect>,
    /// The windows may stand differently now.
    look: bool,
    layout: Option<Layout>,
    /// The middle of our window. None: over the middle of the game's own one.
    middle: Option<(i32, i32)>,
    /// The player moved or pulled our window with this size, so it may hang out of the screen. Otherwise it may not.
    loose: Option<WindowSize>,
    /// How wide the picture is while the player pulls at our window.
    pulled: Option<i32>,
    /// Where we asked windows to go. The desktop may have another opinion, so it is asked only once.
    asked: HashMap<u32, (i32, i32)>,
    /// The game's window was sent to this place on another screen, and since when.
    sent: Option<((i32, i32), Instant)>,
    alone: Option<Instant>,
    /// Since when nobody listens to us.
    deserted: Option<Instant>,
    programs: Programs,
    rhythm: Rhythm,
    /// When something was drawn last, and whether a clock runs that looks once more after it.
    drawn: Instant,
    rest_comes: bool,
    sleep_comes: bool,
    /// The last fault, so that the same one does not fill the log.
    fault: String,
}

/// How everything stands right now. All places on our surface are in dots of the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The part of the X server's screen that is shown.
    area: Rect,
    /// Where it stands on our surface.
    place: Rect,
    /// None: full screen.
    frame: Option<Frame>,
    dots: Size,
    grid: Grid,
}

/// How the screen under our surface lies on the X server's screen. On a scaled desktop their dots can be different.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    part: Rect,
    /// Dots of our surface for one of the X server.
    times: f64,
}

impl Layout {
    /// Where our picture shows this part of the X server's screen.
    fn on_picture(&self, part: Rect) -> Rect {
        let (area, place) = (self.area, self.place);
        let one = |at: i32, start: i32, own: i32, long: i32| {
            (f64::from(at - start) * f64::from(long) / f64::from(own.max(1))).round() as i32
        };
        let (left, right) = (one(part.x, area.x, area.w, place.w), one(part.right(), area.x, area.w, place.w));
        let (top, bottom) = (one(part.y, area.y, area.h, place.h), one(part.bottom(), area.y, area.h, place.h));
        Rect::new(place.x + left, place.y + top, right - left, bottom - top)
    }
}

impl Grid {
    fn onto_surface(&self, place: Rect) -> Rect {
        let one = |at: i32| (f64::from(at) * self.times).round() as i32;
        let (x, y) = (place.x - self.part.x, place.y - self.part.y);
        Rect::new(one(x), one(y), one(x + place.w) - one(x), one(y + place.h) - one(y))
    }
    fn onto_x(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let one = |at: i32| (f64::from(at) / self.times).round() as i32;
        (one(x) + self.part.x, one(y) + self.part.y)
    }
}

pub fn run(options: Options) -> Result<()> {
    ensure!(options.folder.is_dir(), "the folder {} does not exist", options.folder.display());
    let window = options.window.context("no window was named")?;
    let mut x = X::new()?;
    let all = x.look()?;
    let game = family::asked(&all, window).context(talk::GAME_IS_GONE)?.clone();
    say!("over the window {:#x} of {:?}: {:?}", game.id, game.class, game.place);
    let mut events: EventLoop<'static, Above> = EventLoop::try_new().context("the main loop")?;
    let handle = events.handle();
    signals::listen(&handle)?;
    let mut programs = Programs::default();
    let (file, mut windows) = (programs.file(game.program), all.clone());
    let strangers = find_strangers(&mut windows, &game.class, file.as_deref(), &mut programs);
    // KDE without Wayland has it too, but there the script could not put our window anywhere.
    let kwin = if desk::may_have_surfaces() {
        Kwin::begin(&game.class, strangers)
    } else {
        Err(anyhow!("our picture is a window of the X server"))
    };
    if let Err(e) = &kwin {
        say!("our picture cannot stand between other windows: {e:#}");
    }
    // A program of Linux needs the real mouse. Under a surface of the desktop only KWin can give it that, see `real.rs`.
    // Under a window it hears a mouse of our own, see `second.rs`. But that has to know where the windows are.
    let wine = programs.is_of_wine(game.program) || x.has_sign_of_wine(game.id).unwrap_or(false);
    let surface = wine || kwin.is_ok();
    let knows_places = x.knows_places();
    ensure!(surface || knows_places, NO_MOUSE);
    let (mut desk, sprite) = Desk::new(&handle, &x, surface)?;
    x.begin(desk.kind())?;
    let context = desk.open_card(options.card.as_deref())?;
    let other_card = x.card().zip(cards::of(context.display())).filter(|(theirs, ours)| theirs != ours);
    if let Some((theirs, ours)) = &other_card {
        say!("the desktop's X server works with the card {theirs} and we with {ours}, so all pictures are copied");
    }
    let real = Real::new(options.turns);
    let core = Core::new(handle.clone(), context, options)?;
    handle
        .insert_source(x.messages(), |event, (), above| match event {
            channel::Event::Msg(event) => above.heard(event),
            channel::Event::Closed => above.finish(Some("The way to the desktop's X server broke.".into())),
        })
        .map_err(|e| anyhow!("the X server's messages: {}", e.error))?;
    let mut above = Above {
        core,
        x,
        pictures: Pictures::new(other_card.is_some()),
        news: BTreeSet::new(),
        asked_at: Instant::now(),
        listening: None,
        lost_comes: false,
        borrowed: None,
        mice: Mice::new(&desk)?,
        desk,
        hand: Hand::new(sprite),
        real,
        knows: Knows::default(),
        clicks: Clicks::default(),
        kwin: kwin.ok(),
        knows_places,
        passed: all.iter().filter(|w| w.class == game.class && w.id != game.id).map(|w| w.id).collect(),
        class: game.class,
        game: game.id,
        file,
        all: Vec::new(),
        family: None,
        front: 0,
        active: false,
        // Until we know better, somebody else is in front, and our picture must not cover that.
        away: Instant::now().checked_sub(AWAY),
        parts: Vec::new(),
        room: None,
        look: true,
        layout: None,
        middle: None,
        loose: None,
        pulled: None,
        asked: HashMap::new(),
        sent: None,
        alone: None,
        deserted: None,
        programs,
        rhythm: Rhythm::default(),
        drawn: Instant::now(),
        rest_comes: false,
        sleep_comes: false,
        fault: String::new(),
    };
    above.screens_changed();
    above.open_ear();
    let why = above.turn(&mut events);
    while above.tidies_up() && events.dispatch(Duration::from_millis(10), &mut above).is_ok() {
        above.tried("the windows", Above::look_around);
    }
    above.hide();
    // The surface has to be gone before the script that knows it, and the game's window at home.
    above.desk.say_goodbye();
    above.wait_for_home();
    above.leave_mouse_there();
    above.say_goodbye(why);
    Ok(())
}

/// Writes which window is in front, now and after every change: one line of JSON each time. It ends together with its
/// input, so it never stays behind when the program that asked is gone.
pub fn watch() -> Result<()> {
    std::thread::spawn(|| {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        std::process::exit(0);
    });
    let x = X::new()?;
    let mut told = None;
    loop {
        let front = windows(&x)?.into_iter().find(|window| window.front);
        if told.as_ref() != Some(&front) {
            writeln!(io::stdout(), "{}", serde_json::to_string(&front)?)?;
            told = Some(front);
        }
        x.wait_for_active()?;
    }
}

/// All windows that could be enlarged, the one in front first.
pub fn list() -> Result<Vec<OpenWindow>> {
    windows(&X::new()?)
}

fn windows(x: &X) -> Result<Vec<OpenWindow>> {
    let (all, active) = (x.look()?, x.active()?);
    let front = family::asked(&all, active).map(|window| window.id);
    let open = |window: &Seen| OpenWindow {
        window: window.id,
        class: window.class.clone(),
        title: window.title.clone(),
        program: file_of(window.program),
        process: Some(window.program).filter(|process| *process > 0),
        w: window.place.w,
        h: window.place.h,
        front: front == Some(window.id),
    };
    Ok(all.iter().rev().filter(|window| family::stands_alone(&all, window)).map(open).collect())
}

/// With umu and Lutris the windows of all programs have the same class. Those of programs that lie elsewhere are no
/// part of the game, so they get another one here. Gives back their names.
fn find_strangers(all: &mut [Seen], class: &str, game: Option<&str>, programs: &mut Programs) -> BTreeSet<String> {
    let Some(game) = game.filter(|game| programs::is_shared(class, game)) else { return BTreeSet::new() };
    let mut names = BTreeSet::new();
    for window in all.iter_mut().filter(|window| window.class == class) {
        if programs.file(window.program).is_some_and(|file| programs::are_apart(game, &file)) {
            window.class.push_str(" of another program");
            names.insert(window.name.to_lowercase());
        }
    }
    // The script in KWin knows windows only by their names, and the game itself must stay the game there.
    for window in all.iter().filter(|window| window.class == class) {
        names.remove(&window.name.to_lowercase());
    }
    names
}

impl Host for Above {
    fn core(&self) -> &Core<Self> {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core<Self> {
        &mut self.core
    }
    fn canvas(&self) -> Option<&Canvas> {
        self.desk.shown.as_ref().filter(|shown| shown.answered).map(|shown| &shown.canvas)
    }
    fn rate(&self) -> i32 {
        self.desk.shown.as_ref().map_or(60_000, |shown| shown.screen.rate)
    }
    fn screens(&self) -> Vec<Monitor> {
        self.desk.monitors(&self.parts)
    }

    fn settle(&mut self) {
        self.clicks_go_on();
        if std::mem::take(&mut self.look) {
            self.tried("the windows", Self::look_around);
        }
        if std::mem::take(&mut self.core.changed) {
            self.refit();
            self.point_again();
        }
        self.dress_pointer();
        self.keep_looking();
        self.let_through();
        self.guard_buttons();
        self.look_for_listeners();
        if !self.sleep_comes
            && let Some(left) = self.pointer_to_sleep()
        {
            self.sleep_comes = true;
            self.after(left, |above| above.sleep_comes = false);
        }
        self.ask_for_pictures();
        self.work_on_picture();
        self.tell_view();
        self.tried("the X server", |above| above.x.flush());
    }

    /// A game that is in full screen by itself covers everything, and a window of ours could not hide it.
    fn deeds(&self) -> Wish {
        let full = self.family.as_ref().is_some_and(|family| family.main.full);
        let mut wish = self.core.wish.clone();
        wish.full_screen |= full;
        wish
    }

    fn wish_changed(&mut self) {
        self.hand.sprite.sleeping = false;
        self.hand.sprite.dress_again();
    }

    fn do_order(&mut self, order: Order) {
        let game = self.game;
        match order {
            Order::Minimise => self.tried("the game", |above| above.x.make_small(game)),
            Order::Front(_) => self.tried("the game", |above| above.x.bring_to_front(game)),
            Order::Close => {
                say!("the game is asked to close");
                self.tried("the game", |above| above.x.close(game));
            }
            // Our surface never has the keyboard, so keys are the business of the program that uses us. `obey` has done
            // the others already.
            _ => {}
        }
    }

    /// While we are off, nothing looks at the game. So it is done now.
    fn prepare_picture(&mut self) -> Result<()> {
        if self.desk.shown.is_some() {
            return Ok(());
        }
        let family = self.family.as_ref().context("the game has no window")?;
        let area = sizes::cut(family.area(), &self.core.wish);
        let keep = self.paint(area)?.context("the game has no picture")?;
        self.core.draw.start_comparing(Box::new(keep), Duration::ZERO)?;
        self.core.draw.compared(false);
        // The game's own pictures need a lot of room on the card.
        self.pictures.forget_all(&mut self.core.draw.renderer);
        Ok(())
    }

    fn view(&self) -> View {
        let Some(family) = &self.family else { return View::default() };
        let main = &family.main;
        let view = View {
            own: (main.place.w, main.place.h),
            on: self.core.wish.on,
            active: self.active,
            title: main.title.clone(),
            ..View::default()
        };
        let (Some(shown), Some(layout)) = (&self.desk.shown, &self.layout) else { return view };
        View {
            open: true,
            place: layout.place,
            window: layout.dots,
            scale: shown.scale,
            own: (layout.area.w, layout.area.h),
            made_from: self.core.eye.small(),
            cut: (layout.area.x - main.place.x, layout.area.y - main.place.y),
            full_screen: layout.frame.is_none(),
            screen: Some(shown.screen.name.clone()),
            ..view
        }
    }

    fn compose(&mut self) -> Result<()> {
        (self.core.draw.fresh, self.core.draw.looked) = (false, Instant::now());
        // When the last window has just gone, its last picture stays for a moment.
        let area = self.family.as_ref().and(self.layout.as_ref()).map(|layout| layout.area);
        let Some(area) = area else { return Ok(()) };
        let born = self.core.draw.newest();
        let Some(keep) = self.paint(area)? else { return Ok(()) };
        self.borrowed = self.family.as_ref().and_then(|family| self.pictures.borrowed(family.main.id));
        self.compare_scene(Box::new(keep), born)
    }

    /// When another program keeps the card busy, it can take longer than one turn until it reads the game's picture for
    /// us. Then the game may have drawn into the same place again, and what we got is a picture from several turns
    /// later. After it everything would jump back.
    fn is_too_late(&mut self) -> bool {
        // The X server has to look for it, so it is only asked when it can be true.
        let safe = self.screen_turn() / 2;
        let (Some(read), Some(ready)) = (self.borrowed, &mut self.pictures.ready) else { return false };
        if read.since.elapsed() < safe {
            return false;
        }
        ready.was_too_slow(&self.x, read).unwrap_or_else(|e| {
            self.cannot_know(e);
            false
        })
    }

    /// Is the picture that the card shows us the one that the X server has? This is only asked until it is known.
    fn was_read(&mut self, rgba: &[u8]) -> bool {
        let (Some(family), Some(part)) = (&self.family, self.core.draw.area()) else { return false };
        let main = family.main.id;
        let Some(form) = self.pictures.unproven(main) else { return false };
        let whole = rgba.len() as i64 == i64::from(part.w) * i64::from(part.h) * 4;
        // A box over the picture would be in the way.
        if !whole || !family.pieces.is_empty() {
            return true;
        }
        let still = self.drawn < self.core.draw.looked && self.news.is_empty();
        let copy = self.x.name(main).and_then(|named| self.x.copy(&named));
        if copy.is_ok_and(|copy| self.pictures.prove(form, &copy, rgba, &part, still)) {
            say!("this graphics driver shows pictures of the form {form:?} wrong, so all of them are copied");
            self.look_again();
        }
        self.tried("the memory for pictures", |above| above.x.stop_sharing());
        self.pictures.unproven(main).is_some()
    }

    /// If we know when a picture is finished, the right moment was chosen when we asked. And then nobody may wait: soon
    /// the game draws in the same place again.
    fn may_look(&mut self) -> bool {
        self.pictures.ready.is_some() || self.is_worth_it(self.core.draw.looked)
    }

    fn show(&mut self) -> Result<()> {
        let (wish, rate) = (self.deeds(), self.rate());
        let (Some(layout), Some(area)) = (self.layout.clone(), self.core.draw.area()) else { return Ok(()) };
        let all = Rect::new(0, 0, layout.dots.0, layout.dots.1);
        // The scene can still be the one before a change of the game's size.
        let place = layout.frame.map_or_else(|| sizes::stand((area.w, area.h), layout.dots, &wish), |f| f.picture);
        let bar = match (&layout.frame, &self.family) {
            (Some(frame), Some(family)) => {
                let scale = self.desk.shown.as_ref().map_or(1.0, |shown| shown.scale) as f32;
                let (title, dim) = (family.main.title.clone(), !self.active);
                let bar = Bar { title, wide: frame.outer.w, scale, buttons: BUTTONS, dim };
                Some((as_tex(&self.core.draw.bar(OWN_BAR, bar)?)?, frame.outer))
            }
            _ => None,
        };
        let Some(shown) = &self.desk.shown else { return Ok(()) };
        let Some(surface) = &shown.canvas.surface else { return Ok(()) };
        self.core.draw.paint(surface, layout.dots, place, &wish, rate, |filters| {
            if let Some((bar, outer)) = bar {
                let [r, g, b] = bars::COLOUR.map(|colour| f32::from(colour) / 255.0);
                filters.fill(layout.dots, all, [0.0; 4]);
                filters.fill(layout.dots, outer, [r, g, b, 1.0]);
                filters.put(bar, layout.dots, (outer.x, outer.y))?;
            } else if place != all {
                filters.fill(layout.dots, all, [0.0, 0.0, 0.0, 1.0]);
            }
            Ok(())
        })?;
        self.desk.ask_for_next()?;
        if self.core.draw.is_measured(self.core.ear.wants_speed()) {
            self.desk.ask_when_seen();
        }
        let Some(shown) = &mut self.desk.shown else { return Ok(()) };
        shown.canvas.hand_over()?;
        shown.handed = layout.frame.map_or(all, |frame| frame.outer);
        self.handed_over();
        Ok(())
    }

    fn report(&self) -> serde_json::Value {
        let place = |place: &Rect| [place.x, place.y, place.w, place.h];
        let family = self.family.as_ref();
        json!({
            "wish": self.core.wish, "view": self.core.told, "area": self.layout.as_ref().map(|layout| layout.area),
            "window": self.layout.as_ref().and_then(|layout| layout.frame).map(|frame| place(&frame.outer)),
            "game": family.map(|family| json!({
                "id": family.main.id, "title": family.main.title, "class": family.main.class,
                "place": place(&family.main.place), "frame": family.main.frame, "full": family.main.full,
                "small": family.main.small,
            })),
            "windows": family.iter().flat_map(|family| &family.pieces).map(|piece| json!({
                "id": piece.id, "title": piece.title, "real": place(&piece.real), "place": place(&piece.place),
                "bar": piece.bar, "menu": piece.free,
            })).collect::<Vec<_>>(),
            "kept": family.and_then(|family| family.kept).map(|kept| place(&kept)),
            "front": self.front, "kwin": self.kwin.is_some(), "through": self.hand.through,
            "straight": self.hand.straight, "glass": self.real.report(), "knows": self.game_is_sure(), "stretched": self.core.eye.report(),
            "filter": self.core.draw.used, "pointer": self.hand.at, "inside": self.hand.inside,
            "room": self.room, "screens": self.screens(), "signs": self.pictures.ready.is_some(), "late": self.core.draw.late,
        })
    }
}

impl Above {
    /// Windows can be gone at any time, so a request that fails is no reason to stop.
    fn tried(&mut self, what: &str, work: impl FnOnce(&mut Self) -> Result<()>) {
        if let Err(e) = work(self) {
            let fault = format!("{what}: {e:#}");
            if self.fault != fault {
                say!("{fault}");
                self.fault = fault;
            }
        }
    }

    // ---- what the desktop's X server says ----

    fn heard(&mut self, event: XEvent) {
        let Some(event) = self.heard_as_window(event) else { return };
        match event {
            XEvent::DamageNotify(event) => {
                let mut complete = false;
                self.tried("a picture", |above| above.x.heard_drawing(&event).map(|all| complete = all));
                self.window_drew(event.drawable, complete);
            }
            XEvent::ConfigureNotify(event) => {
                self.knows.moved(event.window, (event.x.into(), event.y.into()));
                self.look |= !self.is_stranger(event.window) && !self.went_along(&event);
            }
            XEvent::MapNotify(_)
            | XEvent::UnmapNotify(_)
            | XEvent::DestroyNotify(_)
            | XEvent::ReparentNotify(_)
            | XEvent::CirculateNotify(_) => self.look = true,
            XEvent::PropertyNotify(event) => self.look |= self.x.is_news(event.atom),
            XEvent::XfixesCursorNotify(_) => self.hand.redrawn = true,
            XEvent::XinputMotion(event) if self.x.is_mouse(event.deviceid) => {
                self.game_moves_pointer((event.root_x >> 16, event.root_y >> 16));
            }
            // While a press is held, the mice themselves tell all this, and at once. See `listen_to_mice`.
            XEvent::XinputRawMotion(event) if self.x.is_mouse(event.deviceid) => {
                let step = self.x.step(&event).unwrap_or_default();
                self.clicks.moved_on(step);
            }
            XEvent::XinputRawButtonPress(event) if self.x.is_mouse(event.deviceid) => self.clicks.pressed_more(),
            XEvent::XinputRawButtonRelease(event) if self.x.is_mouse(event.deviceid) => {
                self.clicks.let_go(event.detail);
            }
            // This is the pointer of the X server.
            XEvent::XinputRawMotion(event) => {
                if let Some(step) = self.x.step(&event) {
                    self.mouse_moved(step);
                    self.moved_aside();
                }
            }
            XEvent::XinputRawButtonPress(_) => self.button_changed(true),
            XEvent::XinputRawButtonRelease(_) => self.button_changed(false),
            XEvent::ButtonPress(event) => self.button_is_held(&event),
            XEvent::ButtonRelease(event) => self.click_is_ours(&event),
            // The mouse was somewhere else on the desktop and is over a window of the X server now.
            XEvent::LeaveNotify(event)
                if event.detail == NotifyDetail::INFERIOR && event.mode == NotifyMode::NORMAL =>
            {
                self.mouse_came((event.root_x.into(), event.root_y.into()));
            }
            XEvent::ClientMessage(event) if self.x.is_echo(&event) => self.heard_echo(),
            XEvent::ClientMessage(event) => {
                if let Some((window, number)) = self.x.answer(&event) {
                    self.game_answered(window, number);
                    if chatty() {
                        say!("the window {window:#x} answered question {number}, it knows: {}", self.game_is_sure());
                    }
                }
            }
            XEvent::XinputHierarchy(_) => self.tried("the mice", |above| above.x.find_mice()),
            XEvent::XinputDeviceChanged(_) => self.tried("the mice", |above| above.x.mouse_changed()),
            XEvent::RandrScreenChangeNotify(_) => self.screens_changed(),
            XEvent::Error(error) => {
                if chatty() {
                    say!("the X server says: {error:?}");
                }
                self.question_failed(error.sequence);
            }
            _ => {}
        }
    }

    /// An ordinary window of another program. When the player moves it, that is not our business.
    fn is_stranger(&self, id: u32) -> bool {
        self.all.iter().any(|w| w.outer == id && !w.free && w.owner == 0 && w.class != self.class)
    }

    /// One of the game's windows has something new in it. `complete`: all of it, so nothing more follows.
    fn window_drew(&mut self, window: u32, complete: bool) {
        let born = self.now();
        if complete {
            self.picture_came(born, window);
        } else {
            self.after(COMPLETE, move |above| above.picture_came(born, window));
        }
    }
    fn picture_came(&mut self, born: Duration, window: u32) {
        self.core.draw.came(born, window == self.game);
        self.news.insert(window);
        self.drawn = Instant::now();
        if !std::mem::replace(&mut self.rest_comes, true) {
            self.after(REST.0, Self::rested);
        }
    }

    /// The last picture of ours is on the screen, and the desktop wants the next one.
    fn next_is_wanted(&mut self) {
        let Some(shown) = &mut self.desk.shown else { return };
        shown.canvas.waiting = None;
        self.core.changed |= shown.hides.replace(shown.handed) != Some(shown.handed);
        self.get_in_step();
    }

    /// The desktop wants the next picture. A game that waits for the screen draws just after this moment, so its
    /// picture that lies here now is almost one turn old, and that would be so every time. It is left out once, and
    /// from then on each picture goes to the desktop as soon as the game has drawn it.
    fn get_in_step(&mut self) {
        let (now, turn) = (Instant::now(), self.screen_turn());
        let (waited, work) = self.core.draw.waits(self.now());
        if self.slowest().is_some() || !self.rhythm.leave_out(now, waited, work, turn) {
            return;
        }
        let old = self.core.draw.unseen();
        if chatty() {
            say!("a picture that waited {waited:?} is left out, the card needs {work:?}");
        }
        if let Some(shown) = &mut self.desk.shown {
            shown.canvas.left_out = old.map(|old| (now, old));
        }
    }

    fn rested(&mut self) {
        let sure = self.pictures.ready.as_ref().is_some_and(|ready| ready.sure);
        let left = if sure { REST.1 } else { REST.0 }.saturating_sub(self.drawn.elapsed());
        if left.is_zero() {
            self.rest_comes = false;
            self.look_again();
        } else {
            self.after(left, Self::rested);
        }
    }

    /// Finds the game's windows again, and who has the keyboard.
    fn look_around(&mut self) -> Result<()> {
        (self.all, self.front) = (self.x.look()?, self.x.active()?);
        let room = self.x.room().ok();
        // When a panel comes or goes, our window has to stand beside it.
        self.core.changed |= std::mem::replace(&mut self.room, room) != room;
        let there: BTreeSet<u32> = self.all.iter().map(|window| window.program).collect();
        self.programs.forget_all_but(|program| there.contains(&program));
        self.knows.forget_all_but(|id| self.all.iter().any(|window| window.id == id));
        let strangers = find_strangers(&mut self.all, &self.class, self.file.as_deref(), &mut self.programs);
        if let Some(Err(e)) = self.kwin.as_mut().map(|kwin| kwin.let_go(strangers)) {
            say!("the script in KWin does not know all programs: {e:#}");
        }
        self.find_helpers();
        let main = family::main(&self.all, &self.class, self.game, &self.passed).cloned();
        let game = main.as_ref().map_or(self.game, |main| main.id);
        if game != self.game {
            say!("another window has the game's picture now: {game:#x}");
            self.bring_game_home();
            (self.game, self.middle, self.loose) = (game, None, None);
            let program = main.as_ref().map(|main| main.program);
            self.file = program.and_then(|program| self.programs.file(program)).or(self.file.take());
        }
        let front = self.all.iter().find(|window| window.id == self.front);
        let active = front.is_some_and(|window| family::belongs(&self.all, window, &self.class));
        if self.active != active {
            (self.active, self.away) = (active, (!active).then(Instant::now));
            (self.real.touched, self.real.covered) = (Some(Instant::now()), 0);
            self.core.changed = true;
            // Only then somebody else is really in front.
            self.after(AWAY, |above| (above.core.changed, above.look) = (true, true));
        }
        self.look_who_made(main.as_ref());
        if let Some(main) = &main {
            self.take_menus_along(main.id, &main.place);
        }
        let main = main.map(|main| Seen { full: main.full || self.covers_screen(&main.place), ..main });
        let family = main.map(|main| {
            let screen = self.part(&main.place).map_or(main.place, |part| part.place);
            family::find(&self.all, &main, screen, active)
        });
        if self.family != family {
            self.game_was_moved(family.as_ref());
            self.family = family;
            self.core.changed = true;
            self.look_again();
        }
        self.stay_on_top();
        Ok(())
    }

    /// Wine keeps the pointer for a game in a window that nobody sees. Sometimes that one belongs to a helper program
    /// of Wine and not to the game. Then it counts as the game's own.
    fn find_helpers(&mut self) {
        let Some(game) = self.all.iter().find(|window| window.id == self.game).map(|window| window.program) else {
            return;
        };
        let mut wine = |program: u32| self.programs.wine(program);
        for window in self.all.iter_mut().filter(|window| window.input_only && window.program != game) {
            if wine(window.program).is_some_and(|its| wine(game) == Some(its)) {
                window.program = game;
            }
        }
    }

    /// If somebody else moved the game's own window, for example with a key of the desktop, our window follows it.
    fn game_was_moved(&mut self, new: Option<&Family>) {
        let (Some(old), Some(new)) = (&self.family, new) else { return };
        let corner = |family: &Family| (family.main.place.x, family.main.place.y);
        let along = self.real.may_have_moved_it(corner(new));
        let ours = self.asked.get(&new.main.id) == Some(&corner(new)) || along || self.hand.drags_window();
        let ours = ours || self.was_just_scaled();
        if chatty() && old.main.place != new.main.place {
            let (from, to) = (&old.main, &new.main);
            say!(
                "the game's window went from {:?} {} to {:?} {}, ours: {ours}",
                from.place,
                from.full,
                to.place,
                to.full
            );
        }
        if old.main.id == new.main.id && self.real.had_put_it(&old.main.place, &new.main.place) {
            self.asked.remove(&new.main.id);
            return;
        }
        // A game that goes to full screen by itself comes back later. So its window still belongs where it was.
        let ours = ours || new.main.full;
        if old.main.id == new.main.id && corner(old) != corner(new) && !ours {
            self.was_pushed();
            self.close_way();
            self.forget_home();
            (self.middle, self.loose) = (None, None);
            self.asked.remove(&new.main.id);
        }
    }

    /// Our surface has another size or scale.
    fn surface_changed(&mut self) {
        (self.core.changed, self.core.draw.again) = (true, true);
        self.hand.sprite.dress_again();
    }

    fn screens_changed(&mut self) {
        match self.x.screens() {
            Ok(parts) => self.parts = parts,
            Err(e) => say!("the screens: {e:#}"),
        }
        self.forget_ways();
        (self.core.changed, self.look) = (true, true);
        self.tell_screens();
    }

    // ---- sizes and places ----

    /// Another program is really in front, not only for a moment.
    pub fn is_away(&self) -> bool {
        self.away.is_some_and(|since| since.elapsed() >= AWAY)
    }

    /// Another program is in front, and our picture cannot lie below it. Desktops that put windows side by side do not lift
    /// the one in front above the game's, and our picture is bigger than the game.
    fn would_hide_others(&self, game: &Seen) -> bool {
        if self.kwin.is_some() || !self.is_away() {
            return false;
        }
        let order = |id: u32| self.all.iter().position(|window| window.id == id && !window.small);
        let below = || {
            let (front, own) = (order(self.front)?, order(game.id)?);
            let screen = |place: &Rect| self.part(place).map(|part| part.place);
            Some(front < own && screen(&self.all[front].place) == screen(&game.place))
        };
        !self.desk.can_stay_behind() || below().unwrap_or(false)
    }

    /// The screen that has most of this place.
    fn part(&self, place: &Rect) -> Option<&x::Part> {
        self.parts.iter().max_by_key(|part| part.place.common(place).map_or(0, |common| common.dots()))
    }

    /// A game leaves its own full screen in two steps: first the mark for that goes, and a moment later its window gets
    /// its old size. In between it must not count as an ordinary window, or a new place would be worked out for it.
    fn covers_screen(&self, place: &Rect) -> bool {
        self.part(place).is_some_and(|part| place.common(&part.place) == Some(part.place))
    }

    /// The screen for our picture: the one that the player wants, or the one where the game is.
    fn screen(&self, place: &Rect, wish: &Wish) -> Option<(Screen, x::Part)> {
        let screens = self.desk.screens(&self.parts);
        let wanted = wish.screen.as_ref().filter(|_| wish.full_screen);
        let part = wanted.and_then(|name| self.parts.iter().find(|part| part.name == *name));
        let part = part.or_else(|| self.part(place))?;
        let found = screens.iter().find(|screen| screen.name == part.name).or(screens.first())?;
        Some((found.clone(), part.clone()))
    }

    /// Works out how everything stands, and puts our picture there.
    fn refit(&mut self) {
        let Some(family) = self.family.clone() else { return self.nothing_to_see() };
        self.alone = None;
        if self.is_on_its_way(&family.main.place) {
            return self.find_no_way();
        }
        let wish = self.deeds();
        // The desktop may not have named its screens yet.
        let Some((screen, part)) = self.screen(&family.main.place, &wish) else { return };
        if !wish.on || family.main.small || self.would_hide_others(&family.main) {
            if !family.main.small && self.tidies_up() {
                return;
            }
            self.hide();
            self.bring_game_home();
            return self.watch(&family, false);
        }
        self.hand.leaves = None;
        if self.desk.shown.is_none() {
            // The click that brings the game to the front ends first, where it began.
            if self.is_pressed_elsewhere() {
                self.after(PRESSED, |above| above.core.changed = true);
                return self.find_no_way();
            }
            self.look_for_first_hold();
        }
        self.listen_for_pictures();
        self.watch(&family, true);
        // Only the script in KWin can put a low layer right above the game.
        let on_top = (wish.full_screen || self.kwin.is_none()) && !self.is_away();
        match self.desk.show(&screen, on_top, (family.main.id, self.room.unwrap_or(part.place))) {
            Ok(false) => {}
            Ok(true) => {
                // The mouse did these over the old one.
                self.hand.early.clear();
                self.window_is_new();
            }
            Err(e) => return self.finish(Some(format!("Our picture cannot be shown: {e:#}"))),
        }
        self.desk.set_awake(wish.awake && self.active);
        let Some(shown) = self.desk.shown.as_mut().filter(|shown| shown.answered) else { return self.find_no_way() };
        shown.measure();
        if let Err(e) = shown.make_surface(self.core.draw.renderer.egl_context()) {
            return self.finish(Some(format!("Our picture cannot be shown: {e:#}")));
        }
        let (dots, scale, resized) = (shown.dots, shown.scale, shown.canvas.resized);
        let grid = Grid { part: part.place, times: f64::from(dots.0) / f64::from(part.place.w.max(1)) };
        self.hand.sprite.fine = scale / grid.times;
        self.scale_home(scale / grid.times);
        let area = sizes::cut(family.area(), &wish);
        let home = self.at_home(&family.main);
        let frame = (!wish.full_screen).then(|| self.window(&home, (area.w, area.h), &grid, scale, &wish));
        let place = frame.map_or_else(|| sizes::stand((area.w, area.h), dots, &wish), |frame| frame.picture);
        let layout = Layout { area, place, frame, dots, grid };
        let home = self.resting_place(&home, &layout);
        self.find_way(&layout, home);
        self.put_game_under(&family, &layout, home);
        self.core.draw.again |= resized;
        if self.layout.as_ref() != Some(&layout) {
            self.core.draw.again = true;
            if self.layout.as_ref().is_none_or(|old| old.area != area) {
                self.look_again();
            }
            self.hand.sprite.dress_again();
            self.layout = Some(layout);
        }
        self.set_regions();
    }

    /// Our own window: its size and its place. `main`: the game's one, where it stands without us.
    fn window(&self, main: &Seen, own: Size, grid: &Grid, scale: f64, wish: &Wish) -> Frame {
        let under = grid.onto_surface(main.whole());
        let room = self.room_on(grid);
        let wish = match self.pulled {
            Some(wide) => &Wish { window: WindowSize::Wide(wide.max(1) as u32), ..wish.clone() },
            None => wish,
        };
        let size = window_size(own, (under.w, under.h), room, scale, wish);
        let frame = |middle: (i32, i32)| Frame::new(size, middle, (under.w, under.h), room, scale);
        // Behind niri nobody knows where the game stands. In the middle of the screen is the best guess.
        let begins = if self.knows_places { under.middle() } else { room.middle() };
        let new = frame(self.middle.unwrap_or(begins));
        let loose = self.pulled.is_some() || self.loose == Some(self.core.wish.window);
        if loose { new } else { frame(new.outer.moved_into(&room).middle()) }
    }

    /// The part of the screen that panels leave free, on our surface.
    fn room_on(&self, grid: &Grid) -> Rect {
        grid.onto_surface(self.room.and_then(|room| room.common(&grid.part)).unwrap_or(grid.part))
    }

    /// The nearest size to this one that our window can have.
    fn allowed(&self, size: Size) -> Size {
        let (Some(layout), Some(family), Some(shown)) = (&self.layout, &self.family, &self.desk.shown) else {
            return size;
        };
        let under = layout.grid.onto_surface(family.main.whole());
        let wish = Wish { window: WindowSize::Wide(size.0.max(1) as u32), ..self.deeds() };
        let (own, room) = ((layout.area.w, layout.area.h), self.room_on(&layout.grid));
        window_size(own, (under.w, under.h), room, shown.scale, &wish)
    }

    /// The game's own window has to stand where our picture hides it, and its boxes where we draw them. `home`: where
    /// it stands as long as neither the glass nor the script in KWin wants it somewhere else.
    fn put_game_under(&mut self, family: &Family, layout: &Layout, home: (i32, i32)) {
        let (id, now, area) = (family.main.id, (family.main.place.x, family.main.place.y), layout.area);
        self.remember_home(&family.main, home);
        // Before our picture is on the screen, one would see how it moves.
        let Some(hides) = self.desk.shown.as_ref().and_then(|shown| shown.hides) else { return };
        if self.real.goes_along() || self.real.is_held() {
            // The script has it, and brings it home when that is over. And it may not move under a button that the
            // player holds. We come here again when that is let go.
        } else if !self.click_is_read() {
            // And here too.
        } else if let Some(fit) = self.real.fit {
            // Our own window does not hide the corner. And the mouse that turns the game's view would stay behind.
            if hides == Rect::new(0, 0, layout.dots.0, layout.dots.1) && !self.hand.through {
                self.put_game_in_corner(id, now, (fit.at.0 + now.0 - area.x, fit.at.1 + now.1 - area.y));
            }
        } else {
            self.ask_to_move(id, home, now);
        }
        self.put_boxes_right(family);
    }

    /// The nearest place to where the game's window stands now that our picture hides.
    fn resting_place(&self, main: &Seen, layout: &Layout) -> (i32, i32) {
        let (whole, grid, part) = (main.whole(), &layout.grid, &layout.grid.part);
        let on_screen = whole.common(part).is_some();
        let to = if let Some(frame) = &layout.frame {
            let under = grid.onto_surface(whole);
            let place = frame.hides((under.w, under.h), self.room_on(grid));
            // Only if it is needed: rounding on a scaled desktop must not move it around.
            let there = (place.x - under.x).abs() <= 1 && (place.y - under.y).abs() <= 1;
            let (x, y) = if there { (whole.x, whole.y) } else { grid.onto_x((place.x, place.y)) };
            Rect { x, y, ..whole }
        } else if main.full && on_screen {
            whole
        } else if on_screen {
            whole.moved_into(part)
        } else {
            whole.middle_of(part)
        };
        // The pointer of the X server cannot leave the screen. So if there is not enough room, the frame hangs out.
        let inside = Rect { x: to.x + main.frame[0], y: to.y + main.frame[2], ..main.place }.moved_into(part);
        (inside.x, inside.y)
    }

    /// Everything can be passed on to the programs of Wine. Those of Linux need the real mouse.
    fn look_who_made(&mut self, main: Option<&Seen>) {
        let Some(main) = main else { return };
        let wine = self.programs.is_of_wine(main.program) || self.x.has_sign_of_wine(main.id).unwrap_or(false);
        if self.real.native != wine {
            return;
        }
        (self.real.native, self.core.changed) = (!wine, true);
        if wine || self.desk.is_window() { self.hold_pointer_again() } else { self.give_pointer_back(true) }
    }

    fn put_boxes_right(&mut self, family: &Family) {
        self.asked.retain(|id, _| family.has(*id));
        for (id, to) in family.misplaced(false) {
            let now = family.pieces.iter().find(|piece| piece.id == id).map(|piece| (piece.real.x, piece.real.y));
            self.ask_to_move(id, to, now.unwrap_or(to));
        }
        // A program that only listens to the real mouse knows its menus only where they really stand.
        if !self.real.native || self.real.is_clicking() {
            return;
        }
        for (id, to) in family.misplaced(true).collect::<Vec<_>>() {
            self.tried("a menu", |above| above.x.move_to(id, to));
            self.family.iter_mut().for_each(|family| family.was_put(id, to));
            self.menu_was_moved();
        }
    }

    fn ask_to_move(&mut self, id: u32, to: (i32, i32), now: (i32, i32)) {
        if to != now && self.asked.insert(id, to) != Some(to) {
            self.tried("a window", |above| above.move_window(id, to));
        }
    }
    /// Asks the desktop to move this window, so that its inside begins here.
    fn move_window(&self, id: u32, to: (i32, i32)) -> Result<()> {
        let beside = self.all.iter().find(|window| window.id == id).map_or((0, 0), |window| window.beside);
        self.x.move_to(id, (to.0 - beside.0, to.1 - beside.1))
    }

    /// The game's own window, on our surface.
    fn game_on_surface(&self) -> Option<Rect> {
        Some(self.layout.as_ref()?.grid.onto_surface(self.family.as_ref()?.main.place))
    }

    /// The player let go of our window. If the pointer is on another screen now, the window goes there.
    fn dropped(&mut self) {
        let Some(layout) = &self.layout else { return };
        let grid = layout.grid;
        let at = grid.onto_x((self.hand.at.0 as i32, self.hand.at.1 as i32));
        let there = |part: &&x::Part| part.place.contains(f64::from(at.0), f64::from(at.1));
        let Some(part) = self.parts.iter().find(there).filter(|part| part.place != grid.part).cloned() else { return };
        let Some(main) = self.family.as_ref().map(|family| family.main.clone()) else { return };
        // The game's own window goes there, and ours always follows it.
        let whole = main.whole();
        let to = Rect { x: at.0 - whole.w / 2, y: at.1, ..whole }.moved_into(&part.place);
        let to = (to.x + main.frame[0], to.y + main.frame[2]);
        (self.middle, self.loose, self.sent) = (None, None, Some((to, Instant::now())));
        self.forget_home();
        self.asked.remove(&main.id);
        self.tried("the game", |above| above.move_window(main.id, to));
        self.after(CHANGE, |above| above.core.changed = true);
    }

    /// Until the game's window is on the other screen, everything stays as it is. Otherwise we would pull it back.
    fn is_on_its_way(&mut self, place: &Rect) -> bool {
        let waits = self.sent.is_some_and(|(to, since)| (place.x, place.y) != to && since.elapsed() < CHANGE);
        if !waits {
            self.sent = None;
        }
        waits
    }

    /// Says where our surface is solid and where it wants the mouse.
    fn set_regions(&mut self) {
        let (Some(layout), Some(family)) = (&self.layout, &self.family) else { return };
        let (grid, all) = (layout.grid, Rect::new(0, 0, layout.dots.0, layout.dots.1));
        let (solid, reach) = layout.frame.map_or((all, all), |frame| (frame.outer, frame.reach()));
        let (mut mouse, mut holes) = (Vec::new(), Vec::new());
        if self.hand.straight || self.real.given {
            // Beside the picture another window could lie below us, and in our own window there is our bar.
            if layout.place != all {
                mouse.extend([(reach, Gets::We), (layout.place, Gets::Game)]);
            }
            // The bars that we draw for boxes are ours. Another box can lie over them.
            for piece in &family.pieces {
                mouse.push((layout.on_picture(piece.place), Gets::Game));
                if piece.bar {
                    let Rect { x, y, w, .. } = piece.place;
                    mouse.push((layout.on_picture(Rect::new(x - 1, y - BAR - 1, w + 2, BAR + 1)), Gets::We));
                }
            }
        } else {
            // A quick movement would leave our window before anybody can hold the pointer.
            mouse.push((if self.place_that_keeps().is_some() { all } else { reach }, Gets::We));
            // Only the game's own window may get the mouse. A click on another program below us would be a bad
            // surprise.
            if self.hand.through {
                mouse.push((grid.onto_surface(family.main.place), Gets::Game));
            }
            if self.desk.is_window() && !self.needs_no_holes() {
                let real = family.pieces.iter().map(|piece| piece.real);
                holes.extend([family.main.place].into_iter().chain(real).map(|place| grid.onto_surface(place)));
            }
        }
        let (gap, corners) = (self.gap(), self.own_corners());
        self.core.draw.again |= self.desk.set_regions(Regions { solid, gap, mouse, corners, holes });
    }

    /// Many desktops tell a window that nobody can see to draw only one picture a second: Sway, labwc, niri and GNOME.
    /// Then a film would stand still under our picture. For them a few dots over the middle of the game count as
    /// see-through, and so the game counts as visible. KWin and desktops without Wayland do not need that.
    fn gap(&self) -> Option<Rect> {
        let needs = self.kwin.is_none() && self.desk.kind() != Kind::Alone;
        let (x, y) = self.game_on_surface().filter(|_| needs)?.middle();
        Some(Rect::new(x, y, 2, 2))
    }

    /// Listens to the game's windows. While we are off, nobody has to know when it draws.
    fn watch(&mut self, family: &Family, on: bool) {
        let ids: Vec<u32> = [family.main.id].into_iter().chain(family.pieces.iter().map(|piece| piece.id)).collect();
        let drawn: &[u32] = if on { &ids } else { &[] };
        self.tried("a window", |above| above.x.watch(&ids, drawn));
    }

    /// Nothing of us is on the desktop any more, and the mouse belongs to the game again.
    fn hide(&mut self) {
        if self.desk.shown.is_none() {
            return;
        }
        self.forget_ways();
        self.pointer_gone();
        (self.hand.through, self.hand.leaves) = (false, None);
        // A layer takes that along when it goes. A window of the X server does not.
        self.desk.set_awake(false);
        (self.desk.shown, self.desk.old) = (None, None);
        self.x.cover = 0;
        self.layout = None;
        self.remind_of_hold();
        self.go_straight();
        self.core.draw.forget_scenes();
        self.stop_listening();
        self.tried("the X server", |above| above.x.flush());
    }

    /// No window of the game is there. Some games open another one at once.
    /// The game goes on without us, so ending is always better than a big picture that nobody can make normal again.
    fn look_for_listeners(&mut self) {
        if !self.core.ear.is_alone() {
            self.deserted = None;
        } else if let Some(since) = self.deserted {
            if since.elapsed() >= DESERTED {
                say!("nobody listens any more");
                self.finish(None);
            }
        } else {
            self.deserted = Some(Instant::now());
            // Any message brings the next round, where this is looked at again.
            self.after(DESERTED + Duration::from_millis(1), |_| {});
        }
    }

    fn nothing_to_see(&mut self) {
        let since = *self.alone.get_or_insert_with(|| {
            say!("no window of the game is left");
            Instant::now()
        });
        let next = if since.elapsed() < CHANGE {
            CHANGE
        } else if since.elapsed() < PATIENCE {
            self.hide();
            PATIENCE
        } else {
            return self.finish(None);
        };
        self.after(next.saturating_sub(since.elapsed()) + Duration::from_millis(1), |above| {
            above.core.changed |= above.alone.is_some();
        });
    }

    // ---- the picture ----

    /// Draws all windows of the game into the next scene. The answer has to be kept until the card has read it. None:
    /// the game's first picture is not finished yet.
    fn paint(&mut self, area: Rect) -> Result<Option<Vec<GlesTexture>>> {
        let family = self.family.as_ref().context("the game has no window")?;
        let draw = &mut self.core.draw;
        self.pictures.keep_only(|id| id == family.main.id || family.pieces.iter().any(|piece| piece.id == id));
        let mut texture = |id: u32| self.pictures.newest(&mut self.x, &mut draw.renderer, id);
        let Some(main) = texture(family.main.id)? else { return Ok(None) };
        // From the bottom to the top.
        let mut parts = vec![(main, family.main.place, false, OWN_BAR, "")];
        for piece in &family.pieces {
            // A menu can be gone already, and a new one is not always finished.
            if let Ok(Some(picture)) = texture(piece.id) {
                parts.push((picture, piece.place, piece.bar, piece.id, &piece.title));
            }
        }
        let mut drawn = Vec::new();
        for (picture, place, bar, id, title) in parts {
            let place = Rect { x: place.x - area.x, y: place.y - area.y, ..place };
            let bar = bar.then(|| draw.bar(id, Bar::of_box(title.to_owned(), place.w))).transpose()?;
            drawn.push((picture, place, bar));
        }
        let with_bar = family.pieces.iter().filter(|piece| piece.bar).map(|piece| piece.id);
        draw.keep_bars(&with_bar.chain([OWN_BAR]).collect::<Vec<_>>());
        let corner = &family.main.place;
        let part = Rect { x: area.x - corner.x, y: area.y - corner.y, ..area };
        draw.paint_scene(part, |frame| {
            for (picture, place, bar) in &drawn {
                if let Some(bar) = bar {
                    draw_bar(frame, bar, *place)?;
                }
                let all = [Rectangle::from_size((picture.width() as i32, picture.height() as i32).into())];
                let at = (place.x, place.y).into();
                frame.render_texture_at(picture, at, 1, 1.0, Transform::Normal, &all, &[], 1.0)?;
            }
            Ok(())
        })?;
        Ok(Some(drawn.into_iter().map(|(picture, ..)| picture).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_on_a_scaled_screen_come_back() {
        let grid = Grid { part: Rect::new(1920, 0, 1280, 720), times: 1.5 };
        let place = Rect::new(1920 + 100, 50, 640, 480);
        assert_eq!(grid.onto_surface(place), Rect::new(150, 75, 960, 720));
        for (x, y) in [(1920, 0), (2020, 50), (2021, 51), (3199, 719)] {
            let there = grid.onto_surface(Rect::new(x, y, 1, 1));
            assert_eq!(grid.onto_x((there.x, there.y)), (x, y));
        }
    }

    #[test]
    fn parts_of_the_game_lie_on_its_picture() {
        let (area, place) = (Rect::new(100, 50, 640, 360), Rect::new(0, 0, 1920, 1080));
        let grid = Grid { part: place, times: 1.0 };
        let layout = Layout { area, place, frame: None, dots: (1920, 1080), grid };
        assert_eq!(layout.on_picture(area), place);
        assert_eq!(layout.on_picture(Rect::new(110, 60, 20, 10)), Rect::new(30, 30, 60, 30));
        assert_eq!(layout.on_picture(Rect::new(90, 40, 5, 5)), Rect::new(-30, -30, 15, 15), "beside it");
    }

    #[test]
    fn our_window_is_never_smaller_than_the_game() {
        let room = Rect::new(0, 0, 1920, 1036);
        let size = |window| {
            let wish = Wish { on: true, full_screen: false, window, ..Wish::default() };
            window_size((1280, 720), (1280, 750), room, 1.0, &wish)
        };
        let auto = size(WindowSize::Auto);
        assert!(auto.0 > 1280 && auto.0 < 1920 && auto.1 + 29 < 1036, "{auto:?}");
        assert!(size(WindowSize::Times(0.3)).1 + 29 >= 750);
        assert_eq!(size(WindowSize::Wide(1600)), (1600, 900));
    }

    #[test]
    fn a_picture_is_not_only_a_dot_smaller_than_the_game() {
        let wish = Wish { on: true, full_screen: false, window: WindowSize::Wide(1279), ..Wish::default() };
        let bare = |own: Size, room: Rect| window_size(own, own, room, 1.0, &wish);
        assert_eq!(bare((1280, 720), Rect::new(0, 0, 1920, 1036)), (1280, 720));
        let full = bare((1920, 1080), Rect::new(0, 0, 1920, 1080));
        assert!(full.0 + 2 <= 1920 && full.0 >= 1918, "there is no room for all of it: {full:?}");
    }
}
