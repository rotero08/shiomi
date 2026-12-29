//! Which windows on the desktop belong to the game, and how they stand on its picture. Only decisions, so all of it can
//! be tested without a desktop.
use shiocore::Rect;

use crate::windows::SMALLEST;
use shiocore_engine::bars::{BAR, CLOSE, with_bar};

/// A list of suggestions often hangs under the last line of a window, just outside of it.
const NEAR: i32 = 100;
/// Programs that help with typing Japanese and other languages. Their lists belong to the game that is typed into.
const HELPERS: [&str; 5] = ["fcitx", "ibus", "mozc", "scim", "uim"];

/// One window as the X server shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub id: u32,
    /// What stands on the X server's screen for it: itself, or the frame that the desktop has put it into.
    pub outer: u32,
    /// Its inside, on the X server's screen.
    pub place: Rect,
    /// All windows of one game have the same.
    pub class: String,
    /// What the program calls this window. For Windows games it is the name of their file.
    pub name: String,
    pub title: String,
    /// The window that this one is a box of. 0: it stands for itself.
    pub owner: u32,
    /// The desktop does not look after it: menus, hints, lists of suggestions.
    pub free: bool,
    /// It cannot be seen, it only catches the mouse.
    pub input_only: bool,
    /// The player put it away into the task bar.
    pub small: bool,
    pub full: bool,
    /// The frame that the desktop draws around it, in dots: left, right, top, bottom.
    pub frame: [i32; 4],
    /// When the desktop is asked to put it somewhere, its inside begins so far beside that place.
    pub beside: (i32, i32),
    /// A panel or the picture behind everything.
    pub desktop: bool,
    /// The number of its process. 0: nobody knows it.
    pub program: u32,
    /// It is a box, but for the X server it lies below its window, see `in_order`.
    pub below: bool,
}

/// All windows of the game that matter now.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// The game's picture.
    pub main: Seen,
    /// What stands on it, from the bottom to the top.
    pub pieces: Vec<Piece>,
    /// The game does not let the pointer out of this place.
    pub kept: Option<Rect>,
    /// That place is the whole screen. Wine does this by itself, as soon as a window is so big and was clicked. So it
    /// says nothing about the game.
    pub kept_on_screen: bool,
    /// The window that keeps it there. Nobody sees it.
    keeper: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub id: u32,
    pub title: String,
    pub real: Rect,
    /// Where the X server has it. While all of them go along with the mouse, one can come a moment after the others.
    seen: Rect,
    /// Where it is drawn. What hangs out of the picture is moved into it.
    pub place: Rect,
    /// It gets a title bar from us, because the desktop's own frame cannot be seen.
    pub bar: bool,
    pub free: bool,
    /// The X server does not tell it that the pointer is over it.
    below: bool,
}

/// What is at one point of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Under {
    /// A window, and how far away from the drawn one the real one is.
    Window { id: u32, shift: (i32, i32), free: bool },
    /// The title bar of a box. `close`: its X.
    Bar { id: u32, close: bool },
}

impl Seen {
    /// With the desktop's frame.
    pub fn whole(&self) -> Rect {
        let [left, right, top, bottom] = self.frame;
        let Rect { x, y, w, h } = self.place;
        Rect::new(x - left, y - top, w + left + right, h + top + bottom)
    }
    fn can_be_picture(&self) -> bool {
        let big = self.place.w > SMALLEST && self.place.h > SMALLEST;
        !self.free && !self.input_only && !self.desktop && (big || self.small)
    }
}

/// The player could choose it as a game.
pub fn stands_alone(all: &[Seen], window: &Seen) -> bool {
    window.can_be_picture() && owner(all, window).is_none()
}

/// The window that this one is a box of. Some games hang their real window on a hidden one of a single dot, that one
/// does not count.
fn owner<'a>(all: &'a [Seen], window: &Seen) -> Option<&'a Seen> {
    all.iter().find(|other| other.id == window.owner && other.id != window.id && other.can_be_picture())
}

