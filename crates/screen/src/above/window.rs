//! Our picture as a window of the X server. That is for desktops where a program cannot lie over other windows in a
//! better way: GNOME, and all desktops without Wayland. If a window says that it looks after itself, no desktop touches
//! it: it gets no frame, no place in the task bar and never the keyboard, and it stands where we put it.
//!
//! GNOME always shows such a window above the ordinary ones. But for the X server the game's window has to be the one
//! under the pointer, or the game hears nothing of its pointer any more. So our window has holes for the mouse, exactly
//! where the game's own windows stand below it. Nobody sees them, and no click falls through: as long as the mouse is
//! over our picture we hold it, and hear from the mouse itself what it does, see `mice.rs`.
use std::{
    collections::HashMap,
    io,
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
};

use anyhow::{Context, Result, ensure};
use shiocore::Rect;
use smithay::backend::egl::EGLContext;
use x11rb::{
    CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    properties::{WmHints, WmSizeHints, WmSizeHintsSpecification},
    protocol::{
        composite::{ConnectionExt as _, Redirect},
        present::{self, ConnectionExt as _},
        screensaver::{self, ConnectionExt as _},
        shape,
        xfixes::ConnectionExt as _,
        xproto::*,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{
    desk::{Gets, Kind, Regions, Screen},
    x::X,
};
use crate::{
    graphics::{self, Xlib},
    say,
};

/// What other programs can read about our windows.
const NAME: &str = "shiocore";

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        _MOTIF_WM_HINTS,
        _NET_WM_BYPASS_COMPOSITOR,
        _NET_WM_CM_S0,
        _NET_WM_NAME,
        _NET_WM_OPAQUE_REGION,
        _NET_WM_STATE,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_USER_TIME,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DND,
        _NET_WM_WINDOW_TYPE_UTILITY,
        UTF8_STRING,
    }
}

/// What such a desktop offers us.
pub struct Windows {
    ways: Arc<Ways>,
    pub kind: Kind,
    /// Our picture can lie right above the game while other programs lie above both.
    pub can_lie_between: bool,
    /// The graphics driver needs its own way to the X server.
    xlib: Xlib,
    /// The colours of our window have to be the ones that the card draws. Known as soon as it is open.
    look: Option<Look>,
    awake: bool,
    /// The program that keeps the screen on for us, see `hold_awake`.
    holder: Option<Child>,
}

/// The way to the X server, for everything that is a window of ours.
pub struct Ways {
    pub conn: Arc<RustConnection>,
    pub root: Window,
    pub atoms: Atoms,
}

/// The colours of a window.
#[derive(Clone, Copy)]
pub struct Look {
    pub depth: u8,
    pub visual: Visualid,
    pub colours: Colormap,
}

/// Our window over the game.
pub struct Pane {
    ways: Arc<Ways>,
    pub id: Window,
    /// Where it begins on the X server's screen.
    left: i32,
    /// The parts of it that hide what is below. While other programs lie above us, nobody hears of them: Xfce draws such
    /// parts above everything, whatever the order of the windows is.
    solid: Vec<u32>,
    low: bool,
    /// It is on the screen. That comes with the first picture and not before.
    mapped: bool,
    /// A picture is handed over between two turns of the screen, or one could see a part of the last one.
    pub waits: bool,
    /// Our picture lies in this window, which belongs to the game's one, and the desktop decides what lies above it. The
    /// second is where it begins on the picture: such a window has to stay below the bar of GNOME.
    around: Option<(Window, (i32, i32))>,
    /// It has see-through colours. They only help where somebody puts all windows together.
    clear: bool,
    /// The part of it that is there at all, see `Ways::show_only`. None: everything.
    cut: Option<Rect>,
}

impl Ways {
    pub fn new(x: &X) -> Result<Self> {
        let conn = x.conn();
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(Self { root: x.root(), atoms, conn })
    }

    /// The colours with so many bits. 32: a window can be see-through.
    pub fn look(&self, depth: u8, visual: Option<Visualid>) -> Result<Look> {
        let all = self.visuals();
        let fits = |id: &&Visualid| all.get(id) == Some(&depth);
        let visual = match visual {
            Some(visual) => Some(visual).filter(|id| fits(&id)),
            None => all.keys().filter(fits).min().copied(),
        };
        let visual = visual.with_context(|| format!("the X server has no colours of {depth} bits"))?;
        let colours = self.conn.generate_id()?;
        self.conn.create_colormap(ColormapAlloc::NONE, colours, self.root, visual)?;
        Ok(Look { depth, visual, colours })
    }
    /// Which colours the X server knows, and how many bits they have.
    fn visuals(&self) -> HashMap<Visualid, u8> {
        let roots = &self.conn.setup().roots;
        let screen = roots.iter().find(|screen| screen.root == self.root);
        let depths = screen.into_iter().flat_map(|screen| &screen.allowed_depths);
        let plain = |visual: &&Visualtype| visual.class == VisualClass::TRUE_COLOR;
        depths
            .flat_map(|depth| depth.visuals.iter().filter(plain).map(|visual| (visual.visual_id, depth.depth)))
            .collect()
    }

