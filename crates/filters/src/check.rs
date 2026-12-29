//! Tries every filter on a made-up picture, without a game and without a window. It says what this computer can do and
//! how fast, and it finds faults in the drivers of cards that we do not have.
use std::time::Instant;

use anyhow::{Result, ensure};
use shiocore::{
    Colours, Filter, Fit, Measured, Model, Rect, Step,
    stretch::{At, Between, Mix, Plan, Span, Way, to_colour, to_light},
};

use crate::{Change, Compare, Filters, Finish, Kind, Tex, Undo, picture};

const SIZE: (i32, i32) = (1280, 720);
const SCREEN: (i32, i32) = (1920, 1080);
/// The part of the picture that changes, as big as a line of text.
const PART: Rect = Rect::new(203, 517, 640, 37);

pub fn all(mut filters: Filters) -> Result<()> {
    println!("{}", filters.gpu.about());
    let (before, after) = (filters.gpu.tex(SIZE, Kind::Colour)?, filters.gpu.tex(SIZE, Kind::Colour)?);
    filters.gpu.upload(before, &made_up(false))?;
    filters.gpu.upload(after, &made_up(true))?;
    let mut bad = compare(&filters, before, after)?;
    for (name, filter, sharpness) in everything() {
        match one(&mut filters, &filter, sharpness, before, after) {
            Ok(line) => println!("{name:14} {line}"),
            Err(e) => {
                println!("{name:14} FAILED: {e:#}");
                bad += 1;
            }
        }
    }
    for way in stretched() {
        match taken_back(&mut filters, way) {
            Ok(line) => println!("Taken back     {line} ({:?}, {:?}, light {})", way.mix, way.at, way.light),
            Err(e) => {
                println!("Taken back     FAILED: {way:?}: {e:#}");
                bad += 1;
            }
        }
    }
    #[cfg(windows)]
    if crate::compiled() > 0 {
        println!("{} shaders were not finished, so Windows had to compile them.", crate::compiled());
    }
    ensure!(bad == 0, "{bad} parts do not work on this computer");
    println!("Everything works.");
    Ok(())
}

fn everything() -> Vec<(&'static str, Filter, f32)> {
    let step = |step| Filter { steps: vec![step], ..Filter::fit(Fit::Lanczos) };
    let mut all: Vec<_> = Model::ALL.iter().map(|model| (model.name(), Filter::model(*model), 0.0)).collect();
    all.extend([
        ("Lanczos", Filter::fit(Fit::Lanczos), 0.0),
        ("Smooth", Filter::fit(Fit::Smooth), 0.0),
        ("Dots", Filter::fit(Fit::Dots), 0.0),
        ("FSR 1", Filter::fit(Fit::Fsr), 0.5),
        ("Sharper", step(Step::Sharper(0.5)), 0.0),
        ("Thinner lines", step(Step::ThinnerLines(0.5)), 0.0),
        ("Less noise", step(Step::LessNoise(0.5)), 0.0),
        ("Smooth colours", step(Step::SmoothColours(0.5)), 0.0),
        ("Colours", step(Step::Colours(Colours { gamma: 1.2, ..Colours::default() })), 0.0),
        ("Television", step(Step::Television(1.0)), 0.0),
    ]);
    let steps = vec![Step::LessNoise(0.3), Step::Bigger(Model::Cunny4x16), Step::ThinnerLines(0.4), Step::Sharper(0.3)];
    all.push(("Four steps", Filter { steps, ..Filter::fit(Fit::Lanczos) }, 0.2));
    all
}

/// The changed part must be found exactly, and also how much of the picture it is.
fn compare(filters: &Filters, before: Tex, after: Tex) -> Result<u32> {
    let compare = Compare::new(&filters.gpu)?;
    let mut bad = 0;
    // 41 x 3 of the 80 x 45 fields.
    let line = Change { place: PART, part: 123.0 / 3600.0 };
    for (now, right) in [(after, Some(line)), (before, None)] {
        compare.start(&filters.gpu, before, now)?;
        let found = compare.result(&filters.gpu, now);
        if found != right {
            println!("Comparing      FAILED: {found:?} instead of {right:?}");
            bad += 1;
        }
    }
    filters.gpu.check("comparing")?;
    Ok(bad)
}

