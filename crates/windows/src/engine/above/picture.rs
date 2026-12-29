//! From the game's windows to the big picture: when each step happens. What happens in them stands in the common part.
use std::{
    collections::hash_map::Entry,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use shiocore::{Event, Filter, Fit, Rect, find::Look};
use shiocore_engine::{
    bars::COLOUR,
    chatty,
    eye::{Answer, News as Seen, Next},
    say,
    work::{HIDDEN, slowest},
};
use shiocore_filters::{Done, Finish, Gpu, Kept, Tex};
use windows::Win32::{
    Graphics::Direct3D11::D3D11_BOX,
    System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, WaitForSingleObject},
};

use super::Above;
use crate::engine::{
    capture::{PATIENCE, Shot, Taken},
    clock,
    family::Family,
    grown,
    post::{Bell, News},
    seen::{self, Id},
};

/// So long a window may need for its first picture when somebody wants to have it now.
const FIRST: Duration = Duration::from_millis(1000);
/// So long a window and its picture can have different sizes.
const ODD: Duration = Duration::from_millis(100);

/// One window of the game whose picture we take.
#[derive(Default)]
pub(super) struct Shown {
    /// None: Windows does not give it to us.
    shot: Option<Shot>,
    /// Only for boxes: a copy for the filters. It stays right while Windows makes room for a box of another size. The game
    /// itself is copied into a scene.
    picture: Option<Kept>,
    /// The newest picture is not in it yet.
    fresh: bool,
}

impl Shown {
    fn last(&self) -> Option<Rc<Taken>> {
        self.shot.as_ref()?.last.clone()
    }

    /// Fetches what is new. The answer: there was something.
    fn renew(&mut self) -> Result<bool> {
        let new = self.shot.as_mut().map(Shot::renew).transpose()?.unwrap_or(false);
        self.fresh |= new;
        Ok(new)
    }

    fn copy(&mut self, gpu: &Gpu) -> Result<Option<Tex>> {
        if let Some(taken) = self.last().filter(|_| std::mem::take(&mut self.fresh)) {
            let old = self.picture.take().filter(|old| old.tex.size() == taken.size);
            let copy = old.map_or_else(|| gpu.like_windows(taken.size), Ok)?;
            let all = cut(&Rect::new(0, 0, taken.size.0, taken.size.1));
            unsafe { gpu.context.CopySubresourceRegion(&copy.texture, 0, 0, 0, 0, &taken.texture, 0, Some(&all)) };
            self.picture = Some(copy);
        }
        Ok(self.picture.as_ref().map(|picture| picture.tex))
    }
}

/// A part of a picture in the words of the graphics card.
fn cut(part: &Rect) -> D3D11_BOX {
    let (left, top, right, bottom) = (part.x as u32, part.y as u32, part.right() as u32, part.bottom() as u32);
    D3D11_BOX { left, top, front: 0, right, bottom, back: 1 }
}

impl Above {
    // ---- pictures come ----

    /// Begins to take the pictures of these windows, and ends it for all others.
    pub(super) fn take_pictures_of(&mut self, family: &Family) {
        self.shown.retain(|id, _| family.has(*id));
        let all: Vec<_> = family.pieces.iter().map(|piece| piece.id).chain([family.main.id]).collect();
        self.corners.square(all.clone());
        for id in all {
            let Entry::Vacant(place) = self.shown.entry(id) else { continue };
            let post = self.post.clone();
            let shot = Shot::new(&self.device, seen::handle(id), move || {
                post.send(News::Picture(id));
            });
            if let Err(e) = &shot {
                say!("the window {id:#x}: {e:#}");
            }
            place.insert(Shown { shot: shot.ok(), ..Shown::default() });
        }
    }

    pub(super) fn picture_came(&mut self, window: Id) {
        let Some(shown) = self.shown.get_mut(&window) else { return };
        let news = shown.renew().map(|new| shown.last().filter(|_| new).map(|taken| taken.born));
        if shown.shot.as_ref().is_some_and(|shot| shot.missing.is_some()) {
            self.after(PATIENCE, Self::fetch_missing);
        }
        let film = self.layout.as_ref().and_then(|layout| layout.film).map(|(film, _)| film);
        match news {
            Ok(None) => {}
            Ok(Some(born)) if window == self.game || Some(window) == film => {
                // While a film runs, that one says how quickly the pictures come.
                self.work.came(born, window == film.unwrap_or(self.game));
                self.work.is_there(born);
                self.mouse.look();
            }
            Ok(Some(_)) => self.work.again = true,
            Err(e) => say!("a picture of the window {window:#x}: {e:#}"),
        }
    }

