//! Finds the true size of a picture that a game has enlarged by itself, and how the game did it.
//!
//! Many games draw a small picture and stretch it over the whole screen. A stretched picture has a secret: it can be
//! calculated back to its small size and forth again, and nothing changes. With every other size, or another way of
//! stretching, something gets lost. So all of them are tried.
//!
//! Some games write their text over the stretched drawing, dot for dot. So many small pieces of the picture are looked
//! at, and it is enough if a part of them fits.
use crate::{
    sizes::Rect,
    stretch::{At, Between, Fit, Mix, Plan, Shares, Span, Way, to_light},
};
use std::iter;

/// A piece of a row or a column is this long.
const LONG: usize = 240;
/// In each part of a row the pieces are taken from so many different heights.
const BANDS: usize = 6;
/// With less detail than this, nothing can be said about a piece.
const FLAT: f32 = 1.0;
/// What may be lost on the way back and forth, compared with the detail. Stretched pictures of real games lose 0.02,
/// others 0.2.
const SAME: f32 = 0.06;
/// A dot that was only repeated is exactly the same. Some of them are the same by chance too.
const EXACT: f32 = 0.005;
/// In a soft picture little gets lost in any case. So a piece only counts if so many times more is lost when it is
/// moved by a part of a dot.
const CLEAR: f32 = 3.0;
/// So many places are tried for that, if the dots were only repeated.
const TRIES: usize = 8;
/// In a drawing or in letters so much of a piece changes from dot to dot, by more than a rounding mistake.
const BUSY: f32 = 0.25;
const BEND: f32 = 2.0;
/// A few lines on an empty page fit to many sizes by chance, but not as well as to the right one. So a piece like that
/// only counts if no more than this gets lost.
const PLAIN: f32 = 0.01;
/// And it never counts if the dots were only repeated, or if the picture became so little bigger. Then nothing gets lost
/// with wrong sizes either.
const LITTLE: f64 = 1.2;
/// A size that fits so well is the right one. Real ones are at 0.002 to 0.015. If one only fits a little, all others
/// are tried too.
const SURE: f32 = 0.02;
/// Full numbers for colours are never quite exact. This is the middle square of that mistake.
const ROUNDING: f32 = 0.1;
/// Sizes between a quarter of the picture and almost all of it are tried.
const PARTS: (f32, f32) = (0.25, 0.96);
/// A soft picture also fits to odd sizes a little smaller than its own, by chance. No game stretches so little from an
/// odd size.
const ODD: f32 = 0.9;
/// This part of the pieces has to fit.
const ENOUGH: f32 = 0.25;
/// So many pieces with detail are needed to say anything, and so many dots more than the small picture has.
const LEAST: usize = 8;
const FREE: usize = 6;
/// So many different pictures have to say the same.
const AGREE: usize = 3;

type Size = (u32, u32);

/// What one picture says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Where the game's picture stands, without the black edges around it or the menu above it.
    pub place: Rect,
    /// The size that it had before the game stretched it. The same as `place` if the game did not stretch it.
    pub own: Size,
    /// How it did that, and its exact place across and down. None: not at all.
    pub way: Option<(Way, [Span; 2])>,
    /// Something bright reaches the edges of the picture. In a dark scene nobody can know how much of the black belongs
    /// to it, so later pictures may say more about `place` and `own`. The way is right in any case. If there is none:
    /// enough can be seen to say that.
    pub sure: bool,
    /// Where such a picture could stand: the whole window, but without its menu bar and its thin edge. If something
    /// bright comes up between here and `place`, this look is not right any more.
    pub room: Rect,
}

impl Look {
    pub fn content(&self) -> Size {
        (self.place.w as u32, self.place.h as u32)
    }
    /// Everything for making the small picture again. None: this one is not stretched.
    pub fn plan(&self) -> Option<Plan> {
        let plan = |(way, spans): &(Way, [Span; 2])| Plan::new((self.place.x, self.place.y), spans, *way);
        self.way.as_ref().map(plan).map(|plan| Plan { room: self.room, ..plan })
    }
}

/// Looks for the size that the picture had before the game stretched it. `rgba` has `w * h` dots. Nothing: there is too
/// little to see in it. `thorough`: every size is tried and not only usual ones. That takes up to half a second,
/// otherwise it is less than a fifth of a second.
pub fn look(rgba: &[u8], (w, h): (usize, usize), thorough: bool) -> Option<Look> {
    let dots = Dots { rgba, w, h };
    let rooms: Vec<Seen> = dots.rooms().into_iter().filter_map(|room| Seen::new(&dots, room)).collect();
    let (lit, room, sure) = rooms.first().map(|seen| (seen.lit, seen.whole, seen.says_much()))?;
    let mut best: Option<(f32, Look)> = None;
    // If there seems to be a menu bar, then most probably there is one.
    for seen in rooms.iter().rev() {
        match seen.usual_size() {
            Some((bad, look)) if bad < SURE => return Some(look),
            Some(found) if best.is_none_or(|(bad, _)| found.0 < bad) => best = Some(found),
            _ => {}
        }
    }
    let any = || rooms.iter().rev().filter(|_| thorough).find_map(Seen::any_size);
    let as_it_is = Look { place: lit, own: (lit.w as u32, lit.h as u32), way: None, sure, room };
    Some(best.map(|(_, look)| look).or_else(any).unwrap_or(as_it_is))
}

#[doc(hidden)]
pub type Tried = (Rect, Way, [(f32, f32); 2]);

/// For trying it out with real games: what every way loses, if the picture had this size before. For each direction
/// the part of the pieces that fits, and the middle loss of all of them.
#[doc(hidden)]
pub fn explain(rgba: &[u8], (w, h): (usize, usize), own: Size) -> Vec<Tried> {
    let dots = Dots { rgba, w, h };
    let mut all = Vec::new();
    let rooms: Vec<Seen> = dots.rooms().into_iter().filter_map(|room| Seen::new(&dots, room)).collect();
    for (seen, spot) in rooms.iter().flat_map(|seen| seen.spots(own).into_iter().map(move |spot| (seen, spot))) {
        for way in WAYS {
            let one = |pieces: &Pieces, n: usize| {
                let lost = pieces.lost(spot.first[n], &spot.spans[n], way, 0.0);
                let lost: Vec<f32> = lost.into_iter().flatten().collect();
                let fits = lost.iter().filter(|lost| **lost < SAME).count();
                (fits as f32 / lost.len().max(1) as f32, middle(lost))
            };
            all.push((spot.place, way, [one(&seen.across, 0), one(&seen.down, 1)]));
        }
    }
    all
}

/// Collects what different still pictures of a game say, until enough of them agree. A film or a drawing that was
/// stretched long ago by its painter must not decide.
#[derive(Default, Debug)]
pub struct Search {
    /// The biggest picture that was seen. In a dark scene the edges seem to be wider than they are.
    most: Size,
    looks: Vec<Look>,
}

