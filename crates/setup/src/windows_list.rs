//! What Windows shall know about Shiomi: the start menu, and the list of programs in its settings.
use std::{fs, path::Path};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, PROPERTYKEY},
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, StructuredStorage::PROPVARIANT},
            Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegSetKeyValueW},
        },
        UI::Shell::{IShellLinkW, PropertiesSystem::IPropertyStore, ShellLink},
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

/// The same name that the running app gives its windows. So the button in the task bar and this entry are one.
const ID: &str = "io.github.shiorin.Shiomi";
const ENTRY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Shiomi");
const PAGE: &str = "https://shiomi.delfost.workers.dev";

/// An entry in the start menu. Windows' search finds it there.
pub fn write_link(link: &Path, program: &Path) -> Result<()> {
    if let Some(folder) = link.parent() {
        fs::create_dir_all(folder)?;
    }
    let shell: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
    let key: *const PROPERTYKEY = &PKEY_AppUserModel_ID;
    unsafe {
        shell.SetPath(&HSTRING::from(program))?;
        if let Some(folder) = program.parent() {
            shell.SetWorkingDirectory(&HSTRING::from(folder))?;
        }
        shell.SetDescription(w!("Makes the games that you play bigger and sharper"))?;
        let about: IPropertyStore = shell.cast()?;
        about.SetValue(key, &PROPVARIANT::from(ID))?;
        about.Commit()?;
        shell.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)?;
    }
    Ok(())
}

/// Windows' settings show Shiomi in the list of programs, and start `remover` from there.
pub fn write_entry(folder: &Path, program: &Path, remover: &Path, size: u64) -> Result<()> {
    let remove = format!("\"{}\"", remover.display());
    let words = [
        (w!("DisplayName"), "Shiomi".to_owned()),
        (w!("DisplayIcon"), program.display().to_string()),
        (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").to_owned()),
        (w!("InstallLocation"), folder.display().to_string()),
        (w!("QuietUninstallString"), format!("{remove} --quiet")),
        (w!("UninstallString"), remove),
        (w!("URLInfoAbout"), PAGE.to_owned()),
    ];
    for (name, word) in words {
        let word: Vec<u16> = word.encode_utf16().chain([0]).collect();
        set(name, REG_SZ.0, word.as_ptr().cast(), size_of_val(word.as_slice()))?;
    }
    let kilobytes = u32::try_from(size / 1024).unwrap_or(u32::MAX);
    for (name, number) in [(w!("NoModify"), 1), (w!("NoRepair"), 1), (w!("EstimatedSize"), kilobytes)] {
        set(name, REG_DWORD.0, (&raw const number).cast(), size_of::<u32>())?;
    }
    Ok(())
}

fn set(name: PCWSTR, kind: u32, value: *const std::ffi::c_void, size: usize) -> Result<()> {
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, kind, Some(value), size as u32) };
    done.ok().context("the list of programs")
}

/// Out of that list, and out of the one of the programs that start with the computer.
pub fn forget() {
    const STARTS: [PCWSTR; 2] = [
        w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"),
    ];
    for list in STARTS {
        let gone = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, list, w!("Shiomi")) };
        debug_assert!(gone.is_ok() || gone == ERROR_FILE_NOT_FOUND);
    }
    _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, ENTRY) };
}
