//! Our window on the desktop. Here we are an ordinary Wayland program like any other.
use std::time::Duration;

use anyhow::{Context, Result};
use shiocore_engine::dots::to_shared;
use smithay::{backend::egl::EGLContext, reexports::calloop::LoopHandle};
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    delegate_dispatch2, delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputInfo, OutputState},
    presentation_time::{PresentTime, PresentationTimeHandler, PresentationTimeState},
    reexports::{
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Dispatch, Proxy, QueueHandle, WEnum,
            globals::{GlobalList, registry_queue_init},
            protocol::{wl_output, wl_surface::WlSurface},
        },
        csd_frame::WindowState,
        protocols::{
            wp::{
                fractional_scale::v1::client::{
                    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
                    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
                },
                idle_inhibit::zv1::client::{
                    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
                },
                presentation_time::client::wp_presentation_feedback::{Kind, WpPresentationFeedback},
                viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
            },
            xdg::toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::SeatState,
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell, XdgSurface,
            window::{DecorationMode, Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};

use shiocore::Monitor;

use crate::{
    clipboard::Clipboard,
    graphics::{Canvas, Surface},
    mouse::Mouse,
    pointer::Sprite,
    state::State,
};

pub struct Own {
    pub conn: Connection,
    pub qh: QueueHandle<State>,
    registry: RegistryState,
    pub compositor: CompositorState,
    shell: XdgShell,
    pub outputs: OutputState,
    pub seats: SeatState,
    pub shm: Shm,
    pub pool: SlotPool,
    activation: Option<ActivationState>,
    timing: PresentationTimeState,
    pub viewporter: Option<WpViewporter>,
    fractions: Option<WpFractionalScaleManagerV1>,
    icons: Option<XdgToplevelIconManagerV1>,
    awake: Option<ZwpIdleInhibitManagerV1>,
    pub mouse: Mouse,
    pub clipboard: Clipboard,
    /// Of the last key or button that was pressed. The desktop wants to know it when the game copies something.
    pub last_serial: u32,
    pub shown: Option<Shown>,
    /// From the program that started us: allows our window to come to the front.
    token: Option<String>,
}

/// The window while it stands on the desktop.
pub struct Shown {
    /// Its picture goes away before the window it belongs to.
    pub canvas: Canvas,
    viewport: Option<WpViewport>,
    fraction: Option<WpFractionalScaleV1>,
    awake: Option<ZwpIdleInhibitorV1>,
    pub window: Window,
    /// Dots of the screen for one dot of the desktop.
    pub scale: f64,
    /// The inside, in dots of the desktop.
    pub size: (i32, i32),
    pub state: WindowState,
    /// The biggest size that fits well on the desktop, as the desktop says.
    bounds: Option<(u32, u32)>,
    /// What we asked for last. If the desktop answers something else, the player did it with the desktop's own means.
    pub asked_full: bool,
    asked_screen: Option<wl_output::WlOutput>,
    limits: Option<Limits>,
    /// The limits stand for the size that we want, until the desktop gave it.
    pub held: bool,
    /// We asked for full screen, but the desktop first saw it as an ordinary window. All do that but KDE.
    pub began_free: bool,
    title: String,
    frame: bool,
    /// The size when the player began to pull at the window.
    pub pull: Option<Size>,
    /// They hold it at a corner.
    pub corner: bool,
    /// It just left full screen and has its old size for one picture. KDE keeps the corner of the window in place when
    /// it leaves full screen, but its middle when we change the size ourselves. Without this step the window would
    /// wander away.
    pub landing: bool,
    /// Dots of the picture as it was made last.
    made: Size,
    /// The desktop said how the window stands. Before that nothing may be drawn.
    pub answered: bool,
}

/// Our window stands like this because the desktop says so.
pub const FIXED: WindowState = WindowState::FULLSCREEN.union(WindowState::MAXIMIZED).union(WindowState::TILED);

/// The window has none yet.
pub const NO_SIZE: Size = (1, 1);

type Size = (i32, i32);
type Limits = (Option<(u32, u32)>, Option<(u32, u32)>);

impl Own {
    pub fn new(handle: &LoopHandle<'static, State>) -> Result<Self> {
        let conn = Connection::connect_to_env().context("this desktop has no Wayland")?;
        let (globals, queue) = registry_queue_init::<State>(&conn).context("the desktop does not answer")?;
        let qh = queue.handle();
        WaylandSource::new(conn.clone(), queue)
            .insert(handle.clone())
            .map_err(|e| anyhow::anyhow!("the desktop's messages: {}", e.error))?;
        let shm = Shm::bind(&globals, &qh).context("wl_shm")?;
        let compositor = CompositorState::bind(&globals, &qh).context("wl_compositor")?;
        let viewporter = bind(&globals, &qh);
        let sprite = Sprite::new(&globals, &qh, &compositor, viewporter.as_ref());
        Ok(Self {
            registry: RegistryState::new(&globals),
            compositor,
            shell: XdgShell::bind(&globals, &qh).context("this desktop has no ordinary windows (xdg_shell)")?,
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            pool: SlotPool::new(64 * 64 * 4, &shm).context("memory for the pointer")?,
            shm,
            activation: ActivationState::bind(&globals, &qh).ok(),
            timing: PresentationTimeState::bind(&globals, &qh),
            viewporter,
            fractions: bind(&globals, &qh),
            icons: bind(&globals, &qh),
            awake: bind(&globals, &qh),
            mouse: Mouse::new(&globals, &qh, sprite),
            clipboard: Clipboard::new(&globals, &qh),
            last_serial: 0,
            shown: None,
            token: std::env::var("XDG_ACTIVATION_TOKEN").ok(),
            conn,
            qh,
        })
    }

    /// Opens the window. It is not seen before the first picture.
    pub fn open(&mut self, class: &str, title: &str, full: bool, frame: bool) {
        let surface = self.compositor.create_surface(&self.qh);
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&surface, &self.qh, Quiet));
        let fraction = self.fractions.as_ref().map(|f| f.get_fractional_scale(&surface, &self.qh, Fraction));
        let window = self.shell.create_window(surface, WindowDecorations::RequestServer, &self.qh);
        window.set_app_id(class);
        window.set_title(title);
        if full {
            window.set_fullscreen(None);
        }
        if let (Some(activation), Some(token)) = (&self.activation, self.token.take()) {
            activation.activate::<State>(window.wl_surface(), token);
        }
        window.commit();
        self.shown = Some(Shown {
            canvas: Canvas::new(),
            viewport,
            fraction,
            awake: None,
            window,
            scale: 1.0,
            size: NO_SIZE,
            state: WindowState::empty(),
            bounds: None,
            asked_full: full,
            asked_screen: None,
            limits: None,
            held: false,
            began_free: false,
            title: title.to_owned(),
            frame: true,
            pull: None,
            corner: false,
            landing: false,
            made: (0, 0),
            answered: false,
        });
        self.set_frame(frame);
    }

    /// Room for a window on the screen, in dots of the screen.
    pub fn room(&self) -> Size {
        let Some(shown) = &self.shown else { return self.screen().0 };
        if shown.state.contains(WindowState::FULLSCREEN) {
            return shown.dots();
        }
        self.room_for_window(shown)
    }
    fn room_for_window(&self, shown: &Shown) -> Size {
        let whole = self.screen().0;
        match shown.bounds {
            Some((w, h)) => (dots(w as i32, shown.scale).min(whole.0), dots(h as i32, shown.scale).min(whole.1)),
            // The desktop does not say it. Leave room for a bar and for the window's title.
            None => (whole.0, whole.1 * 92 / 100),
        }
    }

    /// The screen where our window stands (or the first one): its size in dots and its pictures a second times 1000.
    pub fn screen(&self) -> (Size, i32) {
        let info = self.under().or_else(|| self.outputs.info(&self.outputs.outputs().next()?));
        info.as_ref().and_then(size_and_rate).unwrap_or(((1920, 1080), 60_000))
    }
    /// The desktop's name for the screen where our window stands.
    pub fn screen_name(&self) -> Option<String> {
        self.under()?.name
    }
    fn under(&self) -> Option<OutputInfo> {
        let surface = self.shown.as_ref()?.window.wl_surface();
        let data = surface.data::<smithay_client_toolkit::compositor::SurfaceData<()>>()?;
        self.outputs.info(&data.outputs().next()?)
    }

    /// `screen`: the name of the screen for full screen. None: the desktop takes the one where the window is.
    pub fn set_full(&mut self, full: bool, screen: Option<&str>) {
        let wanted = self.outputs.outputs().find(|output| {
            screen.is_some() && self.outputs.info(output).and_then(|info| info.name).as_deref() == screen
        });
        let Some(shown) = &mut self.shown else { return };
        let another = full && shown.asked_screen != wanted;
        if shown.asked_full == full && !another {
            return;
        }
        // While it is in full screen, KDE does not listen to the wish for another screen. Both together it takes as
        // one step.
        if !full || shown.asked_full {
            shown.window.unset_fullscreen();
        }
        if full {
            shown.window.set_fullscreen(wanted.as_ref());
        }
        (shown.asked_full, shown.asked_screen) = (full, wanted);
    }

    /// Before the window leaves full screen. Some desktops choose its size themselves then, and only keep to the limits
    /// (Hyprland, COSMIC). So the smallest and the biggest size are both the one that we want, until it stands.
    /// `size`: works it out from the room on the screen, in dots of the screen.
    pub fn hold_size(&mut self, size: impl Fn(Size) -> Size) -> bool {
        let chosen = |shown: &&Shown| shown.asked_full && (shown.began_free || shown.called_tiled());
        let Some(shown) = self.shown.as_ref().filter(chosen) else { return false };
        let size = shown.logical(size(self.room_for_window(shown)));
        self.set_limits(Some(size), Some(size));
        if let Some(shown) = &mut self.shown {
            shown.held = true;
            // Limits count from the next commit on.
            shown.window.commit();
        }
        true
    }

    /// Brings the window to the front.
    pub fn to_front(&self, token: String) {
        if let (Some(activation), Some(shown)) = (&self.activation, &self.shown) {
            activation.activate::<State>(shown.window.wl_surface(), token);
        }
    }

    /// Back from the whole screen to an ordinary window. Hyprland calls every window "maximized" and "tiled", and takes
    /// this wish as "the other way round": the window would jump between two sizes without end.
    pub fn unset_maximized(&self) {
        let maximized = |shown: &&Shown| shown.state.contains(WindowState::MAXIMIZED) && !shown.called_tiled();
        if let Some(shown) = self.shown.as_ref().filter(maximized) {
            shown.window.unset_maximized();
        }
    }

    pub fn set_title(&mut self, title: &str) {
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.title != title) {
            shown.window.set_title(title);
            shown.title = title.to_owned();
        }
    }

    /// The frame with the title and the X. Some games want a window without one.
    pub fn set_frame(&mut self, frame: bool) {
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.frame != frame) {
            shown.window.request_decoration_mode(Some(if frame {
                DecorationMode::Server
            } else {
                DecorationMode::Client
            }));
            shown.frame = frame;
        }
    }

    /// The smallest and the biggest size that the player can give the window.
    pub fn set_limits(&mut self, least: Option<Size>, most: Option<Size>) {
        let whole = |size: Size| (size.0.max(1) as u32, size.1.max(1) as u32);
        let limits = (least.map(whole), most.map(whole));
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.limits != Some(limits)) {
            shown.window.set_min_size(limits.0);
            shown.window.set_max_size(limits.1);
            shown.limits = Some(limits);
        }
    }

    pub fn make_small(&self) {
        if let Some(shown) = &self.shown {
            shown.window.set_minimized();
        }
    }

    /// No dark screen while the game is big.
    pub fn set_awake(&mut self, wanted: bool) {
        let (Some(manager), Some(shown)) = (&self.awake, &mut self.shown) else { return };
        if wanted && shown.awake.is_none() {
            shown.awake = Some(manager.create_inhibitor(shown.window.wl_surface(), &self.qh, Quiet));
        } else if !wanted && let Some(old) = shown.awake.take() {
            old.destroy();
        }
    }

    /// The icon of the game, one or more square pictures as RGBA.
    pub fn set_icon(&mut self, pictures: &[(u32, Vec<u8>)]) {
        let (Some(icons), Some(shown)) = (&self.icons, &self.shown) else { return };
        let icon = icons.create_icon(&self.qh, Quiet);
        let mut buffers = Vec::new();
        for (side, rgba) in pictures {
            let side = *side as i32;
            let format = smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888;
            let Ok((buffer, to)) = self.pool.create_buffer(side, side, side * 4, format) else { continue };
            for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(rgba.as_chunks::<4>().0) {
                *to = to_shared(*from);
            }
            icon.add_buffer(buffer.wl_buffer(), 1);
            buffers.push(buffer);
        }
        icons.set_icon(shown.window.xdg_toplevel(), Some(&icon));
        icon.destroy();
    }

    /// Asks to be told when the picture that is handed over next was seen, for measuring the delay.
    pub fn ask_when_seen(&self) {
        if let Some(shown) = &self.shown {
            let _ = self.timing.feedback(shown.window.wl_surface(), &self.qh);
        }
    }
}