impl Search {
    /// The answer, when it is sure.
    pub fn add(&mut self, look: Look) -> Option<Look> {
        if !look.sure {
            return None;
        }
        let content = look.content();
        let most = (self.most.0.max(content.0), self.most.1.max(content.1));
        if self.most != most || self.looks.last().is_some_and(|last| content == most && last.own != look.own) {
            self.looks.clear();
        }
        self.most = most;
        if content != most {
            return None;
        }
        self.looks.push(look);
        (self.looks.len() >= AGREE).then_some(look)
    }
}

/// The best screen for the next start of a game that covers its whole screen now. `None`: this one is right.
/// `usual`: nothing was known about the game at this start, so it got the screen that all games get.
pub fn better_for_full(screen: Size, usual: bool, desktop: Size, look: Look) -> Option<Size> {
    let (w, h) = look.content();
    let best = if look.own != look.content() {
        // It draws a small picture and stretches it. With a screen of that size we get the true picture.
        look.own
    } else if w >= screen.0 && h >= screen.1 {
        // Either this screen is just right, because an earlier start found it. Or the game fills every screen without
        // stretching, as 3D games do. Then the player's own screen is best.
        if usual { desktop } else { screen }
    } else {
        // It has a fixed shape and did not stretch its picture. So this is its own size, or it had to make the picture
        // smaller.
        let shape = |size: &&Size| (size.0 * h).abs_diff(size.1 * w) * 100 < size.1 * w;
        *BIGGER.iter().filter(shape).find(|size| size.1 >= 1080 && size.1 > h).unwrap_or(&screen)
    };
    (best != screen).then_some(best)
}

/// Usual sizes for games that need more room.
const BIGGER: [Size; 5] = [(1920, 1080), (1920, 1200), (1600, 1200), (2560, 1440), (2560, 1600)];

/// The best screen for the next start of a game that runs in a window of this size. `None`: this one is right.
/// `usual`: the screen that a game gets when nothing is known about it.
pub fn better_for_window(screen: Size, usual: Size, window: Size) -> Option<Size> {
    // A window that reaches from edge to edge would like to be bigger. Many games make their picture smaller then.
    let tight = window.0 * 100 >= screen.0 * 99 || window.1 * 100 >= screen.1 * 99;
    if !tight {
        return None;
    }
    if screen.0 < usual.0 || screen.1 < usual.1 {
        return Some(usual);
    }
    [(1920, 1200), (2560, 1600)].into_iter().find(|size| size.0 > screen.0 && size.1 > screen.1)
}

struct Dots<'a> {
    rgba: &'a [u8],
    w: usize,
    h: usize,
}

impl Dots<'_> {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let start = (y * self.w + x) * 4;
        self.rgba.get(start..start + 3).map_or([0; 3], |dot| [dot[0], dot[1], dot[2]])
    }

    fn is_dark(dot: [u8; 3]) -> bool {
        dot.iter().all(|part| *part <= 8)
    }

    /// Where the game's picture can stand: in the whole window, below its menu bar, or inside of its thin edge.
    fn rooms(&self) -> Vec<Rect> {
        let whole = Rect::new(0, 0, self.w as i32, self.h as i32);
        let below = self.menu().map(|high| Rect { y: high, h: whole.h - high, ..whole });
        let mut all: Vec<Rect> = [Some(whole), below].into_iter().flatten().collect();
        all.extend(self.inside_edge(all[all.len() - 1]));
        all
    }

    /// How high the menu bar of a window of Windows is. Its words stand at the left, and the rest has one bright
    /// colour.
    fn menu(&self) -> Option<i32> {
        let (half, end) = (self.w / 2, self.w.checked_sub(4)?);
        let colour = self.at(end, 0);
        let same = |y: usize| (half..end).all(|x| self.at(x, y) == colour);
        let high = (0..self.h.min(81)).take_while(|y| same(*y)).count();
        (!Self::is_dark(colour) && self.w > 100 && (10..=80).contains(&high)).then_some(high as i32)
    }

    /// Some windows have an edge around their picture that looks pressed in: two thin lines in shades of grey.
    fn inside_edge(&self, room: Rect) -> Option<Rect> {
        const EDGE: i32 = 2;
        if room.w < 100 || room.h < 100 {
            return None;
        }
        let row = |y: i32| (room.x..room.right()).map(|x| self.at(x as usize, y as usize)).collect::<Vec<_>>();
        let column = |x: i32| (room.y..room.bottom()).map(|y| self.at(x as usize, y as usize)).collect::<Vec<_>>();
        // The corners belong to two sides.
        let plain = |line: Vec<[u8; 3]>| {
            let line = &line[EDGE as usize..line.len() - EDGE as usize];
            !Self::is_dark(line[0]) && line.iter().all(|dot| *dot == line[0])
        };
        let all = (0..EDGE).all(|n| {
            let rows = plain(row(room.y + n)) && plain(row(room.bottom() - 1 - n));
            rows && plain(column(room.x + n)) && plain(column(room.right() - 1 - n))
        });
        let (w, h) = (room.w - 2 * EDGE, room.h - 2 * EDGE);
        all.then(|| Rect::new(room.x + EDGE, room.y + EDGE, w, h))
    }

    /// The picture in this room without the black edges around it.
    fn without_edges(&self, room: Rect) -> Option<Rect> {
        let (across, down) = (room.x..room.right(), room.y..room.bottom());
        let lit = |x: i32, y: i32| !Self::is_dark(self.at(x as usize, y as usize));
        let row = |y: &i32| across.clone().any(|x| lit(x, *y));
        let column = |x: &i32| down.clone().any(|y| lit(*x, y));
        let (top, bottom) = (down.clone().find(row)?, down.clone().rev().find(row)?);
        let (left, right) = (across.clone().find(column)?, across.clone().rev().find(column)?);
        Some(Rect::new(left, top, right + 1 - left, bottom + 1 - top))
    }
}

/// A piece of a row or a column of the picture.
#[derive(Clone)]
struct Piece {
    plain: Line,
    light: Line,
    /// Only the colour with the most detail, and which of its numbers may have been cut off. Empty: none of them.
    one: Line,
    cut: Vec<bool>,
    /// Something changes almost everywhere in it, as in a drawing or in letters.
    busy: bool,
}

#[derive(Clone)]
struct Line {
    dots: Vec<f32>,
    detail: f32,
    /// The middle square of what is wrong because colours are full numbers.
    rounding: f32,
}

/// Pieces that begin at the same dot.
struct Group {
    start: usize,
    pieces: Vec<Piece>,
}

/// The pieces of one direction.
struct Pieces(Vec<Group>);

impl Pieces {
    /// Those at one place, as many as there are. They come from all heights.
    fn at_one_place(&self) -> impl Iterator<Item = &Group> {
        let middle = self.0.len() / 2;
        let order = (0..self.0.len()).max_by_key(|n| (self.0[*n].pieces.len(), usize::MAX - n.abs_diff(middle)));
        order.map(|n| &self.0[n]).into_iter()
    }
}

