//! The bar over a game that is big, and the pictures a second in its corner.
//!
//! Both are drawn in one window that lies over the whole screen. It is see-through and takes clicks only where the bar
//! is, everything else goes to the game. It is there only while there is something to see, so that nothing of ours lies
//! over the game while somebody plays.
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Context, DisplayId, Div, Entity, FontWeight, Global, Pixels, Render,
    Stateful, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, canvas, div, point, prelude::*,
    px,
};
use shiomi_look::{
    Icon, Painted, decimal,
    menu::{self, Item, Menus, picker},
    parts::{Place, Press, choices, column, icon_button, main_button, pt, row, tip, watch_pointer},
    t, tf,
};

use crate::{
    engines::{self, Run},
    filters,
    kept::{Bar, Game},
    lines::notice,
    store::{Known, Of, set},
    system::over,
};

/// So long the bar stays after the pointer left it.
const LEAVES: Duration = Duration::from_millis(900);
/// In a window the pointer often crosses the upper edge on its way to somewhere else.
const MEANT: Duration = Duration::from_millis(180);
/// An empty window is kept for a while, because the pointer often comes back.
const EMPTY: Duration = Duration::from_secs(15);
/// So far a shadow reaches.
const SHADOW: f32 = 12.;
/// A hint stands so far below the button that the pointer is on.
const HINT: f32 = 64.;

#[derive(Default)]
pub struct Bars {
    /// The pointer is at the upper edge of the picture.
    near: bool,
    /// Somebody looked for the bar at the edge, so it is seen now.
    lit: bool,
    /// The box with all numbers is open.
    numbers: bool,
    over: Option<Over>,
    _lit: Option<Task<()>>,
    _close: Option<Task<()>>,
}

/// Our window over a screen.
struct Over {
    screen: Option<String>,
    menus: Option<Entity<Menus>>,
    /// None: it is just opening.
    window: Option<AnyWindowHandle>,
}

struct Handle(Entity<Bars>);
impl Global for Handle {}

fn bars(cx: &App) -> Entity<Bars> {
    cx.global::<Handle>().0.clone()
}

pub fn begin(cx: &mut App) {
    let bars = cx.new(|_| Bars::default());
    cx.set_global(Handle(bars.clone()));
    cx.observe(&bars, |_, cx| follow(cx)).detach();
    cx.observe(&engines::entity(cx), |_, cx| follow(cx)).detach();
    cx.observe(&cx.store_entity(), |_, cx| follow(cx)).detach();
}

/// When the options of this game show the bar.
pub fn usual(run: &Run, cx: &App) -> Bar {
    let options = cx.store().kept.game(run.game).map(|game| &game.options);
    options.map_or(Bar::Never, |options| if run.view.full_screen { options.bar_full } else { options.bar_window })
}

/// Whether anything can be drawn over this game now.
fn is_free(run: &Run) -> bool {
    // Nobody knows where the window of a game on a screen of its own stands on the desktop, unless it fills it.
    run.on && run.view.on && run.view.open && run.view.active && (run.view.full_screen || !run.own_screen)
}

pub fn is_seen(run: &Run, cx: &App) -> bool {
    let lit = || cx.try_global::<Handle>().is_some_and(|bars| bars.0.read(cx).lit);
    is_free(run)
        && run.bar.unwrap_or_else(|| match usual(run, cx) {
            Bar::Always => true,
            Bar::Edge => lit(),
            Bar::Never => false,
        })
}

/// The key hides it at once, wherever the pointer is.
pub fn put_away(cx: &mut App) {
    bars(cx).update(cx, |bars, cx| {
        (bars.lit, bars.numbers, bars._lit) = (false, false, None);
        cx.notify();
    });
}

/// The engine tells when the pointer comes to the upper edge and when it leaves it.
pub fn at_edge(near: bool, cx: &mut App) {
    let full = engines::get(cx).at_work().is_some_and(|run| run.view.full_screen);
    bars(cx).update(cx, |bars, cx| {
        bars.near = near;
        if near && full {
            bars.light(cx);
        } else if near {
            bars._lit = Some(cx.spawn(async move |me, cx| {
                cx.background_executor().timer(MEANT).await;
                let _ = me.update(cx, |bars, cx| bars.light(cx));
            }));
        } else {
            bars.leave(cx);
        }
    });
}

