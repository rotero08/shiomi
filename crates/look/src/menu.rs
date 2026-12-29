//! Menus that open beside a button. Only one is open at a time in a window, so the window's root draws it.

use std::{collections::HashMap, rc::Rc};

use gpui::{
    Anchor, App, Bounds, Context, Div, ElementId, Entity, FocusHandle, Global, KeyDownEvent, MouseButton, Pixels,
    Render, Role, ScrollHandle, SharedString, Stateful, WeakEntity, Window, WindowId, anchored, deferred, div, point,
    prelude::*, px,
};

use crate::parts::{Place, Press, pt, row};
use crate::{Icon, Painted};

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Item {
    label: SharedString,
    note: Option<SharedString>,
    icon: Option<Icon>,
    chosen: bool,
    bad: bool,
    /// `None` is a line between two groups, or a heading when it has a label.
    act: Option<Act>,
}

impl Item {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { label: label.into(), note: None, icon: None, chosen: false, bad: false, act: Some(Rc::new(act)) }
    }
    pub fn line() -> Self {
        Self { label: SharedString::default(), note: None, icon: None, chosen: false, bad: false, act: None }
    }
    pub fn title(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), ..Self::line() }
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    /// Whether it is the one with this name.
    pub fn is(&self, name: &str) -> bool {
        self.label.as_ref() == name
    }
    /// For things that take something away.
    pub fn bad(mut self) -> Self {
        self.bad = true;
        self
    }
}

struct Open {
    beside: Bounds<Pixels>,
    items: Vec<Item>,
    at: Option<usize>,
    before: Option<FocusHandle>,
}

/// Draws the open menu. The window's root owns one and puts it on top of everything.
pub struct Menus {
    open: Option<Open>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Where the list was drawn the last time.
    pub place: Place,
}

/// The menus of every window that has some.
#[derive(Default)]
struct Hosts(HashMap<WindowId, WeakEntity<Menus>>);
impl Global for Hosts {}

fn host(window: &Window, cx: &App) -> Option<Entity<Menus>> {
    cx.try_global::<Hosts>()?.0.get(&window.window_handle().window_id())?.upgrade()
}

impl Menus {
    /// The menus of this window. They go when the window goes.
    pub fn start(window: &Window, cx: &mut App) -> Entity<Self> {
        let menus = cx.new(|cx| Self {
            open: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            place: Place::default(),
        });
        let hosts = &mut cx.default_global::<Hosts>().0;
        hosts.retain(|_, menus| menus.upgrade().is_some());
        hosts.insert(window.window_handle().window_id(), menus.downgrade());
        menus
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.open.take() {
            if let Some(before) = open.before {
                window.focus(&before, cx);
            }
            cx.notify();
        }
    }

