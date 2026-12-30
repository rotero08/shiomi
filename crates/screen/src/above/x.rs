//! The desktop's X server, where the windows of a game stand that already runs. Everything that it says is untrusted,
//! and every window can be gone at any time.
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs::File,
    os::{fd::OwnedFd, unix::fs::MetadataExt},
    process::Child,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use memmap2::Mmap;
use shiocore::{Monitor, Rect};
use smithay::{
    backend::allocator::{
        Fourcc, Modifier,
        dmabuf::{Dmabuf, DmabufFlags},
    },
    utils::x11rb::X11Source,
};
use x11rb::{
    COPY_FROM_PARENT, CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    cookie::Cookie,
    errors::ReplyError,
    properties::WmSizeHints,
    protocol::{
        ErrorKind, Event,
        composite::{ConnectionExt as _, Redirect},
        damage::{self, ConnectionExt as _, ReportLevel},
        dri3::{BuffersFromPixmapReply, ConnectionExt as _},
        randr::{self, ConnectionExt as _},
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        shape::{self, ConnectionExt as _},
        shm::{self, ConnectionExt as _},
        xfixes::{ConnectionExt as _, CursorNotifyMask},
        xinput::{self, ConnectionExt as _},
        xproto::*,
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{
    desk::{Kind, Screen},
    family::{Seen, in_order},
    pictures::Picture,
    second::{self, Second},
};
use shiocore_engine::dots::Dots;

use crate::{cards, chatty, say};

/// No honest window is bigger.
const BIGGEST: i32 = 16384;
/// No desktop puts more frames around a window.
const FRAMES: usize = 6;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_CLOSE_WINDOW,
        _NET_FRAME_EXTENTS,
        _NET_SUPPORTING_WM_CHECK,
        _NET_MOVERESIZE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PING,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WORKAREA,
        UTF8_STRING,
        WM_CHANGE_STATE,
        WM_PROTOCOLS,
        WM_STATE,
        SHIOCORE_END,
        SHIOCORE_ECHO,
        _WINE_HWND_STYLE,
    }
}

pub struct X {
    conn: Arc<RustConnection>,
    root: Window,
    atoms: Atoms,
    /// A window of our own that nobody sees. It wakes the thread that waits for messages at the end.
    own: Window,
    /// What our picture is. Without Wayland other mice count, and they are held in another way.
    kind: Kind,
    /// Our picture if it is a window of the X server. 0: it is not there, or no window.
    pub cover: Window,
    /// The same, or the window around it: the one that stands on the desktop.
    pub top: Window,
    /// The windows that lay above it when we looked last.
    over: RefCell<Vec<Window>>,
    /// The mice of the X server. They move the pointer that all its programs see. With Wayland that are those of
    /// Xwayland, and they only move while the desktop's pointer is over one of its windows.
    mice: Vec<u16>,
    /// Only this one of them tells how far it was moved. The others tell where they are, as a pen does.
    steps: Option<u16>,
    /// There they were the last time, by the device that told it.
    places: HashMap<u16, (f64, f64)>,
    pointer: u16,
    /// We hold the mice, so only we move that pointer.
    taken: Option<Taken>,
    /// Some games only believe the clicks of a device. For them there is a second pointer meanwhile, see `second.rs`.
    second: Option<Second>,
    /// Its devices, until the X server has said that they are gone.
    seconds: Vec<u16>,
    /// Takes it away if we crash.
    helper: Option<Child>,
    /// Places for the pointer are counted from the corner of this window, see `begin`.
    corner: Window,
    /// Nobody sees the pointer of the game, because we draw another one.
    unshown: bool,
    /// No mouse had moved the X server's pointer yet when we gave the mice back, so it could not be shown.
    unseen: bool,
    /// While we hold the mice: the X server tells us when a game moves the pointer.
    pub tells: bool,
    /// The windows that tell us when something is drawn into them.
    watched: HashMap<Window, Drawn>,
    /// The windows that tell us when they get another title or state.
    listened: HashSet<Window>,
    /// The windows that got a picture of their own only for us, see `picture_for`.
    pictured: RefCell<HashSet<Window>>,
    /// The frames that the desktop has put windows into, and those windows, as we saw them last.
    frames: RefCell<HashMap<Window, Framed>>,
    /// Here the X server puts pictures that have to be copied.
    shared: Option<Shared>,
}

/// A window in a frame of the desktop.
#[derive(Clone, Copy)]
struct Framed {
    id: Window,
    /// Its inside, on the X server's screen.
    place: Rect,
}

/// The mice are ours.
struct Taken {
    since: Instant,
    /// Where each of them was at that time.
    places: Vec<(i32, i32)>,
}

/// How a window is drawn. Old programs draw one thing after the other, and the X server tells us about the first of
/// them. A game that uses the graphics card brings all of its picture at once.
struct Drawn {
    watch: damage::Damage,
    last: Instant,
    /// For so many pictures more this window counts as drawn in several steps.
    steps: u32,
}

/// Two signs so close together belong to one picture.
const CLOSE: Duration = Duration::from_millis(2);
/// So many pictures have to come in one go before we believe it: at the start, and after one that did not.
const TRUST: (u32, u32) = (8, 200);

impl Drawn {
    fn new(watch: damage::Damage) -> Self {
        Self { watch, last: Instant::now(), steps: TRUST.0 }
    }

    /// Something was drawn. `whole`: everything in the window at once. The answer: the picture is complete.
    fn heard(&mut self, now: Instant, whole: bool) -> bool {
        let close = now.saturating_duration_since(self.last) < CLOSE;
        self.last = now;
        self.steps = if close || !whole { TRUST.1 } else { self.steps.saturating_sub(1) };
        self.steps == 0
    }
}

/// A picture of a window that has a name of our own. It stays as it is until this is dropped.
pub struct Named {
    conn: Arc<RustConnection>,
    pixmap: Pixmap,
}

impl Drop for Named {
    fn drop(&mut self) {
        // If the way to the X server is broken, the name is gone too.
        let _ = self.conn.free_pixmap(self.pixmap).map(drop);
    }
}

/// Memory that the X server and we can read.
struct Shared {
    id: shm::Seg,
    memory: Mmap,
}

/// A copied picture, line after line, four bytes for each dot.
pub struct Copy<'a> {
    pub size: (i32, i32),
    pub format: Fourcc,
    pub bytes: &'a [u8],
}

/// One screen as the X server sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub place: Rect,
    /// Pictures a second, times 1000. Only asked for when no desktop tells it.
    rate: i32,
}

impl Part {
    pub fn as_screen(&self) -> Screen {
        let (name, corner) = (self.name.clone(), (self.place.x, self.place.y));
        Screen { output: None, name, size: (self.place.w, self.place.h), rate: self.rate, corner }
    }
    pub fn as_monitor(&self) -> Monitor {
        let (name, about) = (self.name.clone(), self.name.clone());
        Monitor { name, about, w: self.place.w, h: self.place.h, rate: f64::from(self.rate) / 1000.0 }
    }
}