impl Bars {
    fn light(&mut self, cx: &mut Context<Self>) {
        self._lit = None;
        if !self.lit {
            self.lit = true;
            cx.notify();
        }
    }

    /// Something of the bar is in use.
    fn is_busy(&self, cx: &mut Context<Self>) -> bool {
        // Where a click beside an open menu is not ours, nobody tells us that the person goes on playing.
        let menu = over::can_catch_all() && self.has_menu(cx);
        // The pointer can only be in our window where the bar and its boxes are. A note of our own would become wrong
        // when the bar moves away under the pointer, for example from full screen to a window.
        let window = self.over.as_ref().and_then(|over| over.window);
        let touched = window.and_then(|window| window.update(cx, |_, window, _| window.is_window_hovered()).ok());
        self.near || self.numbers || menu || touched == Some(true)
    }

    fn has_menu(&self, cx: &App) -> bool {
        let menus = self.over.as_ref().and_then(|over| over.menus.as_ref());
        menus.is_some_and(|menus| menus.read(cx).is_open())
    }
    fn close_menu(&self, cx: &mut Context<Self>) {
        if let Some(window) = self.over.as_ref().and_then(|over| over.window) {
            let _ = window.update(cx, |_, window, cx| menu::close(window, cx));
        }
    }

    /// The pointer left the edge or the bar. A moment later the bar goes, unless it is still in use.
    fn leave(&mut self, cx: &mut Context<Self>) {
        if !self.lit && !self.has_menu(cx) {
            self._lit = None;
            return;
        }
        self._lit = Some(cx.spawn(async move |me, cx| {
            loop {
                cx.background_executor().timer(LEAVES).await;
                let gone = me.update(cx, |bars, cx| {
                    if !bars.is_busy(cx) {
                        bars.lit = false;
                        bars.close_menu(cx);
                        cx.notify();
                    }
                    !bars.lit && !bars.has_menu(cx)
                });
                if gone.unwrap_or(true) {
                    return;
                }
            }
        }));
    }
}

/// The game in front, if there is something to draw over it.
fn wanted(cx: &App) -> Option<(&Run, &Game)> {
    let run = engines::get(cx).at_work().filter(|run| is_free(run))?;
    let game = cx.store().kept.game(run.game)?;
    let something = game.options.numbers || cx.store().said.is_some() || is_seen(run, cx);
    something.then_some((run, game))
}

/// Opens or closes our window over the screen, as it is needed.
fn follow(cx: &mut App) {
    engines::follow(cx);
    if engines::get(cx).at_work().is_none() && bars(cx).read(cx).lit {
        // The game is not in front any more, so nobody can reach the bar.
        return put_away(cx);
    }
    let screen = wanted(cx).map(|(run, _)| run.view.screen.clone());
    let mut wrong = None;
    let open = bars(cx).update(cx, |bars, cx| match &screen {
        Some(screen) => {
            bars._close = None;
            if bars.over.as_ref().is_some_and(|over| over.screen == *screen) {
                return false;
            }
            wrong = bars.over.take();
            bars.over = Some(Over { screen: screen.clone(), menus: None, window: None });
            true
        }
        None => {
            if bars.over.is_some() && bars._close.is_none() {
                bars._close = Some(cx.spawn(async move |me, cx| {
                    cx.background_executor().timer(EMPTY).await;
                    let over = me.update(cx, |bars, _| {
                        bars._close = None;
                        bars.over.take()
                    });
                    cx.update(|cx| close(over.ok().flatten(), cx));
                }));
            }
            false
        }
    });
    close(wrong, cx);
    if open {
        open_over(screen.flatten(), cx);
    }
}

fn close(over: Option<Over>, cx: &mut App) {
    if let Some(window) = over.and_then(|over| over.window) {
        // It may be the window whose click led here.
        cx.defer(move |cx| drop(window.update(cx, |_, window, _| window.remove_window())));
    }
}

/// The desktop's screen with this name.
fn find_screen(name: Option<&str>, cx: &App) -> Option<(DisplayId, Bounds<Pixels>)> {
    let wanted = name.map(over::screen);
    let all = cx.displays();
    let found = all.iter().find(|screen| wanted.is_some() && screen.uuid().ok() == wanted);
    let screen = found.or(all.first())?;
    Some((screen.id(), screen.bounds()))
}

