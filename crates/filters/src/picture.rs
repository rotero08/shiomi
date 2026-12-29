//! Enlarges one saved picture. For comparing filters, without a game and without a window.
use std::{
    fs,
    io::{BufRead, Read, Write},
    time::Instant,
};

use anyhow::{Context, Result, ensure};
use shiocore::{Filter, find};

use crate::{Filters, Finish, Kind, Network, Undo};

/// The words after `picture`: from, to, size, and if wanted the filter and the sharpness. One more word, `back`: a game
/// may have stretched this picture, and that is taken back first. After it a file for that small picture can stand.
pub fn one(mut filters: Filters, words: &[String]) -> Result<()> {
    let [from, to, size, more @ ..] = words else { anyhow::bail!("needed: IN.ppm OUT.ppm WIDTHxHEIGHT") };
    let (w, h) = size.split_once('x').context("a size like 1920x1080")?;
    let size: (i32, i32) = (w.parse()?, h.parse()?);
    let filter: Filter = match more.first() {
        Some(text) => serde_json::from_str(text).context("the filter")?,
        None => Filter::default(),
    };
    let sharpness = more.get(1).map(|s| s.parse()).transpose()?.unwrap_or(0.0);
    let ((iw, ih), rgba) = read(&fs::read(from).with_context(|| from.clone())?)?;

    let begun = Instant::now();
    load(&mut filters, &filter)?;
    let loaded = begun.elapsed();
    let input = filters.gpu.tex((iw, ih), Kind::Colour)?;
    let target = filters.gpu.tex(size, Kind::Colour)?;
    filters.gpu.upload(input, &rgba)?;
    let finish = Finish::of(&filter, sharpness);
    if more.get(2).is_some_and(|word| word == "back") {
        let begun = Instant::now();
        let look = find::look(&rgba, (iw as usize, ih as usize), true);
        println!("{look:?}, found in {:.0?}", begun.elapsed());
        let plan = look.and_then(|look| look.plan());
        filters.undo(plan.map(|plan| Undo::new(&filters.gpu, plan, (iw, ih))).transpose()?);
        println!("ready after {:.0?}", begun.elapsed());
    }
    let mut times = Vec::new();
    // The first run is slower, because the card wakes up and gets room for its pictures.
    for _ in 0..12 {
        filters.changed(input.all());
        filters.gpu.finish();
        let begun = Instant::now();
        let done = filters.run(&filter, input)?;
        filters.show_into(done, &finish, target)?;
        filters.gpu.finish();
        times.push(begun.elapsed().as_secs_f64() * 1000.0);
    }
    filters.gpu.check("drawing")?;
    if let (Some(name), Some(small)) = (more.get(3), filters.small()) {
        fs::write(name, write(small.size(), &filters.gpu.read(small))).with_context(|| name.clone())?;
    }
    if let Some(check) = filters.checked() {
        let beside = if check.beside { ", and there is something beside it" } else { "" };
        println!("{:.1} % of it is something else{beside}", check.wrong * 100.0);
    }
    times.sort_by(f64::total_cmp);
    println!("{iw}x{ih} to {}x{}: {:.2} ms, loaded in {loaded:.0?}", size.0, size.1, times[times.len() / 2]);
    fs::write(to, write(size, &filters.gpu.read(target))).with_context(|| to.clone())
}

/// Gets the trained models ready that a filter needs.
pub fn load(filters: &mut Filters, filter: &Filter) -> Result<()> {
    for model in filter.models().filter(|model| !filters.has(*model)).collect::<Vec<_>>() {
        let network = Network::load(&filters.gpu, model)?;
        filters.add(model, network);
    }
    Ok(())
}

/// The words after `enlarge`: width, height, filter and sharpness. The picture comes from the other program: its size
/// as text, then its RGBA dots. The answer is only dots.
pub fn enlarge(mut filters: Filters, words: &[String]) -> Result<()> {
    let [w, h, filter, sharpness] = words else { anyhow::bail!("needed: width, height, filter, sharpness") };
    let (size, filter): ((i32, i32), Filter) = ((w.parse()?, h.parse()?), serde_json::from_str(filter)?);
    ensure!((1..=16384).contains(&size.0) && (1..=16384).contains(&size.1), "a strange size");
    let mut from = std::io::stdin().lock();
    let mut head = String::new();
    from.by_ref().take(40).read_line(&mut head)?;
    let (iw, ih) = head.trim().split_once(' ').context("the size of the picture")?;
    let (iw, ih): (i32, i32) = (iw.parse()?, ih.parse()?);
    ensure!((1..=16384).contains(&iw) && (1..=16384).contains(&ih), "a strange size");
    let whole = iw as usize * ih as usize * 4;
    let mut rgba = Vec::new();
    from.take(whole as u64).read_to_end(&mut rgba)?;
    ensure!(rgba.len() == whole, "the picture is not whole");

    let input = filters.gpu.tex((iw, ih), Kind::Colour)?;
    let target = filters.gpu.tex(size, Kind::Colour)?;
    // As it would be in the game.
    let filter = filter.enough_for(filters.times(input, target.all()));
    load(&mut filters, &filter)?;
    filters.gpu.upload(input, &rgba)?;
    filters.changed(input.all());
    let done = filters.run(&filter, input)?;
    filters.show_into(done, &Finish::of(&filter, sharpness.parse()?), target)?;
    let rgba = filters.gpu.read(target);
    filters.gpu.check("drawing")?;
    Ok(std::io::stdout().write_all(&rgba)?)
}

/// A picture as PPM (P6), given back as RGBA.
fn read(file: &[u8]) -> Result<((i32, i32), Vec<u8>)> {
    let mut words = Vec::new();
    let mut at = 0;
    while words.len() < 4 {
        let end = at + file[at..].iter().position(u8::is_ascii_whitespace).context("not a PPM picture")?;
        words.push(std::str::from_utf8(&file[at..end])?);
        at = end + 1;
    }
    ensure!(words[0] == "P6" && words[3] == "255", "only PPM pictures of the kind P6 with 8 bits");
    let (w, h): (i32, i32) = (words[1].parse()?, words[2].parse()?);
    ensure!(w > 0 && h > 0 && file.len() - at == w as usize * h as usize * 3, "the picture has the wrong size");
    let rgba = file[at..].as_chunks::<3>().0.iter().flat_map(|dot| [dot[0], dot[1], dot[2], 255]).collect();
    Ok(((w, h), rgba))
}

fn write((w, h): (i32, i32), rgba: &[u8]) -> Vec<u8> {
    let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
    file.extend(rgba.as_chunks::<4>().0.iter().flat_map(|dot| [dot[0], dot[1], dot[2]]));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_go_there_and_back() {
        let rgba = [1, 2, 3, 255, 4, 5, 6, 255];
        let (size, back) = read(&write((2, 1), &rgba)).unwrap();
        assert_eq!((size, back.as_slice()), ((2, 1), rgba.as_slice()));
        assert!(read(b"P6\n2 2\n255\nxx").is_err() && read(b"nothing").is_err());
    }
}
