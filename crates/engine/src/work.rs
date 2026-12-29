//! From the game's picture to the big one: the thinking part. Where the pictures come from and how the result gets into a
//! window is different on each system, the rest stands here:
//!
//! 1. The game drew something, and somebody puts that into the next scene.
//! 2. The graphics card compares the scene with the last one. Many games send sixty equal pictures a second, and those
//!    end here.
//! 3. The filter works on the part that changed.
//! 4. The result is drawn into our window, as soon as the desktop wants a new picture.
//!
//! We never wait for the graphics card. Somebody calls `compared` when it is done.
use std::{
    any::Any,
    collections::VecDeque,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use shiocore::{Filter, Fit, Model, Rect, Speed, Wish, stretch::Plan};
use shiocore_filters::{
    Change, Checked, Compare, Done, Filters, Finish, Gpu, Kind, Network, Pace, Reading, Tex, Timer, Undo,
};

use crate::say;

/// After this time without a sign the desktop does not show our window, for example because it is made small.
pub const HIDDEN: Duration = Duration::from_millis(100);
/// When so much of the picture changes at once, it is a new scene or a film. Falling snow and blinking signs change
/// less.
const NEW_SCENE: f32 = 0.4;

/// So long after a picture the card is done with it for sure.
const CHECKED: Duration = Duration::from_millis(60);
/// For so long pictures are left out in which something wrong can be.
const LATE: Duration = Duration::from_millis(100);

/// If the player wants fewer pictures than the screen can show: the time between two of them. `turn`: the one of the
/// screen.
pub fn slowest(wish: &Wish, turn: Duration) -> Option<Duration> {
    let most = wish.most.filter(|_| wish.on)?;
    Some(Duration::from_secs_f64(1.0 / f64::from(most.clamp(1, 1000)))).filter(|slowest| *slowest > turn)
}

/// `T` owns a scene's picture on the graphics card.
pub struct Work<T> {
    pub filters: Filters,
    compare: Compare,
    /// The scene that the filter works with, and the next one.
    scenes: [Option<Scene<T>>; 2],
    now: usize,
    /// The game drew something, and when that was finished, on the clock of the desktop.
    pub fresh: bool,
    finished: Duration,
    checking: Option<Checking>,
    /// Since when all scenes came too late, and how many there were from the start.
    late_since: Option<Instant>,
    pub late: u64,
    /// The scene is new and not in our window yet.
    ready: bool,
    /// Our window has to be drawn again although the game did nothing.
    pub again: bool,
    /// If the player wants fewer pictures than the screen can show: the regular time of the next one.
    pub due: Option<Instant>,
    loader: Loader,
    /// The filter that drew the last picture.
    pub used: Option<Filter>,
    timer: Timer,
    pace: Pace,
    /// The wished filter and the lighter ones after it.
    chain: Vec<Filter>,
    /// How long the card worked on the last pictures, in milliseconds, and on the newest one.
    work: Vec<f32>,
    newest_work: f32,
    /// Somebody looks soon whether the picture stands still.
    calm_comes: bool,
    /// Why another filter than the wished one works, and whether that has been told.
    lighter: Option<String>,
    lighter_told: bool,
    count: Count,
    counted: Instant,
    /// So many new pictures there were since the start.
    pub pictures: u64,
    /// The filter worked on a picture that the game had stretched, and nobody has looked yet whether that was right.
    /// The card got the question at this moment.
    unchecked: Option<Instant>,
    /// How well that picture fitted to what was thought.
    pub check: Option<Checked>,
    /// A picture that the card copies for us at the moment.
    reading: Option<(Reading, (i32, i32))>,
    /// The number of the scene in the game, and when it changed.
    scene: (u32, Instant),
    stream: Stream,
    /// When the last scene was made.
    pub looked: Instant,
    /// When the game's picture was finished that is in the scene but not in our window yet, on the clock of the desktop.
    born: Option<Duration>,
    /// The same for the picture that is handed over right now, if somebody wants to know how long it takes.
    measured: Option<Duration>,
    delays: Delays,
}

/// How the game sends its pictures.
#[derive(Default)]
struct Stream {
    /// When the last one of the biggest window came, and the usual time between two of those.
    last: Duration,
    gap: Duration,
}

impl Stream {
    /// `main`: it belongs to the biggest window. Small ones often draw at the same time as that one.
    fn came(&mut self, now: Duration, main: bool) {
        if main {
            // How long a pause was says nothing about the pace.
            let gap = now.saturating_sub(self.last).min(Duration::from_millis(50));
            (self.gap, self.last) = ((self.gap * 7 + gap) / 8, now);
        }
    }
    /// More than two pictures come for each one that the screen can show.
    fn crowded(&self, turn: Duration) -> bool {
        self.gap * 2 < turn
    }
}

/// How long pictures take, in milliseconds. Only measured while somebody wants to know the speed.
#[derive(Default)]
struct Delays {
    /// Pictures on their way to the screen, oldest first.
    on_the_way: VecDeque<Duration>,
    /// From the game to the desktop: what we add.
    ours: Vec<f32>,
    /// From the game to the screen.
    whole: Vec<f32>,
}

/// So many times are enough for a middle one.
const MOST_TIMES: usize = 1000;

fn middle(numbers: &mut Vec<f32>) -> f32 {
    numbers.sort_by(f32::total_cmp);
    let middle = numbers.get(numbers.len() / 2).copied().unwrap_or(0.0);
    numbers.clear();
    middle
}

/// One picture of the game, with everything that belongs into it.
pub struct Scene<T> {
    /// The part of the game's screen in it.
    pub area: Rect,
    pub picture: T,
    pub tex: Tex,
}

struct Checking {
    /// The card still reads from these.
    _keep: Box<dyn Any>,
    /// There was nothing to compare with, everything is new.
    all_new: bool,
    /// When the newest picture in it was finished.
    born: Duration,
    /// When the card got this work.
    given: Instant,
}

/// What happened since the last look at it.
#[derive(Default, Clone, Copy)]
struct Count {
    sent: u32,
    new: u32,
    drawn: u32,
}

/// Loads trained models on its own thread, because that takes up to half a second.
struct Loader {
    ask: mpsc::Sender<Ask>,
    asked: Vec<Model>,
    /// They do not work on this computer.
    bad: Vec<Model>,
}

impl<T> Work<T> {
    /// `load`: opens a second way to the graphics card, for the thread that loads filters. The second part of its answer
    /// is kept for as long as that thread lives, because the way may need it. `tell`: brings to the main thread what was
    /// loaded, for `loaded`. When it says no, nobody is there any more.
    pub fn new<K: 'static>(
        filters: Filters,
        load: impl FnOnce() -> Result<(Gpu, K)> + Send + 'static,
        tell: impl Fn(Loaded) -> bool + Send + 'static,
    ) -> Result<Self> {
        Ok(Self {
            compare: Compare::new(&filters.gpu)?,
            filters,
            scenes: [None, None],
            now: 0,
            fresh: false,
            finished: Duration::ZERO,
            checking: None,
            late_since: None,
            late: 0,
            ready: false,
            again: false,
            due: None,
            loader: Loader::new(load, tell)?,
            used: None,
            timer: Timer::default(),
            pace: Pace::default(),
            chain: Vec::new(),
            work: Vec::new(),
            newest_work: 0.0,
            calm_comes: false,
            lighter: None,
            lighter_told: true,
            count: Count::default(),
            counted: Instant::now(),
            pictures: 0,
            unchecked: None,
            check: None,
            reading: None,
            scene: (0, Instant::now()),
            stream: Stream { gap: Duration::from_millis(50), ..Stream::default() },
            looked: Instant::now(),
            born: None,
            measured: None,
            delays: Delays::default(),
        })
    }

    // ---- what the game does ----

    /// The game handed over a picture. `main`: it belongs to the biggest window. The card may still draw it.
    pub fn came(&mut self, now: Duration, main: bool) {
        self.stream.came(now, main);
        self.count.sent += u32::from(main);
    }
    /// A picture of the game is finished.
    pub fn is_there(&mut self, now: Duration) {
        (self.fresh, self.finished) = (true, now);
    }

    /// When the newest picture was finished.
    pub fn newest(&self) -> Duration {
        self.finished
    }

    /// The game drew something, and the card has time to compare it.
    pub fn wants_a_look(&self) -> bool {
        self.fresh && self.checking.is_none()
    }
    /// There is something to draw into our window.
    pub fn has_news(&self) -> bool {
        self.ready || self.again
    }
    /// Far more pictures come than the screen can show. `turn`: the time between two pictures of the screen.
    pub fn is_crowded(&self, turn: Duration) -> bool {
        self.stream.crowded(turn)
    }

    pub fn has_scene(&self) -> bool {
        self.scenes[self.now].is_some()
    }

    /// The part of the game in the scene that our window shows.
    pub fn area(&self) -> Option<Rect> {
        self.scenes[self.now].as_ref().map(|scene| scene.area)
    }

    /// The size of the scene.
    pub fn size(&self) -> Option<(i32, i32)> {
        self.scenes[self.now].as_ref().map(|scene| scene.tex.size())
    }

    pub fn forget_scenes(&mut self) {
        self.scenes = [None, None];
        (self.fresh, self.ready, self.checking) = (false, false, None);
    }

    /// The number of the scene in the game, and for how long there was no big change. In a film that is never long.
    pub fn scene(&self) -> (u32, Duration) {
        (self.scene.0, self.scene.1.elapsed())
    }

    // ---- from the game's windows to the scene ----

    /// How big the picture is that the next scene can use again.
    pub fn next_size(&self) -> Option<(i32, i32)> {
        self.scenes[1 - self.now].as_ref().map(|scene| scene.tex.size())
    }

    /// Room for the next scene: this part of the game. It counts from something that moves together with the game,
    /// because only two scenes of the same part are compared. `make` makes a new picture of this size.
    pub fn next_scene(
        &mut self,
        area: Rect,
        make: impl FnOnce((i32, i32)) -> Result<(T, Tex)>,
    ) -> Result<&mut Scene<T>> {
        let next = &mut self.scenes[1 - self.now];
        if next.as_ref().is_none_or(|scene| scene.tex.size() != (area.w, area.h)) {
            *next = None;
            let (picture, tex) = make((area.w, area.h)).context("room for the picture")?;
            *next = Some(Scene { area, picture, tex });
        }
        let scene = next.as_mut().context("no room")?;
        scene.area = area;
        Ok(scene)
    }

    /// Lets the card compare the new scene with the last one. When it is done, `compared` has the answer. `keep`: what
    /// the card still reads from. `born`: when the newest picture in it was finished.
    pub fn start_comparing(&mut self, keep: Box<dyn Any>, born: Duration) -> Result<()> {
        let (Some(new), old) = (&self.scenes[1 - self.now], &self.scenes[self.now]) else { return Ok(()) };
        let old = old.as_ref().filter(|old| old.area == new.area);
        if let Some(old) = old {
            self.compare.start(&self.filters.gpu, old.tex, new.tex)?;
        }
        self.checking = Some(Checking { _keep: keep, all_new: old.is_none(), born, given: Instant::now() });
        Ok(())
    }

    /// The card knows now which part of the scene is new. `late`: something wrong can be in it, and a newer picture is
    /// on its way.
    pub fn compared(&mut self, late: bool) {
        let Some(checking) = self.checking.take() else { return };
        // Everything that the card got before that is done too. For what came later the driver would wait in a circle.
        if self.unchecked.is_some_and(|since| since <= checking.given) {
            self.look_at_check();
        }
        // A picture that jumps is still better than none for a long time.
        if late && self.late_since.get_or_insert_with(Instant::now).elapsed() < LATE {
            self.late += 1;
            return;
        }
        self.late_since = None;
        let next = 1 - self.now;
        let Some(scene) = &self.scenes[next] else { return };
        let all = Change { place: scene.tex.all(), part: 1.0 };
        let change = if checking.all_new { Some(all) } else { self.compare.result(&self.filters.gpu, scene.tex) };
        let Some(change) = change else { return };
        self.now = next;
        self.filters.changed(change.place);
        (self.ready, self.born) = (true, Some(checking.born));
        self.count.new += 1;
        self.pictures += 1;
        if change.part > NEW_SCENE {
            // A slow change from one scene to the next one counts once.
            let (number, last) = self.scene;
            self.scene = (number + u32::from(last.elapsed() > Duration::from_millis(500)), Instant::now());
        }
    }

    // ---- the right moment ----

    /// Is it worth it to look at the game's newest picture? Some games draw hundreds of pictures a second, and nobody
    /// can see them all. Then only the newest one counts, at the moment when the desktop wants a picture. `last`: when
    /// this was done for the last time. `waiting`: since when the desktop has a picture of ours that it has not shown
    /// yet. `turn`: the time between two pictures of the screen. The answer: not before this moment. None: now.
    pub fn worth_it(&self, last: Instant, waiting: Option<Instant>, turn: Duration) -> Option<Instant> {
        self.is_crowded(turn).then(|| match waiting {
            // The desktop does not want one yet. If it never asks, our window is hidden.
            Some(since) => since + HIDDEN,
            // It wants one, but the last scene was the same as the one before.
            None => last + turn / 2,
        })
    }

    /// When is the picture drawn that lies here, if the desktop wants one? `left_out`: the last one that was left out,
    /// and when. `slowest`: see `slowest`. The answer as above.
    pub fn worth_showing(
        &self,
        left_out: Option<(Instant, Duration)>,
        slowest: Option<Duration>,
        turn: Duration,
    ) -> Option<Instant> {
        // If nothing newer comes within one turn, this one counts after all.
        if let Some((since, old)) = left_out
            && self.unseen() == Some(old)
        {
            return Some(since + turn);
        }
        // Games are not always equally quick, so a picture may come half a turn too early. In the middle it stays the
        // same number.
        let (turn, due) = slowest.zip(self.due)?;
        Some(due.checked_sub(turn / 2).unwrap_or(due))
    }

    // ---- from the scene to our window ----

    /// Runs the filter and draws the picture at this place of the window that is bound now, which is `window` big.
    /// `behind` draws what lies around the picture. Afterwards the window is ready to be handed over.
    pub fn paint(
        &mut self,
        window: (i32, i32),
        place: Rect,
        wish: &Wish,
        rate: i32,
        behind: impl FnOnce(&mut Filters) -> Result<()>,
    ) -> Result<()> {
        (self.ready, self.again) = (false, false);
        let Some(scene) = self.scenes[self.now].as_ref().map(|scene| scene.tex) else { return Ok(()) };
        behind(&mut self.filters)?;
        let (wished, sharpness) = if wish.on {
            (wish.filter.enough_for(self.filters.times(scene, place)), wish.sharpness)
        } else {
            // Dot for dot, or a bit smaller when there is no room.
            (Filter::fit(Fit::Lanczos), 0.0)
        };
        let filter = self.choose(&wished, wish.lighter, rate);
        self.timer.begin(&self.filters.gpu);
        let done = if wish.on { self.filters.run(&filter, scene) } else { Ok(Done::plain(scene)) };
        let (filter, done) = match done {
            Ok(done) => (filter, done),
            Err(e) => {
                // A plain picture is better than none.
                say!("the filter failed: {e:#}");
                (Filter::fit(Fit::Lanczos), Done::plain(scene))
            }
        };
        self.filters.show(done, &Finish::of(&filter, sharpness), window, place)?;
        self.timer.end(&self.filters.gpu);
        self.unchecked = self.filters.is_checking().then(|| self.unchecked.unwrap_or_else(Instant::now));
        let why = self.why_lighter(&wished, &filter);
        if self.lighter != why {
            (self.lighter, self.lighter_told) = (why, false);
        }
        self.used = Some(filter);
        Ok(())
    }

    /// Asked right before our window is handed over. True: somebody wants to know how long this picture takes, so the
    /// desktop has to tell when it was seen.
    pub fn is_measured(&mut self, wanted: bool) -> bool {
        self.measured = self.born.take().filter(|_| wanted);
        self.measured.is_some()
    }

    /// Our window was handed over to the desktop. `turn`: if the player wants fewer pictures than the screen can show,
    /// the time between two of them.
    pub fn handed_over(&mut self, now: Duration, turn: Option<Duration>) {
        if let Some(born) = self.measured.take() {
            self.delays.ours.push(now.saturating_sub(born).as_secs_f32() * 1000.0);
            self.delays.on_the_way.push_back(born);
        }
        let clock = Instant::now();
        self.due = turn.map(|turn| (self.due.unwrap_or(clock) + turn).max(clock + turn / 2));
        self.count.drawn += 1;
    }

    /// Why another filter works than the wished one, if nobody has heard it yet.
    pub fn news_about_the_filter(&mut self) -> Option<Option<String>> {
        (!std::mem::replace(&mut self.lighter_told, true)).then(|| self.lighter.clone())
    }

    /// While a lighter filter works: the time after which somebody has to ask `is_calm`.
    pub fn ask_for_calm(&mut self) -> Option<Duration> {
        let time = self.pace.ask_again().filter(|_| !self.calm_comes)?;
        self.calm_comes = true;
        Some(time + Duration::from_millis(20))
    }
    /// The picture stands still, and the wished filter can work again.
    pub fn is_calm(&mut self) -> bool {
        self.calm_comes = false;
        let calm = self.pace.choose(Instant::now(), &self.chain) == 0;
        self.again |= calm;
        calm
    }

    // ---- numbers ----

    /// A finished picture of the game lies here and is not in our window yet: when it came from the game.
    pub fn unseen(&self) -> Option<Duration> {
        self.born.filter(|_| self.ready)
    }

    /// How long a finished picture of the game lies here already, and the time that the card needs for one.
    pub fn waits(&self, now: Duration) -> (Option<Duration>, Duration) {
        let waited = self.unseen().map(|born| now.saturating_sub(born));
        (waited, Duration::from_secs_f32(self.newest_work.clamp(0.0, 1000.0) / 1000.0))
    }

    /// One of our pictures was on the screen at this time.
    pub fn seen(&mut self, time: Duration) {
        if let Some(born) = self.delays.on_the_way.pop_front() {
            self.delays.whole.push(time.saturating_sub(born).as_secs_f32() * 1000.0);
        }
    }
    /// It was never on the screen, because a newer one came before.
    pub fn not_seen(&mut self) {
        self.delays.on_the_way.pop_front();
    }

    /// What happened since the last call, for one second.
    pub fn speed(&mut self) -> Speed {
        let count = std::mem::take(&mut self.count);
        let since = self.counted.elapsed().as_secs_f32().max(0.001);
        self.counted = Instant::now();
        let each = |number: u32| number as f32 / since;
        Speed {
            sent: each(count.sent),
            new: each(count.new),
            drawn: each(count.drawn),
            work: middle(&mut self.work),
            ours: middle(&mut self.delays.ours),
            whole: middle(&mut self.delays.whole),
            model: self.used.as_ref().and_then(|filter| filter.models().next()),
        }
    }

    // ---- a game that stretches its own picture ----

    /// Gets everything ready for taking it back, on the thread that loads filters.
    pub fn prepare_undo(&mut self, plan: Plan, size: (i32, i32)) {
        let _ = self.loader.ask.send(Ask::Undo(Box::new(plan), size));
    }

    /// From now on the filter gets the picture as it was before the game stretched it. None: as it comes.
    pub fn take_back(&mut self, undo: Option<Undo>) {
        if undo.is_none() && self.filters.small().is_none() {
            return;
        }
        self.filters.undo(undo);
        (self.again, self.unchecked, self.check) = (true, None, None);
    }

    /// The card is done with the last picture. Did it fit to what we know about the game?
    fn look_at_check(&mut self) {
        if self.unchecked.take().is_some() {
            self.check = self.filters.checked().or(self.check);
            // The answer about a newer picture comes after this one.
            self.unchecked = self.filters.is_checking().then(Instant::now);
        }
    }
    /// After a still picture nothing says when the card is done, so somebody asks later: at this moment.
    pub fn check_comes(&self) -> Option<Instant> {
        self.unchecked.map(|since| since + CHECKED)
    }
    pub fn check_now(&mut self) {
        self.look_at_check();
    }

    /// The card copies the game's picture for us. When it is done, `read_now` has it.
    pub fn start_reading(&mut self) -> Result<()> {
        let scene = self.scenes[self.now].as_ref().context("the game has no picture yet")?.tex;
        self.reading = Some((self.filters.gpu.start_read(scene)?, scene.size()));
        Ok(())
    }
    pub fn read_now(&mut self) -> Result<((i32, i32), Vec<u8>)> {
        let (buffer, size) = self.reading.take().context("nothing was read")?;
        Ok((size, self.filters.gpu.take(buffer, size)))
    }

    // ---- filters ----

    pub fn loaded(&mut self, what: Loaded) {
        match what {
            Loaded::Model(model, Ok(network)) => {
                self.filters.add(model, network);
                self.again = true;
            }
            Loaded::Model(model, Err(e)) => {
                say!("{} does not work here: {e:#}", model.name());
                self.loader.bad.push(model);
            }
            Loaded::Undo(size, Ok(undo)) if self.size() == Some(size) => self.take_back(Some(*undo)),
            Loaded::Undo(_, Ok(undo)) => undo.free(&self.filters.gpu),
            Loaded::Undo(_, Err(e)) => say!("the game's stretching cannot be taken back: {e:#}"),
        }
    }

    /// The filter that works on the next picture. It is lighter than the wished one while the picture moves too fast
    /// for that, while its model is still loading, or if it does not work on this computer.
    fn choose(&mut self, wished: &Filter, may_be_lighter: bool, rate: i32) -> Filter {
        if self.chain.first() != Some(wished) {
            self.chain = wished.chain();
            self.pace.start_again();
        }
        self.pace.set_rate(rate);
        for (at, work) in self.timer.done(&self.filters.gpu) {
            // When nobody asks for the speed, the list must not grow for hours.
            if self.work.len() == MOST_TIMES {
                self.work.clear();
            }
            self.work.push(work);
            self.newest_work = work;
            self.pace.drew(at, work);
        }
        let step = if may_be_lighter { self.pace.choose(Instant::now(), &self.chain) } else { 0 };
        let ready = |filter: &Filter| filter.models().all(|model| self.filters.has(model));
        let found = (step..self.chain.len()).find(|step| ready(&self.chain[*step])).unwrap_or(0);
        for model in self.chain[step].models() {
            self.loader.want(model);
        }
        // The next lighter one gets ready before somebody needs it.
        if let Some(next) = self.chain.get(step + 1).filter(|_| found == step && may_be_lighter) {
            next.models().for_each(|model| self.loader.want(model));
        }
        self.chain.get(found).cloned().unwrap_or_default()
    }

    /// A plain sentence for people when another filter works than the wished one.
    fn why_lighter(&self, wished: &Filter, used: &Filter) -> Option<String> {
        if let Some(bad) = wished.models().find(|model| self.loader.bad.contains(model)) {
            return Some(format!("{} does not work on this computer, so {} works.", bad.name(), used.name()));
        }
        let loading = wished.models().any(|model| !self.filters.has(model));
        (used != wished && !loading).then(|| {
            format!("The picture moves too fast for {}, so {} works until it stands still.", wished.name(), used.name())
        })
    }

    // ---- pictures for others ----

    /// The game's own picture as RGBA. `shown`: as it stands in our window, in this size.
    pub fn read(&mut self, shown: Option<(i32, i32)>, wish: &Wish) -> Result<((i32, i32), Vec<u8>)> {
        let scene = self.scenes[self.now].as_ref().context("the game has no picture yet")?.tex;
        let Some((w, h)) = shown else { return Ok((scene.size(), self.filters.gpu.read(scene))) };
        ensure!(w > 0 && h > 0, "our window has no picture yet");
        let target = self.filters.gpu.tex((w, h), Kind::Colour)?;
        let filter = self.used.clone().unwrap_or_else(|| Filter::fit(Fit::Lanczos));
        let finish = Finish::of(&filter, if wish.on { wish.sharpness } else { 0.0 });
        let done = if wish.on { self.filters.run(&filter, scene) } else { Ok(Done::plain(scene)) };
        let done = done.and_then(|done| self.filters.show_into(done, &finish, target));
        let rgba = self.filters.gpu.read(target);
        self.filters.gpu.free(target);
        done.map(|()| ((w, h), rgba))
    }
}

