//! The mouse: from our window into the game, and the game's own pointer picture back to the desktop.
use std::time::{Duration, Instant};

use shiocore::{Rect, sizes};
use shiocore_engine::{bars::BAR, dots::Dots};
use smithay::{
    backend::{
        input::{Axis, AxisSource, ButtonState},
        renderer::utils::with_renderer_surface_state,
    },
    input::pointer::{
        AxisFrame, ButtonEvent, CursorImageStatus, CursorImageSurfaceData, MotionEvent,
        RelativeMotionEvent as InnerMotion,
    },
    reexports::wayland_server::protocol::{wl_shm::Format as InnerFormat, wl_surface::WlSurface as InnerSurface},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        compositor::with_states,
        pointer_constraints::{PointerConstraint, with_pointer_constraint},
        shm::with_buffer_contents,
    },
    xwayland::X11Surface,
};
use smithay_client_toolkit::{
    compositor::Region,
    reexports::{
        client::{
            Connection, QueueHandle,
            globals::GlobalList,
            protocol::{wl_pointer, wl_pointer::WlPointer, wl_seat::WlSeat, wl_surface::WlSurface},
        },
        protocols::wp::{
            pointer_constraints::zv1::client::{
                zwp_confined_pointer_v1::ZwpConfinedPointerV1, zwp_locked_pointer_v1::ZwpLockedPointerV1,
                zwp_pointer_constraints_v1::Lifetime,
            },
            relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1,
        },
    },
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{AxisScroll, BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler},
        pointer_constraints::{PointerConstraintsHandler, PointerConstraintsState},
        relative_pointer::{RelativeMotionEvent, RelativePointerHandler, RelativePointerState},
    },
    shell::WaylandSurface,
};

use crate::{
    host::Host,
    pointer::{ARROW, Look, Sprite},
    say,
    state::State,
    windows::Under,
};

pub struct Mouse {
    pub sprite: Sprite,
    seat: Option<WlSeat>,
    relative: RelativePointerState,
    motion: Option<ZwpRelativePointerV1>,
    constraints: PointerConstraintsState,
    hold: Option<Hold>,
    /// Of the last pressed button.
    pressed: u32,
    inside: bool,
    /// Inside our window, in dots of the screen.
    pub at: (f64, f64),
    /// The game got something new about the pointer, but not yet the sign that this was all.
    unframed: bool,
    /// The hand moved the mouse, but it did not go anywhere since: it is at the edge of the screen.
    pushed: bool,
    /// Buttons that the game believes to be pressed.
    buttons: Vec<u32>,
    /// A small box of the game that is moved by its title bar, and where the pointer holds it.
    dragged: Option<(X11Surface, (f64, f64))>,
    /// The X of a small box was pressed. It counts when the button is let go on it too.
    closing: Option<X11Surface>,
    status: CursorImageStatus,
    /// The game changed the picture, and it must be read again.
    redrawn: bool,
}

/// The game holds the pointer.
enum Hold {
    /// It may not leave this part of our window.
    Kept(ZwpConfinedPointerV1, Rect),
    /// It does not move at all, only its steps are counted. 3D games turn the view with it.
    Locked(ZwpLockedPointerV1),
}

impl Mouse {
    pub fn new(globals: &GlobalList, qh: &QueueHandle<State>, sprite: Sprite) -> Self {
        Self {
            sprite,
            seat: None,
            relative: RelativePointerState::bind(globals, qh),
            motion: None,
            constraints: PointerConstraintsState::bind(globals, qh),
            hold: None,
            pressed: 0,
            inside: false,
            at: (0.0, 0.0),
            unframed: false,
            pushed: false,
            buttons: Vec::new(),
            dragged: None,
            closing: None,
            status: CursorImageStatus::default_named(),
            redrawn: false,
        }
    }

    /// Is this surface the picture of the game's pointer?
    pub fn is_picture(&self, surface: &InnerSurface) -> bool {
        matches!(&self.status, CursorImageStatus::Surface(own) if own == surface)
    }
    pub fn picture_surface(&self) -> Option<InnerSurface> {
        match &self.status {
            CursorImageStatus::Surface(surface) => Some(surface.clone()),
            _ => None,
        }
    }
    pub fn holds_something(&self) -> bool {
        !self.buttons.is_empty() || self.dragged.is_some()
    }
    fn let_go(&mut self) {
        match self.hold.take() {
            Some(Hold::Kept(by, _)) => by.destroy(),
            Some(Hold::Locked(by)) => by.destroy(),
            None => {}
        }
    }
}

