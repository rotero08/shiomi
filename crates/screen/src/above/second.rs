//! A second pointer in the X server, for programs that do not believe a click which another program sends.
//!
//! Over a running game we tell its window about every click. Wine takes that, and so do many programs of Linux. But
//! those made with SDL 3, GTK, Qt or Electron only listen to the devices of the X server. Every program may add a
//! pointer there, and with it comes a device whose buttons a program may press. For the game that is one more real
//! mouse. The pointer that is there already has such a device too. But with that one Xwayland asks the desktop, and
//! GNOME asks the player whether somebody may use their mouse.
//!
//! Such a pointer stays when the program that added it is gone, and SDL 3 only listens to the newest one. So a little
//! helper waits until we are gone and takes it away.
use std::{
    io,
    os::unix::process::CommandExt as _,
    path::Path,
    process::{Child, Command, Stdio, id},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use x11rb::{
    CURRENT_TIME, NONE,
    connection::RequestConnection as _,
    protocol::{
        xinput::{
            self, ChangeMode, ConnectionExt as _, DeviceType, HierarchyChange, HierarchyChangeData as Change,
            HierarchyChangeDataAddMaster as Add, HierarchyChangeDataRemoveMaster as Remove, XIDeviceInfo,
        },
        xproto::Window,
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

use crate::say;

/// What it is called, before the number of our program.
const NAME: &str = "ShioCore";
/// The word with which our own program becomes the helper.
pub const HELPER: &str = "tidy";

pub struct Second {
    conn: Arc<RustConnection>,
    pointer: u16,
    /// The device whose buttons we press.
    buttons: u16,
    /// Those that are pressed now.
    pub held: Vec<u8>,
    /// The number of the first message of the X server about devices. The others are counted from it.
    first: u8,
    /// The pointer, the keyboard that always comes with it, and two devices.
    pub devices: Vec<u16>,
}

impl Second {
    pub fn new(conn: Arc<RustConnection>) -> Result<Self> {
        sweep(&conn)?;
        let about = conn.extension_information(xinput::X11_EXTENSION_NAME)?.context("it knows no devices")?;
        let (name, first) = (name_of(id()), about.first_event);
        let add = Add { send_core: true, enable: true, name: name.clone().into_bytes() };
        change(&conn, Change::AddMaster(add))?;
        let is_ours = |device: &XIDeviceInfo| named(device).starts_with(&format!("{name} "));
        let ours: Vec<_> = devices(&conn)?.into_iter().filter(is_ours).collect();
        let find = |kind, name: String| {
            let found = ours.iter().find(|device| device.type_ == kind && named(device) == name);
            found.map(|device| device.deviceid).with_context(|| format!("it did not make {name:?}"))
        };
        let pointer = find(DeviceType::MASTER_POINTER, format!("{name} pointer"))?;
        let buttons = find(DeviceType::SLAVE_POINTER, format!("{name} XTEST pointer"));
        let devices = ours.iter().map(|device| device.deviceid).collect();
        // From here on it goes away together with this.
        let mut second = Self { conn, pointer, buttons: 0, held: Vec::new(), first, devices };
        second.buttons = buttons?;
        ensure!(second.buttons < 128, "it has too many devices");
        Ok(second)
    }

    /// Puts it to this place. `corner`: a window in the corner of the screen, see `X::begin`.
    pub fn put(&self, corner: Window, (x, y): (i32, i32)) -> Result<()> {
        // In parts of a dot, 65536 are a whole one.
        let part = |at: i32| at.clamp(-32768, 32767) << 16;
        self.conn.xinput_xi_warp_pointer(NONE, corner, 0, 0, 0, 0, part(x), part(y), self.pointer)?;
        Ok(())
    }

    /// Presses a button where it stands, or lets it go. All programs believe that.
    pub fn press(&mut self, button: u8, down: bool) -> Result<()> {
        self.held.retain(|held| *held != button);
        if down {
            self.held.push(button);
        }
        let what = if down { xinput::DEVICE_BUTTON_PRESS_EVENT } else { xinput::DEVICE_BUTTON_RELEASE_EVENT };
        self.conn.xtest_fake_input(self.first + what, button, CURRENT_TIME, NONE, 0, 0, self.buttons as u8)?;
        Ok(())
    }
}

impl Drop for Second {
    fn drop(&mut self) {
        // Nothing may stay pressed in the game.
        for button in self.held.clone() {
            let _ = self.press(button, false);
        }
        if let Err(e) = remove(&self.conn, self.pointer) {
            say!("our second pointer stays: {e:#}");
        }
    }
}

/// Waits until we are gone. `None` if it could not start: then the pointer stays only if we crash.
pub fn helper() -> Option<Child> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command.args([HELPER, &id().to_string()]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    // Who ends us and everything that we have started must not hit it.
    let started = command.process_group(0).spawn();
    started.inspect_err(|e| say!("nobody can tidy up after us: {e}")).ok()
}
/// That is what it does. Its input ends when the program with this number is gone.
pub fn tidy(program: &str) -> Result<()> {
    let program: u32 = program.parse().context("needed: the number of a program")?;
    io::copy(&mut io::stdin().lock(), &mut io::sink())?;
    let (conn, _) = RustConnection::connect(None)?;
    let name = format!("{} pointer", name_of(program));
    remove_all(&conn, |device| named(device) == name)
}

/// Takes those away that somebody has left behind.
fn sweep(conn: &RustConnection) -> Result<()> {
    remove_all(conn, |device| {
        maker(&named(device)).is_some_and(|program| program == id() || !Path::new(&format!("/proc/{program}")).exists())
    })
}
fn remove_all(conn: &RustConnection, which: impl Fn(&XIDeviceInfo) -> bool) -> Result<()> {
    for device in devices(conn)?.iter().filter(|device| device.type_ == DeviceType::MASTER_POINTER && which(device)) {
        remove(conn, device.deviceid)?;
    }
    Ok(())
}

fn name_of(program: u32) -> String {
    format!("{NAME} {program}")
}
/// The program that made the pointer with this name.
fn maker(name: &str) -> Option<u32> {
    name.strip_prefix(NAME)?.strip_prefix(' ')?.strip_suffix(" pointer")?.parse().ok()
}
fn named(device: &XIDeviceInfo) -> String {
    String::from_utf8_lossy(&device.name).into_owned()
}
fn devices(conn: &RustConnection) -> Result<Vec<XIDeviceInfo>> {
    Ok(conn.xinput_xi_query_device(xinput::Device::ALL)?.reply()?.infos)
}

fn remove(conn: &RustConnection, pointer: u16) -> Result<()> {
    let mode = ChangeMode::FLOAT;
    let gone = Remove { deviceid: pointer, return_mode: mode, return_pointer: 0, return_keyboard: 0 };
    change(conn, Change::RemoveMaster(gone))
}
fn change(conn: &RustConnection, data: Change) -> Result<()> {
    let len = length(&data);
    conn.xinput_xi_change_hierarchy(&[HierarchyChange { len, data }])?.check()?;
    Ok(())
}
/// How long the order is, counted in pieces of four bytes.
fn length(data: &Change) -> u16 {
    let bytes = match data {
        Change::AddMaster(add) => 8 + add.name.len(),
        _ => 12,
    };
    bytes.div_ceil(4) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pointers_of_ours_are_swept_away() {
        assert_eq!(maker(&format!("{} pointer", name_of(4711))), Some(4711));
        for other in ["Virtual core pointer", "ShioCore 4711 XTEST pointer", "ShioCore x pointer", "ShioCore 4711"] {
            assert_eq!(maker(other), None, "{other}");
        }
    }

    #[test]
    fn the_length_fits_what_is_sent() {
        use x11rb::x11_utils::Serialize as _;
        for name in ["ShioCore 1", "ShioCore 12", "ShioCore 123", "ShioCore 1234567"] {
            let data = Change::AddMaster(Add { send_core: true, enable: true, name: name.into() });
            let (len, sent) = (length(&data), HierarchyChange { len: 0, data }.serialize());
            assert_eq!(usize::from(len) * 4, sent.len(), "{name}");
        }
        let gone = Remove { deviceid: 9, return_mode: ChangeMode::FLOAT, return_pointer: 0, return_keyboard: 0 };
        assert_eq!(HierarchyChange { len: 0, data: Change::RemoveMaster(gone) }.serialize().len(), 12);
    }
}
