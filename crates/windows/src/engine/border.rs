//! Two screens can have desktops of different scale, such as 100 % and 150 %. An old program knows only one scale, so Windows
//! makes its window bigger or smaller, and always all of it, also when it lies on both screens. For which of them it is
//! drawn then, and where it comes to stand, was measured at 1120 places with ten pairs of screens, see `docs/WINDOWS.md`.
//! Only numbers here.
use shiocore::{Rect, Wish};

use super::{
    family::{Beside, Family},
    grown::{self, Own},
    layout::{self, Layout, Moved},
    screens::Screen,
    seen::{Point, Seen, Stand},
};

/// So far the game's own window may hang out of ours when there is no hidden place for it, and in such steps we look.
const FAR: i32 = 400;
const STEP: i32 = 8;

/// Where a window of the game goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    /// How it stands then, as `Seen::stand`.
    pub to: Stand,
    /// What Windows has to be asked for, in the dots of the program. None: just the same corner.
    pub asks: Option<Point>,
}

/// One window on a desktop with different scales. Windows begins to count in the dots of the screen with the smallest one.
struct Desk<'a> {
    screens: &'a [Screen],
    first: &'a Screen,
    least: f64,
    /// The one scale that the program knows, and the one for which Windows draws it now.
    knows: f64,
    now: f64,
    /// So big it is on a desktop with 100 %.
    size: (f64, f64),
}

impl<'a> Desk<'a> {
    /// None: for this window all screens are the same.
    fn new(window: &Seen, screens: &'a [Screen]) -> Option<Self> {
        let (knows, now, first) = (window.knows?, window.drawn_for()?, screens.first()?);
        let least = screens.iter().map(|screen| screen.scale).min_by(f64::total_cmp)?;
        let real = window.outer();
        let size = |real: i32| (f64::from(real) * knows / now).round() / knows;
        let differ = screens.iter().any(|screen| screen.scale != least);
        differ.then(|| Self { screens, first, least, knows, now, size: (size(real.w), size(real.h)) })
    }

    /// From the smallest dots to the real ones, if it is drawn for this screen.
    fn real(&self, at: (f64, f64), screen: &Screen) -> Point {
        let one = |at: f64, first: i32| first + ((at - f64::from(first)) * screen.scale / self.least).round() as i32;
        (one(at.0, screen.place.x), one(at.1, screen.place.y))
    }

    /// The screen that has most of the window, or the nearest one. `small`: everything is counted in the smallest dots.
    fn most(&self, at: (f64, f64), scale: f64, small: bool) -> &'a Screen {
        let common = |screen: &Screen| {
            let by = if small { self.least / screen.scale } else { 1.0 };
            let one = |at: f64, long: f64, (first, all): (i32, i32)| {
                (at + long * scale).min(f64::from(first) + f64::from(all) * by) - at.max(f64::from(first))
            };
            let across = one(at.0, self.size.0, (screen.place.x, screen.place.w));
            let down = one(at.1, self.size.1, (screen.place.y, screen.place.h));
            if across > 0.0 && down > 0.0 { across * down } else { across.min(0.0) + down.min(0.0) }
        };
        self.screens.iter().fold(self.first, |most, screen| if common(screen) > common(most) { screen } else { most })
    }

    /// For which screen the window is drawn and where its corner is, when its program asks for this place.
    fn lands(&self, asks: Point) -> (&'a Screen, Point) {
        let small = |own: i32| f64::from(own) * self.least / self.knows;
        let at = (small(asks.0), small(asks.1));
        // Windows looks twice: after it has made the window bigger, another screen can have most of it.
        let first = self.most(at, self.least, true);
        let (x, y) = self.real(at, first);
        let last = self.most((x.into(), y.into()), first.scale, false);
        (last, self.real(at, last))
    }

    /// How the window comes to this place, if it is drawn for a screen with this scale there. None: that cannot be.
    fn reach(&self, to: Point, scale: f64) -> Option<Goal> {
        let own = |to: i32, first: i32| {
            let small = f64::from(first) + f64::from(to - first) * self.least / scale;
            (small * self.knows / self.least).round() as i32
        };
        let near = |one: i32, two: i32| f64::from((one - two).abs()) <= scale / self.knows;
        self.screens.iter().filter(|screen| screen.scale == scale).find_map(|screen| {
            let asks = (own(to.0, screen.place.x), own(to.1, screen.place.y));
            let (there, lands) = self.lands(asks);
            let good = there.scale == scale && near(lands.0, to.0) && near(lands.1, to.1);
            good.then_some(Goal { to: (lands, Some(scale)), asks: Some(asks) })
        })
    }

    /// The best hidden place, or one at the end of all hidden places. `more`: so far beyond that end.
    fn best(&self, game: &Seen, layout: &Layout, scale: f64, more: i32) -> Option<Goal> {
        let ([(left, right), (top, bottom)], (x, y)) = (layout.free, (layout.under.x, layout.under.y));
        let ends = [(x, y), (left - more, y), (right + more, y), (x, top - more), (x, bottom + more)];
        // On a small screen it could be as big as all of that, and then no window of ours could hide it.
        let fits = |goal: &Goal| {
            let (x, y) = game.frame_at(goal.to.0);
            !layout::is_as_big(&Rect { x, y, ..game.frame }, self.screens)
        };
        let ways = ends.into_iter().skip(usize::from(more > 0));
        ways.filter_map(|at| self.reach(game.corner_at(at), scale)).find(fits)
    }
}

