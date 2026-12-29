//! Where the game's own window stands below ours. Nobody may see it there. And every dot of the game that the player sees
//! has to be really on the screen, because the pointer can only go there. Only numbers here.
use shiocore::Rect;
use shiocore_engine::frame::Frame;

/// From the first to the last place where a window can begin.
pub type Free = (i32, i32);

/// One direction, across or down. Each pair is a beginning and a length.
struct Side {
    ours: (i32, i32),
    picture: (i32, i32),
    /// Where the pointer can be, and no taskbar is.
    room: (i32, i32),
    game: (i32, i32),
    /// The part of the game's window that our picture shows.
    area: (i32, i32),
}

fn end((start, long): (i32, i32)) -> i32 {
    start + long
}
/// If there is no place between the two, then half way between them.
pub fn kept(at: i32, (first, last): Free) -> i32 {
    if first > last { (first + last) / 2 } else { at.clamp(first, last) }
}

/// Across and down.
fn sides(frame: &Frame, game: &Rect, area: &Rect, room: &Rect) -> [Side; 2] {
    let (ours, picture) = (&frame.outer, &frame.picture);
    let across = |rect: &Rect| (rect.x, rect.w);
    let down = |rect: &Rect| (rect.y, rect.h);
    let side = |one: &dyn Fn(&Rect) -> (i32, i32)| Side {
        ours: one(ours),
        picture: one(picture),
        room: one(room),
        game: one(game),
        area: one(area),
    };
    [side(&across), side(&down)]
}

impl Side {
    /// `beside`: Windows can put the window so many dots beside the wished place.
    fn free(&self, beside: i32) -> Free {
        let first = self.ours.0 + beside;
        let last = (end(self.ours) - self.game.1 - beside).max(first);
        let (from, to) = (self.picture.0.max(self.room.0), end(self.picture).min(end(self.room)) - 1);
        if from > to {
            // Nothing is seen of the picture.
            return (first, last);
        }
        // This dot of our picture, counted from the beginning of the game's window.
        let dot = |at: i32| {
            let part = (f64::from(at - self.picture.0) + 0.5) / f64::from(self.picture.1.max(1));
            self.area.0 - self.game.0 + (part * f64::from(self.area.1)) as i32
        };
        let (least, most) = (self.room.0 - dot(from) + beside, end(self.room) - 1 - dot(to) - beside);
        // To be hidden counts more.
        (least.clamp(first, last), most.clamp(first, last))
    }

    /// In the middle below ours, and if possible all of it in this room.
    fn best(&self, room: (i32, i32), beside: i32) -> i32 {
        let middle = self.ours.0 + (self.ours.1 - self.game.1) / 2;
        let inside = (room.0, end(room) - self.game.1);
        kept(if inside.0 <= inside.1 { kept(middle, inside) } else { middle }, self.free(beside))
    }
}

/// Where the game's window can go, across and down. `area`: the part of it that our picture shows. `room`: of all screens
/// where our picture is.
pub fn free(frame: &Frame, game: &Rect, area: &Rect, room: &Rect, beside: i32) -> [Free; 2] {
    sides(frame, game, area, room).map(|side| side.free(beside))
}

/// The best place for it. It does not follow every small step of ours, only when it comes near the edge. `here`: the room
/// of the screen where our window belongs.
pub fn place(frame: &Frame, game: &Rect, area: &Rect, (here, room): (&Rect, &Rect), beside: i32) -> Rect {
    let sides = sides(frame, game, area, room);
    let best = [sides[0].best((here.x, here.w), beside), sides[1].best((here.y, here.h), beside)];
    let stays = sides.iter().zip(best).all(|(side, best)| {
        let ((first, last), at) = (side.free(0), side.game.0);
        // Two dots do no harm even where there is hardly any room, as long as the window is still hidden.
        let near = (best - at).abs() <= ((side.ours.1 - side.game.1) / 4).max(2);
        near && first <= at && at <= last
    });
    if stays { *game } else { Rect { x: best[0], y: best[1], ..*game } }
}
