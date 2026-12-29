//! How games make their own picture bigger, and how to take that back. Only numbers, the same on every system.
//!
//! Each dot of a stretched picture is a mix of a few dots of the small one, with fixed shares. So the small picture can
//! be worked out again: it is the one that fits best to all dots of the big one. These numbers depend only on the sizes
//! and the way of stretching, not on the picture. They are worked out once, and the graphics card does the rest.
use serde::{Deserialize, Serialize};

use crate::sizes::Rect;

/// No way of stretching mixes more dots than this in one direction.
const MOST: usize = 6;
/// Shares of far dots that are this small together may be left out. The second number is for pictures that were mixed
/// as real light: next to white paper, a small part of its light makes a black line much brighter.
const SMALL: [f64; 2] = [1.0 / 400.0, 1.0 / 10_000.0];
/// Keeps the calculation calm where a small dot hardly shows in the big picture.
const CALM: f64 = 1e-4;

/// One way of making a picture bigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Way {
    pub mix: Mix,
    pub at: At,
    /// The brightness is mixed as real light. Otherwise the plain numbers for the colours are mixed.
    pub light: bool,
}

/// How a new dot gets its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mix {
    /// Straight lines between the nearest dots, as every graphics card does it.
    Lines,
    /// The same, but around the picture everything is black, so its last dots are darker. Proton does that for a game
    /// that asks for a smaller screen.
    Fade,
    /// Every dot is a block. Where two blocks meet inside a dot of the screen, that one is mixed.
    Blocks,
    /// Every dot is a block, and dots are only repeated.
    Repeat(Between),
    /// A curve through the four nearest dots. The number says how far it swings out: 100 is the most.
    Curve(u8),
    /// A soft curve that does not go through the dots. The number says how soft, 100 is the most.
    Soft(u8),
    /// Lanczos, with so many waves on each side.
    Waves(u8),
}

/// With repeated dots, one can lie right between two small ones. This is the one that it takes then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Between {
    Next,
    Last,
    /// Some cards leave it to chance.
    Any,
}

/// Where the dots of the small picture lie in the big one. Only the first one is right. The others are old mistakes, by
/// half a dot, that many programs make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    Middle,
    /// The first dot of the big picture is the first one of the small picture.
    Corner,
    /// Half a dot of the big picture too far to the right.
    Early,
    /// Half a dot of the small picture too far to the left.
    Late,
    /// The first and the last dots of both pictures lie on each other.
    Ends,
}

/// The dots of the small picture that make one dot of the big picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    pub first: usize,
    pub count: usize,
    share: [f64; MOST],
}

impl Shares {
    /// Counted from this dot on.
    pub(crate) fn counted_from(self, dot: usize) -> Self {
        Self { first: self.first - dot, ..self }
    }
    pub fn all(&self) -> impl Iterator<Item = (usize, f64)> {
        self.share[..self.count].iter().enumerate().map(|(n, share)| (self.first + n, *share))
    }

    /// Collects shares. Beyond the edge of the picture its last dot counts, or there is nothing but black.
    fn collect(small: usize, first: i64, black: bool, shares: impl Iterator<Item = f64>) -> Self {
        let inside = |dot: i64| dot.clamp(0, small as i64 - 1) as usize;
        let mut all = Self { first: inside(first), count: 0, share: [0.0; MOST] };
        let mut sum = 0.0;
        for (n, share) in shares.take(MOST).enumerate() {
            let dot = first + n as i64;
            let place = inside(dot) - all.first;
            all.share[place] += if black && inside(dot) as i64 != dot { 0.0 } else { share };
            all.count = all.count.max(place + 1);
            sum += share;
        }
        all.share.iter_mut().for_each(|share| *share /= sum);
        all
    }

    /// 1, or less where the picture is mixed with the black around it.
    fn sum(&self) -> f64 {
        self.share.iter().sum()
    }
}

