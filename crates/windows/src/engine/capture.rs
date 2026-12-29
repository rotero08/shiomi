//! Takes the picture of a window, again and again, whenever something new is in it. Windows does that by itself and lays
//! each picture into the memory of the graphics card.
use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use windows::{
    Foundation::{Metadata::ApiInformation, TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Device, ID3D11Texture2D},
            Dxgi::IDXGIDevice,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, SetWindowLongW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW},
    },
    core::{Interface, factory, h},
};

/// Room for so many pictures: the last one, one that the card still reads, and the next one.
const ROOM: i32 = 3;
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
/// Newer versions of Windows give more than 60 pictures a second if somebody asks for it. In steps of 100 billionths.
const LEAST_PAUSE: TimeSpan = TimeSpan { Duration: 10_000 };
/// After a window has got another size, its next picture mostly comes by itself. A still window may send none.
pub const PATIENCE: Duration = Duration::from_millis(60);

/// The way for pictures of one window.
pub struct Shot {
    device: IDirect3DDevice,
    item: GraphicsCaptureItem,
    /// Is called on another thread for each new picture.
    came: Arc<dyn Fn() + Send + Sync>,
    way: Way,
    /// The newest picture. It stays, because a still window sends no other one. Whoever reads from it keeps it until the
    /// card is done, otherwise Windows draws the next one over it.
    pub last: Option<Rc<Taken>>,
    /// Since when the window has a size for which no picture came yet.
    pub missing: Option<Instant>,
}

/// One picture. Windows gets its place back when nobody has it any more.
pub struct Taken {
    frame: Direct3D11CaptureFrame,
    /// It can be bigger than the picture in its upper left corner.
    pub texture: ID3D11Texture2D,
    pub size: (i32, i32),
    /// On the clock of `clock::now`.
    pub born: Duration,
}

impl Drop for Taken {
    fn drop(&mut self) {
        _ = self.frame.Close();
    }
}

/// Room for pictures of one size, and somebody who fills it.
struct Way {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
}

impl Way {
    fn open(device: &IDirect3DDevice, item: &GraphicsCaptureItem, came: &Arc<dyn Fn() + Send + Sync>) -> Result<Self> {
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(device, FORMAT, ROOM, size)?;
        let session = pool.CreateCaptureSession(item)?;
        // The game's pointer is drawn by us. The other two exist only in newer versions of Windows.
        session.SetIsCursorCaptureEnabled(false).context("this Windows is too old")?;
        _ = session.SetIsBorderRequired(false);
        _ = session.SetMinUpdateInterval(LEAST_PAUSE);
        let came = came.clone();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            came();
            Ok(())
        }))?;
        session.StartCapture()?;
        Ok(Self { pool, session, size })
    }
}

impl Drop for Way {
    fn drop(&mut self) {
        _ = self.session.Close();
        _ = self.pool.Close();
    }
}

/// Says why it cannot work here, before anything of ours is on the screen.
pub fn check() -> Result<()> {
    let session = h!("Windows.Graphics.Capture.GraphicsCaptureSession");
    let new = GraphicsCaptureSession::IsSupported().unwrap_or(false)
        && ApiInformation::IsPropertyPresent(session, h!("IsCursorCaptureEnabled")).unwrap_or(false);
    ensure!(new, "This needs Windows 10 of May 2020 (version 2004) or a newer one.");
    Ok(())
}

/// The card in the words of this part of Windows.
pub fn device(device: &ID3D11Device) -> Result<IDirect3DDevice> {
    let device = device.cast::<IDXGIDevice>()?;
    Ok(unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device) }?.cast()?)
}

/// Windows only gives pictures of windows that stand among the open programs. Boxes and menus do not, and neither do the
/// games made with KiriKiri. With a sign on the window it works, and that sign is only needed for this moment.
fn item(window: HWND) -> Result<GraphicsCaptureItem> {
    let ask = || -> windows::core::Result<GraphicsCaptureItem> {
        unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window) }
    };
    if let Ok(item) = ask() {
        return Ok(item);
    }
    let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) };
    let open = (style | WS_EX_APPWINDOW.0 as i32) & !(WS_EX_TOOLWINDOW.0 as i32);
    unsafe { SetWindowLongW(window, GWL_EXSTYLE, open) };
    let item = ask();
    unsafe { SetWindowLongW(window, GWL_EXSTYLE, style) };
    item.context("Windows gives no picture of this window")
}

impl Shot {
    pub fn new(device: &IDirect3DDevice, window: HWND, came: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let (item, came): (_, Arc<dyn Fn() + Send + Sync>) = (item(window)?, Arc::new(came));
        let way = Way::open(device, &item, &came)?;
        Ok(Self { device: device.clone(), item, came, way, last: None, missing: None })
    }

    /// From the beginning. Only then Windows sends a picture for sure, also of a window in which nothing happens.
    pub fn start_over(&mut self) -> Result<()> {
        (self.last, self.missing) = (None, None);
        self.way = Way::open(&self.device, &self.item, &self.came)?;
        Ok(())
    }

    /// Fetches the newest picture. The answer: there was one. Older ones that nobody has seen are thrown away.
    pub fn renew(&mut self) -> Result<bool> {
        let mut new = false;
        while let Ok(frame) = self.way.pool.TryGetNextFrame() {
            let (size, room) = (frame.ContentSize()?, self.way.size);
            let texture: ID3D11Texture2D =
                unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
            // In steps of 100 billionths of a second.
            let born = Duration::from_nanos(frame.SystemRelativeTime()?.Duration.max(0) as u64 * 100);
            let taken = Taken { frame, size: (size.Width, size.Height), born, texture };
            if taken.is_whole() {
                (self.last, self.missing, new) = (Some(Rc::new(taken)), None, true);
                continue;
            }
            // The window is bigger now. A few more pictures like this one can still be on their way.
            drop(taken);
            self.missing.get_or_insert_with(Instant::now);
            if size.Width > room.Width || size.Height > room.Height {
                // All pictures from before end together with their room.
                (self.last, self.way.size, new) = (None, size, false);
                self.way.pool.Recreate(&self.device, FORMAT, ROOM, size)?;
            }
        }
        Ok(new)
    }
}

impl Taken {
    /// Windows says how big the window is, but the picture may still have the room of the old size. To read behind its end
    /// would cost us the graphics card.
    fn is_whole(&self) -> bool {
        let mut room = D3D11_TEXTURE2D_DESC::default();
        unsafe { self.texture.GetDesc(&mut room) };
        let fits = |dots: i32, room: u32| dots > 0 && dots as u32 <= room;
        fits(self.size.0, room.Width) && fits(self.size.1, room.Height)
    }
}
