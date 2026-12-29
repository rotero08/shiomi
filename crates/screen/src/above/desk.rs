//! Our picture on the desktop, over the game. There are two kinds. Most Wayland desktops let a program lie over other
//! windows, and there it is a surface of the desktop, see `surface.rs`. GNOME and the old desktops do not offer that.
//! There it is a window of the X server, see `window.rs`. The rest of the program does not have to know which one it
//! is, except for the mouse: about that our own window hears nothing from the desktop, see `mice.rs`.
use anyhow::Result;
use shiocore::{Monitor, Rect};
use smithay::{backend::egl::EGLContext, reexports::calloop::LoopHandle};
use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;

use super::{
    Above,
    surface::{Layer, Surfaces},
    window::{Pane, Windows},
    x::{Part, X},
};
use crate::{
    graphics::{Canvas, Surface},
    pointer::Sprite,
    say,
};

/// For tests, and for desktops where the first kind makes trouble: always take the second one.
const AS_WINDOW: &str = "SHIOCORE_AS_WINDOW";

pub type Size = (i32, i32);

pub struct Desk {
    pub way: Way,
    pub shown: Option<Shown>,
    /// The one before that, until the new one can be seen.
    pub old: Option<Shown>,
}

// There is only one of them.
#[allow(clippy::large_enum_variant)]
pub enum Way {
    Surfaces(Surfaces),
    Windows(Windows),
}

/// What our picture is on this desktop. That also decides who tells us about the player's mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A surface of the Wayland desktop. The mouse is over it, and the X server knows nothing of that.
    Surface,
    /// A window of the X server, but the screen and the player's pointer belong to a Wayland desktop.
    Inner,
    /// A window of the X server, and there is nothing else. The pointer that the player sees is the X server's own.
    Alone,
}

/// One screen of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// None: it is the X server that told us about this one.
    pub output: Option<WlOutput>,
    pub name: String,
    /// In dots.
    pub size: Size,
    /// Pictures a second, times 1000.
    pub rate: i32,
    /// Where it begins on the screen of the X server. Only known for the second kind.
    pub corner: (i32, i32),
}

/// Our picture while it is on the desktop.
pub struct Shown {
    /// What we draw goes away before that what it is drawn into.
    pub canvas: Canvas,
    pub body: Body,
    pub screen: Screen,
    /// Dots of the screen for one dot of the desktop.
    pub scale: f64,
    /// In dots of the desktop.
    pub size: Size,
    /// In dots of the screen, as the picture was made last.
    pub dots: Size,
    on_top: bool,
    /// The window of the game that ours belongs to, while another program is in front. Only on GNOME.
    owner: Option<(u32, Rect)>,
    pub regions: Option<Regions>,
    /// The desktop said how big it is. Before that nothing may be drawn.
    pub answered: bool,
    /// The part of the screen that the last picture hides, and the last one that was really on the screen.
    pub handed: Rect,
    pub hides: Option<Rect>,
}

pub enum Body {
    Layer(Layer),
    Pane(Pane),
}

/// In dots of the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Regions {
    /// Nothing shines through here, so the desktop does not have to draw what is behind.
    pub solid: Rect,
    /// Except for these few dots, see `Above::gap`.
    pub gap: Option<Rect>,
    /// Who gets the mouse. What comes later counts more, and where nothing is said it goes to the window below us.
    pub mouse: Vec<(Rect, Gets)>,
    /// A few dots in the corners of the screen are ours in any case, see `corners.rs`.
    pub corners: Vec<Rect>,
    /// Where the game's own windows really stand below our picture. Only for the second kind, see `window.rs`.
    pub holes: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gets {
    We,
    /// The game's own window, which lies below our picture.
    Game,
}

impl Regions {
    /// Who gets the mouse here. None: whatever is below us.
    pub fn at(&self, (x, y): (f64, f64)) -> Option<Gets> {
        self.mouse.iter().rev().find(|(place, _)| place.contains(x, y)).map(|(_, gets)| *gets)
    }
}

/// It is a desktop with Wayland, so perhaps our picture can be a surface.
pub fn may_have_surfaces() -> bool {
    shiocore::has_own_screens() && std::env::var_os(AS_WINDOW).is_none()
}

impl Desk {
    /// The second one is for the look of the player's pointer. `surface`: it shall be one, if the desktop can do that.
    pub fn new(handle: &LoopHandle<'static, Above>, x: &X, surface: bool) -> Result<(Self, Sprite)> {
        let surfaces = if surface && may_have_surfaces() {
            Surfaces::new(handle)
        } else {
            Err(anyhow::anyhow!("a surface would not do here"))
        };
        let (way, sprite) = match surfaces {
            Ok((surfaces, sprite)) => (Way::Surfaces(surfaces), sprite),
            Err(e) => {
                say!("our picture is a window of the X server: {e:#}");
                (Way::Windows(Windows::new(x)?), Sprite::without_wayland())
            }
        };
        Ok((Self { way, shown: None, old: None }, sprite))
    }

