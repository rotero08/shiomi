//! The page of one game: how big it is, its filter, a comparison, and all its options.
use std::path::PathBuf;

use gpui::{
    App, Context, Div, Entity, FontWeight, ObjectFit, ScrollHandle, SharedString, Window, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, relative,
};
use shiomi_look::{
    Icon, Painted, decimal,
    menu::{self, Item},
    parts::{Place, Press, choices, column, icon_button, main_button, pt, row, small_button},
    scroll, t, tf,
};

use crate::{
    ask::{Answer, Question, ask, ask_text},
    compare::{self, Compare},
    engines, filters,
    kept::Game,
    lines::{heading, is_narrow, percent, quiet, title},
    options::OptionsView,
    paths::Which,
    pictures,
    store::{Known, Of, Page, change, keep, set, tell},
};

pub struct GamePage {
    scroll: ScrollHandle,
    compare: Entity<Compare>,
    options: Entity<OptionsView>,
    which: Which,
    more: Place,
    /// The game that was shown last. Another one begins at the top.
    shown: Option<u64>,
}

/// The game's picture in a frame, or a quiet text.
pub fn shot(game: &Game, whole: bool, cx: &mut App) -> Div {
    let (radius, hover, dim) = (cx.paint().radius, cx.paint().selected, cx.paint().dim);
    let frame = div().w_full().aspect_ratio(16. / 9.).rounded(radius).overflow_hidden();
    match pictures::small(game.id, cx) {
        Some(picture) => {
            let fit = if whole { ObjectFit::Contain } else { ObjectFit::Cover };
            frame.bg(gpui::black()).child(img(picture).size_full().object_fit(fit).rounded(radius))
        }
        None => frame.bg(hover).flex().items_center().justify_center().text_color(dim).child(t("No picture yet")),
    }
}

/// The same choice of the two pictures for every page that compares filters.
pub fn which_picture<V: 'static>(
    game: u64,
    now: Which,
    pick: impl Fn(&mut V, Which) + 'static,
    cx: &mut Context<V>,
) -> Option<Div> {
    if !pictures::has_two(game, cx) {
        return None;
    }
    let me = cx.entity();
    Some(choices("which", &[(Which::First, "First"), (Which::Newest, "Newest")], &now, cx, move |which, _, cx| {
        me.update(cx, |me, cx| {
            pick(me, which);
            cx.notify();
        })
    }))
}

