//! What we ask of the X server ourselves, on desktops where our windows are its windows.
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result};
use shiocore::Picture;
use x11rb::{
    COPY_FROM_PARENT, NONE,
    connection::Connection as _,
    protocol::{
        randr::{ConnectionExt as _, MonitorInfo},
        shape::{ConnectionExt as _, SK, SO},
        xproto::{
            AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, Rectangle, StackMode,
            Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
};

use super::way;

/// A place in dots: left, top, right, bottom.
pub type Place = [i32; 4];

pub struct Server {
    conn: RustConnection,
    root: Window,
    /// How wide all screens are together.
    pub wide: f32,
    screen: usize,
    /// A window of one dot that is never shown, see `look_again`, and where it is.
    mover: Window,
    moved: AtomicBool,
}

/// None: there is none.
pub fn server() -> Option<&'static Server> {
    static SERVER: OnceLock<Option<Server>> = OnceLock::new();
    let connect = || Server::connect().inspect_err(|e| log::warn!("the X server: {e:#}")).ok();
    SERVER.get_or_init(connect).as_ref()
}

impl Server {
    fn connect() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let about = conn.setup().roots.get(screen).context("no screen")?;
        let (root, wide) = (about.root, about.width_in_pixels.into());
        let (mover, alone) = (conn.generate_id()?, CreateWindowAux::new().override_redirect(1));
        conn.create_window(0, mover, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, COPY_FROM_PARENT, &alone)?
            .check()?;
        Ok(Self { conn, root, wide, screen, mover, moved: AtomicBool::default() })
    }

    /// Where the screen with this name stands among all others. Without a name, or if it is gone: the first one.
    pub fn screen(&self, name: Option<&str>) -> Result<Place> {
        // Nobody else reads what the X server tells everybody.
        while self.conn.poll_for_event()?.is_some() {}
        let all = self.conn.randr_get_monitors(self.root, true)?.reply()?.monitors;
        let is_called = |screen: &&MonitorInfo| -> bool {
            let called = self.conn.get_atom_name(screen.name).ok().and_then(|answer| answer.reply().ok());
            called.is_some_and(|called| name.is_some_and(|name| called.name == name.as_bytes()))
        };
        let first = || all.iter().find(|screen| screen.primary).or(all.first());
        let found = all.iter().find(is_called).or_else(first).context("no screen")?;
        let (x, y) = (i32::from(found.x), i32::from(found.y));
        Ok([x, y, x + i32::from(found.width), y + i32::from(found.height)])
    }

    /// The icon of a window: the smallest one that is big enough, otherwise the biggest.
    pub fn icon(&self, window: Window, dots: u32) -> Result<Picture> {
        let name = self.conn.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
        // Four sizes up to 256 dots are enough, everything behind that is not read.
        let answer = self.conn.get_property(false, window, name, AtomEnum::CARDINAL, 0, 4 * 256 * 256)?.reply()?;
        best_icon(&answer.value32().context("the window has none")?.collect::<Vec<_>>(), dots).context("a broken icon")
    }

    /// Something puts all windows together, so that one can be see-through. Old desktops can do without that, and there
    /// everything see-through is black.
    pub fn is_see_through(&self) -> bool {
        let ask = || -> Result<bool> {
            let name = format!("_NET_WM_CM_S{}", self.screen);
            let sign = self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom;
            Ok(self.conn.get_selection_owner(sign)?.reply()?.owner != NONE)
        };
        way::has_wayland() || ask().unwrap_or(false)
    }

    pub fn put(&self, window: Window, [left, top, right, bottom]: Place) -> Result<()> {
        let (w, h) = ((right - left).max(1) as u32, (bottom - top).max(1) as u32);
        let place = ConfigureWindowAux::new().x(left).y(top).width(w).height(h);
        Ok(self.conn.configure_window(window, &place)?.check()?)
    }
    pub fn raise(&self, window: Window) -> Result<()> {
        Ok(self.conn.configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?.check()?)
    }

    /// Only these parts of the window are there, and only those take the mouse.
    pub fn shape(&self, window: Window, seen: &[Place], clicks: &[Place]) -> Result<()> {
        for (kind, parts) in [(SK::INPUT, clicks), (SK::BOUNDING, seen)] {
            let parts: Vec<_> = parts.iter().copied().map(rectangle).collect();
            self.conn.shape_rectangles(SO::SET, kind, ClipOrdering::UNSORTED, window, 0, 0, &parts)?.check()?;
        }
        self.look_again()
    }

    /// The desktop MATE does not hear that a window of ours has another shape, and cuts off what is new. It looks at all
    /// windows again as soon as one of them moves, so one that nobody sees moves by one dot.
    fn look_again(&self) -> Result<()> {
        let x = i32::from(!self.moved.fetch_xor(true, Ordering::Relaxed));
        Ok(self.conn.configure_window(self.mover, &ConfigureWindowAux::new().x(x))?.check()?)
    }
}

fn rectangle([left, top, right, bottom]: Place) -> Rectangle {
    let short = |at: i32| at.clamp(0, i16::MAX.into());
    let (x, y) = (short(left), short(top));
    Rectangle {
        x: x as i16,
        y: y as i16,
        width: (short(right) - x).max(0) as u16,
        height: (short(bottom) - y).max(0) as u16,
    }
}

/// A window tells its icons one after the other: how wide, how high, and then the dots. They are from anybody.
fn best_icon(mut numbers: &[u32], wanted: u32) -> Option<Picture> {
    let mut best: Option<(u32, &[u32])> = None;
    while let [w, h, rest @ ..] = numbers {
        let count = (*w as usize).checked_mul(*h as usize).filter(|count| (1..=rest.len()).contains(count));
        let Some(count) = count else { break };
        let (dots, next) = rest.split_at(count);
        numbers = next;
        let is_better = best.is_none_or(|(now, _)| if now < wanted { *w > now } else { (wanted..now).contains(w) });
        if w == h && is_better {
            best = Some((*w, dots));
        }
    }
    let (side, dots) = best?;
    let rgba = dots.iter().flat_map(|dot| {
        let [a, r, g, b] = dot.to_be_bytes();
        [r, g, b, a]
    });
    Some(Picture { w: side, h: side, rgba: rgba.collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_icon_of_a_window_is_taken() {
        let list: Vec<u32> = [1, 2, 4]
            .into_iter()
            .flat_map(|side| [vec![side, side], vec![0x8011_2233; (side * side) as usize]].concat())
            .collect();
        let side = |wanted| best_icon(&list, wanted).map(|icon| icon.w);
        assert_eq!((side(1), side(2), side(3), side(9)), (Some(1), Some(2), Some(4), Some(4)));
        assert_eq!(best_icon(&list, 1).unwrap().rgba, [0x11, 0x22, 0x33, 0x80]);
        for broken in [&[][..], &[7], &[u32::MAX, u32::MAX, 1], &[4, 4, 1, 2], &[0, 0, 1], &[2, 1, 5, 6]] {
            assert!(best_icon(broken, 9).is_none());
        }
    }

    #[test]
    fn a_part_never_begins_outside_of_the_window() {
        let part = |place| {
            let Rectangle { x, y, width, height } = rectangle(place);
            (x, y, width, height)
        };
        assert_eq!(part([-12, -5, 300, 40]), (0, 0, 300, 40));
        assert_eq!(part([50, 60, 40, 60]), (50, 60, 0, 0));
    }
}