/// How a window of the game comes to this place. `to`: the corner of what one sees of it.
pub fn way(window: &Seen, screens: &[Screen], to: Point) -> Goal {
    let same = Desk::new(window, screens).and_then(|desk| desk.reach(window.corner_at(to), desk.now));
    let to = || window.corner_at(grown::nearest(window, screens, to));
    same.unwrap_or_else(|| Goal { to: (to(), window.drawn_for()), asks: None })
}

/// How a box goes along when `with`, the window where it belongs, goes to this `goal`. It shall stand so far beside that.
pub fn along(piece: &Seen, screens: &[Screen], (with, goal): (&Seen, &Goal), (x, y): Beside) -> Goal {
    let ((corner, scale), knows) = (goal.to, with.knows);
    match (goal.asks, Desk::new(piece, screens)) {
        (Some(asks), Some(desk)) if piece.knows == knows => {
            let asks = (asks.0 + x.round() as i32, asks.1 + y.round() as i32);
            let (screen, to) = desk.lands(asks);
            Goal { to: (to, Some(screen.scale)), asks: Some(asks) }
        }
        _ => {
            let dot = scale.zip(knows).map_or(1.0, |(scale, knows)| scale / knows);
            let one = |corner: i32, beside: f64| corner + (beside * dot).round() as i32;
            way(piece, screens, piece.frame_at((one(corner.0, x), one(corner.1, y))))
        }
    }
}

/// How a box comes below its `big` picture, or at least near it. `wished`: the corner of what one sees of it.
pub fn way_into(piece: &Seen, screens: &[Screen], wished: Point, big: &Rect) -> Goal {
    let inside = |times: f64| {
        let long = |long: i32| (f64::from(long) * times).round() as i32;
        let place = Rect::new(wished.0, wished.1, long(piece.frame.w), long(piece.frame.h));
        // One that Windows makes bigger can only stand at every second dot or so.
        let less = i32::from(piece.knows.is_some() && place.w + 2 <= big.w && place.h + 2 <= big.h);
        let room = Rect::new(big.x + less, big.y + less, big.w - 2 * less, big.h - 2 * less);
        (place.moved_into(&room), (long(piece.edge.0), long(piece.edge.1)))
    };
    let on_desk = |desk: Desk| {
        let scales = [desk.now].into_iter().chain(screens.iter().map(|screen| screen.scale));
        let mut ways = scales.filter_map(|scale| {
            let (place, edge) = inside(scale / desk.now);
            desk.reach((place.x + edge.0, place.y + edge.1), scale)
        });
        ways.next()
    };
    let plain = || {
        let place = inside(1.0).0;
        way(piece, screens, (place.x, place.y))
    };
    Desk::new(piece, screens).and_then(on_desk).unwrap_or_else(plain)
}

