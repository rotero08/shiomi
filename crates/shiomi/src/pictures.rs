//! Pictures of the games: loading them for the lists, enlarging them with every filter for comparing, and saving those
//! that the person takes.
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, ensure};
use gpui::{App, AppContext, Entity, Global, RenderImage};
use image::{Frame, ImageEncoder, ImageReader, Limits, RgbaImage, codecs::png};
use shiocore::{Filter, Picture};
use shiomi_look::{t, tf};

use crate::{
    icon,
    kept::Game,
    paths::{Which, file_name},
    store::Known,
    system::{self, about},
};

/// No honest picture of a game is bigger. A file could be from anybody.
const BIGGEST: u32 = 8192;
/// So many dots of enlarged pictures stay in memory at most: five as big as a usual screen.
const MOST: usize = 5 * 1920 * 1080;
/// Of so many games the pictures stay in memory.
const GAMES: usize = 3;
/// So wide are the little pictures in the lists.
const SMALL: u32 = 560;
/// So many dots on a side has an icon in the list at most: enough for a screen that draws everything twice as big.
const ICON: u32 = 64;
/// The detail that the page with all filters shows of each of them, as long as the person did not pull it bigger.
pub const DETAIL: (u32, u32) = (116, 66);
/// So many times bigger that detail is drawn at most, so that people see the single dots.
pub const ZOOM: u32 = 2;

/// Where a detail lies in the big picture, in its dots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Detail {
    pub middle: (u32, u32),
    pub size: (u32, u32),
}
/// Filters look at the dots around each one, so a detail gets some more of them before it goes through a filter.
const AROUND: f64 = 16.0;

/// One enlarged picture, by everything that it depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub game: u64,
    pub which: Which,
    pub size: (u32, u32),
    /// The filter as text, because its numbers can't be compared exactly.
    filter: String,
    sharpness: u32,
    /// Only this detail, drawn with big dots.
    detail: Option<Detail>,
}

impl Wanted {
    pub fn new(game: u64, which: Which, size: (u32, u32), filter: &Filter, sharpness: f32) -> Self {
        let filter = serde_json::to_string(filter).unwrap_or_default();
        Self { game, which, size, filter, sharpness: (sharpness * 100.0).round() as u32, detail: None }
    }
    pub fn detail(self, detail: Detail) -> Self {
        Self { detail: Some(detail), ..self }
    }
    /// The same picture with the same filter, only another detail of it.
    fn is_beside(&self, other: &Self) -> bool {
        self.detail.is_some() && other.detail.is_some() && Self { detail: other.detail, ..self.clone() } == *other
    }
}

/// A picture of a game that is ready to be drawn. The dots stay beside it for enlarging them.
pub struct Shown {
    pub dots: Picture,
    pub image: Arc<RenderImage>,
    /// How bright its upper half is, from 0 to 1. A text over it has to stay readable.
    pub light: f32,
}

fn light(picture: &Picture) -> f32 {
    // Every 61st dot tells enough.
    let dots = picture.rgba[..picture.rgba.len() / 2].as_chunks::<4>().0.iter().step_by(61);
    let (sum, count) = dots.fold((0.0, 0.0), |(sum, count), [r, g, b, _]| {
        (sum + (0.3 * f32::from(*r) + 0.59 * f32::from(*g) + 0.11 * f32::from(*b)) / 255.0, count + 1.0)
    });
    if count > 0.0 { sum / count } else { 0.0 }
}

#[derive(Default)]
pub struct Pictures {
    own: HashMap<(u64, Which), Option<Arc<Shown>>>,
    /// The games in the order in which their pictures were read, the newest at the end.
    read: Vec<u64>,
    small: HashMap<u64, Option<Arc<RenderImage>>>,
    icons: HashMap<u64, Option<Arc<RenderImage>>>,
    enlarged: HashMap<Wanted, Arc<RenderImage>>,
    /// The order in which they were used, the newest at the end.
    used: Vec<Wanted>,
    asked: HashSet<Wanted>,
    /// Only one at a time goes through the graphics card, because a game may be running.
    waiting: Vec<(Wanted, Filter)>,
    busy: bool,
    failed: HashSet<Wanted>,
    /// Pictures that are not needed any more. The next window that draws gives them back.
    old: Vec<Arc<RenderImage>>,
}

struct Handle(Entity<Pictures>);
impl Global for Handle {}

pub fn begin(cx: &mut App) {
    let pictures = cx.new(|_| Pictures::default());
    cx.set_global(Handle(pictures));
}
pub fn entity(cx: &App) -> Entity<Pictures> {
    cx.global::<Handle>().0.clone()
}