impl GamePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            scroll: ScrollHandle::new(),
            compare: cx.new(|_| Compare::new(258.)),
            options: cx.new(|cx| OptionsView::new(Of::New, cx)),
            which: Which::First,
            more: Place::default(),
            shown: None,
        }
    }

    fn head(&self, game: &Game, window: &Window, cx: &mut Context<Self>) -> Div {
        let (id, paint) = (game.id, cx.paint().clone());
        let (running, run) = (engines::is_running(game, cx), engines::get(cx).run(id));
        let on = run.is_some_and(|run| run.on);
        let sized = compare::on_screen(game, window, cx);
        let held = run.is_some_and(|run| run.on && run.held);
        let state = match (game.own, running) {
            _ if held => engines::Why::Covers.text().to_owned(),
            (Some((w, h)), true) => tf("Running · the game’s own picture is {}×{}", &[&w, &h]),
            (Some((w, h)), false) => tf("Not running · the game’s own picture is {}×{}", &[&w, &h]),
            (None, true) => t("Running").to_owned(),
            (None, false) => t("Not played yet").to_owned(),
        };
        let ms = filters::of_game(game, sized.map(|(_, times)| times), cx.store());
        let numbers = [
            (sized.map_or("–".into(), |(_, times)| format!("{}×", decimal(times, 2))), "bigger"),
            (sized.map_or("–".into(), |((w, h), _)| pictures::size(w, h)), "on your screen"),
            (filters::ms(ms).to_string(), "for one picture"),
        ];
        let mut font = paint.font.clone();
        (font.features, font.weight) = (paint.numbers.clone(), FontWeight::SEMIBOLD);
        let numbers = numbers.into_iter().map(|(number, name)| {
            column().child(div().text_size(pt(19.)).font(font.clone()).child(number)).child(quiet(t(name), cx))
        });
        let numbers = row().gap(px(36.)).children(numbers.collect::<Vec<_>>());
        let narrow = is_narrow(window);
        let main = match (running, on) {
            (false, _) => t("Start the game"),
            (true, true) => t("Back to normal"),
            (true, false) => t("Make it big"),
        };
        let main = main_button("main", None, main, cx)
            .min_w(if narrow { px(160.) } else { px(190.) })
            .on_click(move |_, _, cx| if running { engines::toggle_game(id, cx) } else { engines::play(id, cx) });
        let sizes = [(false, "Window"), (true, "Full screen")];
        let size = choices("full", &sizes, &game.options.wish.full_screen, cx, move |full, _, cx| {
            engines::set_full(id, Some(full), cx)
        });
        let place = self.more.clone();
        let more = icon_button("more", Icon::More, t("More"), false, cx).child(self.more.mark()).on_click(
            move |_, window, cx| {
                let items = more(id, cx);
                menu::open(place.get(), items, window, cx)
            },
        );
        let art = if narrow { px(200.) } else { px(300.) };
        // If there is no room for all of them beside each other, the last two go to the next line together.
        let beside = row().gap(px(10.)).child(size.h(px(44.))).child(more);
        row()
            .relative()
            .items_end()
            .gap(if narrow { px(22.) } else { px(34.) })
            .pt(px(78.))
            .mb(px(22.))
            .child(div().w(art).flex_none().shadow_lg().rounded(paint.radius).child(shot(game, true, cx)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(16.))
                    .child(column().child(title(game.name.clone()).truncate()).child(quiet(state, cx)))
                    .child(numbers)
                    .child(row().flex_wrap().gap(px(10.)).child(main).child(beside)),
            )
    }

    /// All filters under each other. A click uses one.
    fn filters(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        let (id, paint) = (game.id, cx.paint().clone());
        let mut numbers = paint.font.clone();
        numbers.features = paint.numbers.clone();
        let line = |line: filters::Line| {
            let (picked, on) = (line.picked, line.picked == game.options.filter);
            let (hover, selected) = (paint.hover, paint.selected);
            let key = SharedString::from(format!("{picked:?}"));
            row()
                .id(key)
                .press(cx)
                .role(gpui::Role::RadioButton)
                .aria_label(line.name.clone())
                .h(px(36.))
                .px(px(12.))
                .gap(px(12.))
                .rounded(paint.radius)
                .text_size(pt(14.))
                .when(on, |s| s.bg(selected))
                .when(!on, |s| s.hover(move |s| s.bg(hover)))
                .child(div().w(px(18.)).flex_none().when(on, |s| s.child(Icon::Check.at(px(18.), paint.ink))))
                .child(div().w(px(132.)).flex_none().truncate().font_weight(FontWeight::SEMIBOLD).child(line.name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(if line.slow { paint.careful } else { paint.dim })
                        .child(line.note),
                )
                .child(
                    div()
                        .flex_none()
                        .font(numbers.clone())
                        .text_color(if on { paint.ink } else { paint.dim })
                        .child(filters::ms(line.ms)),
                )
                .on_click(move |_, _, cx| set(Of::Game(id), cx, |options| options.filter = picked))
        };
        let all = filters::all(cx.store(), &game.options, game.seen());
        let lighter = engines::get(cx).run(id).filter(|run| run.on).and_then(|run| run.lighter.clone());
        let compare_all = small_button("compare-all", t("Compare all"), cx)
            .on_click(move |_, _, cx| change(cx, |store, cx| store.go(Page::Filters, cx)));
        column()
            .child(row().justify_between().min_h(px(37.)).child(heading(t("Filter"))).child(compare_all))
            .child(column().gap(px(1.)).mt(px(8.)).children(all.into_iter().map(line)))
            .children(lighter.map(|why| {
                let text = tf("A lighter filter works right now: {}", &[&why]);
                div().mt(px(8.)).px(px(12.)).text_size(pt(13.)).text_color(paint.careful).child(text)
            }))
    }

    fn comparison(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        let id = game.id;
        let which = which_picture(id, self.which, |me: &mut Self, which| me.which = which, cx);
        let sharp = percent("sharpness", game.options.wish.sharpness, px(230.), cx, move |new, _, cx| {
            set(Of::Game(id), cx, |options| options.wish.sharpness = new)
        });
        column()
            .child(row().justify_between().min_h(px(37.)).child(heading(t("Compare"))).children(which))
            .child(div().mt(px(8.)).child(self.compare.clone()))
            .child(row().mt(px(16.)).justify_between().gap(px(12.)).child(t("Sharpness")).child(sharp))
    }
}

/// The folder where the game lies, as well as we know it.
fn folder_of(game: &Game) -> Option<PathBuf> {
    // Wine shows the files of the computer as its drive Z.
    let program = game.program.as_deref().map(|path| path.replace('\\', "/"));
    let program = program.map(|path| path.strip_prefix("Z:").or(path.strip_prefix("z:")).unwrap_or(&path).to_owned());
    let beside = program.map(PathBuf::from).filter(|path| path.is_absolute());
    let beside = beside.and_then(|path| path.parent().map(PathBuf::from)).filter(|folder| folder.is_dir());
    beside.or_else(|| game.folder.clone().filter(|folder| folder.is_dir()))
}