impl Shown {
    /// The inside in dots of the screen.
    pub fn dots(&self) -> Size {
        (dots(self.size.0, self.scale), dots(self.size.1, self.scale))
    }

    /// Takes a new size in dots of the desktop. It counts together with the next picture.
    pub fn resize(&mut self, own: &CompositorState, size: Size) {
        let old = (self.size, self.made);
        self.size = (size.0.max(1), size.1.max(1));
        self.made = self.dots();
        if old == (self.size, self.made) {
            return;
        }
        self.canvas.resized = true;
        let (w, h) = self.made;
        if let Some(surface) = &self.canvas.surface {
            surface.resize((w, h));
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(self.size.0, self.size.1);
        }
        self.window.xdg_surface().set_window_geometry(0, 0, self.size.0, self.size.1);
        // Nothing shines through, so the desktop does not have to mix it with what is behind.
        if let Ok(region) = Region::new(own) {
            region.add(0, 0, self.size.0, self.size.1);
            self.window.wl_surface().set_opaque_region(Some(region.wl_region()));
        }
    }

    pub fn make_surface(&mut self, context: &EGLContext) -> Result<()> {
        if self.canvas.surface.is_none() {
            self.canvas.surface = Some(Surface::new(context, self.window.wl_surface(), self.dots())?);
        }
        Ok(())
    }

