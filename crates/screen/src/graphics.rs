//! The way to the graphics card.
use std::{
    ffi::{c_char, c_int, c_ulong, c_void},
    fs::File,
    os::fd::OwnedFd,
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use shiocore_filters::{Filters, Gpu, glow};
use smithay::{
    backend::{
        drm::{DrmDeviceFd, DrmNode, NodeType},
        egl::{
            self, EGLContext, EGLDevice, EGLDisplay, EGLError, EGLSurface, SwapBuffersError,
            context::{GlAttributes, PixelFormatRequirements},
            display::EGLDisplayHandle,
            ffi,
            native::{EGLNativeDisplay, EGLNativeSurface, EGLPlatform},
        },
    },
    egl_platform,
    utils::DeviceFd,
    wayland::drm_syncobj::supports_syncobj_eventfd,
};
use smithay_client_toolkit::reexports::client::{Connection, Proxy, backend::Backend, protocol::wl_surface::WlSurface};
use wayland_egl::WlEglSurface;
use wayland_sys::{client::*, ffi_dispatch};

use crate::{cards, say};

/// The desktop as the graphics driver knows it.
struct Desktop(Connection);

impl EGLNativeDisplay for Desktop {
    fn supported_platforms(&self) -> Vec<EGLPlatform<'_>> {
        let display = self.0.backend().display_ptr();
        vec![
            egl_platform!(PLATFORM_WAYLAND_KHR, display, &["EGL_KHR_platform_wayland"]),
            egl_platform!(PLATFORM_WAYLAND_EXT, display, &["EGL_EXT_platform_wayland"]),
        ]
    }
    fn identifier(&self) -> Option<String> {
        Some("our window".into())
    }
}

/// What a picture is drawn into.
enum Native {
    Surface(WlEglSurface),
    /// Of the X server.
    Window(c_ulong),
}

// SAFETY: the pointer belongs to a surface that lives as long as this one, see `Picture::new`. A window has no pointer,
// only a number, and the driver reads it from the place that we name.
unsafe impl EGLNativeSurface for Native {
    unsafe fn create(
        &self,
        display: &Arc<EGLDisplayHandle>,
        config: ffi::egl::types::EGLConfig,
    ) -> Result<*const c_void, EGLError> {
        let none = [ffi::egl::NONE as ffi::EGLint];
        let place: *const c_void = match self {
            Self::Surface(surface) => surface.ptr(),
            Self::Window(id) => ptr::from_ref(id).cast(),
        };
        let surface =
            unsafe { ffi::egl::CreatePlatformWindowSurfaceEXT(***display, config, place as *mut _, none.as_ptr()) };
        if surface.is_null() { Err(EGLError::BadSurface) } else { Ok(surface) }
    }
    fn resize(&self, w: i32, h: i32, dx: i32, dy: i32) -> bool {
        // A window has its own size, and the driver looks there itself.
        if let Self::Surface(surface) = self {
            surface.resize(w, h, dx, dy);
        }
        true
    }
}

/// The old library for the X server. Graphics drivers only know the X server through it, and only they use this. It is
/// opened when it is needed, so nobody else has to have it.
pub struct Xlib {
    display: *mut c_void,
    _library: libloading::Library,
}

impl Xlib {
    /// The way to the X server stays open until the program ends.
    pub fn open() -> Result<Self> {
        type OnError = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
        // Without this the library would end our whole program, only because a window is gone already.
        unsafe extern "C" fn go_on(_: *mut c_void, _: *mut c_void) -> c_int {
            0
        }
        // SAFETY: the functions are used as they are written down in the library's manual.
        unsafe {
            let library = libloading::Library::new("libX11.so.6").context("the library libX11 is missing")?;
            let init: libloading::Symbol<unsafe extern "C" fn() -> c_int> = library.get(b"XInitThreads\0")?;
            let on_error: libloading::Symbol<unsafe extern "C" fn(OnError) -> *mut c_void> =
                library.get(b"XSetErrorHandler\0")?;
            let open: libloading::Symbol<unsafe extern "C" fn(*const c_char) -> *mut c_void> =
                library.get(b"XOpenDisplay\0")?;
            init();
            let display = open(ptr::null());
            ensure!(!display.is_null(), "this desktop has no X server");
            on_error(go_on);
            Ok(Self { display, _library: library })
        }
    }
}