/// One direction of a stretched picture, across or down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// So many dots became so many.
    pub small: usize,
    pub big: usize,
    /// Where the picture really begins, counted from the first dot that it covers, and how long it really is. A game
    /// that keeps the shape of its picture in a window of any size does not get whole numbers.
    pub start: f64,
    pub long: f64,
}

impl Span {
    pub fn new(small: usize, big: usize) -> Self {
        Self { small, big, start: 0.0, long: big as f64 }
    }
}

impl Way {
    pub const fn new(mix: Mix, at: At, light: bool) -> Self {
        Self { mix, at, light }
    }

    /// Which dots of the small picture make this dot of the big one.
    pub fn shares(&self, dot: usize, span: &Span) -> Shares {
        self.moved(dot, span, 0.0)
    }

    /// The same if the small picture stood so many dots further to the left. For comparing with what is wrong.
    pub(crate) fn moved(&self, dot: usize, span: &Span, by: f64) -> Shares {
        let (small, x, times) = (span.small, dot as f64 - span.start, span.small as f64 / span.long);
        let ends = (small as f64 - 1.0) / (span.long - 1.0).max(1.0);
        let at = by
            + match self.at {
                At::Middle => (x + 0.5) * times - 0.5,
                At::Corner => x * times,
                At::Early => x * times - 0.5,
                At::Late => (x + 0.5) * times,
                At::Ends => x * ends,
            };
        let around = |far: i64, share: &dyn Fn(f64) -> f64| {
            let first = at.floor() as i64 + 1 - far;
            let shares = (0..2 * far).map(|n| share((at - (first + n) as f64).abs()));
            Shares::collect(small, first, self.mix == Mix::Fade, shares)
        };
        match self.mix {
            Mix::Lines | Mix::Fade => around(1, &|far| (1.0 - far).max(0.0)),
            Mix::Curve(swing) => around(2, &|far| curve(far, 0.0, f64::from(swing) / 100.0)),
            Mix::Soft(soft) => around(2, &|far| curve(far, f64::from(soft) / 100.0, 0.5 - f64::from(soft) / 200.0)),
            Mix::Waves(count) => around(count.clamp(1, 3).into(), &|far| waves(far, count.into())),
            Mix::Repeat(between) => {
                let more = if between == Between::Last { -1e-6 } else { 1e-6 };
                Shares::collect(small, (at + 0.5 + more).floor() as i64, false, [1.0].into_iter())
            }
            Mix::Blocks => {
                // This dot of the big picture covers the small one from here to there.
                let (from, to) = (at + 0.5 - times / 2.0, at + 0.5 + times / 2.0);
                let first = from.floor();
                let part = |n: usize| (to.min(first + n as f64 + 1.0) - from.max(first + n as f64)).max(0.0);
                Shares::collect(small, first as i64, false, (0..3).map(part))
            }
        }
    }

    /// Next to hard edges the curve swings over white and under black, and there the numbers are cut off.
    pub fn swings(&self) -> bool {
        matches!(self.mix, Mix::Curve(1..) | Mix::Waves(_) | Mix::Soft(..100))
    }

    /// Nobody can know from which small dot this one is repeated.
    pub fn is_open(&self, dot: usize, span: &Span) -> bool {
        let between = (dot as f64 + 0.5 - span.start) * span.small as f64 / span.long;
        self.mix == Mix::Repeat(Between::Any) && (between - between.round()).abs() < 1e-6
    }
}

/// The family of curves of Mitchell and Netravali. `soft` and `swing` are their B and C.
fn curve(far: f64, soft: f64, swing: f64) -> f64 {
    let (one, two, three) = (far, far * far, far * far * far);
    let sum = if far < 1.0 {
        (12.0 - 9.0 * soft - 6.0 * swing) * three + (12.0 * soft + 6.0 * swing - 18.0) * two + 6.0 - 2.0 * soft
    } else if far < 2.0 {
        (6.0 * soft + 30.0 * swing) * two - (soft + 6.0 * swing) * three - (12.0 * soft + 48.0 * swing) * one
            + 8.0 * soft
            + 24.0 * swing
    } else {
        0.0
    };
    sum / 6.0
}