/// Reads the picture of the game's pointer. It always lies in ordinary memory.
fn read_picture(surface: &InnerSurface) -> Option<Dots> {
    let hot = with_states(surface, |states| {
        let hot = states.data_map.get::<CursorImageSurfaceData>()?.lock().ok()?.hotspot;
        Some((hot.x, hot.y))
    })?;
    let buffer = with_renderer_surface_state(surface, |state| state.buffer().cloned())??;
    let read = |memory: *const u8, len: usize, about: smithay::wayland::shm::BufferData| {
        let (w, h) = (about.width, about.height);
        let fits = (1..=512).contains(&w) && (1..=512).contains(&h) && about.stride >= w * 4 && about.offset >= 0;
        if !fits || about.offset as usize + about.stride as usize * h as usize > len {
            return None;
        }
        let solid = about.format == InnerFormat::Xrgb8888;
        if !solid && about.format != InnerFormat::Argb8888 {
            return None;
        }
        let mut dots = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let start = about.offset as usize + y * about.stride as usize + x * 4;
                // SAFETY: `start + 4` was checked against the length above.
                let mut dot = unsafe { memory.add(start).cast::<[u8; 4]>().read_unaligned() };
                if solid {
                    dot[3] = 255;
                }
                dots.push(dot);
            }
        }
        Some(Dots { w, h, hot, dots })
    };
    with_buffer_contents(&buffer, read).ok()?
}

impl State {
    fn scale(&self) -> f64 {
        self.own.shown.as_ref().map_or(1.0, |shown| shown.scale)
    }

    /// The point of the game's screen under the pointer. Beside the picture it is the nearest one at its edge.
    fn in_game(&self) -> Option<(f64, f64)> {
        let layout = self.layout.as_ref()?;
        // The middle of the dot under the pointer counts, not its corner. So the pointer is never more than half a dot
        // of the game off. Our window can stand between two dots of the screen, that is why the place is cut off first.
        // Games only know whole dots.
        let at = (self.own.mouse.at.0.floor() + 0.5, self.own.mouse.at.1.floor() + 0.5);
        let at = sizes::into_game(&layout.place, (layout.area.w, layout.area.h), at);
        Some((at.0.floor() + f64::from(layout.area.x), at.1.floor() + f64::from(layout.area.y)))
    }

    /// Tells the game where the pointer is now.
    pub fn point(&mut self, time: u32) {
        let Some(at) = self.in_game() else { return };
        if let Some((window, hold)) = self.own.mouse.dragged.clone() {
            self.drag(&window, (at.0 - hold.0, at.1 - hold.1));
            return;
        }
        let under = self.window_under(at);
        let event = MotionEvent { location: at.into(), serial: SERIAL_COUNTER.next_serial(), time };
        let pointer = self.game.pointer.clone();
        let before = pointer.current_focus();
        pointer.motion(self, under.clone(), &event);
        // A window that the pointer comes to only hears that it is there now. The X server adds the last step of the mouse
        // to that place, as in `stay`, unless it hears the place itself too.
        if self.own.mouse.pushed && pointer.current_focus() != before {
            pointer.motion(self, under, &event);
        }
        (self.own.mouse.unframed, self.own.mouse.pushed) = (true, false);
    }

    /// While the hand pushes the mouse against the edge of the screen, the game's X server goes on adding its steps to
    /// the place of the pointer. The next click would go there, and that can be beside the game.
    fn stay(&mut self, time: u32) {
        if self.own.mouse.pushed && self.own.mouse.hold.is_none() {
            self.point(time);
            self.end_pointer_frame();
        }
    }

    fn window_under(&self, at: (f64, f64)) -> Option<(InnerSurface, Point<f64, Logical>)> {
        match self.windows.under(at)? {
            Under::Window(piece) => Some((piece.surface, (f64::from(piece.place.x), f64::from(piece.place.y)).into())),
            Under::Bar { .. } => None,
        }
    }