impl X {
    pub fn new() -> Result<Self> {
        let (conn, screen) = RustConnection::connect(None).context("this desktop has no X server for games")?;
        let root = conn.setup().roots[screen].root;
        let old = "the X server is too old";
        for name in [composite_name(), damage::X11_EXTENSION_NAME, "XFIXES", "XInputExtension", "RANDR"] {
            ensure!(conn.extension_information(name)?.is_some(), "the X server has no {name}");
        }
        conn.composite_query_version(0, 4)?.reply().context(old)?;
        conn.damage_query_version(1, 1)?.reply().context(old)?;
        // Without this one pictures are copied, see `pictures.rs`.
        if conn.extension_information("DRI3")?.is_some() {
            conn.dri3_query_version(1, 4)?.reply().context(old)?;
        }
        conn.xfixes_query_version(5, 0)?.reply().context(old)?;
        conn.xinput_xi_query_version(2, 3)?.reply().context(old)?;
        conn.randr_query_version(1, 5)?.reply().context(old)?;
        let atoms = Atoms::new(&conn)?.reply()?;
        let own = conn.generate_id()?;
        let nothing = CreateWindowAux::new().override_redirect(1);
        conn.create_window(0, own, root, -9, -9, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &nothing)?.check()?;
        conn.xfixes_select_cursor_input(root, CursorNotifyMask::DISPLAY_CURSOR)?;
        conn.randr_select_input(root, randr::NotifyMask::SCREEN_CHANGE)?;
        let news = xinput::XIEventMask::HIERARCHY | xinput::XIEventMask::DEVICE_CHANGED;
        let mice = xinput::EventMask { deviceid: xinput::Device::ALL.into(), mask: vec![news] };
        conn.xinput_xi_select_events(root, &[mice])?;
        // The last one says when the mouse comes to one of its windows, see `real.rs`.
        let wanted = EventMask::SUBSTRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE | EventMask::LEAVE_WINDOW;
        conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(wanted))?.check()?;
        let mut x = Self {
            conn: Arc::new(conn),
            root,
            atoms,
            own,
            kind: Kind::Surface,
            cover: NONE,
            top: NONE,
            over: RefCell::default(),
            mice: Vec::new(),
            steps: None,
            places: HashMap::new(),
            pointer: 2,
            taken: None,
            second: None,
            seconds: Vec::new(),
            helper: None,
            corner: root,
            unshown: false,
            unseen: false,
            tells: false,
            watched: HashMap::new(),
            listened: HashSet::new(),
            pictured: RefCell::default(),
            frames: RefCell::default(),
            shared: None,
        };
        x.find_mice()?;
        Ok(x)
    }

    /// Now it is known what our picture is.
    pub fn begin(&mut self, kind: Kind) -> Result<()> {
        self.kind = kind;
        if kind == Kind::Inner {
            // If somebody moves the pointer while none is seen, Xwayland believes that a game turns its view, and it holds
            // the player's mouse. But only if the place is counted from the whole screen or from a window with a picture.
            let (id, nothing) = (self.conn.generate_id()?, CreateWindowAux::new().override_redirect(1));
            self.conn.create_window(0, id, self.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &nothing)?.check()?;
            self.corner = id;
        }
        self.find_mice()
    }
    /// The screen belongs to a Wayland desktop, and this X server is only there for programs that need one.
    pub fn is_of_wayland(&self) -> bool {
        // An Xwayland that is a big window with a whole old desktop in it names its screens like this.
        let own_screen =
            || self.screens().is_ok_and(|parts| parts.iter().any(|part| part.name.starts_with("XWAYLAND")));
        !self.mice.is_empty() && (std::env::var_os("WAYLAND_DISPLAY").is_some() || !own_screen())
    }

    /// Does the desktop know where the windows of this X server stand on the screen? Behind niri it is a program between
    /// the two that looks after them, and that one puts all of them into the corner.
    pub fn knows_places(&self) -> bool {
        self.manager().map_or(true, |name| name != "xwayland-satellite")
    }

    /// Brings the messages of the X server into the main loop.
    pub fn messages(&self) -> X11Source {
        X11Source::new(self.conn.clone(), self.own, self.atoms.SHIOCORE_END)
    }

    /// For `ready.rs`, which has questions of its own.
    pub fn conn(&self) -> Arc<RustConnection> {
        self.conn.clone()
    }
    pub fn root(&self) -> Window {
        self.root
    }
    pub fn own(&self) -> Window {
        self.own
    }

    /// Waits until the desktop has another window in front.
    pub fn wait_for_active(&self) -> Result<()> {
        loop {
            match self.conn.wait_for_event()? {
                Event::PropertyNotify(event) if event.atom == self.atoms._NET_ACTIVE_WINDOW => return Ok(()),
                _ => {}
            }
        }
    }

    /// Everything that was asked for goes out now.
    pub fn flush(&self) -> Result<()> {
        Ok(self.conn.flush()?)
    }

    // ---- windows ----

    /// All windows at the top that somebody could see, from the bottom to the top.
    pub fn look(&self) -> Result<Vec<Seen>> {
        let all = self.without_ours(self.conn.query_tree(self.root)?.reply()?.children);
        let framed = self.find_framed(&all)?;
        // Many questions at once, so that we wait for the X server only a few times.
        let mut first = Vec::new();
        for outer in all {
            let id = framed.get(&outer).copied().unwrap_or(outer);
            let (about, place) = (self.conn.get_window_attributes(id)?, self.conn.get_geometry(id)?);
            // Inside of a frame a window counts its place from there.
            let corner = self.conn.translate_coordinates(id, self.root, 0, 0)?;
            first.push(((outer, id), about, (place, corner), self.state(id)?));
        }
        let mut second = Vec::new();
        for ((outer, id), about, (place, corner), state) in first {
            let (Ok(about), Ok(place), Ok(corner), Ok(state)) =
                (about.reply(), place.reply(), corner.reply(), state.reply())
            else {
                continue;
            };
            let place = Rect::new(corner.dst_x.into(), corner.dst_y.into(), place.width.into(), place.height.into());
            let small = state.value32().and_then(|mut all| all.next()) == Some(3);
            let shown = about.map_state == MapState::VIEWABLE;
            if !shown && !small {
                continue;
            }
            let text = |name: Atom, kind: Atom| self.conn.get_property(false, id, name, kind, 0, 256);
            let numbers = |name: Atom, kind: AtomEnum| self.conn.get_property(false, id, name, kind, 0, 32);
            let answers = (
                text(AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())?,
                text(self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING)?,
                text(AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())?,
                numbers(AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW)?,
                numbers(self.atoms._NET_FRAME_EXTENTS, AtomEnum::CARDINAL)?,
                numbers(self.atoms._NET_WM_STATE, AtomEnum::ATOM)?,
                numbers(self.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM)?,
                WmSizeHints::get_normal_hints(&*self.conn, id)?,
            );
            second.push(((outer, id), about, place, small, answers));
        }
        let programs = self.programs(second.iter().map(|((_, id), ..)| *id)).unwrap_or_default();
        let mut seen = Vec::new();
        for ((outer, id), about, place, small, (class, title, old_title, owner, frame, state, kind, sizes)) in second {
            let (Ok(class), Ok(title), Ok(old_title)) = (class.reply(), title.reply(), old_title.reply()) else {
                continue;
            };
            let (Ok(owner), Ok(frame), Ok(state), Ok(kind)) =
                (owner.reply(), frame.reply(), state.reply(), kind.reply())
            else {
                continue;
            };
            let numbers =
                |reply: GetPropertyReply| reply.value32().map(Iterator::collect::<Vec<_>>).unwrap_or_default();
            let (state, kind, frame) = (numbers(state), numbers(kind), numbers(frame));
            let title = if title.value.is_empty() { old_title.value } else { title.value };
            let part_of_desktop = [self.atoms._NET_WM_WINDOW_TYPE_DESKTOP, self.atoms._NET_WM_WINDOW_TYPE_DOCK];
            let side = |n: usize| frame.get(n).map_or(0, |dots| (*dots).min(512) as i32);
            // Left, right, top, bottom.
            let frame = [side(0), side(1), side(2), side(3)];
            let corner = sizes.reply().ok().flatten().and_then(|sizes| sizes.win_gravity);
            seen.push(Seen {
                id,
                outer,
                place,
                class: names_of(&class.value).1,
                name: names_of(&class.value).0,
                title: String::from_utf8_lossy(&title).into_owned(),
                owner: numbers(owner).first().copied().filter(|owner| *owner != self.root).unwrap_or(0),
                free: about.override_redirect,
                input_only: about.class == WindowClass::INPUT_ONLY,
                small,
                full: state.contains(&self.atoms._NET_WM_STATE_FULLSCREEN),
                frame,
                beside: beside(corner.unwrap_or(Gravity::NORTH_WEST), frame),
                desktop: kind.iter().any(|kind| part_of_desktop.contains(kind)),
                program: programs.get(&self.client(id)).copied().unwrap_or(0),
                below: false,
            });
        }
        let framed = seen.iter().filter(|window| window.outer != window.id);
        self.frames.replace(framed.map(|w| (w.outer, Framed { id: w.id, place: w.place })).collect());
        Ok(in_order(seen))
    }

    /// Where our picture is a window, it is none of the game's. But we want to know what lies above it.
    fn without_ours(&self, mut all: Vec<Window>) -> Vec<Window> {
        if self.kind == Kind::Surface {
            return all;
        }
        let over = all.iter().position(|id| *id == self.top).map(|at| &all[at + 1..]).unwrap_or_default();
        self.over.replace(over.iter().copied().filter(|id| !self.is_ours(*id)).collect());
        all.retain(|id| !self.is_ours(*id));
        all
    }
    /// The name of what looks after the windows, for example `GNOME Shell`.
    pub fn manager(&self) -> Result<String> {
        let check = self.atoms._NET_SUPPORTING_WM_CHECK;
        let window = self.conn.get_property(false, self.root, check, AtomEnum::WINDOW, 0, 1)?.reply()?;
        let window = window.value32().and_then(|mut all| all.next()).context("nobody looks after the windows")?;
        let name = self.conn.get_property(false, window, self.atoms._NET_WM_NAME, AtomEnum::ANY, 0, 64)?.reply()?;
        Ok(String::from_utf8_lossy(&name.value).into_owned())
    }
    pub fn is_ours(&self, window: Window) -> bool {
        self.client(window) == self.client(self.own)
    }
    /// This window lies above our picture, or its frame does.
    pub fn is_over_ours(&self, window: &Seen) -> bool {
        self.over.borrow().iter().any(|id| *id == window.id || *id == window.outer)
    }

    /// KWin and most other Wayland desktops draw a window's frame themselves. GNOME, COSMIC and all old desktops make a
    /// window of their own for it and put the program's window inside, often into one more. `all`: what stands on the
    /// screen. The answer: for each such frame the window in it.
    fn find_framed(&self, all: &[Window]) -> Result<HashMap<Window, Window>> {
        let list = self.atoms._NET_CLIENT_LIST;
        let list = self.conn.get_property(false, self.root, list, AtomEnum::WINDOW, 0, 1024)?.reply()?;
        let hidden = list.value32().into_iter().flatten().filter(|id| !all.contains(id));
        let mut ways: Vec<(Window, Window)> = hidden.map(|id| (id, id)).collect();
        let mut framed = HashMap::new();
        for _ in 0..FRAMES {
            if ways.is_empty() {
                break;
            }
            let ask = |(id, at)| Ok((id, self.conn.query_tree(at)?));
            let asked: Vec<_> = ways.drain(..).map(ask).collect::<Result<_>>()?;
            for (id, answer) in asked {
                let Ok(answer) = answer.reply() else { continue };
                match answer.parent {
                    outer if all.contains(&outer) => drop(framed.insert(outer, id)),
                    NONE => {}
                    parent => ways.push((id, parent)),
                }
            }
        }
        Ok(framed)
    }

    /// The Wine of Proton leaves this sign at each of its windows.
    pub fn has_sign_of_wine(&self, window: Window) -> Result<bool> {
        let style = self.conn.get_property(false, window, self.atoms._WINE_HWND_STYLE, AtomEnum::ANY, 0, 1)?.reply()?;
        Ok(style.type_ != NONE)
    }

    fn state(&self, id: Window) -> Result<Cookie<'_, Arc<RustConnection>, GetPropertyReply>> {
        Ok(self.conn.get_property(false, id, self.atoms.WM_STATE, self.atoms.WM_STATE, 0, 1)?)
    }

    /// The window that has the keyboard. 0: none of the X server's.
    pub fn active(&self) -> Result<Window> {
        let active = self.atoms._NET_ACTIVE_WINDOW;
        let value = self.conn.get_property(false, self.root, active, AtomEnum::WINDOW, 0, 1)?.reply()?;
        Ok(value.value32().and_then(|mut all| all.next()).unwrap_or(0))
    }

    /// Does this name of a property say something about a window that we want to know?
    pub fn is_news(&self, name: Atom) -> bool {
        let ours = [
            self.atoms._NET_ACTIVE_WINDOW,
            self.atoms._NET_FRAME_EXTENTS,
            self.atoms._NET_WM_NAME,
            self.atoms._NET_WM_STATE,
            self.atoms._NET_WORKAREA,
            self.atoms.WM_STATE,
        ];
        let old = [AtomEnum::WM_CLASS, AtomEnum::WM_NAME, AtomEnum::WM_TRANSIENT_FOR].map(Atom::from);
        ours.contains(&name) || old.contains(&name)
    }

    /// These windows tell us when they change, and `drawn` also when something is drawn into them.
    pub fn watch(&mut self, known: &[Window], drawn: &[Window]) -> Result<()> {
        self.listened.retain(|id| known.contains(id));
        for id in known {
            if self.listened.insert(*id) {
                // Only without Wayland the keys tell us that another program wants the mouse, see `mice.rs`.
                let keys = if self.kind == Kind::Alone { EventMask::FOCUS_CHANGE } else { EventMask::NO_EVENT };
                let news = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE | keys);
                self.conn.change_window_attributes(*id, &news)?;
            }
        }
        for (id, watch) in self.watched.extract_if(|id, _| !drawn.contains(id)) {
            // If the window is gone, this one is gone too, and the X server complains. Nobody listens to that.
            let _ = (id, self.conn.damage_destroy(watch.watch)?);
        }
        for id in self.pictured.get_mut().extract_if(|id| !drawn.contains(id)) {
            drop(self.conn.composite_unredirect_window(id, Redirect::AUTOMATIC)?);
        }
        for id in drawn {
            if !self.watched.contains_key(id) {
                self.picture_for(*id)?;
                let watch = self.conn.generate_id()?;
                self.conn.damage_create(watch, *id, ReportLevel::NON_EMPTY)?;
                self.watched.insert(*id, Drawn::new(watch));
            }
        }
        Ok(())
    }

    /// We know that something was drawn there. The next time it is told again. The answer: this picture is complete.
    pub fn heard_drawing(&mut self, event: &damage::NotifyEvent) -> Result<bool> {
        // This can also be an old message about a window that we don't watch any more.
        let watched = self.watched.values_mut().find(|drawn| drawn.watch == event.damage);
        let Some(drawn) = watched else { return Ok(false) };
        self.conn.damage_subtract(event.damage, NONE, NONE)?;
        let (part, all) = (event.area, event.geometry);
        Ok(drawn.heard(Instant::now(), part.width >= all.width && part.height >= all.height))
    }

    /// A window that stands in a frame of the desktop has no picture of its own, only the frame has one. And on an old
    /// desktop without effects no window has one: what lies behind another one is not drawn at all. The X server makes
    /// one for us, and goes on showing the window as before. When we end, it takes that back by itself.
    fn picture_for(&self, window: Window) -> Result<()> {
        let pixmap = self.conn.generate_id()?;
        if self.conn.composite_name_window_pixmap(window, pixmap)?.check().is_ok() {
            self.conn.free_pixmap(pixmap)?;
            return Ok(());
        }
        self.conn.composite_redirect_window(window, Redirect::AUTOMATIC)?.check().context("no picture of its own")?;
        if self.pictured.borrow_mut().insert(window) && chatty() {
            say!("the window {window:#x} got a picture of its own");
        }
        Ok(())
    }

    /// The newest picture of the window gets a name, so that it stays until we have looked at it.
    pub fn name(&self, window: Window) -> Result<Named> {
        self.look_at(window, |_| Ok(())).map(|(named, ())| named)
    }
    fn look_at<T>(&self, window: Window, look: impl FnOnce(Pixmap) -> Result<T>) -> Result<(Named, T)> {
        let pixmap = self.conn.generate_id()?;
        let named = self.conn.composite_name_window_pixmap(window, pixmap)?;
        let seen = look(pixmap);
        // The answer to this one came together with the answer to `look`. So we wait only once.
        named.check().context("the window has no picture")?;
        let named = Named { conn: self.conn.clone(), pixmap };
        Ok((named, seen?))
    }

    /// The newest picture of the window, and where it lies on the graphics card.
    pub fn picture(&self, window: Window) -> Result<(Named, Picture)> {
        let (named, all) = self.look_at(window, |pixmap| self.planes(pixmap))?;
        let (size, format) = form(all.width, all.height, all.depth)?;
        ensure!(all.offsets.len() >= all.buffers.len() && all.strides.len() >= all.buffers.len(), "a broken picture");
        let place = number_of(all.buffers.first().context("an empty picture")?)?;
        let mut buffer = Dmabuf::builder(size, format, Modifier::from(all.modifier), DmabufFlags::empty());
        for (n, plane) in all.buffers.into_iter().enumerate() {
            buffer.add_plane(plane, n as u32, all.offsets[n], all.strides[n]);
        }
        Ok((named, Picture { place, dots: buffer.build().context("a broken picture")? }))
    }
    fn planes(&self, pixmap: Pixmap) -> Result<BuffersFromPixmapReply> {
        let answer = self.conn.dri3_buffers_from_pixmap(pixmap)?.reply();
        answer.context("the picture does not lie on the graphics card")
    }
    /// Where this picture of a program lies. None: it is gone.
    pub fn lies_at(&self, pixmap: Pixmap) -> Option<u64> {
        number_of(self.planes(pixmap).ok()?.buffers.first()?).ok()
    }

    /// Where the picture lies that the window has now.
    pub fn shows(&self, window: Window) -> Option<u64> {
        self.look_at(window, |pixmap| self.lies_at(pixmap).context("not on the graphics card"))
            .ok()
            .map(|(_, place)| place)
    }

    /// Where the graphics card sits that the X server works with. None: it draws without a card, or does not say.
    pub fn card(&self) -> Option<String> {
        let opened = self.conn.dri3_open(self.root, 0).ok()?.reply().ok()?;
        cards::place_of(&opened.device_fd.into())
    }

    /// Copies are not needed any more for now, and the memory for them is as big as a picture.
    pub fn stop_sharing(&mut self) -> Result<()> {
        if let Some(shared) = self.shared.take() {
            self.conn.shm_detach(shared.id)?;
        }
        Ok(())
    }

    /// The same as a copy in memory that the X server shares with us.
    pub fn copy(&mut self, named: &Named) -> Result<Copy<'_>> {
        let about = self.conn.get_geometry(named.pixmap)?.reply().context("the window has no picture")?;
        let (size, format) = form(about.width, about.height, about.depth)?;
        let long = size.0 as usize * size.1 as usize * 4;
        if let Some(small) = self.shared.take_if(|shared| shared.memory.len() < long) {
            self.conn.shm_detach(small.id)?;
        }
        let shared = match self.shared.take() {
            Some(shared) => shared,
            None => self.share(long)?,
        };
        let shared = self.shared.insert(shared);
        let (all, form, (w, h)) = (u32::MAX, ImageFormat::Z_PIXMAP.into(), (about.width, about.height));
        let copied = self.conn.shm_get_image(named.pixmap, 0, 0, w, h, all, form, shared.id, 0)?;
        let copied = copied.reply().context("the X server does not copy the picture")?;
        ensure!(copied.size as usize == long, "a picture in a strange form");
        Ok(Copy { size, format, bytes: &shared.memory[..long] })
    }

    fn share(&self, long: usize) -> Result<Shared> {
        let id = self.conn.generate_id()?;
        let file = self.conn.shm_create_segment(id, u32::try_from(long)?, false)?;
        let file = file.reply().context("the X server shares no memory with us")?.shm_fd;
        // SAFETY: only the X server writes into it, while we wait for its answer.
        let memory = unsafe { Mmap::map(&file) }.context("the memory for pictures")?;
        ensure!(memory.len() >= long, "too little memory for the picture");
        Ok(Shared { id, memory })
    }

    /// Asks the desktop to bring this window to the front, as a task bar does.
    pub fn bring_to_front(&self, window: Window) -> Result<()> {
        if chatty() {
            say!("the window {window:#x} is asked to come to the front");
        }
        self.ask_desktop(window, self.atoms._NET_ACTIVE_WINDOW, [2, CURRENT_TIME, 0, 0, 0])
    }
    /// Asks it to close, as the X in its frame does. Wine shows the game's own question then.
    pub fn close(&self, window: Window) -> Result<()> {
        self.ask_desktop(window, self.atoms._NET_CLOSE_WINDOW, [CURRENT_TIME, 2, 0, 0, 0])
    }
    pub fn make_small(&self, window: Window) -> Result<()> {
        self.ask_desktop(window, self.atoms.WM_CHANGE_STATE, [3, 0, 0, 0, 0])
    }
    fn ask_desktop(&self, window: Window, what: Atom, about: [u32; 5]) -> Result<()> {
        let message = ClientMessageEvent::new(32, window, what, about);
        let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(false, self.root, to, message)?;
        Ok(())
    }

    /// Where a window is.
    pub fn place(&self, window: Window) -> Result<Rect> {
        let (place, corner) =
            (self.conn.get_geometry(window)?, self.conn.translate_coordinates(window, self.root, 0, 0)?);
        let (place, corner) = (place.reply()?, corner.reply()?);
        Ok(Rect::new(corner.dst_x.into(), corner.dst_y.into(), place.width.into(), place.height.into()))
    }

    /// Asks the desktop to move the window. The desktop keeps the whole window where it can be seen. If it looks after
    /// the window, its inside comes to stand beside this place, see `Seen::beside`.
    pub fn move_to(&self, window: Window, (x, y): (i32, i32)) -> Result<()> {
        if chatty() {
            say!("the window {window:#x} is asked to go to {x}, {y}");
        }
        self.conn.configure_window(window, &ConfigureWindowAux::new().x(x).y(y))?;
        Ok(())
    }
    /// The same, but its title bar may also go above the screen. The desktop believes that a tool of the player asks.
    pub fn move_exactly(&self, window: Window, (x, y): (i32, i32)) -> Result<()> {
        if chatty() {
            say!("the window {window:#x} has to stand exactly at {x}, {y}");
        }
        let (inside, place, tool) = (u32::from(Gravity::STATIC), 0b11 << 8, 2 << 12);
        self.ask_desktop(window, self.atoms._NET_MOVERESIZE_WINDOW, [inside | place | tool, x as u32, y as u32, 0, 0])
    }

    /// A window of a single dot beside the screen. Nobody sees it, but the desktop notices that it came.
    pub fn tiny_window(&self, name: &str, class: &str) -> Result<Window> {
        let id = self.unseen_window()?;
        self.name_window(id, name, class)?;
        self.conn.map_window(id)?;
        Ok(id)
    }
    /// The same, but not even the desktop notices it.
    pub fn unseen_window(&self) -> Result<Window> {
        let (id, look) = (self.conn.generate_id()?, CreateWindowAux::new().override_redirect(1));
        let (kind, same) = (WindowClass::INPUT_OUTPUT, COPY_FROM_PARENT);
        self.conn.create_window(0, id, self.root, -9, -9, 1, 1, 0, kind, same, &look)?;
        Ok(id)
    }
    pub fn name_window(&self, id: Window, name: &str, class: &str) -> Result<()> {
        let (both, how) = (format!("{name}\0{class}\0"), PropMode::REPLACE);
        self.conn.change_property8(how, id, AtomEnum::WM_CLASS, AtomEnum::STRING, both.as_bytes())?;
        Ok(())
    }
    pub fn take_away(&self, own: Window) -> Result<()> {
        self.conn.destroy_window(own)?;
        Ok(())
    }

    // ---- screens ----

    pub fn screens(&self) -> Result<Vec<Part>> {
        let all = self.conn.randr_get_monitors(self.root, true)?.reply()?.monitors;
        let name = |atom: Atom| -> Result<String> {
            Ok(String::from_utf8_lossy(&self.conn.get_atom_name(atom)?.reply()?.name).into_owned())
        };
        let rates = if self.kind == Kind::Surface { HashMap::new() } else { self.rates().unwrap_or_default() };
        let part = |about: randr::MonitorInfo| {
            let place = Rect::new(about.x.into(), about.y.into(), about.width.into(), about.height.into());
            let rate = about.outputs.iter().find_map(|output| rates.get(output)).copied().unwrap_or(60_000);
            Ok(Part { name: name(about.name)?, place, rate })
        };
        all.into_iter().map(part).collect()
    }
    /// How many pictures a second each screen shows, times 1000.
    fn rates(&self) -> Result<HashMap<randr::Output, i32>> {
        let all = self.conn.randr_get_screen_resources_current(self.root)?.reply()?;
        let mut rates = HashMap::new();
        for crtc in &all.crtcs {
            let about = self.conn.randr_get_crtc_info(*crtc, all.config_timestamp)?.reply()?;
            if let Some(rate) = all.modes.iter().find(|mode| mode.id == about.mode).and_then(rate_of) {
                rates.extend(about.outputs.into_iter().map(|output| (output, rate)));
            }
        }
        Ok(rates)
    }

    /// The part of all screens that panels leave free for windows.
    pub fn room(&self) -> Result<Rect> {
        let room = self.atoms._NET_WORKAREA;
        let value = self.conn.get_property(false, self.root, room, AtomEnum::CARDINAL, 0, 4)?.reply()?;
        let all: Vec<i32> = value.value32().context("no numbers")?.map(|dots| dots.min(1 << 20) as i32).collect();
        let [x, y, w, h] = all[..] else { anyhow::bail!("the desktop does not say it") };
        Ok(Rect::new(x, y, w, h))
    }

    // ---- the mouse ----

    /// Finds the mice. They change when the last mouse is pulled out and put in again.
    pub fn find_mice(&mut self) -> Result<()> {
        // A mouse that sleeps and wakes up again is still ours, but it belongs to no pointer then. If we forgot that,
        // it would never move one again.
        let held = self.taken.take().is_some();
        if held {
            self.let_mice_go()?;
        }
        self.mice.clear();
        self.steps = None;
        // Without Wayland these are the real ones. One of them is no mouse: with that one, programs press buttons, and we
        // do so too.
        let is_mouse = |name: &[u8]| match self.kind {
            Kind::Surface | Kind::Inner => name.starts_with(b"xwayland-"),
            Kind::Alone => !name.ends_with(b"XTEST pointer"),
        };
        for device in self.conn.xinput_xi_query_device(xinput::Device::ALL)?.reply()?.infos {
            if device.enabled && device.type_ == xinput::DeviceType::SLAVE_POINTER && is_mouse(&device.name) {
                self.pointer = device.attachment;
                self.mice.push(device.deviceid);
                if device.name.starts_with(b"xwayland-relative-pointer") {
                    self.steps = Some(device.deviceid);
                }
            }
        }
        if held && self.kind == Kind::Surface {
            self.take_pointer()?;
        } else if held {
            self.take_mice()?;
        }
        Ok(())
    }
    fn let_mice_go(&self) -> Result<()> {
        for device in &self.mice {
            // If it is gone, the X server complains, and nobody listens to that.
            self.conn.xinput_xi_ungrab_device(CURRENT_TIME, *device)?;
        }
        Ok(())
    }
    pub fn is_mouse(&self, device: u16) -> bool {
        self.mice.contains(&device)
    }
    /// Did a mouse come or go? The X server says the same about our second pointer.
    pub fn is_about_mice(&mut self, news: &xinput::HierarchyEvent) -> bool {
        let gone = xinput::HierarchyMask::MASTER_REMOVED | xinput::HierarchyMask::SLAVE_REMOVED;
        let changed = || news.infos.iter().filter(|device| u32::from(device.flags) != 0);
        let ours = changed().all(|device| self.seconds.contains(&device.deviceid));
        // Later a mouse can get the same number.
        self.seconds.retain(|id| !changed().any(|device| device.deviceid == *id && device.flags.intersects(gone)));
        !ours
    }

    /// Takes the pointer of the X server away from its mice. While our picture is under the player's pointer, only we
    /// may move the one that the game sees.
    ///
    /// After that the X server believes that the pointer is hidden. The player would not see it over the game later,
    /// and their mouse would be locked as soon as the game's pointer is moved. So it has to look again.
    ///
    /// Only for games of Wine! Xwayland 26.1 crashes, and with it every program of the X server ends, if its mice are
    /// held, the game hides the pointer, and somebody moves it to a place that is counted from a window or from the
    /// pointer itself. Many programs of Linux do that. Wine counts from the corner of the whole screen, and so do we.
    pub fn take_pointer(&mut self) -> Result<()> {
        if self.taken.is_some() {
            return Ok(());
        }
        self.tells = self.used_last()?;
        self.hold_mice(xinput::XIEventMask::MOTION)?;
        let places = self.mice.iter().map(|mouse| self.place_of(*mouse)).collect::<Result<_>>()?;
        self.taken = Some(Taken { since: Instant::now(), places });
        self.look_at_pointer_again()
    }
    /// They tell us these things, and nobody else.
    fn hold_mice(&self, news: xinput::XIEventMask) -> Result<()> {
        let (how, others, news) = (GrabMode::ASYNC, xinput::GrabOwner::NO_OWNER, [u32::from(news)]);
        for mouse in &self.mice {
            let (conn, root) = (&self.conn, self.root);
            let answer = conn.xinput_xi_grab_device(root, CURRENT_TIME, NONE, *mouse, how, how, others, &news)?;
            let status = answer.reply()?.status;
            if status != GrabStatus::SUCCESS {
                self.let_mice_go()?;
                bail!("another program holds the mouse ({status:?})");
            }
        }
        Ok(())
    }

    /// The same where our picture is a window of the X server. Then nobody else tells us what the player does, so the
    /// mice have to tell everything.
    ///
    /// Under a Wayland desktop the player still sees the pointer with the look that the game gives it: Xwayland shows that
    /// of the game's own pointer. Only not at once, it has to look again as above.
    pub fn take_mice(&mut self) -> Result<()> {
        use xinput::XIEventMask as Mask;
        // The raw movements only come from a mouse that was really moved.
        let news = Mask::RAW_MOTION | Mask::MOTION | Mask::BUTTON_PRESS | Mask::BUTTON_RELEASE | Mask::ENTER;
        self.tells = self.kind == Kind::Inner;
        self.hold_mice(news)?;
        self.taken = Some(Taken { since: Instant::now(), places: Vec::new() });
        if self.kind == Kind::Inner { self.look_at_pointer_again() } else { Ok(()) }
    }
    /// Xwayland believes that a game turns its view, because the game moved its pointer while none is seen. From then on it
    /// only counts the steps of the mouse from that place on. It ends that when it has a pointer to show, 5 ms later.
    pub fn end_turning(&self) -> Result<()> {
        let (conn, how, others) = (&self.conn, GrabMode::ASYNC, xinput::GrabOwner::NO_OWNER);
        let (dot, look, pen) = (conn.generate_id()?, conn.generate_id()?, conn.generate_id()?);
        conn.create_pixmap(1, dot, self.root, 1, 1)?;
        conn.create_gc(pen, dot, &CreateGCAux::new().foreground(1))?;
        conn.poly_fill_rectangle(dot, pen, &[Rectangle { x: 0, y: 0, width: 1, height: 1 }])?;
        conn.create_cursor(look, dot, dot, 0, 0, 0, 0, 0, 0, 0, 0)?;
        let answer = conn.xinput_xi_grab_device(self.root, CURRENT_TIME, look, self.pointer, how, how, others, &[0])?;
        if answer.reply()?.status == GrabStatus::SUCCESS {
            thread::sleep(Duration::from_millis(8));
            conn.xinput_xi_ungrab_device(CURRENT_TIME, self.pointer)?;
        }
        conn.free_cursor(look)?;
        conn.free_gc(pen)?;
        conn.free_pixmap(dot)?;
        self.flush()
    }
    /// `at`: there the pointer of the X server has to be then. None: it stays where the game has it. It is put there
    /// before we let the mice go: after that Xwayland could hold the player's mouse, if the game hides its pointer.
    pub fn give_mice_back(&mut self, at: Option<(i32, i32)>) -> Result<()> {
        if self.taken.take().is_none() {
            return Ok(());
        }
        if let Some(at) = at {
            self.point(at)?;
        }
        self.let_mice_go()?;
        self.second = None;
        self.flush()
    }
    /// Puts one of the player's mice to this place while we hold it. It begins in the middle of the screen then. Only
    /// without Wayland, where they are the real ones.
    pub fn put_mouse(&self, mouse: u16, (x, y): (f64, f64)) -> Result<()> {
        let part = |at: f64| (at.clamp(-32768.0, 32767.0) * 65536.0) as i32;
        self.conn.xinput_xi_warp_pointer(NONE, self.root, 0, 0, 0, 0, part(x), part(y), mouse)?;
        self.flush()
    }
    pub fn mice(&self) -> &[u16] {
        &self.mice
    }
    /// The window of the X server that has the player's pointer while we hold the mice. 0: it is somewhere else.
    pub fn under_mice(&self) -> Result<Window> {
        for mouse in &self.mice {
            let window = self.under_mouse(Some(*mouse))?;
            if window != NONE {
                return Ok(window);
            }
        }
        Ok(NONE)
    }
    /// The same for one of them.
    pub fn under_mouse(&self, mouse: Option<u16>) -> Result<Window> {
        let Some(mouse) = mouse else { return Ok(NONE) };
        Ok(self.conn.xinput_xi_query_pointer(self.root, mouse)?.reply()?.child)
    }
    /// Is any button of the player's mouse pressed?
    pub fn is_button_held(&self) -> Result<bool> {
        let held = self.conn.query_pointer(self.root)?.reply()?.mask;
        let buttons = KeyButMask::BUTTON1 | KeyButMask::BUTTON2 | KeyButMask::BUTTON3;
        Ok(held.intersects(buttons))
    }
    /// Does the player see the pointer that the game has? If our program ends, the X server shows it again.
    pub fn show_pointer(&mut self, shown: bool) -> Result<()> {
        if self.unshown == shown {
            if shown {
                self.conn.xfixes_show_cursor(self.root)?;
            } else {
                self.conn.xfixes_hide_cursor(self.root)?;
            }
            self.unshown = !shown;
        }
        Ok(())
    }

    /// When a game moves the pointer, the X server does it in the name of the mouse that was used last. So we only hear
    /// of it when that is one of ours. After the start of the desktop it is none, until a mouse was over a window of a
    /// game.
    pub fn used_last(&self) -> Result<bool> {
        let pointer = self.conn.xinput_xi_query_device(self.pointer)?.reply()?.infos;
        Ok(pointer.iter().flat_map(|device| &device.classes).any(|part| self.is_mouse(part.sourceid)))
    }

    /// We hold it, and for so long already.
    pub fn holds_pointer(&self) -> Option<Duration> {
        self.taken.as_ref().map(|taken| taken.since.elapsed())
    }

    /// Gives the pointer back to the mice. If one of them is over another window meanwhile, the pointer goes there at
    /// once. The X server itself would only do that with the next movement, and a click before it would hit the game.
    /// `right`: the right place for the pointer when the mouse is there.
    pub fn give_pointer_back(&mut self, right: impl Fn((i32, i32)) -> (i32, i32)) -> Result<()> {
        let Some(taken) = self.taken.take() else { return Ok(()) };
        let mut moved = None;
        for (device, was) in self.mice.iter().zip(taken.places) {
            moved = moved.or(self.place_of(*device).ok().filter(|now| *now != was));
            self.conn.xinput_xi_ungrab_device(CURRENT_TIME, *device)?;
        }
        self.unseen = !self.tells;
        if let Some(at) = moved.filter(|_| !self.unseen) {
            self.point(right(at))?;
        }
        self.flush()
    }

    /// Another mouse than before moves the X server's pointer now, or the first one ever. Only now the X server knows
    /// how to show it.
    pub fn mouse_changed(&mut self) -> Result<()> {
        if self.taken.is_some() || !std::mem::take(&mut self.unseen) {
            return Ok(());
        }
        self.look_at_pointer_again()?;
        self.flush()
    }

    /// When its pointer was hidden and is shown again, the X server looks what it has to show. A pointer that the game
    /// itself hides stays hidden.
    fn look_at_pointer_again(&self) -> Result<()> {
        self.conn.xfixes_hide_cursor(self.root)?;
        self.conn.xfixes_show_cursor(self.root)?;
        Ok(())
    }

    /// Where a mouse is while we hold it. Otherwise it has no place of its own.
    fn place_of(&self, device: u16) -> Result<(i32, i32)> {
        let answer = self.conn.xinput_xi_query_pointer(self.root, device)?.reply()?;
        Ok((answer.root_x >> 16, answer.root_y >> 16))
    }

    /// Puts the pointer that the game sees to this place. It has to be counted from the corner of the whole screen, see
    /// `take_pointer`.
    pub fn point(&self, (x, y): (i32, i32)) -> Result<()> {
        // In parts of a dot, 65536 are a whole one.
        let part = |at: i32| at.clamp(-32768, 32767) << 16;
        self.conn.xinput_xi_warp_pointer(NONE, self.corner, 0, 0, 0, 0, part(x), part(y), self.pointer)?;
        self.second.as_ref().map_or(Ok(()), |second| second.put(self.corner, (x, y)))?;
        self.flush()
    }
    /// The same, but only if it still stands here. Otherwise the player has moved it meanwhile. (The X server also lets
    /// the next dot count, to the right and down. Its newer request for this, used above, forgets the right side.)
    pub fn point_from(&self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        let [x, y, new_x, new_y] = [from.0, from.1, to.0, to.1].map(short);
        self.conn.warp_pointer(self.root, self.root, x, y, 1, 1, new_x, new_y)?;
        self.flush()
    }

    /// While the mouse goes straight into the game: the X server tells us that it moved, but not where to, and that a
    /// button was pressed or let go.
    pub fn listen_to_mouse(&mut self, on: bool) -> Result<()> {
        use xinput::XIEventMask as Mask;
        self.places.clear();
        let all = Mask::RAW_MOTION | Mask::RAW_BUTTON_PRESS | Mask::RAW_BUTTON_RELEASE;
        let mask = if on { all } else { Mask::default() };
        let mice = xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] };
        self.conn.xinput_xi_select_events(self.root, &[mice])?;
        Ok(())
    }

    /// A button of the mouse is held over one of the X server's windows.
    pub fn holds_button(&self) -> Result<bool> {
        let answer = self.conn.xinput_xi_query_pointer(self.root, self.pointer)?.reply()?;
        Ok(answer.buttons.iter().any(|buttons| *buttons != 0))
    }

    /// Does a program hold the pointer? The X server only says it to somebody who wants to hold it too. If nobody does, it
    /// is ours for this one moment. Only ask while the mouse is in the game itself, see `take_pointer`.
    pub fn is_pointer_held(&self) -> Result<bool> {
        let (events, how) = (EventMask::NO_EVENT, GrabMode::ASYNC);
        let answer = self.conn.grab_pointer(false, self.root, events, how, how, NONE, NONE, CURRENT_TIME)?;
        self.conn.ungrab_pointer(CURRENT_TIME)?;
        Ok(answer.reply()?.status == GrabStatus::ALREADY_GRABBED)
    }

    /// The same for the whole keyboard.
    pub fn are_keys_held(&self) -> Result<bool> {
        let how = GrabMode::ASYNC;
        let answer = self.conn.grab_keyboard(false, self.root, CURRENT_TIME, how, how)?;
        self.conn.ungrab_keyboard(CURRENT_TIME)?;
        Ok(answer.reply()?.status == GrabStatus::ALREADY_GRABBED)
    }

    /// The X server looks once more whether a program holds the mouse in this window. It does that whenever the part of a
    /// window that the mouse can hit is set. Here nothing is added to that part, so it stays as it is.
    pub fn look_at_hold(&self, window: Window) -> Result<()> {
        let (add, part) = (shape::SO::UNION, shape::SK::INPUT);
        drop(self.conn.shape_rectangles(add, part, ClipOrdering::UNSORTED, window, 0, 0, &[])?);
        self.flush()
    }

    /// Where the pointer is, and the window at the top there.
    pub fn pointer(&self) -> Result<((i32, i32), Window)> {
        let begun = Instant::now();
        let answer = self.conn.query_pointer(self.root)?.reply()?;
        if chatty() && begun.elapsed() > Duration::from_millis(20) {
            say!("the X server took {} ms to answer", begun.elapsed().as_millis());
        }
        let at = (answer.root_x.into(), answer.root_y.into());
        Ok((at, self.found_at(at, answer.child)))
    }
    /// The X server only names the frame. If the pointer is not on the frame itself, it is over the window in it.
    fn found_at(&self, (x, y): (i32, i32), outer: Window) -> Window {
        let frames = self.frames.borrow();
        let inside = |framed: &&Framed| framed.place.contains(f64::from(x) + 0.5, f64::from(y) + 0.5);
        frames.get(&outer).filter(inside).map_or(outer, |framed| framed.id)
    }
    /// The same. But messages are read by a thread of their own, so this answer can come before an older message. That
    /// is why the X server sends us an echo right after it: when we hear that, everything older was heard before it.
    pub fn pointer_with_echo(&self) -> Result<((i32, i32), Window)> {
        let question = self.conn.query_pointer(self.root)?;
        let echo = ClientMessageEvent::new(32, self.own, self.atoms.SHIOCORE_ECHO, [0u32; 5]);
        self.conn.send_event(false, self.own, EventMask::NO_EVENT, echo)?;
        let answer = question.reply()?;
        let at = (answer.root_x.into(), answer.root_y.into());
        Ok((at, self.found_at(at, answer.child)))
    }
    pub fn is_echo(&self, message: &ClientMessageEvent) -> bool {
        message.window == self.own && message.type_ == self.atoms.SHIOCORE_ECHO
    }

    /// Does this window say that its program understands the question of `ask`?
    pub fn can_be_asked(&self, window: Window) -> Result<bool> {
        let kinds = self.conn.get_property(false, window, self.atoms.WM_PROTOCOLS, AtomEnum::ATOM, 0, 32)?.reply()?;
        Ok(kinds.value32().is_some_and(|mut kinds| kinds.any(|kind| kind == self.atoms._NET_WM_PING)))
    }
    /// Asks a window whether its program has read everything until now, see `knows.rs`.
    pub fn ask(&self, window: Window, number: u32) -> Result<()> {
        // The third part would be the window. Without that the desktop does not take the answer for one to itself.
        let about = [self.atoms._NET_WM_PING, CURRENT_TIME, NONE, number, window];
        let question = ClientMessageEvent::new(32, window, self.atoms.WM_PROTOCOLS, about);
        self.conn.send_event(false, window, EventMask::NO_EVENT, question)?;
        self.flush()
    }
    /// The answer: the same message comes back. Gives the window, and the number of the question.
    pub fn answer(&self, message: &ClientMessageEvent) -> Option<(Window, u32)> {
        let kind = message.format == 32 && message.window == self.root && message.type_ == self.atoms.WM_PROTOCOLS;
        let [what, _, _, number, window] = message.data.as_data32();
        (kind && what == self.atoms._NET_WM_PING && number != 0).then_some((window, number))
    }

    /// From now on the X server holds each press of a button, and everything that the mouse does after it, until
    /// `let_button_go`. If our program ends, it stops doing that by itself.
    pub fn hold_buttons(&self, on: bool) -> Result<()> {
        let both = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE;
        let (held, free) = (GrabMode::SYNC, GrabMode::ASYNC);
        for button in [ButtonIndex::M1, ButtonIndex::M2, ButtonIndex::M3] {
            let (conn, root, any) = (&self.conn, self.root, ModMask::ANY);
            if on {
                conn.grab_button(false, root, both, held, free, NONE, NONE, button, any)?;
            } else {
                conn.ungrab_button(button, root, any)?;
            }
        }
        self.flush()
    }
    /// While a press is held, the pointer of the X server tells nothing. But the mice that move it do.
    pub fn listen_to_mice(&mut self, on: bool) -> Result<()> {
        use xinput::XIEventMask as Mask;
        let all = Mask::RAW_MOTION | Mask::RAW_BUTTON_PRESS | Mask::RAW_BUTTON_RELEASE;
        let mask = if on { all } else { Mask::default() };
        for mouse in &self.mice {
            self.places.remove(mouse);
        }
        let one = |mouse: &u16| xinput::EventMask { deviceid: *mouse, mask: vec![mask] };
        let mice: Vec<_> = self.mice.iter().map(one).collect();
        // The X server does not like an empty list.
        if !mice.is_empty() {
            self.conn.xinput_xi_select_events(self.root, &mice)?;
        }
        self.flush()
    }
    /// How far the mouse was moved, across and down. None: only its wheel was turned.
    pub fn step(&mut self, event: &xinput::RawMotionEvent) -> Option<(f64, f64)> {
        if self.steps == Some(event.sourceid) || !self.is_mouse(event.sourceid) {
            let (x, y) = told_by(event, &event.axisvalues)?;
            return Some((x.unwrap_or(0.0), y.unwrap_or(0.0)));
        }
        let (x, y) = told_by(event, &event.axisvalues_raw)?;
        let before = self.places.get(&event.deviceid).copied();
        let last = before.unwrap_or_default();
        let now = (x.unwrap_or(last.0), y.unwrap_or(last.1));
        self.places.insert(event.deviceid, now);
        // Where the first step came from is not known.
        Some(before.map_or((0.0, 0.0), |before| (now.0 - before.0, now.1 - before.1)))
    }

    /// The press goes where it belongs, as if nobody had held it. `ours`: it stays with us, and everything until all
    /// buttons are up comes to us too.
    pub fn let_button_go(&self, ours: bool) -> Result<()> {
        self.conn.allow_events(if ours { Allow::ASYNC_POINTER } else { Allow::REPLAY_POINTER }, CURRENT_TIME)?;
        self.flush()
    }

    /// The innermost part of this window that listens to mouse buttons at this place of the screen.
    pub fn innermost(&self, window: Window, at: (i32, i32)) -> Result<Window> {
        let (mut from, mut found) = (window, window);
        // Nobody puts so many windows into each other.
        for _ in 0..64 {
            let answer = self.conn.translate_coordinates(self.root, from, short(at.0), short(at.1))?.reply()?;
            if answer.child == NONE {
                break;
            }
            from = answer.child;
            if hears(&self.conn.get_window_attributes(from)?.reply()?) {
                found = from;
            }
        }
        Ok(found)
    }

    /// Does this window only believe the clicks of a device? Then it does not listen to those that a program sends.
    pub fn is_deaf(&self, window: Window) -> Result<bool> {
        Ok(self.kind == Kind::Inner && !hears(&self.conn.get_window_attributes(window)?.reply()?))
    }
    /// While we hold the mice: from now on there is a second pointer, always where the first one is.
    pub fn add_second(&mut self) -> Result<()> {
        if self.second.is_some() || self.taken.is_none() {
            return Ok(());
        }
        let (at, _) = self.pointer()?;
        self.helper = self.helper.take().or_else(second::helper);
        let second = Second::new(self.conn.clone()).context("a second pointer")?;
        self.seconds.extend(&second.devices);
        second.put(self.corner, at)?;
        self.second = Some(second);
        self.flush()
    }
    /// Presses a button of that one if this has to be. False: it does not.
    fn press_second(&mut self, to: Window, at: (i32, i32), button: u8, down: bool) -> Result<bool> {
        let held = self.second.as_ref().is_some_and(|second| second.held.contains(&button));
        // What was pressed with it has to be let go with it, also if the window is gone.
        if !held && !(down && self.is_deaf(to)?) {
            return Ok(false);
        }
        self.add_second()?;
        let Some(second) = &mut self.second else { return Ok(false) };
        second.put(self.corner, at)?;
        second.press(button, down)?;
        self.flush()?;
        Ok(true)
    }

    /// A button of our second pointer is held.
    pub fn is_really_pressed(&self) -> bool {
        self.second.as_ref().is_some_and(|second| !second.held.is_empty())
    }

    /// Tells a window that a button was pressed or let go. `held`: the buttons that were pressed before, as X counts
    /// them. The wheel is a button too: 4 to 7.
    pub fn button(&mut self, to: Window, at: (i32, i32), button: u8, down: bool, held: u16, time: u32) -> Result<()> {
        if self.kind == Kind::Alone {
            return self.press_really(button, down);
        }
        if self.press_second(to, at, button, down)? {
            return Ok(());
        }
        let inside = self.conn.translate_coordinates(self.root, to, short(at.0), short(at.1))?.reply()?;
        let keys = u16::from(self.conn.query_pointer(self.root)?.reply()?.mask) & 0xff;
        let (kind, mask) = if down {
            (BUTTON_PRESS_EVENT, EventMask::BUTTON_PRESS)
        } else {
            (BUTTON_RELEASE_EVENT, EventMask::BUTTON_RELEASE)
        };
        let event = ButtonPressEvent {
            response_type: kind,
            detail: button,
            sequence: 0,
            time,
            root: self.root,
            event: to,
            child: NONE,
            root_x: short(at.0),
            root_y: short(at.1),
            event_x: inside.dst_x,
            event_y: inside.dst_y,
            state: KeyButMask::from(keys | held),
            same_screen: true,
        };
        self.conn.send_event(false, to, mask, event)?;
        self.flush()
    }

    /// Without Wayland the game's pointer is the only one, and a button can be pressed where it is. For all programs that
    /// is the same as a real mouse.
    fn press_really(&self, button: u8, down: bool) -> Result<()> {
        // For the left hand people let the buttons change places. We want the one that counts as this one.
        let all = self.conn.get_pointer_mapping()?.reply()?.map;
        let button = all.iter().position(|counts| *counts == button).map_or(button, |at| at as u8 + 1);
        let kind = if down { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT };
        self.conn.xtest_fake_input(kind, button, CURRENT_TIME, NONE, 0, 0, 0)?;
        self.flush()
    }

    /// Tells a window where the pointer is although it is not over it any more, because a button is held.
    pub fn motion(&self, to: Window, at: (i32, i32), held: u16, time: u32) -> Result<()> {
        if self.kind == Kind::Alone || self.is_really_pressed() {
            // It hears that by itself, because the button was really pressed.
            return Ok(());
        }
        let inside = self.conn.translate_coordinates(self.root, to, short(at.0), short(at.1))?.reply()?;
        let event = MotionNotifyEvent {
            response_type: MOTION_NOTIFY_EVENT,
            detail: Motion::NORMAL,
            sequence: 0,
            time,
            root: self.root,
            event: to,
            child: NONE,
            root_x: short(at.0),
            root_y: short(at.1),
            event_x: inside.dst_x,
            event_y: inside.dst_y,
            state: KeyButMask::from(held),
            same_screen: true,
        };
        self.conn.send_event(false, to, EventMask::POINTER_MOTION, event)?;
        self.flush()
    }

    /// A pointer can be seen over the game.
    pub fn shows_pointer(&self) -> Result<bool> {
        match self.conn.xfixes_get_cursor_image()?.reply() {
            // Nobody gets the picture of a pointer whose program is gone, for example the desktop's arrow. But it is
            // there.
            Err(ReplyError::X11Error(error)) if error.error_kind == ErrorKind::Access => Ok(true),
            picture => Ok(picture?.cursor_image.iter().any(|dot| dot >> 24 != 0)),
        }
    }
    /// The picture of the pointer over the game. None: the game shows none.
    pub fn pointer_picture(&self) -> Result<Option<Dots>> {
        let picture = self.conn.xfixes_get_cursor_image()?.reply()?;
        let (w, h) = (i32::from(picture.width), i32::from(picture.height));
        ensure!((1..=512).contains(&w) && (1..=512).contains(&h), "a pointer of {w}x{h}");
        ensure!(picture.cursor_image.len() == (w * h) as usize, "a broken pointer");
        let seen = picture.cursor_image.iter().any(|dot| dot >> 24 != 0);
        let dots = picture.cursor_image.iter().map(|dot| dot.to_le_bytes()).collect();
        Ok(seen.then(|| Dots { w, h, hot: (picture.xhot.into(), picture.yhot.into()), dots }))
    }

    // ---- programs ----

    /// The processes that these windows belong to, by the clients of the X server.
    fn programs(&self, windows: impl Iterator<Item = Window>) -> Result<HashMap<u32, u32>> {
        let ask = |window| ClientIdSpec { client: window, mask: ClientIdMask::LOCAL_CLIENT_PID };
        let answer = self.conn.res_query_client_ids(&windows.map(ask).collect::<Vec<_>>())?.reply()?;
        Ok(answer.ids.iter().filter_map(|id| Some((self.client(id.spec.client), *id.value.first()?))).collect())
    }
    /// The first part of a window's number says which client of the X server it belongs to.
    fn client(&self, window: Window) -> u32 {
        window & !self.conn.setup().resource_id_mask
    }
}

