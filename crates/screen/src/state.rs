//! A small screen of our own for one game, shown in one ordinary window. This holds all parts of it together: how
//! everything stands, and what happens after every message.
use std::{
    fs,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use serde_json::json;
use shiocore::{Filter, Fit, Monitor, Options, Order, Rect, View, WindowSize, Wish, sizes};
use shiocore_engine::{bars::Bar, rhythm::Rhythm};
use smithay::{
    backend::renderer::{
        element::{
            Kind,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        },
        gles::GlesRenderer,
        utils::{Buffer, draw_render_elements, with_renderer_surface_state},
    },
    reexports::{
        calloop::{EventLoop, Interest, Mode, PostAction, generic::Generic},
        wayland_server::{Display, protocol::wl_surface::WlSurface},
    },
    utils::Rectangle,
    wayland::compositor::{TraversalAction, with_surface_tree_downward},
    xwayland::X11Surface,
};
use smithay_client_toolkit::reexports::csd_frame::WindowState;

use crate::{
    draw::draw_bar,
    focus::Ask,
    game::{self, Game},
    graphics::{self, Canvas},
    host::{Core, Host},
    keys::Keyboard,
    own::{self, Own},
    say, signals,
    size::{Finder, USUAL},
    windows::{PATIENCE, Windows, has_picture, rect},
};

/// Nobody started a game for so long.
const NOBODY: Duration = Duration::from_secs(600);
/// What happens so soon after a key or a click was done by the player and not by the game alone.
const TOUCH: Duration = Duration::from_secs(2);
/// So long our window only has one possible size after it left full screen, on desktops that choose the size themselves.
const SETTLED: Duration = Duration::from_millis(500);

pub struct State {
    pub core: Core<State>,
    pub own: Own,
    pub game: Game,
    pub windows: Windows,
    pub keyboard: Keyboard,
    pub layout: Option<Layout>,
    /// The keyboard goes to our window.
    pub active: bool,
    screen_changed: bool,
    /// The game waits for the sign to draw its next picture.
    pub game_waits: bool,
    pub last_beat: Instant,
    pub beat_comes: bool,
    pub rhythm: Rhythm,
    pub finder: Finder,
    /// The last key or click.
    pub touched: Option<Instant>,
    /// Since when no window of the game is there.
    alone: Option<Instant>,
    /// The game had a window at least once.
    appeared: bool,
    unused: u32,
    /// A clock runs that looks whether the pointer should be hidden.
    sleep_comes: bool,
}

/// How everything stands right now.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The part of the game's screen that is shown, in dots of the game.
    pub area: Rect,
    /// Where it stands in our window, in dots of the screen.
    pub place: Rect,
    /// The inside of our window, in dots of the screen.
    window: (i32, i32),
}

impl Layout {
    pub fn times(&self) -> f64 {
        f64::from(self.place.w) / f64::from(self.area.w.max(1))
    }
}

pub fn run(options: Options) -> Result<()> {
    ensure!(options.folder.is_dir(), "the folder {} does not exist", options.folder.display());
    let mut events: EventLoop<'static, State> = EventLoop::try_new().context("the main loop")?;
    let handle = events.handle();
    signals::listen(&handle)?;
    let own = Own::new(&handle)?;
    let context = graphics::on_desktop(&own.conn, options.card.as_deref())?;
    let core = Core::new(handle.clone(), context, options)?;
    let display: Display<State> = Display::new().context("the game's screen")?;
    let size = core.options.screen.unwrap_or(USUAL);
    let size = (size.0.min(16384) as i32, size.1.min(16384) as i32);
    let game = Game::new(display.handle(), &core.draw.renderer, size, 60_000)?;
    let x_server = game::start_x(&handle, &game.dh)?;
    handle
        .insert_source(Generic::new(display, Interest::READ, Mode::Level), |_, display, state| {
            // SAFETY: the display is not dropped here.
            unsafe { display.get_mut().dispatch_clients(state)? };
            Ok(PostAction::Continue)
        })
        .map_err(|e| anyhow!("the game's screen: {}", e.error))?;
    let finder = Finder::new(&handle)?;
    let mut keyboard = Keyboard::default();
    keyboard.set_own(&core.options.keys);
    let mut state = State {
        core,
        own,
        game,
        windows: Windows::default(),
        keyboard,
        layout: None,
        active: false,
        screen_changed: false,
        game_waits: false,
        last_beat: Instant::now(),
        beat_comes: false,
        rhythm: Rhythm::default(),
        finder,
        touched: None,
        alone: None,
        appeared: false,
        unused: 0,
        sleep_comes: false,
    };
    state.after(NOBODY, |state| {
        if !state.appeared {
            state.finish(Some("No game was started.".into()));
        }
    });
    state.find_size();
    let why = state.turn(&mut events);
    state.say_goodbye(why);
    // With it go the socket and the lock of the X server in /tmp.
    handle.remove(x_server);
    Ok(())
}

