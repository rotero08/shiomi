//! What both ways have in common. `state::State` gives a game its own small screen, `above::Above` lies over a game
//! that already runs on the desktop. Both enlarge with the same filters and speak the same words, and everything that
//! does not depend on the way stands here.
use std::{
    collections::BTreeMap,
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use shiocore::{Event, Filter, Fit, Monitor, Options, Order, View, Wish, talk};
use shiocore_engine::{eye::Eye, work};
use smithay::{
    backend::egl::EGLContext,
    reexports::calloop::{
        EventLoop, Interest, LoopHandle, Mode, PostAction, channel,
        generic::Generic,
        timer::{TimeoutAction, Timer},
    },
    utils::{Clock, Monotonic},
};

use crate::{
    chatty,
    draw::Draw,
    ear::Ear,
    eye::{self, Looks},
    graphics::{self, Canvas},
    say,
};

/// So many faults of our own are survived.
const FAULTS: u32 = 20;
/// Longer than this nothing of ours should take. The detailed log says it.
const SLOW: Duration = Duration::from_millis(20);

/// The parts that every way needs.
pub struct Core<H: 'static> {
    pub handle: LoopHandle<'static, H>,
    pub clock: Clock<Monotonic>,
    pub draw: Draw,
    pub ear: Ear,
    pub eye: Eye,
    pub options: Options,
    pub wish: Wish,
    /// What a game needs in its environment to run on our screen.
    pub environment: BTreeMap<String, String>,
    /// The sizes and places have to be worked out again.
    pub changed: bool,
    /// What the listening programs know.
    pub told: View,
    told_screens: Vec<Monitor>,
    /// The pointer is at the upper edge of the picture.
    at_edge: bool,
    speed_comes: bool,
    /// The next time when the main loop wakes up without any message.
    wakes_at: Option<Instant>,
    /// So long the last round of the main loop took. Meanwhile nobody heard anything.
    pub worked: Duration,
    over: Option<Option<String>>,
}

impl<H: Host> Core<H> {
    pub fn new(handle: LoopHandle<'static, H>, context: EGLContext, options: Options) -> Result<Self> {
        let (draw, loaded) = Draw::new(context)?;
        handle
            .insert_source(loaded, |event, _, host: &mut H| {
                if let channel::Event::Msg(loaded) = event {
                    host.core_mut().draw.loaded(loaded);
                }
            })
            .map_err(|e| anyhow!("filters: {}", e.error))?;
        Ok(Self {
            eye: eye::open(&handle)?,
            handle,
            clock: Clock::new(),
            draw,
            ear: Ear::default(),
            wish: options.wish.clone(),
            options,
            environment: BTreeMap::new(),
            changed: false,
            told: View::default(),
            told_screens: Vec::new(),
            at_edge: false,
            speed_comes: false,
            wakes_at: None,
            worked: Duration::ZERO,
            over: None,
        })
    }

    /// To everybody who listens.
    pub fn tell(&mut self, event: &Event) {
        self.ear.tell(event, &self.handle);
    }
    pub fn tell_one(&mut self, number: u64, event: &Event) {
        self.ear.tell_one(number, event, &self.handle);
    }
}

