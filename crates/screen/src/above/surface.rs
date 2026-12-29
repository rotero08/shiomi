//! Our picture on a Wayland desktop: one surface that is as big as the screen and never takes the keyboard. As a window
//! it is see-through around that window, and the mouse goes to whatever is below there. An ordinary window would not
//! do: the desktop would give it the keyboard, put it into the task bar beside the game, and could not keep it above
//! the game.
use std::time::Duration;

use anyhow::{Context, Result};
use shiocore::{Monitor, Rect};
use smithay::{backend::egl::EGLContext, reexports::calloop::LoopHandle};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    delegate_dispatch2, delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    presentation_time::{PresentTime, PresentationTimeHandler, PresentationTimeState},
    reexports::{
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle, WEnum,
            globals::registry_queue_init,
            protocol::{
                wl_callback::{self, WlCallback},
                wl_output::{self, WlOutput},
                wl_surface::WlSurface,
            },
        },
        protocols::wp::{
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
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::SeatState,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer as Height, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_protocols::wp::pointer_warp::v1::client::wp_pointer_warp_v1::WpPointerWarpV1;

use super::{
    Above,
    desk::{Body, Gets, Regions, Screen, Shown, Size, Way},
};
use crate::{
    graphics,
    host::Host,
    own::{self, Quiet, bind, size_and_rate},
    pointer::Sprite,
    say,
};

/// KWin reads from this name what kind of window it is. Ordinary ones grow and fade in when they open. This kind is
/// simply there, and everything else is the same.
const KIND: &str = "utility";

/// What such a desktop offers us.
pub struct Surfaces {
    conn: Connection,
    qh: QueueHandle<Above>,
    registry: RegistryState,
    compositor: CompositorState,
    shell: LayerShell,
    outputs: OutputState,
    pub seats: SeatState,
    shm: Shm,
    pub pool: SlotPool,
    timing: PresentationTimeState,
    viewporter: Option<WpViewporter>,
    fractions: Option<WpFractionalScaleManagerV1>,
    awake: Option<ZwpIdleInhibitManagerV1>,
    /// Moves the player's own pointer, for games that do that.
    warper: Option<WpPointerWarpV1>,
}

/// The surface while it is on the desktop.
pub struct Layer {
    viewport: Option<WpViewport>,
    fraction: Option<WpFractionalScaleV1>,
    awake: Option<ZwpIdleInhibitorV1>,
    surface: LayerSurface,
}

impl Surfaces {
    /// The second one is for the look of the player's pointer.
    pub fn new(handle: &LoopHandle<'static, Above>) -> Result<(Self, Sprite)> {
        let conn = Connection::connect_to_env().context("this desktop has no Wayland")?;
        let (globals, queue) = registry_queue_init::<Above>(&conn).context("the desktop does not answer")?;
        let qh = queue.handle();
        let shell = LayerShell::bind(&globals, &qh)
            .context("this desktop lets no picture lie over other windows (wlr-layer-shell)")?;
        let shm = Shm::bind(&globals, &qh).context("wl_shm")?;
        let compositor = CompositorState::bind(&globals, &qh).context("wl_compositor")?;
        let viewporter = bind(&globals, &qh);
        let sprite = Sprite::new(&globals, &qh, &compositor, viewporter.as_ref());
        let surfaces = Self {
            registry: RegistryState::new(&globals),
            compositor,
            shell,
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            pool: SlotPool::new(64 * 64 * 4, &shm).context("memory for the pointer")?,
            shm,
            timing: PresentationTimeState::bind(&globals, &qh),
            viewporter,
            fractions: bind(&globals, &qh),
            awake: bind(&globals, &qh),
            warper: bind(&globals, &qh),
            conn: conn.clone(),
            qh,
        };
        WaylandSource::new(conn, queue)
            .insert(handle.clone())
            .map_err(|e| anyhow::anyhow!("the desktop's messages: {}", e.error))?;
        Ok((surfaces, sprite))
    }

    pub fn open_card(&self, card: Option<&str>) -> Result<EGLContext> {
        graphics::on_desktop(&self.conn, card)
    }
    pub fn say_goodbye(&self) {
        let _ = self.conn.roundtrip();
    }

    pub fn screens(&self) -> Vec<Screen> {
        let screen = |output: WlOutput| {
            let info = self.outputs.info(&output)?;
            let (size, rate) = size_and_rate(&info)?;
            let name = info.name.unwrap_or_default();
            Some(Screen { output: Some(output), name, size, rate, corner: (0, 0) })
        };
        self.outputs.outputs().filter_map(screen).collect()
    }
    pub fn monitors(&self) -> Vec<Monitor> {
        own::screens(&self.outputs)
    }

    /// Lays a new surface over this screen. `on_top`: over everything, also over panels.
    pub fn open(&self, screen: &Screen, on_top: bool) -> Layer {
        let surface = self.compositor.create_surface(&self.qh);
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&surface, &self.qh, Quiet));
        let fraction = self.fractions.as_ref().map(|f| f.get_fractional_scale(&surface, &self.qh, Fraction));
        let output = screen.output.as_ref();
        let surface = self.shell.create_layer_surface(&self.qh, surface, height(on_top), Some(KIND), output);
        surface.set_anchor(Anchor::all());
        surface.set_exclusive_zone(-1);
        surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        surface.commit();
        Layer { viewport, fraction, awake: None, surface }
    }

    pub fn set_awake(&self, layer: &mut Layer, wanted: bool) {
        let Some(manager) = &self.awake else { return };
        if wanted && layer.awake.is_none() {
            layer.awake = Some(manager.create_inhibitor(layer.wl_surface(), &self.qh, Quiet));
        } else if !wanted && let Some(old) = layer.awake.take() {
            old.destroy();
        }
    }

    pub fn set_regions(&self, layer: &Layer, regions: &Regions, scale: f64) {
        let surface = layer.wl_surface();
        if let Ok(region) = Region::new(&self.compositor) {
            let solid = logical(regions.solid, scale, true);
            region.add(solid.x, solid.y, solid.w, solid.h);
            if let Some(gap) = regions.gap.map(|gap| logical(gap, scale, false)) {
                region.subtract(gap.x, gap.y, gap.w, gap.h);
            }
            surface.set_opaque_region(Some(region.wl_region()));
        }
        // Without any part it is empty, and then the mouse never comes to us.
        if let Ok(region) = Region::new(&self.compositor) {
            for (place, gets) in &regions.mouse {
                let place = logical(*place, scale, *gets == Gets::Game);
                match gets {
                    Gets::We => region.add(place.x, place.y, place.w, place.h),
                    Gets::Game => region.subtract(place.x, place.y, place.w, place.h),
                }
            }
            for dots in &regions.corners {
                region.add(dots.x, dots.y, dots.w, dots.h);
            }
            surface.set_input_region(Some(region.wl_region()));
        }
    }

    /// `Above::desktop_is_done` comes as soon as the desktop has done everything that we asked for until now. We never
    /// stand still for that: whatever else it says meanwhile would be laid aside, and nobody would look there before
    /// its next message. On a second screen there may be none.
    pub fn ask_when_done(&self) {
        self.conn.display().sync(&self.qh, Done);
    }

    pub fn ask_for_next(&self, layer: &Layer) {
        let surface = layer.wl_surface();
        surface.frame(&self.qh, FrameCallbackData(surface.clone()));
    }
    pub fn ask_when_seen(&self, layer: &Layer) {
        let _ = self.timing.feedback(layer.wl_surface(), &self.qh);
    }

    pub fn moves_pointer(&self) -> bool {
        self.warper.is_some()
    }
    /// The desktop wants to know which coming of the pointer it was. The sprite knows that.
    pub fn move_pointer(&self, layer: &Layer, sprite: &Sprite, (x, y): (f64, f64)) {
        if let (Some(warper), Some(pointer)) = (&self.warper, &sprite.pointer) {
            warper.warp_pointer(layer.wl_surface(), pointer, x, y, sprite.serial);
        }
    }
}