    pub fn full(&self) -> bool {
        self.state.contains(WindowState::FULLSCREEN)
    }
    /// The desktop decides about the size and not we.
    pub fn fixed(&self) -> bool {
        self.state.intersects(FIXED)
    }
    /// It stands between other windows without any room around it. Some desktops say that about every window, also about
    /// those that stand free (Hyprland, COSMIC).
    pub fn called_tiled(&self) -> bool {
        self.state.contains(WindowState::TILED)
    }
    /// A size in dots of the desktop.
    pub fn logical(&self, size: Size) -> Size {
        (logical(size.0, self.scale), logical(size.1, self.scale))
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.canvas.surface = None;
        if let Some(awake) = self.awake.take() {
            awake.destroy();
        }
        if let Some(fraction) = self.fraction.take() {
            fraction.destroy();
        }
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
    }
}

/// From dots of the desktop to dots of the screen, rounded as the desktop does it.
pub fn dots(logical: i32, scale: f64) -> i32 {
    (f64::from(logical) * scale).round() as i32
}

/// The smallest size in dots of the desktop that shows this many dots of the screen.
pub fn logical(wanted: i32, scale: f64) -> i32 {
    let near = (f64::from(wanted) / scale).floor() as i32;
    (near - 1..=near + 2).find(|l| dots(*l, scale) >= wanted).unwrap_or(near + 1).max(1)
}