/// GPUI wants the colours in the other order.
pub fn drawable(picture: &Picture) -> Option<Arc<RenderImage>> {
    let mut dots = picture.rgba.clone();
    for dot in dots.as_chunks_mut::<4>().0 {
        dot.swap(0, 2);
    }
    let image = RgbaImage::from_raw(picture.w, picture.h, dots)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

/// The game's own picture. None: there is none yet, or it is still being read.
pub fn own(game: u64, which: Which, cx: &mut App) -> Option<Arc<Shown>> {
    let pictures = entity(cx);
    if let Some(known) = pictures.read(cx).own.get(&(game, which)) {
        return known.clone();
    }
    pictures.update(cx, |pictures, _| {
        pictures.own.insert((game, which), None);
        pictures.read.retain(|read| *read != game);
        pictures.read.push(game);
        while pictures.read.len() > GAMES {
            let oldest = pictures.read.remove(0);
            let gone = pictures.own.extract_if(|(id, _), _| *id == oldest).filter_map(|(_, shown)| shown);
            pictures.old.extend(gone.map(|shown| shown.image.clone()));
        }
    });
    let file = cx.store().paths.picture(game, which);
    let work = cx.background_executor().spawn(async move { file.exists().then(|| read(&file)).transpose() });
    cx.spawn(async move |cx| {
        let picture = work.await.unwrap_or_else(|e| {
            log::warn!("a picture for the list: {e:#}");
            None
        });
        let shown =
            picture.and_then(|dots| Some(Arc::new(Shown { image: drawable(&dots)?, light: light(&dots), dots })));
        cx.update(|cx| {
            entity(cx).update(cx, |pictures, cx| {
                pictures.own.insert((game, which), shown);
                cx.notify();
            })
        });
    })
    .detach();
    None
}

/// A little picture for the lists.
pub fn small(game: u64, cx: &mut App) -> Option<Arc<RenderImage>> {
    let pictures = entity(cx);
    if let Some(known) = pictures.read(cx).small.get(&game) {
        return known.clone();
    }
    pictures.update(cx, |pictures, _| pictures.small.insert(game, None));
    let file = cx.store().paths.picture(game, Which::First);
    let work = cx.background_executor().spawn(async move {
        if !file.exists() {
            return Ok(None);
        }
        let picture = read(&file)?;
        let image = RgbaImage::from_raw(picture.w, picture.h, picture.rgba).context("a broken picture")?;
        let times = (f64::from(SMALL) / f64::from(picture.w)).min(1.0);
        let side = |dots: u32| ((f64::from(dots) * times).round() as u32).max(1);
        let image = image::imageops::thumbnail(&image, side(picture.w), side(picture.h));
        Ok::<_, anyhow::Error>(drawable(&Picture { w: image.width(), h: image.height(), rgba: image.into_raw() }))
    });
    cx.spawn(async move |cx| {
        let image = work.await.unwrap_or_else(|e| {
            log::warn!("a picture for the list: {e:#}");
            None
        });
        cx.update(|cx| {
            entity(cx).update(cx, |pictures, cx| {
                pictures.small.insert(game, image);
                cx.notify();
            })
        });
    })
    .detach();
    None
}

/// The game's own icon, for the list. None: it has none, or it is still being read.
pub fn icon(game: &Game, cx: &mut App) -> Option<Arc<RenderImage>> {
    let pictures = entity(cx);
    if let Some(known) = pictures.read(cx).icons.get(&game.id) {
        return known.clone();
    }
    pictures.update(cx, |pictures, _| pictures.icons.insert(game.id, None));
    let (id, file, program) = (game.id, cx.store().paths.icon(game.id), game.program.clone());
    let work = cx.background_executor().spawn(async move { find_icon(&file, program.as_deref()) });
    cx.spawn(async move |cx| {
        let Some(image) = work.await else { return };
        cx.update(|cx| {
            entity(cx).update(cx, |pictures, cx| {
                pictures.icons.insert(id, Some(image));
                cx.notify();
            })
        });
    })
    .detach();
    None
}

/// The icon that we kept, or the one inside the game's program. That one is kept, because a game may lie on a disk that
/// is not always there.
fn find_icon(file: &Path, program: Option<&str>) -> Option<Arc<RenderImage>> {
    if let Ok(kept) = read(file) {
        return drawable(&smaller(kept, ICON)?);
    }
    let program = program.filter(|program| program.to_lowercase().ends_with(".exe"))?;
    let icon = icon::of_program(Path::new(program), ICON);
    let icon = icon.inspect_err(|e| log::info!("no icon for the list: {e:#}")).ok()?;
    keep_icon(&icon, file);
    drawable(&smaller(icon, ICON)?)
}
fn keep_icon(icon: &Picture, file: &Path) {
    if let Err(e) = write(icon, file) {
        log::warn!("an icon could not be kept: {e:#}");
    }
}

/// A game that is no program for Windows has its icon only in its window.
pub fn learn_icon(game: &Game, window: u32, cx: &mut App) {
    let (id, file) = (game.id, cx.store().paths.icon(game.id));
    if file.exists() || game.program.as_ref().is_some_and(|program| program.to_lowercase().ends_with(".exe")) {
        return;
    }
    let work = cx.background_executor().spawn(async move {
        let icon = system::window_icon(window, ICON);
        icon.inspect(|icon| keep_icon(icon, &file)).is_some()
    });
    cx.spawn(async move |cx| {
        if work.await {
            cx.update(|cx| {
                entity(cx).update(cx, |pictures, cx| {
                    pictures.old.extend(pictures.icons.remove(&id).flatten());
                    cx.notify();
                })
            });
        }
    })
    .detach();
}

/// Not more dots than are drawn, otherwise the lines of an icon get ragged.
fn smaller(picture: Picture, most: u32) -> Option<Picture> {
    let long = picture.w.max(picture.h);
    if long <= most {
        return Some(picture);
    }
    let side = |dots: u32| (dots * most / long).max(1);
    let (w, h) = (side(picture.w), side(picture.h));
    let image = image::imageops::thumbnail(&RgbaImage::from_raw(picture.w, picture.h, picture.rgba)?, w, h);
    Some(Picture { w, h, rgba: image.into_raw() })
}

/// Whether two different pictures are kept.
pub fn has_two(game: u64, cx: &mut App) -> bool {
    let (first, newest) = (own(game, Which::First, cx), own(game, Which::Newest, cx));
    matches!((first, newest), (Some(first), Some(newest)) if first.dots.rgba != newest.dots.rgba)
}

/// A game has a new picture.
pub fn changed(game: u64, cx: &mut App) {
    entity(cx).update(cx, |pictures, cx| {
        let old: Vec<_> = pictures.own.extract_if(|(id, _), _| *id == game).filter_map(|(_, shown)| shown).collect();
        pictures.old.extend(old.iter().map(|shown| shown.image.clone()));
        pictures.old.extend(pictures.small.remove(&game).flatten());
        let stale: Vec<_> = pictures.enlarged.extract_if(|wanted, _| wanted.game == game).collect();
        pictures.old.extend(stale.into_iter().map(|(_, image)| image));
        pictures.failed.retain(|wanted| wanted.game != game);
        pictures.used.retain(|wanted| wanted.game != game);
        cx.notify();
    })
}

/// The game's picture with a filter. None: it is not ready yet, or it could not be made.
pub fn enlarged(wanted: &Wanted, filter: &Filter, cx: &mut App) -> Option<Arc<RenderImage>> {
    let pictures = entity(cx);
    let ready = pictures.update(cx, |pictures, _| {
        let ready = pictures.enlarged.get(wanted).cloned();
        if ready.is_some() {
            pictures.used.retain(|used| used != wanted);
            pictures.used.push(wanted.clone());
        } else if !pictures.failed.contains(wanted) && pictures.asked.insert(wanted.clone()) {
            // While the square moves, only its newest place counts. It takes the turn of the older one, so every filter
            // gets its turn.
            match pictures.waiting.iter_mut().find(|(other, _)| other.is_beside(wanted)) {
                Some((other, _)) => _ = pictures.asked.remove(&std::mem::replace(other, wanted.clone())),
                None => pictures.waiting.push((wanted.clone(), filter.clone())),
            }
        }
        ready
    });
    if ready.is_none() {
        cx.defer(work);
    }
    ready
}

/// The detail that was shown last with the same filter. It stays until the new one is ready.
pub fn detail_before(wanted: &Wanted, cx: &App) -> Option<Arc<RenderImage>> {
    let pictures = entity(cx).read(cx);
    let before = pictures.used.iter().rev().find(|used| used.is_beside(wanted))?;
    pictures.enlarged.get(before).cloned()
}

/// Pictures that nobody waits for any more need no work.
pub fn forget_waiting(cx: &mut App) {
    entity(cx).update(cx, |pictures, _| {
        for (wanted, _) in pictures.waiting.drain(..) {
            pictures.asked.remove(&wanted);
        }
    })
}

fn work(cx: &mut App) {
    let next = entity(cx).update(cx, |pictures, _| {
        if pictures.busy {
            return None;
        }
        let next = (!pictures.waiting.is_empty()).then(|| pictures.waiting.remove(0));
        pictures.busy = next.is_some();
        next
    });
    let Some((wanted, filter)) = next else { return };
    let Some(shown) = own(wanted.game, wanted.which, cx) else {
        entity(cx).update(cx, |pictures, _| {
            pictures.busy = false;
            pictures.asked.remove(&wanted);
        });
        return;
    };
    let making = cx.background_executor().spawn({
        let wanted = wanted.clone();
        async move { drawable(&make(&shown.dots, &wanted, &filter)?).context("the picture has a wrong size") }
    });
    cx.spawn(async move |cx| {
        let made = making.await;
        cx.update(|cx| {
            entity(cx).update(cx, |pictures, cx| {
                pictures.busy = false;
                pictures.asked.remove(&wanted);
                match made {
                    Ok(image) => {
                        pictures.used.push(wanted.clone());
                        pictures.enlarged.insert(wanted, image);
                    }
                    Err(e) => {
                        log::error!("a picture for comparing: {e:#}");
                        pictures.failed.insert(wanted);
                    }
                }
                let dots = |image: &Arc<RenderImage>| image.size(0).width.0 as usize * image.size(0).height.0 as usize;
                // The two newest ones are on the screen together, so they always stay.
                while pictures.enlarged.values().map(dots).sum::<usize>() > MOST && pictures.used.len() > 2 {
                    let oldest = pictures.used.remove(0);
                    pictures.old.extend(pictures.enlarged.remove(&oldest));
                }
                cx.notify();
            });
            work(cx);
        });
    })
    .detach();
}

/// Enlarges a whole picture, or only a detail of it. That one takes the same way, but needs far less work and memory.
fn make(own: &Picture, wanted: &Wanted, filter: &Filter) -> Result<Picture> {
    let sharpness = wanted.sharpness as f32 / 100.0;
    let Some(Detail { middle, size }) = wanted.detail else {
        return shiocore::enlarge(None, own, wanted.size, filter, sharpness);
    };
    let times = f64::from(wanted.size.0) / f64::from(own.w.max(1));
    // Where the detail begins in the big picture, and which dots of the game's own picture that needs.
    let part = |middle: u32, long: u32, own: u32| {
        let begin = i64::from(middle) - i64::from(long / 2);
        let from = (begin as f64 / times - AROUND).floor().clamp(0.0, f64::from(own.saturating_sub(1)));
        let to = ((begin + i64::from(long)) as f64 / times + AROUND).ceil().clamp(from + 1.0, f64::from(own));
        (begin, from as u32, (to - from) as u32)
    };
    let ((x, from_x, w), (y, from_y, h)) = (part(middle.0, size.0, own.w), part(middle.1, size.1, own.h));
    let small = piece(own, (from_x.into(), from_y.into()), (w, h), 1);
    let bigger = |dots: u32| ((f64::from(dots) * times).round() as u32).max(1);
    let big = shiocore::enlarge(None, &small, (bigger(w), bigger(h)), filter, sharpness)?;
    let at = |begin: i64, from: u32| begin - (f64::from(from) * times).round() as i64;
    Ok(piece(&big, (at(x, from_x), at(y, from_y)), size, if size.0 > DETAIL.0 { 1 } else { ZOOM }))
}

/// Gives the graphics card its memory back. A window calls this before it draws.
pub fn tidy(window: &mut gpui::Window, cx: &mut App) {
    let old = entity(cx).update(cx, |pictures, _| std::mem::take(&mut pictures.old));
    for image in old {
        cx.drop_image(image, Some(window));
    }
}

/// A piece of a picture, every dot drawn `times` as big.
fn piece(picture: &Picture, (x, y): (i64, i64), (w, h): (u32, u32), times: u32) -> Picture {
    let mut rgba = Vec::with_capacity((w * h * times * times * 4) as usize);
    for row in 0..h * times {
        for column in 0..w * times {
            let (px, py) = (x + i64::from(column / times), y + i64::from(row / times));
            let inside = px >= 0 && py >= 0 && px < i64::from(picture.w) && py < i64::from(picture.h);
            let at = (py * i64::from(picture.w) + px) * 4;
            let dot = inside.then(|| picture.rgba.get(at as usize..at as usize + 4)).flatten();
            rgba.extend_from_slice(dot.unwrap_or(&[0, 0, 0, 255]));
        }
    }
    Picture { w: w * times, h: h * times, rgba }
}

// ---- files ----

fn read(file: &Path) -> Result<Picture> {
    let mut reader = ImageReader::open(file)?.with_guessed_format()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(BIGGEST), Some(BIGGEST));
    reader.limits(limits);
    let image = reader.decode()?.into_rgba8();
    Ok(Picture { w: image.width(), h: image.height(), rgba: image.into_raw() })
}

