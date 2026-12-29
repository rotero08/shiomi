//! The window: the menu on the left, the page beside it, and what lies on top of both.
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, MouseButton, NavigationDirection,
    ObjectFit, Role, ScrollHandle, Stateful, Window, actions, div, img, prelude::*, px,
};
use shiomi_look::{
    Icon, Painted,
    menu::{self, Menus},
    parts::{Press, column, icon_button, pt, row, tip, watch_pointer},
    scroll, t, tf,
};

use crate::{
    ask::{self, Ask},
    engines,
    filters_page::FiltersPage,
    game_page::GamePage,
    games_page::{self, GamesPage, running_dot},
    kept::Game,
    lines::notice,
    main_window,
    make_page::MakePage,
    new_page::NewPage,
    pictures,
    settings_page::SettingsPage,
    store::{self, Known, Page, change},
    system::desktop,
};

/// How wide the menu is, and how wide with only its icons.
const MENU: f32 = 232.;
const SLIM: f32 = 60.;

/// In a small window the pages need the room more than the menu.
fn is_slim(window: &Window) -> bool {
    window.viewport_size().width < px(1000.)
}

pub fn menu_width(window: &Window) -> f32 {
    if is_slim(window) { SLIM } else { MENU }
}

actions!(shiomi, [FocusNext, FocusBefore, Leave, Back]);

pub fn keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusBefore, None),
        KeyBinding::new("escape", Leave, None),
        KeyBinding::new("alt-left", Back, None),
    ]);
}

