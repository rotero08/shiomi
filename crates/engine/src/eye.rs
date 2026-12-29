//! Finds out while the game runs whether it stretches its own picture. Then the filter gets the small one that the game
//! had before, see `undo.rs` of the filters.
//!
//! A look takes from a few hundredths of a second up to half a second, so another thread does it. It only happens when
//! there is a new picture and nothing that is known fits to it. A wrong answer does no harm: every picture is checked,
//! and where it does not fit, the game's own dots stay.
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use serde_json::json;
use shiocore::{
    find::{self, Look},
    stretch::Plan,
};
use shiocore_filters::Checked;

use crate::{chatty, say};

/// If more of the picture than this does not fit for so long, it is time for a new look.
const WRONG: (f32, Duration) = (0.25, Duration::from_millis(700));
/// The pauses after looks that brought nothing new, in tenths of a second. The last one counts again and again.
const PAUSES: [u64; 8] = [4, 8, 15, 30, 60, 120, 300, 600];
/// Some looks try every size and not only usual ones: the first one that sees something, and two more, so many seconds
/// after the one before. That is a lot of work, and almost all games have a usual size. Right after each other they
/// would all see the same scene.
const THOROUGH: [u64; 3] = [0, 10, 60];
/// A game that was found to stretch its picture may do something else for a while. After so many looks that see no
/// stretched picture we believe that it does not do it any more.
const GIVE_UP: u32 = 2;

/// Brings an answer to the main thread.
type Tell = Arc<dyn Fn(Answer) + Send + Sync>;

pub struct Eye {
    tell: Tell,
    /// Somebody still works on the last look.
    busy: bool,
    /// The size of the picture that everything here is about.
    size: (i32, i32),
    /// The number of the last picture that was looked at.
    seen: u64,
    /// The next look comes even if there is no new picture.
    pub again: bool,
    /// Nobody looks before this moment.
    next: Instant,
    /// So many looks brought nothing new.
    tries: u32,
    thorough: Thorough,
    /// What is known. None: the game does not stretch its picture, or nobody knows yet.
    known: Option<Look>,
    /// Since when most of the picture does not fit to that.
    wrong: Option<Instant>,
    /// Something bright came up where there were only black edges. So the place of the picture is not right any more,
    /// for example after a film with another shape.
    beside: bool,
}

/// Which looks try every size.
#[derive(Default)]
struct Thorough {
    /// The look that somebody works on does.
    now: bool,
    /// So many did that before, and when the last one was.
    done: usize,
    last: Option<Instant>,
}

impl Thorough {
    fn begin(&mut self, now: Instant) {
        let pause = THOROUGH.get(self.done).map(|seconds| Duration::from_secs(*seconds));
        self.now = pause.is_some_and(|pause| self.last.is_none_or(|last| now >= last + pause));
    }
    /// An empty picture says nothing, so such a look does not count.
    fn end(&mut self, now: Instant, saw_something: bool) {
        if self.now && saw_something {
            (self.done, self.last) = (self.done + 1, Some(now));
        }
    }
}

pub struct Answer {
    pub size: (i32, i32),
    pub look: Option<Look>,
    pub plan: Option<Plan>,
}

/// What has to be done now.
#[derive(Debug, PartialEq)]
pub enum Next {
    Nothing,
    Wait(Instant),
    Look,
    /// The picture has another size, so nothing is known about it.
    Forget,
}

/// What an answer means.
#[derive(Debug, PartialEq)]
pub enum News {
    Nothing,
    Stretched,
    NotAnyMore,
}

impl Eye {
    /// `tell`: brings what the other thread saw to the main one, for `answered`.
    pub fn new(tell: impl Fn(Answer) + Send + Sync + 'static) -> Self {
        Self {
            tell: Arc::new(tell),
            busy: false,
            size: (0, 0),
            seen: 0,
            again: false,
            next: Instant::now(),
            tries: 0,
            thorough: Thorough::default(),
            known: None,
            wrong: None,
            beside: false,
        }
    }