pub trait Host: Sized + 'static {
    fn core(&self) -> &Core<Self>;
    fn core_mut(&mut self) -> &mut Core<Self>;

    /// What we draw into. None: nothing of us is on the desktop.
    fn canvas(&self) -> Option<&Canvas>;
    /// Pictures a second of the screen, times 1000.
    fn rate(&self) -> i32;
    fn screens(&self) -> Vec<Monitor>;
    fn view(&self) -> View;
    /// What is really done, which is not always what the player wants.
    fn deeds(&self) -> Wish;
    /// Draws all windows of the game into one picture and lets the card compare it with the last one.
    fn compose(&mut self) -> Result<()>;
    /// Runs the filter and draws into our window.
    fn show(&mut self) -> Result<()>;
    /// After every round of messages: brings everything into order once, however many messages there were.
    fn settle(&mut self);
    fn wish_changed(&mut self);
    /// Orders that every way does in its own manner.
    fn do_order(&mut self, order: Order);
    /// Somebody wants to read the game's picture now.
    fn prepare_picture(&mut self) -> Result<()> {
        Ok(())
    }
    /// For tests, and for people who report a fault.
    fn report(&self) -> serde_json::Value;

    // ---- the main loop ----

    /// Runs until the end. A fault of ours must not take the game down with it, so it is caught and we go on. The
    /// answer is why it ended, None: as it should.
    fn turn(&mut self, events: &mut EventLoop<'static, Self>) -> Option<String> {
        let mut faults = 0;
        while self.core().over.is_none() {
            let wait = self.core().changed.then_some(Duration::ZERO);
            let round = catch_unwind(AssertUnwindSafe(|| {
                let result = events.dispatch(wait, self);
                let begun = Instant::now();
                self.settle();
                let worked = begun.elapsed();
                self.core_mut().worked = worked;
                if chatty() && worked > SLOW {
                    say!("to bring everything into order took {} ms", worked.as_millis());
                }
                result
            }));
            match round {
                Ok(Ok(())) => {}
                Ok(Err(e)) => self.finish(Some(format!("The connection to the desktop broke: {e}"))),
                Err(_) => {
                    faults += 1;
                    say!("a fault in the program, number {faults}");
                    // Most likely it came from drawing. A plain picture needs the least.
                    self.core_mut().wish.filter = Filter::fit(Fit::Lanczos);
                    if faults >= FAULTS {
                        self.finish(Some("The picture program has too many faults.".into()));
                    }
                }
            }
        }
        self.core_mut().over.take().flatten()
    }

    fn finish(&mut self, why: Option<String>) {
        self.core_mut().over.get_or_insert(why);
    }

    /// The last words to everybody who listens.
    fn say_goodbye(&mut self, why: Option<String>) {
        say!("the end: {}", why.as_deref().unwrap_or("as it should be"));
        self.core_mut().tell(&Event::Ended(why));
        self.core_mut().ear.close();
    }

    /// Milliseconds on the same clock that the desktop uses for its messages.
    fn time(&self) -> u32 {
        self.core().clock.now().as_millis()
    }
    fn now(&self) -> Duration {
        self.core().clock.now().into()
    }

    fn after(&self, time: Duration, what: impl Fn(&mut Self) + 'static) {
        let timer = Timer::from_duration(time);
        let set = self.core().handle.insert_source(timer, move |_, _, host| {
            what(host);
            TimeoutAction::Drop
        });
        if let Err(e) = set {
            say!("a clock: {}", e.error);
        }
    }
    /// Nothing to do then, but the loop turns once more.
    fn wake_in(&mut self, time: Duration) {
        let (now, at) = (Instant::now(), Instant::now() + time);
        // After an earlier one everybody looks again anyway.
        if self.core().wakes_at.is_none_or(|next| next <= now || next > at) {
            self.core_mut().wakes_at = Some(at);
            self.after(time, |_| ());
        }
    }

    // ---- what the player wants ----

    fn set_wish(&mut self, wish: Wish) {
        if self.core().wish != wish {
            let core = self.core_mut();
            core.wish = wish;
            (core.changed, core.draw.again) = (true, true);
            self.wish_changed();
        }
    }

    /// The player changed it here, so the program that uses us must hear about it.
    fn player_wishes(&mut self, change: impl FnOnce(&mut Wish)) {
        let mut wish = self.core().wish.clone();
        change(&mut wish);
        if wish != self.core().wish {
            self.set_wish(wish.clone());
            self.core_mut().tell(&Event::Wished(wish));
        }
    }

    // ---- the picture ----

    /// The time between two pictures of the screen.
    fn screen_turn(&self) -> Duration {
        Duration::from_secs_f64(1000.0 / f64::from(self.rate().max(1000)))
    }

    /// If the player wants fewer pictures than the screen can show: the time between two of them.
    fn slowest(&self) -> Option<Duration> {
        work::slowest(&self.core().wish, self.screen_turn())
    }

    /// Does the next piece of work on the picture, if there is any.
    fn work_on_picture(&mut self) {
        if self.core().draw.wants_a_look()
            && self.may_look()
            && let Err(e) = self.compose()
        {
            say!("the game's picture: {e:#}");
        }
        if self.core().draw.has_news()
            && self.may_show()
            && let Err(e) = self.show()
        {
            say!("drawing: {e:#}");
        }
        if let Some(at) = self.core().draw.check_comes()
            && self.is_time(at)
            && let Err(e) = self.core_mut().draw.check_now()
        {
            say!("checking: {e:#}");
        }
        self.look_for_stretching();
    }

    /// Is this the moment to look at the game's newest picture?
    fn may_look(&mut self) -> bool {
        self.is_worth_it(self.core().draw.looked)
    }

    /// Some games draw more pictures than anybody can see. `last`: when this was done for the last time.
    fn is_worth_it(&mut self, last: Instant) -> bool {
        let waiting = self.canvas().and_then(|canvas| canvas.waiting);
        match self.core().draw.worth_it(last, waiting, self.screen_turn()) {
            Some(at) => self.is_time(at),
            None => true,
        }
    }

    /// Is this the moment to draw into our window?
    fn may_show(&mut self) -> bool {
        let Some(canvas) = self.canvas() else { return false };
        if canvas.surface.is_none() || !self.core().draw.has_scene() {
            return false;
        }
        // The desktop waits for a picture in the new size, even if it does not show our window now.
        if canvas.resized {
            return true;
        }
        if canvas.waiting.is_some() {
            return false;
        }
        match self.core().draw.worth_showing(canvas.left_out, self.slowest(), self.screen_turn()) {
            Some(at) => self.is_time(at),
            None => true,
        }
    }

    /// If it is too early, the loop turns once more then.
    fn is_time(&mut self, at: Instant) -> bool {
        let early = at.saturating_duration_since(Instant::now());
        if !early.is_zero() {
            self.wake_in(early);
        }
        early.is_zero()
    }

    /// The game's windows were drawn into the next scene. `keep`: what the card still reads from. `born`: when the
    /// newest of these pictures came.
    fn compare_scene(&mut self, keep: Box<dyn std::any::Any>, born: Duration) -> Result<()> {
        self.core_mut().draw.start_comparing(keep, born)?;
        self.let_go_sometime();
        self.when_card_is_done(|host| {
            let late = host.is_too_late();
            host.core_mut().draw.compared(late);
        })
    }

    /// The whole scene was read back from the card, because somebody looks at it. The answer: that has to be done once
    /// more, even if nothing changes.
    fn was_read(&mut self, _rgba: &[u8]) -> bool {
        false
    }

    /// The card is done with the new scene. Did it take so long that something wrong can be in it?
    fn is_too_late(&mut self) -> bool {
        false
    }

    /// The driver has to forget its notes about all these pictures now and then, see `notes.rs`.
    fn let_go_sometime(&mut self) {
        let Some(time) = self.core_mut().draw.notes.ask_again(Instant::now()) else { return };
        self.after(time, |host| {
            if host.core_mut().draw.notes.is_good_moment(Instant::now()) {
                host.let_go();
            } else {
                host.let_go_sometime();
            }
        });
    }
    fn let_go(&self) {
        let begun = Instant::now();
        let surface = self.canvas().and_then(|canvas| canvas.surface.as_ref());
        match graphics::let_go(self.core().draw.renderer.egl_context(), surface) {
            Ok(()) => say!("the driver has thrown its notes away, that took {} ms", begun.elapsed().as_millis()),
            Err(e) => say!("the graphics card after a short rest: {e:#}"),
        }
    }

    /// Calls `then` as soon as the graphics card has done everything that it was given until now.
    fn when_card_is_done(&mut self, then: fn(&mut Self)) -> Result<()> {
        let Some(done) = self.core().draw.sign()? else {
            then(self);
            return Ok(());
        };
        self.core()
            .handle
            .insert_source(Generic::new(done, Interest::READ, Mode::OneShot), move |_, _, host| {
                then(host);
                Ok(PostAction::Remove)
            })
            .map_err(|e| anyhow!("{}", e.error))?;
        Ok(())
    }

    /// A picture of ours was handed over to the desktop.
    fn handed_over(&mut self) {
        let (now, turn) = (self.now(), self.slowest());
        let core = self.core_mut();
        core.draw.handed_over(now, turn);
        if let Some(why) = core.draw.news_about_the_filter() {
            core.tell(&Event::Lighter(why));
        }
        self.look_for_calm();
    }

    /// A still picture asks for nothing, so somebody has to look whether the wished filter can work again.
    fn look_for_calm(&mut self) {
        if let Some(time) = self.core_mut().draw.ask_for_calm() {
            self.after(time, |host| {
                if !host.core_mut().draw.is_calm() {
                    host.look_for_calm();
                }
            });
        }
    }

    /// The game's own picture, or the one in our window, as RGBA.
    fn read_picture(&mut self, shown: bool) -> Result<((i32, i32), Vec<u8>)> {
        let (wish, place) = (self.deeds(), self.view().place);
        // While nothing of us is on the desktop, the game's own picture is what the player sees.
        self.core_mut().draw.read(Some((place.w, place.h)).filter(|size| shown && size.0 > 0), &wish)
    }

    // ---- the programs that use us ----

    /// Everything is ready. Whoever connects can start a game at once, so this comes last.
    fn open_ear(&mut self) {
        let socket = self.core().options.folder.join(talk::SOCKET);
        let handle = self.core().handle.clone();
        if let Err(e) = self.core_mut().ear.open(socket, &handle) {
            self.finish(Some(format!("The way to the picture program could not be opened: {e:#}")));
        }
    }

    fn greet(&mut self, number: u64) {
        let screens = Event::Screens(self.screens());
        let core = self.core_mut();
        let ready = Event::Ready { environment: core.environment.clone() };
        for event in [ready, Event::Wished(core.wish.clone()), screens, Event::View(core.told.clone())] {
            core.tell_one(number, &event);
        }
    }

    fn tell_view(&mut self) {
        let view = self.view();
        let core = self.core_mut();
        if view != core.told {
            core.tell(&Event::View(view.clone()));
            core.told = view;
        }
    }

    /// Where the pointer is now in our window, in dots of the screen. None: somewhere else, or it holds something. The
    /// answer: it is at the upper edge.
    fn tell_edge(&mut self, at: Option<(f64, f64)>) -> bool {
        let core = self.core_mut();
        let looked_for = |(x, y)| core.told.open && core.told.on && core.told.at_upper_edge(x, y);
        let now = at.is_some_and(looked_for);
        if now != core.at_edge {
            core.at_edge = now;
            core.tell(&Event::Edge(now));
        }
        now
    }

    fn tell_screens(&mut self) {
        let screens = self.screens();
        let core = self.core_mut();
        if screens != core.told_screens {
            core.tell(&Event::Screens(screens.clone()));
            core.told_screens = screens;
        }
    }

    fn obey(&mut self, order: Order, from: u64) {
        match order {
            Order::Wish(wish) => self.set_wish(wish),
            Order::Picture { shown, file } => {
                let (w, h) = self.write_picture(shown, &file).unwrap_or_else(|e| {
                    say!("a picture was wanted: {e:#}");
                    (0, 0)
                });
                self.core_mut().tell_one(from, &Event::Picture { file, w: w as u32, h: h as u32 });
            }
            Order::Stop => self.finish(None),
            Order::Speed(on) => {
                self.core_mut().ear.set_speed(from, on);
                self.tell_speed();
            }
            Order::Report => {
                let report = Event::Report(self.report());
                self.core_mut().tell_one(from, &report);
            }
            other => self.do_order(other),
        }
    }

    fn write_picture(&mut self, shown: bool, file: &str) -> Result<(i32, i32)> {
        ensure!(!file.is_empty() && !file.contains('/') && !file.starts_with('.'), "not a plain name: {file:?}");
        self.prepare_picture()?;
        let (size, rgba) = self.read_picture(shown)?;
        fs::write(self.core().options.folder.join(file), rgba).context("the picture could not be written")?;
        Ok(size)
    }

    fn tell_speed(&mut self) {
        let core = self.core_mut();
        if core.speed_comes || !core.ear.wants_speed() {
            return;
        }
        core.speed_comes = true;
        core.draw.speed();
        self.after(Duration::from_secs(1), |host| {
            let core = host.core_mut();
            core.speed_comes = false;
            let speed = Event::Speed(core.draw.speed());
            core.ear.tell_speed(&speed, &core.handle);
            host.tell_speed();
        });
    }
}