    /// Something changed under the pointer: a box opened or closed, or the picture has another size. The next click
    /// must reach what the player sees, even if the mouse does not move before.
    pub fn point_again(&mut self) {
        let Some(at) = self.in_game().filter(|_| self.own.mouse.inside && !self.own.mouse.holds_something()) else {
            return;
        };
        let (pointer, under) = (&self.game.pointer, self.window_under(at).map(|(surface, _)| surface));
        if pointer.current_focus() != under || (under.is_some() && pointer.current_location() != at.into()) {
            let time = self.time();
            self.point(time);
        }
    }

    /// Tells the game that this was all for now. The X server keeps back everything until then, and would mix it with
    /// the next message: a click would land where the pointer was before.
    pub fn end_pointer_frame(&mut self) {
        if std::mem::take(&mut self.own.mouse.unframed) {
            self.game.pointer.clone().frame(self);
        }
    }

    /// A small box follows the pointer at its title bar.
    fn drag(&mut self, window: &X11Surface, (x, y): (f64, f64)) {
        let Some(layout) = &self.layout else { return };
        let (area, mut own) = (layout.area, window.geometry());
        let one = |at: f64, long: i32, start: i32, room: i32| (at.round() as i32).min(start + room - long).max(start);
        own.loc.x = one(x, own.size.w, area.x, area.w);
        own.loc.y = one(y, own.size.h, area.y + BAR, area.h - BAR);
        if own != window.geometry() {
            let _ = window.configure(own);
            self.core.draw.fresh = true;
        }
    }

    /// The game itself asked to be moved at this box.
    pub fn start_dragging(&mut self, window: X11Surface) {
        let Some(at) = self.in_game() else { return };
        let own = window.geometry().loc;
        self.release_buttons();
        self.own.mouse.dragged = Some((window, (at.0 - f64::from(own.x), at.1 - f64::from(own.y))));
    }

    /// The desktop moves our window with the pointer, as if the player pulled at its title bar.
    pub fn move_own_window(&mut self) {
        let mouse = &self.own.mouse;
        if let (Some(shown), Some(seat)) = (&self.own.shown, &mouse.seat)
            && !shown.full()
        {
            shown.window.move_(seat, mouse.pressed);
        }
    }

    fn press(&mut self, button: u32, time: u32) {
        self.touched = Some(Instant::now());
        let (Some(layout), Some(at)) = (&self.layout, self.in_game()) else { return };
        if self.own.mouse.buttons.is_empty() {
            // Beside the picture there is no game.
            if !layout.place.contains(self.own.mouse.at.0, self.own.mouse.at.1) {
                return;
            }
            match self.windows.under(at) {
                Some(Under::Bar { window, close }) => {
                    if button == BTN_LEFT {
                        self.bring_to_front(&window);
                        if close { self.own.mouse.closing = Some(window) } else { self.start_dragging(window) }
                    }
                    return;
                }
                Some(Under::Window(piece)) if !piece.window.is_override_redirect() => {
                    self.bring_to_front(&piece.window)
                }
                _ => {}
            }
        }
        self.own.mouse.buttons.push(button);
        self.send_button(button, ButtonState::Pressed, time);
    }

    fn release(&mut self, button: u32, time: u32) {
        if button == BTN_LEFT {
            if self.own.mouse.dragged.take().is_some() {
                self.point(time);
                return;
            }
            if let Some(window) = self.own.mouse.closing.take() {
                let under = self.in_game().and_then(|at| self.windows.under(at));
                if matches!(under, Some(Under::Bar { window: same, close: true }) if same == window) {
                    let _ = window.close();
                }
                return;
            }
        }
        // The game only hears about buttons whose press it heard.
        if let Some(n) = self.own.mouse.buttons.iter().position(|old| *old == button) {
            self.own.mouse.buttons.remove(n);
            self.send_button(button, ButtonState::Released, time);
            // While a button is held, everything belongs to the window where it was pressed.
            self.core.changed |= self.own.mouse.buttons.is_empty();
        }
    }

    fn send_button(&mut self, button: u32, state: ButtonState, time: u32) {
        let event = ButtonEvent { button, state, serial: SERIAL_COUNTER.next_serial(), time };
        self.game.pointer.clone().button(self, &event);
        self.own.mouse.unframed = true;
    }

