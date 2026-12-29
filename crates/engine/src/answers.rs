//! 3D games turn their view by the mouse: they hide their pointer, and put it back after each step. Then only the steps
//! of the player's mouse count, and not the place where its pointer is.
use std::time::{Duration, Instant};

/// If the last time was longer ago, the game stopped turning its view.
const TURNING: Duration = Duration::from_millis(400);
/// A game answers a movement of the player so soon. That is a slow game, and we only look every tenth of a second.
const ANSWER: Duration = Duration::from_millis(250);
/// So long the player may stop, and it is still the same movement.
const STOP: Duration = Duration::from_millis(100);
/// So soon every other game shows a hidden pointer again when the player moves it.
const SHOWN: Duration = Duration::from_millis(150);

/// Finds out whether a game turns its view, only from how it moves its pointer. A 3D game answers the player: it puts
/// its pointer back to the same place again and again. Others move it by themselves, for example to a button when a new
/// page comes, and some of them hide it meanwhile. Fate/stay night even lets it slide there, in many small steps.
#[derive(Default)]
pub struct Answers {
    /// When the player moved the mouse the last time, and when that movement began.
    player: Option<Instant>,
    began: Option<Instant>,
    /// When and where the game moved its pointer the last time.
    game: Option<(Instant, (i32, i32))>,
    /// When it answered the player the last time.
    last: Option<Instant>,
}

impl Answers {
    pub fn player_moved(&mut self, now: Instant) {
        if self.player.is_none_or(|last| now - last > STOP) {
            self.began = None;
        }
        self.began.get_or_insert(now);
        self.player = Some(now);
    }

    /// The game hides its pointer now, or shows it again.
    pub fn pointer_changed(&mut self) {
        self.began = None;
    }

    /// The player moves the mouse for some time now, and the game does not even show its pointer.
    pub fn stays_hidden(&self, now: Instant) -> bool {
        let moves = self.player.is_some_and(|last| now - last < STOP);
        moves && self.began.is_some_and(|start| now - start > SHOWN)
    }

    pub fn game_moved(&mut self, now: Instant, at: (i32, i32)) {
        let again = self.game.replace((now, at)).is_some_and(|(time, place)| place == at && now - time < TURNING);
        if again && self.player.is_some_and(|time| now - time < ANSWER) {
            self.last = Some(now);
        }
    }

    pub fn turns(&self, now: Instant) -> bool {
        self.last.is_some_and(|time| now - time < TURNING)
    }

    /// The game shows its pointer again.
    pub fn stopped(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What happens every 16 milliseconds. `player`: whether the mouse moves. `game`: where the game puts its pointer.
    fn turns(steps: impl IntoIterator<Item = (bool, Option<(i32, i32)>)>) -> bool {
        let (mut answers, mut now) = (Answers::default(), Instant::now());
        steps.into_iter().any(|(player, game)| {
            now += Duration::from_millis(16);
            if player {
                answers.player_moved(now);
            }
            if let Some(at) = game {
                answers.game_moved(now + Duration::from_millis(5), at);
            }
            answers.turns(now + Duration::from_millis(6))
        })
    }

    #[test]
    fn a_3d_game_puts_its_pointer_back_to_the_same_place() {
        assert!(turns([(true, Some((640, 360))), (true, Some((640, 360)))]));
        let slow = [(true, Some((640, 360))), (true, None), (true, None), (true, None), (true, Some((640, 360)))];
        assert!(turns(slow), "a slow one");
    }

    #[test]
    fn a_pointer_that_slides_to_a_button_is_no_3d_game() {
        let slide = |player| (0..18).map(move |n| (player, Some((41 + n * 14, 122 + n * 40))));
        assert!(!turns(slide(false)));
        assert!(!turns(slide(true)), "the player moves the mouse meanwhile");
        // Every page of a menu puts it to its first button, and the player moves it away again.
        let page = |_| [(true, Some((284, 809)))].into_iter().chain((0..60).map(|_| (true, None)));
        assert!(!turns((0..5).flat_map(page)));
        assert!(!turns((0..20).map(|_| (false, Some((640, 360))))), "nobody touches the mouse");
    }

    #[test]
    fn a_pointer_that_stays_hidden_while_the_player_moves_it() {
        let (mut answers, start) = (Answers::default(), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        (0..14).for_each(|n| answers.player_moved(after(n * 10)));
        assert!(!answers.stays_hidden(after(140)), "it could still come");
        (14..20).for_each(|n| answers.player_moved(after(n * 10)));
        assert!(answers.stays_hidden(after(195)));
        assert!(!answers.stays_hidden(after(400)), "the mouse rests");
        answers.player_moved(after(1000));
        assert!(!answers.stays_hidden(after(1001)), "a new movement");
        (0..20).for_each(|n| answers.player_moved(after(1000 + n * 10)));
        answers.pointer_changed();
        answers.player_moved(after(1200));
        assert!(!answers.stays_hidden(after(1201)), "it was only hidden now");
    }

    #[test]
    fn it_stops_when_the_pointer_is_shown_or_nothing_comes_any_more() {
        let (mut answers, start) = (Answers::default(), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        for ms in [0, 16] {
            answers.player_moved(after(ms));
            answers.game_moved(after(ms + 5), (640, 360));
        }
        assert!(answers.turns(after(300)) && !answers.turns(after(500)));
        answers.stopped();
        assert!(!answers.turns(after(22)));
    }
}