    /// A window got another size, and since then no right picture of it came.
    fn fetch_missing(&mut self) {
        for (id, shown) in &mut self.shown {
            let Some(shot) = &mut shown.shot else { continue };
            if shot.missing.is_some_and(|since| since.elapsed() >= PATIENCE)
                && let Err(e) = shot.start_over()
            {
                say!("the window {id:#x}: {e:#}");
            }
        }
    }

    /// The same picture again, for example because another part of it is wanted.
    pub(super) fn look_again(&mut self) {
        if self.shown.get(&self.game).is_some_and(|shown| shown.last().is_some()) {
            self.work.is_there(clock::now());
        }
    }

    // ---- the work on them ----

    /// The time between two pictures of the screen.
    fn screen_turn(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.rate())
    }
    /// Pictures a second of the screen.
    fn rate(&self) -> f64 {
        self.layout.as_ref().map_or(60.0, |layout| layout.screen.about.rate).max(1.0)
    }

    /// Does the next piece of work on the picture, if there is any.
    pub(super) fn work_on_picture(&mut self) {
        if self.work.wants_a_look() && self.may_look() {
            self.tried("the game's picture", Self::compose);
        }
        if self.work.has_news() && self.may_show() {
            self.tried("drawing", Self::show);
        }
        if let Some(at) = self.work.check_comes()
            && self.is_time(at)
        {
            self.work.check_now();
        }
        self.look_for_stretching();
    }

    fn may_look(&mut self) -> bool {
        match self.work.worth_it(self.work.looked, self.surface.waiting, self.screen_turn()) {
            Some(at) => self.is_time(at),
            None => true,
        }
    }

    fn may_show(&mut self) -> bool {
        if self.layout.is_none() || !self.work.has_scene() {
            return false;
        }
        if let Some(since) = self.surface.waiting {
            // A window that nobody sees is not asked for its next picture. The first one brings it onto the screen.
            return self.surface.resized && self.is_time(since + HIDDEN);
        }
        if self.surface.resized {
            return true;
        }
        let turn = self.screen_turn();
        match self.work.worth_showing(self.surface.left_out, slowest(&self.wish, turn), turn) {
            Some(at) => self.is_time(at),
            None => true,
        }
    }

    /// Windows wants the next picture. A game that waits for the screen draws just after this moment, so its picture
    /// that lies here now is almost one turn old, and that would be so every time. It is left out once, and from then on
    /// each picture goes to Windows as soon as the game has drawn it.
    pub(super) fn picture_wanted(&mut self) {
        self.surface.waiting = None;
        let (now, turn) = (Instant::now(), self.screen_turn());
        let (waited, work) = self.work.waits(clock::now());
        if slowest(&self.wish, turn).is_some() || !self.rhythm.leave_out(now, waited, work, turn) {
            return;
        }
        if chatty() {
            say!("a picture that waited {waited:?} is left out, the card needs {work:?}");
        }
        self.surface.left_out = self.work.unseen().map(|old| (now, old));
    }

    /// Copies the wished part of the game's picture into the next scene and lets the card compare it with the last one.
    fn compose(&mut self) -> Result<()> {
        (self.work.fresh, self.work.looked) = (false, Instant::now());
        let (Some(family), Some(layout)) = (&self.family, &self.layout) else { return Ok(()) };
        let (area, frame, film) = (layout.area, family.main.frame, layout.film);
        if !self.is_odd(frame) && self.copy(area, frame, film)? {
            self.when_card_is_done(|above| above.work.compared(false))?;
        }
        Ok(())
    }

    /// While the game's window changes its size, the last picture is older or newer than what we know about the window.
    /// Both agree soon, and everything in the picture would stand at the wrong place until then. When they never do, this
    /// window is a strange one, and its picture is still better than none.
    fn is_odd(&mut self, frame: Rect) -> bool {
        let size = self.shown.get(&self.game).and_then(Shown::last).map(|taken| taken.size);
        if size == Some((frame.w, frame.h)) {
            self.odd = None;
            return false;
        }
        let since = self.odd.get_or_insert_with(Instant::now).elapsed();
        if since < ODD {
            self.after(ODD - since, |above| {
                if above.odd.is_some() {
                    above.look_again();
                }
            });
        }
        since < ODD
    }

    /// `area`: what is wanted. `frame`: what a picture of the window shows. Both on the desktop. `film`: a window that
    /// belongs into the picture, and where. The answer: whether the last picture has any of it.
    fn copy(&mut self, area: Rect, frame: Rect, film: Option<(Id, Rect)>) -> Result<bool> {
        let taken = self.shown.get(&self.game).and_then(Shown::last);
        let taken = taken.context("the game has no picture yet")?;
        let part = Rect { x: area.x - frame.x, y: area.y - frame.y, ..area };
        let Some(part) = part.common(&Rect::new(0, 0, taken.size.0, taken.size.1)) else { return Ok(false) };
        let (gpu, born) = (&self.work.filters.gpu, self.work.newest());
        let context = gpu.context.clone();
        let made = |size| gpu.like_windows(size).map(|kept| (kept.tex, kept)).map(|(tex, kept)| (kept, tex));
        // The first borrow of `self.work` ends here, because a scene is made from the same card.
        let fits = self.work.next_size() == Some((part.w, part.h));
        let new = if fits { None } else { Some(made((part.w, part.h))?) };
        let scene = self.work.next_scene(part, |_| new.context("no room for the picture"))?;
        let (to, part) = (&scene.picture.texture, cut(&part));
        unsafe { context.CopySubresourceRegion(to, 0, 0, 0, 0, &taken.texture, 0, Some(&part)) };
        // It has no picture yet when it was just opened.
        let film = film.and_then(|(id, place)| Some((self.shown.get(&id)?.last()?, place)));
        if let Some((film, place)) = &film {
            let size = scene.tex.size();
            let whole = Rect { w: film.size.0, h: film.size.1, ..*place };
            if let Some(seen) = whole.common(&Rect::new(0, 0, size.0, size.1)) {
                let from = cut(&Rect { x: seen.x - place.x, y: seen.y - place.y, ..seen });
                let (x, y) = (seen.x as u32, seen.y as u32);
                unsafe { context.CopySubresourceRegion(to, 0, x, y, 0, &film.texture, 0, Some(&from)) };
            }
        }
        self.work.start_comparing(Box::new((taken, film)), born)?;
        Ok(true)
    }

    /// Calls `then` as soon as the graphics card has done everything that it was given until now.
    fn when_card_is_done(&mut self, then: fn(&mut Self)) -> Result<()> {
        self.signs.ask(then)
    }

    /// Runs the filter and draws into our window.
    fn show(&mut self) -> Result<()> {
        let Some(layout) = self.layout.clone() else { return Ok(()) };
        let (window, size) = (self.surface.place, self.surface.size());
        let inside = |place: Rect| Rect { x: place.x - window.x, y: place.y - window.y, ..place };
        let (all, place) = (Rect::new(0, 0, size.0, size.1), inside(layout.place));
        let bar = self.bar(&layout)?.map(|bar| (bar, inside(layout.window)));
        self.surface.begin(&self.work.filters.gpu)?;
        let rate = (self.rate() * 1000.0) as i32;
        self.work.paint(size, place, &self.wish, rate, |filters| {
            if let Some((bar, window)) = bar {
                let [r, g, b] = COLOUR.map(|colour| f32::from(colour) / 255.0);
                filters.fill(size, window, [r, g, b, 1.0]);
                filters.put(bar, size, (window.x, window.y))?;
            } else if place != all {
                filters.fill(size, all, [0.0, 0.0, 0.0, 1.0]);
            }
            Ok(())
        })?;
        // From the lowest to the top one. A film is in the game's picture already.
        let plain = Finish::of(&Filter::fit(Fit::Lanczos), 0.0);
        let boxes = layout.pieces.iter().rev().filter(|(id, _)| layout.film.is_none_or(|(film, _)| film != *id));
        for (id, big) in boxes {
            let filters = &mut self.work.filters;
            let picture = self.shown.get_mut(id).map(|shown| shown.copy(&filters.gpu)).transpose()?.flatten();
            if let Some(picture) = picture {
                filters.show(Done::plain(picture), &plain, size, inside(*big))?;
            }
        }
        self.work.is_measured(self.ear.wants_speed());
        self.surface.hand_over()?;
        self.show_surface();
        self.handed_over();
        Ok(())
    }

    /// A picture of ours was handed over to Windows.
    fn handed_over(&mut self) {
        let turn = slowest(&self.wish, self.screen_turn());
        self.work.handed_over(clock::now(), turn);
        if let Some(why) = self.work.news_about_the_filter() {
            self.ear.tell(&Event::Lighter(why));
        }
        self.look_for_calm();
    }

    /// A still picture asks for nothing, so somebody has to look whether the wished filter can work again.
    fn look_for_calm(&mut self) {
        if let Some(time) = self.work.ask_for_calm() {
            self.after(time, |above| {
                if !above.work.is_calm() {
                    above.look_for_calm();
                }
            });
        }
    }

    // ---- pictures for others ----

    /// The game's own picture, or the one in our window, as RGBA.
    pub(super) fn read_picture(&mut self, shown: bool) -> Result<((i32, i32), Vec<u8>)> {
        let Some(layout) = &self.layout else {
            // While nothing of us is on the desktop, the game's own picture is what the player sees.
            let read = self.take_one().and_then(|()| self.work.read(None, &self.wish));
            // Also after a fault: nobody would hear of the next picture of this window.
            self.hide();
            return read;
        };
        let place = (layout.place.w, layout.place.h);
        self.work.read(shown.then_some(place), &self.wish)
    }

    /// While we are off, nobody looks at the game. So it is done now.
    fn take_one(&mut self) -> Result<()> {
        let family = self.family.clone().context("the game has no window")?;
        ensure!(!family.main.small, "the game was made small, so it has no picture");
        let part = shiocore::sizes::cut(family.area, &self.wish);
        let film = family.film_in(&part);
        for id in film.map(|(id, _)| id).into_iter().chain([family.main.id]) {
            let bell = std::sync::Arc::new(Bell::new()?);
            let rings = bell.clone();
            let shot = Shot::new(&self.device, seen::handle(id), move || rings.ring())?;
            unsafe { WaitForSingleObject(bell.0, FIRST.as_millis() as u32) };
            let mut shown = Shown { shot: Some(shot), ..Shown::default() };
            shown.renew()?;
            self.shown.insert(id, shown);
        }
        let any = self.copy(part, family.main.frame, film)?;
        ensure!(any, "its picture shows nothing of the game");
        self.work.compared(false);
        Ok(())
    }

    // ---- a game that stretches its own picture ----

    fn look_for_stretching(&mut self) {
        let Some(size) = self.work.size().filter(|_| self.wish.on) else { return };
        let (number, check) = (self.work.pictures, self.work.check.take());
        match self.eye.next(Instant::now(), size, number, check) {
            Next::Nothing => {}
            Next::Wait(until) => _ = self.is_time(until),
            Next::Forget => self.work.take_back(None),
            Next::Look
                if self.eye.is_new()
                    && let Some(look) = self.made_by_windows(size) =>
            {
                if let Err(e) = self.eye.told(size, look) {
                    self.cannot_look(&e);
                }
            }
            Next::Look => {
                let begun = self.work.start_reading();
                let begun = begun.and_then(|()| {
                    self.when_card_is_done(|above| {
                        let read = above.work.read_now();
                        if let Err(e) = read.and_then(|(size, rgba)| above.eye.look(size, rgba, calm)) {
                            above.cannot_look(&e);
                        }
                    })
                });
                if let Err(e) = begun {
                    self.cannot_look(&e);
                }
            }
        }
    }

    /// On a desktop with 125 % or more, Windows has made the picture of an old program bigger before we get it. On the second
    /// screen it can also make one smaller, and then nobody can bring the lost dots back.
    fn made_by_windows(&self, size: (i32, i32)) -> Option<Look> {
        let family = self.family.as_ref().filter(|family| family.main.own.is_some_and(|own| own.times > 1.0))?;
        let part = shiocore::sizes::cut(family.area, &self.wish);
        let both = grown::grown(&family.main, &self.screens).filter(|_| (part.w, part.h) == size)?;
        Some(grown::look(both, &part))
    }

    fn cannot_look(&mut self, why: &anyhow::Error) {
        say!("the picture cannot be looked at: {why:#}");
        self.eye.answered(Instant::now(), None);
    }

    pub(super) fn stretching_seen(&mut self, answer: Answer) {
        let Answer { size, look, plan } = answer;
        if self.eye.is_old(size) {
            return;
        }
        match (self.eye.answered(Instant::now(), look), look, plan) {
            (Seen::Stretched, Some(look), Some(plan)) => {
                let way = look.way.map(|(way, _)| way);
                say!("the game stretches {:?} to {:?} by itself: {way:?}", look.own, look.content());
                self.work.prepare_undo(plan, size);
            }
            (Seen::NotAnyMore, ..) => {
                say!("the game does not stretch its picture any more");
                self.work.take_back(None);
            }
            _ => {}
        }
    }
}

/// The game comes first.
fn calm() {
    _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}
