//! The real mouse for a game, although its picture is bigger than its window. Passing the mouse on (`hand.rs`) is
//! enough for almost every game. But some programs hear no clicks that another program sends them. And some 3D games
//! turn their view with a held button by the raw mouse, and nobody can send that.
//!
//! Xwayland, the X server of a Wayland desktop, can play a smaller screen for old games. It stretches their window over
//! the whole real screen, and makes the way of the mouse shorter by the same measure. We lay an invisible window of
//! this kind over the screen: the glass. For the desktop it is above the game, so it gets the mouse. For the X server
//! it lies below all other windows, so there the game's own window gets it: each click, each step, the wheel. Nobody
//! has to pass anything on, and nothing comes later.
use anyhow::{Context, Result, ensure};
use shiocore::Rect;
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        xf86vidmode::{self, ConnectionExt as _, ModeInfo},
        xfixes::{Barrier, BarrierDirections, ConnectionExt as _},
        xproto::*,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// So many dots of the game may be missing or too much after the whole picture.
const EXACT: f64 = 0.5;

type Size = (i32, i32);

/// A smaller screen that makes the way of the mouse as short as it is in the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    mode: Size,
    screen: Size,
    /// The part of the game that the picture shows has to begin here, on the X server's screen.
    pub at: (i32, i32),
}

impl Fit {
    /// `place`: the picture on the screen. `own`: how big it is in the game.
    pub fn find(modes: impl IntoIterator<Item = Size>, screen: Size, place: Rect, own: Size) -> Option<Self> {
        let one = |mode: i32, screen: i32, start: i32, long: i32, own: i32| {
            let times = f64::from(mode) / f64::from(screen);
            let at = f64::from(start) * times;
            let good = (f64::from(long) * times - f64::from(own)).abs() <= EXACT && (at - at.round()).abs() <= 0.25;
            good.then_some(at.round() as i32)
        };
        let fits = |mode: Size| {
            let x = one(mode.0, screen.0, place.x, place.w, own.0)?;
            let y = one(mode.1, screen.1, place.y, place.h, own.1)?;
            Some(Self { mode, screen, at: (x, y) })
        };
        modes.into_iter().filter(|mode| *mode != screen).find_map(fits)
    }

    /// Where the X server has its pointer when the mouse is here on the whole screen.
    pub fn on_x(&self, at: (i32, i32)) -> (i32, i32) {
        // The X server calculates with short numbers, and leaves out what is behind the point.
        let one = |at: i32, mode: i32, screen: i32| (at as f32 * (mode as f32 / screen as f32)) as i32;
        (one(at.0, self.mode.0, self.screen.0), one(at.1, self.mode.1, self.screen.1))
    }

    /// The way back: the middle of the dots of the screen that belong to this one.
    pub fn on_screen(&self, (x, y): (i32, i32)) -> (f64, f64) {
        self.long_step((f64::from(x) + 0.5, f64::from(y) + 0.5))
    }

    /// How far the mouse really went when the X server says that it made this step.
    pub fn long_step(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let one = |step: f64, mode: i32, screen: i32| step * f64::from(screen) / f64::from(mode);
        (one(x, self.mode.0, self.screen.0), one(y, self.mode.1, self.screen.1))
    }
}

/// What the glass is called. The script in KWin knows it by this name.
fn name() -> String {
    format!("shiocore-glass-{}", std::process::id())
}

pub struct Glass {
    /// The smaller screen is only played for the windows of this one connection. When it ends, whatever the reason, the
    /// glass and the small screen are gone.
    conn: RustConnection,
    root: Window,
    /// Colours that can be seen through.
    visual: Visualid,
    colours: Colormap,
    modes: Vec<ModeInfo>,
    laid: Option<Laid>,
}

struct Laid {
    window: Window,
    fit: Fit,
    fence: [Barrier; 2],
}

