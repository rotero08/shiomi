//! Does the game know where its window stands? Wine counts the place of a click from where it last heard that its
//! window is. But a game reads its messages only once for each of its pictures, and much later while it loads
//! something. If its window was moved meanwhile, before the click or after it, the click would land beside by just that
//! way, or be lost.
//!
//! So after a move we ask the window a question that every program answers as soon as it has read everything before it.
//! (`_NET_WM_PING`. It was made for finding programs that hang.) Wine answers while it is still reading, and takes the
//! new place over right after that. So it is asked twice: when it answers again, it is done with the first time.
//!
//! Only a window that says that it understands this question is asked. All windows of Wine do. Another program may take
//! it for "close", because that comes in the same way.
//!
//! Until then no click goes to the game: those that we pass on wait in `Hand::early`, and those of the real mouse wait
//! in the X server, see `guard_buttons`. And after a click the window stands still until the game has read that too.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// A program that does not answer for so long gets its clicks anyway.
const PATIENT: Duration = Duration::from_secs(1);
/// So long after the first answer it is asked again.
const PAUSE: Duration = Duration::from_millis(1);
/// The second answer may take so long. Even the slowest games look at their messages about as often, and what the first
/// one was about takes much less time.
const SECOND: Duration = Duration::from_millis(20);
/// A program answers while it is still reading. After so long it has taken what it read.
const TAKEN: Duration = Duration::from_millis(3);

#[derive(Default)]
pub struct Knows {
    windows: HashMap<u32, Window>,
    /// Of the last question. The desktop asks such questions too, always with 0.
    number: u32,
}

#[derive(Default)]
struct Window {
    at: Option<(i32, i32)>,
    asked: Option<Question>,
    /// When it answered a question that came after the last move.
    read: Option<Instant>,
    /// And it has answered one more since then.
    knows: bool,
    /// Whether it understands such questions. None: nobody has looked yet.
    answers: Option<bool>,
}

#[derive(Clone, Copy)]
struct Question {
    number: u32,
    since: Instant,
    /// The window was moved after it.
    old: bool,
}

#[derive(Debug, PartialEq)]
pub enum Means {
    Knows,
    /// It was asked already, or it gets a moment first. After this time look again.
    Waits(Duration),
    /// It has to be asked, with this number.
    Asks(u32),
}

fn left(long: Duration, since: Instant, now: Instant) -> Duration {
    long.saturating_sub(now.saturating_duration_since(since))
}

impl Window {
    /// None: it has to be asked.
    fn means(&self, now: Instant) -> Option<Means> {
        let left = match (self.asked, self.read) {
            _ if self.knows || self.answers == Some(false) => Duration::ZERO,
            (Some(question), None) => left(PATIENT, question.since, now),
            (Some(_), Some(read)) => left(SECOND, read, now),
            (None, Some(read)) if !left(PAUSE, read, now).is_zero() => left(PAUSE, read, now),
            (None, _) => return None,
        };
        Some(if left.is_zero() { Means::Knows } else { Means::Waits(left) })
    }
}

impl Knows {
    /// The X server says that a window stands here now.
    pub fn moved(&mut self, id: u32, at: (i32, i32)) {
        let Some(window) = self.windows.get_mut(&id).filter(|window| window.at != Some(at)) else { return };
        (window.at, window.read, window.knows) = (Some(at), None, false);
        if let Some(question) = &mut window.asked {
            question.old = true;
        }
    }

    pub fn look(&mut self, id: u32, now: Instant) -> Means {
        let window = self.windows.entry(id).or_default();
        window.means(now).unwrap_or_else(|| {
            self.number = self.number.checked_add(1).unwrap_or(1);
            window.asked = Some(Question { number: self.number, since: now, old: false });
            Means::Asks(self.number)
        })
    }
    /// Can this window be asked at all? `look` finds out, once for each window. One that can't gets its clicks at once.
    pub fn may_ask(&mut self, id: u32, look: impl FnOnce() -> bool) -> bool {
        *self.windows.entry(id).or_default().answers.get_or_insert_with(look)
    }
    /// The same, but nobody asks.
    pub fn is_sure(&self, id: u32, now: Instant) -> bool {
        self.windows.get(&id).is_some_and(|window| window.means(now) == Some(Means::Knows))
    }

