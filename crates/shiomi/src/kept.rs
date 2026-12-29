//! Everything that Shiomi remembers: the games with their options, own filters, and the settings. It is one file of
//! plain JSON, so people can save it, send it and read it. A file from somebody else is untrusted: `checked` brings
//! every number back into sensible limits.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use shiocore::{
    Colours, Edges, Filter, Fit, Model, OpenWindow, Step, WindowSize, Wish,
    programs::{file_name, is_same, is_shared},
};
use shiomi_look::Language;

/// Counts up when old files have to be read in another way.
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// Files from before there was a number have 0.
    #[serde(default)]
    version: u32,
    /// The file was from an older version, and what only that one wrote may need a second look.
    #[serde(skip)]
    pub was_old: bool,
    pub settings: Settings,
    /// What a game starts with that was never big before.
    pub new: Options,
    pub filters: Vec<Own>,
    pub games: Vec<Game>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            version: VERSION,
            was_old: false,
            settings: Settings::default(),
            new: Options::default(),
            filters: Vec::new(),
            games: Vec::new(),
        }
    }
}

/// Everything that can be chosen for one game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub filter: Picked,
    /// The rest of what the engine has to know. Its own `on` and `filter` do not count.
    pub wish: Wish,
    pub bar_full: Bar,
    pub bar_window: Bar,
    /// Pictures a second in the corner.
    pub numbers: bool,
    pub start: Start,
    pub screen: OwnScreen,
    /// The graphics card that makes the picture bigger. None: the one of the desktop.
    pub card: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            filter: Picked::default(),
            // A window shows at once what Shiomi does, and its bar has a button for the whole screen.
            wish: Wish { full_screen: false, ..Wish::default() },
            bar_full: Bar::default(),
            bar_window: Bar::default(),
            numbers: false,
            start: Start::default(),
            screen: OwnScreen::default(),
            card: None,
        }
    }
}

/// Which filter a game uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picked {
    /// Nobody chose one. It is the engine's usual filter, or a lighter one while the picture is hardly made bigger.
    #[default]
    Auto,
    Model(Model),
    Fit(Fit),
    /// The number of a filter that the person built.
    Own(u64),
}

/// When the bar over the game is seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bar {
    Always,
    /// Only while the pointer is at the upper edge.
    #[default]
    Edge,
    Never,
}

/// What happens when the game opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    #[default]
    Normal,
    Full,
    Window,
}

/// Where a game runs that is started from Shiomi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnScreen {
    /// On the desktop, as always.
    #[default]
    Desktop,
    /// On a small screen of its own. The engine finds out how big that should be.
    Found,
    Size(u32, u32),
}

/// A filter that the person built.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub id: u64,
    pub name: String,
    pub steps: Vec<OwnStep>,
    pub fit: Fit,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnStep {
    pub step: Step,
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Game {
    pub id: u64,
    pub name: String,
    /// How its window is found again.
    pub class: String,
    pub program: Option<String>,
    /// What starts it, as one would type it.
    pub command: String,
    /// The folder where it has to be started.
    pub folder: Option<PathBuf>,
    pub options: Options,
    /// How big its own picture is.
    pub own: Option<(i32, i32)>,
    /// How many times bigger it was the last time as a window of the usual size.
    pub times: Option<f64>,
    /// Seconds since 1970.
    pub played: u64,
    /// The best size of its own small screen.
    pub screen: Option<(u32, u32)>,
    /// It turns its view while a button is held. The engine found that out.
    pub turns: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub keys: Keys,
    /// Seconds until the window in front gets big, for the button without a key.
    pub wait: u8,
    /// No messages from other programs while a game is big.
    pub quiet: bool,
    /// The screen does not turn off while a game is big.
    pub awake: bool,
    /// None: a folder in the person's own one for pictures.
    pub folder: Option<PathBuf>,
    pub picture_name: String,
    /// Pictures as they are seen, otherwise the game's own ones.
    pub seen: bool,
    pub language: Language,
    pub theme: Theme,
    /// Stays in the panel when the window is closed.
    pub panel: bool,
    pub by_name: bool,
    /// New versions come by themselves. Only on Windows; on Linux that is the work of the system.
    pub update: bool,
    /// How wide and high the main window was, and whether it was maximised.
    pub window: Option<(f32, f32, bool)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keys: Keys::default(),
            wait: 3,
            quiet: true,
            awake: true,
            folder: None,
            picture_name: "{game} {date} {time}".into(),
            seen: true,
            language: Language::default(),
            theme: Theme::Dark,
            panel: true,
            by_name: false,
            update: true,
            window: None,
        }
    }
}