/// What a mouse tells about itself, across and down. None: only its wheel was turned.
fn told_by(event: &xinput::RawMotionEvent, values: &[xinput::Fp3232]) -> Option<(Option<f64>, Option<f64>)> {
    let mut values = values.iter().map(|value| f64::from(value.integral) + f64::from(value.frac) / 4294967296.0);
    let axes = event.valuator_mask.first().copied().unwrap_or(0);
    let mut one = |axis: u32| if axes >> axis & 1 == 1 { values.next() } else { None };
    let told = (one(0), one(1));
    (told != (None, None)).then_some(told)
}

/// Each program says which of its corners is meant when the desktop is asked for a place (ICCCM, part 4.1.2.3). For GTK
/// that is the corner of the title bar, and for Wine and SDL the one of the inside. So far beside the place the inside
/// begins. `frame`: left, right, top, bottom.
fn beside(corner: Gravity, [left, right, top, bottom]: [i32; 4]) -> (i32, i32) {
    let x = match corner {
        Gravity::STATIC | Gravity::NORTH | Gravity::SOUTH => 0,
        Gravity::CENTER => (left - right) / 2,
        Gravity::NORTH_EAST | Gravity::EAST | Gravity::SOUTH_EAST => -right,
        _ => left,
    };
    let y = match corner {
        Gravity::STATIC | Gravity::WEST | Gravity::EAST => 0,
        Gravity::CENTER => (top - bottom) / 2,
        Gravity::SOUTH_WEST | Gravity::SOUTH | Gravity::SOUTH_EAST => -bottom,
        _ => top,
    };
    (x, y)
}

