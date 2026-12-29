//! One line of the options: its name on the left, and how to change it on the right.
use gpui::{App, Div, Pixels, Role, SharedString, Stateful, Window, div, prelude::*, px};
use shiocore::{Place, Side};
use shiomi_look::{
    Painted,
    parts::{Press, column, pt, row, setting, slider, tip},
    t,
};

use crate::store::Known;

/// How wide the names are on the pages with options, so that everything beside them begins at the same place.
pub fn names(window: &Window) -> Pixels {
    if is_narrow(window) { px(240.) } else { px(380.) }
}

/// There is no room for two columns.
pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width < px(1180.)
}

fn name(name: &'static str, note: &'static str, cx: &App) -> Div {
    let dim = cx.paint().dim;
    column()
        .child(t(name))
        .when(!note.is_empty(), |s| s.child(div().text_size(pt(13.)).text_color(dim).max_w(px(420.)).child(t(note))))
}

/// A line in a column of names. An empty note is not drawn.
pub fn line(wide: Pixels, title: &'static str, note: &'static str, control: impl IntoElement, cx: &App) -> Div {
    row()
        .min_h(px(36.))
        .gap(px(20.))
        .child(name(title, note, cx).w(wide).flex_none())
        .child(row().flex_1().min_w_0().child(control))
}

/// A line with its control at the right end, as on the page of the settings.
pub fn wide_line(title: &'static str, note: &'static str, control: impl IntoElement, cx: &App) -> Div {
    row()
        .min_h(px(36.))
        .gap(px(20.))
        .justify_between()
        .child(name(title, note, cx).flex_1().min_w(px(190.)))
        .child(row().flex_none().child(control))
}

/// A tick in the same columns.
pub fn tick(wide: Pixels, id: &'static str, title: &'static str, on: bool, cx: &App) -> Stateful<Div> {
    setting(id, t(title), on, cx).text_size(pt(15.)).min_h(px(36.)).w(wide + px(38.))
}

/// A slider from 0 to 100 percent with its number.
pub fn percent(
    id: &'static str,
    value: f32,
    wide: Pixels,
    cx: &App,
    change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Div {
    amount(id, value * 100., (0., 100.), 5., " %", wide, cx, move |new, window, cx| change(new / 100., window, cx))
}

#[allow(clippy::too_many_arguments)]
pub fn amount(
    id: impl Into<gpui::ElementId>,
    value: f32,
    ends: (f32, f32),
    step: f32,
    unit: &'static str,
    wide: Pixels,
    cx: &App,
    change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Div {
    let paint = cx.paint();
    let mut number = paint.font.clone();
    number.features = paint.numbers.clone();
    row()
        .w(wide)
        .flex_none()
        .gap(px(10.))
        .child(div().flex_1().min_w_0().child(slider(id, value, ends, step, cx, change)))
        .child(
            div()
                .w(px(48.))
                .flex_none()
                .text_right()
                .text_size(pt(14.))
                .text_color(paint.dim)
                .font(number)
                .child(format!("{:.0}{unit}", value)),
        )
}

const PLACES: [(Side, Side, &str); 9] = [
    (Side::Start, Side::Start, "Top left"),
    (Side::Middle, Side::Start, "Top"),
    (Side::End, Side::Start, "Top right"),
    (Side::Start, Side::Middle, "Left"),
    (Side::Middle, Side::Middle, "Middle"),
    (Side::End, Side::Middle, "Right"),
    (Side::Start, Side::End, "Bottom left"),
    (Side::Middle, Side::End, "Bottom"),
    (Side::End, Side::End, "Bottom right"),
];

pub fn place_name(place: Place) -> &'static str {
    let found = PLACES.iter().find(|(across, down, _)| (*across, *down) == (place.across, place.down));
    t(found.map_or("Middle", |(.., name)| name))
}

/// A small screen with nine places to click on.
pub fn nine(now: Place, cx: &App, pick: impl Fn(Place, &mut Window, &mut App) + Clone + 'static) -> Div {
    let paint = cx.paint();
    let (hover, selected, accent) = (paint.hover, paint.selected, paint.accent);
    let one = |n: usize| {
        let (across, down, name) = PLACES[n];
        let (place, pick) = (Place { across, down }, pick.clone());
        let on = place == now;
        div()
            .id(("place", n))
            .press(cx)
            .role(Role::RadioButton)
            .aria_label(t(name))
            .w(px(40.))
            .h(px(22.))
            .rounded(px(3.))
            .bg(if on { accent } else { hover })
            .when(!on, |s| s.hover(move |s| s.bg(selected)))
            .tooltip(tip(t(name)))
            .on_click(move |_, window, cx| pick(place, window, cx))
    };
    let rows = (0..3).map(|line| row().gap(px(2.)).children((0..3).map(|n| one(line * 3 + n))));
    column().gap(px(2.)).p(px(3.)).rounded(px(6.)).bg(hover).flex_none().children(rows)
}

/// A heading of a page's part.
pub fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(pt(19.)).font_weight(gpui::FontWeight::SEMIBOLD).child(text.into())
}
pub fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(pt(28.)).line_height(gpui::relative(1.3)).font_weight(gpui::FontWeight::SEMIBOLD).child(text.into())
}
/// A smaller, quieter text.
pub fn quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(pt(13.)).text_color(cx.paint().dim).child(text.into())
}

/// A short text for something that happened. It stands at the bottom of the window, and over a game that is big.
pub fn notice(cx: &App) -> Option<Div> {
    let (text, bad) = cx.store().said.clone()?;
    let paint = cx.paint();
    let notice = row()
        .max_w(px(640.))
        .px(px(18.))
        .py(px(8.))
        .min_h(px(46.))
        .rounded(paint.radius)
        .bg(paint.solid)
        .border_1()
        .border_color(if bad { paint.bad.opacity(0.5) } else { paint.line })
        .shadow_lg()
        .text_size(pt(14.))
        .child(div().min_w_0().child(text));
    Some(notice)
}
