//! The player's pointer on a desktop without Wayland. There is only one pointer on the screen, and that is the one of
//! the game, somewhere else. So we hide it and draw the player's one ourselves: a small window above our picture that
//! goes along with the mouse.
use std::{fs, sync::Arc};

use anyhow::Result;
use shiocore::Rect;
use shiocore_engine::dots::Dots;
use x11rb::{
    NONE,
    connection::Connection,
    protocol::{
        shape::{self, ConnectionExt as _},
        xproto::*,
    },
};

use super::window::Ways;

/// Desktops make their arrow so big if nobody says anything else.
const USUAL: u32 = 24;
/// Without a program that puts all windows together, a dot is there or not. From here on it is.
const THERE: u8 = 128;
/// For the case that this desktop has no arrow of its own.
const PLAIN: [&str; 17] = [
    "#           ",
    "##          ",
    "#.#         ",
    "#..#        ",
    "#...#       ",
    "#....#      ",
    "#.....#     ",
    "#......#    ",
    "#.......#   ",
    "#........#  ",
    "#.........# ",
    "#......#####",
    "#...#..#    ",
    "#..# #..#   ",
    "#.#  #..#   ",
    "##    #..#  ",
    "       ##   ",
];

pub struct Arrow {
    ways: Arc<Ways>,
    id: Window,
    /// The dot of it that hits, counted from its corner.
    hot: (i32, i32),
    /// It has a picture that can be seen.
    filled: bool,
    mapped: bool,
    /// The desktop's own arrow. It is read when somebody needs it.
    usual: Option<Dots>,
}

impl Arrow {
    pub fn new(ways: Arc<Ways>) -> Result<Self> {
        let (place, kind) = (Rect::new(-1, -1, 1, 1), ways.atoms._NET_WM_WINDOW_TYPE_DND);
        let id = ways.open(ways.look(32, None)?, place, kind, EventMask::NO_EVENT)?;
        // The mouse goes through it.
        ways.hit_only(id, &[], &[])?;
        Ok(Self { ways, id, hot: (0, 0), filled: false, mapped: false, usual: None })
    }

    /// The desktop's own arrow.
    pub fn usual(&mut self) -> &Dots {
        self.usual.get_or_insert_with(|| arrow_of_desktop(&self.ways).unwrap_or_else(plain))
    }

    /// From now on it looks like this. None: nobody can see it.
    pub fn wear(&mut self, picture: Option<&Dots>) -> Result<()> {
        self.filled = picture.is_some();
        let Some(picture) = picture else { return self.hide() };
        self.hot = picture.hot;
        let (conn, dots) = (&self.ways.conn, paint(&self.ways, picture)?);
        conn.change_window_attributes(self.id, &ChangeWindowAttributesAux::new().background_pixmap(dots))?;
        conn.free_pixmap(dots)?;
        let size = ConfigureWindowAux::new().width(picture.w as u32).height(picture.h as u32);
        conn.configure_window(self.id, &size)?;
        conn.clear_area(false, self.id, 0, 0, 0, 0)?;
        let (set, all) = (shape::SO::SET, shape::SK::BOUNDING);
        if self.ways.is_composed() {
            conn.shape_mask(set, all, self.id, 0, 0, NONE)?;
        } else {
            conn.shape_rectangles(set, all, ClipOrdering::UNSORTED, self.id, 0, 0, &parts_of(picture))?;
        }
        Ok(())
    }

    /// The mouse is here now.
    pub fn stand_at(&mut self, (x, y): (i32, i32)) -> Result<()> {
        if self.filled {
            let to = ConfigureWindowAux::new().x(x - self.hot.0).y(y - self.hot.1);
            self.ways.conn.configure_window(self.id, &to)?;
            if !std::mem::replace(&mut self.mapped, true) {
                self.ways.conn.map_window(self.id)?;
                self.raise()?;
            }
        }
        Ok(())
    }
    pub fn hide(&mut self) -> Result<()> {
        if std::mem::take(&mut self.mapped) {
            self.ways.conn.unmap_window(self.id)?;
        }
        Ok(())
    }
    /// Our picture came to the top, and this one belongs above it.
    pub fn raise(&self) -> Result<()> {
        self.ways.raise(self.id, None)
    }
}

/// These dots for the X server. The one who gets them has to free them.
fn paint(ways: &Ways, picture: &Dots) -> Result<Pixmap> {
    let (conn, w, h) = (&ways.conn, picture.w as u16, picture.h as u16);
    let (dots, pen) = (conn.generate_id()?, conn.generate_id()?);
    conn.create_pixmap(32, dots, ways.root, w, h)?;
    conn.create_gc(pen, dots, &CreateGCAux::new())?;
    let bytes: Vec<u8> = if conn.setup().image_byte_order == ImageOrder::LSB_FIRST {
        picture.dots.concat()
    } else {
        picture.dots.iter().flat_map(|[b, g, r, a]| [*a, *r, *g, *b]).collect()
    };
    conn.put_image(ImageFormat::Z_PIXMAP, dots, pen, w, h, 0, 0, 0, 32, &bytes)?;
    conn.free_gc(pen)?;
    Ok(dots)
}