/// How changed a piece is after the way back and forth, for all pieces.
type Lost = Vec<Option<f32>>;

/// The middle of the three colours. The way of stretching is the same for all of them.
fn middle_of(dot: &[u8; 3], number: impl Fn(f32) -> f32) -> f32 {
    dot.iter().map(|part| number(f32::from(*part))).sum::<f32>() / 3.0
}

impl Piece {
    fn new(dots: &[[u8; 3]]) -> Self {
        let line = |number: &dyn Fn(f32) -> f32| {
            let line: Vec<f32> = dots.iter().map(|dot| middle_of(dot, number)).collect();
            // Bright colours can be further apart as light than dark ones, from one number to the next one.
            let slope = |part: f32| (number(part + 0.5) - number(part - 0.5)).powi(2) / 3.0;
            let rounding = ROUNDING * dots.iter().map(|dot| middle_of(dot, slope)).sum::<f32>() / dots.len() as f32;
            Line { detail: detail(&line).max(0.1), dots: line, rounding }
        };
        let one = |n: usize| {
            let dots: Vec<f32> = dots.iter().map(|dot| f32::from(dot[n])).collect();
            Line { detail: detail(&dots).max(0.1), dots, rounding: ROUNDING }
        };
        let one = (0..3).map(one).max_by(|a, b| a.detail.total_cmp(&b.detail)).unwrap_or_else(|| line(&|part| part));
        let mut cut: Vec<bool> = one.dots.iter().map(|dot| *dot <= 0.0 || *dot >= 255.0).collect();
        if !cut.contains(&true) {
            cut.clear();
        }
        let plain = line(&|part| part);
        let busy = bends(&plain.dots).filter(|bend| bend.abs() > BEND).count() as f32 > BUSY * dots.len() as f32;
        Self { plain, light: line(&|part| to_light(part.max(0.0)) * 255.0), one, cut, busy }
    }
}

/// How much changes from dot to dot, beyond a steady slope.
fn detail(line: &[f32]) -> f32 {
    (bends(line).map(|bend| bend.powi(2)).sum::<f32>() / line.len().max(1) as f32).sqrt()
}

fn bends(line: &[f32]) -> impl Iterator<Item = f32> {
    line.windows(3).map(|dots| dots[0] - 2.0 * dots[1] + dots[2])
}

impl Pieces {
    /// Of each part of the picture the piece with the most detail. Nothing if the picture is almost empty. `at`: the
    /// dot at a place along the pieces and across them.
    fn cut(along: usize, across: usize, at: impl Fn(usize, usize) -> [u8; 3]) -> Option<Self> {
        let long = LONG.min(along / 3);
        if long < 60 || across < BANDS * 8 {
            return None;
        }
        let band = across / BANDS;
        let best = |start: usize, band_start: usize| {
            let detail_at = |v: usize| {
                detail(&(start..start + long).map(|u| middle_of(&at(u, v), |part| part)).collect::<Vec<f32>>())
            };
            let all = (band_start..band_start + band).map(|v| (detail_at(v), v));
            let (detail, v) = all.max_by(|a, b| a.0.total_cmp(&b.0))?;
            (detail >= FLAT).then(|| (start..start + long).map(|u| at(u, v)).collect::<Vec<_>>())
        };
        let count = along / long;
        let group = |n: usize| {
            // Spread over the whole length.
            let start = n * (along - long) / (count - 1).max(1);
            let mut pieces: Vec<_> = (0..BANDS).filter_map(|n| best(start, n * band)).collect();
            // One long straight line runs through all of them. It is only one witness.
            pieces.sort();
            pieces.dedup();
            Group { start, pieces: pieces.iter().map(|dots| Piece::new(dots)).collect() }
        };
        let groups: Vec<Group> = (0..count).map(group).filter(|group| !group.pieces.is_empty()).collect();
        (groups.iter().map(|group| group.pieces.len()).sum::<usize>() >= LEAST).then_some(Self(groups))
    }

    /// `from`: the first dot of these pieces, counted in the stretched picture.
    fn lost(&self, from: usize, span: &Span, way: Way, by: f64) -> Lost {
        self.0.iter().flat_map(|group| group.lost(from, span, way, by)).collect()
    }

    /// Which part of the pieces was stretched like this, and how well they fit.
    fn fit(&self, from: usize, span: &Span, way: Way) -> Option<Fitting> {
        let same = if matches!(way.mix, Mix::Repeat(_)) { EXACT } else { SAME };
        let fits = |lost: &Option<f32>| lost.is_some_and(|lost| lost < same);
        // Almost every size and way is wrong, and the pieces at one place are enough to see that.
        if !self.at_one_place().any(|group| group.lost(from, span, way, 0.0).iter().any(fits)) {
            return None;
        }
        let lost = self.lost(from, span, way, 0.0);
        let plain = if same == EXACT || span.long < LITTLE * span.small as f64 { 0.0 } else { PLAIN };
        let busy = self.0.iter().flat_map(|group| &group.pieces).map(|piece| piece.busy);
        let says = |(lost, busy): (&Option<f32>, bool)| lost.filter(|lost| *lost < if busy { same } else { plain });
        let mut yes: Lost = lost.iter().zip(busy).map(says).collect();
        let no = lost.iter().filter(|lost| !fits(lost)).count();
        // Those that fit but say nothing do not count at all.
        let all = no + yes.iter().flatten().count();
        let enough = |yes: &Lost| {
            let count = yes.iter().flatten().count();
            count >= LEAST / 2 && count as f32 >= ENOUGH * all as f32
        };
        for by in elsewhere(span, way) {
            for (right, wrong) in yes.iter_mut().zip(self.lost(from, span, way, by)) {
                *right = right.filter(|right| wrong.is_some_and(|wrong| wrong > CLEAR * right.max(SAME / CLEAR)));
            }
            if !enough(&yes) {
                return None;
            }
        }
        let yes: Vec<f32> = yes.into_iter().flatten().collect();
        let part = yes.len() as f32 / (yes.len() + no).max(1) as f32;
        (part >= ENOUGH).then(|| Fitting { part, lost: middle(yes) })
    }
}

/// How far a picture is moved to see whether it fits there just as well, counted in its small dots. Then it says
/// nothing. If dots were only repeated, all places between two repeated ones are tried: on a page with nothing but a few
/// lines the repeated dots may lie where nothing is, and then they fit by chance.
fn elsewhere(span: &Span, way: Way) -> Vec<f64> {
    let (small, big) = (span.small as f64, span.long);
    let between = match way.mix {
        Mix::Repeat(Between::Last | Between::Next) => {
            ((big / (big - small).max(1.0)).ceil() as usize).saturating_sub(1)
        }
        // If nobody can know which dot was repeated, some of these places are right too.
        _ => 0,
    };
    let tries = between.min(TRIES);
    iter::once(0.4).chain((1..=tries).map(|n| (n * between / tries) as f64 * small / big)).collect()
}