/// Something of the desktop that never sends messages, or only ones that we do not need.
pub struct Quiet;
impl<I: Proxy, H> Dispatch2<I, H> for Quiet {
    fn event(&self, _: &mut H, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<H>) {}
}

/// One of the desktop's extras, if it has it.
pub fn bind<I, H>(globals: &GlobalList, qh: &QueueHandle<H>) -> Option<I>
where
    I: Proxy + 'static,
    H: Dispatch<I, Quiet> + 'static,
{
    globals.bind(qh, 1..=1, Quiet).ok()
}

struct Fraction;
impl Dispatch2<WpFractionalScaleV1, State> for Fraction {
    fn event(
        &self,
        state: &mut State,
        fraction: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else { return };
        let ours = state.own.shown.as_ref().is_some_and(|shown| shown.fraction.as_ref() == Some(fraction));
        if ours && scale > 0 {
            state.scale_changed(f64::from(scale) / 120.0);
        }
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.close_game();
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window, new: WindowConfigure, _: u32) {
        let Some(shown) = &mut self.own.shown else { return };
        let old = std::mem::replace(&mut shown.state, new.state);
        if new.suggested_bounds.is_some_and(|(w, h)| w > 0 && h > 0) {
            shown.bounds = new.suggested_bounds;
        }
        let asked = match new.new_size {
            (Some(w), Some(h)) => Some((w.get() as i32, h.get() as i32)),
            _ => None,
        };
        self.window_changed(old, asked);
    }
}

