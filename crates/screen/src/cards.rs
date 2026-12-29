//! The graphics cards of this computer, and the one that the player picked.
use std::{ffi::CStr, fs, os::unix::fs::MetadataExt, path::Path, ptr};

use anyhow::{Context, Result, anyhow, ensure};
use shiocore::Card;
use smithay::backend::egl::{
    EGLDisplay,
    ffi::{self, egl},
};
use smithay_client_toolkit::reexports::client::Connection;

/// `EGL_RENDERER_EXT` of EGL_EXT_device_query_name. The library does not have it.
const NAME: u32 = 0x335F;

/// A card as the driver knows it.
type Device = egl::types::EGLDeviceEXT;

/// All cards that a driver here can draw with.
pub fn all() -> Result<Vec<Card>> {
    let mut cards: Vec<Card> = found()?.into_iter().map(|(_, card)| card).collect();
    // With one card nobody has to be asked.
    let desktops = if cards.len() > 1 { of_the_desktop() } else { cards.first().map(|card| card.id.clone()) };
    for card in &mut cards {
        card.automatic = desktops.as_ref() == Some(&card.id);
    }
    Ok(cards)
}

fn found() -> Result<Vec<(Device, Card)>> {
    let can = ffi::make_sure_egl_is_loaded().map_err(|e| anyhow!("no way to the graphics card: {e}"))?;
    let base = can.iter().any(|one| one == "EGL_EXT_device_base");
    let both =
        ["EGL_EXT_device_enumeration", "EGL_EXT_device_query"].iter().all(|name| can.iter().any(|one| one == name));
    ensure!(base || both, "the graphics driver is too old to name its cards");
    let mut many = 0;
    // SAFETY: at first only their number is asked. Then there is room for exactly so many.
    let devices = unsafe {
        egl::QueryDevicesEXT(0, ptr::null_mut(), &mut many);
        let mut devices: Vec<Device> = vec![ptr::null_mut(); usize::try_from(many).unwrap_or(0)];
        egl::QueryDevicesEXT(many, devices.as_mut_ptr(), &mut many);
        devices.truncate(usize::try_from(many).unwrap_or(0));
        devices
    };
    let mut cards: Vec<(Device, Card)> = Vec::new();
    for device in devices {
        let place = text(device, egl::DRM_RENDER_NODE_FILE_EXT).and_then(|file| place(&file));
        // A driver that cannot draw with this card has no name for it.
        let (Some(id), Some(name)) = (place, text(device, NAME)) else { continue };
        // Two drivers can know the same card. The first one is the one that everybody uses.
        if cards.iter().all(|(_, card)| card.id != id) {
            cards.push((device, Card { id, name: short(&name), automatic: false }));
        }
    }
    Ok(cards)
}

