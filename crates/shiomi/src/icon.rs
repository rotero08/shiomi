//! The icon inside a program for Windows. A game's file is from anybody, so every number in it is checked, and only the
//! few pieces that are needed are read: some games are bigger than a gigabyte.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::{Context as _, Result, bail, ensure};
use image::{ImageFormat, ImageReader, Limits};
use shiocore::Picture;

/// Kinds of things inside a program: one picture, and a list of pictures that are the same icon in several sizes.
const PICTURE: u32 = 3;
const ICON: u32 = 14;
/// No honest icon has more dots on a side, more bytes, or lies in a longer list.
const WIDEST: u32 = 1024;
const MOST: u32 = 8 << 20;
const LONGEST: u16 = 4096;

/// The icon that a desktop would show for this program, in the size that fits best for so many dots.
pub fn of_program(file: &Path, dots: u32) -> Result<Picture> {
    of(File::open(file)?, dots).with_context(|| format!("the icon of {}", file.display()))
}

fn of<F: Read + Seek>(file: F, dots: u32) -> Result<Picture> {
    let mut program = Program::open(file)?;
    // The first one is the program's own.
    let list = program.first(ICON)?;
    let number = best(&list, dots).context("an icon without pictures")?;
    let picture = program.numbered(PICTURE, number)?;
    draw(&picture)
}

/// Which picture of an icon is the best one: the smallest that is big enough, otherwise the biggest. Of the same size,
/// the one with the most colours.
fn best(list: &[u8], dots: u32) -> Option<u32> {
    let count = usize::from(u16_at(list, 4)?);
    let all = list.get(6..)?.as_chunks::<14>().0.iter().take(count);
    let one = |line: &[u8; 14]| {
        // 0 stands for 256.
        let wide = if line[0] == 0 { 256 } else { u32::from(line[0]) };
        let fit = if wide >= dots { (1, u32::MAX - wide) } else { (0, wide) };
        ((fit, u16_at(line, 6)), u16_at(line, 12))
    };
    let (_, number) = all.map(one).max_by_key(|(good, _)| *good)?;
    number.map(u32::from)
}

/// One picture of an icon: a PNG, or the dots as Windows has kept them since its first days.
fn draw(picture: &[u8]) -> Result<Picture> {
    if picture.starts_with(b"\x89PNG") {
        let mut reader = ImageReader::with_format(std::io::Cursor::new(picture), ImageFormat::Png);
        let mut limits = Limits::default();
        (limits.max_image_width, limits.max_image_height) = (Some(WIDEST), Some(WIDEST));
        reader.limits(limits);
        let image = reader.decode()?.into_rgba8();
        return Ok(Picture { w: image.width(), h: image.height(), rgba: image.into_raw() });
    }
    dots(picture).context("an icon that nobody understands")
}

fn dots(picture: &[u8]) -> Option<Picture> {
    let (head, wide, high) = (u32_at(picture, 0)?, u32_at(picture, 4)?, u32_at(picture, 8)?);
    let (bits, packed, colours) = (u16_at(picture, 14)?, u32_at(picture, 16)?, u32_at(picture, 32)?);
    // The height counts twice, because a second picture lies behind: which dots can be seen through.
    let high = high / 2;
    if !(40..=124).contains(&head) || packed != 0 || !(1..=WIDEST).contains(&wide) || !(1..=WIDEST).contains(&high) {
        return None;
    }
    let colours = match (bits, colours) {
        (1 | 4 | 8, 0) => 1 << bits,
        (1 | 4 | 8, some) => some.min(1 << bits),
        (24 | 32, _) => 0,
        _ => return None,
    } as usize;
    let table = picture.get(head as usize..)?;
    let rows = table.get(colours * 4..)?;
    // Every row fills whole groups of four bytes.
    let long = |bits: u16| (wide as usize * usize::from(bits)).div_ceil(32) * 4;
    let (row, mask_row) = (long(bits), long(1));
    let masks = rows.get(row * high as usize..).unwrap_or_default();
    let mut rgba = Vec::with_capacity((wide * high * 4) as usize);
    // The lowest row comes first.
    for y in (0..high as usize).rev() {
        let (line, mask) = (rows.get(y * row..(y + 1) * row)?, masks.get(y * mask_row..(y + 1) * mask_row));
        for x in 0..wide as usize {
            let few = |bits: usize| {
                let shift = 8 - bits - x * bits % 8;
                let number = usize::from(line[x * bits / 8] >> shift) & ((1 << bits) - 1);
                table.get(number * 4..number * 4 + 3).filter(|_| number < colours).unwrap_or(&[0, 0, 0])
            };
            let blue_first = match bits {
                32 => &line[x * 4..x * 4 + 3],
                24 => &line[x * 3..x * 3 + 3],
                few_bits => few(few_bits.into()),
            };
            let hidden = mask.is_some_and(|mask| mask[x / 8] >> (7 - x % 8) & 1 == 1);
            let solid = if bits == 32 { line[x * 4 + 3] } else { u8::from(!hidden) * 255 };
            rgba.extend([blue_first[2], blue_first[1], blue_first[0], solid]);
        }
    }
    // Old programs wrote nothing where today stands how solid a dot is.
    if bits == 32 && rgba.iter().skip(3).step_by(4).all(|solid| *solid == 0) {
        for (at, dot) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (at % wide as usize, high as usize - 1 - at / wide as usize);
            let hidden = masks.get(y * mask_row + x / 8).is_some_and(|byte| byte >> (7 - x % 8) & 1 == 1);
            dot[3] = u8::from(!hidden) * 255;
        }
    }
    Some(Picture { w: wide, h: high, rgba })
}