/// The window that the game's picture is in. `now`: the one until now. `passed`: windows that were there at the start
/// and that the player did not choose. A game often opens a small window first, and its real one after that.
pub fn main<'a>(all: &'a [Seen], class: &str, now: u32, passed: &[u32]) -> Option<&'a Seen> {
    let family = || all.iter().filter(|window| window.class == class && window.can_be_picture());
    let alone = |window: &Seen| owner(all, window).is_none();
    let size = |window: &&Seen| (alone(window), window.place.dots());
    let Some(now) = family().find(|window| window.id == now) else { return family().max_by_key(size) };
    let new = family().filter(|window| alone(window) && !passed.contains(&window.id)).max_by_key(size);
    new.filter(|new| new.place.dots() > now.place.dots()).or(Some(now))
}

/// The player asked for this window. If it is a box, its game is meant.
pub fn asked(all: &[Seen], id: u32) -> Option<&Seen> {
    let mut window = all.iter().find(|window| window.id == id)?;
    for _ in 0..8 {
        let Some(owner) = owner(all, window) else { break };
        window = owner;
    }
    Some(window)
}

/// From the bottom to the top. A box always lies over its window. Some Wayland desktops show it like that, but do not
/// tell the X server so. Then a pointer over the box is over its window for the X server.
pub fn in_order(all: Vec<Seen>) -> Vec<Seen> {
    let at = |id: u32| all.iter().position(|window| window.id == id);
    let is_under = |(n, window): (usize, &Seen)| at(window.owner).is_some_and(|owner| owner > n);
    if !all.iter().enumerate().any(is_under) {
        return all;
    }
    let ids: Vec<u32> = all.iter().map(|window| window.id).collect();
    let (mut order, mut waiting): (Vec<Seen>, Vec<Seen>) = (Vec::with_capacity(all.len()), Vec::new());
    for (n, window) in all.into_iter().enumerate() {
        if ids[n + 1..].contains(&window.owner) || waiting.iter().any(|other| other.id == window.owner) {
            waiting.push(Seen { below: true, ..window });
            continue;
        }
        let mut next = order.len();
        order.push(window);
        // Its boxes come right after it, and after each of them its own ones.
        while let Some(owner) = order.get(next).map(|window| window.id) {
            order.extend(waiting.extract_if(.., |window| window.owner == owner));
            next += 1;
        }
    }
    // Windows that are boxes of each other.
    order.extend(waiting);
    order
}

/// `screen`: the one where our picture is. `typing`: the game has the keyboard, so a list of suggestions is for it.
pub fn find(all: &[Seen], main: &Seen, screen: Rect, typing: bool) -> Family {
    let at = all.iter().position(|window| window.id == main.id).map_or(0, |at| at + 1);
    let on_top = || all[at..].iter().filter(|window| !window.small && window.place.w >= 2 && window.place.h >= 2);
    let near = Rect::new(main.place.x - NEAR, main.place.y - NEAR, main.place.w + 2 * NEAR, main.place.h + 2 * NEAR);
    let helps = |window: &&Seen| typing && window.free && is_helper(&window.class);
    let stands = |window: &&Seen| window.place.common(if window.free { &near } else { &screen }).is_some();
    let seen =
        |window: &&Seen| !window.input_only && (belongs(all, window, &main.class) || helps(window)) && stands(window);
    let pieces = on_top().filter(seen).map(|window| Piece::new(window, &main.place)).collect();
    // Wine keeps the pointer in a window that nobody sees.
    let keeps = |window: &&Seen| {
        window.input_only && window.program == main.program && window.place.common(&main.place).is_some()
    };
    let keeper = all.iter().rfind(keeps);
    let (kept, keeper) = (keeper.map(|window| window.place), keeper.map(|window| window.id));
    let kept_on_screen = kept.is_some_and(|kept: Rect| kept.common(&screen) == Some(screen));
    Family { main: main.clone(), pieces, kept, kept_on_screen, keeper }
}

/// Is it a window of the game, or a box of one, or a box of such a box?
pub fn belongs<'a>(all: &'a [Seen], mut window: &'a Seen, class: &str) -> bool {
    for _ in 0..8 {
        if window.class == class {
            return true;
        }
        let Some(owner) = all.iter().find(|other| other.id == window.owner) else { break };
        window = owner;
    }
    false
}

