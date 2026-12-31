//! Buttons, chips, choices, ticks and sliders. Each is a function that gives a box, so the place that uses it can
//! still change its size and say what a click does.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyView, App, Bounds, BoxShadow, Context, DispatchPhase, Div, ElementId, Global, Hsla, KeyDownEvent, Modifiers,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, Pixels, PlatformInput, Rems, Render, Role,
    SharedString, Stateful, StyleRefinement, Toggled, Window, canvas, div, point, prelude::*, px, relative, rems,
};

use crate::{Icon, Painted, t};

/// Sizes are written as at the normal text size and grow with the person's choice.
pub fn pt(size: f32) -> Rems {
    rems(size / 15.)
}

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn column() -> Div {
    div().flex().flex_col()
}
/// Takes the free space between two things.
pub fn space() -> Div {
    div().flex_1()
}

/// The shade that the one important button gets under the pointer.
fn lit(colour: Hsla) -> Hsla {
    Hsla { l: if colour.l > 0.5 { colour.l - 0.07 } else { colour.l + 0.12 }, ..colour }
}

/// When a mouse button was last pressed.
struct Pressed(Instant);
impl Global for Pressed {}

/// The pointer is not in this window.
fn send_away(pressed_button: Option<MouseButton>, modifiers: Modifiers, window: &mut Window, cx: &mut App) {
    let away = MouseMoveEvent { position: point(px(-9999.), px(-9999.)), pressed_button, modifiers };
    window.defer(cx, move |window, cx| {
        window.dispatch_event(PlatformInput::MouseMove(away), cx);
    });
}

/// Belongs in the root of every window.
///
/// When the pointer leaves a window, GPUI goes on with the last place it had, so a button stays lit and its name stays
/// open. A new window even begins with the place it had in another one. This tells the window that the pointer is far
/// away. It also remembers clicks, for [`tip`].
pub fn watch_pointer() -> impl IntoElement {
    let watch = |_: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
        if !window.is_window_hovered() && window.mouse_position().x > px(-9000.) {
            send_away(None, window.modifiers(), window, cx);
        }
        window.on_mouse_event(|_: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                cx.set_global(Pressed(Instant::now()));
            }
        });
        window.on_mouse_event(|gone: &MouseExitEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                send_away(gone.pressed_button, gone.modifiers, window, cx);
            }
        });
    };
    canvas(|_, _, _| {}, watch).absolute().size_0()
}

fn line_around(color: Hsla, wide: f32, inset: bool) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(wide), inset }
}

/// Shows where the keyboard is. The dark line inside keeps it visible on buttons that have the same colour.
fn ring(paint: &crate::Paint) -> impl FnOnce(StyleRefinement) -> StyleRefinement + use<> {
    let (colour, dark) = (paint.accent, paint.base);
    move |mut style| {
        style.box_shadow = Some(vec![line_around(dark, 3.5, true), line_around(colour, 2., true)]);
        style
    }
}

/// The same around a picture, which would hide a line inside it.
pub fn ring_outside(paint: &crate::Paint) -> impl FnOnce(StyleRefinement) -> StyleRefinement + use<> {
    let colour = paint.accent;
    move |mut style| {
        style.box_shadow = Some(vec![line_around(colour, 2., false)]);
        style
    }
}

/// What everything that can be pressed has in common: the pointer's shape, the keyboard, and a visible focus.
pub trait Press: Sized {
    fn press(self, cx: &App) -> Self;
}

impl Press for Stateful<Div> {
    fn press(self, cx: &App) -> Self {
        self.cursor_pointer().focusable().tab_index(0).focus_visible(ring(cx.paint()))
    }
}

fn plain(id: impl Into<ElementId>, name: SharedString, cx: &App) -> Stateful<Div> {
    row()
        .id(id)
        .press(cx)
        .role(Role::Button)
        .aria_label(name)
        .flex_none()
        .justify_center()
        .gap(px(9.))
        .whitespace_nowrap()
        .rounded(cx.paint().radius)
}

/// The usual button.
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let (paint, text) = (cx.paint(), text.into());
    let (back, ink, hit) = (paint.selected, paint.ink, paint.hit);
    plain(id, text.clone(), cx)
        .h(px(44.))
        .px(px(20.))
        .bg(back)
        .text_color(ink)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(hit))
        .active(move |s| s.bg(back))
        .child(text)
}

