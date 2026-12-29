//! From the game's windows to the picture in our window, on Linux. What only thinks is in the common part, see `work.rs`
//! there. Here is what speaks to the desktop's graphics: the scene that all windows of the game are drawn into, and the
//! signs that the card gives. When each step happens stands in `host.rs`.
use std::{
    any::Any,
    num::NonZeroU32,
    ops::{Deref, DerefMut},
    os::fd::OwnedFd,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use shiocore::{Rect, Wish};
use shiocore_engine::{
    bars::{self, BAR, Bar, Bars},
    say,
    work::{Loaded, Work},
};
use shiocore_filters::{Filters, Tex, Undo, glow, glow::HasContext};
use smithay::{
    backend::{
        allocator::Fourcc,
        egl::{EGLContext, fence::EGLFence},
        renderer::{
            Bind, Color32F, Frame, ImportMem, Offscreen, Renderer, Texture,
            gles::{Capability, GlesFrame, GlesRenderer, GlesTexture},
        },
    },
    reexports::calloop::channel::{self, Channel},
    utils::{Buffer as BufferCoord, Physical, Rectangle, Size, Transform},
};

use crate::{
    graphics::{self, Surface},
    notes::Notes,
};

pub struct Draw {
    pub renderer: GlesRenderer,
    work: Work<GlesTexture>,
    bars: Bars<GlesTexture>,
    pub notes: Notes,
}

/// Everything that the common part can do, this one can do too.
impl Deref for Draw {
    type Target = Work<GlesTexture>;
    fn deref(&self) -> &Self::Target {
        &self.work
    }
}
impl DerefMut for Draw {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.work
    }
}

/// Smithay's renderer without its signs at each picture. It makes them for programs that draw the same pictures on
/// several threads. Here only one thread does that, and NVIDIA's driver writes something down for every sign.
fn renderer(context: EGLContext) -> Result<GlesRenderer> {
    // SAFETY: the context is only used on this thread.
    unsafe {
        let mut able = GlesRenderer::supported_capabilities(&context)?;
        able.retain(|what| *what != Capability::Fencing);
        Ok(GlesRenderer::with_capabilities(context, able)?)
    }
}

impl Draw {
    /// The second one brings models as soon as they are loaded, for `loaded`.
    pub fn new(context: EGLContext) -> Result<(Self, Channel<Loaded>)> {
        let filters = graphics::filters(&context)?;
        say!("the graphics card: {}", unsafe { filters.gpu.gl.get_parameter_string(glow::RENDERER) });
        let notes = Notes::new(&unsafe { filters.gpu.gl.get_parameter_string(glow::VENDOR) });
        let shared = graphics::shared(&context)?;
        let (done, all) = channel::channel();
        let work = Work::new(
            filters,
            // Without its context the way to the card would be gone at once.
            move || graphics::gpu(&shared).map(|gpu| (gpu, shared)),
            move |loaded| done.send(loaded).is_ok(),
        )?;
        let renderer = renderer(context).context("the graphics card")?;
        Ok((Self { renderer, work, bars: Bars::default(), notes }, all))
    }

    /// Smithay's renderer and the filters share one way to the card, and this makes sure that it is open.
    fn on_card(&self) -> Result<()> {
        // SAFETY: only this thread uses the context.
        unsafe { self.renderer.egl_context().make_current() }.context("the graphics card")
    }

    // ---- from the game's windows to the scene ----

    /// Draws the next scene: this part of the game. It counts from something that moves together with the game, because
    /// only two scenes of the same part are compared. `paint` gets a black picture of that size.
    pub fn paint_scene(
        &mut self,
        area: Rect,
        paint: impl FnOnce(&mut GlesFrame<'_, '_>) -> Result<(), smithay::backend::renderer::gles::GlesError>,
    ) -> Result<()> {
        let renderer = &mut self.renderer;
        let scene = self.work.next_scene(area, |size| {
            let texture: GlesTexture =
                renderer.create_buffer(Fourcc::Abgr8888, Size::<i32, BufferCoord>::from(size))?;
            let tex = as_tex(&texture)?;
            Ok((texture, tex))
        })?;
        let mut target = self.renderer.bind(&mut scene.picture).context("the scene")?;
        let size = Size::<i32, Physical>::from((area.w, area.h));
        let mut frame = self.renderer.render(&mut target, size, Transform::Normal).context("the scene")?;
        frame.clear(Color32F::BLACK, &[Rectangle::from_size(size)]).context("the scene")?;
        paint(&mut frame).context("a window of the game")?;
        let _ = frame.finish().context("the scene")?;
        Ok(())
    }

