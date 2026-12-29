//! A picture that waits is a late picture. Here stands when one of them is left out, so that all others come in time.
use std::time::{Duration, Instant};

/// So many pictures one after the other have to wait too long before something is done about it.
const ROW: u32 = 8;
/// The time that the desktop needs for our picture, and some room for games that are not always equally quick.
const ROOM: Duration = Duration::from_millis(4);
const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// Over a running game at most one of so many pictures is left out.
const ONE_OF: u32 = 60;

/// A picture that comes just after we have drawn waits for us until the desktop wants the next one: a delay of almost
/// one picture. Then the game gets its next sign one picture later, once. After that its pictures come while the
/// desktop still waits for ours. Over a running game we leave out one of its pictures instead, with the same result.
pub struct Rhythm {
    long: u32,
    short: u32,
    pause: Duration,
    longest: Duration,
    not_before: Option<Instant>,
}

impl Default for Rhythm {
    fn default() -> Self {
        Self { long: 0, short: 0, pause: FIRST_PAUSE, longest: LONGEST_PAUSE, not_before: None }
    }
}

impl Rhythm {
    /// The same for a picture of a game that runs already. True: this one is left out. There we follow the game, not
    /// the game us, so it always helps. But one late picture is enough to need it again. `turn`: the time between two
    /// pictures of the screen.
    pub fn leave_out(&mut self, now: Instant, waited: Option<Duration>, work: Duration, turn: Duration) -> bool {
        self.longest = turn * ONE_OF;
        self.pause = self.pause.min(self.longest);
        self.skip(now, waited, work)
    }

    /// The desktop wants the next picture. `waited`: so long one of the game lies here already. `work`: so long the
    /// card needs for it. True: this time the game gets no sign.
    pub fn skip(&mut self, now: Instant, waited: Option<Duration>, work: Duration) -> bool {
        // When the card needs long, a later start would be too late for the desktop, and we would lose every second
        // picture.
        if waited.is_none_or(|waited| waited < work + ROOM) {
            (self.long, self.short) = (0, self.short + 1);
            if self.short >= ROW {
                self.pause = FIRST_PAUSE;
            }
            return false;
        }
        (self.long, self.short) = (self.long + 1, 0);
        if self.long < ROW || self.not_before.is_some_and(|time| now < time) {
            return false;
        }
        // Games with a beat of their own do not follow, so it is tried less and less often.
        self.long = 0;
        self.not_before = Some(now + self.pause);
        self.pause = (self.pause * 2).min(self.longest);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up game on a screen with 60 Hz. `quick`: so many milliseconds after its sign its picture is ready. The
    /// answer: the middle delay of the last pictures, how many signs were left out, and how many turns of the screen
    /// had no new picture.
    fn play(quick: f32, work: f32) -> (f32, usize, usize) {
        let (start, beat, mut rhythm) = (Instant::now(), 1000.0 / 60.0, Rhythm::default());
        let (mut skipped, mut empty, mut delays) = (0, 0, Vec::new());
        // At the start a picture lies here that came just after we had drawn. That is how it is with real games.
        let mut lies = Some(quick - beat);
        for turn in 0..1200 {
            let time = turn as f32 * beat;
            let waited = lies.map(|came| Duration::from_secs_f32((time - came) / 1000.0));
            let now = start + Duration::from_secs_f32(time / 1000.0);
            let skip = rhythm.skip(now, waited, Duration::from_secs_f32(work / 1000.0));
            let comes = (!skip).then_some(time + quick);
            skipped += usize::from(skip);
            // Only one picture can be drawn in each turn: the one that lies here, or the one that comes now.
            match lies.take() {
                Some(came) => {
                    delays.push(time - came);
                    lies = comes;
                }
                None if comes.is_some() => delays.push(0.0),
                None => empty += 1,
            }
        }
        let last = &delays[delays.len() - 300..];
        (last.iter().sum::<f32>() / last.len() as f32, skipped, empty)
    }

    #[test]
    fn a_quick_game_loses_its_delay_with_one_skip() {
        let (delay, skipped, empty) = play(1.5, 4.4);
        assert!(delay < 0.1 && skipped == 1 && empty == 0, "{delay} ms, {skipped} skipped, {empty} empty");
    }

    #[test]
    fn a_heavy_filter_keeps_the_old_beat() {
        // The picture waits 13.7 ms, but a card that needs 11 ms would come too late when it starts at 3 ms.
        let (delay, skipped, empty) = play(3.0, 11.0);
        assert!(delay > 13.0 && skipped == 0 && empty == 0, "{delay} ms, {skipped} skipped, {empty} empty");
    }

    #[test]
    fn a_game_with_its_own_beat_is_left_alone_more_and_more() {
        let (mut rhythm, start) = (Rhythm::default(), Instant::now());
        let turns = (0..60 * 60).filter(|turn| {
            rhythm.skip(
                start + Duration::from_millis(turn * 17),
                Some(Duration::from_millis(12)),
                Duration::from_millis(3),
            )
        });
        assert!(turns.count() <= 6);
    }
}