impl Host for State {
    fn core(&self) -> &Core<Self> {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core<Self> {
        &mut self.core
    }
    fn canvas(&self) -> Option<&Canvas> {
        self.own.shown.as_ref().map(|shown| &shown.canvas)
    }
    fn rate(&self) -> i32 {
        self.game.rate()
    }
    fn screens(&self) -> Vec<Monitor> {
        own::screens(&self.own.outputs)
    }

    /// After every round of messages: brings everything into order once, however many messages there were.
    fn settle(&mut self) {
        if std::mem::take(&mut self.screen_changed) {
            self.game.set_screen(self.game.screen(), self.own.screen().1);
            self.core.changed = true;
            self.tell_screens();
        }
        if std::mem::take(&mut self.core.changed) {
            self.refit();
            self.point_again();
        }
        self.end_pointer_frame();
        self.hold_pointer();
        if !self.sleep_comes
            && let Some(left) = self.pointer_to_sleep()
        {
            self.sleep_comes = true;
            self.after(left, |state| state.sleep_comes = false);
        }
        self.dress_pointer();
        self.work_on_picture();
        self.keep_beat();
        self.tell_view();
        if let Err(e) = self.game.dh.flush_clients() {
            say!("the game's screen does not listen: {e}");
        }
    }

    /// What is really done. A game that is in full screen by itself gets the whole screen too, but with a plain
    /// picture.
    fn deeds(&self) -> Wish {
        if self.core.wish.on || !self.game_is_full() {
            return self.core.wish.clone();
        }
        let (plain, screen) = (Filter::fit(Fit::Lanczos), self.core.wish.screen.clone());
        Wish { on: true, full_screen: true, filter: plain, screen, ..Wish::default() }
    }

    fn wish_changed(&mut self) {
        self.own.mouse.sprite.sleeping = false;
        self.own.mouse.sprite.dress_again();
    }

    fn do_order(&mut self, order: Order) {
        match order {
            Order::Keys(keys) => self.keyboard.set_own(&keys),
            Order::Minimise => self.own.make_small(),
            Order::Front(token) => self.own.to_front(token),
            Order::Close => self.close_game(),
            // `obey` has done the others already.
            _ => {}
        }
    }

    fn view(&self) -> View {
        let (Some(shown), Some(layout)) = (&self.own.shown, &self.layout) else { return View::default() };
        let main = self.windows.main();
        let corner = main.map(|main| rect(main.geometry())).unwrap_or(layout.area);
        View {
            open: true,
            place: layout.place,
            window: layout.window,
            scale: shown.scale,
            own: (layout.area.w, layout.area.h),
            made_from: self.core.eye.small(),
            cut: (layout.area.x - corner.x, layout.area.y - corner.y),
            on: self.core.wish.on,
            full_screen: shown.full(),
            active: self.active,
            // No game can take our own screen away from us.
            held: false,
            title: main.map(X11Surface::title).unwrap_or_default(),
            screen: self.own.screen_name(),
        }
    }

    fn compose(&mut self) -> Result<()> {
        (self.core.draw.fresh, self.core.draw.looked) = (false, Instant::now());
        let (Some(layout), Some(main)) = (&self.layout, self.windows.main()) else { return Ok(()) };
        if !has_picture(main) {
            return Ok(());
        }
        let (area, pieces) = (layout.area, self.windows.pieces(main));
        let draw = &mut self.core.draw;
        let buffers: Vec<_> = pieces.iter().flat_map(|piece| buffers_of(&piece.surface)).collect();
        // From the bottom to the top. A small box has a bar.
        let mut parts = Vec::new();
        for piece in pieces.iter().rev() {
            let place = Rect { x: piece.place.x - area.x, y: piece.place.y - area.y, ..piece.place };
            let (at, kind) = ((place.x, place.y), Kind::Unspecified);
            let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                render_elements_from_surface_tree(&mut draw.renderer, &piece.surface, at, 1.0, 1.0, kind);
            let (id, title) = (piece.window.window_id(), piece.window.title());
            let bar = piece.bar.then(|| draw.bar(id, Bar::of_box(title, place.w))).transpose()?;
            parts.push((elements, bar.map(|bar| (bar, place))));
        }
        let with_bar = pieces.iter().filter(|piece| piece.bar).map(|piece| piece.window.window_id());
        draw.keep_bars(&with_bar.collect::<Vec<_>>());
        let whole = [Rectangle::from_size((area.w, area.h).into())];
        draw.paint_scene(area, |frame| {
            for (elements, bar) in &parts {
                if let Some((picture, place)) = bar {
                    draw_bar(frame, picture, *place)?;
                }
                draw_render_elements::<GlesRenderer, _, _>(frame, 1.0, elements, &whole)?;
            }
            Ok(())
        })?;
        // The game may only draw into these buffers again when the card has read them.
        let born = draw.newest();
        self.compare_scene(Box::new(buffers), born)
    }

    fn show(&mut self) -> Result<()> {
        let (wish, rate) = (self.deeds(), self.rate());
        let Some(area) = self.core.draw.area() else { return Ok(()) };
        let Some(shown) = &mut self.own.shown else { return Ok(()) };
        let Some(surface) = &shown.canvas.surface else { return Ok(()) };
        let window = shown.dots();
        let place = sizes::stand((area.w, area.h), window, &wish);
        self.core.draw.paint(surface, window, place, &wish, rate, |filters| {
            if place != Rect::new(0, 0, window.0, window.1) {
                filters.fill(window, Rect::new(0, 0, window.0, window.1), [0.0, 0.0, 0.0, 1.0]);
            }
            Ok(())
        })?;
        own::ask_for_next(shown, &self.own.qh);
        if self.core.draw.is_measured(self.core.ear.wants_speed()) {
            self.own.ask_when_seen();
        }
        let Some(shown) = &mut self.own.shown else { return Ok(()) };
        shown.canvas.hand_over()?;
        self.core.changed |= std::mem::take(&mut shown.landing);
        self.handed_over();
        Ok(())
    }

    fn report(&self) -> serde_json::Value {
        let main = self.windows.main();
        let window = |window: &X11Surface| {
            let place = window.geometry();
            json!({
                "id": window.window_id(), "title": window.title(), "class": window.class(),
                "place": [place.loc.x, place.loc.y, place.size.w, place.size.h],
                "main": main == Some(window), "menu": window.is_override_redirect(), "full": window.is_fullscreen(),
                "for": window.is_transient_for(), "seen": has_picture(window), "own_frame": window.is_decorated(),
                "kind": format!("{:?}", window.window_type()),
            })
        };
        json!({
            "environment": self.core.environment, "screen": self.game.screen(), "rate": self.game.rate(), "wish": self.core.wish,
            "view": self.core.told, "area": self.layout.as_ref().map(|layout| layout.area),
            "windows": self.windows.all.iter().map(window).collect::<Vec<_>>(),
            "keyboard": self.game.keyboard.current_focus().map(|focus| focus.0.window_id()),
            "filter": self.core.draw.used, "pointer": self.own.mouse.at,
            "room": self.own.room(), "desktop": self.own.screen(), "screens": self.screens(),
        })
    }
}

impl State {
    // ---- what the player wants ----

