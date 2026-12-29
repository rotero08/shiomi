//! The small screen that belongs to the game: a Wayland server that only its own Xwayland talks to.
use std::process::Stdio;

use anyhow::{Context, Result, anyhow};
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        renderer::{ImportDma, gles::GlesRenderer, utils::on_commit_buffer_handler},
    },
    delegate_compositor, delegate_dmabuf, delegate_drm_syncobj, delegate_output, delegate_pointer_constraints,
    delegate_relative_pointer, delegate_seat, delegate_shm, delegate_viewporter, delegate_xwayland_shell,
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::{KeyboardHandle, XkbConfig},
        pointer::{CursorImageStatus, PointerHandle},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{Interest, LoopHandle, RegistrationToken},
        wayland_server::{
            Client, DisplayHandle, Resource,
            protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            BufferAssignment, CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes,
            TraversalAction, add_blocker, add_pre_commit_hook, with_states, with_surface_tree_downward,
        },
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier, get_dmabuf},
        drm_syncobj::{DrmSyncobjCachedState, DrmSyncobjHandler, DrmSyncobjState},
        output::OutputHandler,
        pointer_constraints::{PointerConstraintsHandler, PointerConstraintsState},
        relative_pointer::RelativePointerManagerState,
        shm::{ShmHandler, ShmState},
        viewporter::ViewporterState,
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{X11Wm, XWayland, XWaylandClientData, XWaylandEvent},
};

use crate::{focus::Focus, graphics, host::Host, say, state::State};

pub struct Game {
    pub dh: DisplayHandle,
    compositor: CompositorState,
    shm: ShmState,
    dmabuf: DmabufState,
    syncobj: Option<DrmSyncobjState>,
    xshell: XWaylandShellState,
    seats: SeatState<State>,
    pub seat: Seat<State>,
    pub keyboard: KeyboardHandle<State>,
    pub pointer: PointerHandle<State>,
    output: Output,
}

impl Game {
    pub fn new(dh: DisplayHandle, graphics: &GlesRenderer, screen: (i32, i32), rate: i32) -> Result<Self> {
        let mut dmabuf = DmabufState::new();
        let syncobj = match share_pictures(&dh, &mut dmabuf, graphics) {
            Ok(syncobj) => syncobj,
            Err(e) => {
                say!("pictures go through the processor, which is slower: {e:#}");
                None
            }
        };
        let mut seats = SeatState::new();
        let mut seat: Seat<State> = seats.new_wl_seat(&dh, "seat0");
        // The desktop's real layout comes with its first message.
        let keyboard = seat.add_keyboard(XkbConfig::default(), 400, 30).map_err(|e| anyhow!("the keyboard: {e:?}"))?;
        let pointer = seat.add_pointer();
        ViewporterState::new::<State>(&dh);
        PointerConstraintsState::new::<State>(&dh);
        RelativePointerManagerState::new::<State>(&dh);
        let about = PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "ShioCore".into(),
            model: "Screen".into(),
        };
        let output = Output::new("game".into(), about);
        output.create_global::<State>(&dh);
        output.change_current_state(None, Some(Transform::Normal), None, Some((0, 0).into()));
        let game = Self {
            compositor: CompositorState::new::<State>(&dh),
            shm: ShmState::new::<State>(&dh, Vec::new()),
            dmabuf,
            syncobj,
            xshell: XWaylandShellState::new::<State>(&dh),
            seats,
            seat,
            keyboard,
            pointer,
            output,
            dh,
        };
        game.set_screen(screen, rate);
        Ok(game)
    }

    /// How big the game believes its screen is.
    pub fn screen(&self) -> (i32, i32) {
        self.output.current_mode().map_or((1280, 720), |mode| (mode.size.w, mode.size.h))
    }
    pub fn rate(&self) -> i32 {
        self.output.current_mode().map_or(60_000, |mode| mode.refresh)
    }

    pub fn set_screen(&self, (w, h): (i32, i32), rate: i32) {
        let mode =
            Mode { size: (w.clamp(320, 16384), h.clamp(200, 16384)).into(), refresh: rate.clamp(10_000, 1_000_000) };
        let old = self.output.current_mode();
        if old == Some(mode) {
            return;
        }
        say!("the game's screen: {}x{} with {} Hz", mode.size.w, mode.size.h, f64::from(mode.refresh) / 1000.0);
        self.output.change_current_state(Some(mode), None, None, None);
        self.output.set_preferred(mode);
        if let Some(old) = old {
            self.output.delete_mode(old);
        }
    }
}

/// Pictures stay on the graphics card on their way from the game to us.
fn share_pictures(
    dh: &DisplayHandle,
    dmabuf: &mut DmabufState,
    renderer: &GlesRenderer,
) -> Result<Option<DrmSyncobjState>> {
    let (node, card) = graphics::signs(renderer.egl_context().display())?;
    say!("the graphics card is {node}, explicit sync: {}", card.is_some());
    let formats = DmabufFeedbackBuilder::new(node.dev_id(), renderer.dmabuf_formats()).build().context("formats")?;
    dmabuf.create_global_with_default_feedback::<State>(dh, &formats);
    // Only with this the card's work is done in the right order on NVIDIA.
    Ok(card.map(|card| DrmSyncobjState::new::<State>(dh, card)))
}

