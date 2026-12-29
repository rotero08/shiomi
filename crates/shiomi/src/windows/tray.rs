//! The small icon beside the clock of Windows.
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    thread,
};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use shiomi_look::{Language, t, tf};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
                NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONDATAW_0, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::tray::Click;

/// Something happened to our icon.
const TOUCHED: u32 = WM_APP + 1;
/// The icon was chosen with the keyboard. Windows has a name for it, but not in our library.
const CHOSEN: u32 = NIN_SELECT + 1;

/// The icon while it is there.
pub struct Shown {
    wait: Arc<AtomicU8>,
    seen: Arc<AtomicBool>,
    window: isize,
    done: mpsc::Receiver<()>,
}

struct Small {
    say: Sender<Click>,
    wait: Arc<AtomicU8>,
    seen: Arc<AtomicBool>,
    /// Windows says this when the bar with the clock is new, for example after its crash.
    bar_is_new: u32,
    /// The bar is light, so the icon is dark.
    light: bool,
}

thread_local! {
    static SMALL: RefCell<Option<Small>> = const { RefCell::new(None) };
}

impl Shown {
    /// `wait`: seconds for "big in some seconds".
    pub fn new(say: Sender<Click>, wait: u8, _: Language) -> Result<Self> {
        let (wait, seen) = (Arc::new(AtomicU8::new(wait)), Arc::new(AtomicBool::new(false)));
        let small = Small { say, wait: wait.clone(), seen: seen.clone(), bar_is_new: 0, light: light_bar() };
        let (ready, window) = mpsc::channel();
        let (end, done) = mpsc::channel();
        thread::Builder::new().name("the small icon".into()).spawn(move || {
            _ = ready.send(open(small));
            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
                unsafe { DispatchMessageW(&message) };
            }
            _ = end.send(());
        })?;
        let window = window.recv().context("its thread is gone")??;
        Ok(Self { wait, seen, window, done })
    }
    /// The menu is made anew each time, so its language needs no word here.
    pub fn update(&self, wait: u8, _: Language) {
        self.wait.store(wait, Ordering::Relaxed);
    }
    /// The bar with the clock shows it.
    pub fn is_seen(&self) -> bool {
        self.seen.load(Ordering::Relaxed)
    }
    pub fn remove(self) {
        // Otherwise it would stay until somebody moves the mouse over it.
        _ = unsafe { PostMessageW(Some(HWND(self.window as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        _ = self.done.recv_timeout(std::time::Duration::from_millis(500));
    }
}

/// A window that nobody sees, because an icon needs one for its messages.
fn open(mut small: Small) -> Result<isize> {
    unsafe {
        let module = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(answer),
            hInstance: module,
            lpszClassName: w!("shiomi-icon"),
            ..Default::default()
        };
        // For the second time it is there already.
        RegisterClassW(&class);
        small.bar_is_new = RegisterWindowMessageW(w!("TaskbarCreated"));
        SMALL.set(Some(small));
        let (class, name) = (class.lpszClassName, w!("Shiomi"));
        let window =
            CreateWindowExW(WS_EX_TOOLWINDOW, class, name, WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)
                .context("a window for the small icon")?;
        show(window);
        Ok(window.0 as isize)
    }
}

/// When the computer starts, we may be there before the bar. Then Windows calls us when it comes.
fn show(window: HWND) {
    let there = unsafe {
        let icon = about(window);
        _ = Shell_NotifyIconW(NIM_DELETE, &icon);
        Shell_NotifyIconW(NIM_ADD, &icon).as_bool() && Shell_NotifyIconW(NIM_SETVERSION, &icon).as_bool()
    };
    if !there {
        log::info!("no place for the small icon now");
    }
    SMALL.with_borrow(|small| small.iter().for_each(|small| small.seen.store(there, Ordering::Relaxed)));
}

fn about(window: HWND) -> NOTIFYICONDATAW {
    let mut icon = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: TOUCHED,
        hIcon: small_icon(light_bar()).unwrap_or_default(),
        Anonymous: NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 },
        ..Default::default()
    };
    icon.szTip.iter_mut().zip("Shiomi".encode_utf16()).for_each(|(to, letter)| *to = letter);
    icon
}

/// Somebody changed the colours of Windows. White on a light bar would not be seen.
fn new_colours(window: HWND) {
    let light = light_bar();
    let other = SMALL.with_borrow_mut(|small| {
        small.as_mut().is_some_and(|small| std::mem::replace(&mut small.light, light) != light)
    });
    if other {
        _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &about(window)) };
    }
}

/// Is the bar with the clock light? Where Windows doesn't say it, it is dark.
fn light_bar() -> bool {
    const COLOURS: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let (mut light, mut size) = (0u32, 4u32);
    let (name, to) = (w!("SystemUsesLightTheme"), Some((&raw mut light).cast()));
    let said = unsafe { RegGetValueW(HKEY_CURRENT_USER, COLOURS, name, RRF_RT_REG_DWORD, None, to, Some(&mut size)) };
    said.is_ok() && light != 0
}

/// Our icon of one colour, as small as this screen wants it. `build.rs` says which number is which.
fn small_icon(light_bar: bool) -> Option<HICON> {
    // Windows takes a very small address as a number.
    let number = PCWSTR(std::ptr::without_provenance(if light_bar { 3 } else { 2 }));
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let icon = LoadImageW(Some(module.into()), number, IMAGE_ICON, w, h, LR_SHARED).ok()?;
        Some(HICON(icon.0))
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, word: WPARAM, more: LPARAM) -> LRESULT {
    let bar_is_new = SMALL.with_borrow(|small| small.as_ref().map_or(0, |small| small.bar_is_new));
    match message {
        TOUCHED => match more.0 as u32 & 0xffff {
            NIN_SELECT | CHOSEN => say(Click::Open),
            WM_CONTEXTMENU => menu(window),
            _ => {}
        },
        WM_CLOSE => unsafe {
            _ = Shell_NotifyIconW(NIM_DELETE, &about(window));
            _ = DestroyWindow(window);
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        WM_SETTINGCHANGE => new_colours(window),
        message if message == bar_is_new && message != 0 => show(window),
        _ => return unsafe { DefWindowProcW(window, message, word, more) },
    }
    LRESULT(0)
}

fn say(click: Click) {
    SMALL.with_borrow(|small| {
        if let Some(small) = small {
            _ = small.say.send_blocking(click);
        }
    });
}

fn menu(window: HWND) {
    let wait = SMALL.with_borrow(|small| small.as_ref().map_or(3, |small| small.wait.load(Ordering::Relaxed)));
    let lines = [
        (Click::Count, tf("Big in {} seconds", &[&wait])),
        (Click::Open, t("Open Shiomi").to_owned()),
        (Click::End, t("End Shiomi").to_owned()),
    ];
    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (number, (click, text)) in (1..).zip(&lines) {
            if *click == Click::End {
                _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
            _ = AppendMenuW(menu, MF_STRING, number, &HSTRING::from(text));
        }
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        // Without this the menu stays when the person clicks beside it.
        _ = SetForegroundWindow(window);
        let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, how, at.x, at.y, None, window, None).0;
        _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        _ = DestroyMenu(menu);
        chosen
    };
    if let Some((click, _)) = usize::try_from(chosen - 1).ok().and_then(|at| lines.get(at)) {
        say(*click);
    }
}