/// The rows of dots that are there, each as one part.
fn parts_of(picture: &Dots) -> Vec<Rectangle> {
    let mut parts = Vec::new();
    for (y, row) in picture.dots.chunks(picture.w.max(1) as usize).enumerate() {
        let mut from = None;
        for x in 0..=row.len() {
            let there = row.get(x).is_some_and(|dot| dot[3] >= THERE);
            match (from, there) {
                (None, true) => from = Some(x),
                (Some(start), false) => {
                    let (x, y, width) = (start as i16, y as i16, (x - start) as u16);
                    parts.push(Rectangle { x, y, width, height: 1 });
                    from = None;
                }
                _ => {}
            }
        }
    }
    parts
}

fn arrow_of_desktop(ways: &Ways) -> Option<Dots> {
    let settings = settings(ways).unwrap_or_default();
    let asked = |variable: &str, name: &str| std::env::var(variable).ok().or_else(|| setting(&settings, name));
    let theme = asked("XCURSOR_THEME", "Xcursor.theme").unwrap_or_else(|| "default".into());
    let size = asked("XCURSOR_SIZE", "Xcursor.size").and_then(|size| size.parse().ok()).unwrap_or(USUAL);
    let theme = xcursor::CursorTheme::load(&theme);
    let file = ["default", "left_ptr"].iter().find_map(|name| theme.load_icon(name))?;
    let all = xcursor::parser::parse_xcursor(&fs::read(file).ok()?)?;
    let best = all.into_iter().min_by_key(|image| image.size.abs_diff(size))?;
    let (w, h) = (i32::try_from(best.width).ok()?, i32::try_from(best.height).ok()?);
    // The library calls it red first, but it is the order of the file, and that is the one of the desktop.
    let dots = best.pixels_rgba.as_chunks::<4>().0.to_vec();
    let fits = (1..=512).contains(&w) && (1..=512).contains(&h) && dots.len() == (w * h) as usize;
    fits.then_some(Dots { w, h, hot: (best.xhot as i32, best.yhot as i32), dots })
}

/// Old desktops write their settings for all programs into one long text.
fn settings(ways: &Ways) -> Result<String> {
    let (name, kind) = (AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING);
    let text = ways.conn.get_property(false, ways.root, name, kind, 0, 1 << 16)?.reply()?.value;
    Ok(String::from_utf8_lossy(&text).into_owned())
}
fn setting(all: &str, name: &str) -> Option<String> {
    let found = all.lines().find_map(|line| line.strip_prefix(name)?.trim_start().strip_prefix(':'));
    found.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}

fn plain() -> Dots {
    let dot = |sign: u8| match sign {
        b'#' => [0, 0, 0, 255],
        b'.' => [255; 4],
        _ => [0; 4],
    };
    let dots = PLAIN.iter().flat_map(|row| row.bytes().map(dot)).collect();
    Dots { w: PLAIN[0].len() as i32, h: PLAIN.len() as i32, hot: (0, 0), dots }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plain_arrow_is_whole() {
        let arrow = plain();
        assert_eq!(arrow.dots.len(), (arrow.w * arrow.h) as usize);
        assert_eq!(arrow.dots[0], [0, 0, 0, 255], "its point is where it hits");
    }

    #[test]
    fn rows_of_dots_become_parts() {
        let (is, not) = ([9, 9, 9, 255], [0, 0, 0, 40]);
        let picture = Dots { w: 4, h: 2, hot: (0, 0), dots: vec![is, is, not, is, not, not, not, not] };
        let parts: Vec<_> = parts_of(&picture).iter().map(|part| (part.x, part.y, part.width, part.height)).collect();
        assert_eq!(parts, [(0, 0, 2, 1), (3, 0, 1, 1)]);
    }

    #[test]
    fn the_settings_of_old_desktops_are_read() {
        let all = "Xft.dpi:\t96\nXcursor.size:\t32\nXcursor.theme: Breeze Light \nXcursor.theme_core:\t1\n";
        assert_eq!(setting(all, "Xcursor.theme").as_deref(), Some("Breeze Light"));
        assert_eq!(setting(all, "Xcursor.size").as_deref(), Some("32"));
        assert_eq!(setting(all, "Xcursor"), None);
        assert_eq!(setting("", "Xcursor.size"), None);
    }
}