/// Opens the card that the X server uses, for a window of it. `clear`: its colours can be see-through. `fits`: do these
/// colours of the X server suit that window? The answer also says which ones were taken.
pub fn on_x(xlib: &Xlib, clear: bool, fits: impl Fn(u32) -> bool) -> Result<(EGLContext, u32)> {
    use ffi::egl::{self, types::EGLConfig};
    ffi::make_sure_egl_is_loaded().map_err(|e| anyhow!("no way to the graphics card: {e}"))?;
    let bits = if clear { 8 } else { 0 };
    let wanted = [
        [egl::SURFACE_TYPE, egl::WINDOW_BIT],
        [egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT],
        [egl::RED_SIZE, 8],
        [egl::GREEN_SIZE, 8],
        [egl::BLUE_SIZE, 8],
        [egl::ALPHA_SIZE, bits],
    ];
    let wanted: Vec<c_int> = wanted.concat().into_iter().chain([egl::NONE]).map(|word| word as c_int).collect();
    let version = [egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 1, egl::NONE].map(|word| word as c_int);
    // SAFETY: all lists have their end, and the answers have room. The way to the X server stays open.
    unsafe {
        let display = egl::GetPlatformDisplayEXT(egl::PLATFORM_X11_EXT, xlib.display, ptr::null());
        ensure!(display != egl::NO_DISPLAY, "the graphics driver has no part for the X server");
        let begun = egl::Initialize(display, ptr::null_mut(), ptr::null_mut()) == egl::TRUE;
        ensure!(begun, "the graphics driver does not start for the X server");
        ensure!(egl::BindAPI(egl::OPENGL_ES_API) == egl::TRUE, "the graphics driver has no OpenGL ES");
        let mut many = 0;
        egl::ChooseConfig(display, wanted.as_ptr(), ptr::null_mut(), 0, &mut many);
        let mut all: Vec<EGLConfig> = vec![ptr::null(); usize::try_from(many).unwrap_or(0)];
        egl::ChooseConfig(display, wanted.as_ptr(), all.as_mut_ptr(), many, &mut many);
        all.truncate(usize::try_from(many).unwrap_or(0));
        let about = |config: EGLConfig, what: u32| {
            let mut answer = 0;
            egl::GetConfigAttrib(display, config, what as c_int, &mut answer);
            answer as u32
        };
        let good = |config: &&EGLConfig| {
            fits(about(**config, egl::NATIVE_VISUAL_ID)) && about(**config, egl::ALPHA_SIZE) == bits
        };
        let config = *all.iter().find(good).context("the graphics card cannot draw into a window of the X server")?;
        let context = egl::CreateContext(display, config, egl::NO_CONTEXT, version.as_ptr());
        ensure!(context != egl::NO_CONTEXT, "the graphics card is too old, it needs OpenGL ES 3.1");
        let visual = about(config, egl::NATIVE_VISUAL_ID);
        Ok((EGLContext::from_raw(display, config, context).context("the graphics card")?, visual))
    }
}

const VERSION: GlAttributes = GlAttributes { version: (3, 1), profile: None, debug: false, vsync: false };

/// Opens the card that the player picked, or else the one that the desktop uses. A game must not stay away because a
/// card was taken out of the computer.
pub fn on_desktop(desktop: &Connection, card: Option<&str>) -> Result<EGLContext> {
    if let Some(card) = card {
        match on_card(desktop, card) {
            Ok(context) => return Ok(context),
            Err(e) => say!("the picked graphics card {card} is not used: {e:#}"),
        }
    }
    // SAFETY: the connection is kept until the program ends.
    let display =
        unsafe { EGLDisplay::new(Desktop(desktop.clone())) }.context("the graphics driver has no Wayland part")?;
    draw_on(&display)
}

