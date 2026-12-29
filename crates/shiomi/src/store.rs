//! What the app knows right now: the games with their options, the settings, and where in the app the person is.
use std::{collections::HashSet, path::PathBuf, rc::Rc, time::Duration};

use anyhow::Result;
use gpui::{App, AppContext, Context, Entity, Global, SharedString, Task, WindowAppearance};
use shiomi_look::{Paint, known, say, t};

use crate::{
    kept::{Game, Kept, Options, Own, Theme},
    measure::Times,
    options,
    paths::Paths,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Games,
    Game(u64),
    Filters,
    /// A filter of the person, open to change it.
    Make(u64),
    New,
    Settings,
}

/// Whose options are changed: one game's, or those that every new game starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Game(u64),
    New,
}

pub struct Store {
    pub kept: Kept,
    pub paths: Rc<Paths>,
    pub page: Page,
    /// The game whose picture the pages about filters show.
    pub chosen: Option<u64>,
    /// The groups of options that are open.
    pub unfolded: HashSet<&'static str>,
    /// How fast every filter is on this computer.
    pub times: Times,
    pub measuring: bool,
    /// A short text at the bottom of the window.
    pub said: Option<(SharedString, bool)>,
    _said: Task<()>,
    _save: Task<()>,
}

struct Handle(Entity<Store>);
impl Global for Handle {}

/// `cx.store()` wherever something is drawn or done.
pub trait Known {
    fn store(&self) -> &Store;
    fn store_entity(&self) -> Entity<Store>;
}

impl Known for App {
    fn store(&self) -> &Store {
        self.global::<Handle>().0.read(self)
    }
    fn store_entity(&self) -> Entity<Store> {
        self.global::<Handle>().0.clone()
    }
}

pub fn change<R>(cx: &mut App, act: impl FnOnce(&mut Store, &mut Context<Store>) -> R) -> R {
    cx.store_entity().update(cx, act)
}

/// Changes something that is kept, and everything that depends on it.
pub fn keep(cx: &mut App, act: impl FnOnce(&mut Kept)) {
    change(cx, |store, cx| store.keep(cx, act))
}

/// Shows a short text at the bottom of the window.
pub fn tell(cx: &mut App, text: impl Into<SharedString>) {
    let text = text.into();
    change(cx, |store, cx| store.say(text, false, cx))
}

/// The same for something that went wrong.
pub fn tell_bad(cx: &mut App, text: impl Into<SharedString>) {
    let text = text.into();
    log::warn!("told: {text}");
    change(cx, |store, cx| store.say(text, true, cx))
}

/// What went wrong, in the language of the person as far as our table knows it.
pub fn why(e: &anyhow::Error) -> String {
    known(&format!("{e:#}"))
}

impl Store {
    pub fn start(paths: Rc<Paths>, cx: &mut App) -> Entity<Self> {
        let file = paths.kept();
        let mut damaged = false;
        let kept = Kept::read(&file).unwrap_or_else(|e| {
            damaged = file.exists();
            if damaged {
                // The person may still want to repair it, so it is not simply written over.
                log::error!("{e:#}");
                let _ = std::fs::copy(&file, file.with_extension("damaged.json"));
            }
            Kept::default()
        });
        say::set_language(kept.settings.language);
        let times = Times::read(&paths.times());
        let page = kept.order().first().map_or(Page::Games, |game| Page::Game(game.id));
        let store = cx.new(|_| Self {
            chosen: kept.order().first().map(|game| game.id),
            kept,
            paths,
            page,
            // On the page for new games everything is open, because there is nothing else on it.
            unfolded: options::GROUPS.iter().map(|group| group.on_new).collect(),
            times,
            measuring: false,
            said: None,
            _said: Task::ready(()),
            _save: Task::ready(()),
        });
        cx.set_global(Handle(store.clone()));
        if damaged {
            tell_bad(
                cx,
                t("The file with your options was damaged, so Shiomi started with new ones. The old file is kept."),
            );
        }
        store
    }

