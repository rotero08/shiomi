//! `true_size PICTURE.ppm...`: from which size did the game stretch this picture? For trying it out with real games.
//! OWN=1280x720: what every way loses, if the picture had this size before. QUICK=1: only usual sizes.
use std::{env, fs, time::Instant};

fn main() {
    for name in env::args().skip(1) {
        let file = fs::read(&name).expect("a file");
        // "P6 width height 255", then the dots.
        let mut parts = file.splitn(4, |byte| byte.is_ascii_whitespace());
        let mut number = || parts.next().and_then(|part| std::str::from_utf8(part).ok()?.parse::<usize>().ok());
        let (_, w, h) = (number(), number().expect("a width"), number().expect("a height"));
        let dots =
            parts.next().and_then(|rest| rest.splitn(2, |byte| byte.is_ascii_whitespace()).nth(1)).expect("dots");
        let rgba: Vec<u8> = dots.chunks(3).flat_map(|dot| [dot[0], dot[1], dot[2], 255]).collect();
        if let Some((ow, oh)) = env::var("OWN").ok().and_then(|own| {
            let (w, h) = own.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        }) {
            for (place, way, [across, down]) in shiocore::find::explain(&rgba, (w, h), (ow, oh)) {
                let of = |(part, lost): (f32, f32)| format!("{:3.0} % fit, {lost:.3} lost", part * 100.0);
                println!("{place:?} {way:?}: across {}, down {}", of(across), of(down));
            }
        }
        let start = Instant::now();
        println!(
            "{name}: {w}x{h} {:?}, {} ms",
            shiocore::find::look(&rgba, (w, h), env::var("QUICK").is_err()),
            start.elapsed().as_millis()
        );
    }
}
