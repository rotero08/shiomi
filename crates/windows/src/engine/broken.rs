//! When something breaks that is not ours, for example inside the driver of the graphics card, this program ends at once.
//! Its picture goes away and the player sees the game itself, until the program that started us starts us again. Without
//! this Windows would write a report first, and our last picture would stay on the screen for up to 13 seconds, dead.
use std::io::Write;

use shiocore_engine::say;
use windows::{
    Win32::System::{
        Diagnostics::Debug::{EXCEPTION_POINTERS, EXCEPTION_RECORD, SetUnhandledExceptionFilter},
        ProcessStatus::GetMappedFileNameW,
        Threading::{GetCurrentProcess, TerminateProcess},
    },
    core::HRESULT,
};

/// What the system hears at our end. Any number but 0.
const BROKEN: u32 = 3;
/// A program made with Microsoft's C++ threw an error, and nobody caught it.
const THROWN: i32 = 0xE06D_7363_u32 as i32;

/// From now on it works like that.
pub fn end_at_once() {
    // SAFETY: the function stays as long as the program.
    unsafe { SetUnhandledExceptionFilter(Some(broken)) };
}

/// Without a goodbye: nobody knows which parts still answer.
pub fn leave() -> ! {
    // SAFETY: it is our own process.
    _ = unsafe { TerminateProcess(GetCurrentProcess(), BROKEN) };
    std::process::abort()
}

/// The graphics card is gone, or its driver was started again. Nothing works any more that was made before.
pub fn card_is_gone(why: &windows::core::Error) -> ! {
    say!("the graphics card is gone: {why}");
    leave()
}

unsafe extern "system" fn broken(what: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows gives both, or nothing.
    if let Some(record) = unsafe { what.as_ref().and_then(|what| what.ExceptionRecord.as_ref()) } {
        tell(record);
    }
    leave()
}

/// It asks for no memory, because the fault can be in there.
fn tell(record: &EXCEPTION_RECORD) {
    let code = record.ExceptionCode;
    // For such an error the place itself says nothing, but the file that threw it is known.
    let place = if code.0 == THROWN { record.ExceptionInformation[3] as *const _ } else { record.ExceptionAddress };
    let mut name = [0; 260];
    let length = unsafe { GetMappedFileNameW(GetCurrentProcess(), place, &mut name) } as usize;
    let start = name[..length].iter().rposition(|letter| *letter == u16::from(b'\\')).map_or(0, |at| at + 1);
    let mut plain = [0; 260];
    for (to, from) in plain.iter_mut().zip(&name[start..length]) {
        *to = u8::try_from(*from).unwrap_or(b'?');
    }
    let file = std::str::from_utf8(&plain[..length - start]).unwrap_or("?");
    let mut line = [0; 300];
    let mut rest = &mut line[..];
    let _ = writeln!(rest, "something broke in {file}: {:?}, at {:?}", HRESULT(code.0), record.ExceptionAddress);
    let left = rest.len();
    let _ = std::io::stderr().write_all(&line[..300 - left]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_without_a_file_is_told_too() {
        tell(&EXCEPTION_RECORD::default());
    }
}