#[derive(Clone, Copy, Debug)]
struct Fitting {
    part: f32,
    lost: f32,
}

impl Fitting {
    /// Smaller is better. A way that fits everywhere is right, even if another one fits a little better here and there.
    fn badness(&self) -> f32 {
        self.lost + 0.1 * (1.0 - self.part)
    }
}

/// The middle one, so that a few odd ones do not count.
fn middle(mut all: Vec<f32>) -> f32 {
    all.sort_by(f32::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(f32::MAX)
}

impl Group {
    /// How much is lost if these pieces are calculated back to the small picture and stretched again.
    fn lost(&self, from: usize, span: &Span, way: Way, by: f64) -> Lost {
        let long = self.pieces[0].plain.dots.len();
        let first = from + self.start;
        let mut made: Vec<_> =
            (first..first + long).map(|dot| (!way.is_open(dot, span)).then(|| way.moved(dot, span, by))).collect();
        let start = made.iter().flatten().map(|shares| shares.first).min().unwrap_or(0);
        let end = made.iter().flatten().map(|shares| shares.first + shares.count).max().unwrap_or(1);
        for shares in made.iter_mut().flatten() {
            *shares = shares.counted_from(start);
        }
        let either = (first..first + long).enumerate().filter(|(_, dot)| way.is_open(*dot, span));
        let either: Vec<_> = either
            .map(|(n, dot)| (n, way.moved(dot, span, by - 1e-3).first, way.moved(dot, span, by + 1e-3).first))
            .filter(|(_, last, next)| *last >= start && *next < end)
            .map(|(n, last, next)| (n, last - start, next - start))
            .collect();
        if way.swings() {
            // What was cut off says nothing, and that is something else in each piece.
            let known = |piece: &Piece| {
                made.iter().zip(&piece.cut).map(|(shares, cut)| shares.filter(|_| !cut)).collect::<Vec<_>>()
            };
            let whole = Ready::new(made.clone(), Vec::new(), end - start);
            let of_piece = |piece: &Piece| {
                if piece.cut.is_empty() {
                    return whole.as_ref()?.lost(&piece.one);
                }
                Ready::new(known(piece), Vec::new(), end - start)?.lost(&piece.one)
            };
            return self.pieces.iter().map(of_piece).collect();
        }
        let ready = Ready::new(made, either, end - start);
        let of_piece = |piece: &Piece| ready.as_ref()?.lost(if way.light { &piece.light } else { &piece.plain });
        self.pieces.iter().map(of_piece).collect()
    }
}

/// Everything that is the same for all pieces with the same place.
struct Ready {
    made: Vec<Option<Shares>>,
    /// Dots that must be the same as one of two small ones, but nobody knows which one.
    either: Vec<(usize, usize, usize)>,
    fit: Fit,
    small: usize,
    free: usize,
}

impl Ready {
    /// Nothing: too few dots to prove anything.
    fn new(made: Vec<Option<Shares>>, either: Vec<(usize, usize, usize)>, small: usize) -> Option<Self> {
        let mut fit = Fit::new(small);
        made.iter().flatten().for_each(|shares| fit.add(shares));
        // Only what is more than needed for the small dots proves something.
        let free = (made.iter().flatten().count() + either.len()).saturating_sub(fit.seen());
        fit.prepare();
        (free >= FREE).then_some(Self { made, either, fit, small, free })
    }

    fn lost(&self, line: &Line) -> Option<f32> {
        let dots = || self.made.iter().zip(&line.dots).filter_map(|(shares, dot)| Some((shares.as_ref()?, *dot)));
        let mut small = vec![0.0; self.small];
        for (shares, dot) in dots() {
            shares.all().for_each(|(n, share)| small[n] += share * f64::from(dot));
        }
        self.fit.solve(&mut small);
        let off = |(shares, dot): (&Shares, f32)| {
            let again: f64 = shares.all().map(|(n, share)| small[n] * share).sum();
            (again as f32 - dot).powi(2)
        };
        let nearest = |(n, last, next): &(usize, usize, usize)| {
            let off = |small: f64| (small as f32 - line.dots[*n]).powi(2);
            off(small[*last]).min(off(small[*next]))
        };
        let sum: f32 = dots().map(off).chain(self.either.iter().map(nearest)).sum();
        Some((sum / self.free as f32 - line.rounding).max(0.0).sqrt() / line.detail)
    }
}

/// All ways that are known, the most usual ones first.
const WAYS: [Way; 24] = [
    Way::new(Mix::Lines, At::Middle, false),
    // Proton, for a game that asks for a smaller screen: OpenGL, Direct3D, and the old way of drawing.
    Way::new(Mix::Lines, At::Middle, true),
    Way::new(Mix::Fade, At::Corner, true),
    Way::new(Mix::Lines, At::Corner, false),
    // DXVK, for a picture that is smaller than its window.
    Way::new(Mix::Blocks, At::Middle, false),
    Way::new(Mix::Repeat(Between::Last), At::Middle, false),
    Way::new(Mix::Repeat(Between::Next), At::Middle, false),
    Way::new(Mix::Repeat(Between::Next), At::Early, false),
    Way::new(Mix::Repeat(Between::Any), At::Middle, false),
    // Games for Direct3D 9 that forgot half a dot.
    Way::new(Mix::Lines, At::Early, false),
    Way::new(Mix::Lines, At::Ends, false),
    Way::new(Mix::Lines, At::Late, false),
    // A game made with System 4.
    Way::new(Mix::Curve(100), At::Late, false),
    Way::new(Mix::Curve(100), At::Middle, false),
    Way::new(Mix::Curve(75), At::Middle, false),
    Way::new(Mix::Curve(60), At::Middle, false),
    Way::new(Mix::Curve(50), At::Middle, false),
    Way::new(Mix::Curve(50), At::Late, false),
    Way::new(Mix::Curve(50), At::Early, false),
    Way::new(Mix::Waves(2), At::Middle, false),
    Way::new(Mix::Waves(3), At::Middle, false),
    Way::new(Mix::Soft(33), At::Middle, false),
    Way::new(Mix::Soft(100), At::Middle, false),
    Way::new(Mix::Soft(100), At::Late, false),
];
/// With the first ones of them every size is tried.
const FOR_ANY: usize = 9;

/// Sizes that games have. Width and height.
#[rustfmt::skip]
const USUAL: [Size; 56] = [
    (1280, 720), (1024, 576), (1600, 900), (800, 600), (640, 480), (960, 540), (1024, 768), (1280, 960),
    (1920, 1080), (1366, 768), (1360, 768), (1152, 648), (854, 480), (848, 480), (852, 480), (800, 450),
    (640, 360), (1136, 640), (1440, 810), (1536, 864), (768, 432), (896, 504), (1200, 675), (1344, 756),
    (1408, 792), (1680, 945), (2560, 1440), (320, 240), (400, 300), (512, 384), (720, 540), (768, 576),
    (960, 720), (1152, 864), (1200, 900), (1400, 1050), (1440, 1080), (1600, 1200), (640, 400), (960, 600),
    (1024, 640), (1152, 720), (1280, 800), (1440, 900), (1680, 1050), (1920, 1200), (320, 200), (1280, 1024),
    (720, 480), (480, 320), (960, 640), (1080, 720), (1152, 768), (1024, 600), (256, 224), (256, 240),
];

/// Shapes that pictures have.
const SHAPES: [Size; 6] = [(4, 3), (16, 9), (16, 10), (5, 4), (3, 2), (17, 9)];

/// The two directions are looked at one by one. If they only fit by chance, then they almost never have the shape of a
/// picture together. The game may keep the shape of its picture or pull it to another one.
fn has_a_shape(own: Size, place: &Rect) -> bool {
    // Both lengths are full numbers.
    let like = |(w, h): Size| (own.0 * h).abs_diff(own.1 * w) <= w.max(h);
    SHAPES.into_iter().chain([(place.w as u32, place.h as u32)]).any(like)
}

/// A picture of the game with its pieces.
struct Seen {
    /// Where the game's picture can stand, see `Dots::rooms`.
    whole: Rect,
    /// Where something is not black in there.
    lit: Rect,
    across: Pieces,
    down: Pieces,
}

impl Seen {
    fn new(dots: &Dots, whole: Rect) -> Option<Self> {
        let lit = dots.without_edges(whole)?;
        let at = |x: usize, y: usize| dots.at(lit.x as usize + x, lit.y as usize + y);
        let across = Pieces::cut(lit.w as usize, lit.h as usize, at)?;
        let down = Pieces::cut(lit.h as usize, lit.w as usize, |y, x| at(x, y))?;
        Some(Self { whole, lit, across, down })
    }

    /// More than a few lines on an empty page. Such a page looks the same whether it was stretched or not.
    fn says_much(&self) -> bool {
        let busy = |pieces: &Pieces| pieces.0.iter().flat_map(|group| &group.pieces).filter(|piece| piece.busy).count();
        busy(&self.across) >= LEAST / 2 && busy(&self.down) >= LEAST / 2
    }

    fn fit(&self, spot: &Spot, way: Way) -> Option<f32> {
        let across = self.across.fit(spot.first[0], &spot.spans[0], way)?;
        Some(across.badness() + self.down.fit(spot.first[1], &spot.spans[1], way)?.badness())
    }

    /// Tries the sizes that games have, at all places where such a picture could stand. The answer says how badly the
    /// best one fits. One that is right for sure is taken at once.
    fn usual_size(&self) -> Option<(f32, Look)> {
        let mut best: Option<(f32, Look)> = None;
        for own in USUAL {
            let mut spots = self.spots(own);
            spots.retain(|spot| spot.is_bigger());
            // If one place or one way fits, a similar one may fit even better.
            let all = spots.iter().flat_map(|spot| WAYS.iter().map(move |way| (spot, *way)));
            let fits = all.filter_map(|(spot, way)| Some((self.fit(spot, way)?, spot, way)));
            let Some((bad, spot, way)) = fits.min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
            let look = Look { place: spot.place, own, way: Some((way, spot.spans)), sure: true, room: self.whole };
            if bad < SURE {
                return Some((bad, self.smallest(look, bad)));
            }
            if best.is_none_or(|(least, _)| bad < least) {
                best = Some((bad, look));
            }
        }
        best.map(|(bad, look)| (bad, self.smallest(look, bad)))
    }

    /// Other sizes may fit to this picture just as well, and the smallest one is right. Some ways of stretching put
    /// every line of a small grid on one of a grid that is twice as fine, so what was 640x480 could also be 1280x960.
    /// If dots were only repeated, many sizes in between fit too. And black edges look the same at every size, so with
    /// them 800x600 could also be 960x600.
    fn smallest(&self, look: Look, bad: f32) -> Look {
        let (Some((way, spans)), (w, h)) = (look.way, look.own) else { return look };
        let fits = |spot: &Spot| spot.is_bigger() && self.fit(spot, way).is_some_and(|now| now < bad * 1.2 + 0.002);
        let again = |own: Size, spot: &Spot| {
            self.smallest(Look { place: spot.place, own, way: Some((way, spot.spans)), ..look }, bad)
        };
        let half = spans.map(|span| Span { small: span.small / 2, ..span });
        let half = Spot { spans: half, ..Spot::new(look.place, look.own, &self.lit) };
        if w % 2 == 0 && h % 2 == 0 && fits(&half) {
            return again((w / 2, h / 2), &half);
        }
        if matches!(way.mix, Mix::Repeat(_)) {
            let smaller = USUAL.into_iter().filter(|own| own.0 < w && own.0 * h == own.1 * w);
            for own in smaller {
                let spot = Spot::new(look.place, own, &self.lit);
                if fits(&spot) {
                    return again(own, &spot);
                }
            }
        }
        let mut sure = self.reaches(&look.place);
        for own in USUAL.into_iter().filter(|own| (own.1 == h && own.0 < w) || (own.0 == w && own.1 < h)) {
            for spot in self.spots(own).iter().filter(|spot| fits(spot)) {
                if self.reaches(&spot.place) {
                    return again(own, spot);
                }
                sure = false;
            }
        }
        Look { sure, ..look }
    }

    /// The bright part of the picture ends where this place ends, or where the whole picture does.
    fn reaches(&self, place: &Rect) -> bool {
        let one = |lit: (i32, i32), place: (i32, i32), whole: (i32, i32)| {
            place == whole || ((lit.0 - place.0).abs() <= 1 && (lit.1 - place.1).abs() <= 1)
        };
        let (across, down) = (|rect: &Rect| (rect.x, rect.right()), |rect: &Rect| (rect.y, rect.bottom()));
        one(across(&self.lit), across(place), across(&self.whole))
            && one(down(&self.lit), down(place), down(&self.whole))
    }

    /// Where a picture with the shape of this size could stand. In a dark scene its edges are black too, so what is
    /// bright now is only a part of it.
    fn spots(&self, own: Size) -> Vec<Spot> {
        let (whole, lit) = (self.whole, self.lit);
        // As big as possible, in the middle. Games for the graphics card take the exact place, older ones whole dots.
        let spot = Spot::inside(whole, own, &lit);
        // Or the game pulled it out of shape, or it stands somewhere else.
        let all = [spot].into_iter().chain([spot.place, whole, lit].map(|place| Spot::new(place, own, &lit)));
        let mut good: Vec<Spot> = Vec::new();
        for spot in all.filter(|spot| spot.place.common(&lit) == Some(lit)) {
            if !good.contains(&spot) {
                good.push(spot);
            }
        }
        good
    }

    /// Tries every size, each direction for itself.
    fn any_size(&self) -> Option<Look> {
        let mut places = vec![self.whole, self.lit];
        places.dedup();
        places.into_iter().find_map(|place| {
            let (x, y) = ((self.lit.x - place.x) as usize, (self.lit.y - place.y) as usize);
            WAYS[..FOR_ANY].iter().find_map(|way| {
                let wide = self.across.any_size(x, place.w as usize, *way)?;
                let high = self.down.any_size(y, place.h as usize, *way)?;
                let own = (wide as u32, high as u32);
                if !has_a_shape(own, &place) {
                    return None;
                }
                let way = Some((*way, Spot::new(place, own, &self.lit).spans));
                Some(Look { place, own, way, sure: true, room: self.whole })
            })
        })
    }
}

/// A place where the stretched picture could stand.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    place: Rect,
    spans: [Span; 2],
    /// Where the bright part of the picture begins in it.
    first: [usize; 2],
}

