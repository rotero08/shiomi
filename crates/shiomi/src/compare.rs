//! One picture of a game twice: without a filter on the left of a line, and with it on the right. Both the line and the
//! picture behind it can be moved.
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, Corners, CursorStyle, EntityId, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, RenderImage, SharedString, Window, canvas, div, point, prelude::*, px, quad, size,
};
use shiocore::{Fill, Filter, Fit, WindowSize, Wish};
use shiomi_look::{
    Painted,
    parts::{Place, Press, pt},
    t,
};

use crate::{
    kept::Game,
    paths::Which,
    pictures::{self, DETAIL, Detail, Wanted},
    store::Known,
};

/// So near to the line a click means the line.
const NEAR: Pixels = px(22.);
/// So near to an edge of the square the pointer takes that edge.
const EDGE: Pixels = px(7.);
/// Less than this is a click and no movement.
const STILL: f32 = 4.;
/// The square is never smaller than this part of its usual size, and never bigger than that one.
const SIZES: (f32, f32) = (0.5, 4.);

/// What is compared.
#[derive(Clone, PartialEq)]
pub struct What {
    pub game: u64,
    pub which: Which,
    pub size: (u32, u32),
    pub filter: Filter,
    pub sharpness: f32,
    pub name: SharedString,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Over {
    Line,
    /// The square. Its edges have a side: -1 left or above, 1 right or below, both 0 in the middle.
    Square(i8, i8),
    Picture,
}

enum Drag {
    Line,
    /// Where the pointer took the square, and how that stood then.
    Square((i8, i8), Point<Pixels>, Bounds<Pixels>),
    /// Where the pointer took the picture, and which spot was in the middle then.
    Picture(Point<Pixels>, (f32, f32)),
}

pub struct Compare {
    what: Option<What>,
    /// The place of the line, as a part of the width.
    split: f32,
    /// The spot of the picture that stands in the middle, as parts of its size.
    spot: (f32, f32),
    /// The detail that the person chose with a click. None: a click does nothing here.
    detail: Option<(f32, f32)>,
    /// How big the square is, as times of its usual size.
    times: f32,
    over: Over,
    drag: Option<Drag>,
    moved: bool,
    place: Place,
    height: Pixels,
    /// What was shown last. It stays until the next picture is ready, so that nothing flickers.
    after: Option<(u64, Which, Arc<RenderImage>)>,
}

/// Marks what is dragged as ours.
struct Mine(EntityId);
struct Nothing;
impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// How big a game is on the screen with its options, in dots, and how many times that is its own size.
pub fn on_screen(game: &Game, window: &Window, cx: &App) -> Option<((i32, i32), f64)> {
    let own = game.seen()?;
    let run = crate::engines::get(cx).run(game.id).filter(|run| run.on && run.view.open && run.view.own.0 > 0);
    if let Some(view) = run.map(|run| &run.view) {
        return Some(((view.place.w, view.place.h), view.times()));
    }
    let bounds = window.display(cx).or_else(|| cx.primary_display())?.bounds().size;
    let dots = |long: Pixels| (f32::from(long) * window.scale_factor()).round() as i32;
    let room = (dots(bounds.width), dots(bounds.height));
    let wish = Wish { on: true, ..game.options.wish.clone() };
    let (w, h) = if wish.full_screen {
        let stands = shiocore::sizes::stand(own, room, &wish);
        (stands.w, stands.h)
    } else {
        window_size(own, room, &wish, game.times)
    };
    Some(((w, h), f64::from(w) / f64::from(own.0.max(1))))
}

/// How big a window will be. Only the engine knows how much room the desktop's panels take away, so for the usual size
/// the last time counts. It is never bigger than without panels: the game or the screen may be another one today.
fn window_size(own: (i32, i32), room: (i32, i32), wish: &Wish, last: Option<f64>) -> (i32, i32) {
    let most = shiocore::sizes::window(own, room, wish);
    let usual = wish.window == WindowSize::Auto && wish.fill != Fill::WholeSteps;
    let side = |own: i32, times: f64| (f64::from(own) * times).round() as i32;
    let last = last.filter(|_| usual).map(|times| (side(own.0, times), side(own.1, times)));
    last.filter(|(wide, _)| *wide < most.0).unwrap_or(most)
}

/// Where the picture begins along one side. Never more black than needed: it stops at the edge of its frame.
fn begin(view: f32, whole: f32, spot: f32) -> f32 {
    if whole <= view { (view - whole) / 2. } else { (view / 2. - spot * whole).clamp(view - whole, 0.) }
}

/// How many dots of the big picture lie in the square. It never gets bigger than that picture.
fn square(times: f32, whole: (u32, u32)) -> (u32, u32) {
    let most = (whole.0 as f32 / DETAIL.0 as f32).min(whole.1 as f32 / DETAIL.1 as f32);
    let times = times.clamp(SIZES.0, SIZES.1).min(most * 0.9);
    // Even numbers, so that its middle is a whole dot.
    let side = |usual: u32| ((usual as f32 * times / 2.).round() as u32).max(4) * 2;
    (side(DETAIL.0), side(DETAIL.1))
}

/// What lies there. The round knob of the line comes first, then the square, then the rest of the line.
fn over(at: Point<Pixels>, view: Bounds<Pixels>, split: f32, square: Option<Bounds<Pixels>>) -> Over {
    let line = view.left() + view.size.width * split;
    let beside = (at.x - line).abs();
    if beside < NEAR && (at.y - view.center().y).abs() < NEAR {
        return Over::Line;
    }
    if let Some(square) = square.filter(|square| square.dilate(EDGE).contains(&at)) {
        // In a small square the edges must leave room for its middle.
        let side = |at: Pixels, from: Pixels, to: Pixels| {
            let near = EDGE.min((to - from) / 4.);
            i8::from(at > to - near) - i8::from(at < from + near)
        };
        return Over::Square(side(at.x, square.left(), square.right()), side(at.y, square.top(), square.bottom()));
    }
    if beside < NEAR { Over::Line } else { Over::Picture }
}

/// The middle of the square and how wide it is, after the pointer went so far with this side of it. The other side stays,
/// and it keeps its shape.
fn pulled_square(square: Bounds<Pixels>, (x, y): (i8, i8), far: Point<Pixels>) -> (Point<Pixels>, Pixels) {
    if (x, y) == (0, 0) {
        return (square.center() + far, square.size.width);
    }
    let shape = DETAIL.0 as f32 / DETAIL.1 as f32;
    let (across, down) = (far.x * f32::from(x), far.y * f32::from(y) * shape);
    // At a corner the side counts that was pulled more.
    let more = if x == 0 || y != 0 && down.abs() > across.abs() { down } else { across };
    let wide = (square.size.width + more).max(px(1.));
    let grown = wide - square.size.width;
    (square.center() + point(grown / 2. * f32::from(x), grown / shape / 2. * f32::from(y)), wide)
}

impl Compare {
    pub fn new(height: f32) -> Self {
        Self {
            what: None,
            split: 0.5,
            spot: (0.5, 0.5),
            detail: None,
            times: 1.,
            over: Over::Picture,
            drag: None,
            moved: false,
            place: Place::default(),
            height: px(height),
            after: None,
        }
    }
    /// A click in the picture chooses a detail.
    pub fn with_detail(mut self) -> Self {
        self.detail = Some((0.5, 0.5));
        self
    }