pub struct Shell {
    focus: FocusHandle,
    menus: Entity<Menus>,
    ask: Entity<Ask>,
    list: ScrollHandle,
    games: Entity<GamesPage>,
    game: Entity<GamePage>,
    filters: Entity<FiltersPage>,
    make: Entity<MakePage>,
    new: Entity<NewPage>,
    settings: Entity<SettingsPage>,
    /// Is the title bar light now? None: nobody knows.
    title: Option<bool>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&cx.store_entity(), |_, _, cx| {
            cx.defer(store::paint);
            cx.notify();
        })
        .detach();
        cx.observe(&engines::entity(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&pictures::entity(cx), |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |_, window, cx| main_window::remember(window, cx)).detach();
        cx.observe_window_appearance(window, |me, _, cx| {
            me.title = None;
            cx.notify();
            cx.defer(store::paint);
        })
        .detach();
        cx.observe_window_activation(window, |me, window, cx| {
            if window.is_window_active() {
                // Games may have been opened or closed meanwhile.
                cx.defer(engines::look_again);
            } else {
                me.settings.update(cx, |page, cx| page.stop_hearing(cx));
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            menus: Menus::start(window, cx),
            ask: Ask::start(cx),
            list: ScrollHandle::new(),
            games: cx.new(GamesPage::new),
            game: cx.new(GamePage::new),
            filters: cx.new(FiltersPage::new),
            make: cx.new(MakePage::new),
            new: cx.new(NewPage::new),
            settings: cx.new(SettingsPage::new),
            title: None,
        }
    }

    fn page(&self, cx: &App) -> AnyElement {
        match cx.store().page {
            Page::Games => self.games.clone().into_any_element(),
            Page::Game(_) => self.game.clone().into_any_element(),
            Page::Filters => self.filters.clone().into_any_element(),
            Page::Make(_) => self.make.clone().into_any_element(),
            Page::New => self.new.clone().into_any_element(),
            Page::Settings => self.settings.clone().into_any_element(),
        }
    }

    /// Escape closes what is open, and then goes one step back.
    fn leave(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        if !menu::close(window, cx) && !ask::cancel(window, cx) {
            back(cx)
        }
    }

    fn menu(&self, window: &Window, cx: &mut App) -> impl IntoElement + use<> {
        let (paint, slim) = (cx.paint().clone(), is_slim(window));
        let page = cx.store().page;
        let pages = [
            (Page::Games, Icon::Covers, "Games"),
            (Page::Filters, Icon::Eye, "Filters"),
            (Page::New, Icon::Page, "New games"),
            (Page::Settings, Icon::Customise, "Settings"),
        ];
        let pages = pages.map(|(to, icon, name)| {
            let on = page == to || (to == Page::Filters && matches!(page, Page::Make(_)));
            entry(name, on, cx)
                .role(Role::Button)
                .aria_label(t(name))
                .when(slim, |s| s.tooltip(tip(t(name))))
                .h(px(40.))
                .px(px(12.))
                .gap(px(12.))
                .text_size(pt(14.5))
                .child(icon.at(px(20.), if on { paint.ink } else { paint.dim }))
                .children((!slim).then(|| t(name)))
                .on_click(move |_, _, cx| go(to, cx))
        });
        let games: Vec<Game> = cx.store().kept.order().into_iter().cloned().collect();
        let one = |game: Game, cx: &mut App| one_game(&game, page == Page::Game(game.id), slim, cx);
        let games: Vec<_> = games.into_iter().map(|game| one(game, cx)).collect();
        let add = icon_button("add-game", Icon::Plus, t("Add a game"), false, cx)
            .size(px(32.))
            .on_click(|_, window, cx| games_page::add(window, cx));
        let heading = row()
            .h(px(32.))
            .mt(px(18.))
            .mb(px(4.))
            .flex_none()
            .text_size(pt(14.))
            .text_color(paint.dim)
            .when(slim, |s| s.justify_center())
            .when(!slim, |s| s.pl(px(12.)).pr(px(4.)).justify_between().child(t("My games")))
            .child(add);
        let key = cx.store().kept.settings.keys.big.clone();
        let footer = (!key.is_empty() && !slim).then(|| {
            div()
                .flex_none()
                .mt(px(8.))
                .pt(px(12.))
                .pb(px(4.))
                .px(px(12.))
                .border_t_1()
                .border_color(paint.line)
                .text_size(pt(13.))
                .text_color(paint.dim)
                .child(tf("{} makes the game in front big.", &[&crate::keys::written(&key)]))
        });
        column()
            .w(px(menu_width(window)))
            .h_full()
            .flex_none()
            .bg(paint.pane)
            .px(px(8.))
            .py(px(10.))
            .child(column().flex_none().gap(px(1.)).children(pages))
            .child(heading)
            .child(div().flex_1().min_h_0().child(scroll::area(
                "my-games",
                &self.list,
                column().gap(px(1.)).children(games),
            )))
            .children(footer)
    }
}

fn go(page: Page, cx: &mut App) {
    change(cx, |store, cx| store.go(page, cx))
}

fn back(cx: &mut App) {
    match cx.store().page {
        Page::Make(_) => go(Page::Filters, cx),
        Page::Game(_) => go(Page::Games, cx),
        _ => {}
    }
}

/// One line of the menu.
fn entry(id: impl Into<gpui::ElementId>, on: bool, cx: &App) -> Stateful<gpui::Div> {
    let paint = cx.paint();
    let (hover, selected) = (paint.hover, paint.selected);
    row()
        .id(id)
        .press(cx)
        .flex_none()
        .rounded(paint.radius)
        .when(on, |s| s.bg(selected).font_weight(FontWeight::SEMIBOLD))
        .when(!on, |s| s.hover(move |s| s.bg(hover)))
}

fn one_game(game: &Game, on: bool, slim: bool, cx: &mut App) -> Stateful<gpui::Div> {
    let (id, paint) = (game.id, cx.paint().clone());
    let frame = div().size(px(30.)).flex_none().rounded(px(4.)).overflow_hidden();
    let icon = pictures::icon(game, cx);
    // Without an icon a piece of its picture.
    let picture = if icon.is_none() { pictures::small(id, cx) } else { None };
    let picture = match picture {
        _ if icon.is_some() => frame.children(icon.map(|icon| img(icon).size_full().object_fit(ObjectFit::Contain))),
        Some(picture) => frame.child(img(picture).size_full().object_fit(ObjectFit::Cover).rounded(px(4.))),
        // Its first letter, as long as there is no picture.
        None => frame
            .bg(paint.selected)
            .flex()
            .items_center()
            .justify_center()
            .text_color(paint.dim)
            .child(game.name.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default()),
    };
    let running = engines::is_running(game, cx);
    let line = entry(("my-game", id as usize), on, cx).role(Role::Button).aria_label(game.name.clone()).h(px(42.));
    let line = if slim {
        let dot = running.then(|| div().absolute().right(px(5.)).bottom(px(5.)).child(running_dot(cx)));
        line.relative().justify_center().tooltip(tip(game.name.clone())).child(picture).children(dot)
    } else {
        line.px(px(8.))
            .gap(px(10.))
            .text_size(pt(14.))
            .child(picture)
            .child(div().flex_1().min_w_0().truncate().child(game.name.clone()))
            .when(running, |s| s.child(running_dot(cx)))
    };
    line.on_click(move |_, _, cx| go(Page::Game(id), cx))
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = cx.paint().clone();
        window.set_rem_size(paint.rem);
        if self.title.replace(paint.light) != Some(paint.light) {
            desktop::colour_title(window, &paint);
        }
        pictures::tidy(window, cx);
        div()
            .id("shiomi")
            .track_focus(&self.focus)
            .key_context("Shiomi")
            .on_action(cx.listener(Self::leave))
            .on_action(cx.listener(|_, _: &Back, _, cx| back(cx)))
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusBefore, window, cx| window.focus_prev(cx)))
            // The side button of the mouse goes back, as in a browser.
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|_, _, _, cx| back(cx)))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(paint.base)
            .text_color(paint.ink)
            .font(paint.font.clone())
            .text_size(pt(15.))
            .line_height(gpui::relative(1.45))
            .child(
                div()
                    .flex()
                    .size_full()
                    .child(self.menu(window, cx))
                    .child(div().flex_1().min_w_0().h_full().child(self.page(cx))),
            )
            .children(notice(cx).map(|notice| {
                div().absolute().bottom(px(22.)).left_0().right_0().flex().justify_center().child(notice)
            }))
            .child(self.ask.clone())
            .child(self.menus.clone())
            .child(watch_pointer())
    }
}
