//! The colours and sizes of every window. The dark ones are those of Shiorin's quiet look.

use std::sync::{Arc, OnceLock};

use gpui::{App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Global, Hsla, Pixels, SharedString, px};

use crate::system;

/// The letters that Shiomi brings along, under a name of their own.
pub const FAMILY: &str = "Shiorin Sora";

#[derive(Clone, PartialEq)]
pub struct Paint {
    pub ink: Hsla,
    pub dim: Hsla,
    pub line: Hsla,
    /// Behind something that can be pressed, from quiet to strong.
    pub hover: Hsla,
    pub selected: Hsla,
    pub hit: Hsla,
    /// Behind everything.
    pub base: Hsla,
    /// Behind the menu on the left.
    pub pane: Hsla,
    /// Menus, boxes and the bar over a game. Never see-through.
    pub solid: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub good: Hsla,
    pub careful: Hsla,
    pub bad: Hsla,
    pub radius: Pixels,
    pub font: Font,
    pub rem: Pixels,
    /// Numbers that change use letters of equal width.
    pub numbers: FontFeatures,
    pub light: bool,
}

impl Global for Paint {}

fn colour(value: u32) -> Hsla {
    gpui::rgba(value).into()
}

impl Paint {
    pub fn new(light: bool) -> Self {
        let of = |dark: u32, bright: u32| colour(if light { bright } else { dark });
        let ink = of(0xf4f5f7ff, 0x1a1b1eff);
        Self {
            ink,
            dim: of(0xb0b4beff, 0x5b5f69ff),
            line: of(0xffffff1c, 0x0000001f),
            hover: of(0xffffff14, 0x0000000d),
            selected: of(0xffffff24, 0x0000001f),
            hit: of(0xffffff40, 0x00000033),
            base: of(0x17181bff, 0xf7f8f9ff),
            pane: of(0x1d1f23ff, 0xeceef0ff),
            solid: of(0x24262bff, 0xffffffff),
            accent: ink,
            on_accent: of(0x101114ff, 0xffffffff),
            good: of(0x8fe0abff, 0x1f8f50ff),
            careful: of(0xf2cf7dff, 0x8a5a00ff),
            bad: of(0xff9b94ff, 0xb3261eff),
            radius: px(8.),
            font: font(),
            rem: px(15.),
            numbers: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
            light,
        }
    }
}

/// Names of games are often Japanese.
fn font() -> Font {
    static JAPANESE: OnceLock<Option<String>> = OnceLock::new();
    let japanese = JAPANESE.get_or_init(system::japanese_letters);
    Font {
        family: SharedString::new_static(FAMILY),
        features: FontFeatures::default(),
        fallbacks: japanese.clone().map(|name| FontFallbacks::from_fonts(vec![name])),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

/// `cx.paint()` anywhere a view is drawn.
pub trait Painted {
    fn paint(&self) -> &Paint;
}

impl Painted for App {
    fn paint(&self) -> &Paint {
        self.global::<Paint>()
    }
}