    /// Changes what is shown. A page calls this whenever it draws.
    pub fn show(&mut self, what: Option<What>, cx: &mut Context<Self>) {
        if self.what != what {
            // Pictures that were asked for a moment ago, while a slider moved, are not needed any more.
            pictures::forget_waiting(cx);
            if self.what.as_ref().map(|old| (old.game, old.which)) != what.as_ref().map(|new| (new.game, new.which)) {
                self.after = None;
            }
            self.what = what;
            cx.notify();
        }
    }

    /// The chosen detail in dots of the big picture.
    pub fn detail(&self) -> Option<Detail> {
        let (at, whole) = (self.detail?, self.what.as_ref()?.size);
        let size = square(self.times, whole);
        let one = |at: f32, half: u32, long: u32| {
            let half = half / 2 + 2;
            ((at * long as f32) as u32).clamp(half.min(long / 2), long.saturating_sub(half).max(long / 2))
        };
        Some(Detail { middle: (one(at.0, size.0, whole.0), one(at.1, size.1, whole.1)), size })
    }

    /// Where the square stands in this window when the big picture stands there.
    fn square_at(&self, picture: Bounds<Pixels>, window: &Window) -> Option<Bounds<Pixels>> {
        let (detail, scale) = (self.detail()?, window.scale_factor());
        let far = |dots: u32| px(dots as f32 / scale);
        let (wide, high) = (far(detail.size.0), far(detail.size.1));
        let corner = point(far(detail.middle.0) - wide / 2., far(detail.middle.1) - high / 2.);
        Some(Bounds::new(picture.origin + corner, size(wide, high)))
    }

