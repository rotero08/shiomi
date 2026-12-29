//! Chooses a lighter filter while the picture moves too fast for the wished one, and goes back when it stands still
//! again.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use shiocore::{Filter, Step};

/// So many pictures one after the other are a movement, or fewer when the card needs very long for each.
const MANY: usize = 5;
const FEW: (usize, f32) = (3, 150.0);
/// When the card had nothing to do for so many milliseconds, the next picture does not belong to the movement any more.
/// Films have at least 24 pictures a second. A click through the text makes a longer pause.
const PAUSE: f32 = 45.0;
/// After this time without a movement the picture stands still.
const CALM: Duration = Duration::from_millis(600);
/// A card that slept needs a moment until it works at full speed. Before that it would look too slow.
const WARM: Duration = Duration::from_millis(450);
/// How long a lighter filter works in a movement before a heavier one is tried again. Twice as long after each try that
/// failed, because people see it when the filter changes.
const RETRY: Duration = Duration::from_secs(3);
/// The filter may use this part of the time between two pictures. The game and the desktop need the card too.
const SHARE: f32 = 0.75;

#[derive(Debug)]
pub struct Pace {
    /// Time between two pictures of the screen, in milliseconds.
    beat: f32,
    /// When a picture was drawn, and how long the card worked on it, in milliseconds. Only with the filter that works
    /// now.
    drawn: VecDeque<(Instant, f32)>,
    /// How many steps lighter than the wish the last movement needed. The next one gets it at once.
    needed: usize,
    /// How many steps lighter right now.
    now: usize,
    /// The movement that goes on: since when, since when with this filter, and when it was seen last.
    moves: Option<Moves>,
    /// The time between two pictures of the game, seen while the filter was surely not in the way.
    game: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
struct Moves {
    since: Instant,
    same: Instant,
    seen: Instant,
    retry: Duration,
    /// The last change was a try with a heavier one.
    tried: bool,
}

impl Default for Pace {
    fn default() -> Self {
        Self { beat: 1000.0 / 60.0, drawn: VecDeque::new(), needed: 0, now: 0, moves: None, game: None }
    }
}

/// What a filter costs compared with others: the milliseconds for 1280x720 on the card where we measured it.
pub fn weight(filter: &Filter) -> f32 {
    let (mut sum, mut size) = (0.15, 1.0);
    for step in &filter.steps {
        match step {
            Step::Bigger(model) => {
                sum += size * model.weight();
                size *= 4.0;
            }
            _ => sum += 0.15 * size,
        }
    }
    sum
}

fn between(early: Instant, late: Instant) -> f32 {
    late.saturating_duration_since(early).as_secs_f32() * 1000.0
}

impl Pace {
    /// Pictures of the screen a second, times 1000.
    pub fn set_rate(&mut self, rate: i32) {
        self.beat = 1_000_000.0 / rate.clamp(1000, 1_000_000) as f32;
    }

    /// Another filter was wished. What was learned about the old one does not count any more.
    pub fn start_again(&mut self) {
        *self = Self { beat: self.beat, game: self.game, ..Self::default() };
    }

    /// The card worked so many milliseconds on a picture that was drawn at this time.
    pub fn drew(&mut self, at: Instant, work: f32) {
        self.drawn.push_back((at, work));
        while self.drawn.len() > 32 {
            self.drawn.pop_front();
        }
    }

    /// The last pictures that follow each other without a pause: how many, the middle work, and the middle time between
    /// two.
    fn movement(&self, now: Instant) -> Option<(f32, f32)> {
        let far = |work: f32| work + PAUSE;
        let (newest, work) = self.drawn.back()?;
        // The card tells the time of a picture only when it is done, so the newest ones are always missing.
        if between(*newest, now) > 3.0 * far(*work) {
            return None;
        }
        let pairs = self.drawn.iter().rev().zip(self.drawn.iter().rev().skip(1));
        let count = 1 + pairs.take_while(|((late, _), (early, work))| between(*early, *late) <= far(*work)).count();
        // An earlier movement was too much for this filter, so this one is recognized sooner.
        let few = if self.needed > self.now { FEW.0 - 1 } else { FEW.0 };
        // The newest quarter of a second is enough, the older ones come from the time when the card woke up.
        let recent = self.drawn.iter().rev().take(count).take_while(|(at, _)| between(*at, *newest) <= 250.0).count();
        let used = recent.max(count.min(few));
        let sum: f32 = self.drawn.iter().rev().take(used).map(|(_, work)| work).sum();
        let whole: f32 = self.drawn.iter().rev().take(count).map(|(_, work)| work).sum();
        let first = self.drawn[self.drawn.len() - used].0;
        let moves = count >= MANY || count >= few && whole >= FEW.1;
        moves.then(|| (sum / used as f32, (between(first, *newest) / (used - 1).max(1) as f32).max(self.beat)))
    }