impl Spot {
    fn new(place: Rect, own: Size, lit: &Rect) -> Self {
        let spans = [Span::new(own.0 as usize, place.w as usize), Span::new(own.1 as usize, place.h as usize)];
        Self { place, spans, first: [(lit.x - place.x).max(0) as usize, (lit.y - place.y).max(0) as usize] }
    }

    /// As big as it can be in this room without getting another shape, in the middle.
    fn inside(room: Rect, own: Size, lit: &Rect) -> Self {
        let (w, h) = (f64::from(own.0), f64::from(own.1));
        let times = (f64::from(room.w) / w).min(f64::from(room.h) / h);
        // A dot belongs to the picture if its middle does.
        let one = |start: i32, room: i32, long: f64| {
            let from = f64::from(start) + (f64::from(room) - long) / 2.0;
            let (first, end) = ((from - 0.5).ceil(), (from + long - 0.5).ceil());
            (first as i32, (end - first).max(1.0) as i32, from - first)
        };
        let (x, wide, left) = one(room.x, room.w, w * times);
        let (y, high, top) = one(room.y, room.h, h * times);
        let mut spot = Self::new(Rect::new(x, y, wide, high), own, lit);
        (spot.spans[0].start, spot.spans[0].long) = (left, w * times);
        (spot.spans[1].start, spot.spans[1].long) = (top, h * times);
        spot
    }

