//! Every filter on the same detail of a picture, and the filters that the person built.
use gpui::{App, Context, Div, Entity, FontWeight, Role, ScrollHandle, SharedString, Window, div, img, prelude::*, px};
use shiocore::{Filter, Fit, Model, Step};
use shiomi_look::{
    Icon, Painted,
    menu::{Item, picker},
    parts::{Press, button_with, column, pt, ring_outside, row, small_button},
    scroll, t, tf,
};

use crate::{
    ask::{Answer, Question, ask},
    compare::{self, Compare, What},
    files,
    filters::{self, READY},
    game_page::which_picture,
    kept::{Game, Kept, Own, OwnStep},
    lines::{heading, quiet, title},
    paths::Which,
    pictures::{self, DETAIL, Wanted, ZOOM},
    store::{Known, Of, Page, add_filter, change, set},
};

pub struct FiltersPage {
    scroll: ScrollHandle,
    compare: Entity<Compare>,
    which: Which,
}

/// Which game's picture is shown. The pages about filters share it.
pub fn game_picker(game: &Game, cx: &App) -> gpui::Stateful<Div> {
    let now = game.id;
    picker("which-game", None, game.name.clone(), cx, move |_, cx| {
        let pick = |id: u64| {
            move |_: &mut Window, cx: &mut App| {
                change(cx, |store, cx| {
                    store.chosen = Some(id);
                    cx.notify();
                })
            }
        };
        let kept = &cx.store().kept;
        kept.order()
            .into_iter()
            .map(|game| Item::new(game.name.clone(), pick(game.id)).chosen(game.id == now))
            .collect()
    })
    .max_w(px(260.))
}

pub fn used(kept: &Kept, id: u64) -> String {
    match kept.users(id) {
        0 => t("not used").into(),
        1 => t("used by 1 game").into(),
        many => tf("used by {} games", &[&many]),
    }
}

/// A name that no other filter has.
fn free_name(kept: &Kept, wanted: &str) -> String {
    let taken = |name: &str| kept.filters.iter().any(|own| own.name == name);
    let mut name = wanted.to_owned();
    let mut number = 2;
    while taken(&name) {
        name = format!("{wanted} {number}");
        number += 1;
    }
    name
}

pub fn copy_of(own: &Own, cx: &mut App) {
    let name = free_name(&cx.store().kept, &tf("{}, copy", &[&own.name]));
    add_filter(Own { name, ..own.clone() }, cx);
}

fn new_filter(window: &mut Window, cx: &mut App) {
    let first = Answer::new(t("Only one step"), |_, cx| {
        let name = free_name(&cx.store().kept, t("My filter"));
        let steps = vec![OwnStep { step: Step::Bigger(Model::Cunny4x24), on: true }];
        add_filter(Own { id: 0, name, steps, fit: Fit::Lanczos }, cx);
    });
    let copies = cx.store().kept.filters.clone().into_iter().map(|own| {
        let (name, note) = (tf("A copy of {}", &[&own.name]), filters::steps(&own));
        Answer::new(name, move |_, cx| copy_of(&own, cx)).note(note).icon(Icon::Cards)
    });
    let answers = [first.note(Model::Cunny4x24.name()).icon(Icon::Plus)].into_iter().chain(copies);
    let answers = answers.chain([Answer::no(t("Cancel"))]).collect();
    let question = Question { title: t("New filter").into(), text: t("What should it start with?").into(), answers };
    ask(question, window, cx);
}