    /// The size that the game's picture had before the game stretched it.
    pub fn small(&self) -> Option<(i32, i32)> {
        self.known.as_ref().filter(|_| self.wrong.is_none()).map(|look| (look.own.0 as i32, look.own.1 as i32))
    }

    /// For tests, and for people who report a fault.
    pub fn report(&self) -> serde_json::Value {
        json!({
            "own": self.known.map(|look| look.own), "way": self.known.map(|look| format!("{:?}", look.way)),
            "wrong": self.wrong.is_some(), "beside": self.beside, "looks": self.tries, "busy": self.busy,
        })
    }

    /// The game's picture has this size and number. `check`: how the last one fits to what is known, if somebody
    /// measured it since the last question.
    pub fn next(&mut self, now: Instant, size: (i32, i32), number: u64, check: Option<Checked>) -> Next {
        if self.size != size {
            (self.size, self.next, self.tries, self.thorough) = (size, now, 0, Thorough::default());
            (self.known, self.wrong, self.beside) = (None, None, false);
            // The picture that is there now has to be looked at in any case.
            self.seen = number.wrapping_sub(1);
            return Next::Forget;
        }
        if let Some(check) = check {
            self.wrong = (check.wrong > WRONG.0).then(|| self.wrong.unwrap_or(now));
            self.beside = check.beside;
        }
        if self.busy || (number == self.seen && !self.again) {
            return Next::Nothing;
        }
        let from = match (&self.known, self.wrong) {
            (None, _) => self.next,
            (Some(_), Some(since)) => self.next.max(since + WRONG.1),
            // Only its edges are not known yet.
            (Some(look), None) if !look.sure || self.beside => self.next,
            (Some(_), None) => return Next::Nothing,
        };
        if now < from {
            return Next::Wait(from);
        }
        (self.busy, self.seen) = (true, number);
        self.thorough.begin(now);
        Next::Look
    }

    /// It was about another picture, so it says nothing any more.
    pub fn is_old(&mut self, size: (i32, i32)) -> bool {
        let old = self.size != size;
        self.busy &= !old;
        old
    }
    pub fn answered(&mut self, now: Instant, look: Option<Look>) -> News {
        self.busy = false;
        self.tries += 1;
        self.thorough.end(now, look.is_some());
        self.next = now + Duration::from_millis(100 * PAUSES[(self.tries as usize - 1).min(PAUSES.len() - 1)]);
        let Some(look) = look else { return News::Nothing };
        if look.way.is_none() {
            let gone = self.wrong.is_some() && self.tries >= GIVE_UP;
            if gone {
                (self.known, self.wrong) = (None, None);
            }
            return if gone { News::NotAnyMore } else { News::Nothing };
        }
        if let Some(known) = &mut self.known {
            let same = known.way == look.way && known.place == look.place;
            known.sure |= same && look.sure;
            // Another guess is not better than the one before.
            if same || (self.wrong.is_none() && !look.sure) {
                return News::Nothing;
            }
        }
        (self.known, self.wrong, self.beside) = (Some(look), None, false);
        (self.tries, self.thorough) = (0, Thorough::default());
        News::Stretched
    }

    /// The work of the other thread. `calm`: makes the thread that calls it less important, because the game comes
    /// first.
    pub fn look(&self, size: (i32, i32), rgba: Vec<u8>, calm: fn()) -> Result<()> {
        let (tell, thorough) = (self.tell.clone(), self.thorough.now);
        thread::Builder::new().name("looks at it".into()).spawn(move || {
            calm();
            let begun = Instant::now();
            let look = find::look(&rgba, (size.0.max(0) as usize, size.1.max(0) as usize), thorough);
            if chatty() {
                say!("a look at the picture took {} ms: {look:?}", begun.elapsed().as_millis());
            }
            tell(Answer { size, look, plan: look.and_then(|look| look.plan()) });
        })?;
        Ok(())
    }