/// Smithay starts the X server without our environment. These settings choose the graphics card and its driver, and
/// with the folders the driver finds the shaders that it made at the last start.
fn is_for_the_card(name: &str) -> bool {
    const BEGIN: [&str; 9] = ["__GL", "__EGL_", "__NV_", "MESA_", "LIBGL_", "DRI_", "GBM_", "EGL_", "NVIDIA_"];
    ["HOME", "XDG_CACHE_HOME"].contains(&name) || BEGIN.iter().any(|begin| name.starts_with(begin))
}

/// Starts the game's X server. `x_ready` goes on as soon as it runs.
pub fn start_x(handle: &LoopHandle<'static, State>, dh: &DisplayHandle) -> Result<RegistrationToken> {
    let settings = std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(is_for_the_card));
    let (xwayland, client) = XWayland::spawn(dh, None, settings, false, Stdio::null(), Stdio::inherit(), |_| ())
        .context("the program Xwayland is needed and could not be started")?;
    let inner = handle.clone();
    handle
        .insert_source(xwayland, move |event, _, state| match event {
            XWaylandEvent::Ready { x11_socket, display_number } => {
                match X11Wm::start_wm(inner.clone(), x11_socket, client.clone()) {
                    Ok(manager) => state.x_ready(manager, format!(":{display_number}")),
                    Err(e) => state.finish(Some(format!("The game's screen could not be started: {e}"))),
                }
            }
            XWaylandEvent::Error => state.finish(Some("The game's screen could not be started.".into())),
        })
        .map_err(|e| anyhow!("Xwayland: {}", e.error))
}

/// Tells the game's side that its pictures were shown, so that it draws the next ones.
pub fn send_frames(surfaces: impl IntoIterator<Item = WlSurface>, time: u32) {
    for surface in surfaces {
        with_surface_tree_downward(
            &surface,
            (),
            |_, _, _| TraversalAction::DoChildren(()),
            |_, states, _| {
                for callback in states.cached_state.get::<SurfaceAttributes>().current().frame_callbacks.drain(..) {
                    callback.done(time);
                }
            },
            |_, _, _| true,
        );
    }
}

/// A picture is used only when the graphics card has finished it.
fn wait_for_card(state: &mut State, surface: &WlSurface) {
    let (point, dmabuf) = with_states(surface, |states| {
        let point = states.cached_state.get::<DrmSyncobjCachedState>().pending().acquire_point.clone();
        let dmabuf = match states.cached_state.get::<SurfaceAttributes>().pending().buffer.as_ref() {
            Some(BufferAssignment::NewBuffer(buffer)) => get_dmabuf(buffer).cloned().ok(),
            _ => None,
        };
        (point, dmabuf)
    });
    let (Some(dmabuf), Some(client)) = (dmabuf, surface.client()) else { return };
    let cleared = move |state: &mut State| {
        let dh = state.game.dh.clone();
        state.client_compositor_state(&client).blocker_cleared(state, &dh);
    };
    if let Some(point) = point {
        if let Ok((blocker, source)) = point.generate_blocker() {
            let wait = state.core.handle.insert_source(source, move |_, _, state| {
                cleared(state);
                Ok(())
            });
            if wait.is_ok() {
                add_blocker(surface, blocker);
            }
        }
    } else if let Ok((blocker, source)) = dmabuf.generate_blocker(Interest::READ) {
        let wait = state.core.handle.insert_source(source, move |_, _, state| {
            cleared(state);
            Ok(())
        });
        if wait.is_ok() {
            add_blocker(surface, blocker);
        }
    }
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.game.compositor
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        // Nobody else can connect, there is no socket for it.
        &client.get_data::<XWaylandClientData>().expect("only Xwayland is a client").compositor_state
    }
    fn new_surface(&mut self, surface: &WlSurface) {
        add_pre_commit_hook::<Self, _>(surface, |state, _, surface| wait_for_card(state, surface));
    }
    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if self.own.mouse.is_picture(surface) {
            self.pointer_picture_changed();
        } else {
            self.game_drew(surface);
        }
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}
impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.game.shm
    }
}
impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.game.dmabuf
    }
    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        match self.core.draw.renderer.import_dmabuf(&dmabuf, None) {
            Ok(_) => drop(notifier.successful::<State>()),
            Err(e) => {
                say!("a picture of the game could not be taken: {e}");
                notifier.failed();
            }
        }
    }
}
impl DrmSyncobjHandler for State {
    fn drm_syncobj_state(&mut self) -> Option<&mut DrmSyncobjState> {
        self.game.syncobj.as_mut()
    }
}
impl OutputHandler for State {}
impl PointerConstraintsHandler for State {
    fn new_constraint(&mut self, _: &WlSurface, _: &PointerHandle<Self>) {
        self.core.changed = true;
    }
    fn cursor_position_hint(&mut self, surface: &WlSurface, _: &PointerHandle<Self>, at: Point<f64, Logical>) {
        self.pointer_wanted_at(surface, at);
    }
}
impl SeatHandler for State {
    type KeyboardFocus = Focus;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;
    fn seat_state(&mut self) -> &mut SeatState<State> {
        &mut self.game.seats
    }
    fn cursor_image(&mut self, _: &Seat<Self>, image: CursorImageStatus) {
        self.pointer_picture(image);
    }
}
impl XWaylandShellHandler for State {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.game.xshell
    }
}

delegate_compositor!(State);
delegate_shm!(State);
delegate_dmabuf!(State);
delegate_drm_syncobj!(State);
delegate_output!(State);
delegate_seat!(State);
delegate_viewporter!(State);
delegate_pointer_constraints!(State);
delegate_relative_pointer!(State);
delegate_xwayland_shell!(State);
