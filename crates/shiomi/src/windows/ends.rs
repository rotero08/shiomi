//! Windows asks every window when the person logs out or the computer is switched off. Our own window can be closed then,
//! so this one is always there, and nobody ever sees it.
use std::{cell::RefCell, thread, time::Duration};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

thread_local! {
    static TELL: RefCell<Option<Sender<()>>> = const { RefCell::new(None) };
}

/// Tells when we have to end.
pub fn hear(tell: Sender<()>) -> Result<()> {
    thread::Builder::new().name("the end".into()).spawn(move || {
        TELL.set(Some(tell));
        if let Err(e) = wait() {
            log::warn!("Windows can't end Shiomi in order: {e:#}");
        }
    })?;
    Ok(())
}

fn wait() -> Result<()> {
    let module = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(answer),
        hInstance: module,
        lpszClassName: w!("shiomi-end"),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&class);
        // Windows only asks real windows, so this is no window for messages alone.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("Shiomi"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module),
            None,
        )
        .context("a window that is asked")?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

unsafe extern "system" fn answer(window: HWND, message: u32, word: WPARAM, more: LPARAM) -> LRESULT {
    match message {
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION if word.0 != 0 => {
            TELL.with_borrow(|tell| tell.as_ref().map(|tell| tell.send_blocking(())));
            // As soon as this answer is there, Windows may end us. The app itself ends much sooner.
            thread::sleep(Duration::from_secs(4));
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, word, more) },
    }
}