fn on_card(desktop: &Connection, card: &str) -> Result<EGLContext> {
    draw_on(&cards::open(desktop, card)?)
}

fn draw_on(display: &EGLDisplay) -> Result<EGLContext> {
    EGLContext::new_with_config(display, VERSION, PixelFormatRequirements::_8_bit())
        .context("the graphics card is too old, it needs OpenGL ES 3.1")
}

/// The file of the card behind this way to the desktop. The second one is for the signs that the card gives when it has
/// finished something. None: this driver gives none.
pub fn signs(display: &EGLDisplay) -> Result<(DrmNode, Option<DrmDeviceFd>)> {
    let device = EGLDevice::device_for_display(display).context("the graphics card")?;
    let node =
        device.try_get_render_node().context("the graphics card")?.context("a graphics card without a render node")?;
    let node = node.node_with_type(NodeType::Render).and_then(Result::ok).unwrap_or(node);
    let Some(path) = DrmNode::dev_path(&node) else { return Ok((node, None)) };
    let card = match File::options().read(true).write(true).open(&path) {
        Ok(file) => DrmDeviceFd::new(DeviceFd::from(OwnedFd::from(file))),
        Err(e) => {
            say!("{}: {e}", path.display());
            return Ok((node, None));
        }
    };
    let good = supports_syncobj_eventfd(&card);
    Ok((node, good.then_some(card)))
}

/// For another thread. What is loaded there can be used here.
pub fn shared(context: &EGLContext) -> Result<EGLContext> {
    let format = PixelFormatRequirements::_8_bit();
    EGLContext::new_shared_with_config(context.display(), context, VERSION, format)
        .context("a second way to the graphics card")
}

/// Makes this context the one of the thread that calls it.
pub fn gpu(context: &EGLContext) -> Result<Gpu> {
    // SAFETY: only this thread uses the context.
    unsafe {
        context.make_current().context("the graphics card")?;
        Gpu::new(glow::Context::from_loader_function(|name| egl::get_proc_address(name)))
    }
}

/// The driver throws away everything that it keeps for this thread, see `notes.rs`. Pictures, filters and programs are
/// not part of that. Then the thread takes the card again.
pub fn let_go(context: &EGLContext, surface: Option<&Surface>) -> Result<()> {
    // SAFETY: only this thread uses the context.
    unsafe {
        ffi::egl::ReleaseThread();
        context.make_current().context("the graphics card")?;
    }
    surface.map_or(Ok(()), |surface| surface.take(context))
}

/// The picture of our window.
pub struct Surface {
    egl: EGLSurface,
    /// None: it is a window of the X server.
    desktop: Option<Backend>,
    /// Handing a picture over waits for the next turn of the screen.
    waits: bool,
}