    /// The game made the picture bigger, and not so much that nobody could see it.
    fn is_bigger(&self) -> bool {
        let good = |span: &Span| (span.small as f32) < PARTS.1 * span.big as f32 && span.small * 4 >= span.big;
        good(&self.spans[0])
    }
}

impl Pieces {
    /// Two of them, to find out quickly which sizes are possible at all.
    fn few(&self) -> Self {
        let some = |group: &Group| {
            let far = (group.pieces.len() / 2).max(1);
            Group { start: group.start, pieces: group.pieces.iter().step_by(far).take(2).cloned().collect() }
        };
        Self(self.at_one_place().map(some).collect())
    }

    /// The length that the picture had before it was stretched in this way.
    fn any_size(&self, from: usize, big: usize, way: Way) -> Option<usize> {
        let sizes = (big as f32 * PARTS.0) as usize..(big as f32 * ODD) as usize;
        let few = self.few();
        let fits =
            |small: &usize| few.lost(from, &Span::new(*small, big), way, 0.0).iter().flatten().any(|lost| *lost < SAME);
        let maybe = sizes.filter(fits);
        let good = |small: usize| Some((self.fit(from, &Span::new(small, big), way)?, small));
        let best = maybe.filter_map(good).min_by(|a, b| a.0.badness().total_cmp(&b.0.badness()));
        best.map(|(_, small)| small)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up drawing with hard edges, soft slopes and small dots, always the same.
    fn drawing(w: usize, h: usize) -> Vec<f32> {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize
        };
        let mut dots = vec![90.0; w * h];
        for _ in 0..700 {
            let (x, y, a, b) = (next() % w, next() % h, 2 + next() % 60, 2 + next() % 60);
            let (light, slope) = (20.0 + (next() % 200) as f32, (next() % 5) as f32 - 2.0);
            for v in y..(y + b).min(h) {
                (x..(x + a).min(w)).for_each(|u| dots[v * w + u] = (light + slope * (u - x) as f32).clamp(10.0, 225.0));
            }
        }
        // Real drawings have fine detail almost everywhere.
        dots.iter_mut().for_each(|dot| *dot += (next() % 24) as f32 * (next() % 2) as f32);
        dots
    }

    /// Stretches or shrinks it the way graphics cards do, with black edges around it.
    fn screen(
        dots: &[f32],
        (w, h): (usize, usize),
        (sw, sh): (usize, usize),
        blocks: bool,
    ) -> (Vec<u8>, (usize, usize)) {
        let edge = 30;
        let (full_w, full_h) = (sw, sh + 2 * edge);
        let mut rgba = vec![0u8; full_w * full_h * 4];
        let place = |i: usize, small: usize, big: usize| {
            let at = ((i as f32 + 0.5) * small as f32 / big as f32 - 0.5).clamp(0.0, (small - 1) as f32);
            let at = if blocks { (at + 0.5).floor().min((small - 1) as f32) } else { at };
            ((at as usize).min(small - 2), at - (at as usize).min(small - 2) as f32)
        };
        for y in 0..sh {
            let (v, fy) = place(y, h, sh);
            for x in 0..sw {
                let (u, fx) = place(x, w, sw);
                let row = |v: usize| dots[v * w + u] * (1.0 - fx) + dots[v * w + u + 1] * fx;
                let dot = (row(v) * (1.0 - fy) + row(v + 1) * fy).round() as u8;
                rgba[((y + edge) * full_w + x) * 4..][..4].copy_from_slice(&[dot, dot, dot, 255]);
            }
        }
        (rgba, (full_w, full_h))
    }

    fn seen(content: Size, own: Size) -> Look {
        let place = Rect::new(0, 0, content.0 as i32, content.1 as i32);
        Look { place, own, way: None, sure: true, room: place }
    }

    /// Stretches a drawing in this way and puts it on a black screen.
    fn stretched(dots: &[f32], (w, h): (usize, usize), place: Rect, way: Way, screen: (usize, usize)) -> Vec<u8> {
        let (wide, high) = (place.w as usize, place.h as usize);
        let plan = Plan::new((place.x, place.y), &[Span::new(w, wide), Span::new(h, high)], way);
        let rows: Vec<Vec<f32>> = dots.chunks(w).map(|row| plan.forth[0].apply(row)).collect();
        let column = |x: usize| plan.forth[1].apply(&rows.iter().map(|row| row[x]).collect::<Vec<_>>());
        let columns: Vec<Vec<f32>> = (0..wide).map(column).collect();
        let mut rgba = vec![0u8; screen.0 * screen.1 * 4];
        for (x, column) in columns.iter().enumerate() {
            for (y, dot) in column.iter().enumerate() {
                let dot = dot.round() as u8;
                let start = ((y + place.y as usize) * screen.0 + x + place.x as usize) * 4;
                rgba[start..start + 4].copy_from_slice(&[dot, dot, dot, 255]);
            }
        }
        rgba
    }