    /// The game's window covers its whole screen.
    pub fn game_is_full(&self) -> bool {
        self.windows.main().is_some_and(X11Surface::is_fullscreen)
    }

    pub fn switch_on(&mut self) {
        self.player_wishes(|wish| wish.on = !wish.on);
    }
    pub fn switch_full_screen(&mut self) {
        self.player_wishes(|wish| (wish.on, wish.full_screen) = (true, !wish.on || !wish.full_screen));
    }

    /// The game went to full screen or left it. If the player did that with the game's own key, our window follows.
    pub fn game_full_screen(&mut self, window: &X11Surface, full: bool) {
        self.core.changed = true;
        self.core.draw.fresh = true;
        let by_player = self.touched.is_some_and(|time| time.elapsed() < TOUCH);
        if by_player && self.core.wish.on && self.windows.main() == Some(window) {
            self.player_wishes(|wish| wish.full_screen = full);
        }
    }

    // ---- sizes and places ----

    /// Works out how everything stands, and gives our window the right size.
    fn refit(&mut self) {
        let Some(main) = self.windows.main().cloned() else { return self.nothing_to_see() };
        if self.own.shown.is_none() && !has_picture(&main) {
            return;
        }
        (self.alone, self.appeared) = (None, true);
        let wish = self.deeds();
        let area = sizes::cut(self.windows.area(&main), &wish);
        let title = self.core.options.title.clone().unwrap_or_else(|| main.title());
        let (full, frame) = (wish.on && wish.full_screen, wish.on || !main.is_decorated());
        if self.own.shown.is_none() {
            say!("the game's window is there: {}x{}", area.w, area.h);
            self.own.open(&self.core.options.class, &title, full, frame);
        }
        self.take_icon(&main);
        self.own.set_title(&title);
        self.own.set_frame(frame);
        let own = (area.w, area.h);
        if !full && self.own.hold_size(|room| sizes::window(own, room, &wish)) {
            self.after(SETTLED, State::size_settled);
        }
        self.own.set_full(full, wish.screen.as_deref());
        self.own.set_awake(wish.on && wish.awake && self.active);
        if !wish.on {
            self.own.unset_maximized();
        }
        self.size_window(own, &wish);
        let Some(shown) = self.own.shown.as_mut().filter(|shown| shown.answered) else { return };
        if let Err(e) = shown.make_surface(self.core.draw.renderer.egl_context()) {
            return self.finish(Some(format!("Our window cannot show a picture: {e:#}")));
        }
        let window = shown.dots();
        let layout = Layout { area, place: sizes::stand(own, window, &wish), window };
        self.core.draw.again |= shown.canvas.resized || shown.landing;
        if self.layout.as_ref() == Some(&layout) {
            return;
        }
        self.core.draw.again = true;
        self.core.draw.fresh |= self.layout.as_ref().is_none_or(|old| old.area != area);
        self.layout = Some(layout);
        self.own.mouse.sprite.dress_again();
    }