/// Saves a picture of a game as PNG.
pub fn save(picture: &Picture, file: &Path) -> Result<()> {
    // It has no see-through parts, whatever stands there.
    let mut rgba = picture.rgba.clone();
    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot[3] = 255);
    write(&Picture { w: picture.w, h: picture.h, rgba }, file)
}

/// First beside the final name, so that nobody ever sees half a picture.
fn write(picture: &Picture, file: &Path) -> Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    }
    let image = RgbaImage::from_raw(picture.w, picture.h, picture.rgba.clone()).context("a broken picture")?;
    let new = file.with_extension("part");
    let to = BufWriter::new(fs::File::create(&new).with_context(|| new.display().to_string())?);
    let encoder = png::PngEncoder::new_with_quality(to, png::CompressionType::Fast, png::FilterType::Adaptive);
    encoder.write_image(&image, image.width(), image.height(), image::ExtendedColorType::Rgba8)?;
    fs::rename(&new, file).with_context(|| file.display().to_string())
}

/// The file for a picture that the person takes: a folder for each game, and a name after the person's own pattern.
pub fn name(folder: &Path, pattern: &str, game: &str, title: &str) -> Result<PathBuf> {
    let folder = folder.join(file_name(game));
    let (date, time) = about::clock()?;
    let of = |number: u32| {
        let text = pattern.replace("{game}", game).replace("{window}", title).replace("{date}", &date);
        file_name(&text.replace("{time}", &time).replace("{number}", &number.to_string()))
    };
    // With a number in the name the next free one is used. Without, one is only added when the name is taken.
    let counted = pattern.contains("{number}");
    for number in 1..100_000 {
        let name = if number == 1 || counted { of(number) } else { format!("{} {number}", of(number)) };
        let file = folder.join(name + ".png");
        if !file.exists() {
            return Ok(file);
        }
    }
    ensure!(false, "{}", t("there are too many pictures with this name"));
    unreachable!()
}