fn open_over(name: Option<String>, cx: &mut App) {
    let Some((id, bounds)) = find_screen(name.as_deref(), cx) else { return };
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(over::covers(bounds, name.as_deref()))),
        display_id: Some(id),
        app_id: Some(crate::ID.into()),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        kind: over::kind(),
        ..Default::default()
    };
    let screen = name.clone();
    let window = cx.open_window(options, move |window, cx| {
        over::begin(window, screen.as_deref());
        cx.new(|cx| Drawn::new(window, cx))
    });
    cx.spawn(async move |cx| {
        let window = window.await;
        cx.update(|cx| {
            let window: AnyWindowHandle = match window {
                Ok(window) => window.into(),
                Err(e) => return log::warn!("the bar: {e:#}"),
            };
            let kept = bars(cx).update(cx, |bars, _| match &mut bars.over {
                Some(over) if over.screen == name => {
                    over.window = Some(window);
                    true
                }
                _ => false,
            });
            if !kept {
                close(Some(Over { screen: None, menus: None, window: Some(window) }), cx);
            }
        })
    })
    .detach();
}

/// For systems where only the marked parts of our window are there, in dots: left, top, right, bottom. `clicks`: what
/// somebody can click on. `only_seen`: what else is drawn. `soft`: with the shadows and hints around it.
pub fn marks(window: &Window, clicks: &[Bounds<Pixels>], only_seen: &[Bounds<Pixels>], soft: bool) -> Vec<[i32; 4]> {
    let around = if soft { SHADOW } else { 0. };
    let below = if soft && window.is_window_hovered() { HINT } else { around };
    let dots = |place: &Bounds<Pixels>, below: f32| {
        let (from, to) = (place.origin, place.bottom_right());
        let grown =
            [f32::from(from.x) - around, f32::from(from.y) - around, f32::from(to.x) + around, f32::from(to.y) + below];
        grown.map(|number| (number * window.scale_factor()).round() as i32)
    };
    clicks.iter().map(|place| dots(place, below)).chain(only_seen.iter().map(|place| dots(place, around))).collect()
}

/// What stands in our window.
struct Drawn {
    menus: Entity<Menus>,
    bar: Place,
    numbers: Place,
    corner: Place,
    notice: Place,
    shape: over::Shape,
}

/// What of it is there now.
#[derive(Clone, Copy, Default)]
struct There {
    bar: bool,
    numbers: bool,
    menu: bool,
    corner: bool,
    notice: bool,
}

