//! How the pictures of the game's windows come to us. Usually the X server only says where a picture lies on the
//! graphics card, and nothing is copied. That fails when the X server draws without the card, with another card or with
//! another driver than ours. Then it copies the picture into memory that both can read. That takes a bit longer, but it
//! works everywhere.
//!
//! Some drivers take a picture of another program without a word, and then it is black. So the first one of each form is
//! compared with a copy.
use std::{collections::HashMap, time::Instant};

use anyhow::{Context, Error, Result, anyhow};
use shiocore::Rect;
use smithay::{
    backend::{
        allocator::{Buffer as _, Format, Fourcc, dmabuf::Dmabuf},
        renderer::{
            ImportDma, ImportMem, Renderer as _, Texture,
            gles::{GlesRenderer, GlesTexture},
        },
    },
    utils::Rectangle,
};

use super::{
    ready::{Asked, Borrowed, Ready},
    x::{Copy, Named, X},
};
use crate::say;

/// After so many faults in a row the direct way is not tried any more.
const FAULTS: u32 = 3;
/// A game draws into two to four places in turn. One that was not used for so many pictures is forgotten.
const ROUND: u64 = 8;

/// A window's picture on the graphics card.
pub struct Picture {
    /// The number of the place where it lies.
    pub place: u64,
    pub dots: Dmabuf,
}

/// The places where the pictures of one window lie. To tell the driver about a place takes about half a thousandth of
/// a second, and when it cleans up behind that, up to thirty. So it hears of each one only once.
#[derive(Default)]
struct Places {
    /// So many pictures came until now.
    count: u64,
    /// Each one with the number of the last picture that lay there.
    known: Vec<(u64, Picture)>,
}

impl Places {
    fn find(&mut self, new: Picture) -> &Dmabuf {
        self.count += 1;
        let (count, form) = (self.count, |dots: &Dmabuf| (dots.size(), dots.format()));
        self.known.retain(|(last, old)| form(&old.dots) == form(&new.dots) && last + ROUND > count);
        let same = |old: &Picture| old.place == new.place && old.dots.offsets().eq(new.dots.offsets());
        let at = self.known.iter().position(|(_, old)| same(old)).unwrap_or(self.known.len());
        if at == self.known.len() {
            self.known.push((count, new));
        }
        self.known[at].0 = count;
        &self.known[at].1.dots
    }
}

/// The newest finished picture of a window.
struct There {
    what: What,
    borrowed: Option<Borrowed>,
}
enum What {
    OnCard(Dmabuf),
    Copied(GlesTexture),
}

/// What became of a question.
pub enum Asking {
    /// The answer comes later.
    Waits,
    /// The picture can be taken now.
    There,
    /// Nobody can answer any more.
    Never(Error),
}

/// How a picture on the card looks beside the X server's own copy of it.
#[derive(Debug, PartialEq)]
enum Beside {
    Same,
    Other,
    /// It is one plain colour, but the copy is not.
    Blank,
    /// There is nothing to see in the copy.
    Empty,
}

pub struct Pictures {
    /// Knows when a picture is finished. None: nobody can say it, or we are off. Then each one is taken as it is.
    pub ready: Option<Ready>,
    faults: u32,
    /// Pictures of these forms were seen to be right.
    right: Vec<Format>,
    /// How sure it is that the card shows us something else than the game's picture, up to `FAULTS`.
    wrong: u32,
    there: HashMap<u32, There>,
    places: HashMap<u32, Places>,
    /// The last copy of each window. The next one goes to the same place on the card.
    copies: HashMap<u32, GlesTexture>,
}

impl Pictures {
    /// `other_card`: the X server works with another card than we. That one can have its own order for the dots of a
    /// picture, and older drivers do not say which one, so the direct way could show nonsense.
    pub fn new(other_card: bool) -> Self {
        let (there, places, copies) = (HashMap::new(), HashMap::new(), HashMap::new());
        let faults = if other_card { FAULTS } else { 0 };
        Self { ready: None, faults, right: Vec::new(), wrong: 0, there, places, copies }
    }

    /// The direct way does not work here.
    fn copies_all(&self) -> bool {
        self.faults >= FAULTS || self.wrong >= FAULTS
    }

