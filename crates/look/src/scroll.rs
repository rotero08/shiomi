//! Areas that scroll, with a thin bar that shows where you are.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, Corners, DispatchPhase, Div, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollHandle,
    Style, Window, canvas, div, point, prelude::*, px, quad, relative, size,
};

use crate::Painted;

/// Content that scrolls up and down inside its box.
pub fn area(id: impl Into<ElementId>, handle: &ScrollHandle, content: impl IntoElement) -> Div {
    let id = id.into();
    div()
        .relative()
        .size_full()
        .min_h_0()
        .overflow_hidden()
        .child(div().id(id.clone()).size_full().overflow_y_scroll().track_scroll(handle).child(content))
        .child(Bar { id: ElementId::NamedChild(id.into(), "bar".into()), handle: handle.clone() })
}

/// Content that takes the room it needs, and scrolls when that is more than `most`. For boxes that have no height of
/// their own, where `area` would not scroll.
pub fn area_up_to(id: impl Into<ElementId>, handle: &ScrollHandle, most: Pixels, content: impl IntoElement) -> Div {
    let id = id.into();
    div()
        .relative()
        .child(div().id(id.clone()).max_h(most).overflow_y_scroll().track_scroll(handle).child(content))
        .child(Bar { id: ElementId::NamedChild(id.into(), "bar".into()), handle: handle.clone() })
}

/// A mark between the parts of a page. When somebody asks for it, the area moves until the mark is at its top.
pub fn mark(handle: &ScrollHandle, asked: Rc<Cell<bool>>) -> impl IntoElement + use<> {
    let handle = handle.clone();
    let look = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        if asked.take() {
            let far = bounds.top() - handle.bounds().top();
            let to = (handle.offset().y - far).clamp(-handle.max_offset().y, px(0.));
            handle.set_offset(point(handle.offset().x, to));
            window.request_animation_frame();
        }
    };
    canvas(look, |_, _, _, _| {}).w_full().h(px(0.))
}

/// The bar alone, for areas that build their own content.
pub struct Bar {
    id: ElementId,
    handle: ScrollHandle,
}

impl Bar {
    pub fn new(id: impl Into<ElementId>, handle: &ScrollHandle) -> Self {
        Self { id: id.into(), handle: handle.clone() }
    }
}

const WIDE: Pixels = px(12.);
const SHORTEST: Pixels = px(34.);

#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Shape {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    /// How far the content can move for the whole free way of the thumb.
    far: Pixels,
}

impl Shape {
    fn of(handle: &ScrollHandle, bounds: Bounds<Pixels>) -> Option<Self> {
        let far = handle.max_offset().y;
        let seen = handle.bounds().size.height;
        if far <= px(1.) || seen <= px(1.) {
            return None;
        }
        let track =
            Bounds::new(point(bounds.right() - WIDE, bounds.top() + px(2.)), size(WIDE, bounds.size.height - px(4.)));
        let tall = (track.size.height * (seen / (seen + far))).max(SHORTEST).min(track.size.height);
        let part = (-handle.offset().y / far).clamp(0., 1.);
        let top = track.top() + (track.size.height - tall) * part;
        let thumb = Bounds::new(point(track.left() + px(3.), top), size(px(6.), tall));
        Some(Self { track, thumb, far })
    }
}

impl Element for Bar {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Shape, Hitbox)>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style { position: gpui::Position::Absolute, ..Style::default() };
        style.inset.top = px(0.).into();
        style.inset.right = px(0.).into();
        style.size.width = WIDE.into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        // The area beside it is already measured here, so the bar is right from the first frame on.
        let shape = Shape::of(&self.handle, bounds)?;
        Some((shape, window.insert_hitbox(shape.track, HitboxBehavior::Normal)))
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some((shape, hitbox)), Some(id)) = (state.take(), id) else { return };
        // Where inside the thumb it was taken hold of.
        let held = window.with_element_state::<Rc<Cell<Option<Pixels>>>, _>(id, |held, _| {
            let held = held.unwrap_or_default();
            (held.clone(), held)
        });
        let ink = cx.paint().ink;
        let area = self.handle.bounds();
        let inside = move |place: gpui::Point<Pixels>| area.contains(&place);
        let was_inside = window.is_window_hovered() && inside(window.mouse_position());
        // Where nobody points there is nothing to scroll, so the bar would only disturb the picture.
        let strength = if held.get().is_some() {
            0.42
        } else if hitbox.is_hovered(window) {
            0.3
        } else if was_inside {
            0.14
        } else {
            0.
        };
        if strength > 0. {
            window.paint_quad(quad(
                shape.thumb,
                Corners::all(px(3.)),
                ink.opacity(strength),
                px(0.),
                ink,
                BorderStyle::default(),
            ));
        }

        let view = window.current_view();
        let handle = self.handle.clone();
        let go = move |y: Pixels, grab: Pixels| {
            let way = (shape.track.size.height - shape.thumb.size.height).max(px(1.));
            let part = ((y - grab - shape.track.top()) / way).clamp(0., 1.);
            handle.set_offset(point(handle.offset().x, -shape.far * part));
        };
        window.on_mouse_event({
            let (held, go, hitbox) = (held.clone(), go.clone(), hitbox.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                    return;
                }
                let y = event.position.y;
                let on_thumb = y >= shape.thumb.top() && y <= shape.thumb.bottom();
                let grab = if on_thumb { y - shape.thumb.top() } else { shape.thumb.size.height * 0.5 };
                held.set(Some(grab));
                go(y, grab);
                cx.stop_propagation();
                cx.notify(view);
            }
        });
        window.on_mouse_event({
            let (held, hovered) = (held.clone(), hitbox.is_hovered(window));
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                if let Some(grab) = held.get() {
                    if event.pressed_button == Some(MouseButton::Left) {
                        go(event.position.y, grab);
                        cx.stop_propagation();
                    } else {
                        held.set(None);
                    }
                    cx.notify(view);
                } else if hitbox.is_hovered(window) != hovered || inside(event.position) != was_inside {
                    cx.notify(view);
                }
            }
        });
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && held.take().is_some() {
                cx.notify(view);
            }
        });
    }
}
