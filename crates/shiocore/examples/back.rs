//! For trying out: `back SEEN.ppm SMALL.ppm AGAIN.ppm`: takes the stretching back with the engine's own tables, but
//! without a graphics card. AGAIN: the small picture stretched again.
use shiocore::{
    find,
    stretch::{to_colour, to_light},
};
use std::{env, fs};

fn main() {
    let names: Vec<String> = env::args().skip(1).collect();
    let file = fs::read(&names[0]).unwrap();
    let mut parts = file.splitn(4, |byte| byte.is_ascii_whitespace());
    parts.next();
    let mut number = || std::str::from_utf8(parts.next().unwrap()).unwrap().parse::<usize>().unwrap();
    let (w, h) = (number(), number());
    let dots = parts.next().unwrap().splitn(2, |byte| byte.is_ascii_whitespace()).nth(1).unwrap();
    let rgba: Vec<u8> = dots.chunks(3).flat_map(|dot| [dot[0], dot[1], dot[2], 255]).collect();
    let plan = find::look(&rgba, (w, h), false).unwrap().plan().unwrap();
    let (place, own, light) = (plan.place, plan.own, plan.way.light);
    println!(
        "{:?} {own:?}, dots read: back {} {}, forth {} {}",
        plan.way, plan.back[0].count, plan.back[1].count, plan.forth[0].count, plan.forth[1].count
    );
    let read = |v: u8| if light { to_light(v as f32) } else { v as f32 / 255.0 };
    let write = |v: f32| if light { to_colour(v) } else { v * 255.0 }.round().clamp(0.0, 255.0) as u8;
    let run = |dots: &[f32], (w, h): (usize, usize), tables: &[shiocore::stretch::Table; 2]| -> Vec<f32> {
        let rows: Vec<Vec<f32>> = (0..h).map(|y| tables[0].apply(&dots[y * w..][..w])).collect();
        let columns: Vec<Vec<f32>> =
            (0..tables[0].long).map(|x| tables[1].apply(&rows.iter().map(|row| row[x]).collect::<Vec<_>>())).collect();
        (0..tables[1].long).flat_map(|y| columns.iter().map(move |column| column[y])).collect()
    };
    let mut colours = Vec::new();
    for c in 0..3 {
        let big: Vec<f32> = (0..place.h as usize * place.w as usize)
            .map(|i| {
                let (x, y) = (i % place.w as usize + place.x as usize, i / place.w as usize + place.y as usize);
                read(rgba[(y * w + x) * 4 + c])
            })
            .collect();
        let small: Vec<u8> =
            run(&big, (place.w as usize, place.h as usize), &plan.back).into_iter().map(write).collect();
        let again: Vec<u8> =
            run(&small.iter().map(|v| read(*v)).collect::<Vec<_>>(), (own.0 as usize, own.1 as usize), &plan.forth)
                .into_iter()
                .map(write)
                .collect();
        colours.push((small, again));
    }
    let save = |name: &str, (w, h): (i32, i32), of: &dyn Fn(usize) -> u8| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend((0..(w * h * 3) as usize).map(of));
        fs::write(name, out).unwrap();
    };
    save(&names[1], own, &|i| colours[i % 3].0[i / 3]);
    save(&names[2], (place.w, place.h), &|i| colours[i % 3].1[i / 3]);
}
