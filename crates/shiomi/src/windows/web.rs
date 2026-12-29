//! Fetches one file from the internet, with what Windows brings for it.
use std::{
    ffi::c_void,
    io::Write,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, bail, ensure};
use windows::{
    Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetTimeouts,
    },
    core::{Error, HSTRING, PCWSTR, w},
};

struct Handle(*mut c_void);

impl Handle {
    fn new(from: *mut c_void) -> Result<Self> {
        if from.is_null() { Err(Error::from_thread().into()) } else { Ok(Self(from)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// `https://name:port/path` in its parts: is it a safe way, name, port, path.
fn parts(address: &str) -> Option<(bool, &str, u16, &str)> {
    let (safe, rest) = match address.split_once("://")? {
        ("https", rest) => (true, rest),
        ("http", rest) => (false, rest),
        _ => return None,
    };
    let (host, path) = rest.split_at(rest.find('/')?);
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, port.parse().ok()?),
        None => (host, if safe { 443 } else { 80 }),
    };
    (!name.is_empty()).then_some((safe, name, port, path))
}

/// Writes the file at this address into `to`, but never more than `most` bytes. Ends early when `stop` is set.
/// Nothing about the person or the computer is sent, only our name.
pub fn fetch(address: &str, most: u64, stop: &AtomicBool, to: &mut dyn Write) -> Result<()> {
    let (safe, name, port, path) = parts(address).context("no address")?;
    let none = PCWSTR::null();
    let session =
        Handle::new(unsafe { WinHttpOpen(w!("Shiomi"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, none, none, 0) })?;
    unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 15_000) }?;
    let server = Handle::new(unsafe { WinHttpConnect(session.0, &HSTRING::from(name), port, 0) })?;
    let flags = if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
    let path = HSTRING::from(path);
    let asked = Handle::new(unsafe { WinHttpOpenRequest(server.0, w!("GET"), &path, none, none, null(), flags) })?;
    unsafe { WinHttpSendRequest(asked.0, None, None, 0, 0, 0) }.context("ask the server")?;
    unsafe { WinHttpReceiveResponse(asked.0, null_mut()) }.context("no answer")?;
    let (mut code, mut size) = (0u32, 4u32);
    let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    unsafe { WinHttpQueryHeaders(asked.0, what, none, Some((&raw mut code).cast()), &mut size, null_mut()) }?;
    ensure!(code == 200, "the server says {code}");
    let (mut piece, mut all) = (vec![0u8; 64 * 1024], 0u64);
    loop {
        if stop.load(Ordering::Relaxed) {
            bail!("not now");
        }
        let mut got = 0;
        unsafe { WinHttpReadData(asked.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut got) }
            .context("the way to the server broke")?;
        if got == 0 {
            return Ok(());
        }
        all += u64::from(got);
        ensure!(all <= most, "the file is bigger than it should be");
        to.write_all(&piece[..got as usize])?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_has_parts() {
        assert_eq!(parts("https://a.b/c/d"), Some((true, "a.b", 443, "/c/d")));
        assert_eq!(parts("http://10.0.2.100:81/x"), Some((false, "10.0.2.100", 81, "/x")));
        for bad in ["a.b/c", "ftp://a/b", "https:///x", "https://a.b", "https://a:b/c"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
    }
}