    /// While our window is an ordinary one, we choose its size: the game's own, or as big as the player wants it.
    fn size_window(&mut self, own: (i32, i32), wish: &Wish) {
        let room = self.own.room();
        let Some(shown) = self.own.shown.as_mut().filter(|shown| shown.answered) else { return };
        // Some desktops first leave the size to us, also when we asked for full screen or stand between other windows. They
        // remember the size of this first picture for later, when it is a window again.
        let first = shown.size == own::NO_SIZE;
        let on_the_way = shown.asked_full != shown.full();
        if !first && (shown.fixed() || shown.landing || on_the_way) {
            shown.resize(&self.own.compositor, shown.size);
            if shown.held {
                return;
            }
            let only = (!wish.on && shown.called_tiled() && !shown.full()).then(|| shown.logical(own));
            return self.own.set_limits(only, only);
        }
        if shown.pull.is_none() {
            let size = shown.logical(sizes::window(own, room, wish));
            shown.resize(&self.own.compositor, size);
        }
        let size = (!wish.on).then_some(shown.size);
        self.own.set_limits(size, size);
    }

    /// The desktop had time to give our window the size that we want. From now on the player can choose another one.
    fn size_settled(&mut self) {
        if let Some(shown) = self.own.shown.as_mut() {
            (shown.held, self.core.changed) = (false, true);
        }
    }