    fn under(&self, at: Point<Pixels>, window: &Window) -> Over {
        let view = self.place.get();
        let square = self.picture(view, window).and_then(|picture| self.square_at(picture, window));
        over(at, view, self.split, square)
    }

    /// The pointer moved, and nothing is held.
    fn hovered(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        let over = self.under(event.position, window);
        if self.over != over {
            self.over = over;
            cx.notify();
        }
    }

    fn pointer(&self) -> CursorStyle {
        match self.over {
            Over::Line => CursorStyle::ResizeLeftRight,
            Over::Square(0, 0) if self.drag.is_some() => CursorStyle::ClosedHand,
            Over::Square(0, 0) => CursorStyle::OpenHand,
            Over::Square(_, 0) => CursorStyle::ResizeLeftRight,
            Over::Square(0, _) => CursorStyle::ResizeUpDown,
            Over::Square(x, y) if x == y => CursorStyle::ResizeUpLeftDownRight,
            Over::Square(..) => CursorStyle::ResizeUpRightDownLeft,
            Over::Picture if self.drag.is_some() && self.moved => CursorStyle::ClosedHand,
            Over::Picture if self.detail.is_some() => CursorStyle::Crosshair,
            Over::Picture => CursorStyle::OpenHand,
        }
    }

    /// Where the big picture stands in this window.
    fn picture(&self, view: Bounds<Pixels>, window: &Window) -> Option<Bounds<Pixels>> {
        let (dots, scale) = (self.what.as_ref()?.size, window.scale_factor());
        let long = |dots: u32| dots as f32 / scale;
        // Only at whole dots of the screen, otherwise every filter looks soft.
        let whole = |at: f32| px((at * scale).round() / scale);
        let x = whole(f32::from(view.left()) + begin(view.size.width.into(), long(dots.0), self.spot.0));
        let y = whole(f32::from(view.top()) + begin(view.size.height.into(), long(dots.1), self.spot.1));
        Some(Bounds::new(point(x, y), size(px(long(dots.0)), px(long(dots.1)))))
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.moved = false;
        self.over = self.under(event.position, window);
        let square = self.picture(self.place.get(), window).and_then(|picture| self.square_at(picture, window));
        self.drag = Some(match (self.over, square) {
            (Over::Line, _) => Drag::Line,
            (Over::Square(x, y), Some(square)) => Drag::Square((x, y), event.position, square),
            _ => Drag::Picture(event.position, self.spot),
        });
        cx.notify();
    }

    fn pulled(&mut self, to: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let view = self.place.get();
        let Some(picture) = self.picture(view, window) else { return };
        match self.drag {
            Some(Drag::Line) => self.split = ((to.x - view.left()) / view.size.width.max(px(1.))).clamp(0., 1.),
            Some(Drag::Square(side, from, square)) => {
                let (middle, wide) = pulled_square(square, side, to - from);
                let usual = px(DETAIL.0 as f32 / window.scale_factor());
                let part = |at: Pixels, long: Pixels| (at / long.max(px(1.))).clamp(0., 1.);
                let at = middle - picture.origin;
                self.times = (wide / usual).clamp(SIZES.0, SIZES.1);
                self.detail = Some((part(at.x, picture.size.width), part(at.y, picture.size.height)));
            }
            Some(Drag::Picture(from, spot)) => {
                let far = to - from;
                self.moved |= f32::from(far.x).abs() + f32::from(far.y).abs() > STILL;
                if !self.moved {
                    return;
                }
                // Where the picture can't go, the movement must not be remembered either.
                let one = |spot: f32, far: Pixels, view: Pixels, long: Pixels| {
                    let half = (view / long.max(px(1.)) / 2.).min(0.5);
                    (spot - far / long.max(px(1.))).clamp(half, 1. - half)
                };
                self.spot = (
                    one(spot.0, far.x, view.size.width, picture.size.width),
                    one(spot.1, far.y, view.size.height, picture.size.height),
                );
            }
            None => return,
        }
        cx.notify();
    }