impl Glass {
    pub fn new() -> Result<Self> {
        let (conn, screen) = RustConnection::connect(None).context("the desktop has no X server")?;
        let root = &conn.setup().roots[screen];
        let deep = root.allowed_depths.iter().find(|colours| colours.depth == 32).map(|colours| &colours.visuals);
        let visual = deep.and_then(|all| all.iter().find(|visual| visual.class == VisualClass::TRUE_COLOR));
        let (root, visual) = (root.root, visual.context("no window can be seen through")?.visual_id);
        let known = conn.extension_information(xf86vidmode::X11_EXTENSION_NAME)?.is_some();
        ensure!(known, "the X server plays no small screens");
        // Otherwise the X server believes that we speak an older form of this language.
        conn.xf86vidmode_set_client_version(2, 2)?;
        conn.xfixes_query_version(5, 0)?.reply().context("the X server is too old")?;
        let modes = conn.xf86vidmode_get_all_mode_lines(0)?.reply().context("no list of small screens")?.modeinfo;
        let colours = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colours, root, visual)?.check()?;
        Ok(Self { conn, root, visual, colours, modes, laid: None })
    }

    /// The small screens that the X server knows.
    pub fn sizes(&self) -> impl Iterator<Item = Size> {
        self.modes.iter().map(size)
    }

    /// How it lies there now.
    pub fn laid(&self) -> Option<Fit> {
        self.laid.as_ref().map(|laid| laid.fit)
    }

    pub fn lay(&mut self, fit: Fit) -> Result<()> {
        self.lift()?;
        self.play(fit.mode)?;
        // All screens together. Only a window of this size gets a small screen.
        let all = self.conn.get_geometry(self.root)?.reply().context("the size of the screen")?;
        let id = self.conn.generate_id()?;
        let look = CreateWindowAux::new().override_redirect(1).background_pixel(0).border_pixel(0);
        let (conn, kind, look) = (&self.conn, WindowClass::INPUT_OUTPUT, look.colormap(self.colours));
        conn.create_window(32, id, self.root, 0, 0, all.width, all.height, 0, kind, self.visual, &look)?
            .check()
            .context("no invisible window")?;
        let name = format!("{0}\0{0}\0", name());
        conn.change_property8(PropMode::REPLACE, id, AtomEnum::WM_CLASS, AtomEnum::STRING, name.as_bytes())?;
        conn.configure_window(id, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?;
        conn.map_window(id)?.check().context("the invisible window")?;
        let fence = self.fence(fit.mode, (all.width, all.height))?;
        self.laid = Some(Laid { window: id, fit, fence });
        Ok(())
    }

    /// While the mouse is pushed against the edge of the screen, the X server goes on counting its steps, and at the
    /// next click the pointer is where it has counted to. Its own edge stops that, but the small screen has none at the
    /// right and at the bottom. So a click there would go beside the game. A fence for the pointer is such an edge. It
    /// holds steps that are counted, and never the real place of the mouse.
    fn fence(&self, (w, h): Size, all: (u16, u16)) -> Result<[Barrier; 2]> {
        let (w, h) = (u16::try_from(w)?, u16::try_from(h)?);
        let back = [BarrierDirections::NEGATIVE_X, BarrierDirections::NEGATIVE_Y];
        let fence = [self.conn.generate_id()?, self.conn.generate_id()?];
        self.conn.xfixes_create_pointer_barrier(fence[0], self.root, w, 0, w, all.1, back[0], &[])?;
        self.conn.xfixes_create_pointer_barrier(fence[1], self.root, 0, h, all.0, h, back[1], &[])?;
        self.forget_messages()?;
        Ok(fence)
    }

    pub fn lift(&mut self) -> Result<()> {
        if let Some(laid) = self.laid.take() {
            self.conn.destroy_window(laid.window)?;
            for fence in laid.fence {
                self.conn.xfixes_delete_pointer_barrier(fence)?;
            }
            self.play(laid.fit.screen)?;
        }
        Ok(())
    }

    /// The desktop has seen it. From then on it listens to it, and it has put it at its place between the other
    /// windows.
    pub fn is_known(&self) -> bool {
        let about = |laid: &Laid| self.conn.get_window_attributes(laid.window).ok()?.reply().ok();
        let about = self.laid.as_ref().and_then(about);
        about.is_some_and(|about| about.all_event_masks.contains(EventMask::PROPERTY_CHANGE))
    }

    /// Makes the way of the mouse shorter, or leaves it as it is.
    pub fn shorten(&self, on: bool) -> Result<()> {
        let Some(Laid { fit, .. }) = &self.laid else { return Ok(()) };
        self.play(if on { fit.mode } else { fit.screen })
    }

    /// The X server plays a screen of this size for the glass. With its real size nothing is made smaller.
    fn play(&self, wanted: Size) -> Result<()> {
        let mode = self.modes.iter().find(|mode| size(mode) == wanted).context("the X server has no such screen")?;
        let ModeInfo { dotclock, hdisplay, hsyncstart, hsyncend, htotal, vdisplay, vsyncstart, .. } = *mode;
        let (skew, end, total, flags) = (mode.hskew as u16, mode.vsyncend, mode.vtotal, mode.flags);
        let (across, down) = ((hdisplay, hsyncstart, hsyncend, htotal), (vdisplay, vsyncstart, end, total));
        self.conn
            .xf86vidmode_switch_to_mode(
                0,
                dotclock,
                across.0,
                across.1,
                across.2,
                across.3,
                skew,
                down.0,
                down.1,
                down.2,
                down.3,
                flags,
                &[],
            )?
            .check()
            .context("the X server does not play a small screen")?;
        self.forget_messages()
    }

    /// Nobody reads what the X server tells every program, and it must not pile up.
    fn forget_messages(&self) -> Result<()> {
        self.conn.flush()?;
        while self.conn.poll_for_event()?.is_some() {}
        Ok(())
    }
}