/// The windows of other programs that lie over the game's one for the X server.
fn in_front<'a>(all: &'a [Seen], family: &'a Family) -> impl Iterator<Item = &'a Seen> {
    let above = all.iter().skip_while(|window| window.id != family.main.id).skip(1);
    above.filter(|window| !window.small && !family.has_pointer(window.id))
}

/// Another program's window lies over this part of the game, and only our picture hides it. For the X server the mouse
/// would be over that window.
pub fn is_covered(all: &[Seen], family: &Family, area: &Rect) -> bool {
    in_front(all, family)
        .any(|window| window.place.w >= 2 && window.place.h >= 2 && window.place.common(area).is_some())
}

/// The X server's pointer is over this window. True: it belongs to another program and lies before our picture, so the
/// player's mouse is really there.
pub fn is_in_front(all: &[Seen], family: &Family, id: u32) -> bool {
    in_front(all, family).any(|window| window.id == id)
}

fn is_helper(class: &str) -> bool {
    let class = class.to_lowercase();
    HELPERS.iter().any(|name| class.starts_with(name))
}

impl Piece {
    fn new(window: &Seen, picture: &Rect) -> Self {
        // Only what has a frame on the desktop gets a bar. Some boxes draw their own.
        let bar = !window.free && window.frame[2] > 0;
        // Some Wayland desktops do not say where a window stands: for the X server all of them are in the same corner.
        // They show a box in the middle of its game.
        let told = window.free || (window.place.x, window.place.y) != (picture.x, picture.y);
        let stands = if told { window.place } else { window.place.middle_of(picture) };
        let whole = with_bar(stands, bar).moved_into(picture);
        let place = Rect { y: whole.bottom() - window.place.h, h: window.place.h, ..whole };
        let (id, title, real) = (window.id, window.title.clone(), window.place);
        Self { id, title, real, seen: real, place, bar, free: window.free, below: window.below }
    }
}

impl Family {
    /// The part of the X server's screen that has to be seen: the game's picture, and boxes that are bigger than it.
    pub fn area(&self) -> Rect {
        self.pieces.iter().filter(|piece| !piece.free).fold(self.main.place, |area, piece| {
            let whole = with_bar(piece.place, piece.bar);
            if whole.w > area.w || whole.h > area.h { area.around(&whole) } else { area }
        })
    }

    pub fn has(&self, id: u32) -> bool {
        self.main.id == id || self.pieces.iter().any(|piece| piece.id == id)
    }
    /// It is one of them, and the desktop looks after it.
    pub fn has_managed(&self, id: u32) -> bool {
        self.main.id == id || self.pieces.iter().any(|piece| piece.id == id && !piece.free)
    }
    /// `id`: the window that the pointer is over, as the X server says. While the game keeps the pointer, that is never
    /// the game itself.
    pub fn has_pointer(&self, id: u32) -> bool {
        self.has(id) || self.keeper == Some(id)
    }
    /// The X server believes that another window lies over this one. So it hears of the pointer only from us.
    pub fn is_below(&self, id: u32) -> bool {
        self.pieces.iter().any(|piece| piece.id == id && piece.below)
    }
    /// The window in which it holds the mouse, if it does.
    pub fn holder(&self) -> u32 {
        self.keeper.unwrap_or(self.main.id)
    }
    /// The game itself wants its pointer to stay in a place.
    pub fn keeps_pointer(&self) -> bool {
        self.kept.is_some() && !self.kept_on_screen
    }