/// Keys that work everywhere, written like "Super+U". Empty: none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub big: String,
    pub full: String,
    pub bar: String,
    pub picture: String,
}

impl Default for Keys {
    fn default() -> Self {
        crate::system::keys::usual()
    }
}

impl Keys {
    pub fn none() -> Self {
        Self { big: String::new(), full: String::new(), bar: String::new(), picture: String::new() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Desktop,
}

/// No honest file is bigger.
const BIGGEST: u64 = 16 << 20;

/// Where exactly the fault is helps nobody who only plays, so that goes into the log.
fn understood<T: serde::de::DeserializeOwned>(text: &[u8], or_else: &'static str) -> Result<T> {
    serde_json::from_slice(text).map_err(|e| {
        log::warn!("{or_else}: {e}");
        anyhow::anyhow!(or_else)
    })
}

impl Kept {
    pub fn read(file: &Path) -> Result<Self> {
        let size = std::fs::metadata(file).with_context(|| file.display().to_string())?.len();
        anyhow::ensure!(size < BIGGEST, "the file is too big");
        let text = std::fs::read(file).with_context(|| file.display().to_string())?;
        Ok(understood::<Self>(&text, "the file is damaged")?.checked())
    }

    /// First beside the old file, so that a full disk or a power cut never leaves half a file.
    pub fn write(&self, file: &Path) -> Result<()> {
        let new = file.with_extension("new");
        std::fs::write(&new, serde_json::to_vec_pretty(self)?).with_context(|| new.display().to_string())?;
        std::fs::rename(&new, file).with_context(|| file.display().to_string())
    }

    pub fn checked(mut self) -> Self {
        if self.version < 1 {
            // The whole screen was the usual way until then, and hardly anybody chose it.
            self.new.wish.full_screen = false;
        }
        (self.was_old, self.version) = (self.version < VERSION, VERSION);
        for own in &mut self.filters {
            own.checked();
        }
        let filters = self.filters.clone();
        self.new.checked(&filters);
        for game in &mut self.games {
            game.options.checked(&filters);
            game.own = game.own.filter(|(w, h)| (1..=16384).contains(w) && (1..=16384).contains(h));
            game.times = game.times.filter(|times| (0.05..=50.0).contains(times));
            game.screen = game.screen.filter(|(w, h)| (320..=7680).contains(w) && (240..=4320).contains(h));
        }
        self.settings.wait = self.settings.wait.clamp(1, 30);
        let fits = |(w, h, _): &(f32, f32, bool)| (400.0..=16384.0).contains(w) && (300.0..=16384.0).contains(h);
        self.settings.window = self.settings.window.filter(fits);
        self
    }

    /// Never 0, so that 0 can mean "none".
    pub fn new_id(&self) -> u64 {
        self.games.iter().map(|game| game.id).chain(self.filters.iter().map(|own| own.id)).max().unwrap_or(0) + 1
    }

    pub fn game(&self, id: u64) -> Option<&Game> {
        self.games.iter().find(|game| game.id == id)
    }
    pub fn game_mut(&mut self, id: u64) -> Option<&mut Game> {
        self.games.iter_mut().find(|game| game.id == id)
    }
    pub fn own(&self, id: u64) -> Option<&Own> {
        self.filters.iter().find(|own| own.id == id)
    }

    /// The game that this window belongs to. Of two that fit equally well it is the older one.
    pub fn find(&self, window: &OpenWindow) -> Option<&Game> {
        let all = self.games.iter().rev().map(|game| (game.fits(window), game));
        all.max_by_key(|(fits, _)| *fits).filter(|(fits, _)| *fits != Fits::Not).map(|(_, game)| game)
    }

    /// The steps of a filter. One that is gone becomes the usual one.
    pub fn filter(&self, picked: Picked) -> Filter {
        match picked {
            Picked::Auto => Filter::default(),
            Picked::Model(model) => Filter::model(model),
            Picked::Fit(fit) => Filter::fit(fit),
            Picked::Own(id) => self.own(id).map(Own::filter).unwrap_or_default(),
        }
    }

    /// What the engine has to do for these options.
    pub fn wish(&self, options: &Options, on: bool) -> Wish {
        Wish { on, filter: self.filter(options.filter), ..options.wish.clone() }
    }

    /// The games in the order of the list.
    pub fn order(&self) -> Vec<&Game> {
        let mut all: Vec<&Game> = self.games.iter().collect();
        if self.settings.by_name {
            all.sort_by_key(|game| game.name.to_lowercase());
        } else {
            all.sort_by_key(|game| std::cmp::Reverse(game.played));
        }
        all
    }

    /// Takes a filter of the person away. The games that used it get the usual one.
    pub fn remove_filter(&mut self, id: u64) {
        self.filters.retain(|own| own.id != id);
        let all = self.games.iter_mut().map(|game| &mut game.options).chain([&mut self.new]);
        for options in all.filter(|options| options.filter == Picked::Own(id)) {
            options.filter = Picked::default();
        }
    }

    pub fn users(&self, id: u64) -> usize {
        self.games.iter().filter(|game| game.options.filter == Picked::Own(id)).count()
    }
}

impl Options {
    fn checked(&mut self, filters: &[Own]) {
        let wish = &mut self.wish;
        wish.sharpness = part(wish.sharpness);
        wish.window = match wish.window {
            WindowSize::Times(times) => {
                WindowSize::Times(if times.is_finite() { times.clamp(0.25, 16.0) } else { 1.0 })
            }
            WindowSize::Wide(wide) => WindowSize::Wide(wide.clamp(64, 16384)),
            WindowSize::Auto => WindowSize::Auto,
        };
        let Edges { left, top, right, bottom } = &mut wish.cut;
        [left, top, right, bottom].into_iter().for_each(|dots| *dots = (*dots).min(MOST_CUT));
        wish.most = wish.most.filter(|most| *most > 0).map(|most| most.clamp(5, 1000));
        wish.pointer.hide_after = wish.pointer.hide_after.filter(|s| s.is_finite() && *s > 0.0).map(|s| s.min(600.0));
        // It becomes a setting of the graphics driver.
        let plain =
            |card: &String| card.len() < 64 && card.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        self.card = self.card.take().filter(plain);
        // The file may come from a computer with another system.
        self.screen = if shiocore::OWN_SCREEN { self.screen } else { OwnScreen::Desktop };
        if let Picked::Own(id) = self.filter
            && !filters.iter().any(|own| own.id == id)
        {
            self.filter = Picked::default();
        }
    }
}

/// More would leave nothing of a small picture.
pub const MOST_CUT: u32 = 400;

/// A strength between 0 and 1.
fn part(number: f32) -> f32 {
    if number.is_finite() { number.clamp(0.0, 1.0) } else { 0.0 }
}

/// How well a window fits a game, from bad to good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fits {
    Not,
    /// Only by the class of the window.
    Class,
    /// The game's file is not there any more, but this one has the same name.
    Moved,
    File,
}

impl Game {
    /// Windows of a Steam game have a class of their own. Other games share one, and many even the name of their file.
    pub fn fits(&self, window: &OpenWindow) -> Fits {
        // One that was added by its file has never shown a window yet, so nobody knows its class.
        if !self.class.is_empty() && self.class != window.class {
            return Fits::Not;
        }
        match (&self.program, &window.program) {
            (Some(mine), Some(its)) if is_same(mine, its) => Fits::File,
            (Some(mine), Some(its)) if same_name(mine, its) && !Path::new(mine).exists() => Fits::Moved,
            _ if self.class.is_empty() => Fits::Not,
            (Some(mine), Some(_)) if is_shared(&self.class, mine) => Fits::Not,
            _ => Fits::Class,
        }
    }