fn waves(far: f64, count: f64) -> f64 {
    let wave = |x: f64| if x < 1e-9 { 1.0 } else { (x * std::f64::consts::PI).sin() / (x * std::f64::consts::PI) };
    if far < count { wave(far) * wave(far / count) } else { 0.0 }
}

/// Numbers for one direction: from which dots each new one is made.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// How many new dots there are.
    pub long: usize,
    /// Dots that are read for every new one.
    pub count: usize,
    /// Row by row: first the number of the first dot to read, then `count` rows with the share of each one.
    pub values: Vec<f32>,
}

impl Table {
    /// `rows`: the first dot to read, and the shares, for every new dot.
    fn new(rows: &[(usize, Vec<f64>)], from: usize) -> Self {
        let (long, count) = (rows.len(), rows.iter().map(|(_, shares)| shares.len()).max().unwrap_or(1));
        let mut values = vec![0.0; long * (count + 1)];
        for (me, (first, shares)) in rows.iter().enumerate() {
            // At the end of the picture it reads a few dots before the first one too, with no share.
            let start = (*first).min(from.saturating_sub(count));
            values[me] = start as f32;
            for (n, share) in shares.iter().enumerate() {
                values[(first - start + n + 1) * long + me] = *share as f32;
            }
        }
        Self { long, count, values }
    }

    /// From the small picture to the big one, as the game did it. Where nobody can know it, there are no shares at all.
    pub fn forth(way: Way, span: &Span) -> Self {
        let row = |dot: usize| {
            let (shares, open) = (way.shares(dot, span), way.is_open(dot, span));
            (shares.first, shares.all().map(|(_, share)| if open { 0.0 } else { share }).collect())
        };
        Self::new(&(0..span.big).map(row).collect::<Vec<_>>(), span.small)
    }

    /// From the big picture to the small one: the one that fits best to all dots of the big one.
    pub fn back(way: Way, span: &Span) -> Self {
        let Span { small, big, .. } = *span;
        let made: Vec<Shares> = (0..big).map(|dot| way.shares(dot, span)).collect();
        let counts = |dot: usize| !way.is_open(dot, span);
        let mut fit = Fit::new(small);
        (0..big).filter(|dot| counts(*dot)).for_each(|dot| fit.add(&made[dot]));
        fit.prepare();
        let mut one = vec![0.0; small];
        let row = |me: usize| {
            one.fill(0.0);
            one[me] = 1.0;
            fit.solve(&mut one);
            let of = |dot: usize| {
                let sum = || made[dot].all().map(|(n, share)| one[n] * share).sum::<f64>();
                if counts(dot) { sum() } else { 0.0 }
            };
            // Only dots near this one can have a share that counts.
            let (middle, far) = ((me * 2 + 1) * big / (2 * small), 40 * big / small);
            let (start, end) = (middle.saturating_sub(far), (middle + far + 1).min(big));
            let shares: Vec<f64> = (start..end).map(of).collect();
            shorten(start, &shares, SMALL[usize::from(way.light)], &|dot| made[dot].sum())
        };
        Self::new(&(0..small).map(row).collect::<Vec<_>>(), big)
    }

    /// Which new dots change when the old ones from `from` to `to` do: the first one, and the one after the last one.
    pub fn touched(&self, from: usize, to: usize) -> (usize, usize) {
        let reads = |me: &usize| {
            let first = self.values[*me] as usize;
            first < to && first + self.count > from
        };
        let start = (0..self.long).find(reads).unwrap_or(0);
        (start, (start..self.long).rev().find(reads).map_or(start, |last| last + 1))
    }

    /// The same for one line of numbers. For tests, and it shows what the graphics card does.
    pub fn apply(&self, line: &[f32]) -> Vec<f32> {
        let of = |me: usize| {
            let first = self.values[me] as usize;
            let part = |n: usize| self.values[(n + 1) * self.long + me] * line.get(first + n).copied().unwrap_or(0.0);
            (0..self.count).map(part).sum()
        };
        (0..self.long).map(of).collect()
    }
}

