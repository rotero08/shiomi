//! Where the boxes of a game are shown, and where the real ones stand. When one would see a real one beside our picture, it
//! has to go below its own picture, and that one stays where it is. When the game's window moves, its boxes go along. Windows
//! does all that a little later, so more than one step can be on its way. Only numbers here.
use std::collections::HashMap;

use super::{
    family::{self, Beside, Family},
    seen::{Id, Stand},
    typing,
};

/// Some programs always put their box back. After so many times it stays there.
const TIMES: u32 = 12;
/// Windows rounds the places of old programs, so that much is no movement.
const ROUND: f64 = 1.0;
/// So many places are remembered for a box that does not go there.
const WAY: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Boxes(HashMap<Id, Known>);

/// All places beside the corner of the game's window.
#[derive(Clone, Debug, PartialEq)]
struct Known {
    /// Where the player sees it.
    shown: Beside,
    /// Where the real one stands, or will stand soon.
    goes: Beside,
    /// Where it was the last time.
    seen: Beside,
    /// There too, as Windows counts, and then everywhere we have sent it after that.
    way: Vec<Stand>,
    /// How often somebody else had moved it before we hid it.
    times: u32,
    last: Option<Stand>,
}

impl Boxes {
    /// Every look at the desktop goes through here. `front`: the window with the keyboard. `moving`: the game's own window
    /// is still on its way. `pulled`: the player holds a button, so perhaps they pull at a box.
    pub fn look(&mut self, family: &Family, front: Id, moving: bool, pulled: bool) {
        self.0.retain(|id, _| family.pieces.iter().any(|piece| piece.id == *id));
        for piece in &family.pieces {
            let (seen, stand) = (family.beside(piece), piece.stand());
            if let Some(known) = self.0.get_mut(&piece.id) {
                known.look(seen, stand, moving, pulled);
                continue;
            }
            // The next part of a menu opens beside the part before it, and that one may have been moved.
            let mut menus =
                family.pieces.iter().filter(|_| family::is_menu(piece)).filter(|piece| family::is_menu(piece));
            let shown = less(seen, menus.find_map(|menu| self.moved(menu.id)).unwrap_or_default());
            let known = Known { shown, goes: seen, seen, way: vec![stand], times: 0, last: None };
            self.0.insert(piece.id, known);
        }
        // Letters that are only half typed belong to the window in which they stand.
        let by = self.moved(front).unwrap_or_default();
        for letters in family.pieces.iter().filter(|piece| typing::is_letters(piece)) {
            if let Some(known) = self.0.get_mut(&letters.id) {
                known.shown = less(known.seen, by);
            }
        }
    }

    /// So far the real one stands from where one sees it.
    fn moved(&self, id: Id) -> Option<Beside> {
        self.0.get(&id).map(|known| less(known.seen, known.shown))
    }

    /// Where the player sees it.
    pub fn shown(&self, id: Id) -> Option<Beside> {
        self.0.get(&id).map(|known| known.shown)
    }
    /// Where the real one stands, or will stand soon.
    pub fn goes(&self, id: Id) -> Beside {
        self.0.get(&id).map(|known| known.goes).unwrap_or_default()
    }

    /// Is one of them on its way?
    pub fn are_moving(&self) -> bool {
        self.0.values().any(|known| known.way.len() > 1)
    }
    /// May we hide it? Not while it is on its way, and not when somebody always puts it back.
    pub fn may_hide(&self, id: Id) -> bool {
        self.0.get(&id).is_some_and(|known| known.way.len() == 1 && known.times < TIMES)
    }

    /// We have sent it there, below its picture or with the box in which it stands.
    pub fn hidden(&mut self, id: Id, to: Stand, goes: Beside) {
        let Some(known) = self.0.get_mut(&id) else { return };
        known.times += u32::from(known.last.as_ref() != known.way.first());
        known.goes = goes;
        known.send(to);
    }
    /// We have sent it there together with the game.
    pub fn went_along(&mut self, id: Id, to: Stand) {
        if let Some(known) = self.0.get_mut(&id) {
            known.send(to);
        }
    }
}

impl Known {
    fn send(&mut self, to: Stand) {
        self.way.truncate(WAY);
        self.way.push(to);
        self.last = Some(to);
    }

    fn look(&mut self, seen: Beside, stand: Stand, moving: bool, pulled: bool) {
        let (sent, at) = (self.way.len() > 1, self.way.iter().rposition(|place| *place == stand));
        match at {
            Some(n) => drop(self.way.drain(..n)),
            None => self.way = vec![stand],
        }
        if !sent || at.is_none() {
            // Somebody else has moved it, or the game's window without it. The hand counts from where it has seen the box.
            let by = less(seen, if sent && !pulled { self.goes } else { self.seen });
            if pulled {
                (self.shown, self.goes) = (more(self.shown, by), seen);
            } else if by.0.abs().max(by.1.abs()) > ROUND {
                // Its program says where it belongs, for example back to its old place.
                (self.shown, self.goes) = (seen, seen);
            }
        }
        // It is there before the game. As soon as that comes too, it stands where it should.
        let early = sent && moving && self.way.len() == 1;
        self.seen = if early { self.goes } else { seen };
    }
}

fn less(one: Beside, two: Beside) -> Beside {
    (one.0 - two.0, one.1 - two.1)
}
fn more(one: Beside, two: Beside) -> Beside {
    (one.0 + two.0, one.1 + two.1)
}

