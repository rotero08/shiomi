//! Finds out how big the game's screen should be. Some games stretch their picture over every screen, others need more
//! room than we gave them. A running game is left alone: the answer is for its next start.
use std::{
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use shiocore::{
    Event,
    find::{self, Look, Search},
};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Sender},
};

use crate::{chatty, host::Host, say, state::State};

/// The screen for games that nothing is known about. Almost all visual novels fit into it with their own size, and the
/// ones that make themselves as big as possible do not start to stretch yet.
pub const USUAL: (u32, u32) = (1600, 1000);
/// So often somebody looks.
const TURN: Duration = Duration::from_secs(2);
/// There was no big change for so long.
const STILL: Duration = Duration::from_millis(800);
/// After so many looks that say different things it is over.
const ENOUGH: u32 = 60;

pub struct Finder {
    looks: Sender<Option<Look>>,
    search: Search,
    /// The game filled its screen at the last look.
    full: Option<bool>,
    since: Instant,
    /// Number of the scene that was looked at.
    scene: u32,
    /// A thread is still busy with one.
    busy: bool,
    count: u32,
    told: Option<Option<(u32, u32)>>,
}

impl Finder {
    pub fn new(handle: &LoopHandle<'static, State>) -> Result<Self> {
        let (looks, all) = channel::channel();
        handle
            .insert_source(all, |event, _, state| {
                if let channel::Event::Msg(look) = event {
                    state.size_looked_at(look);
                }
            })
            .map_err(|e| anyhow!("{}", e.error))?;
        let (search, since) = (Search::default(), Instant::now());
        Ok(Self { looks, search, full: None, since, scene: u32::MAX, busy: false, count: 0, told: None })
    }
}

fn whole((w, h): (i32, i32)) -> (u32, u32) {
    (w.max(0) as u32, h.max(0) as u32)
}

impl State {
    /// Looks again and again while the game runs, because players change its settings.
    pub fn find_size(&mut self) {
        self.after(TURN, |state| {
            if let Err(e) = state.look_at_size() {
                say!("the size of the game's screen: {e:#}");
            }
            state.find_size();
        });
    }

    fn look_at_size(&mut self) -> Result<()> {
        let (Some(layout), Some(main)) = (&self.layout, self.windows.main()) else { return Ok(()) };
        let (screen, window) = (whole(self.game.screen()), main.geometry().size);
        let full = self.game_is_full() || (window.w, window.h) == self.game.screen();
        let finder = &mut self.finder;
        if finder.full != Some(full) {
            (finder.full, finder.since, finder.search, finder.count) =
                (Some(full), Instant::now(), Search::default(), 0);
            return Ok(());
        }
        if finder.since.elapsed() < TURN {
            return Ok(());
        }
        if !full {
            let area = whole((layout.area.w, layout.area.h));
            if let Some(size) = find::better_for_window(screen, USUAL, area) {
                self.tell_size(size);
            }
            return Ok(());
        }
        // The player cut something off, so we do not see the whole picture.
        let cut = self.core.wish.on && self.core.wish.cut != Default::default();
        let (scene, still) = self.core.draw.scene();
        if finder.busy || cut || finder.count >= ENOUGH || scene == finder.scene || still < STILL {
            return Ok(());
        }
        (finder.scene, finder.busy, finder.count) = (scene, true, finder.count + 1);
        let answer = finder.looks.clone();
        let ((w, h), rgba) = self.read_picture(false)?;
        thread::Builder::new().name("looks at the size".into()).spawn(move || {
            let _ = answer.send(find::look(&rgba, (w as usize, h as usize), true));
        })?;
        Ok(())
    }

    fn size_looked_at(&mut self, look: Option<Look>) {
        self.finder.busy = false;
        if chatty() {
            say!("one look at the size: {look:?}");
        }
        let Some(look) = look.and_then(|look| self.finder.search.add(look)).filter(|_| self.finder.full == Some(true))
        else {
            return;
        };
        // It is sure now.
        self.finder.count = ENOUGH;
        let (screen, desktop) = (whole(self.game.screen()), whole(self.own.screen().0));
        say!("the game fills its screen with a picture of {:?}, made from {:?}", look.content(), look.own);
        if let Some(size) = find::better_for_full(screen, self.core.options.screen.is_none(), desktop, look) {
            self.tell_size(size);
        }
    }

    fn tell_size(&mut self, size: (u32, u32)) {
        let size = (size != USUAL).then_some(size);
        if self.finder.told != Some(size) {
            self.finder.told = Some(size);
            say!("at its next start the game should get another screen: {:?}", size.unwrap_or(USUAL));
            self.core.tell(&Event::Screen(size));
        }
    }
}
