//! A game that turned its view with the mouse does it again. We have to see two answers of the game before we believe it,
//! and for so long a movement counts less than the hand did, because our picture is bigger. That may happen once, but not
//! after every rest of the mouse: whoever aims makes many small movements.
use std::time::{Duration, Instant};

/// Within this time a game answers a movement twice, also a slow one. Otherwise it does something else with the mouse now.
const ANSWER: Duration = Duration::from_millis(150);
/// The mouse rested for so long. What comes then is a new movement.
const REST: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Turning {
    /// With which buttons held the game turned its view. One bit for each set of buttons, and there are 32 of them.
    known: u32,
    /// The last movement of the player.
    last: Option<Instant>,
    /// Since when the player moves the mouse and the game does not answer.
    alone: Option<Instant>,
}

impl Turning {
    /// Does this movement turn the view? `sure`: the game answers the mouse right now. `buttons`: the held ones, one bit
    /// for each.
    pub fn turns(&mut self, now: Instant, buttons: u32, sure: bool) -> bool {
        let rested = self.last.replace(now).is_none_or(|last| now - last > REST);
        if sure || rested {
            self.alone = None;
        }
        let alone = *self.alone.get_or_insert(now);
        if sure {
            self.known |= set(buttons);
        } else if now - alone > ANSWER {
            self.known &= !set(buttons);
        }
        self.is_known(buttons)
    }

    /// It turned its view with these buttons held, and answered the last time.
    pub fn is_known(&self, buttons: u32) -> bool {
        self.known & set(buttons) != 0
    }
}

fn set(buttons: u32) -> u32 {
    1 << (buttons & 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: u32 = 2;

    /// The player moves the mouse every 10 milliseconds, `from` to `to`. How many of these movements turn the view?
    fn moves(turning: &mut Turning, start: Instant, from: u64, to: u64, buttons: u32, sure: bool) -> usize {
        let steps = (from..to).step_by(10).map(|ms| start + Duration::from_millis(ms));
        steps.filter(|now| turning.turns(*now, buttons, sure)).count()
    }

    #[test]
    fn the_second_turn_counts_from_its_first_step() {
        let (mut turning, start) = (Turning::default(), Instant::now());
        assert_eq!(moves(&mut turning, start, 0, 40, RIGHT, false), 0, "nobody knows this game yet");
        assert_eq!(moves(&mut turning, start, 40, 400, RIGHT, true), 36);
        assert_eq!(moves(&mut turning, start, 5000, 5040, RIGHT, false), 4, "the game answers in a moment");
        // A careful hand: one step, and then nothing for a long time.
        assert!((6..20).all(|s| turning.turns(start + Duration::from_secs(s), RIGHT, false)));
        assert!(!turning.is_known(0) && !turning.is_known(1), "without that button it has a pointer");
    }

    #[test]
    fn a_game_that_stops_turning_is_believed_soon() {
        let (mut turning, start) = (Turning::default(), Instant::now());
        moves(&mut turning, start, 0, 100, 0, true);
        // Now it shows a menu, and draws a pointer of its own there.
        assert_eq!(moves(&mut turning, start, 3000, 4000, 0, false), 16);
        assert_eq!(moves(&mut turning, start, 9000, 9100, 0, false), 0);
        assert!(turning.turns(start + Duration::from_secs(12), 0, true), "it can turn again at any time");
    }
}