fn text(device: Device, what: u32) -> Option<String> {
    // SAFETY: the device comes from the driver's own list, and its texts stay as long as the program runs.
    unsafe {
        let text = egl::QueryDeviceStringEXT(device, what as i32);
        (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
    }
}

/// Where the card sits, written as Mesa's setting `DRI_PRIME` wants it: "pci-0000_01_00_0" for `/dev/dri/renderD128`.
/// The number of that file can be another one after the next start of the computer.
fn place(file: &str) -> Option<String> {
    place_in(&Path::new("/sys/class/drm").join(Path::new(file).file_name()?))
}
/// The same for a file of the card that is open already.
pub fn place_of(file: &fs::File) -> Option<String> {
    let number = file.metadata().ok()?.rdev();
    place_in(Path::new(&format!("/sys/dev/char/{}:{}", libc::major(number), libc::minor(number))))
}
fn place_in(folder: &Path) -> Option<String> {
    as_setting(fs::canonicalize(folder.join("device")).ok()?.file_name()?.to_str()?)
}

/// `slot`: like "0000:01:00.0". Chips that are no cards have other names, and nobody has two of them.
fn as_setting(slot: &str) -> Option<String> {
    let parts: Vec<&str> = slot.split([':', '.']).collect();
    let is_card = parts.len() == 4 && parts.iter().all(|part| u32::from_str_radix(part, 16).is_ok());
    is_card.then(|| format!("pci-{}", parts.join("_")))
}

/// Drivers write more than people want to read: "AMD Radeon 780M Graphics (radeonsi, phoenix, LLVM 22.1.7, DRM 3.64)".
fn short(name: &str) -> String {
    let name = name.strip_prefix("Mesa ").unwrap_or(name);
    // "zink Vulkan 1.4(NVIDIA GeForce RTX 4070 Laptop GPU (NVK AD106))"
    let name = name.strip_prefix("zink ").and_then(|rest| rest.split_once('(')).map_or(name, |(_, card)| card);
    let name = name.split(" (").next().unwrap_or(name);
    ["(R)", "(TM)", "(tm)"].iter().fold(name.to_owned(), |name, mark| name.replace(mark, "")).trim().to_owned()
}

/// The card that a program on this desktop gets without asking for one.
fn of_the_desktop() -> Option<String> {
    let desktop = Connection::connect_to_env().ok()?;
    let context = crate::graphics::on_desktop(&desktop, None).ok()?;
    of(context.display())
}

/// The card behind this way to the desktop.
pub fn of(display: &EGLDisplay) -> Option<String> {
    let mut device = 0;
    let what = egl::DEVICE_EXT as i32;
    // SAFETY: the display is open, and the answer is one number.
    let known = unsafe { egl::QueryDisplayAttribEXT(**display.get_display_handle(), what, &mut device) };
    let device = (known == egl::TRUE && device != 0).then_some(device as Device)?;
    text(device, egl::DRM_RENDER_NODE_FILE_EXT).and_then(|file| place(&file))
}

/// The way from the picked card to the desktop. The library that starts us has also set `DRI_PRIME`, see there.
pub fn open(desktop: &Connection, id: &str) -> Result<EGLDisplay> {
    let all = found()?;
    let (device, _) =
        all.iter().find(|(_, card)| card.id == id).context("it is not in this computer, or has no driver")?;
    ensure!(egl::GetPlatformDisplay::is_loaded(), "the graphics driver is too old for a choice");
    let wish = [egl::DEVICE_EXT as isize, *device as isize, egl::NONE as isize];
    let wanted = [egl::SURFACE_TYPE, egl::WINDOW_BIT, egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT, egl::NONE];
    let (mut config, mut many) = (ptr::null(), 0);
    // SAFETY: both lists have their end, and the answers have room. The driver may use the connection until the program
    // ends, so it is never closed.
    unsafe {
        std::mem::forget(desktop.clone());
        let to = desktop.backend().display_ptr();
        let display = egl::GetPlatformDisplay(egl::PLATFORM_WAYLAND_KHR, to.cast(), wish.as_ptr());
        ensure!(display != egl::NO_DISPLAY, "its driver has no way to the desktop");
        ensure!(egl::Initialize(display, ptr::null_mut(), ptr::null_mut()) == egl::TRUE, "its driver does not start");
        let found = egl::ChooseConfig(display, wanted.map(|word| word as i32).as_ptr(), &mut config, 1, &mut many);
        ensure!(found == egl::TRUE && many > 0, "it cannot draw into a window");
        let display = EGLDisplay::from_raw(display, config).map_err(|e| anyhow!("its driver: {e}"))?;
        ensure!(of(&display).is_none_or(|card| card == id), "its driver takes another card");
        Ok(display)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_short() {
        let same = |long: &str, wanted: &str| assert_eq!(short(long), wanted);
        same("NVIDIA GeForce RTX 4070 Laptop GPU", "NVIDIA GeForce RTX 4070 Laptop GPU");
        same("AMD Radeon 780M Graphics (radeonsi, phoenix, LLVM 22.1.7, DRM 3.64)", "AMD Radeon 780M Graphics");
        same("Mesa Intel(R) UHD Graphics 770 (ADL-S GT1)", "Intel UHD Graphics 770");
        same("Mesa Intel(R) Arc(tm) A770 Graphics (DG2)", "Intel Arc A770 Graphics");
        same("zink Vulkan 1.4(NVIDIA GeForce RTX 4070 (NVK AD106))", "NVIDIA GeForce RTX 4070");
        same("", "");
    }

    #[test]
    fn a_card_is_named_by_its_place() {
        assert_eq!(as_setting("0000:01:00.0").as_deref(), Some("pci-0000_01_00_0"));
        assert_eq!(as_setting("0000:c5:00.0").as_deref(), Some("pci-0000_c5_00_0"));
        for other in ["virtio0", "fd900000.gpu", "", "a:b", "0000:01:00.0:9", "x:y:z.w"] {
            assert_eq!(as_setting(other), None, "{other}");
        }
    }
}