/// How a game stretched its picture, with all numbers for taking that back.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Where the stretched picture stands in the game's whole one.
    pub place: Rect,
    /// Everything between `place` and this was black. If it is not any more, the picture has another place.
    pub room: Rect,
    /// Its size before that.
    pub own: (i32, i32),
    pub way: Way,
    /// Across and down.
    pub back: [Table; 2],
    pub forth: [Table; 2],
}

impl Plan {
    /// `spans`: across and down. This takes a few hundredths of a second.
    pub fn new((x, y): (i32, i32), spans: &[Span; 2], way: Way) -> Self {
        let [across, down] = spans;
        let place = Rect::new(x, y, across.big as i32, down.big as i32);
        let [back, forth] = [Table::back, Table::forth].map(|table| [table(way, across), table(way, down)]);
        Self { place, room: place, own: (across.small as i32, down.small as i32), way, back, forth }
    }
}

/// Leaves out what is far away and hardly counts, `left` at most. A flat colour stays what it is. `bright`: how bright
/// a white picture is at a dot, after it was stretched.
fn shorten(start: usize, shares: &[f64], mut left: f64, bright: &dyn Fn(usize) -> f64) -> (usize, Vec<f64>) {
    let (mut from, mut to) = (0, shares.len());
    while to - from > 1 {
        let (first, last) = (shares[from].abs(), shares[to - 1].abs());
        left -= first.min(last);
        if left < 0.0 {
            break;
        }
        if first <= last { from += 1 } else { to -= 1 }
    }
    let sum: f64 = (from..to).map(|n| shares[n] * bright(start + n)).sum();
    let sum = if sum.abs() < 0.1 { 1.0 } else { sum };
    (start + from, shares[from..to].iter().map(|share| share / sum).collect())
}

/// Finds the small dots that fit best to many big ones. Each equation is about a few neighbours only, so this is quick.
pub(crate) struct Fit {
    /// For each small dot: its own number, and those that it shares with the next ones.
    rows: Vec<[f64; MOST]>,
}

impl Fit {
    pub fn new(small: usize) -> Self {
        let mut row = [0.0; MOST];
        row[0] = CALM;
        Self { rows: vec![row; small] }
    }

    /// One more dot of the big picture is known.
    pub fn add(&mut self, made: &Shares) {
        for (n, one) in made.all() {
            for (m, two) in made.all().filter(|(m, _)| *m >= n) {
                self.rows[n][m - n] += one * two;
            }
        }
    }

    /// Small dots that are seen somewhere in the big picture.
    pub fn seen(&self) -> usize {
        self.rows.iter().filter(|row| row[0] > 2.0 * CALM).count()
    }

    pub fn prepare(&mut self) {
        for me in 0..self.rows.len() {
            let row = self.rows[me];
            for n in 1..MOST.min(self.rows.len() - me) {
                let part = row[n] / row[0];
                for m in n..MOST {
                    self.rows[me + n][m - n] -= part * row[m];
                }
                self.rows[me][n] = part;
            }
        }
    }

    /// `line`: for each small dot what all big ones say about it. Afterwards it holds the small dots.
    pub fn solve(&self, line: &mut [f64]) {
        let long = self.rows.len();
        for me in 0..long {
            let now = line[me];
            if now != 0.0 {
                (1..MOST.min(long - me)).for_each(|n| line[me + n] -= self.rows[me][n] * now);
            }
        }
        for me in (0..long).rev() {
            let after: f64 = (1..MOST.min(long - me)).map(|n| self.rows[me][n] * line[me + n]).sum();
            line[me] = line[me] / self.rows[me][0] - after;
        }
    }
}

/// From a number for a colour, 0 to 255, to real light, 0 to 1.
pub fn to_light(number: f32) -> f32 {
    let part = number / 255.0;
    if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
}

