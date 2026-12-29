//! Thin title bars. Small boxes like "Quit?" get one, because a real desktop would give them a frame, so the player can
//! read what the box is called and move it away. Our own window over a running game has one too.
use std::{collections::HashMap, path::PathBuf};

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont, point};
use anyhow::{Context, Result};
use shiocore::Rect;

use crate::say;

/// Height of the title bar of a small box, in dots of the game.
pub const BAR: i32 = 28;
/// How wide the place of the X in it is.
pub const CLOSE: i32 = 36;
/// Of the bar and of the thin line around the box.
pub const COLOUR: [u8; 3] = [0x25, 0x28, 0x35];
const LETTERS: [u8; 3] = [0xf2, 0xf2, 0xf5];
const HEIGHT: f32 = 17.0;
const EDGE: f32 = 12.0;

/// What one bar shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub title: String,
    pub wide: i32,
    /// So many times bigger than the bar of a small box.
    pub scale: f32,
    /// At the right end, from the left to the right.
    pub buttons: &'static [Button],
    /// The window does not have the keyboard.
    pub dim: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Puts the window away.
    Small,
    /// The whole screen.
    Big,
    Close,
}

impl Bar {
    pub fn of_box(title: String, wide: i32) -> Self {
        Self { title, wide, scale: 1.0, buttons: &[Button::Close], dim: false }
    }
    pub fn high(&self) -> i32 {
        (BAR as f32 * self.scale).round() as i32
    }
}

/// The place of a small box together with its bar.
pub fn with_bar(place: Rect, bar: bool) -> Rect {
    if bar { Rect { y: place.y - BAR, h: place.h + BAR, ..place } } else { place }
}

/// Draws the bars and keeps them, because they hardly ever change. `T` is a picture on the graphics card.
pub struct Bars<T> {
    letters: Option<Letters>,
    searched: bool,
    kept: HashMap<u32, (Bar, T)>,
}

struct Letters {
    file: memmap2::Mmap,
    index: u32,
}

impl<T> Default for Bars<T> {
    fn default() -> Self {
        Self { letters: None, searched: false, kept: HashMap::new() }
    }
}

impl<T: Clone> Bars<T> {
    /// The picture of the bar of this window. `upload` brings plain RGBA dots to the graphics card.
    pub fn get(&mut self, window: u32, bar: Bar, upload: impl FnOnce(&[u8], (i32, i32)) -> Result<T>) -> Result<T> {
        if let Some((_, picture)) = self.kept.get(&window).filter(|(old, _)| *old == bar) {
            return Ok(picture.clone());
        }
        if !std::mem::replace(&mut self.searched, true) {
            match find_letters() {
                Ok(letters) => self.letters = Some(letters),
                Err(e) => say!("no letters for the title bars: {e:#}"),
            }
        }
        let font = self.letters.as_ref().and_then(|l| FontRef::try_from_slice_and_index(&l.file, l.index).ok());
        let picture = upload(&draw(&bar, font.as_ref()), (bar.wide.max(1), bar.high()))?;
        self.kept.insert(window, (bar, picture.clone()));
        Ok(picture)
    }

    /// Forgets the bars of windows that are gone.
    pub fn keep_only(&mut self, windows: &[u32]) {
        self.kept.retain(|window, _| windows.contains(window));
    }
}

fn find_letters() -> Result<Letters> {
    let (path, index) = find_font()?;
    let file = std::fs::File::open(&path).with_context(|| path.display().to_string())?;
    // SAFETY: font files are replaced by an update, not written into.
    let file = unsafe { memmap2::Mmap::map(&file)? };
    FontRef::try_from_slice_and_index(&file, index).context("a font that cannot be read")?;
    Ok(Letters { file, index })
}

/// The desktop's own font for Japanese text, and its number in that file. fontconfig is part of every Linux desktop.
#[cfg(not(windows))]
fn find_font() -> Result<(PathBuf, u32)> {
    let answer =
        std::process::Command::new("fc-match").args(["--format", "%{index}\n%{file}", "sans-serif:lang=ja"]).output();
    let answer = answer.context("fc-match")?.stdout;
    let text = String::from_utf8_lossy(&answer);
    let (index, path) = text.split_once('\n').context("fontconfig knows no font")?;
    // The upper half says which weight of a variable font it is.
    Ok((path.into(), index.trim().parse::<u32>().unwrap_or(0) & 0xffff))
}

/// The same for Windows. The first two are there if it speaks Japanese, the others can at least write Latin letters.
#[cfg(windows)]
fn find_font() -> Result<(PathBuf, u32)> {
    const FONTS: [&str; 5] = ["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc", "segoeui.ttf", "arial.ttf"];
    let folder = PathBuf::from(std::env::var_os("SystemRoot").context("no folder of Windows")?).join("Fonts");
    let found = FONTS.iter().map(|name| folder.join(name)).find(|path| path.is_file());
    Ok((found.context("Windows has no font that we know")?, 0))
}