    /// No button may stay pressed in the game when the pointer is gone.
    fn release_buttons(&mut self) {
        let time = self.time();
        for button in std::mem::take(&mut self.own.mouse.buttons) {
            self.send_button(button, ButtonState::Released, time);
        }
        self.own.mouse.dragged = None;
        self.own.mouse.closing = None;
    }

    fn wheel(&mut self, time: u32, across: &AxisScroll, down: &AxisScroll, source: Option<wl_pointer::AxisSource>) {
        let source = match source {
            Some(wl_pointer::AxisSource::Finger) => AxisSource::Finger,
            Some(wl_pointer::AxisSource::Continuous) => AxisSource::Continuous,
            Some(wl_pointer::AxisSource::WheelTilt) => AxisSource::WheelTilt,
            _ => AxisSource::Wheel,
        };
        let mut frame = AxisFrame::new(time).source(source);
        for (axis, scroll) in [(Axis::Horizontal, across), (Axis::Vertical, down)] {
            // Older desktops only count whole steps.
            let steps = if scroll.value120 != 0 { scroll.value120 } else { scroll.discrete * 120 };
            let amount = if scroll.absolute != 0.0 { scroll.absolute } else { f64::from(steps) * 15.0 / 120.0 };
            if amount != 0.0 {
                frame = frame.value(axis, amount);
            }
            if steps != 0 {
                frame = frame.v120(axis, steps);
            }
            if scroll.stop {
                frame = frame.stop(axis);
            }
        }
        self.game.pointer.clone().axis(self, frame);
        self.own.mouse.unframed = true;
    }

    /// The game chose another picture for its pointer.
    pub fn pointer_picture(&mut self, status: CursorImageStatus) {
        if self.own.mouse.status != status {
            self.own.mouse.status = status;
            self.pointer_picture_changed();
        }
    }

    /// The game drew its pointer again.
    pub fn pointer_picture_changed(&mut self) {
        self.own.mouse.redrawn = true;
        self.game_waits = true;
    }

    /// Hides the pointer after a while without a move, if the player wants that.
    pub fn pointer_to_sleep(&mut self) -> Option<Duration> {
        let mouse = &mut self.own.mouse;
        mouse.inside.then(|| mouse.sprite.time_to_sleep(&self.core.wish.pointer)).flatten()
    }

    /// Gives the desktop's pointer the look that belongs to the place where it is. Only the main loop may call this:
    /// while Smithay tells us about the pointer it keeps it locked, and a question about the pointer would then wait
    /// forever.
    pub fn dress_pointer(&mut self) {
        let (scale, times) = (self.scale(), self.layout.as_ref().map_or(1.0, |layout| layout.times()));
        let on_picture =
            self.layout.as_ref().is_some_and(|l| l.place.contains(self.own.mouse.at.0, self.own.mouse.at.1));
        let on_game = self.game.pointer.current_focus().is_some();
        let mouse = &mut self.own.mouse;
        if std::mem::take(&mut mouse.redrawn) {
            mouse.sprite.set_picture(mouse.picture_surface().as_ref().and_then(read_picture));
        }
        if !mouse.inside {
            return;
        }
        let held = matches!(mouse.hold, Some(Hold::Locked(_))) || !mouse.buttons.is_empty();
        let look = match &mouse.status {
            _ if !held && !(on_picture && on_game) => ARROW,
            CursorImageStatus::Hidden => Look::Nothing,
            CursorImageStatus::Named(_) => ARROW,
            CursorImageStatus::Surface(_) if mouse.sprite.has_picture() => Look::Picture,
            CursorImageStatus::Surface(_) => Look::Nothing,
        };
        mouse.sprite.wear(look, &mut self.own.pool, &self.core.wish.pointer, times, scale);
    }