    /// A window that no desktop looks after. It is not on the screen yet.
    pub fn open(&self, look: Look, place: Rect, kind: Atom, hears: EventMask) -> Result<Window> {
        let id = self.conn.generate_id()?;
        let how = CreateWindowAux::new().override_redirect(1).border_pixel(0).colormap(look.colours).event_mask(hears);
        let (w, h) = (place.w.clamp(1, 32767) as u16, place.h.clamp(1, 32767) as u16);
        let (x, y) = (place.x as i16, place.y as i16);
        let both = WindowClass::INPUT_OUTPUT;
        self.conn
            .create_window(look.depth, id, self.root, x, y, w, h, 0, both, look.visual, &how)?
            .check()
            .context("a window of ours")?;
        let (new, names) = (PropMode::REPLACE, format!("{NAME}\0{NAME}\0"));
        self.conn.change_property8(new, id, AtomEnum::WM_CLASS, AtomEnum::STRING, names.as_bytes())?;
        self.conn.change_property8(new, id, self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING, NAME.as_bytes())?;
        self.conn.change_property32(new, id, self.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[kind])?;
        // Some desktops give the whole screen to a big window and stop drawing all others. But our pointer and the
        // boxes of other programs have to be seen above it.
        self.conn.change_property32(new, id, self.atoms._NET_WM_BYPASS_COMPOSITOR, AtomEnum::CARDINAL, &[2])?;
        Ok(id)
    }

    /// Makes a new window of ours one that belongs to the game's window. The desktop looks after it then: it keeps it right
    /// above that one, and other programs can come above both. It never gets the keyboard and is not in the task bar.
    fn give_to(&self, id: Window, game: Window, place: Rect) -> Result<()> {
        let (conn, atoms, new) = (&self.conn, &self.atoms, PropMode::REPLACE);
        conn.change_window_attributes(id, &ChangeWindowAttributesAux::new().override_redirect(0))?;
        conn.change_property32(new, id, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, &[game])?;
        let quiet = [atoms._NET_WM_STATE_SKIP_TASKBAR, atoms._NET_WM_STATE_SKIP_PAGER];
        conn.change_property32(new, id, atoms._NET_WM_STATE, AtomEnum::ATOM, &quiet)?;
        conn.change_property32(new, id, atoms._NET_WM_USER_TIME, AtomEnum::CARDINAL, &[0])?;
        // Only the second number counts here: no frame.
        conn.change_property32(new, id, atoms._MOTIF_WM_HINTS, atoms._MOTIF_WM_HINTS, &[2, 0, 0, 0, 0])?;
        WmHints { input: Some(false), ..WmHints::new() }.set(&**conn, id)?;
        let (at, size) = ((place.x, place.y), (place.w, place.h));
        let sizes = WmSizeHints {
            position: Some((WmSizeHintsSpecification::UserSpecified, at.0, at.1)),
            size: Some((WmSizeHintsSpecification::UserSpecified, size.0, size.1)),
            min_size: Some(size),
            max_size: Some(size),
            ..WmSizeHints::new()
        };
        sizes.set_normal_hints(&**conn, id)?;
        Ok(())
    }

    /// Puts our picture into a window that belongs to the game's one. What reaches over its edge is cut off.
    fn put_into_other(
        &self,
        id: Window,
        look: Look,
        game: Window,
        whole: Rect,
        room: Rect,
    ) -> Result<(Window, (i32, i32))> {
        let mut part = room.common(&whole).unwrap_or(whole);
        if part == whole {
            // A window that covers a screen without panels counts as full screen, and that lifts it above all others.
            part.h -= 1;
        }
        let around = self.open(look, part, self.atoms._NET_WM_WINDOW_TYPE_UTILITY, EventMask::STRUCTURE_NOTIFY)?;
        self.give_to(around, game, part)?;
        let begins = (part.x - whole.x, part.y - whole.y);
        self.conn.reparent_window(id, around, -begins.0 as i16, -begins.1 as i16)?;
        self.conn.map_window(id)?;
        Ok((around, begins))
    }