/// How the game's own window comes below ours. None: at none of the hidden places Windows lets it stand. `out`: then a part
/// of it may hang out of ours, and there is always an answer.
pub fn way_under(
    (family, layout): (&Family, &Layout),
    screens: &[Screen],
    wish: &Wish,
    moved: &Moved,
    out: bool,
) -> Option<Goal> {
    let plain = || way(&family.main, screens, (layout.under.x, layout.under.y));
    let Some(desk) = Desk::new(&family.main, screens) else { return Some(plain()) };
    let full = layout.frame.is_none();
    let drawn_for = |scale: f64| {
        let same = (scale == desk.now).then(|| (family.clone(), layout.clone()));
        let (family, layout) = same.or_else(|| {
            let family = drawn(family, &desk, scale);
            Layout::new(&family, screens, wish, moved).map(|layout| (family, layout))
        })?;
        (layout.frame.is_none() == full).then_some((scale, family.main, layout))
    };
    if full {
        // All of its picture has to be on one screen, so there it gets the size for that one.
        let goes = layout::of(screens, &family.main.frame).filter(|_| layout.under != family.main.frame);
        let there = goes.and_then(|screen| drawn_for(screen.scale));
        let goal = there.and_then(|(scale, game, layout)| desk.best(&game, &layout, scale, 0));
        return Some(goal.unwrap_or_else(plain));
    }
    // Its size only changes when it has to, otherwise ours would swell and shrink on the way over the border. But when all of
    // ours is on one screen, it is drawn for that one.
    let there = drawn_for(layout.screen.scale)
        .filter(|(.., layout)| layout.screen.place.common(&layout.window) == Some(layout.window));
    let scales = [desk.now, layout.screen.scale].into_iter().chain(screens.iter().map(|screen| screen.scale));
    let mut forms = there.into_iter().chain(scales.filter_map(drawn_for));
    if !out {
        return forms.find_map(|(scale, game, layout)| desk.best(&game, &layout, scale, 0));
    }
    let forms: Vec<_> = forms.collect();
    let beyond = |more: i32| forms.iter().find_map(|(scale, game, layout)| desk.best(game, layout, *scale, more));
    Some((0..=FAR / STEP).find_map(|n| beyond(n * STEP)).unwrap_or_else(plain))
}