/// "1280×720"
pub fn size(w: i32, h: i32) -> String {
    tf("{}×{}", &[&w, &h])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Picture {
        let dots = |n: u8| [n, n, n, 255];
        Picture { w: 3, h: 2, rgba: (0..6).flat_map(dots).collect() }
    }

    #[test]
    fn two_places_of_the_square_belong_together() {
        let at = |x: u32, sharpness: f32| {
            let whole = Wanted::new(1, Which::First, (1920, 1080), &Filter::default(), sharpness);
            whole.detail(Detail { middle: (x, 300), size: DETAIL })
        };
        assert!(at(300, 0.).is_beside(&at(500, 0.)) && !at(300, 0.).is_beside(&at(500, 0.5)));
        let whole = Wanted { detail: None, ..at(300, 0.) };
        assert!(!whole.is_beside(&at(300, 0.)) && !at(300, 0.).is_beside(&whole));
    }

    #[test]
    fn a_piece_is_cut_out_and_made_bigger() {
        let piece = piece(&picture(), (1, 1), (2, 2), 2);
        let first: Vec<u8> = piece.rgba.chunks(4).map(|dot| dot[0]).collect();
        assert_eq!((piece.w, piece.h), (4, 4));
        assert_eq!(first, [4, 4, 5, 5, 4, 4, 5, 5, 0, 0, 0, 0, 0, 0, 0, 0], "black where the picture ends");
    }

    #[test]
    fn pictures_are_saved_under_names_that_are_free() {
        let folder = std::env::temp_dir().join(format!("shiomi-pictures-{}", std::process::id()));
        let new = |pattern: &str| name(&folder, pattern, "a/b", "title").unwrap();
        let first = new("{game} x");
        assert_eq!(first, folder.join("a b/a b x.png"));
        save(&picture(), &first).unwrap();
        assert_eq!(new("{game} x"), folder.join("a b/a b x 2.png"));
        assert_eq!(new("{number}"), folder.join("a b/1.png"));
        let again = read(&first).unwrap();
        assert_eq!((again.w, again.h, again.rgba), (3, 2, picture().rgba));
        fs::remove_dir_all(&folder).unwrap();
    }
}