    /// The size of its own picture without the edges that are cut off.
    pub fn seen(&self) -> Option<(i32, i32)> {
        let (w, h) = self.own?;
        let cut =
            shiocore::sizes::cut(shiocore::Rect::new(0, 0, w, h), &Wish { on: true, ..self.options.wish.clone() });
        Some((cut.w, cut.h))
    }
}

fn same_name(one: &str, other: &str) -> bool {
    file_name(one).to_lowercase() == file_name(other).to_lowercase()
}

impl Own {
    pub fn filter(&self) -> Filter {
        let steps = self.steps.iter().filter(|own| own.on).map(|own| own.step).collect();
        Filter { steps, ..Filter::fit(self.fit) }
    }

    fn checked(&mut self) {
        self.steps.truncate(MOST_STEPS);
        for own in &mut self.steps {
            own.step = match own.step {
                Step::Bigger(model) => Step::Bigger(model),
                Step::Sharper(s) => Step::Sharper(part(s)),
                Step::ThinnerLines(s) => Step::ThinnerLines(part(s)),
                Step::LessNoise(s) => Step::LessNoise(part(s)),
                Step::SmoothColours(s) => Step::SmoothColours(part(s)),
                Step::Television(s) => Step::Television(part(s)),
                Step::Colours(c) => {
                    let near = |n: f32| if n.is_finite() { n.clamp(0.0, 4.0) } else { 1.0 };
                    Step::Colours(Colours {
                        brightness: near(c.brightness),
                        contrast: near(c.contrast),
                        saturation: near(c.saturation),
                        gamma: near(c.gamma).max(0.1),
                    })
                }
            };
        }
    }

