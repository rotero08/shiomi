//! One filter of the person: its steps in their order, and what they do with a picture.
use gpui::{App, Context, Div, Entity, Focusable, FontWeight, ScrollHandle, Window, div, prelude::*, px, relative};
use shiocore::{Colours, Fit, Model, Step};
use shiomi_look::{
    Icon, Painted,
    field::{Field, FieldEvent},
    menu::{self, Item, picker},
    parts::{Place, Press, button_with, column, icon_button, pt, row, small_button},
    scroll, t, tf,
};

use crate::{
    ask::{Answer, Question, ask},
    compare::{self, Compare, What},
    files, filters,
    filters_page::{copy_of, game_picker, used},
    game_page::which_picture,
    kept::{MOST_STEPS, Own, OwnStep, Picked},
    lines::{amount, is_narrow, percent, quiet},
    paths::Which,
    store::{Known, Of, Page, change, keep, set, set_own, tell},
};

pub struct MakePage {
    scroll: ScrollHandle,
    compare: Entity<Compare>,
    name: Entity<Field>,
    which: Which,
    more: Place,
    kinds: Place,
    shown: Option<u64>,
}

/// Everything that can be added, with a strength that shows what it does.
fn kinds() -> [(Step, &'static str); 7] {
    [
        (Step::Bigger(Model::Cunny4x24), "Twice as big, with one of the trained filters"),
        (Step::Sharper(0.4), "Clearer edges"),
        (Step::ThinnerLines(0.4), "Less heavy black lines in drawings"),
        (Step::LessNoise(0.4), "For pictures that were saved badly"),
        (Step::SmoothColours(0.5), "No stripes in the sky"),
        (Step::Colours(Colours::default()), "Brightness, contrast, strength"),
        (Step::Television(0.45), "Dark lines, as on a glass tube"),
    ]
}

impl MakePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| Field::new(t("My filter"), cx));
        cx.subscribe(&name, |_, field, event, cx| {
            if let (FieldEvent::Changed, Page::Make(id)) = (event, cx.store().page) {
                let typed = field.read(cx).text().trim().to_owned();
                set_own(id, cx, |own| own.name = if typed.is_empty() { t("My filter").into() } else { typed });
            }
        })
        .detach();
        Self {
            scroll: ScrollHandle::new(),
            compare: cx.new(|_| Compare::new(420.)),
            name,
            which: Which::First,
            more: Place::default(),
            kinds: Place::default(),
            shown: None,
        }
    }

    fn step(&self, own: &Own, n: usize, cx: &App) -> Div {
        let (paint, id, step) = (cx.paint().clone(), own.id, own.steps[n]);
        let last = n + 1 == own.steps.len();
        let tool = |name: &'static str, icon: Icon, text: &'static str| {
            icon_button((name, n), icon, t(text), false, cx).size(px(32.))
        };
        let swap = move |a: usize, b: usize| {
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                set_own(id, cx, |own| {
                    if a < own.steps.len() && b < own.steps.len() {
                        own.steps.swap(a, b)
                    }
                })
            }
        };
        let off = if step.on { "Switch this step off" } else { "Switch this step on" };
        let head = row()
            .gap(px(2.))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(format!(
                "{}. {}",
                n + 1,
                filters::step_name(&step.step)
            )))
            .child(tool("eye", Icon::Eye, off).when(!step.on, |s| s.opacity(0.5)).on_click(move |_, _, cx| {
                set_own(id, cx, |own| {
                    if let Some(step) = own.steps.get_mut(n) {
                        step.on = !step.on;
                    }
                })
            }))
            .when(n > 0, |s| s.child(tool("up", Icon::Up, "Move up").on_click(swap(n.saturating_sub(1), n))))
            .when(!last, |s| s.child(tool("down", Icon::Down, "Move down").on_click(swap(n, n + 1))))
            .child(tool("away", Icon::Close, "Remove this step").on_click(move |_, _, cx| {
                set_own(id, cx, |own| {
                    if n < own.steps.len() {
                        own.steps.remove(n);
                    }
                })
            }));
        column()
            .bg(paint.pane)
            .border_1()
            .border_color(paint.line)
            .rounded(paint.radius)
            .pt(px(9.))
            .pb(px(12.))
            .pl(px(16.))
            .pr(px(8.))
            .gap(px(8.))
            .mb(px(8.))
            .when(!step.on, |s| s.opacity(0.55))
            .child(head)
            .child(column().pr(px(9.)).gap(px(6.)).children(controls(id, n, step.step, cx)))
    }

    fn head(&self, own: &Own, cx: &App) -> Div {
        let (id, paint) = (own.id, cx.paint().clone());
        let back = row()
            .id("back")
            .press(cx)
            .gap(px(6.))
            .ml(px(-5.))
            .mb(px(8.))
            .w(px(90.))
            .rounded(px(4.))
            .text_size(pt(14.))
            .text_color(paint.dim)
            .child(Icon::Back.at(px(18.), paint.dim))
            .child(t("Filters"))
            .on_click(|_, _, cx| change(cx, |store, cx| store.go(Page::Filters, cx)));
        let game = cx.store().chosen().map(|game| (game.id, game.name.clone(), game.options.filter == Picked::Own(id)));
        let use_it = game.map(|(game, name, uses)| {
            let text = if uses { tf("{} uses it", &[&name]) } else { tf("Use it for {}", &[&name]) };
            small_button("use", text, cx)
                .max_w(px(320.))
                .on_click(move |_, _, cx| set(Of::Game(game), cx, |options| options.filter = Picked::Own(id)))
        });
        let place = self.more.clone();
        let more = icon_button("more", Icon::More, t("More"), false, cx).child(self.more.mark()).on_click(
            move |_, window, cx| {
                let items = more(id, cx);
                menu::open(place.get(), items, window, cx)
            },
        );
        let (dim, clear) = (paint.dim, gpui::transparent_black());
        let name = div()
            .flex_1()
            .min_w_0()
            .text_size(pt(26.))
            .font_weight(FontWeight::SEMIBOLD)
            .border_b_1()
            .border_color(clear)
            .hover(move |s| s.border_color(dim))
            .child(self.name.clone());
        column().child(back).child(row().gap(px(16.)).mb(px(18.)).child(name).children(use_it).child(more))
    }
}

