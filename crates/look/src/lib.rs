//! Colours, letters, icons and the small parts of Shiomi's windows. Taken from Shiorin, so that both look alike.

pub mod field;
pub mod icon;
pub mod menu;
pub mod parts;
pub mod say;
pub mod scroll;
mod system;
pub mod theme;

use std::borrow::Cow;

use gpui::{App, AssetSource, SharedString};

pub use icon::Icon;
pub use say::{Language, decimal, known, set_language, t, tf};
pub use theme::{Paint, Painted};

/// The files inside the program: only icons.
pub struct Files;

impl AssetSource for Files {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(icon::file(path).map(Cow::Borrowed))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Everything a window needs before it opens.
pub fn start(light: bool, cx: &mut App) {
    let letters: [&[u8]; 3] = [
        include_bytes!("../fonts/Sora-400.ttf"),
        include_bytes!("../fonts/Sora-600.ttf"),
        include_bytes!("../fonts/Sora-700.ttf"),
    ];
    if let Err(e) = cx.text_system().add_fonts(letters.map(Cow::Borrowed).to_vec()) {
        log::error!("the letters could not be read: {e}");
    }
    cx.set_global(Paint::new(light));
    field::keys(cx);
}
