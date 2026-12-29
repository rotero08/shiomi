//! Tries the small jobs: `jobs cards`, `jobs measure [CARD]`, or `jobs IN.ppm OUT.ppm WIDTH HEIGHT [FILTER as JSON]`.
use anyhow::{Context, Result};
use shiocore::{Filter, Picture, cards, enlarge, measure};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let program = std::env::current_exe()?.ancestors().nth(2).map(|target| target.join(shiocore::PROGRAM));
    let program = program.filter(|file| file.is_file());
    let begun = std::time::Instant::now();
    if args.first().is_some_and(|word| word == "cards") {
        for card in cards(program.as_deref())? {
            println!("{card:?}");
        }
    } else if args.first().is_some_and(|word| word == "measure") {
        for one in measure(program.as_deref(), args.get(1).map(String::as_str))? {
            println!("{:14} {:?}", one.name, one.ms);
        }
    } else {
        let [from, to, w, h, more @ ..] = args.as_slice() else { anyhow::bail!("IN.ppm OUT.ppm WIDTH HEIGHT") };
        let filter = more.first().map_or_else(|| Ok(Filter::default()), |text| serde_json::from_str(text))?;
        let (file, size) = (std::fs::read(from)?, (w.parse()?, h.parse()?));
        let head: Vec<&[u8]> = file.splitn(5, |byte| byte.is_ascii_whitespace()).collect();
        let number =
            |n: usize| std::str::from_utf8(head[n]).context("not a PPM picture")?.parse::<u32>().context("size");
        let rgba = head.last().context("empty")?.as_chunks::<3>().0.iter().flat_map(|d| [d[0], d[1], d[2], 255]);
        let picture = Picture { w: number(1)?, h: number(2)?, rgba: rgba.collect() };
        let big = enlarge(program.as_deref(), &picture, size, &filter, 0.0)?;
        let rgb = big.rgba.as_chunks::<4>().0.iter().flat_map(|d| [d[0], d[1], d[2]]);
        std::fs::write(
            to,
            format!("P6 {} {} 255\n", big.w, big.h).into_bytes().into_iter().chain(rgb).collect::<Vec<u8>>(),
        )?;
    }
    println!("{} ms", begun.elapsed().as_millis());
    Ok(())
}
