//! All games, and adding one.
use std::path::{Path, PathBuf};

use gpui::{App, Context, FontWeight, PathPromptOptions, Role, ScrollHandle, Window, div, prelude::*, px};
use shiocore::{OpenWindow, programs::file_name};
use shiomi_look::{
    Icon, Painted, decimal,
    parts::{Press, button_with, choices, column, pt, ring_outside, row, small_button, tip},
    scroll, t, tf,
};

use crate::{
    ask::{Answer, Question, ask},
    compare, engines, filters,
    game_page::shot,
    kept::Game,
    keys,
    lines::{quiet, title},
    main_window,
    store::{Known, Page, change, keep, tell_bad, why},
    system::launch,
};

pub struct GamesPage {
    scroll: ScrollHandle,
}

/// The button for people without a key. It counts down while the person clicks on the game.
pub fn count_button(cx: &App) -> gpui::Stateful<gpui::Div> {
    let (count, wait) = (engines::get(cx).count, cx.store().kept.settings.wait);
    let text = match count {
        Some(left) => tf("{}… click on your game", &[&left]),
        None => tf("Big in {} seconds", &[&wait]),
    };
    small_button("count", text, cx)
        .tooltip(tip(t("Press it, then click on your game")))
        .on_click(|_, _, cx| engines::count_down(cx))
}

/// Asks which game is meant: one whose window is open, or a file.
pub fn add(window: &mut Window, cx: &mut App) {
    engines::look_again(cx);
    let open = engines::get(cx).open.clone();
    let new = open.into_iter().filter(|window| cx.store().kept.find(window).is_none());
    let one = |window: OpenWindow| {
        let name = if window.title.trim().is_empty() { window.class.clone() } else { window.title.clone() };
        let program = window.program.as_deref().map(file_name).unwrap_or(&window.class).to_owned();
        let take = move |_: &mut Window, cx: &mut App| {
            let id = engines::game_of(&window, cx);
            change(cx, |store, cx| store.go(Page::Game(id), cx));
        };
        Answer::new(name, take).note(program).icon(Icon::Screen)
    };
    let mut answers: Vec<Answer> = new.map(one).collect();
    let none = answers.is_empty();
    let file = Answer::new(t("Choose the file of the game"), |_, cx| choose_file(cx));
    answers.push(file.note(t("When it does not run now")).icon(Icon::Folder));
    answers.push(Answer::no(t("Cancel")));
    let text = if none { "No other window is open that can be made big." } else { "Which window is your game?" };
    ask(Question { title: t("Add a game").into(), text: t(text).into(), answers }, window, cx);
}

fn choose_file(cx: &mut App) {
    let prompt = Some(t("Add this game").into());
    let chosen = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt });
    cx.spawn(async move |cx| {
        let chosen = chosen.await;
        cx.update(|cx| match chosen {
            Ok(Ok(Some(paths))) => {
                if let Some(file) = paths.into_iter().next() {
                    add_file(file, cx)
                }
            }
            Ok(Err(e)) => tell_bad(cx, tf("No window for choosing files: {}", &[&why(&e)])),
            // The person changed their mind.
            _ => {}
        });
    })
    .detach();
}

fn add_file(file: PathBuf, cx: &mut App) {
    let name = file.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut id = 0;
    keep(cx, |kept| {
        id = kept.new_id();
        kept.games.push(Game {
            id,
            name,
            // Without links, because the engine tells it like that too.
            program: Some(file.canonicalize().unwrap_or_else(|_| file.clone()).to_string_lossy().into_owned()),
            command: launch::command_for(&file),
            folder: file.parent().map(Path::to_owned),
            options: kept.new.clone(),
            played: engines::now(),
            ..Game::default()
        });
    });
    change(cx, |store, cx| store.go(Page::Game(id), cx));
    main_window::to_front(cx);
}