/// A button with an icon before its text.
pub fn button_with(id: impl Into<ElementId>, icon: Icon, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let (paint, text) = (cx.paint(), text.into());
    let (back, ink, hit) = (paint.selected, paint.ink, paint.hit);
    plain(id, text.clone(), cx)
        .h(px(44.))
        .px(px(18.))
        .bg(back)
        .text_color(ink)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(hit))
        .active(move |s| s.bg(back))
        .child(icon.at(px(19.), ink))
        .child(text)
}

/// The one thing to do on a page.
pub fn main_button(
    id: impl Into<ElementId>,
    icon: Option<Icon>,
    text: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let (paint, text) = (cx.paint(), text.into());
    let (back, ink) = (paint.accent, paint.on_accent);
    plain(id, text.clone(), cx)
        .h(px(44.))
        .px(px(22.))
        .bg(back)
        .text_color(ink)
        .font_weight(gpui::FontWeight::BOLD)
        .hover(move |s| s.bg(lit(back)))
        .active(move |s| s.bg(back))
        .children(icon.map(|i| i.at(px(19.), ink)))
        .child(text)
}

pub fn small_button(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    button(id, text, cx).h(px(36.)).px(px(15.)).text_size(pt(14.))
}

/// Only an icon. Its name shows when the pointer rests on it.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: Icon,
    name: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> Stateful<Div> {
    let (paint, name) = (cx.paint(), name.into());
    let (ink, dim, hover, selected) = (paint.ink, paint.dim, paint.hover, paint.selected);
    plain(id, name.clone(), cx)
        .size(px(36.))
        .when(on, |s| s.bg(selected))
        .hover(move |s| s.bg(if on { selected } else { hover }))
        .tooltip(tip(name))
        .child(icon.at(px(20.), if on { ink } else { dim }))
}

/// A few choices side by side, one of them chosen.
pub fn choices<T: Clone + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    current: &T,
    cx: &App,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let options: Vec<_> = options.iter().map(|(value, label)| (value.clone(), t(label).into())).collect();
    choices_of(id, &options, current, cx, pick)
}

/// The same with names that do not come from the app itself.
pub fn choices_of<T: Clone + PartialEq + 'static>(
    id: impl Into<SharedString>,
    options: &[(T, SharedString)],
    current: &T,
    cx: &App,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let (id, paint) = (id.into(), cx.paint());
    let (ink, dim, selected) = (paint.ink, paint.dim, paint.selected);
    let inner = (paint.radius - px(4.)).max(px(0.));
    let pick = Rc::new(pick);
    // Stretched: where the whole is made higher, the parts grow too, so the edge around them is the same on all sides.
    row().items_stretch().flex_wrap().gap(px(3.)).p(px(4.)).rounded(paint.radius).bg(paint.hover).children(
        options.iter().enumerate().map(|(n, (value, label))| {
            let (on, value, pick) = (value == current, value.clone(), pick.clone());
            row()
                .id((id.clone(), n))
                .press(cx)
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .flex_1()
                .justify_center()
                .py(px(6.))
                .px(px(14.))
                .rounded(inner)
                .text_size(pt(13.))
                .whitespace_nowrap()
                .text_color(if on { ink } else { dim })
                .when(on, |s| s.bg(selected))
                .hover(move |s| s.text_color(ink))
                .on_click(move |_, window, cx| pick(value.clone(), window, cx))
                .child(label.clone())
        }),
    )
}