impl Drawn {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (bars, menus) = (bars(cx), Menus::start(window, cx));
        bars.update(cx, |bars, _| {
            if let Some(over) = &mut bars.over {
                over.menus = Some(menus.clone());
            }
        });
        cx.observe_in(&bars, window, |me, _, window, cx| me.changed(window, cx)).detach();
        cx.observe_in(&engines::entity(cx), window, |me, _, window, cx| me.changed(window, cx)).detach();
        cx.observe_in(&cx.store_entity(), window, |me, _, window, cx| me.changed(window, cx)).detach();
        cx.observe(&menus, |_, _, cx| cx.notify()).detach();
        let place = Place::default;
        Self { menus, bar: place(), numbers: place(), corner: place(), notice: place(), shape: Default::default() }
    }

    fn changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if wanted(cx).is_some() {
            self.shape.wake(window);
        }
        cx.notify();
    }

    fn bar(&self, run: &Run, game: &Game, cx: &App) -> Stateful<Div> {
        let (id, paint, full) = (game.id, cx.paint().clone(), run.view.full_screen);
        let open = bars(cx).read(cx).numbers;
        let mut font = paint.font.clone();
        font.features = paint.numbers.clone();
        let ms = run.speed.map(|speed| speed.work).filter(|work| *work > 0.);
        let ms = ms.or_else(|| {
            let times = run.view.open.then(|| run.view.times());
            filters::of_game(game, times, cx.store())
        });
        let (hover, selected) = (paint.hover, paint.selected);
        let numbers = row()
            .id("numbers")
            .press(cx)
            .role(gpui::Role::Button)
            .aria_label(t("Numbers"))
            .h(px(36.))
            .px(px(11.))
            .gap(px(8.))
            .flex_none()
            .rounded(paint.radius)
            .font(font)
            .when(open, |s| s.bg(selected))
            .hover(move |s| s.bg(if open { selected } else { hover }))
            .tooltip(tip(t("Numbers")))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{}×", decimal(run.view.times(), 2))))
            // The time comes a moment after the bar. Its room is there from the start, so that no button moves away under
            // the pointer.
            .child(div().min_w(pt(54.)).text_color(paint.dim).child(filters::ms(ms)))
            .on_click(|_, _, cx| {
                bars(cx).update(cx, |bars, cx| {
                    bars.numbers = !bars.numbers;
                    cx.notify();
                })
            });
        let now = game.options.filter;
        let filter = picker("bar-filter", None, filters::name(now, &cx.store().kept), cx, move |_, cx| {
            let Some(game) = cx.store().kept.game(id) else { return Vec::new() };
            let item = |line: filters::Line| {
                let act =
                    move |_: &mut Window, cx: &mut App| set(Of::Game(id), cx, |options| options.filter = line.picked);
                Item::new(line.name, act).note(line.note).chosen(line.picked == now)
            };
            filters::all(cx.store(), &game.options, game.seen()).into_iter().map(item).collect()
        });
        let sizes = [(false, "Window"), (true, "Full screen")];
        let size = choices("bar-full", &sizes, &full, cx, move |full, _, cx| engines::set_full(id, Some(full), cx));
        let stays = usual(run, cx) == Bar::Always;
        let pin = icon_button("pin", Icon::Pin, t("Keep the bar here"), stays, cx).on_click(move |_, _, cx| {
            set(Of::Game(id), cx, |options| {
                let bar = if full { &mut options.bar_full } else { &mut options.bar_window };
                *bar = if *bar == Bar::Always { Bar::Edge } else { Bar::Always };
            })
        });
        let camera = icon_button("camera", Icon::Camera, t("Take a picture"), false, cx)
            .on_click(|_, _, cx| engines::take_picture(cx));
        let engine = run.engine.clone();
        let small = icon_button("small", Icon::Minus, t("Put the game away"), false, cx).on_click(move |_, _, _| {
            if let Err(e) = engine.minimise() {
                log::warn!("the engine did not hear it: {e:#}");
            }
        });
        let normal = main_button("normal", None, t("Normal size"), cx)
            .h(px(36.))
            .min_w(px(122.))
            .px(px(14.))
            .text_size(pt(14.))
            .on_click(move |_, _, cx| engines::set_on(id, false, cx));
        row()
            .id("bar")
            .occlude()
            .relative()
            .flex_none()
            .h(px(48.))
            .px(px(6.))
            .gap(px(6.))
            .rounded(paint.radius)
            .bg(paint.solid)
            .border_1()
            .border_color(paint.line)
            .shadow_lg()
            .text_size(pt(14.))
            .on_hover(|inside, _, cx| {
                if !*inside {
                    bars(cx).update(cx, |bars, cx| bars.leave(cx))
                }
            })
            .child(self.bar.mark())
            .child(numbers)
            .child(filter.min_w(px(148.)))
            .child(size.flex_none())
            .child(div().w(px(1.)).h(px(24.)).flex_none().bg(paint.line))
            .child(camera)
            .child(pin)
            .child(small)
            .child(normal)
    }

    /// All numbers, for people who want to know it exactly.
    fn numbers(&self, run: &Run, game: &Game, cx: &App) -> Div {
        let (paint, speed) = (cx.paint().clone(), run.speed.unwrap_or_default());
        let mut font = paint.font.clone();
        font.features = paint.numbers.clone();
        let one = |name: &'static str, value: String| {
            row()
                .justify_between()
                .gap(px(14.))
                .child(div().text_color(paint.dim).child(t(name)))
                .child(div().font(font.clone()).child(value))
        };
        let size = |(w, h): (i32, i32)| crate::pictures::size(w, h);
        let ms = |ms: f32| filters::ms(Some(ms).filter(|ms| *ms > 0.)).to_string();
        let filter = match &run.lighter {
            Some(why) => tf("Lighter now: {}", &[why]),
            None => filters::at_work(game.options.filter, speed.model, &cx.store().kept).to_string(),
        };
        let place = run.view.place;
        column()
            .occlude()
            .relative()
            .w(px(330.))
            .p(px(14.))
            .gap(px(5.))
            .rounded(paint.radius)
            .bg(paint.solid)
            .border_1()
            .border_color(paint.line)
            .shadow_lg()
            .text_size(pt(14.))
            .child(self.numbers.mark())
            .child(one("New pictures a second", decimal(speed.new.into(), 0)))
            .child(one("Time for one picture", ms(speed.work)))
            .child(one("Added delay", ms(speed.ours)))
            .child(one("The game’s own picture", size(run.view.drawn())))
            .child(one("On your screen", size((place.w, place.h))))
            .child(div().h(px(1.)).my(px(5.)).bg(paint.line))
            .child(div().child(filter))
    }

    /// Clicks are for us only where something of us is drawn. Everything else belongs to the game.
    fn shape(&self, there: There, cx: &App) -> impl IntoElement + use<> {
        let menu = self.menus.read(cx).place.clone();
        let clicks = [(there.bar, self.bar.clone()), (there.numbers, self.numbers.clone()), (there.menu, menu)];
        let only_seen = [(there.corner, self.corner.clone()), (there.notice, self.notice.clone())];
        let shape = self.shape.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                let of = |places: &[(bool, Place)]| -> Vec<_> {
                    places.iter().filter(|(there, _)| *there).map(|(_, place)| place.get()).collect()
                };
                // A click beside an open menu closes it, and the game should not hear it.
                let whole = || vec![Bounds::new(point(px(0.), px(0.)), window.viewport_size())];
                let clicks = if there.menu && over::can_catch_all() { whole() } else { of(&clicks) };
                shape.set(window, cx, &clicks, &of(&only_seen));
            },
        )
        .absolute()
        .size_0()
    }
}

