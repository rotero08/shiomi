//! What we say to the programs that use us, and what they want from us.
use std::{
    collections::BTreeMap,
    fs,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use serde_json::json;
use shiocore::{Event, Order, Rect, View, Wish};
use shiocore_engine::say;
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    UI::WindowsAndMessaging::*,
};

use super::Above;
use crate::engine::{layout::fills, post::News, seen};

/// So long we wait at the end for programs that do not read.
const LAST_WORDS: Duration = Duration::from_millis(500);

impl Above {
    pub(super) fn greet(&mut self, number: u64) {
        let screens = Event::Screens(self.told_screens.clone());
        let ready = Event::Ready { environment: BTreeMap::new() };
        for event in [ready, Event::Wished(self.wish.clone()), screens, Event::View(self.told.clone())] {
            self.ear.tell_one(number, &event);
        }
    }

    pub(super) fn say_goodbye(&mut self, why: Option<String>) {
        say!("the end: {}", why.as_deref().unwrap_or("as it should be"));
        self.ear.tell(&Event::Ended(why));
        self.ear.close();
        // When a program ends, Windows throws away what nobody has read yet. So everybody gets the time to hear it.
        let end = Instant::now() + LAST_WORDS;
        while !self.ear.is_alone()
            && let Ok(news) = self.news.recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            if let News::Left(number) = news {
                self.ear.leave(number);
            }
        }
    }

    fn view(&self) -> View {
        let Some(family) = &self.family else { return View::default() };
        let (main, area) = (&family.main, &family.area);
        let view = View {
            own: (area.w, area.h),
            on: self.wish.on,
            active: self.active,
            held: self.holder.held,
            title: main.title.clone(),
            ..View::default()
        };
        let Some(layout) = self.layout.as_ref().filter(|_| self.surface.shown) else { return view };
        let screen = &layout.screen.place;
        View {
            open: true,
            place: Rect { x: layout.place.x - screen.x, y: layout.place.y - screen.y, ..layout.place },
            window: (screen.w, screen.h),
            scale: layout.screen.scale,
            own: (layout.area.w, layout.area.h),
            made_from: self.eye.small(),
            cut: (layout.area.x - area.x, layout.area.y - area.y),
            full_screen: layout.frame.is_none(),
            screen: Some(layout.screen.about.name.clone()),
            ..view
        }
    }

    pub(super) fn tell_view(&mut self) {
        let view = self.view();
        if view != self.told {
            self.ear.tell(&Event::View(view.clone()));
            self.told = view;
        }
    }

    pub(super) fn tell_screens(&mut self) {
        let screens: Vec<_> = self.screens.iter().map(|screen| screen.about.clone()).collect();
        if screens != self.told_screens {
            self.ear.tell(&Event::Screens(screens.clone()));
            self.told_screens = screens;
        }
    }

    pub(super) fn set_wish(&mut self, wish: Wish) {
        if self.wish != wish {
            self.wish = wish;
            (self.changed, self.work.again) = (true, true);
        }
    }

    pub(super) fn obey(&mut self, order: Order, from: u64) {
        match order {
            Order::Wish(wish) => self.set_wish(wish),
            Order::Keys(keys) => self.keys.set(&keys),
            Order::Picture { shown, file } => {
                let (w, h) = self.write_picture(shown, &file).unwrap_or_else(|e| {
                    say!("a picture was wanted: {e:#}");
                    (0, 0)
                });
                self.ear.tell_one(from, &Event::Picture { file, w: w as u32, h: h as u32 });
            }
            Order::Stop => self.finish(None),
            Order::Speed(on) => {
                self.ear.set_speed(from, on);
                self.tell_speed();
            }
            Order::Report => {
                let report = Event::Report(self.report());
                self.ear.tell_one(from, &report);
            }
            other => self.do_order(other),
        }
    }

    /// What the player can also do on our own bar.
    pub(super) fn do_order(&mut self, order: Order) {
        let game = seen::handle(self.game);
        match order {
            Order::Minimise => _ = unsafe { ShowWindowAsync(game, SW_MINIMIZE) },
            Order::Front(_) => _ = self.bring_to_front(),
            Order::Close => {
                say!("the game is asked to close");
                // What its X button does.
                let close = WPARAM(SC_CLOSE as usize);
                self.tried("the game", |_| Ok(unsafe { PostMessageW(Some(game), WM_SYSCOMMAND, close, LPARAM(0)) }?));
            }
            // `obey` has done the others already.
            _ => {}
        }
    }

    fn write_picture(&mut self, shown: bool, file: &str) -> Result<(i32, i32)> {
        ensure!(!file.is_empty() && !file.contains(['/', '\\', ':']) && !file.starts_with('.'), "not a name: {file:?}");
        let (size, rgba) = self.read_picture(shown)?;
        fs::write(self.options.folder.join(file), rgba).context("the picture could not be written")?;
        Ok(size)
    }

    fn tell_speed(&mut self) {
        if self.speed_comes || !self.ear.wants_speed() {
            return;
        }
        self.speed_comes = true;
        self.work.speed();
        self.after(Duration::from_secs(1), |above| {
            above.speed_comes = false;
            let speed = Event::Speed(above.work.speed());
            above.ear.tell_speed(&speed);
            above.tell_speed();
        });
    }

    /// For tests, and for people who report a fault.
    fn report(&self) -> serde_json::Value {
        let place = |place: &Rect| [place.x, place.y, place.w, place.h];
        let (family, layout) = (self.family.as_ref(), self.layout.as_ref());
        let covers = self.covers.iter().filter_map(|cover| seen::look(seen::handle(cover.id), &self.screens));
        let covers: Vec<_> = covers.filter(|window| !window.glass).collect();
        json!({
            "wish": self.wish, "view": self.told,
            "area": layout.map(|layout| place(&layout.area)),
            "place": layout.map(|layout| place(&layout.place)),
            "window": layout.map(|layout| place(&layout.window)),
            "game": family.map(|family| json!({
                "id": family.main.id, "title": family.main.title, "class": family.main.class, "program": self.program,
                "inside": place(&family.main.inside), "frame": place(&family.main.frame),
                "small": family.main.small, "full": fills(&family.main, &self.screens),
            })),
            "windows": family.iter().flat_map(|family| &family.pieces).map(|piece| json!({
                "id": piece.id, "title": piece.title, "class": piece.class, "real": place(&piece.frame),
                "place": layout.and_then(|layout| layout.pieces.iter().find(|(id, _)| *id == piece.id)).map(|(_, big)| place(big)),
            })).collect::<Vec<_>>(),
            "surface": place(&self.surface.place),
            "front": self.front, "active": self.active, "stretched": self.eye.report(), "filter": self.work.used,
            "pictures": self.work.pictures, "pointer": self.mouse.at(),
            "film": layout.and_then(|layout| layout.film).map(|(id, _)| id),
            "covers": covers.iter().flat_map(seen::pieces).map(|piece| place(&piece)).collect::<Vec<_>>(),
        })
    }
}
