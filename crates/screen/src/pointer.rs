//! The look of the mouse pointer. On Wayland the pointer that the player sees is always the desktop's own, so it moves
//! without any delay and nothing has to be drawn for it. We only tell the desktop which picture it has while it is over
//! our window. How it is shown without Wayland stands in `above/window.rs`.
use std::time::{Duration, Instant};

use shiocore::{Pointer, PointerSize};
use shiocore_engine::dots::Dots;
use smithay_client_toolkit::{
    compositor::{CompositorState, SurfaceData},
    globals::GlobalData,
    reexports::{
        client::{
            Dispatch, QueueHandle,
            globals::GlobalList,
            protocol::{wl_pointer::WlPointer, wl_shm::Format, wl_surface::WlSurface},
        },
        protocols::wp::{
            cursor_shape::v1::client::{
                wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
                wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
            },
            viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
        },
    },
    seat::pointer::cursor_shape::CursorShapeManager,
    shm::slot::SlotPool,
};

use crate::own::Quiet;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Unknown,
    /// One of the desktop's own pictures, for example the arrow.
    Shape(Shape),
    Nothing,
    /// The game's own picture.
    Picture,
}

pub const ARROW: Look = Look::Shape(Shape::Default);

pub struct Sprite {
    pub pointer: Option<WlPointer>,
    /// Of the last time it came into our window. The desktop wants to know it when the pointer gets another look.
    pub serial: u32,
    shapes: Option<CursorShapeManager>,
    shape: Option<WpCursorShapeDeviceV1>,
    picture: Option<Dots>,
    /// What the desktop shows for us now.
    look: Look,
    surface: Option<WlSurface>,
    viewport: Option<WpViewport>,
    moved: Instant,
    pub sleeping: bool,
    /// So many dots of the game's pointer lie on one dot of the desktop. More than one only on a scaled desktop whose
    /// X server counts the fine dots.
    pub fine: f64,
}

impl Sprite {
    pub fn new<H>(
        globals: &GlobalList,
        qh: &QueueHandle<H>,
        compositor: &CompositorState,
        viewporter: Option<&WpViewporter>,
    ) -> Self
    where
        H: Dispatch<WlSurface, SurfaceData<()>>
            + Dispatch<WpCursorShapeManagerV1, GlobalData>
            + Dispatch<WpViewport, Quiet>
            + 'static,
    {
        let surface = compositor.create_surface(qh);
        Self {
            shapes: CursorShapeManager::bind(globals, qh).ok(),
            viewport: viewporter.map(|viewporter| viewporter.get_viewport(&surface, qh, Quiet)),
            surface: Some(surface),
            ..Self::without_wayland()
        }
    }
    pub fn without_wayland() -> Self {
        Self {
            pointer: None,
            serial: 0,
            shapes: None,
            shape: None,
            picture: None,
            look: Look::Unknown,
            viewport: None,
            surface: None,
            moved: Instant::now(),
            sleeping: false,
            fine: 1.0,
        }
    }

    /// A mouse is there.
    pub fn take<H>(&mut self, pointer: WlPointer, qh: &QueueHandle<H>)
    where
        H: Dispatch<WpCursorShapeDeviceV1, GlobalData> + 'static,
    {
        self.shape = self.shapes.as_ref().map(|shapes| shapes.get_shape_device(&pointer, qh));
        self.pointer = Some(pointer);
    }
    /// It was pulled out.
    pub fn lose(&mut self) {
        if let Some(shape) = self.shape.take() {
            shape.destroy();
        }
        if let Some(pointer) = self.pointer.take() {
            pointer.release();
        }
    }

    pub fn came(&mut self, serial: u32) {
        (self.serial, self.look) = (serial, Look::Unknown);
    }
    pub fn moved(&mut self) {
        (self.moved, self.sleeping) = (Instant::now(), false);
    }
    /// The game has another picture for it. None: nobody can read it, so nothing is shown.
    pub fn set_picture(&mut self, picture: Option<Dots>) {
        self.picture = picture;
        if self.look == Look::Picture {
            self.look = Look::Unknown;
        }
    }
    pub fn has_picture(&self) -> bool {
        self.picture.is_some()
    }
    /// The desktop asks for a new look, for example after the size of the picture changed.
    pub fn dress_again(&mut self) {
        self.look = Look::Unknown;
    }

