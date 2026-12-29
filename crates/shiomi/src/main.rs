//! Shiomi: makes the games that you play bigger and sharper. It waits in the background, and a key makes the game in
//! front big. The work itself is done by ShioCore.
// Otherwise Windows opens a black window for our text.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod ask;
mod bar;
mod compare;
mod engines;
mod files;
mod filters;
mod filters_page;
mod game_page;
mod games_page;
mod icon;
mod kept;
mod keys;
mod lines;
mod logfile;
mod main_window;
mod make_page;
mod measure;
mod new_page;
mod options;
mod paths;
mod pictures;
mod report;
mod settings_page;
mod shell;
mod single;
mod steam;
mod store;
#[cfg_attr(unix, path = "linux/mod.rs")]
#[cfg_attr(windows, path = "windows/mod.rs")]
mod system;
mod tray;

use std::{fs::File, process::ExitCode, rc::Rc};

use anyhow::Result;
use gpui::{App, QuitMode};
use shiomi_look::tf;

use crate::{
    single::{HELP, Wanted},
    store::{Known, Store},
    system::{ends, places},
};

/// Our name on the desktop: for the window, the icon, the keys and messages.
const ID: &str = "io.github.shiorin.Shiomi";

fn main() -> ExitCode {
    let word = std::env::args().nth(1);
    if matches!(word.as_deref(), Some("--help" | "-h")) {
        system::print(&format!("{HELP}{}", system::MORE_HELP));
        return ExitCode::SUCCESS;
    }
    #[cfg(unix)]
    if word.as_deref() == Some(system::steam::WORD) {
        let words: Vec<_> = std::env::args_os().skip(2).collect();
        return ended(system::steam::become_game(&words));
    }
    let Some(wanted) = Wanted::of(word.as_deref()) else {
        system::print(&format!("{HELP}{}", system::MORE_HELP));
        return ExitCode::FAILURE;
    };
    ended(run(wanted))
}

fn ended(how: Result<()>) -> ExitCode {
    match how {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            system::could_not_start(&tf("Shiomi could not start: {}", &[&format!("{e:#}")]));
            ExitCode::FAILURE
        }
    }
}

fn run(wanted: Wanted) -> Result<()> {
    #[cfg(unix)]
    system::take_name();
    let paths = places::ours()?;
    paths.create()?;
    #[cfg(unix)]
    let turn = None;
    #[cfg(windows)]
    let turn = system::my_turn(&paths.run);
    if single::hand_over(&paths.socket(), wanted) {
        return Ok(());
    }
    #[cfg(windows)]
    system::all_there()?;
    logfile::start(&paths.log());
    log::info!("Shiomi {}", env!("CARGO_PKG_VERSION"));
    #[cfg(windows)]
    if system::update::takes_over(&paths) {
        return Ok(());
    }
    let app = gpui_platform::application();
    #[cfg(unix)]
    let app = app.with_windowing(system::windows());
    app.with_assets(shiomi_look::Files)
        // It goes on without a window, so that the keys still work.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| begin(paths, wanted, turn, cx));
    Ok(())
}

/// `turn` ends as soon as a later start can talk to this one.
fn begin(paths: paths::Paths, wanted: Wanted, turn: Option<File>, cx: &mut App) {
    shiomi_look::start(false, cx);
    cx.set_app_identity(ID, "Shiomi");
    let socket = paths.socket();
    Store::start(Rc::new(paths), cx);
    store::paint(cx);
    pictures::begin(cx);
    engines::begin(cx);
    bar::begin(cx);
    keys::begin(cx);
    if let Err(e) = system::desktop::follow_folder() {
        log::warn!("the desktop may not find Shiomi the next time: {e:#}");
    }
    tray::begin(cx);
    main_window::begin(cx);
    shell::keys(cx);
    if let Err(e) = single::listen(&socket, cx) {
        log::warn!("a second start will not find this one: {e:#}");
    }
    drop(turn);
    if let Err(e) = end_when_asked(cx) {
        log::warn!("the desktop can't end Shiomi in order: {e:#}");
    }
    #[cfg(windows)]
    system::update::begin(cx);
    wanted.act(cx);
    measure::once(cx);
}

/// The desktop ends its programs when the person logs out. Without this the last change would be lost, and the picture
/// over a game would stay for a while.
fn end_when_asked(cx: &mut App) -> Result<()> {
    let (tell, hear) = async_channel::bounded(1);
    ends::hear(tell)?;
    cx.spawn(async move |cx| {
        if hear.recv().await.is_ok() {
            cx.update(end);
        }
    })
    .detach();
    Ok(())
}

/// Everything ends in order. The games go on.
fn end(cx: &mut App) {
    keys::end(cx);
    tray::end(cx);
    engines::stop_all(cx);
    let store = cx.store_entity();
    store.update(cx, |store, cx| store.save_now(cx));
    let _ = std::fs::remove_file(cx.store().paths.socket());
    log::info!("the end");
    cx.quit();
}
