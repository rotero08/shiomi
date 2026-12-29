//! Files that the person saves and loads: filters, and all options together.
use std::path::{Path, PathBuf};

use gpui::{App, PathPromptOptions, SharedString};
use shiomi_look::{t, tf};

use crate::{
    kept::Own,
    paths,
    store::{self, Known, add_filter, tell, tell_bad, why},
};

/// Asks for one file, or one folder, and does something with it.
pub fn choose(folder: bool, prompt: &'static str, cx: &mut App, act: impl FnOnce(PathBuf, &mut App) + 'static) {
    let prompt = Some(SharedString::from(t(prompt)));
    let chosen =
        cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt });
    cx.spawn(async move |cx| {
        let chosen = chosen.await;
        cx.update(|cx| match chosen {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    act(path, cx)
                }
            }
            Ok(Err(e)) => tell_bad(cx, tf("No window for choosing files: {}", &[&why(&e)])),
            // The person changed their mind.
            _ => {}
        });
    })
    .detach();
}

/// Asks where to save something, and saves it there.
fn save_as(name: String, text: Vec<u8>, cx: &mut App) {
    let home = std::env::home_dir().unwrap_or_default();
    let chosen = cx.prompt_for_new_path(&home, Some(&name));
    cx.spawn(async move |cx| {
        let chosen = chosen.await;
        cx.update(|cx| match chosen {
            Ok(Ok(Some(path))) => match write(&path, &text) {
                Ok(()) => tell(cx, tf("Saved: {}", &[&path.file_name().unwrap_or_default().to_string_lossy()])),
                Err(e) => tell_bad(cx, tf("It could not be saved: {}", &[&e])),
            },
            Ok(Err(e)) => tell_bad(cx, tf("No window for choosing files: {}", &[&why(&e)])),
            _ => {}
        });
    })
    .detach();
}

fn write(path: &Path, text: &[u8]) -> std::io::Result<()> {
    // The window for choosing files has asked already whether an old file may go.
    std::fs::write(path, text)
}

pub fn save_filter(own: &Own, cx: &mut App) {
    // Its number only means something in this list.
    let own = Own { id: 0, ..own.clone() };
    if let Ok(text) = serde_json::to_vec_pretty(&own) {
        save_as(format!("{}.shiomi-filter.json", paths::file_name(&own.name)), text, cx)
    }
}

pub fn load_filter(cx: &mut App) {
    choose(false, "Load this filter", cx, |path, cx| match Own::read(&path) {
        Ok(own) => add_filter(own, cx),
        Err(e) => tell_bad(cx, tf("This file could not be read: {}", &[&why(&e)])),
    })
}

pub fn save_options(cx: &mut App) {
    if let Ok(text) = serde_json::to_vec_pretty(&cx.store().kept) {
        save_as("shiomi.json".into(), text, cx)
    }
}

pub fn load_options(cx: &mut App) {
    choose(false, "Load these options", cx, |path, cx| match store::load(&path, cx) {
        Ok(()) => tell(cx, t("All options come from this file now.")),
        Err(e) => tell_bad(cx, tf("This file could not be read: {}", &[&why(&e)])),
    })
}