impl FiltersPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { scroll: ScrollHandle::new(), compare: cx.new(|_| Compare::new(330.).with_detail()), which: Which::First }
    }

    /// The same detail with one filter. None: the picture without any.
    fn crop(&self, game: &Game, what: &What, line: Option<filters::Line>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (id, paint) = (game.id, cx.paint().clone());
        let Some(detail) = self.compare.read(cx).detail() else { return div().into_any_element() };
        let filter = line.as_ref().map_or(Filter::fit(Fit::Smooth), |line| cx.store().kept.filter(line.picked));
        let sharpness = if line.is_some() { what.sharpness } else { 0. };
        let wanted = Wanted::new(id, self.which, what.size, &filter, sharpness).detail(detail);
        let picture = pictures::enlarged(&wanted, &filter, cx).or_else(|| pictures::detail_before(&wanted, cx));
        let (wide, high) = (px((DETAIL.0 * ZOOM) as f32), px((DETAIL.1 * ZOOM) as f32));
        let on = line.as_ref().is_some_and(|line| line.picked == game.options.filter);
        let frame = div()
            .w(wide)
            .h(high)
            .rounded(paint.radius)
            .bg(paint.hover)
            .when(on, |s| s.shadow(vec![ring(paint.base, 3.), ring(paint.ink, 6.)]))
            .children(picture.map(|picture| img(picture).w(wide).h(high).rounded(paint.radius)));
        let name: SharedString = line.as_ref().map_or_else(|| t("Own picture").into(), |line| line.name.clone());
        let ms = line.as_ref().map(|line| filters::ms(line.ms));
        let text = row()
            .justify_between()
            .text_size(pt(14.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
            .children(ms.map(|ms| div().text_color(paint.dim).child(ms)));
        let card = column().w(wide).gap(px(10.)).child(frame).child(text);
        let Some(line) = line else { return card.into_any_element() };
        card.id(SharedString::from(format!("{:?}", line.picked)))
            .press(cx)
            .focus_visible(ring_outside(&paint))
            .role(Role::RadioButton)
            .aria_label(name)
            .rounded(paint.radius)
            .on_click(move |_, _, cx| set(Of::Game(id), cx, |options| options.filter = line.picked))
            .into_any_element()
    }

    fn mine(&self, cx: &App) -> Div {
        let paint = cx.paint().clone();
        let kept = &cx.store().kept;
        let lines = kept.filters.iter().map(|own| {
            let (id, hover) = (own.id, paint.hover);
            row()
                .id(("own", id as usize))
                .press(cx)
                .role(Role::Button)
                .aria_label(own.name.clone())
                .h(px(50.))
                .px(px(12.))
                .gap(px(16.))
                .rounded(paint.radius)
                .text_size(pt(14.))
                .hover(move |s| s.bg(hover))
                .child(
                    div().w(px(180.)).flex_none().truncate().font_weight(FontWeight::SEMIBOLD).child(own.name.clone()),
                )
                .child(div().flex_1().min_w_0().truncate().text_color(paint.dim).child(filters::steps(own)))
                .child(div().flex_none().text_color(paint.dim).child(used(kept, id)))
                .child(Icon::Forward.at(px(18.), paint.dim))
                .on_click(move |_, _, cx| change(cx, |store, cx| store.go(Page::Make(id), cx)))
        });
        let lines: Vec<_> = lines.collect();
        let none = lines.is_empty();
        let load = small_button("load", t("Load from a file"), cx).on_click(|_, _, cx| files::load_filter(cx));
        let new = button_with("new-filter", Icon::Plus, t("New filter"), cx)
            .h(px(36.))
            .px(px(14.))
            .text_size(pt(14.))
            .on_click(|_, window, cx| new_filter(window, cx));
        column()
            .border_t_1()
            .border_color(paint.line)
            .mt(px(30.))
            .pt(px(24.))
            .gap(px(14.))
            .child(
                row()
                    .items_start()
                    .justify_between()
                    .gap(px(12.))
                    .child(column().min_w_0().child(heading(t("My filters"))).child(quiet(
                        t("Several steps, one after the other. You find them in the list of every game."),
                        cx,
                    )))
                    .child(row().flex_none().gap(px(10.)).child(load).child(new)),
            )
            .child(column().gap(px(1.)).children(lines))
            .when(none, |s| s.child(quiet(t("You have none yet."), cx)))
    }
}

/// A line around a box that hides nothing of it.
fn ring(color: gpui::Hsla, wide: f32) -> gpui::BoxShadow {
    let offset = gpui::point(px(0.), px(0.));
    gpui::BoxShadow { color, offset, blur_radius: px(0.), spread_radius: px(wide), inset: false }
}

impl Render for FiltersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let game = cx.store().chosen().cloned();
        let what = game.as_ref().and_then(|game| compare::what(game, self.which, window, cx));
        self.compare.update(cx, |compare, cx| compare.show(what.clone(), cx));
        let which = game
            .as_ref()
            .and_then(|game| which_picture(game.id, self.which, |me: &mut Self, which| me.which = which, cx));
        let head = row()
            .items_start()
            .justify_between()
            .gap(px(12.))
            .mb(px(18.))
            .child(column().min_w_0().child(title(t("Filters"))).child(quiet(
                t("Move the square, or pull it bigger: below you see that part with every filter. Click a filter to use it for this game."),
                cx,
            )))
            .child(row().flex_none().gap(px(10.)).children(which).children(game.as_ref().map(|game| game_picker(game, cx))));
        let mut crops = Vec::new();
        if let (Some(game), Some(what)) = (&game, &what)
            && pictures::own(game.id, self.which, cx).is_some()
        {
            crops.push(self.crop(game, what, None, cx));
            // Those that the person built stand further down.
            let ready = filters::all(cx.store(), &game.options, game.seen()).into_iter().take(1 + READY.len());
            for line in ready.collect::<Vec<_>>() {
                crops.push(self.crop(game, what, Some(line), cx));
            }
        }
        let page = div()
            .px(px(36.))
            .pt(px(28.))
            .pb(px(40.))
            .child(head)
            .child(self.compare.clone())
            .child(div().flex().flex_wrap().gap_x(px(22.)).gap_y(px(20.)).mt(px(22.)).children(crops))
            .child(self.mine(cx));
        div().size_full().child(scroll::area("filters", &self.scroll, page))
    }
}