    /// The picture of a title bar for one window.
    pub fn bar(&mut self, window: u32, bar: Bar) -> Result<GlesTexture> {
        let renderer = &mut self.renderer;
        self.bars.get(window, bar, |rgba, size| {
            renderer.import_memory(rgba, Fourcc::Abgr8888, size.into(), false).context("a title bar")
        })
    }
    /// The other boxes are gone.
    pub fn keep_bars(&mut self, windows: &[u32]) {
        self.bars.keep_only(windows);
    }

    /// See the common part.
    pub fn start_comparing(&mut self, keep: Box<dyn Any>, born: Duration) -> Result<()> {
        self.work.start_comparing(keep, born)?;
        self.notes.one_more();
        Ok(())
    }

    /// A sign that comes when the card has done everything that it was given until now. None: it is done already.
    pub fn sign(&self) -> Result<Option<OwnedFd>> {
        let fence = EGLFence::create(self.renderer.egl_context().display()).context("a sign from the card")?;
        unsafe { self.work.filters.gpu.gl.flush() };
        let sign = fence.is_native().then(|| fence.export().ok()).flatten();
        if sign.is_none() {
            // An older driver. Waiting takes less than a millisecond.
            let _ = fence.client_wait(Some(Duration::from_secs(1)), true);
        }
        Ok(sign)
    }

    // ---- from the scene to our window ----

    /// Runs the filter and draws the picture at this place of our window, which is `window` big. `behind` draws what
    /// lies around the picture. Afterwards the window is ready to be handed over.
    pub fn paint(
        &mut self,
        surface: &Surface,
        window: (i32, i32),
        place: Rect,
        wish: &Wish,
        rate: i32,
        behind: impl FnOnce(&mut Filters) -> Result<()>,
    ) -> Result<()> {
        if self.has_scene() {
            surface.make_current(self.renderer.egl_context())?;
            let gl = &self.work.filters.gpu.gl;
            unsafe {
                // The scene was drawn last, and the card would go on drawing into it.
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                // This context had no window at its start, so it believes that there is nothing to draw into.
                gl.draw_buffers(&[glow::BACK]);
            }
        }
        self.work.paint(window, place, wish, rate, behind)
    }

    pub fn handed_over(&mut self, now: Duration, turn: Option<Duration>) {
        self.work.handed_over(now, turn);
        self.notes.shown(Instant::now());
    }

    // ---- the same as in the common part, but somebody has to open the way to the card first ----

    pub fn take_back(&mut self, undo: Option<Undo>) {
        match self.on_card() {
            Ok(()) => self.work.take_back(undo),
            Err(e) => say!("{e:#}"),
        }
    }
    pub fn loaded(&mut self, what: Loaded) {
        match self.on_card() {
            Ok(()) => self.work.loaded(what),
            Err(e) => say!("{e:#}"),
        }
    }
    pub fn check_now(&mut self) -> Result<()> {
        self.on_card()?;
        self.work.check_now();
        Ok(())
    }
    pub fn start_reading(&mut self) -> Result<()> {
        self.on_card()?;
        self.work.start_reading()
    }
    pub fn read_now(&mut self) -> Result<((i32, i32), Vec<u8>)> {
        self.on_card()?;
        self.work.read_now()
    }
    pub fn read(&mut self, shown: Option<(i32, i32)>, wish: &Wish) -> Result<((i32, i32), Vec<u8>)> {
        self.on_card()?;
        self.work.read(shown, wish)
    }
}

/// The same picture for the filters.
pub fn as_tex(texture: &GlesTexture) -> Result<Tex> {
    let id = NonZeroU32::new(texture.tex_id()).context("no picture")?;
    let size = texture.size();
    Ok(Tex { id: glow::NativeTexture(id), w: size.w, h: size.h })
}

/// Draws one thin line around a small box of the game, and the bar with its title on top of it.
pub fn draw_bar(
    frame: &mut GlesFrame<'_, '_>,
    picture: &GlesTexture,
    place: Rect,
) -> Result<(), smithay::backend::renderer::gles::GlesError> {
    let [r, g, b] = bars::COLOUR.map(|colour| f32::from(colour) / 255.0);
    let edge = dots(Rect::new(place.x - 1, place.y - BAR - 1, place.w + 2, place.h + BAR + 2));
    frame.draw_solid(edge, &[Rectangle::from_size(edge.size)], Color32F::new(r, g, b, 1.0))?;
    let at = dots(Rect::new(place.x, place.y - BAR, place.w, BAR));
    let from = Rectangle::<f64, BufferCoord>::from_size((f64::from(place.w), f64::from(BAR)).into());
    let all = [Rectangle::from_size(at.size)];
    frame.render_texture_from_to(picture, from, at, &all, &all, Transform::Normal, 1.0, None, &[])
}

pub fn dots(place: Rect) -> Rectangle<i32, Physical> {
    Rectangle::new((place.x, place.y).into(), (place.w, place.h).into())
}