    /// From a file that somebody sent.
    pub fn read(file: &Path) -> Result<Self> {
        let size = std::fs::metadata(file).with_context(|| file.display().to_string())?.len();
        anyhow::ensure!(size < BIGGEST, "the file is too big");
        let mut own: Self = understood(&std::fs::read(file)?, "this is no filter of Shiomi")?;
        own.checked();
        Ok(own)
    }
}

/// More steps would only cost time.
pub const MOST_STEPS: usize = 12;

#[cfg(test)]
mod tests {
    use super::*;

    fn window(class: &str, program: Option<&str>) -> OpenWindow {
        OpenWindow { class: class.into(), program: program.map(Into::into), ..OpenWindow::default() }
    }

    #[test]
    fn a_game_is_found_by_its_window() {
        let game = |id, class: &str, program: Option<&str>| {
            let (class, program) = (class.into(), program.map(Into::into));
            Game { id, class, program, ..Game::default() }
        };
        let here = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let games = vec![
            game(1, "steam_app_0", Some("Z:\\gone\\A.exe")),
            game(2, "steam_app_333600", Some("/x/starter.exe")),
            game(3, "steam_app_0", Some(&here)),
            game(4, "old", None),
            game(5, "", Some("/new/old.exe")),
        ];
        let kept = Kept { games, ..Kept::default() };
        let found = |class, program| kept.find(&window(class, program)).map(|game| game.id);
        assert_eq!(found("steam_app_0", Some("D:\\a.EXE")), Some(1), "it was moved to another folder");
        assert_eq!(found("steam_app_0", Some("Z:\\vn\\b.exe")), None);
        assert_eq!(found("steam_app_0", Some(&here)), Some(3));
        let twin = format!("/other/{}", file_name(&here));
        assert_eq!(found("steam_app_0", Some(&twin)), None, "another game of the same maker");
        assert_eq!(found("steam_app_333600", Some("/x/y.exe")), Some(2), "Steam gives every game its own class");
        assert_eq!(found("firefox", None), None);
        assert_eq!(found("old", Some("/new/OLD.exe")), Some(5), "the file says more than the class");
        assert_eq!(found("old", Some("/z.exe")), Some(4));
    }