    /// All of it went along with the mouse by this step. The answer: windows that the desktop does not look after, and
    /// where they have to go now. Nobody has moved those yet.
    pub fn go_along(&mut self, (x, y): (i32, i32)) -> Vec<(u32, (i32, i32))> {
        let step = |place: &mut Rect| *place = Rect { x: place.x + x, y: place.y + y, ..*place };
        step(&mut self.main.place);
        let mut left = Vec::new();
        for piece in &mut self.pieces {
            step(&mut piece.real);
            step(&mut piece.place);
            if piece.free {
                left.push((piece.id, (piece.real.x, piece.real.y)));
            }
        }
        left
    }
    /// The game's window was seen here, and its menus still where they were before. That is a moment in the middle of a
    /// step: nobody has moved them yet. Puts them where they belong now, and says which ones.
    pub fn take_along(&self, all: &mut [Seen], main: &Rect) -> Vec<(u32, (i32, i32))> {
        let (x, y) = (main.x - self.main.place.x, main.y - self.main.place.y);
        let menus = self.pieces.iter().filter(|piece| piece.free).map(|menu| (menu.id, menu.real));
        let mut left = Vec::new();
        for (id, was) in menus.filter(|_| (x, y) != (0, 0)) {
            if let Some(menu) = all.iter_mut().find(|window| window.id == id && window.place == was) {
                (menu.place.x, menu.place.y) = (was.x + x, was.y + y);
                left.push((id, (menu.place.x, menu.place.y)));
            }
        }
        left
    }
    /// Everything that can be under the pointer and where it stands on the X server's screen, from the top to the
    /// bottom.
    pub fn stand(&self) -> Vec<(u32, Rect)> {
        let main = (self.main.id, self.main.place);
        self.pieces.iter().rev().map(|piece| (piece.id, piece.seen)).chain([main]).collect()
    }
    /// `at`: where the X server put its pointer while the windows stood like this. It counts from the window that has
    /// the mouse, and the desktop had moved that one already. The answer: where the mouse really is. `holder`: a button
    /// was pressed on this window, so it has the mouse until that is let go. None: the one under the pointer has it.
    pub fn place_of_mouse(&self, stood: &[(u32, Rect)], at: (i32, i32), holder: Option<u32>) -> (i32, i32) {
        let on = |place: &Rect| place.contains(f64::from(at.0) + 0.5, f64::from(at.1) + 0.5);
        let has = |(id, place): &&(u32, Rect)| holder.map_or_else(|| on(place), |holder| *id == holder);
        let Some((id, was)) = stood.iter().find(has) else { return at };
        let now = match self.pieces.iter().find(|piece| piece.id == *id) {
            // The desktop does not move menus itself. So it counted from the same place as the X server.
            Some(menu) if menu.free => *was,
            Some(piece) => piece.real,
            None => self.main.place,
        };
        (at.0 + now.x - was.x, at.1 + now.y - was.y)
    }
    /// The X server says that this window stands there now. True: we knew already that it goes there.
    pub fn came_to(&mut self, id: u32, place: &Rect) -> bool {
        let Some(piece) = self.pieces.iter_mut().find(|piece| piece.id == id) else {
            return self.keeper == Some(id) && self.kept == Some(*place);
        };
        piece.seen = *place;
        piece.real == *place
    }

    /// `at`: a point of the X server's screen, as it is drawn.
    pub fn under(&self, (x, y): (i32, i32)) -> Option<Under> {
        // The middle of the dot counts.
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        for piece in self.pieces.iter().rev() {
            if piece.place.contains(x, y) {
                let shift = (piece.real.x - piece.place.x, piece.real.y - piece.place.y);
                return Some(Under::Window { id: piece.id, shift, free: piece.free });
            }
            let whole = with_bar(piece.place, piece.bar);
            if whole.contains(x, y) {
                return Some(Under::Bar { id: piece.id, close: x >= f64::from(whole.right() - CLOSE) });
            }
        }
        let on = self.main.place.contains(x, y);
        on.then_some(Under::Window { id: self.main.id, shift: (0, 0), free: false })
    }

    /// Everything stands on the screen exactly where it is drawn.
    pub fn stands_right(&self) -> bool {
        self.pieces.iter().all(|piece| piece.place == piece.real)
    }

    /// Boxes that do not stand where they are drawn, and where they should be. Then a list that they open is right too.
    /// `free`: the same for menus and hints, which the desktop does not look after.
    pub fn misplaced(&self, free: bool) -> impl Iterator<Item = (u32, (i32, i32))> {
        let corner = |place: &Rect| (place.x, place.y);
        let wrong = move |piece: &&Piece| piece.free == free && corner(&piece.place) != corner(&piece.real);
        self.pieces.iter().filter(wrong).map(move |piece| (piece.id, corner(&piece.place)))
    }
    /// We put this menu there, and nobody can have another opinion.
    pub fn was_put(&mut self, id: u32, to: (i32, i32)) {
        if let Some(piece) = self.pieces.iter_mut().find(|piece| piece.id == id) {
            (piece.real.x, piece.real.y) = to;
        }
    }
    pub fn has_menu(&self) -> bool {
        self.pieces.iter().any(|piece| piece.free)
    }

