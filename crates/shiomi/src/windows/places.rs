//! The folders of Windows.
use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_LocalAppData, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT,
            SHGetKnownFolderPath,
        },
    },
    core::GUID,
};

use crate::paths::Paths;

/// Everything that is ours, each kind where Windows wants it.
pub fn ours() -> Result<Paths> {
    let data = known(&FOLDERID_LocalAppData)?.join("Shiomi");
    Ok(Paths {
        config: known(&FOLDERID_RoamingAppData)?.join("Shiomi"),
        run: data.join("run"),
        data,
        home: known(&FOLDERID_Profile)?,
    })
}

/// The person can have moved it to another disk, so only Windows knows it.
fn known(folder: &GUID) -> Result<PathBuf> {
    let text = unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) }.context("a folder of Windows")?;
    // SAFETY: Windows gave us this text, and we give it back once.
    let path = unsafe { text.to_string() };
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    Ok(PathBuf::from(path.context("a folder of Windows")?))
}

/// The person's own folder for pictures, whatever it is called in their language.
pub fn pictures(_home: &Path) -> Option<PathBuf> {
    known(&FOLDERID_Pictures).ok()
}

/// Makes a folder that nobody else can open. Everything in the person's part of the disk is like that already.
pub fn private(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    ensure!(fs::symlink_metadata(folder)?.is_dir(), "{} is no folder", folder.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_folders_are_there() {
        let (paths, home) = (ours().unwrap(), known(&FOLDERID_Profile).unwrap());
        for folder in [&paths.config, &paths.data, &paths.run] {
            assert!(folder.is_absolute() && folder.starts_with(&home), "{}", folder.display());
        }
        assert!(pictures(&home).unwrap().is_dir());
    }
}