    /// It has read everything that came before this question.
    pub fn answered(&mut self, id: u32, number: u32, now: Instant) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        match window.asked.take_if(|question| question.number == number) {
            Some(question) if !question.old => {
                (window.knows, window.read) = (window.read.is_some(), window.read.or(Some(now)));
            }
            _ => {}
        }
    }

    /// Something was sent to this window just now, or it stands where it should at last. What it said before that does
    /// not count.
    pub fn starts_again(&mut self, id: u32) {
        let window = self.windows.entry(id).or_default();
        (window.asked, window.read, window.knows) = (None, None, false);
    }
    /// Has it read everything since then? The second answer does not matter for that.
    pub fn has_read(&mut self, id: u32, now: Instant) -> Means {
        match self.windows.get(&id).and_then(|window| window.read).map(|read| left(TAKEN, read, now)) {
            Some(left) if left.is_zero() => Means::Knows,
            Some(left) => Means::Waits(left),
            None => self.look(id, now),
        }
    }

    pub fn forget_all_but(&mut self, is_there: impl Fn(u32) -> bool) {
        self.windows.retain(|id, _| is_there(*id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A moment, and what comes this many thousandths of a second after it.
    fn clock() -> impl Fn(u64) -> Instant {
        let start = Instant::now();
        move |ms| start + Duration::from_millis(ms)
    }

    #[test]
    fn a_window_is_asked_twice_after_each_move() {
        let (mut knows, at) = (Knows::default(), clock());
        assert_eq!(knows.look(7, at(0)), Means::Asks(1), "nobody knows anything about it yet");
        assert_eq!(knows.look(7, at(0)), Means::Waits(PATIENT));
        knows.answered(7, 1, at(5));
        assert_eq!(knows.look(7, at(5)), Means::Waits(PAUSE), "it is still reading");
        assert_eq!(knows.look(7, at(6)), Means::Asks(2));
        assert_eq!(knows.look(7, at(6)), Means::Waits(SECOND - PAUSE));
        knows.answered(7, 2, at(7));
        assert_eq!(knows.look(7, at(7)), Means::Knows);
        knows.moved(7, (5, 5));
        assert!(!knows.is_sure(7, at(8)));
        assert_eq!(knows.look(7, at(8)), Means::Asks(3));
        knows.answered(7, 2, at(9));
        assert_eq!(knows.look(7, at(8)), Means::Waits(PATIENT), "that was the answer to an older question");
        assert_eq!(knows.look(8, at(9)), Means::Asks(4), "each window for itself");
    }

    #[test]
    fn only_a_real_move_counts() {
        let (mut knows, at) = (Knows::default(), clock());
        let tell = |knows: &mut Knows, start: u64| {
            for ms in [start, start + 2] {
                let Means::Asks(number) = knows.look(7, at(ms)) else { panic!("it knew that already") };
                knows.answered(7, number, at(ms));
            }
            assert!(knows.is_sure(7, at(start + 2)));
        };
        tell(&mut knows, 0);
        knows.moved(7, (5, 5));
        tell(&mut knows, 10);
        knows.moved(7, (5, 5));
        assert!(knows.is_sure(7, at(20)), "it stood there already");
        knows.moved(7, (6, 5));
        assert!(!knows.is_sure(7, at(20)));
        knows.moved(8, (6, 5));
        assert!(!knows.is_sure(8, at(20)), "nobody has asked for this one yet");
    }

    #[test]
    fn a_window_that_goes_on_and_on_is_never_sure() {
        let (mut knows, at) = (Knows::default(), clock());
        assert_eq!(knows.look(7, at(0)), Means::Asks(1));
        knows.moved(7, (5, 5));
        knows.answered(7, 1, at(9));
        assert_eq!(knows.has_read(7, at(9)), Means::Asks(2), "it was moved after the question");
    }

    #[test]
    fn one_answer_shows_that_it_has_read_a_click() {
        let (mut knows, at) = (Knows::default(), clock());
        assert_eq!(knows.look(7, at(0)), Means::Asks(1));
        knows.starts_again(7);
        knows.answered(7, 1, at(1));
        assert_eq!(knows.has_read(7, at(1)), Means::Asks(2), "it was asked before the click");
        assert_eq!(knows.has_read(7, at(2)), Means::Waits(PATIENT - PAUSE));
        knows.answered(7, 2, at(3));
        assert_eq!(knows.has_read(7, at(4)), Means::Waits(TAKEN - PAUSE), "it is still reading");
        assert!(knows.has_read(7, at(6)) == Means::Knows && !knows.is_sure(7, at(6)));
        knows.starts_again(7);
        assert_eq!(knows.has_read(7, at(7)), Means::Asks(3));
        assert_eq!(knows.has_read(7, at(1007)), Means::Knows, "nobody waits for ever");
    }

    #[test]
    fn a_program_that_does_not_know_the_question_gets_its_clicks_at_once() {
        let (mut knows, at) = (Knows::default(), clock());
        assert_eq!(knows.look(7, at(0)), Means::Asks(1));
        assert!(!knows.may_ask(7, || false) && !knows.may_ask(7, || panic!("one look is enough")));
        knows.moved(7, (5, 5));
        assert!(knows.look(7, at(1)) == Means::Knows && knows.is_sure(7, at(1)));
        knows.starts_again(7);
        assert_eq!(knows.has_read(7, at(2)), Means::Knows);
        assert_eq!(knows.look(8, at(2)), Means::Asks(2), "each window for itself");
        assert!(knows.may_ask(8, || true));
    }

    #[test]
    fn nobody_waits_for_ever() {
        let (mut knows, at) = (Knows::default(), clock());
        assert_eq!(knows.look(7, at(0)), Means::Asks(1));
        assert!(knows.look(7, at(1000)) == Means::Knows && knows.is_sure(7, at(1000)));
        knows.moved(7, (5, 5));
        assert_eq!(knows.look(7, at(1001)), Means::Knows, "it still hangs, so it is not asked again and again");
        knows.answered(7, 1, at(1002));
        assert_eq!(knows.look(7, at(1002)), Means::Asks(2), "now it lives again");
        knows.answered(7, 2, at(1003));
        assert_eq!(knows.look(7, at(1004)), Means::Asks(3));
        assert_eq!(knows.look(7, at(1023)), Means::Knows, "the second answer matters less");
        knows.forget_all_but(|id| id != 7);
        assert!(!knows.is_sure(7, at(9000)));
    }
}
