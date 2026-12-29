//! Everything that does not belong to one game.
use gpui::{
    App, ClipboardItem, Context, Div, Entity, Focusable, ScrollHandle, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use shiocore::Card;
use shiomi_look::{
    Language, Painted,
    field::{Field, FieldEvent, text_box},
    menu::{Item, picker},
    parts::{choices, column, pt, row, setting, small_button},
    scroll, t, tf,
};

use crate::{
    ask::{Answer, Question, ask},
    files, filters,
    games_page::count_button,
    kept::{Settings, Theme},
    keys::{self, Action},
    lines::{heading, title, wide_line},
    measure, report,
    store::{Known, keep, tell_bad, why},
    system::{LICENCES, STAYS, desktop, keys::taken_by},
    tray,
};

pub struct SettingsPage {
    scroll: ScrollHandle,
    picture_name: Entity<Field>,
    /// Which key the person is choosing now.
    hears: Option<Action>,
    /// Why the last keys were no good.
    wrong: Option<SharedString>,
    _listen: Option<Subscription>,
}

fn put(cx: &mut App, act: impl FnOnce(&mut Settings)) {
    keep(cx, |kept| act(&mut kept.settings))
}

impl SettingsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let picture_name = cx.new(|cx| Field::new("{game} {date} {time}", cx));
        cx.subscribe(&picture_name, |_, field, event, cx| {
            if let FieldEvent::Changed = event {
                let typed = field.read(cx).text().trim().to_owned();
                let usual = Settings::default().picture_name;
                put(cx, |settings| settings.picture_name = if typed.is_empty() { usual } else { typed });
            }
        })
        .detach();
        Self { scroll: ScrollHandle::new(), picture_name, hears: None, wrong: None, _listen: None }
    }

    /// From now on the next keys are the new ones for this action. None: not any more.
    pub fn hear(&mut self, action: Option<Action>, cx: &mut Context<Self>) {
        (self.hears, self.wrong) = (action, None);
        keys::pause(action.is_some(), cx);
        self._listen = action.map(|_| {
            let me = cx.weak_entity();
            cx.intercept_keystrokes(move |event, _, cx| {
                // Nothing else in the window may react to them.
                cx.stop_propagation();
                let pressed = event.keystroke.clone();
                let _ = me.update(cx, |me, cx| me.heard(&pressed, cx));
            })
        });
        cx.notify();
    }

    /// The person went to another window without choosing a key.
    pub fn stop_hearing(&mut self, cx: &mut Context<Self>) {
        if self.hears.is_some() {
            self.hear(None, cx)
        }
    }

    fn heard(&mut self, pressed: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(action) = self.hears.filter(|_| !keys::is_unfinished(pressed)) else { return };
        let bare = !pressed.modifiers.modified();
        match pressed.key.as_str() {
            "escape" if bare => return self.hear(None, cx),
            "backspace" if bare => {
                put(cx, |settings| action.of_mut(&mut settings.keys).clear());
                return self.hear(None, cx);
            }
            _ => {}
        }
        let text = match keys::read(pressed) {
            Ok(text) => text,
            Err(why) => {
                self.wrong = Some(t(why).into());
                return cx.notify();
            }
        };
        let own = &cx.store().kept.settings.keys;
        if let Some(other) = Action::ALL.into_iter().find(|other| *other != action && *other.of(own) == text) {
            self.wrong = Some(tf("{} is used for “{}” already.", &[&keys::written(&text), &t(other.name())]).into());
            return cx.notify();
        }
        let question = cx.background_executor().spawn({
            let text = text.clone();
            async move { taken_by(&text) }
        });
        cx.spawn(async move |me, cx| {
            let by = question.await;
            let _ = me.update(cx, |me, cx| match by {
                _ if me.hears != Some(action) => {}
                Some(by) => {
                    me.wrong = Some(tf("{} is used already: {}.", &[&keys::written(&text), &by]).into());
                    cx.notify();
                }
                None => {
                    put(cx, |settings| *action.of_mut(&mut settings.keys) = text);
                    me.hear(None, cx);
                }
            });
        })
        .detach();
    }

    fn key(&self, action: Action, cx: &mut Context<Self>) -> Div {
        let paint = cx.paint().clone();
        let (now, hears) = (action.of(&cx.store().kept.settings.keys).clone(), self.hears == Some(action));
        let cap = |text: String| {
            div()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(4.))
                .bg(paint.hover)
                .text_size(pt(12.5))
                .child(SharedString::from(text))
        };
        let shown = if hears {
            row().text_color(paint.dim).child(t("Press the new keys… Backspace: no key"))
        } else if now.is_empty() {
            row().text_color(paint.dim).child(t("No key"))
        } else {
            row().gap(px(6.)).children(keys::parts(&now).into_iter().map(cap))
        };
        let change = small_button(action.id(), t(if hears { "Cancel" } else { "Change" }), cx)
            .on_click(cx.listener(move |me, _, _, cx| me.hear((!hears).then_some(action), cx)));
        let wrong = self.wrong.clone().filter(|_| hears);
        column()
            .child(wide_line(action.name(), "", row().gap(px(16.)).child(shown).child(change), cx))
            .children(wrong.map(|why| div().text_size(pt(13.)).text_color(paint.careful).child(why)))
    }

    fn keys(&self, cx: &mut Context<Self>) -> Div {
        let lines: Vec<Div> = Action::ALL.into_iter().map(|action| self.key(action, cx)).collect();
        let (careful, dim) = (cx.paint().careful, cx.paint().dim);
        let hint = keys::hint(cx)
            .map(|(text, bad)| div().text_size(pt(14.)).text_color(if bad { careful } else { dim }).child(text));
        let wait = cx.store().kept.settings.wait;
        let waits = choices("wait", &[(3u8, "3 s"), (5, "5 s"), (10, "10 s")], &wait, cx, |wait, _, cx| {
            put(cx, |settings| settings.wait = wait)
        });
        let without = row().gap(px(10.)).child(waits).child(count_button(cx));
        part(t("Keys"), true, cx).children(hint).children(lines).child(wide_line(
            "Without a key",
            "Press it, then click on your game.",
            without,
            cx,
        ))
    }

    fn pictures(&self, settings: &Settings, cx: &App) -> Div {
        let folder = cx.store().folder();
        let home = std::env::home_dir().unwrap_or_default();
        let short = folder.strip_prefix(&home).map_or(folder.as_path(), |path| path).display().to_string();
        let change = small_button("folder", t("Change"), cx).on_click(|_, _, cx| {
            files::choose(true, "Save pictures here", cx, |path, cx| {
                put(cx, |settings| settings.folder = Some(path));
            })
        });
        let open = small_button("open-folder", t("Open"), cx).on_click(|_, _, cx| {
            let folder = cx.store().folder();
            match std::fs::create_dir_all(&folder) {
                Ok(()) => cx.open_with_system(&folder),
                Err(e) => tell_bad(cx, tf("The folder can't be opened: {}", &[&e])),
            }
        });
        let short = div().max_w(px(260.)).truncate().text_size(pt(14.)).text_color(cx.paint().dim).child(short);
        let folder = row().gap(px(10.)).child(short).child(change).child(open);
        let name = text_box(&self.picture_name, cx).h(px(36.)).w(px(290.));
        let kinds = [(true, "As you see it"), (false, "The game’s own picture|saved")];
        let kind = choices("seen", &kinds, &settings.seen, cx, |seen, _, cx| put(cx, |settings| settings.seen = seen));
        part(t("Pictures you take"), false, cx)
            .child(wide_line("Folder", "Every game gets its own folder in it.", folder, cx))
            .child(wide_line("Name", "You can use {game}, {window}, {date}, {time} and {number}.", name, cx))
            .child(wide_line("What is saved", "", kind, cx))
    }
}