    /// How many steps lighter the filter has to be now. `chain` begins with the wished filter, each next one is
    /// lighter.
    pub fn choose(&mut self, now: Instant, chain: &[Filter]) -> usize {
        let last = chain.len().saturating_sub(1);
        let Some((work, time)) = self.movement(now) else {
            let calm = self.moves.is_none_or(|moves| now.saturating_duration_since(moves.seen) >= CALM);
            if calm {
                self.moves = None;
                self.change(0);
            }
            return self.now.min(last);
        };
        let moves = self.moves.get_or_insert(Moves { since: now, same: now, seen: now, retry: RETRY, tried: false });
        moves.seen = now;
        let moves = *moves;
        // The filter was not in the way, so this is how fast the game really is. A faster one is believed at once.
        if work < self.beat * 0.5 || self.game.is_some_and(|game| time < game * 0.9) {
            self.game = Some(time);
        }
        let room = SHARE * self.game.unwrap_or(self.beat).max(self.beat);
        let expected = |step: usize| work * weight(&chain[step]) / weight(&chain[self.now.min(last)]);
        let wanted = if work > room {
            let warm = now.saturating_duration_since(moves.since.max(moves.same)) >= WARM;
            let fits = || (self.now + 1..=last).find(|step| expected(*step) <= room).unwrap_or(last);
            // The last movement needed a lighter one, so this one gets it at once.
            if self.now < self.needed {
                self.needed
            } else if warm {
                fits()
            } else {
                self.now
            }
        } else if self.now > 0 && now.saturating_duration_since(moves.same) >= moves.retry {
            // Cards become faster when they have to work, so a heavier one is tried again and again.
            (0..self.now).find(|step| expected(*step) < room * 0.8).unwrap_or(self.now)
        } else {
            self.now
        };
        let wanted = wanted.min(last);
        if wanted != self.now {
            let failed = moves.tried && wanted > self.now;
            let retry = if failed { moves.retry * 2 } else { moves.retry };
            self.moves = Some(Moves { same: now, retry, tried: wanted < self.now, ..moves });
            self.needed = wanted;
            self.change(wanted);
        }
        self.now
    }

    fn change(&mut self, step: usize) {
        if self.now != step {
            self.now = step;
            self.drawn.clear();
        }
    }