    /// Somebody puts all windows together into one picture before they come on the screen. Old desktops can do without.
    pub fn is_composed(&self) -> bool {
        let owner = self.conn.get_selection_owner(self.atoms._NET_WM_CM_S0).ok().and_then(|owner| owner.reply().ok());
        owner.is_some_and(|owner| owner.owner != NONE)
    }

    /// Puts a window of ours above all others, or only above this one.
    pub fn raise(&self, window: Window, over: Option<Window>) -> Result<()> {
        let how = ConfigureWindowAux { sibling: over, ..ConfigureWindowAux::new().stack_mode(StackMode::ABOVE) };
        self.conn.configure_window(window, &how)?;
        Ok(())
    }

    /// Cuts a window of ours down to this part. Old desktops may not be able to let anything shine through, and then the
    /// rest of the screen would be black around our picture. None: all of it is there.
    pub fn show_only(&self, window: Window, part: Option<Rect>) -> Result<()> {
        let region = part.map_or(Ok(NONE), |_| self.conn.generate_id())?;
        if let Some(part) = part {
            self.conn.xfixes_create_region(region, &[as_x(part)])?;
        }
        self.conn.xfixes_set_window_shape_region(window, shape::SK::BOUNDING, 0, 0, region)?;
        if part.is_some() {
            self.conn.xfixes_destroy_region(region)?;
        }
        Ok(())
    }

    /// The mouse hits a window of ours only here. `holes`: except for these.
    pub fn hit_only(&self, window: Window, parts: &[(Rect, Gets)], holes: &[Rect]) -> Result<()> {
        let (all, one) = (self.conn.generate_id()?, self.conn.generate_id()?);
        self.conn.xfixes_create_region(all, &[])?;
        self.conn.xfixes_create_region(one, &[])?;
        let holes = holes.iter().map(|hole| (*hole, Gets::Game));
        for (place, gets) in parts.iter().copied().chain(holes) {
            self.conn.xfixes_set_region(one, &[as_x(place)])?;
            match gets {
                Gets::We => self.conn.xfixes_union_region(all, one, all)?,
                Gets::Game => self.conn.xfixes_subtract_region(all, one, all)?,
            };
        }
        self.conn.xfixes_set_window_shape_region(window, shape::SK::INPUT, 0, 0, all)?;
        self.conn.xfixes_destroy_region(all)?;
        self.conn.xfixes_destroy_region(one)?;
        Ok(())
    }

    /// Everything that was asked until now has happened. Other ways to the X server find it done then.
    pub fn wait(&self) -> Result<()> {
        self.conn.get_input_focus()?.reply()?;
        Ok(())
    }
}

impl Windows {
    pub fn new(x: &X) -> Result<Self> {
        let ways = Ways::new(x)?;
        let old = "the X server is too old";
        ensure!(ways.conn.extension_information(present::X11_EXTENSION_NAME)?.is_some(), "{old}: it has no Present");
        ways.conn.present_query_version(1, 0)?.reply().context(old)?;
        let kind = if x.is_of_wayland() { Kind::Inner } else { Kind::Alone };
        // Tried: Sway and labwc do not keep such a window below the program in front, and Cinnamon shows a white one. It is
        // made from GNOME's Mutter, so that one is left out too where it runs without Wayland.
        let manager = x.manager().unwrap_or_default();
        let of_gnome = ["GNOME", "Mutter"].iter().any(|name| manager.contains(name));
        let can_lie_between = if kind == Kind::Inner { manager.contains("GNOME") } else { !of_gnome };
        say!("the windows belong to {manager:?}, our picture can lie between them: {can_lie_between}");
        Ok(Self {
            ways: Arc::new(ways),
            kind,
            can_lie_between,
            xlib: Xlib::open()?,
            look: None,
            awake: false,
            holder: None,
        })
    }
    pub fn ways(&self) -> Arc<Ways> {
        self.ways.clone()
    }