#[cfg(test)]
mod tests {
    use shiocore::Rect;

    use super::*;
    use crate::engine::seen::{Point, Seen};

    fn piece(id: Id, class: &str, (x, y): Point) -> Seen {
        let place = Rect::new(x, y, 200, 100);
        Seen { id, class: class.into(), frame: place, inside: place, ..Seen::default() }
    }

    /// The game's window at 100, 100 and these boxes.
    fn family(pieces: &[Seen]) -> Family {
        let place = Rect::new(100, 100, 1280, 720);
        let main = Seen { id: 1, frame: place, inside: place, ..Seen::default() };
        Family { area: place, main, pieces: pieces.to_vec(), film: None }
    }

    #[test]
    fn a_box_stays_where_the_player_sees_it() {
        let mut boxes = Boxes::default();
        let look = |boxes: &mut Boxes, at: Point, pulled: bool| {
            boxes.look(&family(&[piece(5, "#32770", at)]), 0, false, pulled);
            (boxes.shown(5).unwrap(), boxes.goes(5), boxes.may_hide(5))
        };
        assert_eq!(look(&mut boxes, (1300, 700), false), ((1200.0, 600.0), (1200.0, 600.0), true));
        boxes.hidden(5, ((1200, 650), None), (1100.0, 550.0));
        assert!(boxes.are_moving());
        let on_its_way = look(&mut boxes, (1300, 700), false);
        assert_eq!(on_its_way, ((1200.0, 600.0), (1100.0, 550.0), false));
        assert_eq!(look(&mut boxes, (1200, 650), false), ((1200.0, 600.0), (1100.0, 550.0), true));
        // The player pulls at it. After that its program puts it to another place.
        assert_eq!(look(&mut boxes, (1210, 645), true), ((1210.0, 595.0), (1110.0, 545.0), true));
        assert_eq!(look(&mut boxes, (400, 300), false), ((300.0, 200.0), (300.0, 200.0), true));
        // The last step of the hand comes after we have sent it below its picture.
        boxes.hidden(5, ((380, 280), None), (280.0, 180.0));
        assert_eq!(look(&mut boxes, (430, 310), true), ((330.0, 210.0), (330.0, 210.0), true));
        // It is not there any more.
        boxes.look(&family(&[]), 0, false, false);
        assert_eq!((boxes.shown(5), boxes.may_hide(5)), (None, false));
    }

    #[test]
    fn a_box_that_is_always_put_back_stays_there_at_last() {
        let mut boxes = Boxes::default();
        let mut times = 0;
        while times < 100 {
            boxes.look(&family(&[piece(5, "#32770", (1300, 700))]), 0, false, false);
            if !boxes.may_hide(5) {
                break;
            }
            times += 1;
            boxes.hidden(5, ((1200, 650), None), (1100.0, 550.0));
            boxes.look(&family(&[piece(5, "#32770", (1200, 650))]), 0, false, false);
        }
        assert_eq!(times, TIMES);
        assert_eq!(boxes.shown(5), Some((1200.0, 600.0)));
    }

    #[test]
    fn menus_and_letters_belong_to_the_box_where_they_begin() {
        let mut boxes = Boxes::default();
        let (menu, name) = (piece(5, "#32768", (1300, 700)), piece(6, "#32770", (900, 700)));
        boxes.look(&family(&[menu, name]), 0, false, false);
        boxes.hidden(5, ((1200, 700), None), (1100.0, 600.0));
        boxes.hidden(6, ((900, 600), None), (800.0, 500.0));
        let (menu, name) = (piece(5, "#32768", (1200, 700)), piece(6, "#32770", (900, 600)));
        boxes.look(&family(&[menu.clone(), name.clone()]), 6, false, false);
        // The second menu and the letters open beside the real ones.
        let (part, letters) = (piece(7, "#32768", (1400, 720)), piece(8, "MSCTFIME Composition", (950, 640)));
        boxes.look(&family(&[letters, part, menu, name]), 6, false, false);
        assert_eq!(boxes.shown(7), Some((1400.0, 620.0)));
        assert_eq!(boxes.shown(8), Some((850.0, 640.0)));
    }

    /// Windows works through one row for each program, but a box can belong to another program than the game.
    #[test]
    fn a_box_can_be_there_before_the_game() {
        let mut boxes = Boxes::default();
        let with = |by: i32, at: Point| {
            let mut all = family(&[piece(5, "#32770", at)]);
            all.main.frame.x += by;
            all
        };
        boxes.look(&with(0, (600, 400)), 0, false, false);
        boxes.went_along(5, ((650, 400), None));
        boxes.look(&with(0, (650, 400)), 0, true, false);
        assert_eq!(boxes.shown(5), Some((500.0, 300.0)));
        boxes.look(&with(50, (650, 400)), 0, false, false);
        assert_eq!((boxes.shown(5), boxes.goes(5)), (Some((500.0, 300.0)), (500.0, 300.0)));
        // Here it never came to the place where we had sent it, because its program put it elsewhere.
        boxes.went_along(5, ((700, 400), None));
        boxes.look(&with(100, (690, 400)), 0, false, false);
        assert_eq!((boxes.shown(5), boxes.goes(5)), (Some((490.0, 300.0)), (490.0, 300.0)));
    }
}
