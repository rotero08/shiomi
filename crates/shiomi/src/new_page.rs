//! What every new game starts with.
use gpui::{App, Context, Entity, ScrollHandle, Window, div, prelude::*, px};
use shiomi_look::{
    menu::{Item, picker},
    parts::{choices, column},
    scroll, t, tf,
};

use crate::{
    filters, keys,
    lines::{line, names, percent, quiet, title},
    options::OptionsView,
    store::{Known, Of, set},
};

pub struct NewPage {
    scroll: ScrollHandle,
    options: Entity<OptionsView>,
}

impl NewPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { scroll: ScrollHandle::new(), options: cx.new(|cx| OptionsView::new(Of::New, cx)) }
    }
}

impl Render for NewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (wide, options) = (names(window), cx.store().kept.new.clone());
        let now = options.filter;
        let filter = picker("filter", None, filters::name(now, &cx.store().kept), cx, move |_, cx| {
            let item = |line: filters::Line| {
                let act = move |_: &mut Window, cx: &mut App| set(Of::New, cx, |options| options.filter = line.picked);
                Item::new(line.name, act).note(line.note).chosen(line.picked == now)
            };
            filters::all(cx.store(), &cx.store().kept.new, None).into_iter().map(item).collect()
        });
        let sharp = percent("new-sharpness", options.wish.sharpness, px(290.), cx, |new, _, cx| {
            set(Of::New, cx, |options| options.wish.sharpness = new)
        });
        let sizes = [(false, "A bigger window"), (true, "Full screen")];
        let size = choices("new-full", &sizes, &options.wish.full_screen, cx, |full, _, cx| {
            set(Of::New, cx, |options| options.wish.full_screen = full)
        });
        let about = "A game that you make big for the first time starts with these options. After that it has its own page, and you can change it there.";
        let key = cx.store().kept.settings.keys.big.clone();
        let first = line(wide, "", "", size, cx);
        // The name of this line holds the key, so it can't be one of the fixed texts.
        let named = div().absolute().left_0().top(px(7.)).child(match key.as_str() {
            "" => t("It gets big in").to_owned(),
            key => tf("{} makes it", &[&keys::written(key)]),
        });
        let page = div()
            .px(px(36.))
            .pt(px(28.))
            .pb(px(40.))
            .child(title(t("New games")))
            .child(quiet(t(about), cx).max_w(px(640.)))
            .child(
                column()
                    .mt(px(24.))
                    .mb(px(24.))
                    .gap(px(14.))
                    .child(line(wide, "Filter", "", filter, cx))
                    .child(line(wide, "Sharpness", "", sharp, cx))
                    .child(first.relative().child(named)),
            )
            .child(self.options.clone());
        div().size_full().child(scroll::area("new-games", &self.scroll, page))
    }
}