impl Surface {
    /// The Wayland surface must live longer than this.
    pub fn new(context: &EGLContext, surface: &WlSurface, (w, h): (i32, i32)) -> Result<Self> {
        let desktop = surface.backend().upgrade().context("the desktop is gone")?;
        let native = Native::Surface(WlEglSurface::new(surface.id(), w, h).context("the window's picture")?);
        Self::make(context, native, Some(desktop), false)
    }
    /// The window must live longer than this. `waits`: without that one could see how a picture changes, because no
    /// desktop puts it together with the others.
    pub fn of_window(context: &EGLContext, window: u32, waits: bool) -> Result<Self> {
        Self::make(context, Native::Window(window.into()), None, waits)
    }
    fn make(context: &EGLContext, native: Native, desktop: Option<Backend>, waits: bool) -> Result<Self> {
        let format = context.pixel_format().context("no format for the window")?;
        // SAFETY: the config comes from this very context.
        let new = unsafe { EGLSurface::new(context.display(), format, context.config_id(), native) };
        let surface = Self { egl: new.context("the window's picture")?, desktop, waits };
        surface.take(context)?;
        Ok(surface)
    }
    fn take(&self, context: &EGLContext) -> Result<()> {
        self.make_current(context)?;
        // On Wayland we never wait for the screen when a picture is handed over. We know ourselves when the next one is
        // wanted, and a hidden window would wait forever.
        let turns = c_int::from(self.waits);
        unsafe { ffi::egl::SwapInterval(**context.display().get_display_handle(), turns) };
        Ok(())
    }
    pub fn make_current(&self, context: &EGLContext) -> Result<()> {
        // SAFETY: only the main thread uses this context.
        unsafe { context.make_current_with_surface(&self.egl) }.context("the window's picture")
    }
    pub fn resize(&self, (w, h): (i32, i32)) {
        self.egl.resize(w, h, 0, 0);
    }
    fn show(&self) -> Result<(), SwapBuffersError> {
        self.pass_on_messages();
        self.egl.swap_buffers(None)
    }

    /// The desktop says about each picture when it does not need it any more. That is for the graphics driver, whose
    /// objects stand in the first queue of the connection. Programs in C empty that queue all the time. The Wayland
    /// library for Rust has a queue of its own and never looks there, so the messages would pile up: 45 MB in an hour
    /// of film.
    fn pass_on_messages(&self) {
        let Some(desktop) = &self.desktop else { return };
        // SAFETY: the connection is open as long as `desktop` exists, and nothing of ours is in this queue.
        unsafe { ffi_dispatch!(wayland_client_handle(), wl_display_dispatch_pending, desktop.display_ptr()) };
    }
}

/// What we draw into, and what the desktop says about it.
pub struct Canvas {
    /// Made with the desktop's first answer.
    pub surface: Option<Surface>,
    /// A picture was handed over, and the desktop does not want the next one yet.
    pub waiting: Option<Instant>,
    /// The desktop has not seen a picture in this size yet.
    pub resized: bool,
    /// An old picture of the game that is not shown if a newer one follows soon: since when, and when it came.
    pub left_out: Option<(Instant, Duration)>,
}

impl Canvas {
    pub fn new() -> Self {
        Self { surface: None, waiting: None, resized: true, left_out: None }
    }

    /// Hands the picture over to the desktop.
    pub fn hand_over(&mut self) -> Result<()> {
        self.surface.as_ref().context("our window has no picture")?.show().context("our window")?;
        (self.waiting, self.resized, self.left_out) = (Some(Instant::now()), false, None);
        Ok(())
    }
}

/// For work on saved pictures, without a window. It is done by the card that would also draw into a window, because
/// another one is quicker or slower, and it may sleep to save power. `card`: this one and no other.
pub fn for_work(card: Option<&str>) -> Result<EGLContext> {
    let desktop = Connection::connect_to_env().context("no Wayland desktop is here");
    if let Some(card) = card {
        return on_card(&desktop?, card);
    }
    match desktop.and_then(|desktop| on_desktop(&desktop, None)) {
        Ok(context) => Ok(context),
        Err(e) => without_desktop().with_context(|| format!("{e:#}")),
    }
}

/// The first card that works.
fn without_desktop() -> Result<EGLContext> {
    let devices = EGLDevice::enumerate().map_err(|e| anyhow!("no way to the graphics card: {e}"))?;
    let mut why = anyhow!("no graphics card was found");
    for device in devices {
        // SAFETY: the device stays valid as long as the program runs.
        let context = unsafe { EGLDisplay::new(device) }.map_err(|e| anyhow!("{e}"));
        match context.and_then(|display| EGLContext::new(&display).map_err(|e| anyhow!("{e}"))) {
            Ok(context) => return Ok(context),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// The filters for this context, which becomes the current one.
pub fn filters(context: &EGLContext) -> Result<Filters> {
    Ok(Filters::new(gpu(context)?))
}