/// This window listens to clicks that another program sends.
fn hears(about: &GetWindowAttributesReply) -> bool {
    about.all_event_masks.contains(EventMask::BUTTON_PRESS)
}

/// Pictures a second, times 1000.
fn rate_of(mode: &randr::ModeInfo) -> Option<i32> {
    let dots = u64::from(mode.htotal) * u64::from(mode.vtotal);
    let rate = (u64::from(mode.dot_clock) * 1000 + dots / 2).checked_div(dots)?;
    i32::try_from(rate).ok().filter(|rate| (10_000..=1_000_000).contains(rate))
}

fn composite_name() -> &'static str {
    x11rb::protocol::composite::X11_EXTENSION_NAME
}

/// The X server counts places in 16 bits.
fn short(at: i32) -> i16 {
    at.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

/// The property holds two texts with a zero behind each: the name and the class.
fn names_of(value: &[u8]) -> (String, String) {
    let mut texts = value.split(|byte| *byte == 0).filter(|text| !text.is_empty()).map(String::from_utf8_lossy);
    let name = texts.next().unwrap_or_default();
    (name.to_string(), texts.next().unwrap_or(name).into_owned())
}

/// The kernel gives every place for a picture a number of its own. It stays as long as somebody has the place open.
fn number_of(place: &OwnedFd) -> Result<u64> {
    let file = File::from(place.try_clone().context("the place of the picture")?);
    Ok(file.metadata().context("the place of the picture")?.ino())
}

/// The size of a picture and the order of its colours, if they make sense.
fn form(w: u16, h: u16, depth: u8) -> Result<((i32, i32), Fourcc)> {
    let (w, h) = (i32::from(w), i32::from(h));
    ensure!(w > 0 && h > 0 && w <= BIGGEST && h <= BIGGEST, "a picture of {w}x{h}");
    let format = match depth {
        32 => Fourcc::Argb8888,
        30 => Fourcc::Xrgb2101010,
        24 => Fourcc::Xrgb8888,
        depth => bail!("colours of {depth} bits"),
    };
    Ok(((w, h), format))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_of_the_mouse_is_read() {
        let one = |integral, frac| xinput::Fp3232 { integral, frac };
        let told = |mask, values: &[xinput::Fp3232]| {
            told_by(&xinput::RawMotionEvent { valuator_mask: vec![mask], ..Default::default() }, values)
        };
        assert_eq!(told(0b11, &[one(3, 1 << 31), one(-2, 0)]), Some((Some(3.5), Some(-2.0))));
        assert_eq!(told(0b10, &[one(7, 0)]), Some((None, Some(7.0))));
        assert_eq!(told(0b1000, &[one(15, 0)]), None, "only the wheel");
        assert_eq!(told(0b11, &[]), None);
    }

    #[test]
    fn each_program_means_another_corner() {
        let frame = [4, 6, 28, 2];
        assert_eq!(beside(Gravity::STATIC, frame), (0, 0), "Wine, SDL");
        assert_eq!(beside(Gravity::NORTH_WEST, frame), (4, 28), "GTK");
        assert_eq!(beside(Gravity::SOUTH_EAST, frame), (-6, -2));
        assert_eq!(beside(Gravity::CENTER, frame), (-1, 13));
        assert_eq!(beside(Gravity::NORTH_WEST, [0; 4]), (0, 0), "a menu has no frame");
        // A number that nobody knows counts as the usual one.
        assert_eq!(beside(Gravity::from(77u32), frame), (4, 28));
    }

    #[test]
    fn classes_are_read_from_strange_windows_too() {
        let names = |value: &[u8]| names_of(value);
        assert_eq!(names(b"game.exe\0steam_app_7\0"), ("game.exe".into(), "steam_app_7".into()));
        assert_eq!(names(b"only one"), ("only one".into(), "only one".into()));
        assert_eq!(names(b"\0\0"), Default::default());
        assert_eq!(names(b""), Default::default());
    }

    #[test]
    fn a_window_drawn_in_steps_gets_a_moment_more() {
        let (start, mut window) = (Instant::now(), Drawn::new(1));
        let mut heard = |ms: u64, whole| window.heard(start + Duration::from_millis(ms), whole);
        // A game with the graphics card.
        assert_eq!((1..=20).filter(|n| heard(n * 7, true)).count(), 13, "it is believed after eight pictures");
        // A second sign just after the first one: a picture in two steps.
        assert!(!heard(141, true) && !heard(150, true), "from now on it is not complete with the first sign");
        assert!((0..300).any(|n| heard(160 + n * 7, true)), "but not for ever");
        assert!(!heard(9000, false), "a small part never is all of it");
    }

    #[test]
    fn the_rate_of_a_screen_is_worked_out() {
        let mode = |dot_clock, htotal, vtotal| randr::ModeInfo { dot_clock, htotal, vtotal, ..Default::default() };
        assert_eq!(rate_of(&mode(148_500_000, 2200, 1125)), Some(60_000));
        assert_eq!(rate_of(&mode(173_000_000, 2576, 1120)), Some(59_963));
        assert_eq!(rate_of(&mode(0, 0, 0)), None);
        assert_eq!(rate_of(&mode(u32::MAX, 1, 1)), None, "nonsense");
    }

    #[test]
    fn strange_pictures_are_refused() {
        assert_eq!(form(1280, 720, 24).unwrap(), ((1280, 720), Fourcc::Xrgb8888));
        assert_eq!(form(1, 1, 32).unwrap().1, Fourcc::Argb8888);
        assert!(form(0, 720, 24).is_err());
        assert!(form(1280, u16::MAX, 24).is_err());
        assert!(form(1280, 720, 8).is_err());
    }
}