fn size(mode: &ModeInfo) -> Size {
    (mode.hdisplay.into(), mode.vdisplay.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [Size; 6] = [(1920, 1080), (1600, 900), (1280, 800), (1280, 720), (1024, 576), (640, 480)];

    #[test]
    fn a_game_in_the_shape_of_the_screen_fits() {
        let full = Rect::new(0, 0, 1920, 1080);
        let find = |own| Fit::find(MODES, (1920, 1080), full, own);
        let fit = find((1280, 720)).unwrap();
        assert_eq!((fit.mode, fit.at), ((1280, 720), (0, 0)));
        assert_eq!(find((1920, 1080)), None, "nothing is bigger here");
        assert_eq!(find((1280, 739)), None);
        // Black edges: 4:3 would need a small screen that is not there.
        assert_eq!(Fit::find(MODES, (1920, 1080), Rect::new(240, 0, 1440, 1080), (640, 480)), None);
        // On a higher screen the picture begins below the edge.
        let high = Rect::new(0, 80, 2560, 1440);
        let fit = Fit::find([(1920, 1200)], (2560, 1600), high, (1920, 1080)).unwrap();
        assert_eq!(fit.at, (0, 60));
    }

    #[test]
    fn every_dot_of_the_screen_goes_to_a_dot_that_is_seen_there() {
        for (wide, high) in [(1280, 720), (1600, 900), (1024, 576)] {
            let fit = Fit::find(MODES, (1920, 1080), Rect::new(0, 0, 1920, 1080), (wide, high)).unwrap();
            for x in 0..1920 {
                assert_eq!(fit.on_x((x, 0)).0, x * wide / 1920, "{wide} at {x}");
            }
            assert_eq!(fit.on_x((1919, 1079)), (wide - 1, high - 1));
        }
    }

    #[test]
    fn the_way_back_ends_in_the_same_dot() {
        let fit = Fit::find(MODES, (1920, 1080), Rect::new(0, 0, 1920, 1080), (1280, 720)).unwrap();
        for x in 0..1280 {
            let (there, _) = fit.on_screen((x, 0));
            assert_eq!(fit.on_x((there as i32, 0)).0, x);
        }
    }
}