    /// Where a box is moved to when the player pulls it to this place by its bar. It never leaves the picture.
    pub fn moved(&self, id: u32, (x, y): (i32, i32)) -> Option<(i32, i32)> {
        let piece = self.pieces.iter().find(|piece| piece.id == id)?;
        let whole = with_bar(Rect { x, y, ..piece.place }, true).moved_into(&self.main.place);
        Some((whole.x, whole.y + BAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);

    fn window(id: u32, x: i32, y: i32, w: i32, h: i32) -> Seen {
        let (class, frame) = ("game".to_owned(), [0, 0, 30, 0]);
        Seen { id, place: Rect::new(x, y, w, h), class, frame, ..Seen::default() }
    }

    #[test]
    fn a_bigger_window_that_comes_later_is_the_picture() {
        let (starter, tool) = (window(1, 0, 0, 400, 300), window(2, 0, 0, 1000, 900));
        let all = [starter.clone(), tool.clone()];
        assert_eq!(main(&all, "game", 1, &[2]).unwrap().id, 1, "the player chose the small one");
        let game = window(3, 0, 0, 1280, 720);
        let all = [starter, tool, game.clone()];
        assert_eq!(main(&all, "game", 1, &[2]).unwrap().id, 3);
        assert_eq!(main(&all[..2], "game", 3, &[2]).unwrap().id, 2, "the game is gone, any window is better than none");
        let settings = Seen { owner: 3, ..window(4, 0, 0, 1500, 900) };
        assert_eq!(main(&[game.clone(), settings], "game", 3, &[]).unwrap().id, 3, "a box never is the picture");
        assert!(main(&[Seen { free: true, ..game }], "game", 9, &[]).is_none());
    }

    #[test]
    fn a_box_leads_to_its_game() {
        let all = [window(1, 0, 0, 800, 600), Seen { owner: 1, ..window(2, 0, 0, 90, 90) }];
        assert_eq!(asked(&all, 2).unwrap().id, 1);
        assert_eq!(asked(&all, 1).unwrap().id, 1);
        assert!(asked(&all, 7).is_none());
        let round = [Seen { owner: 2, ..window(1, 0, 0, 90, 90) }, Seen { owner: 1, ..window(2, 0, 0, 90, 90) }];
        assert!(asked(&round, 1).is_some(), "it does not go round forever");
    }

    #[test]
    fn a_hidden_window_does_not_own_the_game() {
        let hidden = window(1, 960, 540, 1, 1);
        let game = Seen { owner: 1, ..window(2, 0, 0, 1280, 720) };
        let question = Seen { owner: 2, ..window(3, 0, 0, 300, 200) };
        let all = [hidden, game, question];
        assert_eq!(all.iter().map(|window| stands_alone(&all, window)).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(asked(&all, 3).unwrap().id, 2);
        assert_eq!(main(&all, "game", 9, &[]).unwrap().id, 2);
    }

    #[test]
    fn only_what_belongs_to_the_game_stands_on_its_picture() {
        let game = window(1, 100, 100, 1280, 720);
        let below = window(9, 200, 200, 300, 200);
        let stranger = Seen { class: "mail".into(), ..window(2, 200, 200, 300, 200) };
        let own = window(3, 300, 300, 300, 200);
        let list = Seen { class: "fcitx".into(), free: true, frame: [0; 4], ..window(4, 400, 830, 200, 90) };
        let part = Seen { class: "other".into(), owner: 3, ..window(5, 300, 300, 100, 100) };
        let all = [below, game.clone(), stranger, own, list, part];
        let ids = |typing| find(&all, &game, SCREEN, typing).pieces.iter().map(|piece| piece.id).collect::<Vec<_>>();
        assert_eq!(ids(true), [3, 4, 5]);
        assert_eq!(ids(false), [3, 5], "a list for another program");
    }

    #[test]
    fn a_box_lies_over_its_window() {
        let of = |id, owner| Seen { owner, ..window(id, 0, 0, 90, 90) };
        let order = |all: &[Seen]| in_order(all.to_vec()).iter().map(|window| window.id).collect::<Vec<_>>();
        assert_eq!(order(&[of(1, 0), of(9, 0), of(2, 1)]), [1, 9, 2], "nothing to do");
        assert_eq!(order(&[of(2, 1), of(9, 0), of(1, 0)]), [9, 1, 2]);
        assert_eq!(order(&[of(3, 2), of(2, 1), of(1, 0), of(9, 0)]), [1, 2, 3, 9], "a box of a box");
        assert_eq!(order(&[of(2, 7), of(1, 0)]), [2, 1], "its window is gone");
        assert_eq!(order(&[of(1, 2), of(2, 1), of(9, 0)]), [9, 1, 2], "it does not go round forever");
        assert_eq!(order(&[of(1, 1), of(2, 1)]), [1, 2]);
        let (game, question) = (window(1, 0, 0, 800, 600), Seen { owner: 1, ..window(2, 0, 0, 300, 100) });
        assert!(!find(&in_order(vec![game.clone(), question.clone()]), &game, SCREEN, true).is_below(2));
        let family = find(&in_order(vec![question, game.clone()]), &game, SCREEN, true);
        assert!(family.is_below(2) && !family.is_below(1));
        assert_eq!(family.pieces[0].place, Rect::new(250, 250, 300, 100), "nobody said where it stands");
        let shift = (-250, -250);
        assert_eq!(family.under((300, 300)), Some(Under::Window { id: 2, shift, free: false }));
    }

    #[test]
    fn what_hangs_out_is_moved_in() {
        let game = window(1, 100, 100, 800, 600);
        let list = Seen { free: true, frame: [0; 4], ..window(2, 850, 690, 200, 90) };
        let question = window(3, 90, 95, 300, 100);
        let family = find(&[game.clone(), list, question], &game, SCREEN, true);
        assert_eq!(family.pieces[0].place, Rect::new(700, 610, 200, 90));
        let shift = (150, 80);
        assert_eq!(family.under((750, 650)), Some(Under::Window { id: 2, shift, free: true }));
        assert_eq!(family.pieces[1].place, Rect::new(100, 128, 300, 100), "with room for its bar");
        assert_eq!(family.under((110, 110)), Some(Under::Bar { id: 3, close: false }));
        assert_eq!(family.under((390, 110)), Some(Under::Bar { id: 3, close: true }));
        assert_eq!(family.misplaced(false).collect::<Vec<_>>(), [(3, (100, 128))]);
        assert_eq!(family.moved(3, (5000, -7)), Some((600, 128)));
        assert_eq!(family.under((50, 50)), None);
        assert_eq!(family.area(), game.place);
    }

    #[test]
    fn a_box_that_is_bigger_than_the_game_is_seen_whole() {
        let game = window(1, 500, 400, 400, 300);
        let settings = window(2, 450, 350, 600, 300);
        let family = find(&[game.clone(), settings], &game, SCREEN, true);
        assert_eq!(family.area(), Rect::new(500, 400, 600, 328));
    }

    #[test]
    fn the_place_that_keeps_the_pointer_is_found() {
        let game = Seen { program: 7, ..window(1, 100, 100, 800, 600) };
        let catcher = |x, y, w, h| Seen { free: true, input_only: true, program: 7, ..window(5, x, y, w, h) };
        let kept = |other: Seen| find(&[game.clone(), other], &game, SCREEN, true).kept;
        assert_eq!(kept(catcher(100, 100, 800, 600)), Some(Rect::new(100, 100, 800, 600)));
        let family = find(&[game.clone(), catcher(100, 100, 800, 600)], &game, SCREEN, true);
        assert_eq!(
            [1, 5, 6].map(|id| (family.has(id), family.has_pointer(id))),
            [(true, true), (false, true), (false, false)]
        );
        assert_eq!(kept(Seen { program: 8, ..catcher(100, 100, 800, 600) }), None, "a helper of the desktop");
        assert_eq!(kept(catcher(1000, 800, 10, 10)), None);
        let keeps = |other: Seen| find(&[game.clone(), other], &game, SCREEN, true).keeps_pointer();
        assert!(keeps(catcher(100, 100, 800, 600)) && keeps(catcher(0, 0, SCREEN.w - 1, SCREEN.h)));
        assert!(!keeps(catcher(0, 0, SCREEN.w, SCREEN.h)) && !keeps(catcher(-5, 0, 5000, 5000)), "that is Wine's idea");
    }

    /// A game with a box and a menu on it.
    fn with_menu() -> (Vec<Seen>, Family) {
        let game = window(1, 100, 100, 800, 600);
        let menu = Seen { free: true, frame: [0; 4], ..window(3, 400, 350, 100, 200) };
        let all = vec![game.clone(), window(2, 300, 300, 200, 100), menu];
        let family = find(&all, &game, SCREEN, true);
        (all, family)
    }

    #[test]
    fn everything_goes_along_with_the_mouse() {
        let (_, mut family) = with_menu();
        assert_eq!(family.go_along((-10, 5)), [(3, (390, 355))], "menus are our work");
        assert_eq!(family.main.place, Rect::new(90, 105, 800, 600));
        assert_eq!(family.pieces[0].real, Rect::new(290, 305, 200, 100));
        assert!(family.stands_right());
        assert_eq!(family.stand()[1], (2, Rect::new(300, 300, 200, 100)), "the X server has not said so yet");
        assert!(family.came_to(2, &Rect::new(290, 305, 200, 100)));
        assert_eq!(family.stand()[1], (2, Rect::new(290, 305, 200, 100)));
        assert!(!family.came_to(3, &Rect::new(7, 7, 100, 200)), "somebody else moved it");
    }

    #[test]
    fn a_look_in_the_middle_of_a_step_loses_no_menu() {
        let (mut all, family) = with_menu();
        for window in &mut all[..2] {
            window.place.x -= 30;
        }
        let main = all[0].place;
        assert_eq!(family.take_along(&mut all, &main), [(3, (370, 350))]);
        assert_eq!(all[2].place, Rect::new(370, 350, 100, 200));
        assert!(family.take_along(&mut all, &main).is_empty(), "it is there already");
    }

    #[test]
    fn the_mouse_is_counted_from_the_window_that_has_it() {
        let (_, mut family) = with_menu();
        let before = family.stand();
        family.go_along((-10, 5));
        assert_eq!(family.place_of_mouse(&before, (150, 150), None), (140, 155), "over the game");
        assert_eq!(family.place_of_mouse(&before, (310, 310), None), (300, 315), "over its box");
        assert_eq!(family.place_of_mouse(&before, (450, 500), None), (450, 500), "over the menu");
        assert_eq!(family.place_of_mouse(&before, (450, 500), Some(1)), (440, 505), "pulled from the game to the menu");
        assert_eq!(family.place_of_mouse(&before, (5, 5), None), (5, 5), "over nothing");
    }

    #[test]
    fn a_menu_is_put_where_it_is_drawn() {
        let game = window(1, 100, 100, 800, 600);
        let list = Seen { free: true, frame: [0; 4], ..window(2, 850, 690, 200, 90) };
        let mut family = find(&[game.clone(), list], &game, SCREEN, true);
        assert!(family.has_menu() && !family.stands_right());
        assert_eq!(family.misplaced(true).collect::<Vec<_>>(), [(2, (700, 610))]);
        assert_eq!(family.misplaced(false).count(), 0, "it is no box");
        family.was_put(2, (700, 610));
        assert!(family.stands_right() && family.has_managed(1) && !family.has_managed(2));
    }

    #[test]
    fn another_program_can_lie_over_the_game() {
        let (mut all, family) = with_menu();
        let area = family.main.place;
        assert!(!is_covered(&all, &family, &area), "a box and a menu are its own");
        all.push(Seen { class: "mail".into(), ..window(7, 850, 650, 500, 300) });
        assert!(is_covered(&all, &family, &area) && is_in_front(&all, &family, 7));
        assert!(!is_covered(&all, &family, &Rect::new(100, 100, 300, 300)), "it lies beside this part");
        assert!(!is_in_front(&all, &family, 3) && !is_in_front(&all, &family, 99));
        all[3].small = true;
        assert!(!is_covered(&all, &family, &area));
        all[3].small = false;
        all.rotate_right(1);
        assert!(!is_covered(&all, &family, &area), "now it is behind the game");
    }
}