    #[test]
    fn a_stretched_picture_gives_its_size_away() {
        for (own, big) in [((640, 360), (800, 450)), ((400, 300), (667, 500)), ((512, 384), (640, 440))] {
            let dots = drawing(own.0, own.1);
            for blocks in [false, true] {
                let (rgba, size) = screen(&dots, own, big, blocks);
                let found = look(&rgba, size, true).map(|look| (look.content(), look.own));
                let right = ((big.0 as u32, big.1 as u32), (own.0 as u32, own.1 as u32));
                assert_eq!(found, Some(right), "{own:?} to {big:?}, blocks {blocks}");
            }
        }
    }

    #[test]
    fn the_smallest_size_that_fits_is_the_true_one() {
        // With this way every line of 320x240 is also one of 640x480.
        let (small, big, way) = ((320, 240), Rect::new(0, 0, 720, 540), Way::new(Mix::Lines, At::Corner, false));
        let rgba = stretched(&drawing(small.0, small.1), small, big, way, (720, 540));
        assert_eq!(look(&rgba, (720, 540), false).map(|look| (look.own, look.sure)), Some(((320, 240), true)));
    }

    #[test]
    fn repeated_dots_do_not_hide_the_size() {
        let way = Way::new(Mix::Repeat(Between::Next), At::Middle, false);
        for (small, big) in [((640, 480), (960, 720)), ((640, 360), (960, 540)), ((512, 384), (800, 600))] {
            let rgba = stretched(
                &drawing(small.0, small.1),
                small,
                Rect::new(0, 0, big.0, big.1),
                way,
                (big.0 as usize, big.1 as usize),
            );
            let found = look(&rgba, (big.0 as usize, big.1 as usize), false).map(|look| look.own);
            assert_eq!(found, Some((small.0 as u32, small.1 as u32)), "{small:?} to {big:?}");
        }
    }

    /// 400x300 between black edges is also 480x300 or 512x300, as long as nobody knows where the picture ends.
    #[test]
    fn black_edges_do_not_belong_to_the_picture() {
        let (small, place) = ((640, 480), Rect::new(120, 0, 720, 540));
        for (mix, at) in [(Mix::Fade, At::Corner), (Mix::Lines, At::Middle), (Mix::Repeat(Between::Next), At::Middle)] {
            let way = Way::new(mix, at, false);
            let dots = drawing(small.0, small.1);
            let found = |dots: &[f32]| {
                let rgba = stretched(dots, small, place, way, (960, 540));
                look(&rgba, (960, 540), false).map(|look| (look.place, look.own, look.sure))
            };
            assert_eq!(found(&dots), Some((place, (640, 480), true)), "{way:?}");
            // A dark scene with something bright in the middle.
            let inside = |n: usize| (100..540).contains(&(n % 640)) && (60..420).contains(&(n / 640));
            let dark: Vec<f32> = dots.iter().enumerate().map(|(n, dot)| if inside(n) { *dot } else { 0.0 }).collect();
            let (seen, own, sure) = found(&dark).unwrap();
            assert!(!sure && own.1 == 480 && seen.common(&place) == Some(place), "{way:?}: {seen:?} {own:?}");
        }
    }