/// How the game would look if Windows drew it for a screen with this scale. Its corner stays.
fn drawn(family: &Family, desk: &Desk, scale: f64) -> Family {
    let game = &family.main;
    let (x, y) = game.corner();
    let big = |real: i32| (f64::from(real) * scale / desk.now).round() as i32;
    let part = |part: &Rect| Rect::new(x + big(part.x - x), y + big(part.y - y), big(part.w), big(part.h));
    let (edge, inside) = ((big(game.edge.0), big(game.edge.1)), part(&game.inside));
    let (w, h) = ((desk.size.0 * scale).round() as i32, (desk.size.1 * scale).round() as i32);
    let frame = Rect::new(x - edge.0, y - edge.1, w + 2 * edge.0, h + edge.0);
    let own = (scale != desk.knows).then(|| Own::plain(scale / desk.knows, &inside));
    let main = Seen { frame, inside, edge, own, menu: game.menu.as_ref().map(part), ..game.clone() };
    Family { main, area: part(&family.area), pieces: Vec::new(), film: None }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use shiocore::WindowSize;

    use super::*;
    use crate::engine::boxes::Boxes;

    const LEFT: bool = true;
    const RIGHT: bool = false;

    /// Two screens as in the test computer.
    fn screens((one, two): (f64, f64), left: bool) -> [Screen; 2] {
        let screen = |place: Rect, scale: f64| {
            let room = Rect { h: place.h - (48.0 * scale) as i32, ..place };
            Screen { place, room, scale, ..Screen::default() }
        };
        let (x, y) = if left { (-2560, -200) } else { (1920, 120) };
        [screen(Rect::new(0, 0, 1920, 1080), one), screen(Rect::new(x, y, 2560, 1440), two)]
    }

    /// An old game on a desktop with 100 %, with all of its window so big.
    fn game((w, h): (i32, i32)) -> Family {
        let (frame, inside) = (Rect::new(307, 200, w - 14, h - 7), Rect::new(308, 251, w - 16, h - 59));
        let main = Seen { frame, inside, edge: (-7, 0), knows: Some(1.0), ..Seen::default() };
        Family { area: Rect::new(308, 231, w - 16, h - 39), main, pieces: Vec::new(), film: None }
    }

    /// The same one after it was moved.
    fn moved_to(family: &Family, screens: &[Screen], scale: f64, to: Point) -> Family {
        let mut family = drawn(family, &Desk::new(&family.main, screens).unwrap(), scale);
        let corner = family.main.corner();
        let (x, y) = (to.0 - corner.0, to.1 - corner.1);
        for part in [&mut family.main.frame, &mut family.main.inside, &mut family.area] {
            (part.x, part.y) = (part.x + x, part.y + y);
        }
        family
    }

    /// How Windows draws a window after its program has asked for this place.
    fn stands(window: &Family, screens: &[Screen], asks: Point) -> Family {
        let (screen, lands) = Desk::new(&window.main, screens).unwrap().lands(asks);
        let mut family = moved_to(window, screens, screen.scale, lands);
        family.main.begins = asks;
        family
    }

    fn pairs() -> impl Iterator<Item = ((f64, f64), bool)> {
        let all = [(1.0, 1.25), (1.0, 1.5), (1.25, 1.0), (1.25, 1.5), (1.5, 1.0), (1.5, 1.25)];
        all.into_iter().flat_map(|scales| [(scales, LEFT), (scales, RIGHT)])
    }

    #[test]
    fn a_question_goes_along_with_the_game() {
        for ((scales, left), (x, y)) in
            pairs().flat_map(|pair| [(20, 40), (540, 300), (1060, 600)].map(|at| (pair, at)))
        {
            let screens = screens(scales, left);
            let both = |asks: Point, question: Point| {
                let mut family = stands(&game((1296, 779)), &screens, asks);
                family.pieces = vec![stands(&game((208, 159)), &screens, question).main];
                family
            };
            // In the dots of the game, counted from the corner of its window.
            let seen = |family: &Family| {
                let (place, corner, big) =
                    (family.place(&family.pieces[0]), family.main.corner(), family.main.drawn_for());
                [place.x - corner.0, place.y - corner.1, place.w, place.h].map(|real| f64::from(real) / big.unwrap())
            };
            for (from, to) in (0..60).map(|n| ((300 + n * 7, 200), (n * 97 - 2300, 150 + n))) {
                let before = both(from, (from.0 + x, from.1 + y));
                let goal = way(&before.main, &screens, to);
                let Some(asks) = goal.asks else { continue };
                let question = &before.pieces[0];
                let question = along(question, &screens, (&before.main, &goal), before.beside(question));
                let after = both(asks, question.asks.unwrap());
                assert_eq!((after.main.stand(), after.pieces[0].stand()), (goal.to, question.to));
                let near = seen(&before).into_iter().zip(seen(&after)).all(|(one, two)| (one - two).abs() <= 1.5);
                assert!(near, "{scales:?} {left} {to:?}: {:?} {:?}", seen(&before), seen(&after));
            }
        }
    }

    /// Windows does each step only some time after we asked, and meanwhile we ask for the next one.
    #[test]
    fn a_question_keeps_its_place_however_late_windows_is() {
        let mut dice = 7u32;
        let mut roll = move |sides: u32| {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((dice >> 16) % sides) as i32
        };
        // On a desktop with one scale the program and Windows count the same.
        let plain = |window: Family| Family { main: Seen { id: 1, knows: None, ..window.main }, ..window };
        for scales in [None, Some((1.0, 1.25)), Some((1.0, 1.5)), Some((1.5, 1.0)), Some((1.25, 1.5))] {
            let screens = screens(scales.unwrap_or((1.0, 1.0)), RIGHT);
            let moves = |window: &Family, goal: &Goal| match goal.asks {
                Some(asks) => stands(window, &screens, asks),
                None => {
                    let ((x, y), from) = (goal.to.0, window.main.corner());
                    let mut window = window.clone();
                    (window.main.frame.x, window.main.frame.y) =
                        (window.main.frame.x + x - from.0, window.main.frame.y + y - from.1);
                    window
                }
            };
            let begin = |size: Point, asks: Point| match scales {
                Some(_) => stands(&game(size), &screens, asks),
                None => moves(&plain(game(size)), &Goal { to: (asks, None), asks: None }),
            };
            let mut all = [begin((976, 579), (300, 200)), begin((208, 159), (900, 520))];
            let (mut boxes, mut steps, mut sent) = (Boxes::default(), VecDeque::new(), None);
            let (mut belongs, mut pulled) = (None, false);
            for n in 0..3000 {
                for _ in 0..if n % 50 == 49 { 99 } else { roll(4) } {
                    let Some((which, goal)): Option<(usize, Goal)> = steps.pop_front() else { break };
                    all[which] = moves(&all[which], &goal);
                }
                let family = Family { pieces: vec![all[1].main.clone()], ..all[0].clone() };
                let (game, question) = (&family.main, &family.pieces[0]);
                boxes.look(&family, 0, sent.is_some_and(|sent| sent != game.corner()), pulled);
                pulled = false;
                let (shown, real) = (boxes.shown(question.id).unwrap(), family.beside(question));
                let (x, y) = *belongs.get_or_insert(shown);
                assert!((shown.0 - x).abs() + (shown.1 - y).abs() < 0.001, "{scales:?} {n}: {shown:?}, not {x} {y}");
                if steps.is_empty() {
                    let goes = boxes.goes(question.id);
                    assert!(
                        (goes.0 - real.0).abs().max((goes.1 - real.1).abs()) <= 1.0,
                        "{scales:?} {n}: {real:?} {goes:?}"
                    );
                }
                match roll(5) {
                    // Our window goes on, and the game's one below it.
                    0..3 => {
                        let goal = way(game, &screens, (200 + n + roll(40), 150 + roll(300)));
                        if goal.asks.is_none() == scales.is_none() {
                            let along = along(question, &screens, (game, &goal), boxes.goes(question.id));
                            boxes.went_along(question.id, along.to);
                            steps.extend([(0, goal), (1, along)]);
                            sent = Some(goal.to.0);
                        }
                    }
                    // The question goes below its picture.
                    3 if steps.is_empty() && boxes.may_hide(question.id) => {
                        let at = (question.frame.x + roll(200) - 100, question.frame.y + roll(200) - 100);
                        let goal = way(question, &screens, at);
                        if goal.asks.is_none() == scales.is_none() {
                            boxes.hidden(question.id, goal.to, family.beside_at(question, goal.to, goal.asks));
                            steps.push_back((1, goal));
                        }
                    }
                    // The player moves it themselves, by some dots of the game.
                    _ if steps.is_empty() => {
                        let asks = match scales {
                            Some(_) => Goal {
                                asks: Some((question.begins.0 + 12, question.begins.1)),
                                ..way(question, &screens, (0, 0))
                            },
                            None => Goal { to: ((question.corner().0 + 12, question.corner().1), None), asks: None },
                        };
                        let after = moves(&all[1], &asks);
                        let family = Family { pieces: vec![after.main.clone()], ..family.clone() };
                        let went = family.beside(&after.main).0 - real.0;
                        belongs = Some((x + went, y + family.beside(&after.main).1 - real.1));
                        (all[1], pulled) = (after, true);
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn a_question_goes_below_its_big_picture() {
        for ((scales, left), y) in pairs().flat_map(|pair| [140, 480, 650].map(|y| (pair, y))) {
            let screens = screens(scales, left);
            for big in (-2560..4000).step_by(61).map(|x| Rect::new(x, y, 480, 360)) {
                let one = screens.iter().any(|screen| screen.place.common(&big) == Some(big));
                let mut question = stands(&game((208, 159)), &screens, (700, 500));
                for step in 0.. {
                    let now = &question.main;
                    let goal = way_into(now, &screens, (now.frame.x, now.frame.y), &big);
                    if goal.to == now.stand() {
                        break;
                    }
                    let Some(asks) = goal.asks else { break };
                    assert!(step < 3, "{scales:?} {left} {big:?}: it does not come to rest");
                    question = stands(&question, &screens, asks);
                }
                // Over the border there is not always such a place.
                let hidden = question.main.frame.common(&big) == Some(question.main.frame);
                assert!(hidden || !one, "{scales:?} {left} {big:?}: {:?}", question.main.frame);
            }
        }
    }

    /// Some of the measured places, a few of every kind.
    #[test]
    fn a_window_lands_where_windows_puts_it() {
        type Case = ((f64, f64), bool, (i32, i32), Point, f64, Point);
        let measured: [Case; 31] = [
            ((1.0, 1.25), LEFT, (1296, 779), (-1125, 17), 1.0, (-1125, 17)),
            ((1.0, 1.25), LEFT, (1296, 779), (-900, 180), 1.25, (-485, 275)),
            ((1.0, 1.25), LEFT, (1296, 779), (-225, 17), 1.0, (-225, 17)),
            ((1.0, 1.25), LEFT, (1296, 779), (-1425, 180), 1.25, (-1141, 275)),
            ((1.0, 1.5), RIGHT, (1296, 779), (420, 137), 1.0, (420, 137)),
            ((1.0, 1.5), RIGHT, (1296, 779), (1620, 137), 1.5, (1470, 146)),
            ((1.25, 1.0), RIGHT, (1296, 779), (1245, 300), 1.25, (1556, 375)),
            ((1.25, 1.0), RIGHT, (1296, 779), (1020, 137), 1.0, (1020, 137)),
            ((1.25, 1.0), RIGHT, (1296, 779), (420, 137), 1.25, (525, 171)),
            ((1.25, 1.0), RIGHT, (1296, 779), (1545, 137), 1.0, (1545, 137)),
            ((1.25, 1.5), RIGHT, (1296, 779), (120, 300), 1.25, (150, 375)),
            ((1.25, 1.5), RIGHT, (1296, 779), (1395, 137), 1.5, (1708, 182)),
            ((1.25, 1.75), RIGHT, (1296, 779), (645, 137), 1.25, (806, 171)),
            ((1.25, 1.75), RIGHT, (1296, 779), (1620, 300), 1.75, (2067, 477)),
            ((1.25, 1.75), LEFT, (1296, 779), (-1125, 17), 1.25, (-1406, 21)),
            ((1.25, 1.75), LEFT, (1296, 779), (-750, 17), 1.75, (-288, 110)),
            ((1.25, 1.75), LEFT, (1296, 779), (-75, 17), 1.25, (-94, 21)),
            ((1.25, 1.75), LEFT, (1296, 779), (-1650, 17), 1.75, (-1863, 110)),
            ((1.5, 1.0), LEFT, (1296, 736), (-600, 180), 1.5, (-900, 270)),
            ((1.5, 1.0), LEFT, (1296, 736), (-150, 180), 1.5, (-225, 270)),
            ((1.5, 1.0), LEFT, (1296, 736), (-1125, 17), 1.0, (-1125, 17)),
            ((1.5, 1.25), LEFT, (1296, 779), (-600, 180), 1.5, (-900, 270)),
            ((1.5, 1.25), LEFT, (1296, 779), (-375, 17), 1.5, (-563, 26)),
            ((1.5, 1.25), LEFT, (1296, 779), (-825, 17), 1.25, (-1031, 21)),
            ((1.75, 1.25), RIGHT, (1296, 779), (720, 300), 1.75, (1260, 525)),
            ((1.75, 1.25), RIGHT, (1296, 779), (345, 300), 1.25, (431, 375)),
            ((1.75, 1.25), RIGHT, (1296, 779), (45, 137), 1.75, (79, 240)),
            ((1.75, 1.25), RIGHT, (1296, 779), (870, 300), 1.25, (1087, 375)),
            ((1.75, 1.25), LEFT, (1296, 779), (-600, 180), 1.75, (-1050, 315)),
            ((1.75, 1.25), LEFT, (1296, 779), (-225, 180), 1.75, (-394, 315)),
            ((1.75, 1.25), LEFT, (1296, 779), (-1575, 17), 1.25, (-1969, 21)),
        ];
        for (scales, left, size, asks, scale, to) in measured {
            let (screens, family) = (screens(scales, left), game(size));
            let desk = Desk::new(&family.main, &screens).unwrap();
            let (screen, lands) = desk.lands(asks);
            assert_eq!((screen.scale, lands), (scale, to), "{scales:?} {left} {asks:?}");
            // And the way back.
            let goal = Goal { to: (to, Some(scale)), asks: Some(asks) };
            assert_eq!(desk.reach(to, scale), Some(goal), "{scales:?} {left} {asks:?}");
            // The size is the same one, however big the window is drawn now.
            let there = moved_to(&family, &screens, scale, to);
            assert_eq!(Desk::new(&there.main, &screens).unwrap().size, desk.size);
            assert_eq!(way(&there.main, &screens, (there.main.frame.x, there.main.frame.y)).to.0, to);
        }
    }

    /// It stands on both screens and is drawn for the one with the bigger desktop. On the other one it would be too big then.
    #[test]
    fn a_game_gets_the_size_for_its_screen() {
        let screens = screens((1.25, 1.75), LEFT);
        let family = moved_to(&game((1296, 779)), &screens, 1.75, (-402, 150));
        assert_eq!((family.main.frame.w, layout::of(&screens, &family.main.frame).unwrap().scale), (2244, 1.25));
        assert!(layout::is_as_big(&family.main.frame, &screens) && !layout::fills(&family.main, &screens));
        for full_screen in [true, false] {
            let wish = Wish { on: true, full_screen, ..Wish::default() };
            let layout = Layout::new(&family, &screens, &wish, &Moved::default()).unwrap();
            assert_eq!(layout.frame.is_none(), full_screen);
            let goal = way_under((&family, &layout), &screens, &wish, &Moved::default(), false).unwrap();
            assert_eq!(goal.to.1, Some(1.25), "{full_screen}");
            let there = stands(&family, &screens, goal.asks.unwrap());
            assert_eq!(there.area.common(&screens[0].place), Some(there.area), "{full_screen}");
            // Then it stays there.
            let layout = Layout::new(&there, &screens, &wish, &Moved::default()).unwrap();
            let goal = way_under((&there, &layout), &screens, &wish, &Moved::default(), false).unwrap();
            assert_eq!((goal.to, layout.frame.is_none()), (there.main.stand(), full_screen));
        }
    }

    #[test]
    fn nothing_changes_for_others() {
        let (same, two) = (screens((1.5, 1.5), RIGHT), screens((1.0, 1.5), RIGHT));
        let (old, new) = (game((1296, 779)).main, Seen { knows: None, ..game((1296, 779)).main });
        for (window, screens) in [(&old, &same), (&new, &two)] {
            let to = ((1693, 300), window.drawn_for());
            assert_eq!(way(window, screens, (1700, 300)), Goal { to, asks: None });
        }
    }

    /// The player holds the bar of our window and drags it over the border and back. The answer: how often the game's own
    /// window changed its size, and at how many places it could not be hidden.
    fn drags(scales: (f64, f64), left: bool, own: (i32, i32), size: WindowSize, across: f64) -> [(usize, usize); 2] {
        let screens = screens(scales, left);
        let wish = Wish { on: true, full_screen: false, window: size, ..Wish::default() };
        let mut family = moved_to(&game(own), &screens, scales.0, (400, 300));
        // The hand goes from the middle of the one screen to the middle of the other one.
        let hand = |n: i32| if left { 960 - 2240 * n / 224 } else { 960 + 2240 * n / 224 };
        let mut go = |n: i32| {
            let moved = Moved { at: Some((hand(n), 200)), hold: Some((across, 12.0)), ..Moved::default() };
            let moved = Moved { loose: Some(size), ..moved };
            for step in 0.. {
                let layout = Layout::new(&family, &screens, &wish, &moved).unwrap();
                let Some(goal) = way_under((&family, &layout), &screens, &wish, &moved, false) else {
                    // Then it stays where it is, and one sees it.
                    assert!(way_under((&family, &layout), &screens, &wish, &moved, true).is_some());
                    return (family.main.drawn_for(), false);
                };
                if goal.to == family.main.stand() {
                    let game = &family.main.frame;
                    assert_eq!(game.common(&layout.window), Some(*game), "{scales:?} {left} {size:?} {n}");
                    return (family.main.drawn_for(), true);
                }
                assert!(step < 2, "{scales:?} {left} {size:?} {n}: it does not come to rest");
                let (screen, lands) = Desk::new(&family.main, &screens).unwrap().lands(goal.asks.unwrap());
                assert_eq!((lands, Some(screen.scale)), goal.to);
                family = moved_to(&family, &screens, screen.scale, lands);
            }
            unreachable!()
        };
        let mut way = |all: Vec<i32>, end: f64| {
            let seen: Vec<_> = all.into_iter().map(&mut go).collect();
            // Held in its middle, all of ours is on the other screen at last.
            assert!(across != 0.5 || seen.last() == Some(&(Some(end), true)), "{scales:?} {left} {size:?}");
            let changes = seen.windows(2).filter(|two| two[0].0 != two[1].0).count();
            (changes, seen.iter().filter(|(_, hidden)| !hidden).count())
        };
        [way((0..=224).collect(), scales.1), way((0..=224).rev().collect(), scales.0)]
    }

    #[test]
    fn the_games_window_changes_once_on_the_way_and_nobody_sees_it() {
        let (small, usual) = ((976, 579), (1296, 779));
        let pairs = [(1.0, 1.25), (1.0, 1.5), (1.25, 1.0), (1.25, 1.5), (1.5, 1.0), (1.5, 1.25)];
        // At 150 % the usual game is as big as the first screen, so it cannot begin there.
        let all = pairs.into_iter().flat_map(|pair| [(pair, small), (pair, usual)]);
        for (scales, own) in all.filter(|(scales, own)| scales.0 < 1.5 || *own == small) {
            for (left, across) in
                [LEFT, RIGHT].into_iter().flat_map(|left| [0.1, 0.5, 0.9].map(|across| (left, across)))
            {
                for size in [WindowSize::Auto, WindowSize::Wide(1), WindowSize::Wide(1500)] {
                    let ways = drags(scales, left, own, size, across);
                    let case = format!("{scales:?} {left} {own:?} {size:?} {across}: {ways:?}");
                    // Only once, but a few places on the way back can be reached with the other size only.
                    assert!(ways.iter().all(|(changes, _)| *changes <= 2), "{case}");
                    // Without a hidden place it stays where it is. That is so where ours is hardly bigger than the game's own
                    // one, and in front of a screen that the game would fill.
                    let fills = own == usual && scales.1 == 1.5;
                    let most = if fills {
                        50
                    } else if size == WindowSize::Wide(1) {
                        20
                    } else {
                        1
                    };
                    assert!(ways.iter().all(|(_, seen)| *seen <= most), "{case}");
                }
            }
        }
    }
}