/// The part of a program's file where its icons lie.
struct Program<F> {
    file: F,
    /// Where each part stands in memory, how long it is, and where it begins in the file.
    parts: Vec<(u32, u32, u32)>,
    /// Where the tree with all things begins in the file.
    tree: u64,
}

impl<F: Read + Seek> Program<F> {
    fn open(mut file: F) -> Result<Self> {
        let start = take(&mut file, 0, 64)?;
        ensure!(start.starts_with(b"MZ"), "not a program for Windows");
        let at = u64::from(u32_at(&start, 60).unwrap_or_default());
        let head = take(&mut file, at, 24)?;
        ensure!(head.starts_with(b"PE\0\0"), "not a program for Windows");
        let count = u16_at(&head, 6).unwrap_or_default().min(96);
        let long = u16_at(&head, 20).unwrap_or_default();
        let more = take(&mut file, at + 24, u32::from(long))?;
        // Programs with 64 bits have some longer numbers before the list of places.
        let places = if u16_at(&more, 0) == Some(0x20b) { 112 } else { 96 };
        let things = u32_at(&more, places + 2 * 8).filter(|place| *place != 0).context("nothing is in it")?;
        let table = take(&mut file, at + 24 + u64::from(long), u32::from(count) * 40)?;
        let one =
            |line: &[u8; 40]| Some((u32_at(line, 12)?, u32_at(line, 8)?.max(u32_at(line, 16)?), u32_at(line, 20)?));
        let parts = table.as_chunks::<40>().0.iter().filter_map(one).collect();
        let mut program = Self { file, parts, tree: 0 };
        program.tree = program.place(things).context("nothing is in it")?;
        Ok(program)
    }

    /// Where something lies in the file that has this place in memory.
    fn place(&self, memory: u32) -> Option<u64> {
        let part = self.parts.iter().find(|(start, long, _)| memory.checked_sub(*start).is_some_and(|far| far < *long));
        part.map(|(start, _, file)| u64::from(*file) + u64::from(memory - start))
    }

    /// One branch of the tree: names or numbers, and where each one leads.
    fn branch(&mut self, at: u32) -> Result<Vec<(u32, u32)>> {
        let head = take(&mut self.file, self.tree + u64::from(at), 16)?;
        let count = u16_at(&head, 12).unwrap_or_default().saturating_add(u16_at(&head, 14).unwrap_or_default());
        let lines = take(&mut self.file, self.tree + u64::from(at) + 16, u32::from(count.min(LONGEST)) * 8)?;
        Ok(lines.as_chunks::<8>().0.iter().filter_map(|line| Some((u32_at(line, 0)?, u32_at(line, 4)?))).collect())
    }
    fn first(&mut self, kind: u32) -> Result<Vec<u8>> {
        self.find(kind, None)
    }
    fn numbered(&mut self, kind: u32, number: u32) -> Result<Vec<u8>> {
        self.find(kind, Some(number))
    }

    /// The tree has three steps: the kind, the number, and the language.
    fn find(&mut self, kind: u32, number: Option<u32>) -> Result<Vec<u8>> {
        /// This bit says that another branch follows.
        const MORE: u32 = 1 << 31;
        let mut at = 0;
        for (step, wanted) in [Some(kind), number, None].into_iter().enumerate() {
            let lines = self.branch(at)?;
            let line = lines.iter().find(|(name, _)| wanted.is_none_or(|wanted| *name == wanted));
            let (_, to) = line.context("it has no icon")?;
            ensure!((to & MORE != 0) == (step < 2), "a broken tree");
            at = to & !MORE;
        }
        let leaf = take(&mut self.file, self.tree + u64::from(at), 16)?;
        let (Some(memory), Some(long)) = (u32_at(&leaf, 0), u32_at(&leaf, 4)) else { bail!("a broken tree") };
        ensure!(long <= MOST, "an icon of {long} bytes");
        let place = self.place(memory).context("an icon outside of the file")?;
        take(&mut self.file, place, long)
    }
}

