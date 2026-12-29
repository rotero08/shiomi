//! NVIDIA's OpenGL driver writes something down whenever the card reports back, up to four times for each picture. It
//! throws these notes away only when the thread lets go of the card. Without that the engine would grow by 10 to 15 MB
//! in an hour of film, for ever. Letting go stops our picture for a twentieth of a second. So it waits for a pause in
//! the game, where nobody can see that.
use std::time::{Duration, Instant};

/// So many pictures are too many, and the pause that is good enough then. 20,000 pictures are six minutes of film and
/// 1 MB. Every game stands still for two seconds now and then, or at least for a moment while it loads something. Only
/// one that never does that for hours has to take the stop while it moves, so that the memory has an end: 60 MB.
const PAUSES: [(u32, Duration); 4] = [
    (1_000_000, Duration::ZERO),
    (500_000, Duration::from_millis(60)),
    (100_000, Duration::from_millis(250)),
    (20_000, Duration::from_secs(2)),
];

pub struct Notes {
    /// Pictures since the last time. None: this driver makes no notes.
    pictures: Option<u32>,
    /// When something new was shown.
    shown: Option<Instant>,
    /// Somebody looks soon whether the moment is good.
    comes: bool,
}

impl Notes {
    pub fn new(vendor: &str) -> Self {
        Self { pictures: vendor.contains("NVIDIA").then_some(0), shown: None, comes: false }
    }

    /// The card got a picture of the game to look at.
    pub fn one_more(&mut self) {
        self.pictures = self.pictures.map(|pictures| pictures.saturating_add(1));
    }
    pub fn shown(&mut self, now: Instant) {
        self.shown = Some(now);
    }

    /// The time after which somebody has to ask `is_good_moment`. None: there is no need, or somebody comes already.
    pub fn ask_again(&mut self, now: Instant) -> Option<Duration> {
        let pause = self.pause().filter(|_| !self.comes)?;
        self.comes = true;
        Some(pause.saturating_sub(self.still(now)).max(Duration::from_millis(20)))
    }

    /// Whoever hears "yes" lets go of the card at once.
    pub fn is_good_moment(&mut self, now: Instant) -> bool {
        self.comes = false;
        let good = self.pause().is_some_and(|pause| self.still(now) >= pause);
        if good {
            self.pictures = Some(0);
        }
        good
    }

    /// How long the picture has to stand still.
    fn pause(&self) -> Option<Duration> {
        let pictures = self.pictures?;
        PAUSES.iter().find(|(many, _)| pictures >= *many).map(|(_, pause)| *pause)
    }

    /// For how long nothing new was shown. A hidden window counts as still.
    fn still(&self, now: Instant) -> Duration {
        self.shown.map_or(Duration::MAX, |shown| now.saturating_duration_since(shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Duration = Duration::from_micros(16_667);

    /// A game with 60 pictures a second. `pause`: how long the game stands still after this picture. After each picture
    /// somebody asks, as the main loop does. The answer: after which picture the card was let go, and how long the game
    /// had stood still then.
    fn play(notes: &mut Notes, pictures: u32, pause: impl Fn(u32) -> Duration) -> Vec<(u32, Duration)> {
        let (mut now, mut look, mut let_go) = (Instant::now(), None, Vec::new());
        for n in 1..=pictures {
            notes.one_more();
            notes.shown(now);
            let next = now + PICTURE.max(pause(n));
            look = look.or_else(|| notes.ask_again(now).map(|time| now + time));
            while let Some(at) = look.filter(|at| *at < next) {
                if notes.is_good_moment(at) {
                    let_go.push((n, at - now));
                }
                look = notes.ask_again(at).map(|time| at + time);
            }
            now = next;
        }
        let_go
    }

    #[test]
    fn a_reader_never_notices() {
        // A visual novel: the text appears in a second, and is read in four.
        let let_go =
            play(&mut Notes::new("NVIDIA Corporation"), 100_000, |n| Duration::from_secs((n % 60 / 59 * 4).into()));
        assert_eq!(let_go.len(), 4);
        assert!(let_go.iter().all(|(_, still)| *still >= Duration::from_secs(2)), "{let_go:?}");
    }

    #[test]
    fn a_moving_game_is_let_go_while_it_loads() {
        // Something is loaded every ten minutes, for a third of a second.
        let loads = |n: u32| if n.is_multiple_of(36_000) { Duration::from_millis(333) } else { PICTURE };
        let let_go = play(&mut Notes::new("NVIDIA Corporation"), 1_500_000, loads);
        assert!(let_go.len() >= 10, "{let_go:?}");
        assert!(let_go.iter().all(|(n, still)| n % 36_000 == 0 && *still >= Duration::from_millis(250)), "{let_go:?}");
    }

    #[test]
    fn a_small_stutter_is_enough_after_two_hours() {
        let stutters = |n: u32| if n.is_multiple_of(7_000) { Duration::from_millis(90) } else { PICTURE };
        let let_go = play(&mut Notes::new("NVIDIA Corporation"), 1_500_000, stutters);
        assert_eq!(let_go.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [504_000, 1_008_000]);
    }

    #[test]
    fn without_any_pause_it_happens_after_hours() {
        let let_go = play(&mut Notes::new("NVIDIA Corporation"), 2_500_000, |_| PICTURE);
        let [first, second] = let_go[..] else { panic!("{let_go:?}") };
        assert!((1_000_000..1_000_010).contains(&first.0) && second.0 - first.0 < 1_000_010, "{let_go:?}");
    }

    #[test]
    fn few_pictures_and_other_drivers_need_nothing() {
        assert!(play(&mut Notes::new("NVIDIA Corporation"), 19_999, |_| Duration::from_secs(5)).is_empty());
        assert!(play(&mut Notes::new("AMD"), 1_200_000, |_| PICTURE).is_empty());
        // The window is hidden while the game goes on.
        let mut hidden = Notes::new("NVIDIA Corporation");
        (0..20_000).for_each(|_| hidden.one_more());
        assert!(hidden.is_good_moment(Instant::now()));
        assert!(!hidden.is_good_moment(Instant::now()), "it begins at zero again");
    }
}