    /// This window's pictures come straight from the card, and nobody has seen yet that such ones are right.
    pub fn unproven(&self, window: u32) -> Option<Format> {
        match &self.there.get(&window)?.what {
            What::OnCard(dots) if !self.copies_all() => Some(dots.format()).filter(|form| !self.right.contains(form)),
            _ => None,
        }
    }

    /// Is a picture of this form really what the card shows us? `seen` is that, this part of the window. `still`: the
    /// game has drawn nothing since. The answer: it is not, so from now on everything is copied.
    pub fn prove(&mut self, form: Format, copy: &Copy, seen: &[u8], part: &Rect, still: bool) -> bool {
        // Colours of ten bits lie there in another way.
        let known = copy.format != Fourcc::Xrgb2101010;
        let beside = if known { beside(seen, part, copy.bytes, copy.size) } else { Beside::Same };
        // While the game moves, the copy is from another moment. And once can always be chance.
        let more = match beside {
            Beside::Same => {
                self.wrong = 0;
                self.right.push(form);
                return false;
            }
            Beside::Blank | Beside::Other if still => FAULTS - 1,
            Beside::Blank => 1,
            Beside::Other | Beside::Empty => 0,
        };
        self.wrong += more;
        self.copies_all()
    }

    /// If the picture that `newest` gives lies in a place of the game.
    pub fn borrowed(&self, window: u32) -> Option<Borrowed> {
        self.there.get(&window)?.borrowed
    }

    /// Asks when the newest picture of this window is finished. It came at the moment `since` at the earliest.
    pub fn ask(&mut self, x: &mut X, renderer: &mut GlesRenderer, window: u32, since: Instant) -> Result<Asking> {
        let Some(ready) = &mut self.ready else { return Ok(Asking::There) };
        let (named, picture) = match x.picture(window) {
            Ok(seen) => seen,
            Err(why) => {
                self.copy_instead(x, renderer, window, &why)?;
                // Without a place nobody finds the sign that belongs to it.
                let never = self.faults >= FAULTS;
                return Ok(if never { Asking::Never(anyhow!("all pictures are copied")) } else { Asking::There });
            }
        };
        Ok(ready.ask(x, window, since, named, picture).map_or_else(Asking::Never, |()| Asking::Waits))
    }
    pub fn waits_since(&self) -> Option<Instant> {
        self.ready.as_ref()?.waits_since()
    }

    /// These pictures are finished. Of each window only the newest one counts.
    pub fn take_all(&mut self, x: &mut X, renderer: &mut GlesRenderer, asked: Vec<Asked>) -> Result<()> {
        let newest: HashMap<u32, Asked> = asked.into_iter().map(|asked| (asked.window, asked)).collect();
        newest.into_values().try_for_each(|asked| {
            self.take(x, renderer, asked.window, &asked.named, asked.picture)?;
            self.there.entry(asked.window).and_modify(|there| there.borrowed = asked.borrowed);
            Ok(())
        })
    }

    fn take(&mut self, x: &mut X, renderer: &mut GlesRenderer, id: u32, named: &Named, picture: Picture) -> Result<()> {
        let what = if self.copies_all() {
            What::Copied(self.copy(x, renderer, id, named)?)
        } else {
            What::OnCard(self.places.entry(id).or_default().find(picture).clone())
        };
        self.there.insert(id, There { what, borrowed: None });
        Ok(())
    }

    /// The newest finished picture of this window, ready to be drawn. None: there is none yet.
    pub fn newest(&mut self, x: &mut X, renderer: &mut GlesRenderer, window: u32) -> Result<Option<GlesTexture>> {
        if self.ready.is_none() {
            self.look(x, renderer, window)?;
        }
        let dots = match self.there.get(&window).map(|there| &there.what) {
            None => return Ok(None),
            Some(What::Copied(copy)) => return Ok(Some(copy.clone())),
            Some(What::OnCard(dots)) => dots,
        };
        match renderer.import_dmabuf(dots, None) {
            Ok(picture) => {
                self.faults = 0;
                Ok(Some(picture))
            }
            Err(e) => {
                let why = anyhow!(e).context(format!("the card does not take {:?}", dots.format()));
                self.copy_instead(x, renderer, window, &why).map(Some)
            }
        }
    }