/// A piece of the file. Never more than there is, whatever the numbers say.
fn take<F: Read + Seek>(file: &mut F, at: u64, long: u32) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut piece = Vec::new();
    file.take(long.into()).read_to_end(&mut piece)?;
    ensure!(piece.len() == long as usize, "the file ends too early");
    Ok(piece)
}
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(all: &[u32]) -> Vec<u8> {
        all.iter().flat_map(|number| number.to_le_bytes()).collect()
    }
    /// An icon of 2 x 2 dots in 32 bits. Its first row in the file is the lowest one.
    fn small(solid: [u8; 4]) -> Vec<u8> {
        let mut icon = numbers(&[40, 2, 4]);
        icon.extend([1, 0, 32, 0]);
        icon.extend(numbers(&[0; 6]));
        for (at, solid) in solid.into_iter().enumerate() {
            icon.extend([at as u8, 10, 200, solid]);
        }
        icon.extend([0b0100_0000, 0, 0, 0, 0, 0, 0, 0]);
        icon
    }
    /// A program of 64 bits with one part, where only the tree with two kinds of things lies.
    fn program(icon: &[u8]) -> Vec<u8> {
        const MORE: u32 = 1 << 31;
        let branch = |lines: &[(u32, u32)]| {
            let mut all = numbers(&[0, 0, 0, (lines.len() as u32) << 16]);
            all.extend(lines.iter().flat_map(|(name, to)| numbers(&[*name, *to])));
            all
        };
        let mut tree = branch(&[(PICTURE, MORE | 32), (ICON, MORE | 80)]);
        tree.extend([branch(&[(5, MORE | 56)]), branch(&[(1033, 128)])].concat());
        tree.extend([branch(&[(1, MORE | 104)]), branch(&[(1033, 144)])].concat());
        let list = [&[0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 32, 0][..], &numbers(&[icon.len() as u32]), &[5, 0]].concat();
        tree.extend(numbers(&[0x1000 + 160, icon.len() as u32, 0, 0]));
        tree.extend(numbers(&[0x1000 + 160 + icon.len() as u32, list.len() as u32, 0, 0]));
        tree.extend([icon, &list].concat());
        let mut file = vec![0; 512];
        file[..2].copy_from_slice(b"MZ");
        file[60] = 64;
        file[64..68].copy_from_slice(b"PE\0\0");
        (file[70], file[84]) = (1, 240);
        file[88..90].copy_from_slice(&[0x0b, 0x02]);
        file[88 + 128..88 + 132].copy_from_slice(&0x1000_u32.to_le_bytes());
        let part = numbers(&[tree.len() as u32, 0x1000, tree.len() as u32, 512]);
        file[328 + 8..328 + 24].copy_from_slice(&part);
        file.extend(tree);
        file
    }
    fn read(file: Vec<u8>) -> Result<Picture> {
        of(std::io::Cursor::new(file), 64)
    }

    #[test]
    fn an_icon_comes_out_of_a_program() {
        let icon = read(program(&small([255, 128, 0, 255]))).unwrap();
        assert_eq!((icon.w, icon.h), (2, 2));
        assert_eq!(icon.rgba, [200, 10, 2, 0, 200, 10, 3, 255, 200, 10, 0, 255, 200, 10, 1, 128]);
        let old = read(program(&small([0; 4]))).unwrap();
        let solid: Vec<_> = old.rgba.iter().skip(3).step_by(4).copied().collect();
        assert_eq!(solid, [255, 255, 255, 0], "then the second picture says what can be seen through");
    }

    #[test]
    fn few_colours_come_from_a_table() {
        let mut icon = numbers(&[40, 8, 2]);
        icon.extend([1, 0, 1, 0]);
        icon.extend(numbers(&[0; 6]));
        icon.extend([1, 2, 3, 0, 4, 5, 6, 0, 0b1000_0001, 0, 0, 0, 0b0000_0001, 0, 0, 0]);
        let icon = dots(&icon).unwrap();
        assert_eq!((icon.w, icon.h), (8, 1));
        assert_eq!((&icon.rgba[..8], &icon.rgba[28..]), (&[6, 5, 4, 255, 3, 2, 1, 255][..], &[6, 5, 4, 0][..]));
    }

    #[test]
    fn the_best_size_is_taken() {
        let line = |wide: u8, bits: u8, number: u8| [wide, wide, 0, 0, 1, 0, bits, 0, 0, 0, 0, 0, number, 0];
        let list = |lines: &[[u8; 14]]| [&[0, 0, 1, 0, lines.len() as u8, 0][..], lines.as_flattened()].concat();
        let all = list(&[line(16, 32, 1), line(32, 32, 2), line(48, 8, 3), line(48, 32, 4), line(0, 32, 5)]);
        assert_eq!((best(&all, 40), best(&all, 60), best(&all, 300)), (Some(4), Some(5), Some(5)));
        assert_eq!((best(&list(&[]), 40), best(&[], 40), best(&[9; 7], 40)), (None, None, None));
    }

    #[test]
    fn a_broken_program_does_no_harm() {
        let good = program(&small([255; 4]));
        assert!(read(b"MZ".to_vec()).is_err() && read(Vec::new()).is_err());
        for end in 0..good.len() - 1 {
            _ = read(good[..end].to_vec());
        }
        for at in 0..good.len() {
            for wrong in [0, 1, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[at] = wrong;
                _ = read(bad);
            }
        }
    }
}
