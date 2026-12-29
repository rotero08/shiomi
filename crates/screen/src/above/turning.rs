//! The view of a 3D game turns as long as a mouse button is held. Whether a game does that at all stands in `answers.rs`
//! of the common part.
use shiocore::Rect;

/// The view turns as long as a mouse button is held.
pub struct Turning {
    /// The middle of the picture. The player's own pointer is taken back there again and again, nobody sees it then.
    /// Otherwise it would reach the edge of the screen, and a mouse makes no more steps there.
    home: (f64, f64),
    /// So far it may go from there.
    far: f64,
    /// The part of a dot that is left of the steps until now.
    rest: (f64, f64),
    /// It is on its way back.
    comes_back: bool,
}

impl Turning {
    /// `picture`: the place of the game on our surface.
    pub fn new(picture: Rect) -> Self {
        let (x, y) = picture.middle();
        let far = f64::from(picture.w.min(picture.h)) / 4.0;
        Self { home: (x.into(), y.into()), far, rest: (0.0, 0.0), comes_back: false }
    }

    /// The player's pointer moved on our surface. The answer is the same step in dots of the game. `times`: how much
    /// bigger the picture is.
    pub fn step(&mut self, mut from: (f64, f64), to: (f64, f64), times: f64) -> (i32, i32) {
        // Without Wayland it is there at once.
        if self.comes_back && far(to, self.home) <= far(to, from) {
            (self.comes_back, from) = (false, self.home);
        }
        let (x, y) = ((to.0 - from.0) / times + self.rest.0, (to.1 - from.1) / times + self.rest.1);
        self.rest = (x.fract(), y.fract());
        (x.trunc() as i32, y.trunc() as i32)
    }

    /// The place where the player's pointer has to be taken now, if it went too far.
    pub fn back(&mut self, at: (f64, f64)) -> Option<(f64, f64)> {
        let now = !self.comes_back && far(at, self.home) > self.far;
        self.comes_back |= now;
        now.then_some(self.home)
    }
}

fn far(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_steps_are_added_up() {
        let mut turning = Turning::new(Rect::new(0, 0, 1000, 600));
        let mut sum = (0, 0);
        for n in 0..90 {
            let at = |n: i32| (500.0 + f64::from(n), 300.0 - f64::from(n) * 2.0);
            let (x, y) = turning.step(at(n), at(n + 1), 1.5);
            sum = (sum.0 + x, sum.1 + y);
        }
        let all = (f64::from(sum.0) + turning.rest.0, f64::from(sum.1) + turning.rest.1);
        assert!(far(all, (60.0, -120.0)) < 0.001, "nothing is lost: {all:?}");
    }

    /// The desktop takes the pointer back a little later. Until then more steps come from the old place.
    #[test]
    fn the_way_back_is_no_step() {
        let mut turning = Turning::new(Rect::new(0, 0, 1920, 1080));
        // The button was pressed near the edge.
        let (mut at, mut waits, mut sum) = ((1880.0, 500.0), 0, 0);
        for _ in 0..1000 {
            let from = at;
            at = (at.0 + 7.0, at.1);
            if waits == 1 {
                at = (960.0 + 7.0, 540.0);
            }
            waits = (waits - 1).max(0);
            sum += turning.step(from, at, 1.0).0;
            if let Some(home) = turning.back(at) {
                assert_eq!(home, (960.0, 540.0));
                waits = 4;
            }
            assert!(at.0 < 1910.0, "it never reaches the edge: {at:?}");
        }
        assert_eq!(sum, 7000);
    }

    #[test]
    fn a_desktop_that_does_not_take_it_back_is_asked_once() {
        let mut turning = Turning::new(Rect::new(-50, -50, 100, 100));
        let asked = (0..100).filter(|n| turning.back((f64::from(*n) * 10.0, 0.0)).is_some()).count();
        assert_eq!(asked, 1);
        assert_eq!(turning.step((990.0, 0.0), (1000.0, 0.0), 1.0), (10, 0));
    }
}
