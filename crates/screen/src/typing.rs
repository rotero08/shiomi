//! Japanese typing. Windows games in Wine use the old way of X11 for it (XIM): the program for typing has to come to
//! the X server of the game. fcitx5 does that when somebody tells it where. IBus needs another way, which nobody has
//! tested yet.
use std::process::{Command, Stdio};

/// Asks fcitx5 to come to this X server. The answer is what a game needs in its environment to find it there.
pub fn invite(display: &str) -> Option<(String, String)> {
    // `busctl` comes with systemd. A library for D-Bus would be bigger than our whole program for this one question. A
    // typing program that does not run is not started by this.
    let asked = Command::new("busctl")
        .args(["--user", "--auto-start=no", "--timeout=2", "--quiet", "call"])
        .args(["org.fcitx.Fcitx5", "/controller", "org.fcitx.Fcitx.Controller1", "OpenX11Connection", "s", display])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    asked.is_ok_and(|status| status.success()).then(|| ("XMODIFIERS".into(), "@im=fcitx".into()))
}