    fn pick(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let act = self.open.as_ref().and_then(|o| o.items.get(n)).and_then(|i| i.act.clone());
        if let Some(act) = act {
            self.close(window, cx);
            window.defer(cx, move |window, cx| act(window, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let real: Vec<usize> = (0..open.items.len()).filter(|n| open.items[*n].act.is_some()).collect();
        let here = open.at.and_then(|at| real.iter().position(|n| *n == at));
        let key = event.keystroke.key.as_str();
        let next = match key {
            "escape" | "tab" => return self.close(window, cx),
            "enter" | "space" => {
                if let Some(at) = open.at {
                    self.pick(at, window, cx);
                }
                return;
            }
            "down" => here.map_or(0, |n| (n + 1) % real.len().max(1)),
            "up" => here.map_or(real.len().saturating_sub(1), |n| (n + real.len() - 1) % real.len().max(1)),
            "home" => 0,
            "end" => real.len().saturating_sub(1),
            letter if letter.chars().count() == 1 => {
                let starts = |n: &usize| open.items[real[*n]].label.to_lowercase().starts_with(letter);
                let from = here.map_or(0, |n| n + 1);
                match (from..real.len()).chain(0..from).find(starts) {
                    Some(n) => n,
                    None => return,
                }
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(at) = real.get(next) {
            open.at = Some(*at);
            self.scroll.scroll_to_item(*at);
            cx.notify();
        }
    }
}

/// Opens a menu beside something. `Place` remembers where that is.
pub fn open(beside: Bounds<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut App) {
    let Some(menus) = host(window, cx) else { return };
    // Later, because the button under the pointer takes the keyboard when it is pressed.
    let host = menus.clone();
    window.defer(cx, move |window, cx| {
        host.update(cx, |menus, cx| {
            let before = window.focused(cx);
            if let Some(open) = &mut menus.open {
                open.before = before;
                window.focus(&menus.focus, cx);
            }
        })
    });
    menus.update(cx, |menus, cx| {
        let at = items.iter().position(|i| i.chosen);
        menus.scroll = ScrollHandle::new();
        if let Some(at) = at {
            menus.scroll.scroll_to_item(at);
        }
        menus.open = Some(Open { beside, items, at, before: None });
        cx.notify();
    });
}

/// Closes the open menu, if there is one. The window asks this first when Escape is pressed.
pub fn close(window: &mut Window, cx: &mut App) -> bool {
    let Some(menus) = host(window, cx).filter(|menus| menus.read(cx).is_open()) else { return false };
    menus.update(cx, |menus, cx| menus.close(window, cx));
    true
}

pub fn is_open(window: &Window, cx: &App) -> bool {
    host(window, cx).is_some_and(|menus| menus.read(cx).is_open())
}

impl Render for Menus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(open) = &self.open else { return div().into_any_element() };
        let paint = cx.paint().clone();
        let small = (paint.radius * 0.6).max(px(3.));
        let icons = open.items.iter().any(|i| i.icon.is_some());
        let ticks = open.items.iter().any(|i| i.chosen);
        // A long list of choices is easier to read when it scrolls. The things to do with a game should all be seen.
        let tallest = (window.viewport_size().height - px(24.)).min(px(if icons { 800. } else { 620. }));
        let rows =
            open.items.iter().enumerate().map(|(n, item)| {
                if item.act.is_none() {
                    return if item.label.is_empty() {
                        div().h(px(1.)).my(px(5.)).mx(px(6.)).bg(paint.line).into_any_element()
                    } else {
                        div()
                            .px(px(11.))
                            .pt(px(7.))
                            .pb(px(3.))
                            .text_size(pt(12.))
                            .text_color(paint.dim)
                            .child(item.label.clone())
                            .into_any_element()
                    };
                }
                let ink = if item.bad { paint.bad } else { paint.ink };
                row()
                    .id(n)
                    .role(Role::MenuItem)
                    .aria_label(item.label.clone())
                    .cursor_pointer()
                    .gap(px(10.))
                    .px(px(11.))
                    .py(px(7.))
                    .rounded(small)
                    .text_color(ink)
                    .when(open.at == Some(n), |s| s.bg(paint.selected))
                    .hover(|s| s.bg(paint.selected))
                    .on_click(cx.listener(move |me, _, window, cx| me.pick(n, window, cx)))
                    .when(icons, |s| match item.icon {
                        Some(icon) => s.child(icon.at(px(18.), if item.bad { paint.bad } else { paint.dim })),
                        None => s.child(div().w(px(18.)).flex_none()),
                    })
                    .child(
                        div().flex_1().min_w_0().child(item.label.clone()).children(item.note.clone().map(|note| {
                            div().text_size(pt(12.)).text_color(paint.dim).whitespace_normal().child(note)
                        })),
                    )
                    .when(ticks, |s| {
                        s.child(if item.chosen {
                            Icon::Check.at(px(17.), paint.accent).into_any_element()
                        } else {
                            div().w(px(17.)).flex_none().into_any_element()
                        })
                    })
                    .into_any_element()
            });
        let list = div()
            .id("menu")
            .track_focus(&self.focus)
            .role(Role::Menu)
            .occlude()
            .on_key_down(cx.listener(Self::key))
            .min_w(open.beside.size.width.max(px(170.)))
            .max_w(px(360.))
            .max_h(tallest)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(5.))
            .rounded(paint.radius.min(px(12.)))
            .bg(paint.solid)
            .border_1()
            .border_color(paint.line)
            .shadow_lg()
            .text_size(pt(14.))
            .children(rows.collect::<Vec<_>>());
        // As big as the window, so a click anywhere outside the menu closes it and does nothing else.
        div()
            .absolute()
            .inset_0()
            .child(
                deferred(
                    div()
                        .id("behind-menu")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .on_mouse_down(MouseButton::Left, cx.listener(|me, _, window, cx| me.close(window, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(|me, _, window, cx| me.close(window, cx))),
                )
                .with_priority(10),
            )
            .child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopLeft)
                        .attach(open.beside, Anchor::BottomLeft)
                        .offset(point(px(0.), px(5.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(div().relative().child(list).child(self.place.mark())),
                )
                .with_priority(11),
            )
            .into_any_element()
    }
}

/// A button that shows the current choice and opens a menu with the others.
pub fn picker(
    id: impl Into<ElementId>,
    name: Option<SharedString>,
    current: impl Into<SharedString>,
    cx: &App,
    items: impl Fn(&mut Window, &mut App) -> Vec<Item> + 'static,
) -> Stateful<Div> {
    let (paint, place, current) = (cx.paint(), Place::default(), current.into());
    let selected = paint.selected;
    row()
        .id(id)
        .press(cx)
        .role(Role::ComboBox)
        .aria_label(match &name {
            Some(name) => SharedString::from(format!("{name}: {current}")),
            None => current.clone(),
        })
        .relative()
        .flex_none()
        .gap(px(8.))
        .h(px(36.))
        .pl(px(12.))
        .pr(px(9.))
        .rounded(paint.radius)
        .bg(paint.hover)
        .whitespace_nowrap()
        .text_size(pt(14.))
        .hover(move |s| s.bg(selected))
        .child(place.mark())
        .children(name.map(|name| div().flex_none().text_color(paint.dim).child(name)))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(current))
        .child(Icon::Down.at(px(15.), paint.dim))
        .on_click(move |_, window, cx| {
            let items = items(window, cx);
            open(place.get(), items, window, cx)
        })
}