/// The way back.
pub fn to_colour(light: f32) -> f32 {
    let light = light.clamp(0.0, 1.0);
    255.0 * if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXES: [Mix; 13] = [
        Mix::Lines,
        Mix::Fade,
        Mix::Blocks,
        Mix::Repeat(Between::Next),
        Mix::Repeat(Between::Last),
        Mix::Repeat(Between::Any),
        Mix::Curve(50),
        Mix::Curve(75),
        Mix::Curve(100),
        Mix::Waves(2),
        Mix::Waves(3),
        Mix::Soft(33),
        Mix::Soft(100),
    ];
    const PLACES: [At; 5] = [At::Middle, At::Corner, At::Early, At::Late, At::Ends];

    /// Numbers that look like chance, but are always the same.
    fn line(long: usize) -> Vec<f32> {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as f32
        };
        (0..long).map(|_| next()).collect()
    }

    #[test]
    fn all_shares_together_are_one() {
        for mix in MIXES {
            for at in PLACES {
                for (small, big) in [(1280, 1920), (800, 1440), (640, 1280), (900, 1080), (1000, 1010)] {
                    for dot in [0, 1, 2, 500, big - 2, big - 1] {
                        let shares = Way::new(mix, at, false).shares(dot, &Span::new(small, big));
                        let sum: f64 = shares.all().map(|(_, share)| share).sum();
                        let right = (sum - 1.0).abs() < 1e-9 || (mix == Mix::Fade && dot != 500 && sum < 1.0);
                        assert!(right, "{mix:?} {at:?} {small} to {big}, dot {dot}: {sum}");
                        assert!(shares.first + shares.count <= small);
                    }
                }
            }
        }
    }

    /// Measured on real programs: how one bright dot is spread when 1280 dots become 1920.
    #[test]
    fn known_programs_mix_like_this() {
        let of = |mix, at, from: usize| {
            let way = Way::new(mix, at, false);
            let span = Span::new(1280, 1920);
            let share = |dot: usize| way.shares(dot, &span).all().find(|(n, _)| *n == from).map_or(0.0, |s| s.1);
            (from * 3 / 2 - 3..from * 3 / 2 + 6).map(|dot| (share(dot) * 1000.0).round() as i32).collect::<Vec<_>>()
        };
        // An ordinary card.
        assert_eq!(of(Mix::Lines, At::Middle, 43), [0, 0, 0, 500, 833, 167, 0, 0, 0]);
        // Wine's old way of drawing.
        assert_eq!(of(Mix::Lines, At::Corner, 43), [0, 0, 0, 667, 667, 0, 0, 0, 0]);
        assert_eq!(of(Mix::Lines, At::Corner, 60), [0, 0, 333, 1000, 333, 0, 0, 0, 0]);
        // Proton, for a game that asks for a smaller screen. The last dot of the big picture is a third black.
        assert_eq!(of(Mix::Fade, At::Corner, 1278), [0, 0, 333, 1000, 333, 0, 0, 0, 0]);
        assert_eq!(of(Mix::Fade, At::Corner, 1279), [0, 0, 0, 667, 667, 0, 0, 0, 0]);
        // Direct3D 9 without the half dot that belongs to it.
        assert_eq!(of(Mix::Lines, At::Early, 43), [0, 0, 0, 167, 833, 500, 0, 0, 0]);
        // DXVK, when the picture of a game is smaller than its window.
        assert_eq!(of(Mix::Blocks, At::Middle, 43), [0, 0, 0, 500, 1000, 0, 0, 0, 0]);
        assert_eq!(of(Mix::Blocks, At::Middle, 60), [0, 0, 0, 1000, 500, 0, 0, 0, 0]);
        // A game made with System 4.
        assert_eq!(of(Mix::Curve(100), At::Late, 61), [0, -148, 407, 1000, 407, -148, 0, 0, 0]);
        assert_eq!(of(Mix::Curve(100), At::Late, 62), [-74, 0, 815, 815, 0, -74, 0, 0, 0]);
    }

    #[test]
    fn a_stretched_line_comes_back() {
        // Only right in the middle a dot can lie between two others.
        let sure = |way: &Way| way.mix != Mix::Repeat(Between::Any) || way.at == At::Middle;
        for mix in MIXES {
            for at in PLACES.into_iter().filter(|at| sure(&Way::new(mix, *at, false))) {
                for (small, big) in [(1280, 1920), (800, 1440), (640, 1280), (900, 1080), (720, 768), (320, 1440)] {
                    let (way, span) = (Way::new(mix, at, false), Span::new(small, big));
                    let own = line(small);
                    let stretched = Table::forth(way, &span).apply(&own);
                    let rounded: Vec<f32> = stretched.iter().map(|dot| dot.round()).collect();
                    let table = Table::back(way, &span);
                    let back = table.apply(&rounded);
                    let off = |(a, b): (&f32, &f32)| (a - b).abs();
                    let most = own.iter().zip(&back).map(off).fold(0.0, f32::max);
                    let sum: f32 = own.iter().zip(&back).map(off).sum();
                    let case = format!("{way:?} {small} to {big}: {most} at most, {} dots are read", table.count);
                    assert!(sum / (small as f32) < 1.0 && most < 6.0 && table.count < 120, "{case}");
                }
            }
        }
    }

    #[test]
    fn light_and_back() {
        assert!((0..=255).all(|n| (to_colour(to_light(n as f32)) - n as f32).abs() < 0.01));
    }

    /// Black lines on white paper, mixed as light. The black ones must come back as black.
    #[test]
    fn dark_lines_next_to_white_paper_come_back() {
        for (small, big) in [(640, 1440), (800, 1440), (1024, 1440), (1280, 1920)] {
            let (way, span) = (Way::new(Mix::Fade, At::Corner, true), Span::new(small, big));
            let own: Vec<f32> = line(small).iter().map(|dot| if *dot < 60.0 { dot / 4.0 } else { 255.0 }).collect();
            let light = |line: &[f32]| line.iter().map(|dot| to_light(*dot)).collect::<Vec<_>>();
            let colour = |line: &[f32]| line.iter().map(|dot| to_colour(*dot).round()).collect::<Vec<_>>();
            let stretched = colour(&Table::forth(way, &span).apply(&light(&own)));
            let table = Table::back(way, &span);
            let back = colour(&table.apply(&light(&stretched)));
            let sum: f32 = own.iter().zip(&back).map(|(a, b)| (a - b).abs()).sum();
            assert!(sum / (small as f32) < 1.0, "{small} to {big}: {} off", sum / small as f32);
            assert!(table.count < 90, "{small} to {big}: {} dots are read", table.count);
        }
    }

    #[test]
    fn a_small_change_touches_little() {
        let way = Way::new(Mix::Lines, At::Middle, false);
        let span = Span::new(1280, 1920);
        for table in [Table::back(way, &span), Table::forth(way, &span)] {
            let old = if table.long == 1280 { 1920 } else { 1280 };
            for (from, to) in [(0, 1), (500, 510), (old - 3, old), (0, old)] {
                let line = |new: f32| (0..old).map(|n| if n >= from && n < to { new } else { 9.0 }).collect::<Vec<_>>();
                let (one, two) = (table.apply(&line(9.0)), table.apply(&line(90.0)));
                let (start, end) = table.touched(from, to);
                assert!((0..table.long).all(|n| one[n] == two[n] || (start..end).contains(&n)), "{from} to {to}");
                assert!(end - start <= (to - from) * table.long / old + 2 * table.count + 2);
            }
        }
    }

    #[test]
    fn a_flat_colour_stays_what_it_is() {
        for (mix, at) in [(Mix::Lines, At::Middle), (Mix::Curve(100), At::Late), (Mix::Fade, At::Corner)] {
            let (way, span) = (Way::new(mix, at, false), Span::new(1280, 1920));
            let back = Table::back(way, &span).apply(&Table::forth(way, &span).apply(&vec![200.0; 1280]));
            assert!(back.iter().all(|dot| (dot - 200.0).abs() < 0.01), "{mix:?}");
        }
    }
}