    /// Takes the picture that the window has now.
    fn look(&mut self, x: &mut X, renderer: &mut GlesRenderer, window: u32) -> Result<()> {
        if self.copies_all() {
            let copy = self.copy(x, renderer, window, &x.name(window)?)?;
            self.there.insert(window, There { what: What::Copied(copy), borrowed: None });
            return Ok(());
        }
        match x.picture(window) {
            Ok((named, picture)) => self.take(x, renderer, window, &named, picture),
            Err(why) => self.copy_instead(x, renderer, window, &why).map(drop),
        }
    }

    fn copy_instead(&mut self, x: &mut X, renderer: &mut GlesRenderer, id: u32, why: &Error) -> Result<GlesTexture> {
        // If the window is gone, this fails too, and nobody is to blame.
        let copy = self.copy(x, renderer, id, &x.name(id)?)?;
        self.faults += 1;
        say!("the game's picture has to be copied: {why:#}");
        self.there.insert(id, There { what: What::Copied(copy.clone()), borrowed: None });
        Ok(copy)
    }

    fn copy(&mut self, x: &mut X, renderer: &mut GlesRenderer, window: u32, named: &Named) -> Result<GlesTexture> {
        let copy = x.copy(named)?;
        let size = copy.size.into();
        if let Some(place) = self.copies.get(&window).filter(|old| old.size() == size) {
            renderer.update_memory(place, copy.bytes, Rectangle::from_size(size)).context("the copied picture")?;
            return Ok(place.clone());
        }
        let place = renderer.import_memory(copy.bytes, copy.format, size, false).context("the copied picture")?;
        self.copies.insert(window, place.clone());
        Ok(place)
    }

    /// The other windows are gone.
    pub fn keep_only(&mut self, there: impl Fn(u32) -> bool) {
        self.there.retain(|window, _| there(*window));
        self.places.retain(|window, _| there(*window));
        self.copies.retain(|window, _| there(*window));
        self.ready.iter_mut().for_each(|ready| ready.forget(|window| !there(window)));
    }

    /// We are off. The game's pictures need a lot of room on the card, and nobody may keep that busy.
    pub fn forget_all(&mut self, renderer: &mut GlesRenderer) {
        self.ready = None;
        self.keep_only(|_| false);
        if let Err(e) = renderer.cleanup_texture_cache() {
            say!("the graphics card: {e}");
        }
    }
}