fn more(id: u64, cx: &mut App) -> Vec<Item> {
    let Some(game) = cx.store().kept.game(id).cloned() else { return Vec::new() };
    let mut items = vec![
        Item::new(t("Rename"), {
            let name = game.name.clone();
            move |window, cx| {
                let act = move |name: String, _: &mut Window, cx: &mut App| {
                    keep(cx, |kept| {
                        if let Some(game) = kept.game_mut(id) {
                            game.name = name;
                        }
                    })
                };
                ask_text(t("Name of the game").into(), name.clone(), "Save", act, window, cx)
            }
        })
        .icon(Icon::Edit),
        Item::new(t("Same options as new games"), move |_, cx| {
            let new = cx.store().kept.new.clone();
            set(Of::Game(id), cx, |options| *options = new);
        })
        .icon(Icon::Undo),
    ];
    if cx.store().kept.games.len() > 1 {
        let copy = Item::new(t("Copy the options of another game"), move |window, cx| copy_options(id, window, cx));
        items.insert(1, copy.icon(Icon::Cards));
    }
    if let Some(folder) = folder_of(&game) {
        let open = move |_: &mut Window, cx: &mut App| cx.open_with_system(&folder);
        items.push(Item::new(t("Open its folder"), open).icon(Icon::Folder));
    }
    let remove = move |window: &mut Window, cx: &mut App| {
        let name = cx.store().kept.game(id).map(|game| game.name.clone()).unwrap_or_default();
        let remove = Answer::new(t("Remove"), move |_, cx| {
            engines::forget(id, cx);
            change(cx, |store, cx| store.go(Page::Games, cx));
        });
        let question = Question {
            title: tf("Remove {}?", &[&name]).into(),
            text: t("Only its options are deleted. The game itself stays.").into(),
            answers: vec![Answer::no(t("Cancel")), remove.main()],
        };
        ask(question, window, cx)
    };
    items.extend([Item::line(), Item::new(t("Remove from the list"), remove).icon(Icon::Bin).bad()]);
    items
}

fn copy_options(id: u64, window: &mut Window, cx: &mut App) {
    let kept = &cx.store().kept;
    let name = kept.game(id).map(|game| game.name.clone()).unwrap_or_default();
    let answers = kept.order().into_iter().filter(|game| game.id != id).map(|game| {
        let (from, options) = (game.name.clone(), game.options.clone());
        let copy = move |_: &mut Window, cx: &mut App| {
            let options = options.clone();
            set(Of::Game(id), cx, move |mine| *mine = options);
            tell(cx, tf("Now it has the options of {}.", &[&from]));
        };
        Answer::new(game.name.clone(), copy).note(filters::name(game.options.filter, kept)).icon(Icon::Covers)
    });
    let answers: Vec<Answer> = answers.chain([Answer::no(t("Cancel"))]).collect();
    let question = Question {
        title: t("Copy the options of another game").into(),
        text: tf("They replace the ones of {}.", &[&name]).into(),
        answers,
    };
    ask(question, window, cx);
}

impl Render for GamePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Page::Game(id) = cx.store().page else { return div() };
        let Some(game) = cx.store().kept.game(id).cloned() else { return div() };
        if self.shown.replace(id) != Some(id) {
            (self.scroll, self.which) = (ScrollHandle::new(), Which::First);
        }
        let what = compare::what(&game, self.which, window, cx);
        self.compare.update(cx, |compare, cx| compare.show(what, cx));
        self.options.update(cx, |options, _| options.show(Of::Game(id)));
        let (paint, narrow) = (cx.paint().clone(), is_narrow(window));
        // Its own picture fades out behind the head of the page.
        let art = pictures::own(id, Which::First, cx).map(|shown| {
            // The name stands over it, so a picture that is as bright as the letters is drawn weaker.
            let strength = if paint.light { 0.2 + 0.3 * shown.light } else { 0.75 - 0.47 * shown.light };
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(262.))
                .overflow_hidden()
                .child(img(shown.image.clone()).size_full().object_fit(ObjectFit::Cover).opacity(strength))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(paint.base.opacity(0.), 0.3),
                    linear_color_stop(paint.base, 1.),
                )))
        });
        let (filters, comparison) = (self.filters(&game, cx), self.comparison(&game, cx));
        let two = if narrow {
            column().gap(px(28.)).child(filters).child(comparison)
        } else {
            div()
                .flex()
                .items_start()
                .gap(px(44.))
                .child(filters.w(relative(1.4 / 2.4)).flex_shrink_1().min_w_0())
                .child(comparison.w(relative(1. / 2.4)).flex_shrink_1().min_w_0())
        };
        let page = div()
            .relative()
            .px(px(36.))
            .pb(px(40.))
            .children(art)
            .child(self.head(&game, window, cx))
            .child(two.relative())
            .child(div().relative().mt(px(22.)).child(self.options.clone()));
        div().size_full().child(scroll::area("game-page", &self.scroll, page))
    }
}