    /// The desktop says how our window stands now. `asked`: the size that it wants, if it has a wish.
    pub fn window_changed(&mut self, old: WindowState, asked: Option<(i32, i32)>) {
        // It counts for the desktop as soon as a picture follows, even if the size is the same as before.
        (self.core.changed, self.core.draw.again) = (true, true);
        let (own, wish) = (self.layout.as_ref().map(|layout| (layout.area.w, layout.area.h)), self.deeds());
        let room = self.own.room();
        let Some(shown) = &mut self.own.shown else { return };
        shown.canvas.resized |= !shown.answered;
        let (first, full, was_full) = (!shown.answered, shown.full(), old.contains(WindowState::FULLSCREEN));
        let was_fixed = old.intersects(own::FIXED);
        shown.began_free |= first && shown.asked_full && !full;
        shown.answered = true;
        let pulled = shown.state.contains(WindowState::RESIZING) && !shown.fixed() && wish.on;
        let mut end = None;
        if shown.fixed() {
            shown.pull = None;
            if let Some(size) = asked {
                shown.resize(&self.own.compositor, size);
            }
        } else if let (true, Some(own), Some(asked)) = (pulled, own, asked) {
            let start = *shown.pull.get_or_insert(shown.size);
            // Nobody says where they hold it. At a side the desktop never changes both.
            shown.corner |= asked.0 != start.0 && asked.1 != start.1;
            // Only the shape of the picture counts here, so the dots of the game are as good as any other.
            let size = if shown.corner { sizes::pulled_corner } else { sizes::pulled };
            shown.resize(&self.own.compositor, size(own, start, asked));
        } else if !pulled && shown.pull.take().is_some() {
            shown.corner = false;
            end = Some(shown.dots().0);
        } else if was_fixed && !first {
            let room = shown.logical(room);
            shown.resize(&self.own.compositor, asked.unwrap_or(room));
            shown.landing = true;
        }
        // The desktop did it by itself: the player used the desktop's own key or menu.
        let by_player = !first && full != was_full && full != shown.asked_full;
        if by_player {
            shown.asked_full = full;
        }
        if let Some(wide) = end {
            self.player_wishes(|wish| wish.window = WindowSize::Wide(wide.max(1) as u32));
        }
        if by_player {
            self.player_wishes(|wish| (wish.on, wish.full_screen) = (wish.on || full, full));
        }
    }

    pub fn scale_changed(&mut self, scale: f64) {
        if let Some(shown) = &mut self.own.shown {
            shown.scale = scale;
            self.core.changed = true;
            self.own.mouse.sprite.dress_again();
        }
    }
    /// Another screen, or another size or picture rate of it.
    pub fn screen_changed(&mut self) {
        self.screen_changed = true;
    }

    /// No window of the game is there. Between two windows of the same game that is normal, so we wait a little.
    fn nothing_to_see(&mut self) {
        if self.windows.small.is_none() && self.alone.is_none() {
            self.alone = Some(Instant::now());
            self.after(PATIENCE, State::still_alone);
        }
    }

    fn still_alone(&mut self) {
        if self.alone.is_none_or(|since| since.elapsed() < PATIENCE) {
            return;
        }
        if self.own.shown.take().is_some() {
            say!("no window of the game is left");
            self.layout = None;
            self.active = false;
            self.core.draw.forget_scenes();
        }
        if self.appeared {
            self.windows.ask(Ask::Programs);
            self.after(Duration::from_secs(1), State::still_alone);
        }
    }

    /// The game has ended when nobody uses its screen any more. Asked twice, because a game can start itself again.
    pub fn programs_counted(&mut self, all: &[u32]) {
        let used = all.iter().filter(|pid| is_a_game(**pid)).count();
        self.unused = if used == 0 { self.unused + 1 } else { 0 };
        if self.unused >= 2 && self.alone.is_some() {
            self.finish(None);
        }
    }

    /// Some window of the game has a new picture.
    pub fn game_drew(&mut self, surface: &WlSurface) {
        self.game_waits = true;
        let now = self.now();
        let main = self.windows.main().is_some_and(|main| main.wl_surface().as_ref() == Some(surface));
        self.core.draw.came(now, main);
        // It only gets here when the card is done with it, see `wait_for_card`.
        self.core.draw.is_there(now);
        // The first picture opens our window.
        self.core.changed |= main && self.layout.is_none();
    }

    /// Everything is ready, a game can be started now.
    pub fn game_can_start(&mut self) {
        say!("ready: {:?}", self.core.environment);
        self.open_ear();
    }
}

/// All buffers of a window, to keep them.
fn buffers_of(surface: &WlSurface) -> Vec<Buffer> {
    let mut surfaces = Vec::new();
    with_surface_tree_downward(
        surface,
        (),
        |_, _, _| TraversalAction::DoChildren(()),
        |surface, _, _| surfaces.push(surface.clone()),
        |_, _, _| true,
    );
    surfaces.iter().filter_map(|s| with_renderer_surface_state(s, |state| state.buffer().cloned())?).collect()
}

/// The X server itself, we and the helpers for Japanese typing use the game's screen too.
fn is_a_game(pid: u32) -> bool {
    let name = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    pid != 0 && pid != std::process::id() && !["Xwayland", "fcitx5", "ibus-x11"].contains(&name.trim())
}