/// What stands under a game's picture.
fn about(game: &Game, window: &Window, cx: &App) -> String {
    let normal = engines::is_running(game, cx) && !engines::get(cx).run(game.id).is_some_and(|run| run.on);
    let Some((_, times)) = compare::on_screen(game, window, cx) else { return t("Not played yet").into() };
    let filter = filters::name(game.options.filter, &cx.store().kept);
    let size = if normal { t("Normal size").into() } else { format!("{}×", decimal(times, 2)) };
    format!("{size}, {filter}")
}

pub fn running_dot(cx: &App) -> gpui::Stateful<gpui::Div> {
    div().id("running").size(px(8.)).rounded_full().bg(cx.paint().good).flex_none().tooltip(tip(t("Running")))
}

impl GamesPage {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self { scroll: ScrollHandle::new() }
    }
}

impl Render for GamesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = cx.paint().clone();
        let games: Vec<Game> = cx.store().kept.order().into_iter().cloned().collect();
        let by_name = cx.store().kept.settings.by_name;
        let order = choices("order", &[(false, "Last played"), (true, "By name")], &by_name, cx, |by_name, _, cx| {
            keep(cx, |kept| kept.settings.by_name = by_name)
        });
        let add_button = button_with("add", Icon::Plus, t("Add a game"), cx)
            .h(px(36.))
            .px(px(14.))
            .text_size(pt(14.))
            .on_click(|_, window, cx| add(window, cx));
        let head = row()
            .items_start()
            .justify_between()
            .gap(px(12.))
            .mb(px(18.))
            .child(
                column()
                    .flex_1()
                    .min_w(px(150.))
                    .child(title(t("Games")))
                    .child(quiet(t("Every game that you make big once is remembered here."), cx)),
            )
            .child(row().flex_none().gap(px(10.)).child(count_button(cx)).child(add_button));
        // As many as fit, never narrower than a picture that one can still recognise.
        let room = f32::from(window.viewport_size().width) - crate::shell::menu_width(window) - 72.;
        let across = (((room + 14.) / (270. + 14.)).floor() as u16).max(1);
        let empty = games.is_empty();
        let mut cards = Vec::new();
        for game in games {
            let (id, running) = (game.id, engines::is_running(&game, cx));
            let text = about(&game, window, cx);
            let ring = ring_outside(cx.paint());
            let name = row()
                .gap(px(8.))
                .text_size(pt(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w_0().truncate().child(game.name.clone()))
                .when(running, |s| s.child(running_dot(cx)));
            let card = column()
                .id(("game", id as usize))
                .press(cx)
                .focus_visible(ring)
                .role(Role::Button)
                .aria_label(game.name.clone())
                .rounded(paint.radius)
                .min_w_0()
                .child(shot(&game, false, cx).shadow_md().mb(px(9.)))
                .child(name)
                .child(quiet(text, cx).truncate())
                .hover(|s| s.opacity(0.88))
                .on_click(move |_, _, cx| change(cx, |store, cx| store.go(Page::Game(id), cx)));
            cards.push(card);
        }
        let key = cx.store().kept.settings.keys.big.clone();
        let hint = if key.is_empty() {
            t("Start a game as always. Then press the button above and click on the game: it gets big and stands here.")
                .to_owned()
        } else {
            tf(
                "Start a game as always and press {} in it. It gets big, and from then on it stands here.",
                &[&keys::written(&key)],
            )
        };
        let page = div()
            .px(px(36.))
            .pt(px(28.))
            .pb(px(40.))
            .child(head)
            .when(!empty, |s| s.child(row().mb(px(14.)).child(order.flex_none())))
            .when(empty, |s| s.child(div().mt(px(30.)).max_w(px(520.)).text_color(paint.dim).child(hint)))
            .child(div().grid().grid_cols(across).gap_x(px(14.)).gap_y(px(22.)).children(cards));
        div().size_full().child(scroll::area("games", &self.scroll, page))
    }
}