    /// While a lighter filter works, somebody has to ask again after this time, because a still picture asks nobody.
    pub fn ask_again(&self) -> Option<Duration> {
        (self.now > 0).then_some(CALM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shiocore::{Fit, Model};

    fn chain(model: Model) -> Vec<Filter> {
        Filter::model(model).chain()
    }

    /// A made-up computer: so many times slower than the card where the weights were measured, and its screen.
    #[derive(Clone, Copy)]
    struct Computer {
        slower: f32,
        hz: f32,
    }

    /// Plays a film. The answer: which filter drew each picture, and how many pictures were lost.
    fn play(
        pace: &mut Pace,
        start: Instant,
        chain: &[Filter],
        on: Computer,
        fps: f32,
        seconds: f32,
    ) -> (Vec<usize>, usize) {
        let (beat, mut all, mut lost) = (1000.0 / on.hz, Vec::new(), 0);
        let (mut free, mut done) = (0.0f32, VecDeque::<(f32, Instant, f32)>::new());
        for n in 0..(seconds * fps) as usize {
            let time = n as f32 * 1000.0 / fps;
            // The screen only takes a picture when the last one is done.
            if time < free - 0.01 {
                lost += 1;
                continue;
            }
            // The card tells its work only when it is done.
            while done.front().is_some_and(|(end, ..)| *end <= time) {
                let (_, at, work) = done.pop_front().unwrap();
                pace.drew(at, work);
            }
            let at = start + Duration::from_secs_f32(time / 1000.0);
            let step = pace.choose(at, chain);
            let work = weight(&chain[step]) * on.slower;
            done.push_back((time + work, at, work));
            free = time + (work / beat).ceil().max(1.0) * beat - 0.5;
            all.push(step);
        }
        (all, lost)
    }

    fn changes(all: &[usize]) -> usize {
        all.windows(2).filter(|two| two[0] != two[1]).count()
    }

    /// Two films on 90 different computers: from strong ones to those that are 15 times slower. Prints a table with
    /// `--nocapture`.
    #[test]
    fn every_computer_finds_its_filter() {
        for model in [Model::Cunny4x24, Model::Cunny8x32, Model::ArtcnnC4f32] {
            for slower in [1.0, 2.0, 3.0, 6.0, 10.0, 15.0] {
                for (hz, fps) in [(60.0, 60.0), (144.0, 60.0), (144.0, 144.0), (60.0, 30.0), (60.0, 24.0)] {
                    let (mut pace, chain, start, on) =
                        (Pace::default(), chain(model), Instant::now(), Computer { slower, hz });
                    pace.set_rate((hz * 1000.0) as i32);
                    let (one, lost) = play(&mut pace, start, &chain, on, fps, 30.0);
                    let calm = start + Duration::from_secs(35);
                    assert_eq!(pace.choose(calm, &chain), 0, "the still picture gets the wished filter");
                    let (two, then) = play(&mut pace, start + Duration::from_secs(40), &chain, on, fps, 30.0);
                    let name = format!("{:12} {slower:4} times slower {hz:3} Hz {fps:3} pictures", model.name());
                    let ends = (two[two.len() / 2], *two.last().unwrap());
                    println!(
                        "{name}: lost {lost:3} then {then:3}, changes {} then {}, ends with {ends:?}",
                        changes(&one),
                        changes(&two)
                    );
                    // The last filter in the chain is plain and always quick enough, so films must run. Only the time
                    // until the movement is noticed may be lost: a few pictures with the wished filter.
                    let (heavy, time) = (weight(&chain[0]) * slower, |lost: usize| lost as f32 * 1000.0 / fps);
                    assert!(time(lost) <= 500.0 + 4.0 * heavy, "{name}: lost {lost} pictures");
                    assert!(time(then) <= 100.0 + 2.5 * heavy, "{name}: then lost {then} pictures");
                    assert!(
                        changes(&one) <= 5 && changes(&two) <= 3,
                        "{name}: {} and {} changes",
                        changes(&one),
                        changes(&two)
                    );
                }
            }
        }
    }

    #[test]
    fn a_strong_card_never_changes_the_filter() {
        let (mut pace, chain, on) = (Pace::default(), chain(Model::Cunny4x24), Computer { slower: 1.0, hz: 60.0 });
        let (all, lost) = play(&mut pace, Instant::now(), &chain, on, 60.0, 20.0);
        assert!(all.iter().all(|step| *step == 0) && lost == 0, "{all:?}");
        assert!(pace.ask_again().is_none());
    }

    /// Only a part of the picture moves, and it is bigger at some times than at others.
    #[test]
    fn a_film_at_the_limit_does_not_change_the_filter_all_the_time() {
        let (mut pace, chain, start) = (Pace::default(), chain(Model::Cunny8x32), Instant::now());
        let mut all = Vec::new();
        for n in 0..60 * 120 {
            let at = start + Duration::from_micros(n * 16_667);
            let step = pace.choose(at, &chain);
            let part = if n / 60 % 5 == 4 { 0.7 } else { 0.35 };
            pace.drew(at, weight(&chain[step]) * part);
            all.push(step);
        }
        assert!(changes(&all) <= 11, "{} changes in two minutes", changes(&all));
    }

    #[test]
    fn turning_pages_is_no_movement() {
        for (work, pause) in [(23, 120), (140, 400), (5, 80)] {
            let (mut pace, chain, start) = (Pace::default(), chain(Model::Cunny8x32), Instant::now());
            for n in 0..40 {
                let at = start + Duration::from_millis(n * pause);
                assert_eq!(pace.choose(at, &chain), 0);
                pace.drew(at, work as f32);
            }
        }
    }

    #[test]
    fn weights_grow_with_the_work() {
        let all = chain(Model::Cunny8x32);
        assert!(all.windows(2).all(|two| weight(&two[0]) > weight(&two[1])));
        let twice = Filter { steps: vec![Step::Bigger(Model::CunnyFast); 2], ..Filter::fit(Fit::Lanczos) };
        assert!(weight(&twice) > 4.0 * weight(&Filter::model(Model::CunnyFast)));
    }
}