/// What the thread that loads filters has to do, and what it has done.
enum Ask {
    Model(Model),
    Undo(Box<Plan>, (i32, i32)),
}
pub enum Loaded {
    Model(Model, Result<Network>),
    /// For a picture with this size.
    Undo((i32, i32), Result<Box<Undo>>),
}

impl Loader {
    fn new<K: 'static>(
        load: impl FnOnce() -> Result<(Gpu, K)> + Send + 'static,
        tell: impl Fn(Loaded) -> bool + Send + 'static,
    ) -> Result<Self> {
        let (ask, asked) = mpsc::channel();
        thread::Builder::new().name("loads filters".into()).spawn(move || {
            let (gpu, _way) = match load() {
                Ok(both) => both,
                Err(e) => return say!("filters cannot be loaded: {e:#}"),
            };
            while let Ok(what) = asked.recv() {
                let begun = Instant::now();
                let (name, loaded) = match what {
                    Ask::Model(model) => (model.name(), Loaded::Model(model, Network::load(&gpu, model))),
                    Ask::Undo(plan, size) => {
                        ("the way back", Loaded::Undo(size, Undo::new(&gpu, *plan, size).map(Box::new)))
                    }
                };
                gpu.pass_on();
                say!("{name} took {} ms to load", begun.elapsed().as_millis());
                if !tell(loaded) {
                    break;
                }
            }
        })?;
        Ok(Self { ask, asked: Vec::new(), bad: Vec::new() })
    }

    fn want(&mut self, model: Model) {
        if !self.asked.contains(&model) {
            self.asked.push(model);
            let _ = self.ask.send(Ask::Model(model));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_only_counts_below_the_speed_of_the_screen() {
        let turn = Duration::from_micros(16_667);
        let with = |on, most| slowest(&Wish { on, most, ..Wish::default() }, turn);
        assert_eq!(with(true, Some(30)), Some(Duration::from_secs_f64(1.0 / 30.0)));
        assert_eq!(
            (with(true, Some(60)), with(true, Some(144)), with(false, Some(30)), with(true, None)),
            (None, None, None, None)
        );
        assert_eq!(with(true, Some(0)), Some(Duration::from_secs(1)), "nobody divides by nothing");
    }

    #[test]
    fn only_games_that_draw_far_too_much_are_crowded() {
        let turn = Duration::from_micros(16_667);
        let crowded = |gap: u64, count: u64| {
            let mut stream = Stream { gap: Duration::from_millis(50), ..Stream::default() };
            (1..=count).for_each(|n| stream.came(Duration::from_micros(1_000_000 + n * gap), true));
            stream.crowded(turn)
        };
        assert!(crowded(2_500, 60), "400 a second");
        assert!(!crowded(16_667, 60), "60 a second");
        assert!(!crowded(33_333, 60), "30 a second");
        assert!(!crowded(2_500, 5), "a few quick ones say nothing yet");
        // A box that draws together with the big window.
        let mut stream = Stream { gap: turn, ..Stream::default() };
        for n in 1..100u32 {
            stream.came(turn * n, true);
            stream.came(turn * n + Duration::from_micros(50), false);
        }
        assert!(!stream.crowded(turn));
    }
}
