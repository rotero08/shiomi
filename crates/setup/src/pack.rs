//! The files at the end of the program: packed, then their packed size, the number of the version, and a mark.
//! `packaging/windows/setup.py` puts them there.
use std::{
    io::Read,
    path::{Component, Path},
};

use anyhow::{Context, Result, ensure};
use flate2::read::ZlibDecoder;

const MARK: &[u8; 16] = b"shiomi-files-01\n";
/// The packed size and the number of the version, 8 bytes each, and the mark.
const END: usize = 8 + 8 + MARK.len();
/// Nothing of us is bigger than this, all together.
const BIGGEST: u64 = 500 << 20;

pub struct File {
    pub name: String,
    pub content: Vec<u8>,
}

pub struct Pack<'a> {
    pub build: u64,
    /// The program without its files.
    pub alone: &'a [u8],
    packed: &'a [u8],
}

fn number(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

impl<'a> Pack<'a> {
    /// `None`: nothing hangs at this program.
    pub fn of(program: &'a [u8]) -> Option<Self> {
        let (rest, end) = program.split_at_checked(program.len().checked_sub(END)?)?;
        if &end[16..] != MARK {
            return None;
        }
        let size = usize::try_from(number(&end[..8])?).ok()?;
        let (alone, packed) = rest.split_at_checked(rest.len().checked_sub(size)?)?;
        Some(Self { build: number(&end[8..16])?, alone, packed })
    }

    /// Everything is unpacked before the first file is written. A damaged download fails here.
    pub fn files(&self) -> Result<Vec<File>> {
        let mut all = Vec::new();
        ZlibDecoder::new(self.packed).take(BIGGEST).read_to_end(&mut all).context("unpack")?;
        let (mut rest, mut files) = (all.as_slice(), Vec::new());
        while !rest.is_empty() {
            let name = String::from_utf8(piece(&mut rest)?.to_vec()).context("a strange name")?;
            let mut parts = Path::new(&name).components();
            ensure!(!name.is_empty() && parts.all(|part| matches!(part, Component::Normal(_))), "a strange name");
            files.push(File { name, content: piece(&mut rest)?.to_vec() });
        }
        Ok(files)
    }
}

/// Eight bytes say how long it is.
fn piece<'a>(rest: &mut &'a [u8]) -> Result<&'a [u8]> {
    let (long, after) = rest.split_at_checked(8).context("it ends too early")?;
    let long = number(long).and_then(|long| usize::try_from(long).ok()).context("a strange size")?;
    let (piece, after) = after.split_at_checked(long).context("it ends too early")?;
    *rest = after;
    Ok(piece)
}

/// The number that `build.sh` puts into Shiomi's program.
pub fn build_of(program: &[u8]) -> Option<u64> {
    const BEFORE: &[u8] = b"shiomi-build:";
    let mut places = program.windows(BEFORE.len() + 13).filter(|piece| piece.starts_with(BEFORE));
    places.find_map(|piece| {
        let digits = std::str::from_utf8(&piece[BEFORE.len()..BEFORE.len() + 12]).ok()?;
        digits.parse().ok().filter(|_| piece.ends_with(b";"))
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};

    use super::*;

    /// The same as in `packaging/windows/setup.py`.
    fn hang(alone: &[u8], build: u64, files: &[File]) -> Result<Vec<u8>> {
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
        for file in files {
            for part in [file.name.as_bytes(), &file.content] {
                packed.write_all(&(part.len() as u64).to_le_bytes())?;
                packed.write_all(part)?;
            }
        }
        let packed = packed.finish()?;
        let sizes = [packed.len() as u64, build].map(u64::to_le_bytes).concat();
        Ok([alone, &packed, &sizes, MARK].concat())
    }

    fn file(name: &str, content: &[u8]) -> File {
        File { name: name.into(), content: content.into() }
    }

    #[test]
    fn everything_comes_out_again() {
        let files = [file("shiomi.exe", &[7; 5000]), file("licences/a b.txt", b""), file("読.txt", b"text")];
        let whole = hang(b"the program", 202612300700, &files).unwrap();
        let pack = Pack::of(&whole).unwrap();
        assert_eq!((pack.alone, pack.build), (b"the program".as_slice(), 202612300700));
        let out = pack.files().unwrap();
        assert_eq!(out.len(), 3);
        assert!(out.iter().zip(&files).all(|(a, b)| a.name == b.name && a.content == b.content));
        // The program alone has nothing.
        assert!(Pack::of(pack.alone).is_none() && Pack::of(b"").is_none());
    }

    #[test]
    fn what_is_damaged_is_not_used() {
        let whole = hang(b"the program", 1, &[file("a", &(0..=255).collect::<Vec<u8>>())]).unwrap();
        // The download stopped too early.
        assert!(Pack::of(&whole[..whole.len() - 1]).is_none());
        for at in 11..whole.len() - END {
            let mut other = whole.clone();
            other[at] ^= 0x55;
            assert!(Pack::of(&other).unwrap().files().is_err(), "{at}");
        }
        for name in ["", "../a", "/a", "a/../../b"] {
            let whole = hang(b"", 1, &[file(name, b"x")]).unwrap();
            assert!(Pack::of(&whole).unwrap().files().is_err(), "{name}");
        }
    }

    #[test]
    fn the_number_is_found_in_the_program() {
        assert_eq!(build_of(b"..shiomi-build:..shiomi-build:202612300700;.."), Some(202612300700));
        assert_eq!(build_of(b"shiomi-build:............;"), None);
        assert_eq!(build_of(b"nothing"), None);
    }
}