/// What can be changed about one step.
fn controls(id: u64, n: usize, step: Step, cx: &App) -> Vec<Div> {
    let line = |name: &'static str, control: gpui::AnyElement| {
        row()
            .justify_between()
            .gap(px(12.))
            .min_h(px(30.))
            .text_size(pt(14.))
            .child(div().flex_1().min_w_0().child(t(name)))
            .child(control)
    };
    let change = move |cx: &mut App, new: Step| {
        set_own(id, cx, |own| {
            if let Some(step) = own.steps.get_mut(n) {
                step.step = new;
            }
        })
    };
    let strength = |now: f32, make: fn(f32) -> Step| {
        let id = ["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11"][n.min(MOST_STEPS - 1)];
        let slider = percent(id, now, px(230.), cx, move |new, _, cx| change(cx, make(new)));
        vec![line("Strength", slider.into_any_element())]
    };
    match step {
        Step::Bigger(now) => {
            let models = picker(("model", n), None, now.name(), cx, move |_, cx| {
                let times = cx.store().times.of(None);
                let item = |model: Model| {
                    let ms = filters::time(&shiocore::Filter::model(model), None, times);
                    let act = move |_: &mut Window, cx: &mut App| change(cx, Step::Bigger(model));
                    Item::new(model.name(), act).note(filters::ms(ms)).chosen(model == now)
                };
                Model::ALL.into_iter().map(item).collect()
            });
            vec![line("Filter", models.into_any_element())]
        }
        Step::Sharper(now) => strength(now, Step::Sharper),
        Step::ThinnerLines(now) => strength(now, Step::ThinnerLines),
        Step::LessNoise(now) => strength(now, Step::LessNoise),
        Step::SmoothColours(now) => strength(now, Step::SmoothColours),
        Step::Television(now) => strength(now, Step::Television),
        Step::Colours(now) => {
            // People think in "a bit more" and "a bit less", so 1 is shown as 0.
            type Part = (&'static str, fn(&mut Colours) -> &mut f32, (f32, f32));
            let parts: [Part; 4] = [
                ("Brightness", |c| &mut c.brightness, (-50., 50.)),
                ("Contrast", |c| &mut c.contrast, (-50., 50.)),
                ("Strength|colours", |c| &mut c.saturation, (-100., 100.)),
                ("Dark parts", |c| &mut c.gamma, (-50., 50.)),
            ];
            parts
                .into_iter()
                .enumerate()
                .map(|(part, (name, of, ends))| {
                    let mut colours = now;
                    let value = (*of(&mut colours) - 1.) * 100.;
                    let slider =
                        amount(("colour", n * 8 + part), value, ends, 2., "", px(230.), cx, move |new, _, cx| {
                            let mut colours = now;
                            *of(&mut colours) = 1. + new / 100.;
                            change(cx, Step::Colours(colours))
                        });
                    line(name, slider.into_any_element())
                })
                .collect()
        }
    }
}

/// How the picture gets the exact size of the window at the end.
fn last_step(own: &Own, cx: &App) -> Div {
    let (paint, id, now) = (cx.paint().clone(), own.id, own.fit);
    let fits = picker("fit", None, filters::fit_name(now), cx, move |_, _| {
        let notes = [
            (Fit::Lanczos, "Clear and quick"),
            (Fit::Fsr, "For 3D games"),
            (Fit::Smooth, "Soft edges"),
            (Fit::Dots, "Every dot stays a sharp block"),
        ];
        let item = |(fit, note): (Fit, &'static str)| {
            let act = move |_: &mut Window, cx: &mut App| set_own(id, cx, |own| own.fit = fit);
            Item::new(filters::fit_name(fit), act).note(t(note)).chosen(fit == now)
        };
        notes.map(item).into()
    });
    column().border_1().border_color(paint.line).rounded(paint.radius).py(px(11.)).pl(px(16.)).pr(px(17.)).child(
        row()
            .justify_between()
            .gap(px(12.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t("At the end: fit to the window")))
            .child(fits),
    )
}