fn one(filters: &mut Filters, filter: &Filter, sharpness: f32, before: Tex, after: Tex) -> Result<String> {
    let begun = Instant::now();
    picture::load(filters, filter)?;
    let loaded = begun.elapsed().as_millis();
    let target = filters.gpu.tex(SCREEN, Kind::Colour)?;
    let finish = Finish::of(filter, sharpness);
    let mut draw = |input: Tex, part: Rect| -> Result<(Vec<u8>, f64)> {
        filters.changed(part);
        filters.gpu.finish();
        let begun = Instant::now();
        let done = filters.run(filter, input)?;
        filters.show_into(done, &finish, target)?;
        filters.gpu.finish();
        let time = begun.elapsed().as_secs_f64() * 1000.0;
        filters.gpu.check("drawing")?;
        Ok((filters.gpu.read(target), time))
    };
    let whole = before.all();
    let right = draw(after, whole)?.0;
    let old = draw(before, whole)?.0;
    ensure!(right != old, "the change cannot be seen");
    let (again, small) = draw(after, PART)?;
    ensure!(right == again, "drawing only the changed part gives another picture: {}", difference(&right, &again));
    let time = middle((0..7).map(|_| Ok(draw(after, whole)?.1)).collect::<Result<Vec<_>>>()?);
    filters.gpu.free(target);
    Ok(format!("{time:6.2} ms, only one line of text {small:5.2} ms, loaded in {loaded} ms"))
}

/// How games stretch their pictures: one of each kind.
fn stretched() -> [Way; 6] {
    [
        Way::new(Mix::Lines, At::Middle, false),
        Way::new(Mix::Lines, At::Corner, true),
        Way::new(Mix::Blocks, At::Middle, false),
        Way::new(Mix::Repeat(Between::Last), At::Middle, false),
        Way::new(Mix::Curve(100), At::Late, false),
        Way::new(Mix::Waves(3), At::Middle, false),
    ]
}

/// A game stretched its picture and wrote a line of text over it. The small picture has to come back, and the text has
/// to stay as it is.
fn taken_back(filters: &mut Filters, way: Way) -> Result<String> {
    // Of the stretched picture. A bit around the text is not the small picture any more.
    const TEXT: Rect = Rect::new(303, 817, 640, 37);
    let near = Rect::new(TEXT.x - 60, TEXT.y - 60, TEXT.w + 120, TEXT.h + 120);
    let span = |own: i32, big: i32| Span::new(own as usize, big as usize);
    let plan = Plan::new((0, 0), &[span(SIZE.0, SCREEN.0), span(SIZE.1, SCREEN.1)], way);
    let own = made_up(false);
    let plain = stretch(&own, &plan);
    let mut written = plain.clone();
    for (n, dot) in written.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (n as i32 % SCREEN.0, n as i32 / SCREEN.0);
        if TEXT.contains(x.into(), y.into()) && (x * 7919 + y * 104_729) % 5 < 2 {
            *dot = [255; 4];
        }
    }
    let (scene, target) = (filters.gpu.tex(SCREEN, Kind::Colour)?, filters.gpu.tex(SCREEN, Kind::Colour)?);
    filters.undo(Some(Undo::new(&filters.gpu, plan, SCREEN)?));
    let filter = Filter::fit(Fit::Lanczos);
    let mut draw = |rgba: &[u8], part: Rect| -> Result<(Vec<u8>, Vec<u8>, f64)> {
        filters.gpu.upload(scene, rgba)?;
        filters.changed(part);
        filters.gpu.finish();
        let begun = Instant::now();
        let done = filters.run(&filter, scene)?;
        filters.gpu.finish();
        let time = begun.elapsed().as_secs_f64() * 1000.0;
        filters.show_into(done, &Finish::of(&filter, 0.0), target)?;
        filters.gpu.check("taking back")?;
        let small = filters.small().map(|small| filters.gpu.read(small)).unwrap_or_default();
        Ok((small, filters.gpu.read(target), time))
    };
    let whole = scene.all();
    let (small, ..) = draw(&plain, whole)?;
    let off: Vec<u8> = own.iter().zip(&small).map(|(a, b)| a.abs_diff(*b)).collect();
    let good = off.iter().filter(|off| **off <= 2).count() as f64 / off.len().max(1) as f64;
    ensure!(good > 0.99, "only {:.2} % of the small picture comes back", good * 100.0);
    let (.., time) = draw(&written, whole)?;
    let (right, shown, _) = draw(&written, whole)?;
    let same = |place: Rect, a: &[u8], b: &[u8]| {
        let row = |y: i32| {
            let from = ((y * SCREEN.0 + place.x) * 4) as usize;
            a[from..from + place.w as usize * 4] == b[from..from + place.w as usize * 4]
        };
        (place.y..place.bottom()).all(row)
    };
    ensure!(same(TEXT, &shown, &written), "the text did not stay as it was");
    // The same again in two steps, as a game writes it.
    draw(&plain, whole)?;
    let (again, seen, _) = draw(&written, near)?;
    ensure!(right == again && shown == seen, "taking back only the changed part gives another picture");
    filters.undo(None);
    [scene, target].into_iter().for_each(|tex| filters.gpu.free(tex));
    Ok(format!("{time:6.2} ms, {:.2} % comes back", good * 100.0))
}

