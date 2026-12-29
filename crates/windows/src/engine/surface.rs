//! Our window: the big picture. It lies over the game and takes neither the mouse nor the keyboard, so every click goes
//! to the game below it. When its size changes, Windows gets the new picture first and then the new place, so that the old
//! picture is never seen in the new place.
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use shiocore::Rect;
use shiocore_filters::Gpu;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::{
            Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D},
            Dxgi::{Common::*, *},
            Gdi::{CombineRgn, CreateRectRgn, DeleteObject, HRGN, RGN_OR, SetWindowRgn},
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, PCWSTR, w},
};

use super::seen::{self, Id};

const NAME: PCWSTR = w!("ShioCore");
/// It has to be the same at each change of the size.
const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

thread_local! {
    /// The screens are different now. Windows tells this to our window and not to our main loop.
    static SCREENS: Cell<bool> = const { Cell::new(false) };
}

pub fn screens_changed() -> bool {
    SCREENS.take()
}

pub struct Surface {
    pub window: HWND,
    chain: IDXGISwapChain2,
    /// Rings when Windows wants the next picture.
    pub bell: HANDLE,
    target: Option<ID3D11RenderTargetView>,
    /// On the desktop. The next picture is for this place.
    pub place: Rect,
    /// The parts of it that are ours. Empty: all of it.
    parts: Vec<Rect>,
    /// How big a picture is for Windows now.
    size: (i32, i32),
    /// The player can see it.
    pub shown: bool,
    above: Option<Above>,
    /// It has the sign of a window that lies above all others.
    on_top: bool,
    /// Since when Windows has a picture that it has not shown yet.
    pub waiting: Option<Instant>,
    /// It has another size or form now, and no picture for that yet.
    pub resized: bool,
    /// The last picture that was left out, and when.
    pub left_out: Option<(Instant, Duration)>,
}

/// Above which windows it lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Above {
    /// Of all, also of the taskbar.
    All,
    /// Of this one, and below everything that lies above that.
    Window(Id),
}