    /// Nobody has looked at a picture of this size yet.
    pub fn is_new(&self) -> bool {
        self.known.is_none() && self.tries == 0
    }
    /// Instead of a look: the system has made this picture bigger by itself, and it says how. If that does not fit, the
    /// next look is a real one.
    pub fn told(&self, size: (i32, i32), look: Look) -> Result<()> {
        let tell = self.tell.clone();
        thread::Builder::new()
            .name("works it out".into())
            .spawn(move || tell(Answer { size, look: Some(look), plan: look.plan() }))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shiocore::{
        Rect,
        stretch::{At, Mix, Span, Way},
    };

    const SIZE: (i32, i32) = (1920, 1080);

    fn eye() -> Eye {
        Eye::new(|_| ())
    }
    fn seen(own: Option<(u32, u32)>) -> Option<Look> {
        let way = |own: (u32, u32)| {
            let spans = [Span::new(own.0 as usize, 1920), Span::new(own.1 as usize, 1080)];
            (Way::new(Mix::Lines, At::Middle, false), spans)
        };
        let place = Rect::new(0, 0, 1920, 1080);
        Some(Look { place, own: own.unwrap_or((1920, 1080)), way: own.map(way), sure: true, room: place })
    }
    /// This part of the picture does not fit.
    fn off(wrong: f32) -> Option<Checked> {
        Some(Checked { wrong, beside: false })
    }

    #[test]
    fn it_looks_until_it_knows() {
        let (mut eye, now) = (eye(), Instant::now());
        assert_eq!(eye.next(now, SIZE, 5, None), Next::Forget);
        assert_eq!(eye.next(now, SIZE, 5, None), Next::Look);
        assert_eq!(eye.next(now, SIZE, 6, None), Next::Nothing, "one look at a time");
        assert_eq!(eye.answered(now, None), News::Nothing);
        assert!(matches!(eye.next(now, SIZE, 6, None), Next::Wait(_)));
        let later = now + Duration::from_secs(1);
        assert_eq!(eye.next(later, SIZE, 5, None), Next::Nothing, "the same picture says the same");
        assert_eq!(eye.next(later, SIZE, 6, None), Next::Look);
        assert_eq!(eye.answered(later, seen(Some((1280, 720)))), News::Stretched);
        assert_eq!(eye.small(), Some((1280, 720)));
        assert_eq!(eye.next(later + Duration::from_secs(9), SIZE, 7, off(0.1)), Next::Nothing, "it fits");
        assert_eq!(eye.next(later, (1280, 720), 8, None), Next::Forget);
    }

    #[test]
    fn what_the_system_says_counts_until_it_does_not_fit() {
        let (mut eye, now) = (eye(), Instant::now());
        assert_eq!(eye.next(now, SIZE, 5, None), Next::Forget);
        assert_eq!((eye.next(now, SIZE, 5, None), eye.is_new()), (Next::Look, true));
        assert_eq!(eye.answered(now, seen(Some((1536, 864)))), News::Stretched);
        assert_eq!((eye.small(), eye.is_new()), (Some((1536, 864)), false));
        assert!(matches!(eye.next(now, SIZE, 6, off(0.9)), Next::Wait(_)));
        assert_eq!((eye.next(now + WRONG.1, SIZE, 7, off(0.9)), eye.is_new()), (Next::Look, false));
        assert_eq!(eye.next(now, (1280, 720), 8, None), Next::Forget);
        assert!(eye.is_new(), "another size begins from the start");
    }

    #[test]
    fn it_looks_again_if_nothing_fits_for_a_while() {
        let (mut eye, now) = (eye(), Instant::now());
        let after = |ms: u64| now + Duration::from_millis(ms);
        eye.next(now, SIZE, 1, None);
        eye.next(now, SIZE, 1, None);
        eye.answered(now, seen(Some((1280, 720))));
        // A box of the game opens and closes again.
        assert!(matches!(eye.next(after(1000), SIZE, 2, off(0.6)), Next::Wait(_)));
        assert_eq!(eye.next(after(1300), SIZE, 3, off(0.0)), Next::Nothing);
        // A film with another size.
        assert!(matches!(eye.next(after(2000), SIZE, 4, off(0.9)), Next::Wait(_)));
        assert_eq!(eye.next(after(2800), SIZE, 5, off(0.9)), Next::Look);
        assert_eq!(eye.answered(after(2900), seen(None)), News::Nothing, "one look may be wrong");
        assert_eq!(eye.next(after(4000), SIZE, 6, off(0.9)), Next::Look);
        assert_eq!(eye.answered(after(4100), seen(None)), News::NotAnyMore);
        assert_eq!(eye.small(), None);
    }

    /// A game with 4:3 begins with a dark picture.
    #[test]
    fn it_looks_again_until_the_edges_are_known() {
        let (mut eye, now) = (eye(), Instant::now());
        let after = |ms: u64| now + Duration::from_millis(ms);
        let guess = |own: (u32, u32)| seen(Some(own)).map(|look| Look { sure: false, ..look });
        eye.next(now, SIZE, 1, None);
        eye.next(now, SIZE, 1, None);
        assert_eq!(eye.answered(now, guess((1024, 600))), News::Stretched);
        assert!(matches!(eye.next(now, SIZE, 2, off(0.0)), Next::Wait(_)));
        assert_eq!(eye.next(after(500), SIZE, 2, off(0.0)), Next::Look);
        assert_eq!(eye.answered(after(500), guess((960, 600))), News::Nothing, "only another guess");
        assert_eq!(eye.next(after(1500), SIZE, 3, off(0.0)), Next::Look);
        assert_eq!(eye.answered(after(1500), seen(None)), News::Nothing, "it fits, so it is not forgotten");
        assert_eq!(eye.next(after(3100), SIZE, 4, off(0.0)), Next::Look);
        assert_eq!(eye.answered(after(3100), seen(Some((800, 600)))), News::Stretched);
        assert_eq!(eye.next(after(9000), SIZE, 5, off(0.0)), Next::Nothing);
    }

    /// A game begins with a film between black edges. It fits, and so does the middle of the pictures after it.
    #[test]
    fn it_looks_again_when_the_black_edges_are_not_black_any_more() {
        let (mut eye, now) = (eye(), Instant::now());
        let after = |ms: u64| now + Duration::from_millis(ms);
        let film = Rect::new(240, 0, 1440, 1080);
        eye.next(now, SIZE, 1, None);
        eye.next(now, SIZE, 1, None);
        eye.answered(now, seen(Some((960, 720))).map(|look| Look { place: film, ..look }));
        assert_eq!(eye.next(after(60_000), SIZE, 900, off(0.0)), Next::Nothing);
        let more = Some(Checked { wrong: 0.0, beside: true });
        assert_eq!(eye.next(after(61_000), SIZE, 901, more), Next::Look);
        assert_eq!(eye.answered(after(61_100), seen(None)), News::Nothing, "the middle still fits");
        assert!(eye.small().is_some());
        assert!(matches!(eye.next(after(61_200), SIZE, 902, more), Next::Wait(_)));
        assert_eq!(eye.next(after(62_000), SIZE, 903, more), Next::Look);
        assert_eq!(eye.answered(after(62_100), seen(Some((1280, 720)))), News::Stretched);
        assert_eq!(eye.next(after(70_000), SIZE, 990, off(0.0)), Next::Nothing);
    }

    #[test]
    fn a_game_that_never_stretches_is_left_in_peace() {
        let (mut eye, mut now) = (eye(), Instant::now());
        let begun = now;
        let (mut looks, mut thorough) = (0, Vec::new());
        for number in 0..60_000u64 {
            if eye.next(now, SIZE, number, None) == Next::Look {
                looks += 1;
                if eye.thorough.now {
                    thorough.push((now - begun).as_secs());
                }
                // It begins with an empty picture.
                eye.answered(now, if looks > 1 { seen(None) } else { None });
            }
            now += Duration::from_millis(16);
        }
        assert!(now - begun > Duration::from_secs(900) && looks < 25, "{looks} looks in a quarter of an hour");
        assert!(matches!(thorough[..], [0, 0, 10..20, 70..140]), "{thorough:?}");
    }
}
