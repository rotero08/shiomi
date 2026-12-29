//! How fast every filter is on this computer. It is measured once at the first start of each version, because a new one
//! can have quicker filters, and again when the person asks.
use std::{path::Path, time::Duration};

use anyhow::Result;

use gpui::{App, Window};
use shiocore::{Card, Measured};
use shiomi_look::{t, tf};

use crate::{
    ask::{Answer, Question, ask},
    engines, main_window, settings_page,
    store::{Known, change, tell_bad, why},
    system::about,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What each graphics card needs for every filter. Empty: nothing was measured yet with this version.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times(Vec<(Card, Vec<Measured>)>);

impl Times {
    /// `file`: from the last time. Then a card may have been taken out, or put in.
    pub fn read(file: &Path) -> Self {
        let kept = std::fs::read(file).ok().and_then(|text| serde_json::from_slice::<(String, usize, _)>(&text).ok());
        let kept = kept.filter(|(version, cards, _)| version == VERSION && *cards == about::cards());
        Self(kept.map(|(_, _, times)| times).unwrap_or_default())
    }
    fn write(&self, file: &Path) -> Result<()> {
        Ok(std::fs::write(file, serde_json::to_vec_pretty(&(VERSION, about::cards(), &self.0))?)?)
    }

    pub fn cards(&self) -> impl Iterator<Item = &Card> {
        self.0.iter().map(|(card, _)| card)
    }
    /// The card with this `id`, or the one that is used if nobody chooses. That also happens when it is gone.
    fn card(&self, id: Option<&str>) -> Option<&(Card, Vec<Measured>)> {
        let picked = id.and_then(|id| self.0.iter().find(|(card, _)| card.id == id));
        picked.or_else(|| self.0.iter().find(|(card, _)| card.automatic)).or(self.0.first())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn of(&self, card: Option<&str>) -> &[Measured] {
        self.card(card).map_or(&[], |(_, times)| times)
    }
}

/// Every filter on every card, because the person may pick another one than the desktop's.
fn measure() -> Result<Times> {
    let cards = shiocore::cards(None).unwrap_or_else(|e| {
        log::warn!("the graphics cards: {e:#}");
        Vec::new()
    });
    if cards.len() < 2 {
        return Ok(Times(vec![(cards.into_iter().next().unwrap_or_default(), shiocore::measure(None, None)?)]));
    }
    let of_one = |card: Card| match shiocore::measure(None, Some(&card.id)) {
        Ok(times) => Some((card, times)),
        // It may be too old. Then it is not offered.
        Err(e) => {
            log::warn!("{}: {e:#}", card.name);
            None
        }
    };
    let times: Vec<_> = cards.into_iter().filter_map(of_one).collect();
    if times.is_empty() { Ok(Times(vec![(Card::default(), shiocore::measure(None, None)?)])) } else { Ok(Times(times)) }
}

/// The first start of all. A moment later, so that the window is there first.
pub fn once(cx: &mut App) {
    if !cx.store().times.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            // It would disturb a game that is big right now.
            if cx.update(|cx| engines::get(cx).at_work().is_none()) {
                break;
            }
        }
        cx.update(|cx| run(false, cx));
    })
    .detach();
}

pub fn ask_for(_: &mut Window, cx: &mut App) {
    run(true, cx)
}

fn run(show: bool, cx: &mut App) {
    if std::mem::replace(
        &mut change(cx, |store, cx| {
            cx.notify();
            std::mem::replace(&mut store.measuring, true)
        }),
        true,
    ) {
        return;
    }
    let work = cx.background_executor().spawn(async { measure() });
    let file = cx.store().paths.times();
    cx.spawn(async move |cx| {
        let measured = work.await;
        cx.update(|cx| {
            change(cx, |store, cx| {
                store.measuring = false;
                cx.notify();
            });
            match measured {
                Ok(times) => {
                    if let Err(e) = times.write(&file) {
                        log::warn!("{}: {e:#}", file.display());
                    }
                    change(cx, |store, cx| {
                        store.times = times;
                        cx.notify();
                    });
                    if show {
                        main_window::with(cx, tell);
                    }
                }
                Err(e) => tell_bad(cx, tf("The filters could not be measured: {}", &[&why(&e)])),
            }
        });
    })
    .detach();
}

fn tell(window: &mut Window, cx: &mut App) {
    let text =
        format!("{}\n\n{}", settings_page::times(cx), t("Films with 60 pictures a second need less than 12 ms."));
    let title = t("Time for one picture of 1280×720").into();
    ask(Question { title, text: text.into(), answers: vec![Answer::no(t("Close"))] }, window, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(ms: f32) -> Vec<Measured> {
        vec![Measured { name: "one".into(), filter: Default::default(), ms: Some(ms) }]
    }
    fn card(id: &str, automatic: bool) -> Card {
        Card { id: id.into(), name: id.to_uppercase(), automatic }
    }

    #[test]
    fn another_version_measures_again() {
        let file = std::env::temp_dir().join(format!("shiomi-times-{}", std::process::id()));
        let nothing = |why: &str| assert!(Times::read(&file).is_empty(), "{why}");
        nothing("no file");
        let times = Times(vec![(card("a", true), time(2.5))]);
        times.write(&file).unwrap();
        assert_eq!(Times::read(&file), times);
        std::fs::write(&file, serde_json::to_vec(&("0.0.1", about::cards(), &times.0)).unwrap()).unwrap();
        nothing("another version");
        std::fs::write(&file, serde_json::to_vec(&(VERSION, about::cards() + 1, &times.0)).unwrap()).unwrap();
        nothing("a card was taken out");
        std::fs::write(&file, serde_json::to_vec(&time(2.5)).unwrap()).unwrap();
        nothing("before there was a version in it");
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_card_that_is_gone_counts_as_no_choice() {
        let times = Times(vec![(card("a", false), time(9.0)), (card("b", true), time(2.0))]);
        let ms = |id: Option<&str>| times.of(id)[0].ms.unwrap();
        assert_eq!((ms(Some("a")), ms(Some("b")), ms(None), ms(Some("gone"))), (9.0, 2.0, 2.0, 2.0));
        assert!(Times::default().of(None).is_empty());
    }
}