/// The desktop's screens.
pub fn screens(outputs: &OutputState) -> Vec<Monitor> {
    let monitor = |output| {
        let info = outputs.info(&output)?;
        let ((w, h), rate) = size_and_rate(&info)?;
        let about = info.description.unwrap_or_else(|| format!("{} {}", info.make, info.model));
        Some(Monitor { name: info.name?, about, w, h, rate: f64::from(rate) / 1000.0 })
    };
    outputs.outputs().filter_map(monitor).collect()
}

/// Its size in dots and its pictures a second times 1000.
pub fn size_and_rate(info: &OutputInfo) -> Option<(Size, i32)> {
    use wl_output::Transform;
    let mode = info.modes.iter().find(|mode| mode.current)?;
    let (w, h) = mode.dimensions;
    // Many small game computers have a screen that is built in on its side.
    let upright = [Transform::Normal, Transform::_180, Transform::Flipped, Transform::Flipped180];
    let turned = !upright.contains(&info.transform);
    let size = if turned { (h, w) } else { (w, h) };
    (w > 0 && h > 0).then_some((size, if mode.refresh_rate > 0 { mode.refresh_rate } else { 60_000 }))
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, factor: i32) {
        let ours = self.own.shown.as_ref().is_some_and(|s| s.fraction.is_none() && s.window.wl_surface() == surface);
        if ours {
            surface.set_buffer_scale(factor);
            self.scale_changed(f64::from(factor));
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if self.own.shown.as_ref().is_some_and(|shown| shown.window.wl_surface() == surface) {
            self.next_wanted();
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &wl_output::WlOutput) {
        self.screen_changed();
    }
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &wl_output::WlOutput) {
        self.screen_changed();
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.own.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.screen_changed();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.screen_changed();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.screen_changed();
    }
}

impl PresentationTimeHandler for State {
    fn presentation_time_state(&mut self) -> &mut PresentationTimeState {
        &mut self.own.timing
    }
    fn presented(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WpPresentationFeedback,
        _: &WlSurface,
        _: Vec<wl_output::WlOutput>,
        time: PresentTime,
        _: u32,
        _: u64,
        _: WEnum<Kind>,
    ) {
        self.core.draw.seen(Duration::new(time.tv_sec, time.tv_nsec));
    }
    fn discarded(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WpPresentationFeedback, _: &WlSurface) {
        self.core.draw.not_seen();
    }
}

impl ActivationHandler for State {
    type RequestUdata = ();
    fn new_token(&mut self, _: String, _: &RequestData<()>) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.own.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.own.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_dispatch2!(State);
delegate_registry!(State);

/// Asks the desktop to tell us when it wants the next picture. Must be done right before one is handed over.
pub fn ask_for_next(shown: &Shown, qh: &QueueHandle<State>) {
    let surface = shown.window.wl_surface();
    surface.frame(qh, FrameCallbackData(surface.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dot_has_room_on_a_scaled_desktop() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.4] {
            for wanted in [1280, 739, 1600, 1023, 1] {
                let l = logical(wanted, scale);
                assert!(dots(l, scale) >= wanted, "{wanted} at {scale}: {l}");
                assert!(l == 1 || dots(l - 1, scale) < wanted, "{wanted} at {scale}: {l} is too much");
            }
        }
    }
}