impl Layer {
    pub fn wl_surface(&self) -> &WlSurface {
        self.surface.wl_surface()
    }
    pub fn commit(&self) {
        self.surface.commit();
    }
    pub fn set_on_top(&self, on_top: bool) {
        self.surface.set_layer(height(on_top));
        self.surface.commit();
    }
    /// `size`: in dots of the desktop.
    pub fn fill(&self, size: Size) {
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(size.0.max(1), size.1.max(1));
        }
    }
}

fn height(on_top: bool) -> Height {
    if on_top { Height::Overlay } else { Height::Bottom }
}

/// The same place in dots of the desktop, in whole numbers: a bit smaller or a bit bigger.
fn logical(place: Rect, scale: f64, inwards: bool) -> Rect {
    let one = |at: i32, up: bool| {
        let at = f64::from(at) / scale;
        (if up { at.ceil() } else { at.floor() }) as i32
    };
    let (x, y) = (one(place.x, inwards), one(place.y, inwards));
    Rect::new(x, y, (one(place.right(), !inwards) - x).max(0), (one(place.bottom(), !inwards) - y).max(0))
}

impl Shown {
    pub fn is_surface(&self, surface: &WlSurface) -> bool {
        matches!(&self.body, Body::Layer(layer) if layer.wl_surface() == surface)
    }
    fn fraction(&self) -> Option<&WpFractionalScaleV1> {
        if let Body::Layer(layer) = &self.body { layer.fraction.as_ref() } else { None }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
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

struct Fraction;
impl Dispatch2<WpFractionalScaleV1, Above> for Fraction {
    fn event(
        &self,
        above: &mut Above,
        fraction: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<Above>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else { return };
        if let Some(shown) = &mut above.desk.shown
            && shown.fraction() == Some(fraction)
            && scale > 0
        {
            shown.scale = f64::from(scale) / 120.0;
            above.surface_changed();
        }
    }
}

impl Above {
    /// Only the Wayland library asks for its own things.
    pub fn surfaces(&mut self) -> &mut Surfaces {
        match &mut self.desk.way {
            Way::Surfaces(surfaces) => surfaces,
            Way::Windows(_) => unreachable!("our picture is a window of the X server"),
        }
    }
}

/// The answer to `Surfaces::ask_when_done`.
struct Done;

impl Dispatch2<WlCallback, Above> for Done {
    fn event(&self, above: &mut Above, _: &WlCallback, _: wl_callback::Event, _: &Connection, _: &QueueHandle<Above>) {
        above.desktop_is_done();
    }
}

impl LayerShellHandler for Above {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // The screen under it was unplugged. The game goes to another one, and we follow it.
        if self.desk.shown.as_ref().is_some_and(|shown| shown.is_surface(layer.wl_surface())) {
            say!("the desktop took our surface away");
            self.hide();
            self.core.changed = true;
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        new: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(shown) = &mut self.desk.shown
            && shown.is_surface(layer.wl_surface())
        {
            shown.size = (new.new_size.0.clamp(1, 32768) as i32, new.new_size.1.clamp(1, 32768) as i32);
            shown.answered = true;
            // It counts for the desktop as soon as a picture follows, even if the size is the same as before.
            shown.canvas.resized = true;
            self.surface_changed();
        }
    }
}

impl CompositorHandler for Above {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, factor: i32) {
        if let Some(shown) = &mut self.desk.shown
            && shown.fraction().is_none()
            && shown.is_surface(surface)
        {
            surface.set_buffer_scale(factor);
            shown.scale = f64::from(factor);
            self.surface_changed();
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if let Some(shown) = &mut self.desk.shown
            && shown.is_surface(surface)
        {
            self.next_is_wanted();
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for Above {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.surfaces().outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.screens_changed();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.screens_changed();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        if self.desk.shown.as_ref().is_some_and(|shown| shown.screen.output == Some(output)) {
            self.hide();
        }
        self.screens_changed();
    }
}

impl PresentationTimeHandler for Above {
    fn presentation_time_state(&mut self) -> &mut PresentationTimeState {
        &mut self.surfaces().timing
    }
    fn presented(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WpPresentationFeedback,
        _: &WlSurface,
        _: Vec<WlOutput>,
        time: PresentTime,
        _: u32,
        _: u64,
        _: WEnum<Kind>,
    ) {
        self.core_mut().draw.seen(Duration::new(time.tv_sec, time.tv_nsec));
    }
    fn discarded(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WpPresentationFeedback, _: &WlSurface) {
        self.core_mut().draw.not_seen();
    }
}

impl ShmHandler for Above {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.surfaces().shm
    }
}

impl ProvidesRegistryState for Above {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.surfaces().registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_dispatch2!(Above);
delegate_registry!(Above);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_are_rounded_to_the_safe_side() {
        let place = Rect::new(10, 10, 101, 50);
        assert_eq!(logical(place, 1.0, true), place);
        assert_eq!(logical(place, 1.5, true), Rect::new(7, 7, 67, 33));
        assert_eq!(logical(place, 1.5, false), Rect::new(6, 6, 68, 34));
        assert_eq!(logical(Rect::new(1, 1, 1, 1), 2.0, true).w, 0);
    }
}
