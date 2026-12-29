//! What helps to find a fault, in one text. Nothing about the person or their games is in it.
use gpui::App;
use shiomi_look::t;

use crate::{
    settings_page::{times, write_clipboard},
    store::{Known, tell},
    system::about,
};

/// So many of the newest lines of the log.
const LINES: usize = 60;

/// Paths with the person's name in them are nobody's business.
fn without_home(text: &str, home: &str) -> String {
    if home.len() < 2 { text.to_owned() } else { text.replace(home, "~") }
}

pub fn copy(cx: &mut App) {
    let measured = times(cx);
    let log = std::fs::read_to_string(cx.store().paths.log()).unwrap_or_default();
    let work = cx.background_executor().spawn(async move {
        let lines: Vec<&str> = log.lines().rev().take(LINES).collect();
        let log: Vec<&str> = lines.into_iter().rev().collect();
        let text = format!(
            "Shiomi {}\n{}\n\nTime for one picture\n{measured}\n\nLog\n{}\n",
            env!("CARGO_PKG_VERSION"),
            about::text(),
            log.join("\n"),
        );
        without_home(&text, &std::env::home_dir().unwrap_or_default().to_string_lossy())
    });
    cx.spawn(async move |cx| {
        let text = work.await;
        cx.update(|cx| {
            write_clipboard(text, cx);
            tell(cx, t("The report is in the clipboard. You can paste it anywhere."));
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_the_person_is_taken_out() {
        assert_eq!(without_home("read /home/me/x and /home/me", "/home/me"), "read ~/x and ~");
        assert_eq!(without_home("a/b", "/"), "a/b");
    }
}