/// `seen`: this part of a window, as the card shows it to us. `copy`: the whole window from the X server. Moving things
/// can be somewhere else meanwhile. So it only has to be much nearer to the copy than one plain colour would be.
fn beside(seen: &[u8], part: &Rect, copy: &[u8], (wide, high): (i32, i32)) -> Beside {
    let dot = |bytes: &[u8], at: i32| -> Option<[i64; 3]> {
        Some(bytes.get(usize::try_from(at).ok()? * 4..)?.first_chunk::<3>()?.map(i64::from))
    };
    // Every some dots are enough. The X server has blue first.
    let places = (0..part.h).step_by(5).flat_map(|y| (0..part.w).step_by(7).map(move |x| (x, y)));
    let places = places.filter(|(x, y)| (0..wide).contains(&(x + part.x)) && (0..high).contains(&(y + part.y)));
    let pairs = places.filter_map(|(x, y)| {
        let [r, g, b] = dot(seen, y * part.w + x)?;
        Some(([b, g, r], dot(copy, (y + part.y) * wide + x + part.x)?))
    });
    let (seen, copy): (Vec<[i64; 3]>, Vec<[i64; 3]>) = pairs.unzip();
    let apart = |a: &[i64; 3], b: &[i64; 3]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<i64>();
    let many = copy.len().max(1) as i64;
    let from_plain = |dots: &[[i64; 3]]| -> i64 {
        let middle = [0, 1, 2].map(|n| dots.iter().map(|dot| dot[n]).sum::<i64>() / many);
        dots.iter().map(|dot| apart(dot, &middle)).sum()
    };
    let ours: i64 = seen.iter().zip(&copy).map(|(seen, copy)| apart(seen, copy)).sum();
    let (plain, nothing) = (from_plain(&copy), many * 3);
    if plain < nothing {
        Beside::Empty
    } else if ours * 2 < plain {
        Beside::Same
    } else if from_plain(&seen) < nothing {
        Beside::Blank
    } else {
        Beside::Other
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use smithay::backend::allocator::{Modifier, dmabuf::DmabufFlags};

    use super::*;

    fn picture(place: u64, size: (i32, i32)) -> Picture {
        let mut dots = Dmabuf::builder(size, Fourcc::Xrgb8888, Modifier::Linear, DmabufFlags::empty());
        dots.add_plane(File::open("/dev/null").unwrap().into(), 0, 0, size.0 as u32 * 4);
        Picture { place, dots: dots.build().unwrap() }
    }

    #[test]
    fn a_place_is_told_to_the_driver_only_once() {
        let (mut places, small, big) = (Places::default(), (1280, 720), (1920, 1080));
        let first: Vec<_> = (1..=3).map(|place| places.find(picture(place, small)).clone()).collect();
        for round in 0..20 {
            for place in 1..=3 {
                assert!(*places.find(picture(place, small)) == first[place as usize - 1], "round {round}");
            }
        }
        // The game makes itself new places.
        for _ in 0..ROUND {
            places.find(picture(7, small));
        }
        assert_eq!(places.known.len(), 1);
        assert!(*places.find(picture(1, small)) != first[0]);
        // Another size: nothing that was there before comes back.
        places.find(picture(9, big));
        assert_eq!(places.known.len(), 1);
    }

    #[test]
    fn a_black_picture_is_found() {
        // The window has a menu bar of 4 dots that is not shown.
        let (wide, high, part) = (160, 104, Rect::new(0, 4, 160, 100));
        let make = |colour: &dyn Fn(i32, i32) -> [u8; 3]| -> Vec<u8> {
            (0..high)
                .flat_map(|y| {
                    (0..wide).flat_map(move |x| {
                        let [a, b, c] = colour(x, y);
                        [a, b, c, 0]
                    })
                })
                .collect()
        };
        let there = |shift: i32| {
            make(&move |x, y| [(x + shift) as u8, (y * 2) as u8, if (x + shift) / 40 % 2 == 0 { 250 } else { 20 }])
        };
        let seen = |copy: &[u8]| {
            copy[4 * 160 * 4..].chunks(4).flat_map(|dot| [dot[2], dot[1], dot[0], 255]).collect::<Vec<_>>()
        };
        let copy = there(0);
        let look = |seen: &[u8], copy: &[u8]| beside(seen, &part, copy, (wide, high));
        assert_eq!(look(&seen(&copy), &copy), Beside::Same);
        assert_eq!(look(&seen(&there(3)), &copy), Beside::Same, "it moved a little");
        assert_eq!(look(&vec![0; 160 * 100 * 4], &copy), Beside::Blank, "black");
        assert_eq!(look(&seen(&there(40)), &copy), Beside::Other, "all in the wrong place");
        // Dark, with a few bright letters.
        let night = make(&|x, y| if x % 20 == 7 && y % 10 < 6 { [200; 3] } else { [2; 3] });
        assert_eq!(look(&seen(&night), &night), Beside::Same);
        assert_eq!(look(&vec![0; 160 * 100 * 4], &night), Beside::Blank);
        let plain = make(&|_, _| [90; 3]);
        assert_eq!(look(&vec![0; 160 * 100 * 4], &plain), Beside::Empty, "nobody can say it");
        assert_eq!(look(&[], &copy), Beside::Empty, "broken");
    }

    #[test]
    fn one_look_is_never_enough_to_blame_the_driver() {
        let (part, form) = (Rect::new(0, 0, 70, 50), Format { code: Fourcc::Xrgb8888, modifier: Modifier::Linear });
        let stripes =
            |from: i32| (0..70 * 50).flat_map(|at| [if (at + from) / 10 % 2 == 0 { 250 } else { 5 }; 4]).collect();
        let (one, other, black): (Vec<u8>, Vec<u8>, _) = (stripes(0), stripes(10), vec![0; 70 * 50 * 4]);
        let copy = Copy { size: (70, 50), format: Fourcc::Xrgb8888, bytes: &one };
        // How many looks at the same thing it takes until everything is copied. None: never.
        let looks = |seen: &[u8], still: bool| {
            let mut pictures = Pictures::new(false);
            (1..=20).find(|_| pictures.prove(form, &copy, seen, &part, still))
        };
        assert_eq!((looks(&black, true), looks(&black, false)), (Some(2), Some(3)));
        assert_eq!((looks(&other, true), looks(&other, false)), (Some(2), None), "a game that moves fast");
        assert_eq!((looks(&one, true), looks(&one, false)), (None, None));
    }
}
