//! The small icon in the panel of a Linux desktop.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use ksni::{
    Icon, MenuItem, Tray,
    blocking::{Handle, TrayMethods},
    menu::StandardItem,
};
use shiomi_look::{Language, t, tf};

use crate::tray::Click;

struct Small {
    say: Sender<Click>,
    wait: u8,
    language: Language,
    /// The desktop has a panel that shows it.
    seen: Arc<AtomicBool>,
}

impl Tray for Small {
    fn id(&self) -> String {
        crate::ID.into()
    }
    fn title(&self) -> String {
        "Shiomi".into()
    }
    /// The panel colours it as it likes when it finds the icon by its name.
    fn icon_name(&self) -> String {
        if is_installed() { format!("{}-tray", crate::ID) } else { String::new() }
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        // Only for panels that don't find it, for example when Shiomi is not installed.
        [22, 44].map(pixels).into_iter().flatten().collect()
    }
    /// When the computer starts, we may be there before the panel.
    fn watcher_online(&self) {
        self.seen.store(true, Ordering::Relaxed);
    }
    fn watcher_offline(&self, why: ksni::OfflineReason) -> bool {
        log::info!("no panel for the small icon now: {why:?}");
        self.seen.store(false, Ordering::Relaxed);
        true
    }
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.say.send_blocking(Click::Open);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: String, click: Click| -> MenuItem<Self> {
            let activate = Box::new(move |me: &mut Self| {
                let _ = me.say.send_blocking(click);
            });
            StandardItem { label, activate, ..Default::default() }.into()
        };
        vec![
            item(tf("Big in {} seconds", &[&self.wait]), Click::Count),
            item(t("Open Shiomi").into(), Click::Open),
            MenuItem::Separator,
            item(t("End Shiomi").into(), Click::End),
        ]
    }
}

/// The icon as plain dots, in the order that the panel wants: see-through, red, green, blue.
fn pixels(size: u32) -> Option<Icon> {
    let picture = match size {
        22 => include_bytes!("../../icons/tray-22.png").as_slice(),
        _ => include_bytes!("../../icons/tray-44.png").as_slice(),
    };
    let mut dots = image::load_from_memory(picture).ok()?.into_rgba8();
    dots.pixels_mut().for_each(|dot| dot.0.rotate_right(1));
    Some(Icon { width: size as i32, height: size as i32, data: dots.into_raw() })
}

/// Whether the desktop knows our icons.
fn is_installed() -> bool {
    super::desktop::has(&format!("icons/hicolor/scalable/apps/{}-tray.svg", crate::ID))
}

/// The icon while it is there.
pub struct Shown {
    icon: Handle<Small>,
    seen: Arc<AtomicBool>,
}

impl Shown {
    /// `wait`: seconds for "big in some seconds".
    pub fn new(say: Sender<Click>, wait: u8, language: Language) -> Result<Self> {
        let seen = Arc::new(AtomicBool::new(true));
        let small = Small { say, wait, language, seen: seen.clone() };
        Ok(Self { icon: small.assume_sni_available(true).spawn().context("the panel")?, seen })
    }
    pub fn update(&self, wait: u8, language: Language) {
        self.icon.update(|small| {
            if (small.wait, small.language) != (wait, language) {
                (small.wait, small.language) = (wait, language);
            }
        });
    }
    /// The desktop has a panel that shows it.
    pub fn is_seen(&self) -> bool {
        self.seen.load(Ordering::Relaxed)
    }
    pub fn remove(self) {
        self.icon.shutdown().wait();
    }
}