    /// Hides the pointer after a while without a move, if the player wants that. The answer is how long to wait until
    /// somebody has to ask again.
    pub fn time_to_sleep(&mut self, options: &Pointer) -> Option<Duration> {
        let after = Duration::from_secs_f32(options.hide_after?.clamp(0.1, 3600.0));
        if self.sleeping {
            return None;
        }
        let left = after.saturating_sub(self.moved.elapsed());
        self.sleeping = left.is_zero();
        (!self.sleeping).then_some(left)
    }

    /// Without Wayland: the look that it has to get now. None: it has that already.
    pub fn new_look(&mut self, look: Look) -> Option<Look> {
        let look = if self.sleeping { Look::Nothing } else { look };
        (std::mem::replace(&mut self.look, look) != look).then_some(look)
    }
    /// The game's own picture, as big as it has to be. `times` and `scale`: as in `wear`.
    pub fn sized(&self, options: &Pointer, times: f64, scale: f64) -> Option<Dots> {
        let picture = self.picture.as_ref()?;
        let times = self.grows(options, times, scale) * scale;
        let long = |dots: i32| ((f64::from(dots) * times).round() as i32).clamp(1, 512);
        let hot = |at: i32| (f64::from(at) * times).round() as i32;
        let (w, h) = (long(picture.w), long(picture.h));
        let dots = picture.scaled((w, h), options.smooth);
        Some(Dots { w, h, hot: (hot(picture.hot.0), hot(picture.hot.1)), dots })
    }
    /// How much of the desktop one dot of the pointer covers.
    fn grows(&self, options: &Pointer, times: f64, scale: f64) -> f64 {
        match options.size {
            PointerSize::Desktop => 1.0 / self.fine,
            PointerSize::Picture => times / scale,
            PointerSize::Times(times) => f64::from(times).clamp(0.25, 8.0) / self.fine,
        }
    }

    /// `times`: how many times bigger the game's picture is. `scale`: dots of the screen for one dot of the desktop.
    pub fn wear(&mut self, look: Look, pool: &mut SlotPool, options: &Pointer, times: f64, scale: f64) {
        let look = if self.sleeping { Look::Nothing } else { look };
        let Some(pointer) = self.pointer.as_ref().filter(|_| look != self.look) else { return };
        self.look = look;
        match look {
            Look::Shape(which) => match &self.shape {
                Some(shape) => shape.set_shape(self.serial, which),
                // An old desktop. Then the last picture stays, which is better than none.
                None => self.look = Look::Unknown,
            },
            Look::Nothing => pointer.set_cursor(self.serial, None, 0, 0),
            Look::Picture => self.show(pointer, pool, options, times, scale),
            Look::Unknown => {}
        }
    }

    fn show(&self, pointer: &WlPointer, pool: &mut SlotPool, options: &Pointer, times: f64, scale: f64) {
        let (Some(picture), Some(surface)) = (&self.picture, &self.surface) else {
            return pointer.set_cursor(self.serial, None, 0, 0);
        };
        let times = self.grows(options, times, scale);
        let logical = |dots: i32| ((f64::from(dots) * times).round() as i32).max(1);
        let size = (logical(picture.w), logical(picture.h));
        // Without a viewport the desktop scales it itself, and it gets a bit softer.
        let scale = if self.viewport.is_some() { scale } else { 1.0 };
        let dots = |logical: i32| ((f64::from(logical) * scale).round() as i32).clamp(1, 1024);
        let (w, h) = (dots(size.0), dots(size.1));
        let Ok((buffer, memory)) = pool.create_buffer(w, h, w * 4, Format::Argb8888) else { return };
        let all = picture.scaled((w, h), options.smooth);
        memory.as_chunks_mut::<4>().0.iter_mut().zip(all).for_each(|(to, from)| *to = from);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(size.0, size.1);
        }
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        let hot = |at: i32| (f64::from(at) * times).round() as i32;
        pointer.set_cursor(self.serial, Some(surface), hot(picture.hot.0), hot(picture.hot.1));
    }
}