    fn let_go(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let on_picture = matches!(self.drag.take(), Some(Drag::Picture(..)));
        if on_picture
            && !self.moved
            && self.detail.is_some()
            && let Some(picture) = self.picture(self.place.get(), window)
        {
            let at = event.position - picture.origin;
            let part = |at: Pixels, long: Pixels| (at / long.max(px(1.))).clamp(0., 1.);
            self.detail = Some((part(at.x, picture.size.width), part(at.y, picture.size.height)));
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let by = match event.keystroke.key.as_str() {
            "left" => -0.05,
            "right" => 0.05,
            _ => return,
        };
        self.split = (self.split + by).clamp(0., 1.);
        cx.stop_propagation();
        cx.notify();
    }

    fn tag(&self, text: SharedString) -> gpui::Div {
        div()
            .absolute()
            .bottom(px(8.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(5.))
            .bg(gpui::rgba(0x17181bd9))
            .text_color(gpui::rgb(0xf4f5f7))
            .text_size(pt(12.))
            .child(text)
    }
}

impl Render for Compare {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = cx.paint().clone();
        let empty = |text: &'static str| {
            div()
                .h(self.height)
                .rounded(paint.radius)
                .bg(paint.hover)
                .flex()
                .items_center()
                .justify_center()
                .p(px(20.))
                .text_center()
                .text_size(pt(14.))
                .text_color(paint.dim)
                .child(div().min_w_0().child(t(text)))
                .into_any_element()
        };
        let Some(what) = self.what.clone() else {
            return empty("The picture comes when you make the game big for the first time.");
        };
        if pictures::own(what.game, what.which, cx).is_none() {
            return empty("The picture comes when you make the game big for the first time.");
        }
        let plain = Filter::fit(Fit::Smooth);
        let of = |filter: &Filter, sharpness| Wanted::new(what.game, what.which, what.size, filter, sharpness);
        let after = pictures::enlarged(&of(&what.filter, what.sharpness), &what.filter, cx);
        let before = pictures::enlarged(&of(&plain, 0.), &plain, cx);
        let waits = after.is_none();
        if let Some(after) = after {
            self.after = Some((what.game, what.which, after));
        }
        let after = self.after.as_ref().map(|(.., image)| image.clone()).or_else(|| before.clone());
        let before = before.or_else(|| after.clone());
        let (me, id, split) = (cx.entity(), cx.entity_id(), self.split);
        let radius = paint.radius;
        let draw = move |view: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
            let Some(place) = me.read(cx).picture(view, window) else { return };
            let line = view.left() + view.size.width * split;
            let left = Bounds::from_corners(view.origin, point(line, view.bottom()));
            let right = Bounds::from_corners(point(line, view.top()), view.bottom_right());
            let round = |left: bool| Corners {
                top_left: if left { radius } else { px(0.) },
                bottom_left: if left { radius } else { px(0.) },
                top_right: if left { px(0.) } else { radius },
                bottom_right: if left { px(0.) } else { radius },
            };
            for (part, image, corners) in [(left, &before, round(true)), (right, &after, round(false))] {
                if let Some(image) = image
                    && let Err(e) = window.paint_image(part, place, corners, image.clone(), 0, false)
                {
                    log::warn!("a picture for comparing: {e:#}");
                }
            }
            let box_ = |at: Bounds<Pixels>, wide: f32, colour: gpui::Hsla, window: &mut Window| {
                window.paint_quad(quad(at, px(4.), gpui::transparent_black(), px(wide), colour, Default::default()));
            };
            if let Some(square) = me.read(cx).square_at(place, window) {
                let frame = square.dilate(px(3.));
                window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
                    box_(frame, 1., gpui::black().opacity(0.5), window);
                    box_(frame.dilate(px(-1.)), 2., gpui::white(), window);
                });
            }
            let line_at = |half: f32| {
                Bounds::from_corners(point(line - px(half), view.top()), point(line + px(half), view.bottom()))
            };
            window.paint_quad(gpui::fill(line_at(2.), gpui::black().opacity(0.4)));
            window.paint_quad(gpui::fill(line_at(1.), gpui::white()));
            let knob = Bounds::centered_at(point(line, view.center().y), size(px(20.), px(20.)));
            window.paint_quad(quad(
                knob,
                px(10.),
                gpui::white(),
                px(1.),
                gpui::black().opacity(0.3),
                Default::default(),
            ));
        };
        let name = if waits { SharedString::from(format!("{} …", what.name)) } else { what.name.clone() };
        div()
            .id("compare")
            .press(cx)
            .relative()
            .h(self.height)
            .w_full()
            .rounded(paint.radius)
            .overflow_hidden()
            .bg(gpui::black())
            .cursor(self.pointer())
            .on_mouse_move(cx.listener(Self::hovered))
            .child(self.place.mark())
            .child(canvas(|_, _, _| {}, draw).absolute().inset_0())
            .child(self.tag(t("Own picture").into()).left(px(8.)))
            .child(self.tag(name).right(px(8.)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|me, _, _, _| me.drag = None))
            .on_drag(Mine(id), |_, _, _, cx| cx.new(|_| Nothing))
            .on_drag_move::<Mine>(cx.listener(|me, event: &gpui::DragMoveEvent<Mine>, window, cx| {
                if event.drag(cx).0 == cx.entity_id() {
                    me.pulled(event.event.position, window, cx)
                }
            }))
            .on_key_down(cx.listener(Self::key))
            .into_any_element()
    }
}

