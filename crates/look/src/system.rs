//! What only the system knows: which language the person reads, and which letters it has for Japanese.

/// The language of the desktop, for example "es_MX.UTF-8".
#[cfg(unix)]
pub fn language() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}

/// Only for Spanish, because English is what we take without an answer.
#[cfg(windows)]
pub fn language() -> Option<String> {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    // The lower ten bits name the language, the others say from which country. 10 is Spanish.
    (unsafe { GetUserDefaultUILanguage() } & 0x3ff == 10).then(|| "es".into())
}

/// Letters with the shapes that Japanese people write. The system's own choice often picks Chinese ones.
#[cfg(unix)]
pub fn japanese_letters() -> Option<String> {
    let answer = std::process::Command::new("fc-match").args(["--format=%{family[0]}", "sans-serif:lang=ja"]).output();
    String::from_utf8(answer.ok()?.stdout).ok().filter(|name| !name.is_empty())
}

/// Every Windows since version 10 has these.
#[cfg(windows)]
pub fn japanese_letters() -> Option<String> {
    Some("Yu Gothic UI".into())
}