    /// Passes it on to the desktop when the game holds the pointer, and when it lets go of it.
    pub fn hold_pointer(&mut self) {
        enum Wanted {
            Kept(Rect),
            Locked,
        }
        let pointer = self.game.pointer.clone();
        let asked = pointer.current_focus().filter(|_| self.active).and_then(|surface| {
            let locked = with_pointer_constraint(&surface, &pointer, |held| {
                let held = held?;
                if !held.is_active() {
                    held.activate();
                }
                Some(matches!(&*held, PointerConstraint::Locked(_)))
            })?;
            if locked { Some(Wanted::Locked) } else { self.place_in_window(&surface).map(Wanted::Kept) }
        });
        match (&self.own.mouse.hold, &asked) {
            (None, None) | (Some(Hold::Locked(_)), Some(Wanted::Locked)) => return,
            (Some(Hold::Kept(_, old)), Some(Wanted::Kept(new))) if old == new => return,
            _ => {}
        }
        self.own.mouse.let_go();
        let (Some(asked), Some(shown), Some(outer)) = (asked, &self.own.shown, self.own.mouse.sprite.pointer.clone())
        else {
            return;
        };
        let (surface, qh) = (shown.window.wl_surface(), &self.own.qh);
        let constraints = &self.own.mouse.constraints;
        self.own.mouse.hold = match asked {
            Wanted::Locked => {
                constraints.lock_pointer(surface, &outer, None, Lifetime::Persistent, qh).ok().map(Hold::Locked)
            }
            Wanted::Kept(place) => Region::new(&self.own.compositor).ok().and_then(|region| {
                region.add(place.x, place.y, place.w, place.h);
                let region = Some(region.wl_region());
                let by = constraints.confine_pointer(surface, &outer, region, Lifetime::Persistent, qh).ok()?;
                Some(Hold::Kept(by, place))
            }),
        };
    }

    /// Where a window of the game stands inside ours, in dots of the desktop.
    fn place_in_window(&self, surface: &InnerSurface) -> Option<Rect> {
        let layout = self.layout.as_ref()?;
        let piece = self.windows.pieces(self.windows.main()?).into_iter().find(|piece| piece.surface == *surface)?;
        let place = piece.place.common(&layout.area)?;
        let scale = self.scale();
        let at = |x: i32, y: i32| {
            let at = (f64::from(x - layout.area.x), f64::from(y - layout.area.y));
            let at = sizes::out_of_game(&layout.place, (layout.area.w, layout.area.h), at);
            (at.0 / scale, at.1 / scale)
        };
        let (left, top) = at(place.x, place.y);
        let (right, bottom) = at(place.right(), place.bottom());
        let (x, y) = (left.ceil() as i32, top.ceil() as i32);
        Some(Rect::new(x, y, (right.floor() as i32 - x).max(1), (bottom.floor() as i32 - y).max(1)))
    }

    /// The game wants the pointer at this place when it lets go of it.
    pub fn pointer_wanted_at(&mut self, surface: &InnerSurface, at: Point<f64, Logical>) {
        let (Some(layout), Some(main)) = (&self.layout, self.windows.main()) else { return };
        let Some(piece) = self.windows.pieces(main).into_iter().find(|piece| piece.surface == *surface) else { return };
        // From the middle of the game's dot to the dot of the screen whose middle is there.
        let middle = |start: i32, at: f64| f64::from(start) + at + 0.5;
        let at = (middle(piece.place.x - layout.area.x, at.x), middle(piece.place.y - layout.area.y, at.y));
        let at = sizes::out_of_game(&layout.place, (layout.area.w, layout.area.h), at);
        let at = (at.0 - 0.5, at.1 - 0.5);
        let scale = self.scale();
        if let (Some(Hold::Locked(by)), Some(shown)) = (&self.own.mouse.hold, &self.own.shown) {
            by.set_cursor_position_hint(at.0 / scale, at.1 / scale);
            // The desktop takes it over with the next commit, and that must come before it is let go.
            shown.window.wl_surface().commit();
            self.own.mouse.at = at;
        }
    }