fn more(id: u64, cx: &mut App) -> Vec<Item> {
    let Some(own) = cx.store().kept.own(id).cloned() else { return Vec::new() };
    let copy = {
        let own = own.clone();
        move |_: &mut Window, cx: &mut App| copy_of(&own, cx)
    };
    let save = {
        let own = own.clone();
        move |_: &mut Window, cx: &mut App| files::save_filter(&own, cx)
    };
    let remove = move |window: &mut Window, cx: &mut App| {
        let kept = &cx.store().kept;
        let usual = filters::name(Picked::default(), kept);
        let text = match kept.users(id) {
            0 => t("No game uses it.").to_owned(),
            _ => tf("It is {}. {} takes its place.", &[&used(kept, id), &usual]),
        };
        let remove = Answer::new(t("Remove"), move |_, cx| {
            keep(cx, |kept| kept.remove_filter(id));
            change(cx, |store, cx| store.go(Page::Filters, cx));
        });
        let answers = vec![Answer::no(t("Cancel")), remove.main()];
        ask(Question { title: tf("Remove {}?", &[&own.name]).into(), text: text.into(), answers }, window, cx)
    };
    vec![
        Item::new(t("Make a copy"), copy).icon(Icon::Cards),
        Item::new(t("Save to a file"), save).icon(Icon::Save),
        Item::line(),
        Item::new(t("Remove"), remove).icon(Icon::Bin).bad(),
    ]
}

impl Render for MakePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Page::Make(id) = cx.store().page else { return div() };
        let Some(own) = cx.store().kept.own(id).cloned() else {
            // It was removed, or another file of options was loaded.
            cx.defer(|cx| change(cx, |store, cx| store.go(Page::Filters, cx)));
            return div();
        };
        if self.shown.replace(id) != Some(id) {
            self.scroll = ScrollHandle::new();
        }
        if !self.name.focus_handle(cx).is_focused(window) {
            self.name.update(cx, |field, cx| field.set(own.name.clone(), cx));
        }
        let game = cx.store().chosen().cloned();
        let what = game.as_ref().and_then(|game| {
            let what = compare::what(game, self.which, window, cx)?;
            // Only what the steps do, without the sharpness of the game.
            Some(What { filter: own.filter(), sharpness: 0., name: own.name.clone().into(), ..what })
        });
        self.compare.update(cx, |compare, cx| compare.show(what, cx));
        let which = game
            .as_ref()
            .and_then(|game| which_picture(game.id, self.which, |me: &mut Self, which| me.which = which, cx));
        let place = self.kinds.clone();
        let full = own.steps.len() >= MOST_STEPS;
        let add = button_with("add-step", Icon::Plus, t("Add a step"), cx)
            .h(px(36.))
            .px(px(14.))
            .text_size(pt(14.))
            .relative()
            .child(self.kinds.mark())
            .on_click(move |_, window, cx| {
                if full {
                    return tell(cx, t("More steps would only cost time."));
                }
                let item = |(step, note): (Step, &'static str)| {
                    let act = move |_: &mut Window, cx: &mut App| {
                        set_own(id, cx, |own| own.steps.push(OwnStep { step, on: true }))
                    };
                    Item::new(filters::step_name(&step), act).note(t(note))
                };
                menu::open(place.get(), kinds().map(item).into(), window, cx)
            });
        let (seen, card) = game.as_ref().map_or((None, None), |game| (game.seen(), game.options.card.as_deref()));
        let ms = filters::time(&own.filter(), seen, cx.store().times.of(card));
        let steps =
            column().children((0..own.steps.len()).map(|n| self.step(&own, n, cx))).child(last_step(&own, cx)).child(
                row()
                    .mt(px(14.))
                    .justify_between()
                    .child(add)
                    .child(quiet(tf("One picture takes about {}.", &[&filters::ms(ms)]), cx)),
            );
        let view = column().child(self.compare.clone()).child(
            row()
                .mt(px(10.))
                .justify_between()
                .gap(px(10.))
                .children(game.as_ref().map(|game| game_picker(game, cx)))
                .children(which),
        );
        let both = if is_narrow(window) {
            column().gap(px(28.)).child(view).child(steps)
        } else {
            div()
                .flex()
                .items_start()
                .gap(px(34.))
                .child(steps.w(relative(0.48)).min_w_0())
                .child(view.w(relative(0.52)).min_w_0())
        };
        let page = div().px(px(36.)).pt(px(22.)).pb(px(40.)).child(self.head(&own, cx)).child(both);
        div().size_full().child(scroll::area("make", &self.scroll, page))
    }
}