    pub fn kind(&self) -> Kind {
        match &self.way {
            Way::Surfaces(_) => Kind::Surface,
            Way::Windows(windows) => windows.kind,
        }
    }
    pub fn is_window(&self) -> bool {
        matches!(self.way, Way::Windows(_))
    }

    /// Opens the graphics card that draws our picture. `card`: the one that the player picked.
    pub fn open_card(&mut self, card: Option<&str>) -> Result<EGLContext> {
        match &mut self.way {
            Way::Surfaces(surfaces) => surfaces.open_card(card),
            Way::Windows(windows) => windows.open_card(card),
        }
    }

    /// All screens whose size is known. `parts`: as the X server sees them.
    pub fn screens(&self, parts: &[Part]) -> Vec<Screen> {
        match &self.way {
            Way::Surfaces(surfaces) => surfaces.screens(),
            Way::Windows(_) => parts.iter().map(Part::as_screen).collect(),
        }
    }
    /// The same for the programs that use us.
    pub fn monitors(&self, parts: &[Part]) -> Vec<Monitor> {
        match &self.way {
            Way::Surfaces(surfaces) => surfaces.monitors(),
            Way::Windows(_) => parts.iter().map(Part::as_monitor).collect(),
        }
    }

    /// While another program is in front, our picture can stay: right above the game and below that program. As a surface
    /// it can only do that with the help of the script in KWin.
    pub fn can_stay_behind(&self) -> bool {
        matches!(&self.way, Way::Windows(windows) if windows.can_lie_between)
    }

    /// Lays our picture over this screen. `on_top`: over everything, also over panels. `game`: the window that it lies
    /// right above if not, and the part of the screen without the panels. True: it is a new one.
    pub fn show(&mut self, screen: &Screen, on_top: bool, game: (u32, Rect)) -> Result<bool> {
        // GNOME keeps a window that looks after itself above all others, whatever we say. So there it has to be another
        // one. Without Wayland we can put the same one lower, see `Above::stay_on_top`.
        let owner = (self.kind() == Kind::Inner && !on_top).then_some(game);
        let same = |shown: &&mut Shown| {
            shown.screen.output == screen.output && shown.screen.name == screen.name && shown.owner == owner
        };
        if let Some(shown) = self.shown.as_mut().filter(same) {
            if std::mem::replace(&mut shown.on_top, on_top) != on_top
                && let Body::Layer(layer) = &shown.body
            {
                layer.set_on_top(on_top);
            }
            if let Body::Pane(pane) = &mut shown.body
                && shown.screen != *screen
            {
                pane.stand_on(screen);
                shown.size = screen.size;
            }
            shown.screen.clone_from(screen);
            return Ok(false);
        }
        // The old one stays until the new one can be seen, or the game would flash up in between.
        self.old = self.shown.take().filter(|old| old.owner != owner);
        // The size of a window is what we say. For a surface the desktop decides it.
        let (body, size, answered) = match &self.way {
            Way::Surfaces(surfaces) => (Body::Layer(surfaces.open(screen, on_top)), (1, 1), false),
            Way::Windows(windows) => (Body::Pane(windows.pane(screen, owner)?), screen.size, true),
        };
        self.shown = Some(Shown {
            canvas: Canvas::new(),
            body,
            screen: screen.clone(),
            scale: 1.0,
            size,
            dots: (1, 1),
            on_top,
            owner,
            regions: None,
            answered,
            handed: Rect::default(),
            hides: None,
        });
        Ok(true)
    }

    /// No dark screen while the game is big.
    pub fn set_awake(&mut self, wanted: bool) {
        match (&mut self.way, &mut self.shown) {
            (Way::Surfaces(surfaces), Some(Shown { body: Body::Layer(layer), .. })) => {
                surfaces.set_awake(layer, wanted);
            }
            (Way::Windows(windows), shown) => windows.set_awake(wanted && shown.is_some()),
            _ => {}
        }
    }

    /// Says what of our picture is solid and where it wants the mouse. True: it changed, and counts together with the
    /// next picture.
    pub fn set_regions(&mut self, regions: Regions) -> bool {
        let shown = self.shown.as_mut().filter(|shown| shown.regions.as_ref() != Some(&regions));
        let Some(shown) = shown else { return false };
        match (&self.way, &mut shown.body) {
            (Way::Surfaces(surfaces), Body::Layer(layer)) => surfaces.set_regions(layer, &regions, shown.scale),
            (_, Body::Pane(pane)) => pane.set_regions(&regions),
            _ => {}
        }
        shown.regions = Some(regions);
        true
    }

