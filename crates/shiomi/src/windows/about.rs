//! What we have to know about this computer.
use anyhow::Result;
use windows::{
    Win32::{
        Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1},
        System::{
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::GetLocalTime,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// Date and time as a clock on the wall here shows them, made for names of files.
pub fn clock() -> Result<(String, String)> {
    let now = unsafe { GetLocalTime() };
    let date = format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
    Ok((date, format!("{:02}.{:02}.{:02}", now.wHour, now.wMinute, now.wSecond)))
}

/// How many graphics cards there are. Looking wakes none of them up.
pub fn cards() -> usize {
    let Ok(all) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return 0 };
    let cards = (0..).map_while(|number| unsafe { all.EnumAdapters1(number) }.ok());
    let real = |about: &u32| about & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0;
    cards.filter_map(|card| unsafe { card.GetDesc1() }.ok().map(|about| about.Flags)).filter(real).count()
}

/// For a report about a fault.
pub fn text() -> String {
    let of = |name: PCWSTR| word(name).unwrap_or_else(|| "?".into());
    format!(
        "Build: {}\nSystem: {} {}, {}.{}",
        option_env!("SHIOMI_BUILD").unwrap_or("by hand"),
        of(w!("ProductName")),
        of(w!("DisplayVersion")),
        of(w!("CurrentBuildNumber")),
        number(w!("UBR")).unwrap_or(0),
    )
}

const VERSION: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");

fn word(name: PCWSTR) -> Option<String> {
    let (mut text, mut size) = ([0u16; 200], 400);
    let to = Some(text.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, VERSION, name, RRF_RT_REG_SZ, None, to, Some(&mut size)) }.ok().ok()?;
    Some(HSTRING::from_wide(&text[..(size as usize / 2).saturating_sub(1)]).to_string())
}
fn number(name: PCWSTR) -> Option<u32> {
    let (mut number, mut size) = (0u32, 4);
    let to = Some((&raw mut number).cast());
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, VERSION, name, RRF_RT_REG_DWORD, None, to, Some(&mut size)) }
        .ok()
        .ok()?;
    Some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_what_it_is() {
        assert!(text().contains("System: Windows ") && !text().contains('?'), "{}", text());
    }
}