/// A part of the page with its heading.
fn part(name: &'static str, first: bool, cx: &App) -> Div {
    column()
        .gap(px(14.))
        .when(!first, |s| s.border_t_1().border_color(cx.paint().line).mt(px(30.)).pt(px(24.)))
        .child(heading(name))
}

fn tick(id: &'static str, text: &'static str, on: bool, cx: &App, act: fn(&mut Settings)) -> gpui::Stateful<Div> {
    setting(id, t(text), on, cx).text_size(pt(15.)).min_h(px(36.)).on_click(move |_, _, cx| put(cx, act))
}

fn this_app(settings: &Settings, cx: &App) -> Div {
    let language = settings.language;
    let languages = picker("language", None, language.name(), cx, move |_, _| {
        let item = |new: Language| {
            let act = move |_: &mut Window, cx: &mut App| put(cx, |settings| settings.language = new);
            Item::new(new.name(), act).chosen(new == language)
        };
        Language::ALL.map(item).into()
    });
    let themes = [(Theme::Dark, "Dark"), (Theme::Light, "Light"), (Theme::Desktop, "Like the desktop")];
    let theme =
        choices("theme", &themes, &settings.theme, cx, |theme, _, cx| put(cx, |settings| settings.theme = theme));
    let at_login = desktop::starts_at_login(&cx.store().paths);
    let login = setting("login", t("Start with the computer"), at_login, cx)
        .text_size(pt(15.))
        .min_h(px(36.))
        .on_click(move |_, _, cx| {
            if let Err(e) = desktop::start_at_login(&cx.store().paths, !at_login) {
                tell_bad(cx, tf("That did not work: {}", &[&why(&e)]));
            }
            cx.refresh_windows();
        });
    let stay = tick("panel", STAYS, settings.panel, cx, |settings| settings.panel = !settings.panel);
    let nowhere = (settings.panel && !tray::is_there(cx)).then(|| {
        div().text_size(pt(13.)).text_color(cx.paint().dim).child(t(
            "This desktop does not show small icons now, so Shiomi ends when you close its window. On GNOME the extension “AppIndicator” shows them.",
        ))
    });
    #[cfg(unix)]
    let update: Option<Div> = None;
    #[cfg(windows)]
    let update = crate::system::update::is_ours_to_do().then(|| updates(settings.update, cx));
    part(t("This app"), false, cx)
        .child(wide_line("Language", "", languages, cx))
        .child(wide_line("Colours", "", theme, cx))
        .child(login)
        .child(stay)
        .children(nowhere)
        .children(update)
}