    pub fn keep(&mut self, cx: &mut Context<Self>, act: impl FnOnce(&mut Kept)) {
        let before = self.kept.clone();
        act(&mut self.kept);
        if self.kept == before {
            return;
        }
        let kept = std::mem::take(&mut self.kept);
        self.kept = kept.checked();
        say::set_language(self.kept.settings.language);
        self.save_soon(cx);
        cx.notify();
    }

    /// Not at every step of a slider, but a moment after the last one.
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        self._save = cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = me.update(cx, |me, cx| me.save_now(cx));
        });
    }

    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        self._save = Task::ready(());
        if let Err(e) = self.kept.write(&self.paths.kept()) {
            log::error!("{e:#}");
            self.say(t("The options could not be saved.").into(), true, cx);
        }
    }

    pub fn say(&mut self, text: SharedString, bad: bool, cx: &mut Context<Self>) {
        // Whoever needs longer to read a longer text gets more time.
        let long = Duration::from_millis(2500 + 45 * text.chars().count() as u64);
        self.said = Some((text, bad));
        self._said = cx.spawn(async move |me, cx| {
            cx.background_executor().timer(long).await;
            let _ = me.update(cx, |me, cx| {
                me.said = None;
                cx.notify();
            });
        });
        cx.notify();
    }

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if let Page::Game(id) = page {
            self.chosen = Some(id);
        }
        self.page = page;
        cx.notify();
    }

    /// The game that the pages about filters use.
    pub fn chosen(&self) -> Option<&Game> {
        let picked = self.chosen.and_then(|id| self.kept.game(id));
        picked.or_else(|| self.kept.order().first().copied())
    }

    pub fn options(&self, of: Of) -> Options {
        match of {
            Of::New => self.kept.new.clone(),
            Of::Game(id) => self.kept.game(id).map(|game| game.options.clone()).unwrap_or_default(),
        }
    }

    pub fn fold(&mut self, group: &'static str, cx: &mut Context<Self>) {
        if !self.unfolded.remove(group) {
            self.unfolded.insert(group);
        }
        cx.notify();
    }

    pub fn unfold(&mut self, group: &'static str, cx: &mut Context<Self>) {
        self.unfolded.insert(group);
        cx.notify();
    }

    /// Where the pictures go that the person takes.
    pub fn folder(&self) -> PathBuf {
        self.kept.settings.folder.clone().unwrap_or_else(|| self.paths.taken())
    }
}

/// Changes the options of a game, or those for new ones.
pub fn set(of: Of, cx: &mut App, act: impl FnOnce(&mut Options)) {
    keep(cx, |kept| match of {
        Of::New => act(&mut kept.new),
        Of::Game(id) => {
            if let Some(game) = kept.game_mut(id) {
                act(&mut game.options)
            }
        }
    })
}

/// Changes a filter of the person.
pub fn set_own(id: u64, cx: &mut App, act: impl FnOnce(&mut Own)) {
    keep(cx, |kept| {
        if let Some(own) = kept.filters.iter_mut().find(|own| own.id == id) {
            act(own)
        }
    })
}

/// Takes a new filter in and opens it.
pub fn add_filter(mut own: Own, cx: &mut App) {
    keep(cx, |kept| {
        own.id = kept.new_id();
        kept.filters.push(own);
    });
    change(cx, |store, cx| {
        if let Some(id) = store.kept.filters.last().map(|own| own.id) {
            store.go(Page::Make(id), cx)
        }
    });
}

/// Everything from another file takes the place of what is there now.
pub fn load(file: &std::path::Path, cx: &mut App) -> Result<()> {
    let kept = Kept::read(file)?;
    keep(cx, |now| *now = kept);
    change(cx, |store, cx| store.go(Page::Games, cx));
    Ok(())
}

/// Light or dark, as the person chose it or as the desktop is.
pub fn paint(cx: &mut App) {
    let light = match cx.store().kept.settings.theme {
        Theme::Dark => false,
        Theme::Light => true,
        Theme::Desktop => matches!(cx.window_appearance(), WindowAppearance::Light | WindowAppearance::VibrantLight),
    };
    if cx.global::<Paint>().light != light {
        cx.set_global(Paint::new(light));
        cx.refresh_windows();
    }
}