    /// Everything that was said about it counts now, without a new picture.
    pub fn commit(&self) {
        if let Some(Shown { body: Body::Layer(layer), .. }) = &self.shown {
            layer.commit();
        }
    }

    /// See `Surfaces::ask_when_done`. An X server does everything at once.
    pub fn ask_when_done(&self) {
        if let Way::Surfaces(surfaces) = &self.way {
            surfaces.ask_when_done();
        }
    }

    /// Asks to be told when the desktop wants the next picture. Must be done right before one is handed over.
    pub fn ask_for_next(&mut self) -> Result<()> {
        match (&self.way, &mut self.shown) {
            (Way::Surfaces(surfaces), Some(Shown { body: Body::Layer(layer), .. })) => surfaces.ask_for_next(layer),
            (_, Some(Shown { body: Body::Pane(pane), .. })) => pane.ask_for_next()?,
            _ => {}
        }
        Ok(())
    }

    /// Asks to be told when the picture that is handed over next was seen, for measuring the delay. The X server always
    /// says it.
    pub fn ask_when_seen(&self) {
        if let (Way::Surfaces(surfaces), Some(Shown { body: Body::Layer(layer), .. })) = (&self.way, &self.shown) {
            surfaces.ask_when_seen(layer);
        }
    }

    /// The desktop lets us move the player's pointer.
    pub fn moves_pointer(&self) -> bool {
        match &self.way {
            Way::Surfaces(surfaces) => surfaces.moves_pointer(),
            Way::Windows(windows) => windows.kind == Kind::Alone,
        }
    }
    /// Moves the player's own pointer to this place of our surface, in dots of the desktop. The other kind does that in
    /// `mice.rs`.
    pub fn move_pointer(&self, sprite: &Sprite, at: (f64, f64)) {
        if let (Way::Surfaces(surfaces), Some(Shown { body: Body::Layer(layer), .. })) = (&self.way, &self.shown) {
            surfaces.move_pointer(layer, sprite, at);
        }
    }

    /// Waits until the desktop has done everything, also that our picture is gone.
    pub fn say_goodbye(&self) {
        match &self.way {
            Way::Surfaces(surfaces) => surfaces.say_goodbye(),
            Way::Windows(windows) => windows.say_goodbye(),
        }
    }
}

impl Shown {
    /// Works out how many dots our picture has.
    pub fn measure(&mut self) {
        let scaled = |long: i32| (f64::from(long) * self.scale).round() as i32;
        let (counted, real) = ((scaled(self.size.0), scaled(self.size.1)), self.screen.size);
        // The desktop rounds its own size. We lie over the whole screen, so the screen knows it better.
        let close = (counted.0 - real.0).abs() <= 2 && (counted.1 - real.1).abs() <= 2;
        let dots = if close { real } else { (counted.0.max(1), counted.1.max(1)) };
        if self.dots == dots {
            return;
        }
        (self.dots, self.canvas.resized, self.regions) = (dots, true, None);
        if let Some(surface) = &self.canvas.surface {
            surface.resize(dots);
        }
    }

    pub fn make_surface(&mut self, context: &EGLContext) -> Result<()> {
        if self.canvas.surface.is_none() {
            self.canvas.surface = Some(match &self.body {
                Body::Layer(layer) => Surface::new(context, layer.wl_surface(), self.dots)?,
                Body::Pane(pane) => Surface::of_window(context, pane.id, pane.waits)?,
            });
        }
        if let Body::Layer(layer) = &self.body {
            layer.fill(self.size);
        }
        Ok(())
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.canvas.surface = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_word_counts_for_the_mouse() {
        let (all, game, bar) = (Rect::new(0, 0, 100, 100), Rect::new(10, 10, 50, 50), Rect::new(20, 20, 10, 5));
        let mouse = vec![(all, Gets::We), (game, Gets::Game), (bar, Gets::We)];
        let regions = Regions { solid: all, gap: None, mouse, corners: Vec::new(), holes: Vec::new() };
        assert_eq!(regions.at((5.0, 5.0)), Some(Gets::We));
        assert_eq!(regions.at((12.0, 12.0)), Some(Gets::Game));
        assert_eq!(regions.at((22.0, 22.0)), Some(Gets::We), "our bar over the game");
        assert_eq!(regions.at((100.0, 5.0)), None, "another screen");
    }
}