    fn outer_pointer_gone(&mut self) {
        self.release_buttons();
        self.own.mouse.let_go();
        self.own.mouse.inside = false;
        let time = self.time();
        let location = self.game.pointer.current_location();
        let event = MotionEvent { location, serial: SERIAL_COUNTER.next_serial(), time };
        self.game.pointer.clone().motion(self, None, &event);
        self.own.mouse.unframed = true;
    }
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        let ours = |event: &&PointerEvent| {
            self.own.shown.as_ref().is_some_and(|shown| *shown.window.wl_surface() == event.surface)
        };
        let events: Vec<_> = events.iter().filter(ours).cloned().collect();
        for event in &events {
            if crate::chatty() {
                say!("mouse {:?} at {:?}, in the game {:?}", event.kind, event.position, self.in_game());
            }
            let scale = self.scale();
            let at = (event.position.0 * scale, event.position.1 * scale);
            match &event.kind {
                PointerEventKind::Enter { serial } => {
                    let mouse = &mut self.own.mouse;
                    (mouse.inside, mouse.at) = (true, at);
                    mouse.sprite.came(*serial);
                    mouse.sprite.moved();
                    let time = self.time();
                    self.point(time);
                }
                PointerEventKind::Leave { .. } => self.outer_pointer_gone(),
                PointerEventKind::Motion { time } => {
                    self.own.mouse.at = at;
                    self.own.mouse.sprite.moved();
                    self.point(*time);
                }
                PointerEventKind::Press { time, button, serial } => {
                    (self.own.mouse.pressed, self.own.last_serial) = (*serial, *serial);
                    self.stay(*time);
                    self.press(*button, *time);
                }
                PointerEventKind::Release { time, button, .. } => {
                    self.stay(*time);
                    self.release(*button, *time);
                }
                PointerEventKind::Axis { time, horizontal, vertical, source } => {
                    self.stay(*time);
                    self.wheel(*time, horizontal, vertical, *source);
                }
            }
        }
        self.end_pointer_frame();
        let mouse = &self.own.mouse;
        let free = mouse.inside && !mouse.holds_something();
        self.tell_edge(free.then_some(mouse.at));
    }
}

impl RelativePointerHandler for State {
    fn relative_pointer_motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpRelativePointerV1,
        _: &WlPointer,
        event: RelativeMotionEvent,
    ) {
        // Programs that count the steps of the mouse get exactly what they would get without us.
        let pointer = self.game.pointer.clone();
        let Some(surface) = pointer.current_focus() else { return };
        let steps =
            InnerMotion { delta: event.delta.into(), delta_unaccel: event.delta_unaccel.into(), utime: event.utime };
        pointer.relative_motion(self, Some((surface, Point::default())), &steps);
        (self.own.mouse.unframed, self.own.mouse.pushed) = (true, true);
        // A pointer that is held has no other messages, and the X server only keeps the last step.
        if matches!(self.own.mouse.hold, Some(Hold::Locked(_))) {
            self.end_pointer_frame();
        }
    }
}

impl PointerConstraintsHandler for State {
    fn confined(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpConfinedPointerV1,
        _: &WlSurface,
        _: &WlPointer,
    ) {
    }
    fn unconfined(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpConfinedPointerV1,
        _: &WlSurface,
        _: &WlPointer,
    ) {
    }
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpLockedPointerV1, _: &WlSurface, _: &WlPointer) {}
    fn unlocked(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpLockedPointerV1,
        _: &WlSurface,
        _: &WlPointer,
    ) {
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.own.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, what: Capability) {
        if what == Capability::Keyboard && self.keyboard.outer.is_none() {
            self.own.clipboard.use_seat(&seat, qh);
            match self.own.seats.get_keyboard(qh, &seat, None) {
                Ok(keyboard) => self.keyboard.outer = Some(keyboard),
                Err(e) => say!("the keyboard: {e}"),
            }
        }
        if what == Capability::Pointer && self.own.mouse.sprite.pointer.is_none() {
            match self.own.seats.get_pointer(qh, &seat) {
                Ok(pointer) => {
                    let mouse = &mut self.own.mouse;
                    mouse.motion = mouse.relative.get_relative_pointer(&pointer, qh).ok();
                    mouse.sprite.take(pointer, qh);
                    mouse.seat = Some(seat);
                }
                Err(e) => say!("the mouse: {e}"),
            }
        }
    }
    /// The game always keeps its mouse and keyboard, only ours are gone. Some games end when the last mouse disappears.
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat, what: Capability) {
        if what == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.outer.take()
        {
            keyboard.release();
            self.set_active(false);
        }
        if what == Capability::Pointer && self.own.mouse.seat.as_ref() == Some(&seat) {
            self.outer_pointer_gone();
            let mouse = &mut self.own.mouse;
            if let Some(motion) = mouse.motion.take() {
                motion.destroy();
            }
            mouse.sprite.lose();
            mouse.seat = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}
