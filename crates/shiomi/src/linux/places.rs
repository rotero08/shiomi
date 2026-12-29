//! The folders of a Linux desktop.
use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};

use crate::paths::Paths;

/// Everything that is ours, each kind where the desktop wants it.
pub fn ours() -> Result<Paths> {
    let home = env::home_dir().context("this person has no home folder")?;
    let of = |name: &str| env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let run = of("XDG_RUNTIME_DIR").context("the desktop gives no folder for running programs")?;
    Ok(Paths {
        config: of("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("shiomi"),
        data: of("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")).join("shiomi"),
        run: run.join("shiomi"),
        home,
    })
}

/// Where our program can be started again later, by the desktop, by Steam or by the person. Mostly it is the running file.
pub fn program() -> Result<PathBuf> {
    let running = env::current_exe().context("our own program")?;
    let image = env::var_os("APPIMAGE").zip(env::var_os("APPDIR"));
    Ok(lasting(&running, image.map(|(file, folder)| (file.into(), folder.into()))).unwrap_or(running))
}

/// `image`: the file of an AppImage, and the folder in which its contents lie while it runs.
fn lasting(running: &Path, image: Option<(PathBuf, PathBuf)>) -> Option<PathBuf> {
    // Another program that is an AppImage may have started us, and then this is not about us.
    if let Some((file, folder)) = image
        && file.is_absolute()
        && running.starts_with(folder)
    {
        return Some(file);
    }
    // The system says it like this when a newer package was installed while we run.
    let old = running.to_str().and_then(|name| name.strip_suffix(" (deleted)")).map(Path::new);
    // The folder of a Flatpak has another name in every version, but this way always leads to the newest one.
    let newest = match flatpak(running) {
        Some(app) => {
            let inside: PathBuf = old.unwrap_or(running).strip_prefix(app).ok()?.components().skip(3).collect();
            app.join("current/active").join(inside)
        }
        None => old?.to_owned(),
    };
    newest.is_file().then_some(newest)
}

/// Our folder among the Flatpaks: `…/app/NAME`, and in it `x86_64/stable/VERSION/files`.
fn flatpak(running: &Path) -> Option<&Path> {
    running.ancestors().find(|folder| folder.ends_with(Path::new("app").join(crate::ID)))
}

/// Where Flatpak puts our entry for the menu and our icons. Not every desktop tells its programs about this folder.
pub fn of_flatpak() -> Option<PathBuf> {
    let running = env::current_exe().ok()?;
    Some(flatpak(&running)?.parent()?.parent()?.join("exports/share"))
}

/// The person's own folder for pictures, whatever it is called in their language.
pub fn pictures(home: &Path) -> Option<PathBuf> {
    let said = Command::new("xdg-user-dir").arg("PICTURES").output().ok()?;
    let path = PathBuf::from(String::from_utf8(said.stdout).ok()?.trim());
    (path.is_absolute() && path != home).then_some(path)
}

/// Makes a folder that nobody else can open. One that belongs to somebody else is not used.
pub fn private(folder: &Path) -> Result<()> {
    if !folder.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(folder)
            .with_context(|| folder.display().to_string())?;
    }
    let about = fs::symlink_metadata(folder)?;
    let mine = fs::metadata("/proc/self")?.uid();
    ensure!(about.is_dir() && about.uid() == mine, "{} belongs to somebody else", folder.display());
    ensure!(about.mode() & 0o077 == 0, "others can look into {}", folder.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_program_is_found_again() {
        let home = env::temp_dir().join(format!("shiomi-lasting-{}", std::process::id()));
        let image = |folder: &str| Some(("/home/a/Shiomi.AppImage".into(), folder.into()));
        let mounted = Path::new("/tmp/.mount_a/usr/lib/shiomi/shiomi");
        assert_eq!(lasting(mounted, image("/tmp/.mount_a")), Some("/home/a/Shiomi.AppImage".into()));
        assert_eq!(lasting(mounted, image("/tmp/.mount_b")), None, "that is another program");
        assert_eq!(lasting(Path::new("/usr/lib/shiomi/shiomi"), None), None);

        let app = home.join("flatpak/app").join(crate::ID);
        let newest = app.join("current/active/files/lib/shiomi/shiomi");
        fs::create_dir_all(newest.parent().unwrap()).unwrap();
        fs::write(&newest, "").unwrap();
        assert_eq!(lasting(&app.join("x86_64/stable/12ab/files/lib/shiomi/shiomi"), None).as_ref(), Some(&newest));

        let replaced = |file: &Path| PathBuf::from(format!("{} (deleted)", file.display()));
        let gone = app.join("x86_64/stable/12ab/files/lib/shiomi/shiomi");
        assert_eq!(lasting(&replaced(&gone), None).as_ref(), Some(&newest));
        let package = home.join("shiomi");
        fs::write(&package, "").unwrap();
        assert_eq!(lasting(&replaced(&package), None), Some(package));
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_folder_that_others_can_open_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let folder = env::temp_dir().join(format!("shiomi-private-{}", std::process::id()));
        private(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        let refused = private(&folder);
        fs::remove_dir(&folder).unwrap();
        assert!(refused.is_err());
    }
}