/// A line that can be ticked. The tick stands at its end.
pub fn setting(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool, cx: &App) -> Stateful<Div> {
    let text = text.into();
    row()
        .id(id)
        .press(cx)
        .role(Role::CheckBox)
        .aria_label(text.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .justify_between()
        .gap(px(12.))
        .rounded(px(4.))
        .text_size(pt(14.))
        .child(div().flex_1().min_w_0().child(text))
        .child(box_of(on, cx))
}

fn box_of(on: bool, cx: &App) -> Div {
    let paint = cx.paint();
    let round = (paint.radius * 0.5).clamp(px(2.), px(5.));
    row()
        .flex_none()
        .justify_center()
        .size(px(18.))
        .rounded(round)
        .border_1()
        .border_color(if on { paint.accent } else { paint.dim.opacity(0.6) })
        .when(on, |s| s.bg(paint.accent).child(Icon::Check.at(px(14.), paint.on_accent)))
}

/// Remembers where something was drawn, so a menu can open beside it.
#[derive(Clone, Default)]
pub struct Place(Rc<Cell<Bounds<Pixels>>>);

impl Place {
    pub fn get(&self) -> Bounds<Pixels> {
        self.0.get()
    }
    /// Goes into the box that is to be remembered.
    pub fn mark(&self) -> impl IntoElement + use<> {
        let place = self.0.clone();
        canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().inset_0()
    }
}

/// The small text that explains an icon.
pub struct Tip(Option<SharedString>);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(text) = self.0.clone() else { return div() };
        // The name of a button is in the way once its menu is open.
        if crate::menu::is_open(window, cx) {
            return div();
        }
        let paint = cx.paint();
        div().pt(px(14.)).pl(px(8.)).font(paint.font.clone()).child(
            div()
                .max_w(px(340.))
                .px(px(10.))
                .py(px(6.))
                .rounded(paint.radius.min(px(8.)))
                .bg(paint.solid)
                .border_1()
                .border_color(paint.line)
                .shadow_md()
                .text_size(pt(13.))
                .text_color(paint.ink)
                .child(text),
        )
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        // GPUI shows it half a second after the pointer came. Whoever clicked meanwhile needs no more help, and the
        // text may be wrong by now.
        let clicked = cx.try_global::<Pressed>().is_some_and(|p| p.0.elapsed() < Duration::from_millis(520));
        cx.new(|_| Tip((!clicked).then(|| text.clone()))).into()
    }
}

/// An invisible thing under the pointer while something is dragged.
struct Nothing;
impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct Sliding(ElementId);

/// A value between two ends. It can be dragged, clicked, and moved with the arrow keys.
pub fn slider(
    id: impl Into<ElementId>,
    value: f32,
    ends: (f32, f32),
    step: f32,
    cx: &App,
    change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (id, paint, place) = (id.into(), cx.paint(), Place::default());
    let (from, to) = ends;
    let part = if to > from { ((value - from) / (to - from)).clamp(0., 1.) } else { 0. };
    let change = Rc::new(move |new: f32, window: &mut Window, cx: &mut App| {
        let new = (((new - from) / step).round() * step + from).clamp(from, to);
        if (new - value).abs() > step * 0.01 {
            change(new, window, cx);
        }
    });
    let at = {
        let place = place.clone();
        move |x: Pixels| {
            let bounds = place.get();
            let knob = px(16.);
            let part = (x - bounds.left() - knob * 0.5) / (bounds.size.width - knob).max(px(1.));
            from + part.clamp(0., 1.) * (to - from)
        }
    };
    let (key, down, drag) = (change.clone(), (change.clone(), at.clone()), (change, at));
    let me = id.clone();
    div()
        .id(id.clone())
        .press(cx)
        .role(Role::Slider)
        .aria_numeric_value(value as f64)
        .aria_min_numeric_value(from as f64)
        .aria_max_numeric_value(to as f64)
        .relative()
        .h(px(22.))
        .w_full()
        .rounded_full()
        .child(place.mark())
        .child(div().absolute().left_0().right_0().top(px(9.)).h(px(4.)).rounded_full().bg(paint.selected))
        .child(
            div().absolute().left_0().top(px(9.)).h(px(4.)).rounded_full().bg(paint.accent).w(relative(part.max(0.01))),
        )
        .child(
            // The knob travels inside the track, so it never sticks out at the ends.
            div()
                .absolute()
                .top(px(3.))
                .left_0()
                .right(px(16.))
                .h(px(16.))
                .child(div().absolute().left(relative(part)).size(px(16.)).rounded_full().bg(paint.accent).shadow_sm()),
        )
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            (down.0)((down.1)(event.position.x), window, cx)
        })
        .on_drag(Sliding(id), |_, _, _, cx| cx.new(|_| Nothing))
        .on_drag_move::<Sliding>(move |event, window, cx| {
            if event.drag(cx).0 == me {
                (drag.0)((drag.1)(event.event.position.x), window, cx)
            }
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let by = match event.keystroke.key.as_str() {
                "left" | "down" => -step,
                "right" | "up" => step,
                "home" => from - value,
                "end" => to - value,
                _ => return,
            };
            cx.stop_propagation();
            key(value + by, window, cx);
        })
}