/// One bar as RGBA dots: the title at the left, the buttons at the right.
fn draw(bar: &Bar, font: Option<&FontRef<'_>>) -> Vec<u8> {
    let (wide, high, scale) = (bar.wide.max(1), bar.high(), bar.scale);
    let (w, h) = (wide as usize, high as usize);
    let full = if bar.dim { 0.5 } else { 1.0 };
    let mut dots: Vec<u8> = [COLOUR[0], COLOUR[1], COLOUR[2], 255].repeat(w * h);
    let mut put = |x: i32, y: i32, strength: f32| {
        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
            let at = (y as usize * w + x as usize) * 4;
            for (dot, letter) in dots[at..at + 3].iter_mut().zip(LETTERS) {
                let strength = strength.clamp(0.0, 1.0) * full;
                *dot = (f32::from(*dot) + (f32::from(letter) - f32::from(*dot)) * strength).round() as u8;
            }
        }
    };
    let button = CLOSE as f32 * scale;
    let start = wide as f32 - button * bar.buttons.len() as f32;
    for (n, kind) in bar.buttons.iter().enumerate() {
        let middle = (start + button * (n as f32 + 0.5), high as f32 / 2.0);
        for y in 0..high {
            for x in (middle.0 - button / 2.0) as i32..(middle.0 + button / 2.0) as i32 {
                // Counted in dots of a small bar, from the middle of the sign.
                let at = ((x as f32 + 0.5 - middle.0) / scale, (y as f32 + 0.5 - middle.1) / scale);
                put(x, y, sign(*kind, at, scale));
            }
        }
    }
    if let Some(font) = font {
        for glyph in set(&bar.title, scale, high, start, font) {
            if let Some(shape) = font.outline_glyph(glyph) {
                let from = shape.px_bounds().min;
                shape.draw(|x, y, strength| put(from.x as i32 + x as i32, from.y as i32 + y as i32, strength));
            }
        }
    }
    dots
}

/// How strong this dot of a button's sign is.
fn sign(kind: Button, (x, y): (f32, f32), scale: f32) -> f32 {
    let (x, y) = (x.abs(), y);
    // From the middle of a line one and a half dots wide to its soft edge.
    let line = |away: f32| ((0.75 - away) * scale + 0.5).clamp(0.0, 1.0);
    match kind {
        Button::Close if x < 6.0 && y.abs() < 6.0 => 1.5 - (x - y.abs()).abs() * scale,
        Button::Small if x < 6.0 => line((y - 4.0).abs()),
        // Four corners, as every player of films has them.
        Button::Big if x < 6.5 && y.abs() < 6.5 && x.min(y.abs()) > 1.6 => line((x.max(y.abs()) - 5.5).abs()),
        _ => 0.0,
    }
}

/// Puts letters beside each other until there is no more room. A title that is too long ends with dots.
fn set(title: &str, scale: f32, high: i32, end: f32, font: &FontRef<'_>) -> Vec<Glyph> {
    let height = HEIGHT * scale * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0);
    let sized = font.as_scaled(PxScale::from(height));
    let line = (high as f32 - (sized.ascent() - sized.descent())) / 2.0 + sized.ascent();
    let more = sized.scaled_glyph('…');
    let mut x = EDGE * scale;
    let end = end - x;
    let mut glyphs: Vec<Glyph> = Vec::new();
    for letter in title.chars().filter(|letter| !letter.is_control()).take(200) {
        let mut glyph = sized.scaled_glyph(letter);
        let wide = sized.h_advance(glyph.id);
        if x + wide > end {
            // Room for the dots.
            while x + sized.h_advance(more.id) > end
                && let Some(last) = glyphs.pop()
            {
                x = last.position.x;
            }
            glyphs.push(Glyph { position: point(x, line), ..more });
            break;
        }
        glyph.position = point(x, line);
        glyphs.push(glyph);
        x += wide;
    }
    glyphs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_has_an_x_even_without_letters() {
        let dots = draw(&Bar::of_box("ゲーム終了".into(), 200), None);
        assert_eq!(dots.len(), 200 * BAR as usize * 4);
        let at = |x: usize, y: usize| dots[(y * 200 + x) * 4];
        assert_eq!(at(3, 3), COLOUR[0]);
        assert!(at(200 - CLOSE as usize / 2, BAR as usize / 2) > 200, "the middle of the X");
        for strange in [-5, 0, 1, 20] {
            draw(&Bar::of_box("x".into(), strange), None);
        }
    }

    #[test]
    fn three_buttons_stand_beside_each_other_at_any_scale() {
        for scale in [1.0, 1.5, 2.0] {
            let buttons = &[Button::Small, Button::Big, Button::Close];
            let bar = Bar { title: String::new(), wide: 400, scale, buttons, dim: false };
            let dots = draw(&bar, None);
            let bright = |from: f32, to: f32| {
                let dot = |n: &usize| (from as usize..to as usize).contains(&(n % 400)) && dots[n * 4] > 150;
                (0..400 * bar.high() as usize).filter(dot).count()
            };
            let button = CLOSE as f32 * scale;
            assert_eq!(bright(0.0, 400.0 - 3.0 * button), 0, "nothing beside the buttons");
            for n in 1..=3 {
                assert!(bright(400.0 - n as f32 * button, 400.0 - (n - 1) as f32 * button) > 10, "button {n}");
            }
        }
    }

    #[test]
    fn a_bar_is_drawn_once() {
        let mut bars = Bars::default();
        let mut count = 0;
        for title in ["a", "a", "b"] {
            bars.get(1, Bar::of_box(title.into(), 100), |_, _| {
                count += 1;
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(count, 2);
    }
}