/// Does what a game does, but slowly.
fn stretch(rgba: &[u8], plan: &Plan) -> Vec<u8> {
    let (small, big) = (SIZE, SCREEN);
    let mut all = vec![255; (big.0 * big.1 * 4) as usize];
    let light = plan.way.light;
    for part in 0..3 {
        let dot = |n: usize| if light { to_light(rgba[n].into()) } else { f32::from(rgba[n]) };
        let row = |y: i32| (0..small.0).map(|x| dot(((y * small.0 + x) * 4 + part) as usize)).collect::<Vec<f32>>();
        let wide: Vec<Vec<f32>> = (0..small.1).map(|y| plan.forth[0].apply(&row(y))).collect();
        for x in 0..big.0 {
            let column: Vec<f32> = wide.iter().map(|row| row[x as usize]).collect();
            for (y, value) in plan.forth[1].apply(&column).into_iter().enumerate() {
                let value = if light { to_colour(value) } else { value };
                all[(y * big.0 as usize + x as usize) * 4 + part as usize] = value.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    all
}

fn middle(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

/// For the library: how fast every filter is on this card, as JSON.
pub fn measure(mut filters: Filters) -> Result<()> {
    end_with_asker();
    let input = filters.gpu.tex(SIZE, Kind::Colour)?;
    let target = filters.gpu.tex(SCREEN, Kind::Colour)?;
    filters.gpu.upload(input, &made_up(true))?;
    let models = Model::ALL.iter().map(|model| (model.name(), Filter::model(*model)));
    let plain = [("Lanczos", Fit::Lanczos), ("FSR 1", Fit::Fsr), ("Smooth", Fit::Smooth), ("Dots", Fit::Dots)];
    let all = models.chain(plain.map(|(name, fit)| (name, Filter::fit(fit))));
    let measured: Vec<Measured> = all
        .map(|(name, filter)| {
            let ms = time(&mut filters, &filter, input, target).ok().map(|ms| ms as f32);
            Measured { name: name.into(), filter, ms }
        })
        .collect();
    println!("{}", serde_json::to_string(&measured)?);
    Ok(())
}

/// The library gives one line and then keeps our input open. When that ends, the program that asked is gone, and nobody
/// waits for the answer any more. Without any line it was a script, or somebody at a terminal.
fn end_with_asker() {
    std::thread::spawn(|| {
        if std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink()).is_ok_and(|read| read > 0) {
            std::process::exit(1);
        }
    });
}

fn time(filters: &mut Filters, filter: &Filter, input: Tex, target: Tex) -> Result<f64> {
    picture::load(filters, filter)?;
    let finish = Finish::of(filter, 0.0);
    let mut times = Vec::new();
    // The first pictures are slower, because the card wakes up and gets room for them.
    for _ in 0..9 {
        filters.changed(input.all());
        filters.gpu.finish();
        let begun = Instant::now();
        let done = filters.run(filter, input)?;
        filters.show_into(done, &finish, target)?;
        filters.gpu.finish();
        times.push(begun.elapsed().as_secs_f64() * 1000.0);
    }
    filters.gpu.check("drawing")?;
    Ok(middle(times))
}

/// How many values differ, by how much at most, and in which part of the screen.
fn difference(a: &[u8], b: &[u8]) -> String {
    let wrong: Vec<(usize, u8)> =
        a.iter().zip(b).enumerate().filter(|(_, (a, b))| a != b).map(|(n, (a, b))| (n, a.abs_diff(*b))).collect();
    let dots = || wrong.iter().map(|(n, _)| ((n / 4) as i32 % SCREEN.0, (n / 4) as i32 / SCREEN.0));
    let edge = |of: fn((i32, i32)) -> i32| (dots().map(of).min().unwrap_or(0), dots().map(of).max().unwrap_or(0));
    let most = wrong.iter().map(|(_, by)| *by).max().unwrap_or(0);
    format!("{} values, by {most} at most, x {:?}, y {:?}", wrong.len(), edge(|d| d.0), edge(|d| d.1))
}

/// Soft colours, thin lines, big blocks and something like letters. With `text` there is one line of letters more.
fn made_up(text: bool) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((SIZE.0 * SIZE.1 * 4) as usize);
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let soft = [x * 255 / SIZE.0, y * 255 / SIZE.1, (x + y) * 255 / (SIZE.0 + SIZE.1)];
            let line = (x + 2 * y) % 97 == 0 || (x - y).rem_euclid(131) < 2;
            let block = x / 64 % 5 == 2 && y / 48 % 4 == 1;
            let inside = PART.contains(f64::from(x), f64::from(y));
            // Any number that jumps around, but always in the same way.
            let letter = (x / 2 * 7919 + y / 2 * 104_729) % 5 < 2;
            let dot = match () {
                () if text && inside => {
                    if letter {
                        [255, 255, 255]
                    } else {
                        [20, 18, 40]
                    }
                }
                () if line => [15, 10, 25],
                () if block => [230, 60, 120],
                () => soft,
            };
            rgba.extend(dot.map(|v| v as u8));
            rgba.push(255);
        }
    }
    rgba
}