impl Render for Drawn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = cx.paint().clone();
        window.set_rem_size(paint.rem);
        let whole = div().size_full().relative().font(paint.font.clone()).text_color(paint.ink);
        let Some((run, game)) = wanted(cx) else {
            return whole.child(self.shape(There::default(), cx)).child(watch_pointer());
        };
        let picture = over::picture(&run.view, window);
        let (x, y, w, h) = (picture.origin.x, picture.origin.y, picture.size.width, picture.size.height);
        let seen = is_seen(run, cx);
        let open = seen && bars(cx).read(cx).numbers;
        let menu = self.menus.read(cx).is_open();
        let corner = game.options.numbers.then(|| {
            let mut font = paint.font.clone();
            (font.features, font.weight) = (paint.numbers.clone(), FontWeight::SEMIBOLD);
            div()
                .absolute()
                .left(x + px(10.))
                .top(y + px(10.))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(5.))
                .bg(gpui::black().opacity(0.65))
                .text_color(gpui::white())
                .text_size(pt(15.))
                .font(font)
                .child(self.corner.mark())
                .child(decimal(run.speed.unwrap_or_default().new.into(), 0))
        });
        let bar = seen.then(|| {
            // In the middle of the picture, but never beyond the screen.
            let (half, screen) = (px(370.), window.viewport_size().width);
            let middle = (x + w * 0.5).min(screen - half).max(half);
            div()
                .absolute()
                .left(middle - px(600.))
                .top(y.max(px(0.)) + px(14.))
                .w(px(1200.))
                .flex()
                .justify_center()
                .child(
                    column()
                        .relative()
                        .gap(px(6.))
                        .child(self.bar(run, game, cx))
                        .when(open, |s| s.child(self.numbers(run, game, cx))),
                )
        });
        // Something happened that the person should know, for example that a picture was saved.
        let notice = notice(cx).map(|notice| {
            let above = div().absolute().left(x).top(y).w(w).h(h - px(28.));
            above.flex().items_end().justify_center().child(notice.relative().child(self.notice.mark()))
        });
        let there = There { bar: seen, numbers: open, menu, corner: corner.is_some(), notice: notice.is_some() };
        whole
            .children(corner)
            .children(notice)
            .children(bar)
            .child(self.shape(there, cx))
            .child(self.menus.clone())
            .child(watch_pointer())
    }
}