    /// A window that the player made bigger: the menu bar of Windows keeps its height, and only the picture grows. Some
    /// windows have a thin edge too.
    #[test]
    fn a_menu_bar_does_not_belong_to_the_picture() {
        let (small, way) = ((640, 360), Way::new(Mix::Lines, At::Middle, false));
        let dots = drawing(small.0, small.1);
        for (bar, edge, dark) in [(19, 0, false), (19, 2, false), (0, 2, false), (19, 0, true)] {
            let place = Rect::new(edge + if dark { 60 } else { 0 }, bar + edge, 880, 495);
            let window = ((880 + 2 * place.x) as usize, (495 + bar + 2 * edge) as usize);
            let mut rgba = stretched(&dots, small, place, way, window);
            for (n, dot) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = ((n % window.0) as i32, (n / window.0) as i32);
                let inside = x >= edge && y >= bar + edge && x < window.0 as i32 - edge && y < window.1 as i32 - edge;
                let word = y > 4 && y < 14 && (10..90).contains(&x) && x % 5 < 2;
                match (y < bar, inside) {
                    (true, _) => dot[..3].copy_from_slice(&[if word { 20 } else { 255 }; 3]),
                    (_, false) => dot[..3].copy_from_slice(&[if y == bar { 166 } else { 106 }; 3]),
                    _ => {}
                }
            }
            // The lines of the edge cross each other in the corners, and that says nothing.
            let found = look(&rgba, window, false).map(|look| (look.place, look.own, look.sure));
            assert_eq!(found, Some((place, (640, 360), true)), "bar {bar}, edge {edge}, dark sides {dark}");
        }
    }

    #[test]
    fn true_and_shrunk_pictures_are_left_alone() {
        let dots = drawing(800, 450);
        for size in [(800, 450), (667, 375), (640, 360)] {
            let (rgba, whole) = screen(&dots, (800, 450), size, false);
            let size = (size.0 as u32, size.1 as u32);
            let found = look(&rgba, whole, true).map(|look| (look.content(), look.own, look.way, look.sure));
            assert_eq!(found, Some((size, size, None, true)));
        }
    }

    #[test]
    fn an_odd_size_needs_the_shape_of_a_picture() {
        let (screen, old) = (Rect::new(0, 0, 1920, 1080), Rect::new(0, 0, 800, 600));
        for (own, place) in [((1100, 619), screen), ((900, 675), screen), ((700, 525), old), ((623, 467), old)] {
            assert!(has_a_shape(own, &place), "{own:?}");
        }
        // These three came from soft drawings that were not stretched at all.
        for own in [(746, 566), (605, 458), (973, 724)] {
            assert!(!has_a_shape(own, &old), "{own:?}");
        }
    }

    #[test]
    fn empty_pictures_say_nothing() {
        for light in [0, 200] {
            assert_eq!(look(&vec![light; 640 * 360 * 4], (640, 360), true), None);
        }
        assert_eq!(look(&[], (0, 0), true), None);
        assert_eq!(look(&[1, 2, 3], (640, 360), true), None);
    }

    /// Lines that stand far apart fit to several sizes. But whatever is found, it must give the same picture again.
    #[test]
    fn what_is_found_gives_the_same_picture_again() {
        let lines: Vec<f32> =
            (0..400 * 300).map(|i| if i % 400 % 20 == 0 || i / 400 % 20 == 0 { 90.0 } else { 230.0 }).collect();
        for (dots, own, big) in [(lines, (400, 300), (667, 500)), (drawing(400, 300), (400, 300), (720, 540))] {
            let (rgba, (w, h)) = screen(&dots, own, big, false);
            // The lines alone may say too little.
            let Some(plan) = look(&rgba, (w, h), true).and_then(|look| look.plan()) else {
                assert_eq!(big, (667, 500));
                continue;
            };
            for y in (plan.place.y..plan.place.bottom()).step_by(9) {
                let start = y as usize * w + plan.place.x as usize;
                let row: Vec<f32> = (start..start + plan.place.w as usize).map(|n| f32::from(rgba[n * 4])).collect();
                let again = plan.forth[0].apply(&plan.back[0].apply(&row));
                assert!(row.iter().zip(&again).all(|(a, b)| (a - b).abs() < 3.0), "row {y}");
            }
        }
    }

    /// Pages that a game draws dot for dot, but with nothing on them except thin lines at regular distances. Dots that
    /// are only repeated would not show there, so several sizes fit by chance.
    #[test]
    fn a_page_of_lines_or_tiles_is_left_alone() {
        let line = |at: usize, far: usize, dots: &[f32]| dots.get(at % far).copied().unwrap_or(0.0);
        for ((w, h), far, dots) in [
            ((1280, 720), 40, &[180.0][..]),
            ((1280, 720), 20, &[60.0]),
            ((1280, 739), 40, &[180.0]),
            ((1024, 768), 32, &[90.0, 90.0, 90.0]),
            ((1440, 1080), 36, &[28.0, 63.0, 28.0]),
        ] {
            let dot = |n: usize| 230.0 - line(n % w, far, dots).max(line(n / w, far, dots));
            let page: Vec<u8> = (0..w * h).flat_map(|n| [dot(n) as u8, dot(n) as u8, dot(n) as u8, 255]).collect();
            for thorough in [false, true] {
                let found = look(&page, (w, h), thorough);
                assert!(found.is_none_or(|look| look.way.is_none() && !look.sure), "{w}x{h}, a line every {far} dots");
            }
        }
    }

    /// The start page of a game with nothing but a sign on it. One long edge must not count as many.
    #[test]
    fn one_edge_is_only_one_witness() {
        for edge in 300..310 {
            let inside = |n: usize| (edge..900).contains(&(n % 1600)) && (edge..700).contains(&(n / 1600));
            let page: Vec<u8> = (0..1600 * 900).flat_map(|n| [if inside(n) { 40 } else { 230 }; 4]).collect();
            let found = look(&page, (1600, 900), true);
            assert!(found.is_none_or(|look| look.way.is_none() && !look.sure), "{edge}: {found:?}");
        }
    }

    /// The height stays, or even gets smaller, and only the width grows. Such windows exist, and nothing may break.
    #[test]
    fn a_picture_that_was_only_pulled_wider_breaks_nothing() {
        let dots = drawing(640, 480);
        for mix in [Mix::Lines, Mix::Repeat(Between::Next), Mix::Repeat(Between::Any)] {
            for high in [480, 300, 479, 481] {
                let place = Rect::new(0, 0, 960, high);
                let way = Way::new(mix, At::Middle, false);
                let rgba = stretched(&dots, (640, 480), place, way, (960, high as usize));
                let found = look(&rgba, (960, high as usize), true).unwrap();
                assert!(found.own == (640, 480) || found.way.is_none(), "{mix:?}, {high} high: {found:?}");
            }
        }
    }

    /// Windows with any size, and with a menu bar.
    #[test]
    fn a_picture_may_begin_between_two_dots() {
        let lit = Rect::new(25, 0, 1870, 1052);
        let spot = Spot::inside(Rect::new(0, 0, 1920, 1052), (1600, 900), &lit);
        assert_eq!((spot.place, spot.first), (lit, [0, 0]));
        assert!((spot.spans[0].start + 0.111).abs() < 0.001 && (spot.spans[0].long - 1870.222).abs() < 0.001);
        assert_eq!(spot.spans[1], Span::new(900, 1052));
        let spot = Spot::inside(Rect::new(0, 20, 1920, 1032), (1280, 720), &Rect::new(300, 100, 800, 500));
        assert_eq!((spot.place, spot.first), (Rect::new(43, 20, 1834, 1032), [257, 80]));
    }

    #[test]
    fn only_pictures_that_agree_decide() {
        let (small, true_) = (seen((1600, 900), (1280, 720)), seen((1600, 900), (1600, 900)));
        let mut search = Search::default();
        assert_eq!([small, small, true_, small, small].map(|look| search.add(look)), [None; 5]);
        assert_eq!(search.add(small), Some(small));
        // Dark scenes seem to be smaller, and they come first here.
        let dark = seen((1600, 880), (1280, 704));
        let mut search = Search::default();
        assert_eq!([dark, dark, small, dark, small, dark].map(|look| search.add(look)), [None; 6]);
        assert_eq!(search.add(small), Some(small));
    }

    #[test]
    fn each_real_game_gets_its_screen() {
        let (usual, desktop) = ((1600, 1000), (1920, 1080));
        let first = |content, own| better_for_full(usual, true, desktop, seen(content, own));
        let later = |screen, content, own| better_for_full(screen, false, desktop, seen(content, own));
        // WHITE ALBUM2 in its own full screen stretches 1280x720.
        assert_eq!(first((1600, 900), (1280, 720)), Some((1280, 720)));
        assert_eq!(later((1280, 720), (1280, 720), (1280, 720)), None);
        // ネコぱら vol.4 and After made their 1920x1080 smaller.
        assert_eq!(first((1600, 900), (1600, 900)), Some((1920, 1080)));
        assert_eq!(later((1920, 1080), (1920, 1080), (1920, 1080)), None);
        // A game with 1600x900 looks the same at first. With the bigger screen it has to stretch, and then its size is
        // known.
        assert_eq!(later((1920, 1080), (1920, 1080), (1600, 900)), Some((1600, 900)));
        assert_eq!(later((1600, 900), (1600, 900), (1600, 900)), None);
        // An old game with 4:3, and a 3D game that fills every screen.
        assert_eq!(first((1333, 1000), (800, 600)), Some((800, 600)));
        assert_eq!(first((1600, 1000), (1600, 1000)), Some(desktop));
        assert_eq!(later(desktop, desktop, desktop), None);
        // One novel would like 1600x900 and gets 1600x882.
        assert_eq!(better_for_window(usual, usual, (1600, 882)), Some((1920, 1200)));
        assert_eq!(better_for_window((1920, 1200), usual, (1600, 900)), None);
        assert_eq!(better_for_window(usual, usual, (1592, 896)), Some((1920, 1200)));
        // The others have room. Fate/stay night (the last one) only just.
        for window in [(1280, 739), (1284, 743), (1024, 576), (1280, 720), (1284, 982)] {
            assert_eq!(better_for_window(usual, usual, window), None);
        }
        // WHITE ALBUM2 runs in a window again.
        assert_eq!(better_for_window((1280, 720), usual, (1280, 739)), Some(usual));
    }
}
