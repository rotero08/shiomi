//! What we have to know about this computer.
use std::process::Command;

use anyhow::{Context, Result};

/// Date and time as a clock on the wall here shows them, made for names of files.
pub fn clock() -> Result<(String, String)> {
    let said = Command::new("date").arg("+%Y-%m-%d %H.%M.%S").output().context("the time")?;
    let said = String::from_utf8(said.stdout)?;
    let (date, time) = said.trim().split_once(' ').context("the time")?;
    Ok((date.into(), time.into()))
}

/// How many graphics cards there are. Looking wakes none of them up.
pub fn cards() -> usize {
    let files = std::fs::read_dir("/dev/dri").into_iter().flatten().flatten();
    files.filter(|file| file.file_name().to_string_lossy().starts_with("renderD")).count()
}

/// For a report about a fault.
pub fn text() -> String {
    let of = |name: &str| std::env::var(name).unwrap_or_else(|_| "?".into());
    let kwin = super::keys::is_kde().then(|| format!(", {}", first_line("kwin_wayland", &["--version"])));
    format!(
        "Desktop: {} ({}){}\nSystem: {}",
        of("XDG_CURRENT_DESKTOP"),
        of("XDG_SESSION_TYPE"),
        kwin.unwrap_or_default(),
        first_line("uname", &["-srm"]),
    )
}

fn first_line(program: &str, words: &[&str]) -> String {
    let said = Command::new(program).args(words).output().map(|said| said.stdout).unwrap_or_default();
    String::from_utf8_lossy(&said).lines().next().unwrap_or("?").trim().to_owned()
}