unsafe extern "system" fn heard(window: HWND, what: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    match what {
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => SCREENS.set(true),
        // Nobody but the engine closes it.
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    unsafe { DefWindowProcW(window, what, a, b) }
}

/// A window of ours that is only there to be seen.
pub fn make_window(owner: Option<HWND>) -> Result<HWND> {
    unsafe {
        let program: HINSTANCE = GetModuleHandleW(None)?.into();
        let class =
            WNDCLASSW { lpfnWndProc: Some(heard), hInstance: program, lpszClassName: NAME, ..Default::default() };
        // The second time it is there already, and that is fine.
        RegisterClassW(&class);
        let quiet = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(quiet, NAME, NAME, WS_POPUP, 0, 0, 8, 8, owner, None, Some(program), None);
        window.context("no window")
    }
}

impl Surface {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let window = make_window(None)?;
        unsafe {
            // A window of this kind stays invisible until somebody says how solid it is.
            SetLayeredWindowAttributes(window, Default::default(), 255, LWA_ALPHA)?;
            let card = gpu.device.cast::<IDXGIDevice>()?.GetAdapter()?;
            let factory: IDXGIFactory2 = card.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 8,
                Height: 8,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: FLAGS.0 as u32,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForHwnd(&gpu.device, window, &desc, None, None);
            let chain: IDXGISwapChain2 = chain.context("no way to show pictures")?.cast()?;
            _ = factory.MakeWindowAssociation(window, DXGI_MWA_NO_WINDOW_CHANGES);
            chain.SetMaximumFrameLatency(1)?;
            let bell = chain.GetFrameLatencyWaitableObject();
            Ok(Self {
                window,
                chain,
                bell,
                target: None,
                place: Rect::new(0, 0, 8, 8),
                parts: Vec::new(),
                size: (8, 8),
                shown: false,
                above: None,
                on_top: false,
                // It rings once before the first picture, and somebody has to hear that.
                waiting: Some(Instant::now()),
                resized: true,
                left_out: None,
            })
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (self.place.w, self.place.h)
    }

    /// From now on it belongs to this place of the desktop. `parts`: what of that is ours, empty: everything.
    pub fn stand(&mut self, place: Rect, parts: Vec<Rect>) {
        if self.place == place && self.parts == parts {
            return;
        }
        let (x, y) = (place.x - self.place.x, place.y - self.place.y);
        let along = |part: &Rect| Rect { x: part.x + x, y: part.y + y, ..*part };
        let went_along = parts.iter().copied().eq(self.parts.iter().map(along));
        let same = (place.w, place.h) == self.size() && went_along;
        (self.place, self.parts) = (place, parts);
        if same && !self.resized {
            // Only another place, the picture is still right.
            self.go();
        } else {
            self.resized = true;
        }
    }

    /// Puts the window where it belongs.
    fn go(&self) {
        let (Rect { x, y, w, h }, quiet) = (self.place, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER);
        unsafe {
            _ = SetWindowRgn(self.window, self.form(), false);
            _ = SetWindowPos(self.window, None, x, y, w, h, quiet);
        }
    }
    /// The parts in the words of Windows, counted from the corner of the window. None: all of it.
    fn form(&self) -> Option<HRGN> {
        let corner = (self.place.x, self.place.y);
        let one = |part: &Rect| {
            let (x, y) = (part.x - corner.0, part.y - corner.1);
            unsafe { CreateRectRgn(x, y, x + part.w, y + part.h) }
        };
        let mut parts = self.parts.iter().map(one);
        let all = parts.next()?;
        for part in parts {
            unsafe {
                CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
                _ = DeleteObject(part.into());
            }
        }
        // Windows takes it and throws it away itself.
        Some(all)
    }

    /// From now on everything without another target is drawn into it.
    pub fn begin(&mut self, gpu: &Gpu) -> Result<()> {
        if self.size != self.size() {
            self.target = None;
            gpu.draw_into(None);
            let (w, h) = self.size();
            unsafe {
                // Windows only throws the old pictures away when really nobody has them any more.
                gpu.context.ClearState();
                gpu.context.Flush();
                self.chain.ResizeBuffers(0, w as u32, h as u32, DXGI_FORMAT_UNKNOWN, FLAGS)?;
            }
            self.size = (w, h);
        }
        if self.target.is_none() {
            let mut target = None;
            unsafe {
                let picture: ID3D11Texture2D = self.chain.GetBuffer(0)?;
                gpu.device.CreateRenderTargetView(&picture, None, Some(&mut target))?;
            }
            self.target = target;
        }
        gpu.draw_into(self.target.clone());
        Ok(())
    }

    /// Gives the finished picture to Windows.
    pub fn hand_over(&mut self) -> Result<()> {
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)) }.ok().context("a picture could not be shown")?;
        if self.resized {
            self.go();
        }
        (self.waiting, self.resized, self.left_out) = (Some(Instant::now()), false, None);
        Ok(())
    }

    /// Shows it above these windows. Only when it has a picture, otherwise it would be black for a moment. The answer:
    /// something changed.
    pub fn show(&mut self, above: Above) -> bool {
        if self.resized || (self.shown && self.above == Some(above)) {
            return false;
        }
        let after = match above {
            Above::All => Some(HWND_TOPMOST),
            // The one that lies right above the game. Below that one is above the game.
            Above::Window(id) => match unsafe { GetWindow(seen::handle(id), GW_HWNDPREV) } {
                // It stands there already, but maybe nobody can see it yet.
                Ok(before) if before == self.window => None,
                Ok(before) => Some(before),
                Err(_) => Some(HWND_TOP),
            },
        };
        if after.is_some() || !self.shown {
            let quiet = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            let order = if after.is_none() { SWP_NOZORDER } else { Default::default() };
            unsafe {
                if std::mem::replace(&mut self.on_top, above == Above::All) && !self.on_top {
                    // It has to come out of there first.
                    _ = SetWindowPos(self.window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, quiet);
                }
                _ = SetWindowPos(self.window, after, 0, 0, 0, 0, quiet | order);
            }
        }
        self.is_shown(above)
    }
    fn is_shown(&mut self, above: Above) -> bool {
        (self.shown, self.above) = (true, Some(above));
        true
    }
    /// Other windows changed their order, so ours has to find its place again.
    pub fn order_changed(&mut self) {
        self.above = None;
    }
    pub fn id(&self) -> Id {
        seen::id(self.window)
    }

    pub fn hide(&mut self) {
        if std::mem::replace(&mut self.shown, false) {
            _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
        // What is in it now is old when it comes back.
        (self.above, self.resized, self.left_out) = (None, true, None);
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            _ = DestroyWindow(self.window);
            _ = CloseHandle(self.bell);
        }
    }
}