    #[test]
    fn a_file_from_somebody_else_is_made_safe() {
        let text = r#"{"unknown":1,"settings":{"wait":0},"new":{"filter":{"own":7},"wish":{"sharpness":99,"window":{"times":9999},
            "cut":{"left":90000},"most":0,"pointer":{"hide_after":-3}}},
            "filters":[{"id":3,"steps":[{"step":{"sharper":-4},"on":true},{"step":{"colours":{"gamma":0}},"on":false}]}],
            "games":[{"id":5,"own":[0,-1],"options":{"filter":{"own":3}}}]}"#;
        let kept = serde_json::from_str::<Kept>(text).unwrap().checked();
        assert_eq!(kept.settings.wait, 1);
        assert_eq!(kept.new.filter, Picked::Auto, "a filter that is not there");
        let wish = &kept.new.wish;
        assert_eq!((wish.sharpness, wish.window, wish.cut.left), (1.0, WindowSize::Times(16.0), MOST_CUT));
        assert_eq!((wish.most, wish.pointer.hide_after), (None, None));
        assert_eq!(kept.filters[0].filter().steps, [Step::Sharper(0.0)], "a step that is off does nothing");
        assert_eq!(kept.games[0].options.filter, Picked::Own(3));
        assert_eq!(kept.games[0].own, None);
    }

    #[test]
    fn a_window_is_the_usual_way_from_now_on() {
        assert!(!Options::default().wish.full_screen);
        let read = |text: &str| serde_json::from_str::<Kept>(text).unwrap().checked();
        let old =
            read(r#"{"new":{"wish":{"full_screen":true}},"games":[{"id":1,"options":{"wish":{"full_screen":true}}}]}"#);
        assert!(old.was_old && !old.new.wish.full_screen);
        assert!(old.games[0].options.wish.full_screen, "every game stays as it was");
        let chosen = read(r#"{"version":1,"new":{"wish":{"full_screen":true}}}"#);
        assert!(!chosen.was_old && chosen.new.wish.full_screen, "somebody chose it after that");
    }

    #[test]
    fn all_of_it_survives_the_way_through_a_file() {
        let own = Own {
            id: 1,
            name: "Mine".into(),
            steps: vec![OwnStep { step: Step::Television(0.5), on: true }],
            fit: Fit::Dots,
        };
        let options = Options {
            filter: Picked::Own(1),
            screen: if shiocore::OWN_SCREEN { OwnScreen::Size(1280, 720) } else { OwnScreen::Desktop },
            start: Start::Full,
            ..Options::default()
        };
        let game = Game { id: 2, name: "雪".into(), options: options.clone(), times: Some(1.5), ..Game::default() };
        let kept = Kept { filters: vec![own], new: options, games: vec![game], ..Kept::default() };
        let file = std::env::temp_dir().join(format!("shiomi-test-{}.json", std::process::id()));
        kept.write(&file).unwrap();
        let again = Kept::read(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(again.unwrap(), kept);
    }

    #[test]
    fn only_a_filter_that_nobody_chose_may_get_lighter() {
        let kept = Kept { filters: vec![Own { id: 9, ..Own::default() }], ..Kept::default() };
        let auto = |picked| kept.filter(picked).auto;
        assert!(auto(Picked::Auto) && kept.wish(&kept.new, true).filter.auto, "a new game starts with it");
        assert!(![Picked::Model(Model::Cunny4x24), Picked::Fit(Fit::Fsr), Picked::Own(9)].map(auto).contains(&true));
        let text = serde_json::to_string(&Picked::Auto).unwrap();
        assert_eq!((text.as_str(), serde_json::from_str::<Picked>(&text).unwrap()), ("\"auto\"", Picked::Auto));
    }

    #[test]
    fn a_removed_filter_leaves_no_trace() {
        let game = |id, filter| Game { id, options: Options { filter, ..Options::default() }, ..Game::default() };
        let mut kept = Kept { filters: vec![Own { id: 9, ..Own::default() }], ..Kept::default() };
        kept.games = vec![game(1, Picked::Own(9)), game(2, Picked::Fit(Fit::Fsr))];
        assert_eq!((kept.users(9), kept.new_id()), (1, 10));
        kept.remove_filter(9);
        assert_eq!((kept.users(9), kept.games[0].options.filter), (0, Picked::Auto));
        assert_eq!(kept.games[1].options.filter, Picked::Fit(Fit::Fsr));
    }
}
