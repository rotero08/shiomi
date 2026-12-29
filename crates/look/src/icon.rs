//! Line icons, drawn for Shiorin.

use gpui::{Hsla, Pixels, Styled, Svg, svg};

macro_rules! icons {
    ($($name:ident = $file:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($name),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name),*];
            fn path(self) -> &'static str {
                match self { $(Icon::$name => concat!("icons/", $file, ".svg")),* }
            }
        }
        pub(crate) fn file(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file, ".svg") => Some(include_bytes!(concat!("../icons/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

icons! {
    Back = "back",
    Bin = "bin",
    Camera = "camera",
    Cards = "cards",
    Check = "check",
    Clock = "clock",
    Close = "close",
    Covers = "covers",
    Customise = "customise",
    Down = "down",
    Drag = "drag",
    Edit = "edit",
    Eye = "eye",
    File = "file",
    Folder = "folder",
    Forward = "forward",
    Minus = "minus",
    More = "more",
    Over = "over",
    Page = "page",
    Pause = "pause",
    Pin = "pin",
    Play = "play",
    Plus = "plus",
    Refresh = "refresh",
    Save = "save",
    Screen = "screen",
    Search = "search",
    Settings = "settings",
    Stop = "stop",
    Undo = "undo",
    Up = "up",
    Warn = "warn",
}

impl Icon {
    /// The icon at a size, in the colour of the text around it unless one is given.
    pub fn at(self, size: Pixels, colour: Hsla) -> Svg {
        svg().path(self.path()).size(size).flex_none().text_color(colour)
    }
}