    pub fn open_card(&mut self, card: Option<&str>) -> Result<EGLContext> {
        if let Some(card) = card {
            say!("the picked graphics card {card} is not used: here our picture is drawn by the desktop's own one");
        }
        let visuals = self.ways.visuals();
        // GNOME only believes a window with see-through colours that something below it can be seen, see `Above::gap`. And
        // as a window our picture is smaller than the screen, and what is around it has to be seen.
        let depths = if self.kind == Kind::Inner || self.ways.is_composed() { [32, 24] } else { [24, 32] };
        let mut why = None;
        for depth in depths {
            let opened = graphics::on_x(&self.xlib, depth == 32, |visual| visuals.get(&visual) == Some(&depth))
                .and_then(|(context, visual)| Ok((context, self.ways.look(depth, Some(visual))?)));
            match opened {
                Ok((context, look)) => {
                    self.look = Some(look);
                    return Ok(context);
                }
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(why.context("no colours for a window")?)
    }

    /// Our window over this screen. `owner`: a window of the game. Ours belongs to it then and lies right above it, not
    /// above everything, and it only fills this part of the screen.
    pub fn pane(&self, screen: &Screen, owner: Option<(Window, Rect)>) -> Result<Pane> {
        let look = self.look.context("the graphics card is not open")?;
        let hears = EventMask::ENTER_WINDOW
            | EventMask::LEAVE_WINDOW
            | EventMask::POINTER_MOTION
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE;
        let (ways, alone) = (self.ways.clone(), self.kind == Kind::Alone);
        let id = ways.open(look, place_of(screen), ways.atoms._NET_WM_WINDOW_TYPE_UTILITY, hears)?;
        let around =
            owner.map(|(game, room)| ways.put_into_other(id, look, game, place_of(screen), room)).transpose()?;
        if alone && !ways.is_composed() {
            // Our pointer moves over it as a small window. What was below that would be gone after it.
            ways.conn.composite_redirect_window(id, Redirect::AUTOMATIC)?;
        }
        let news = ways.conn.generate_id()?;
        ways.conn.present_select_input(news, id, present::EventMask::COMPLETE_NOTIFY)?.check().context("Present")?;
        Ok(Pane {
            ways,
            id,
            around,
            left: screen.corner.0,
            solid: Vec::new(),
            low: false,
            mapped: false,
            waits: alone,
            clear: look.depth == 32,
            cut: None,
        })
    }

    /// The desktop says how long nobody has touched the mouse, and then the screen gets dark.
    pub fn set_awake(&mut self, wanted: bool) {
        if std::mem::replace(&mut self.awake, wanted) == wanted {
            return;
        }
        if self.kind == Kind::Inner {
            if let Some(mut old) = self.holder.take() {
                drop(old.stdin.take());
                // It ends in a moment, and somebody has to hear that.
                thread::spawn(move || old.wait());
            }
            if wanted {
                self.holder = hold_awake().map_err(|e| say!("the screen may get dark: {e}")).ok();
            }
            return;
        }
        let conn = &self.ways.conn;
        let there = conn.extension_information(screensaver::X11_EXTENSION_NAME).ok().flatten().is_some();
        // The X server takes it back by itself when our program ends.
        if there && let Err(e) = conn.screensaver_suspend(u32::from(wanted)) {
            say!("the screen may get dark: {e}");
        }
    }

    pub fn say_goodbye(&self) {
        let _ = self.ways.wait();
    }
}

/// GNOME leaves the screen on as long as this program of its own runs, and that one waits for `cat`. `cat` ends when nobody
/// holds the other end of its pipe any more, whatever happens to us.
fn hold_awake() -> io::Result<Child> {
    Command::new("gnome-session-inhibit")
        .args(["--inhibit", "idle", "--app-id", NAME, "--reason", "a game is played", "cat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

impl Pane {
    /// The screen has another size or place now.
    pub fn stand_on(&mut self, screen: &Screen) {
        let Rect { x, y, w, h } = place_of(screen);
        self.left = x;
        let to = ConfigureWindowAux::new().x(x).y(y).width(w.max(1) as u32).height(h.max(1) as u32);
        // If that does not work, the way to the X server is broken, and others notice it too.
        let _ = self.ways.conn.configure_window(self.id, &to).map(drop);
    }

    pub fn set_regions(&mut self, regions: &Regions) {
        if let Err(e) = self.say_regions(regions) {
            say!("our window: {e:#}");
        }
    }
    fn say_regions(&mut self, regions: &Regions) -> Result<()> {
        let (x, y) = self.around.map_or((0, 0), |(_, begins)| begins);
        let shift = |part: &Rect| Rect { x: part.x - x, y: part.y - y, ..*part };
        let solid = around(shift(&regions.solid), regions.gap.as_ref().map(shift));
        // What begins above our window is cut off there, and a number for the X server is never below zero.
        let solid = solid.iter().filter_map(|part| part.common(&Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2)));
        self.solid = solid.flat_map(|part| [part.x, part.y, part.w, part.h]).map(|n| n as u32).collect();
        self.say_solid()?;
        let cut = (!self.clear || !self.ways.is_composed()).then_some(regions.solid);
        if self.cut != cut {
            self.ways.show_only(self.id, cut)?;
            self.cut = cut;
        }
        let mouse: Vec<_> = regions.mouse.iter().map(|(place, gets)| (shift(place), *gets)).collect();
        let holes: Vec<_> = regions.holes.iter().map(shift).collect();
        self.ways.hit_only(self.top(), &mouse, &holes)
    }

    /// The window that stands on the desktop: ours, or the one around it.
    pub fn top(&self) -> Window {
        self.around.map_or(self.id, |(window, _)| window)
    }
    /// The desktop decides what lies above it, and we must not.
    pub fn is_looked_after(&self) -> bool {
        self.around.is_some()
    }

    fn say_solid(&self) -> Result<()> {
        let (new, what) = (PropMode::REPLACE, self.ways.atoms._NET_WM_OPAQUE_REGION);
        let solid: &[u32] = if self.low { &[] } else { &self.solid };
        self.ways.conn.change_property32(new, self.top(), what, AtomEnum::CARDINAL, solid)?;
        Ok(())
    }

    /// Puts it right above this window. None: above all. `low`: other programs may lie above it.
    pub fn raise(&mut self, over: Option<Window>, low: bool) -> Result<()> {
        self.ways.raise(self.id, over)?;
        if std::mem::replace(&mut self.low, low) != low {
            self.say_solid()?;
            // Xfce does not paint anew what comes to light when only the order of the windows changes. But it does when a
            // window moves, even if that is back where it was before anybody could see it.
            let to = |x: i32| self.ways.conn.configure_window(self.id, &ConfigureWindowAux::new().x(x)).map(drop);
            to(self.left + 1)?;
            to(self.left)?;
        }
        Ok(())
    }

    /// The X server tells us when the screen turns the next time.
    pub fn ask_for_next(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.mapped, true) {
            self.ways.conn.map_window(self.top())?;
            if !self.is_looked_after() {
                self.ways.raise(self.id, None)?;
            }
            // The driver has its own way to the X server, and a picture that comes before the window is there gets lost.
            self.ways.wait()?;
        }
        self.ways.conn.present_notify_msc(self.id, CURRENT_TIME, 0, 1, 0)?;
        Ok(())
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.ways.conn.destroy_window(self.id).map(drop);
        if let Some((window, _)) = self.around {
            let _ = self.ways.conn.destroy_window(window).map(drop);
        }
        let _ = self.ways.conn.flush();
    }
}

fn place_of(screen: &Screen) -> Rect {
    Rect::new(screen.corner.0, screen.corner.1, screen.size.0, screen.size.1)
}

fn as_x(place: Rect) -> Rectangle {
    let long = |dots: i32| dots.clamp(0, 32767) as u16;
    Rectangle { x: place.x as i16, y: place.y as i16, width: long(place.w), height: long(place.h) }
}

/// This place without the gap in it: what is above that, below it, left and right of it.
fn around(all: Rect, gap: Option<Rect>) -> Vec<Rect> {
    let Some(gap) = gap.and_then(|gap| gap.common(&all)) else { return vec![all] };
    let parts = [
        Rect::new(all.x, all.y, all.w, gap.y - all.y),
        Rect::new(all.x, gap.bottom(), all.w, all.bottom() - gap.bottom()),
        Rect::new(all.x, gap.y, gap.x - all.x, gap.h),
        Rect::new(gap.right(), gap.y, all.right() - gap.right(), gap.h),
    ];
    parts.into_iter().filter(|part| part.w > 0 && part.h > 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_but_the_gap_is_solid() {
        let all = Rect::new(0, 0, 100, 80);
        assert_eq!(around(all, None), [all]);
        let parts = around(all, Some(Rect::new(40, 30, 2, 2)));
        assert_eq!(parts.len(), 4);
        assert_eq!(parts.iter().map(Rect::dots).sum::<i64>(), i64::from(100 * 80 - 4));
        assert!(parts.iter().all(|part| !part.contains(41.0, 31.0)));
        assert_eq!(around(all, Some(Rect::new(0, 0, 100, 10))), [Rect::new(0, 10, 100, 70)], "at the edge");
        assert_eq!(around(all, Some(Rect::new(200, 0, 5, 5))), [all], "beside it");
    }
}
