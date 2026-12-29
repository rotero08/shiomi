//! The small icon in the panel, or beside the clock. It stays when the window is closed.
use gpui::{App, Global};

use crate::{engines, main_window, store::Known, system::tray::Shown};

/// What the person wants with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Open,
    Count,
    End,
}

#[derive(Default)]
struct Icon {
    shown: Option<Shown>,
    /// It could not be shown. There is no second try before the person switches it on again.
    failed: bool,
}
impl Global for Icon {}

/// Shows or hides it, as the person wants.
pub fn begin(cx: &mut App) {
    cx.set_global(Icon::default());
    cx.observe(&cx.store_entity(), |_, cx| follow(cx)).detach();
    follow(cx);
}

pub fn is_there(cx: &App) -> bool {
    cx.global::<Icon>().shown.as_ref().is_some_and(Shown::is_seen)
}

/// It goes together with us.
pub fn end(cx: &mut App) {
    if let Some(old) = std::mem::take(cx.global_mut::<Icon>()).shown {
        old.remove();
    }
}

fn follow(cx: &mut App) {
    let settings = &cx.store().kept.settings;
    let (wanted, wait, language) = (settings.panel, settings.wait, settings.language);
    if !wanted {
        return end(cx);
    }
    let icon = cx.global::<Icon>();
    if icon.failed {
        return;
    }
    if let Some(shown) = &icon.shown {
        return shown.update(wait, language);
    }
    let (say, hear) = async_channel::unbounded();
    match Shown::new(say, wait, language) {
        Ok(shown) => cx.global_mut::<Icon>().shown = Some(shown),
        // Some desktops have no such panel. Then the app ends together with its window.
        Err(e) => {
            cx.global_mut::<Icon>().failed = true;
            return log::warn!("no icon in the panel: {e:#}");
        }
    }
    cx.spawn(async move |cx| {
        while let Ok(click) = hear.recv().await {
            cx.update(|cx| match click {
                Click::Open => main_window::to_front(cx),
                Click::Count => engines::count_down(cx),
                Click::End => crate::end(cx),
            });
        }
    })
    .detach();
}
