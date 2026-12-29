//! The main window: opened at the start, and again whenever it is wanted. Shiomi goes on without it, so that the keys
//! still work.
use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Global, Pixels, TitlebarOptions, Window, WindowBounds, WindowDecorations,
    WindowOptions, point, px, size,
};

use crate::{
    shell,
    store::{Known, keep},
    system, tray,
};

type Then = Box<dyn FnOnce(&mut Window, &mut App)>;

#[derive(Default)]
enum Main {
    #[default]
    Closed,
    /// What has to wait until the window is there.
    Opening(Vec<Then>),
    Open(AnyWindowHandle),
}
impl Global for Main {}

pub fn begin(cx: &mut App) {
    cx.set_global(Main::Closed);
    cx.on_window_closed(|cx, id| {
        if matches!(cx.global::<Main>(), Main::Open(window) if window.window_id() == id) {
            cx.set_global(Main::Closed);
            closed(cx);
        }
    })
    .detach();
}

/// Without the icon in the panel nobody could end Shiomi any more, so then it ends with its window.
fn closed(cx: &mut App) {
    cx.defer(|cx| {
        if !tray::is_there(cx) && matches!(cx.global::<Main>(), Main::Closed) {
            crate::end(cx);
        }
    });
}

/// Does something in the main window, and opens it first when it was closed.
pub fn with(cx: &mut App, then: impl FnOnce(&mut Window, &mut App) + 'static) {
    // The window may be busy with the click that led here, and can't be changed before that is done.
    cx.defer(move |cx| match std::mem::take(cx.global_mut::<Main>()) {
        Main::Open(window) => {
            cx.set_global(Main::Open(window));
            if let Err(e) = window.update(cx, |_, window, cx| then(window, cx)) {
                log::warn!("the main window did not take part: {e:#}");
            }
        }
        Main::Opening(mut waiting) => {
            waiting.push(Box::new(then));
            cx.set_global(Main::Opening(waiting));
        }
        Main::Closed => {
            cx.set_global(Main::Opening(vec![Box::new(then)]));
            open(cx);
        }
    });
}

/// Brings it to the front, for example when the person starts the app a second time.
pub fn to_front(cx: &mut App) {
    with(cx, |window, _| window.activate_window());
}

/// The size is remembered, the place is the desktop's business.
pub fn remember(window: &Window, cx: &mut App) {
    let place = window.window_bounds();
    let (now, maximised) = (place.get_bounds().size, matches!(place, WindowBounds::Maximized(_)));
    let now = (f32::from(now.width), f32::from(now.height), maximised);
    if cx.store().kept.settings.window != Some(now) {
        keep(cx, |kept| kept.settings.window = Some(now));
    }
}

/// In less room the pages can't be read any more.
const LEAST: (f32, f32) = (760., 480.);

/// The title bar lies above the pages.
const TITLE: f32 = 32.;
/// Around a window that is smaller than wished, so that it still looks like a window.
const AIR: f32 = 24.;

/// In the middle of `room`, and never bigger. Windows opens a window just as we say, even with its title bar out of reach.
fn place(wished: (f32, f32), room: Bounds<Pixels>) -> Bounds<Pixels> {
    let fits = |wished: f32, room: f32, least: f32| if wished <= room { wished } else { room - 2. * AIR }.max(least);
    let (wide, high) = (f32::from(room.size.width), f32::from(room.size.height) - TITLE);
    let (w, h) = (fits(wished.0, wide, LEAST.0), fits(wished.1, high, LEAST.1));
    let free = |room: f32, used: f32| px(((room - used) / 2.).max(0.).floor());
    Bounds::new(room.origin + point(free(wide, w), px(TITLE) + free(high, h)), size(px(w), px(h)))
}

/// Without the taskbar. Where nobody knows which screen it will be, the biggest one counts.
fn room(cx: &App) -> Option<Bounds<Pixels>> {
    let screens = cx.primary_display().map_or_else(|| cx.displays(), |screen| vec![screen]);
    let area = |room: &Bounds<Pixels>| f32::from(room.size.width) * f32::from(room.size.height);
    screens.iter().map(|screen| screen.visible_bounds()).max_by(|a, b| area(a).total_cmp(&area(b)))
}

fn open(cx: &mut App) {
    let (width, height, maximised) = cx.store().kept.settings.window.unwrap_or((1300., 860., false));
    let wished = (width.max(LEAST.0), height.max(LEAST.1));
    let middle = || Bounds::centered(None, size(px(wished.0), px(wished.1)), cx);
    let bounds = room(cx).map_or_else(middle, |room| place(wished, room));
    let options = WindowOptions {
        window_bounds: Some(if maximised { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(TitlebarOptions { title: Some("Shiomi".into()), ..Default::default() }),
        window_min_size: Some(size(px(LEAST.0), px(LEAST.1))),
        window_decorations: Some(WindowDecorations::Server),
        app_id: Some(crate::ID.into()),
        ..Default::default()
    };
    let window = cx.open_window(options, |window, cx| cx.new(|cx| shell::Shell::new(window, cx)));
    cx.spawn(async move |cx| {
        let window = window.await;
        cx.update(|cx| match window {
            Ok(window) => {
                let before = std::mem::replace(cx.global_mut::<Main>(), Main::Open(window.into()));
                cx.activate(true);
                if let Main::Opening(waiting) = before {
                    waiting.into_iter().for_each(|then| with(cx, then));
                }
            }
            Err(e) => {
                log::error!("no window: {e:#}");
                system::could_not_start(&format!("Shiomi could not open its window: {e:#}"));
                cx.set_global(Main::Closed);
                closed(cx);
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(wished: (f32, f32), room: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
        let room = Bounds::new(point(px(room.0), px(room.1)), size(px(room.2), px(room.3)));
        let Bounds { origin, size } = place(wished, room);
        (origin.x.into(), origin.y.into(), size.width.into(), size.height.into())
    }

    #[test]
    fn a_window_that_fits_keeps_its_size() {
        assert_eq!(placed((1300., 860.), (0., 0., 1920., 1032.)), (310., 102., 1300., 860.));
        // As big as the room itself, and on a second screen.
        assert_eq!(placed((1920., 1000.), (1920., 0., 1920., 1032.)), (1920., 32., 1920., 1000.));
    }

    #[test]
    fn a_window_that_does_not_fit_gets_smaller() {
        // 1920x1080 at 150 %, and the same at 125 %.
        assert_eq!(placed((1300., 860.), (0., 0., 1280., 672.)), (24., 56., 1232., 592.));
        assert_eq!(placed((1300., 860.), (0., 0., 1536., 816.)), (118., 56., 1300., 736.));
    }

    #[test]
    fn on_a_tiny_screen_the_title_bar_can_still_be_reached() {
        assert_eq!(placed((1300., 860.), (0., 48., 640., 400.)), (0., 80., 760., 480.));
    }
}