/// The options of a game, as the compare view needs them.
pub fn what(game: &Game, which: Which, window: &Window, cx: &App) -> Option<What> {
    let (size, _) = on_screen(game, window, cx)?;
    let kept = &cx.store().kept;
    Some(What {
        game: game.id,
        which,
        size: (size.0.max(1) as u32, size.1.max(1) as u32),
        filter: kept.filter(game.options.filter),
        sharpness: game.options.wish.sharpness,
        name: crate::filters::name(game.options.filter, kept),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_never_leaves_more_black_than_needed() {
        assert_eq!(begin(400., 1000., 0.5), -300.);
        assert_eq!(begin(400., 1000., 0.), 0., "the left edge stops at the left edge");
        assert_eq!(begin(400., 1000., 1.), -600.);
        assert_eq!(begin(400., 300., 0.9), 50., "a small one stands in the middle");
    }

    #[test]
    fn the_pointer_knows_what_it_is_over() {
        let view = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(300.)));
        let square = Some(Bounds::new(point(px(350.), px(100.)), size(px(116.), px(66.))));
        let at = |x: f32, y: f32| over(point(px(x), px(y)), view, 0.5, square);
        assert_eq!((at(400., 150.), at(415., 10.)), (Over::Line, Over::Line), "the knob lies above the square");
        assert_eq!((at(365., 120.), at(440., 120.)), (Over::Square(0, 0), Over::Square(0, 0)));
        assert_eq!((at(348., 98.), at(467., 168.)), (Over::Square(-1, -1), Over::Square(1, 1)));
        assert_eq!((at(467., 130.), at(440., 97.)), (Over::Square(1, 0), Over::Square(0, -1)));
        assert_eq!(at(200., 150.), Over::Picture);
    }

    #[test]
    fn the_square_is_moved_and_pulled() {
        let start = Bounds::new(point(px(100.), px(100.)), size(px(116.), px(66.)));
        let pull = |side, x: f32, y: f32| pulled_square(start, side, point(px(x), px(y)));
        assert_eq!(pull((0, 0), 10., -5.), (point(px(168.), px(128.)), px(116.)));
        let (middle, wide) = pull((1, 1), 116., 0.);
        assert_eq!((middle, wide), (point(px(216.), px(166.)), px(232.)), "the corner above on the left stays");
        assert_eq!(pull((-1, 0), 58., 0.).1, px(58.));
        assert_eq!(square(1., (1920, 1080)), DETAIL);
        assert!(square(9., (1920, 1080)) == (464, 264) && square(4., (300, 200)).0 < 300);
    }

    #[test]
    fn a_window_is_as_big_as_the_last_time() {
        let size = |window, last| {
            let wish = Wish { on: true, full_screen: false, window, ..Wish::default() };
            window_size((1280, 720), (1920, 1080), &wish, last)
        };
        assert_eq!(size(WindowSize::Auto, None), (1632, 918), "nobody knows better yet");
        assert_eq!(size(WindowSize::Auto, Some(1588. / 1280.)), (1588, 893));
        assert_eq!(size(WindowSize::Auto, Some(2.5)), (1632, 918), "that was a game with smaller pictures");
        assert_eq!(size(WindowSize::Times(1.25), Some(1.1)), (1600, 900), "the person chose this one");
    }
}
