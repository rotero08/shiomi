//! The window over a game. On most Wayland desktops it is a layer that lies above everything, also above full screen.
//! Elsewhere it is a window of the X server that no desktop looks after, and only its marked parts are there.
use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui::{
    App, Bounds, Pixels, Task, Window, WindowKind, bounds,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    point, px, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shiocore::View;
use uuid::Uuid;

use super::{
    way::{self, Way},
    x::{self, Server},
};
use crate::bar::marks;

/// A picture that was drawn is on the screen by then, also on a slow computer.
const EMPTY_BY_THEN: Duration = Duration::from_millis(150);

pub fn kind() -> WindowKind {
    if way::ours() == Way::X {
        return WindowKind::PopUp;
    }
    WindowKind::LayerShell(LayerShellOptions {
        namespace: "shiomi-bar".into(),
        layer: Layer::Overlay,
        anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT | Anchor::BOTTOM,
        // Over panels too, so places on the screen are the same for the game and for us.
        exclusive_zone: Some(px(-1.)),
        keyboard_interactivity: KeyboardInteractivity::None,
        ..Default::default()
    })
}

/// How the screen with this name is called in GPUI.
pub fn screen(name: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_DNS, name.as_bytes())
}

/// Where a window has to be that covers this screen. A layer counts from the corner of its screen. Of an X server GPUI
/// only knows all screens together.
pub fn covers(screen: Bounds<Pixels>, name: Option<&str>) -> Bounds<Pixels> {
    let whole = bounds(point(px(0.), px(0.)), screen.size);
    let Some(x) = x::server().filter(|_| way::ours() == Way::X) else { return whole };
    let Ok(place) = x.screen(name) else { return whole };
    let times = f32::from(screen.size.width) / x.wide.max(1.);
    let [left, top, right, bottom] = place.map(|dots| px(dots as f32 * times));
    bounds(point(left, top), size(right - left, bottom - top))
}

/// Where the game's picture stands in our window.
pub fn picture(view: &View, window: &Window) -> Bounds<Pixels> {
    let (x, y, w, h) = match way::ours() {
        Way::Layers => view.on_desktop((0., 0.)),
        Way::X => {
            let (place, scale) = (view.place, f64::from(window.scale_factor()));
            let one = |dots: i32| f64::from(dots) / scale;
            (one(place.x), one(place.y), one(place.w), one(place.h))
        }
    };
    bounds(point(px(x as f32), px(y as f32)), size(px(w as f32), px(h as f32)))
}

/// For a new window: until something is drawn, every click belongs to the game.
pub fn begin(window: &Window, screen: Option<&str>) {
    if way::ours() == Way::Layers {
        return window.set_input_region(Some(&[]));
    }
    tell_x(window, |x, id| {
        x.shape(id, &[], &[])?;
        // GPUI puts it a little beside its place.
        x.put(id, x.screen(screen)?)
    });
}

/// A click beside an open menu can be ours, so that the game does not hear it.
pub fn can_catch_all() -> bool {
    way::ours() == Way::Layers || x::server().is_some_and(Server::is_see_through)
}

fn tell_x(window: &Window, tell: impl FnOnce(&Server, u32) -> anyhow::Result<()>) {
    let handle = HasWindowHandle::window_handle(window).ok().map(|handle| handle.as_raw());
    let (Some(x), Some(RawWindowHandle::Xcb(handle))) = (x::server(), handle) else { return };
    if let Err(e) = tell(x, handle.window.get()) {
        log::warn!("the window over the game: {e:#}");
    }
}

/// Where our window takes clicks, and which parts of it are there.
#[derive(Clone, Default)]
pub struct Shape(Rc<RefCell<Told>>);

#[derive(Default)]
struct Told {
    /// What a layer knows.
    clicks: Option<Vec<Bounds<Pixels>>>,
    /// What a window of the X server shall have, in dots: the parts that are seen, and those that take the mouse.
    marks: Option<(Vec<x::Place>, Vec<x::Place>)>,
    /// The parts that it has right now.
    seen: Vec<x::Place>,
    rest: Option<Task<()>>,
}

impl Shape {
    /// `clicks`: where clicks are for us. `only_seen`: where else something of us is drawn. A layer needs no word for
    /// that.
    pub fn set(&self, window: &Window, cx: &App, clicks: &[Bounds<Pixels>], only_seen: &[Bounds<Pixels>]) {
        if way::ours() == Way::X {
            return self.set_x(window, cx, clicks, only_seen);
        }
        let mut told = self.0.borrow_mut();
        if told.clicks.as_deref() != Some(clicks) {
            window.set_input_region(Some(clicks));
            told.clicks = Some(clicks.to_vec());
        }
    }

    /// Something shall be seen again. A window of the X server without any part on the screen is not drawn at all, so one
    /// dot of it has to come back first.
    pub fn wake(&self, window: &Window) {
        let mut told = self.0.borrow_mut();
        if told.marks.take_if(|(seen, _)| seen.is_empty()).is_none() {
            return;
        }
        told.rest = None;
        if told.seen.is_empty() {
            told.seen = vec![[0, 0, 1, 1]];
            tell_x(window, |x, id| {
                x.raise(id)?;
                x.shape(id, &told.seen, &[])
            });
        }
    }

    fn set_x(&self, window: &Window, cx: &App, clicks: &[Bounds<Pixels>], only_seen: &[Bounds<Pixels>]) {
        // A shadow would be black, and so would be the place for a hint.
        let soft = can_catch_all();
        let new = (marks(window, clicks, only_seen, soft), marks(window, clicks, &[], false));
        let mut told = self.0.borrow_mut();
        if told.marks.as_ref() == Some(&new) {
            return;
        }
        let comes = !new.0.is_empty() && told.marks.as_ref().is_none_or(|(seen, _)| seen.is_empty());
        // MATE does not hear that a part is gone and leaves its last picture on the screen. So that one has to be empty
        // first, and only then the part goes. Where nothing is see-through it would be black, so there it goes at once.
        let goes: Vec<_> = told.seen.iter().filter(|part| soft && !new.0.contains(part)).copied().collect();
        told.seen = [new.0.as_slice(), &goes].concat();
        told.rest = (!goes.is_empty()).then(|| self.clone().settle(window, cx));
        tell_x(window, |x, id| {
            // The picture of the game may have come after us.
            if comes {
                x.raise(id)?
            }
            x.shape(id, &told.seen, &new.1)
        });
        told.marks = Some(new);
    }

    /// Takes away what is empty by now.
    fn settle(self, window: &Window, cx: &App) -> Task<()> {
        let window = window.window_handle();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(EMPTY_BY_THEN).await;
            let _ = window.update(cx, |_, window, _| {
                let mut told = self.0.borrow_mut();
                let Some((seen, clicks)) = told.marks.clone() else { return };
                tell_x(window, |x, id| x.shape(id, &seen, &clicks));
                told.seen = seen;
            });
        })
    }
}