#[cfg(windows)]
fn updates(on: bool, cx: &App) -> Div {
    use crate::system::update;
    let switch =
        setting("update", t("Update by itself"), on, cx).text_size(pt(15.)).min_h(px(36.)).on_click(move |_, _, cx| {
            put(cx, |settings| settings.update = !on);
            update::changed(!on, cx);
        });
    let line = update::line(cx).map(|text| div().text_size(pt(13.)).text_color(cx.paint().dim).child(text));
    column().child(switch).children(line)
}

fn all_options(cx: &App) -> Div {
    let save = small_button("save-all", t("Save"), cx).on_click(|_, _, cx| files::save_options(cx));
    let load = small_button("load-all", t("Load"), cx).on_click(|_, window, cx| {
        let load = Answer::new(t("Choose the file"), |_, cx| files::load_options(cx)).main();
        let text = t("Your games, filters and settings are replaced by those in the file.").into();
        let answers = vec![Answer::no(t("Cancel")), load];
        ask(Question { title: t("Load all options?").into(), text, answers }, window, cx)
    });
    let open = small_button("config", t("Open the folder"), cx).on_click(|_, _, cx| {
        let folder = cx.store().paths.config.clone();
        cx.open_with_system(&folder)
    });
    let buttons = row().gap(px(10.)).child(save).child(load).child(open);
    part(t("All options in one file"), false, cx).child(wide_line("Games, filters and settings", "", buttons, cx))
}

fn help(cx: &App) -> Div {
    let measuring = cx.store().measuring;
    let measure = small_button("measure", t(if measuring { "Measuring…" } else { "Measure" }), cx).on_click(
        move |_, window, cx| {
            if !measuring {
                measure::ask_for(window, cx)
            }
        },
    );
    let log = small_button("log", t("Show the log file"), cx).on_click(|_, _, cx| {
        let file = cx.store().paths.log();
        cx.open_with_system(&file)
    });
    let copy = small_button("report", t("Copy a report"), cx).on_click(|_, _, cx| report::copy(cx));
    let licences = small_button("licences", t("Licences"), cx).on_click(|_, window, cx| {
        let answers = vec![Answer::no(t("Close"))];
        ask(Question { title: t("Licences").into(), text: t(LICENCES).into(), answers }, window, cx)
    });
    part(t("Help"), false, cx)
        .child(wide_line("Measure all filters", "Shows how fast each filter is on this computer.", measure, cx))
        .child(wide_line(
            "Something does not work",
            "The report has no names of your games in it.",
            row().gap(px(10.)).child(log).child(copy),
            cx,
        ))
        .child(
            row()
                .justify_between()
                .min_h(px(36.))
                .child(tf("Version {}, GPL-3.0", &[&env!("CARGO_PKG_VERSION")]))
                .child(licences),
        )
}

/// What the measuring said, in one text.
pub fn times(cx: &App) -> String {
    let store = cx.store();
    let of_card = |card: &Card| {
        let line = |(picked, _): &(crate::kept::Picked, &str)| {
            let ms = filters::time(&store.kept.filter(*picked), None, store.times.of(Some(&card.id)));
            format!("{}: {}", filters::name(*picked, &store.kept), filters::ms(ms))
        };
        [card.name.clone()].into_iter().chain(filters::READY.iter().map(line)).collect::<Vec<_>>().join("\n")
    };
    store.times.cards().map(of_card).collect::<Vec<_>>().join("\n\n")
}

pub fn write_clipboard(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.store().kept.settings.clone();
        if !self.picture_name.focus_handle(cx).is_focused(window) {
            self.picture_name.update(cx, |field, cx| field.set(settings.picture_name.clone(), cx));
        }
        let quiet = desktop::can_be_quiet().then(|| {
            tick("quiet", "No messages from other programs", settings.quiet, cx, |settings| {
                settings.quiet = !settings.quiet
            })
        });
        let awake = tick("awake", "The screen does not turn off", settings.awake, cx, |settings| {
            settings.awake = !settings.awake
        });
        let page = div().px(px(36.)).pt(px(28.)).pb(px(40.)).child(
            column()
                .max_w(px(820.))
                .child(title(t("Settings")).mb(px(20.)))
                .child(self.keys(cx))
                .child(part(t("While a game is big"), false, cx).children(quiet).child(awake))
                .child(self.pictures(&settings, cx))
                .child(this_app(&settings, cx))
                .child(all_options(cx))
                .child(help(cx)),
        );
        div().size_full().child(scroll::area("settings", &self.scroll, page))
    }
}
