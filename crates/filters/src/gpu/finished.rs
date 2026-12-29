//! Windows' own compiler needs up to a minute for the big models. So this library brings every shader finished, made with
//! that same compiler (`examples/finish.rs`). Each one is found by a number that comes from its text. So an old one is
//! never used for a text that has changed. Then Windows compiles it when it is needed, and the player waits.

/// One after the other: its number, its length, and the shader.
const ALL: &[u8] = include_bytes!("../../finished/windows.bin");
/// The two numbers in front of each.
const HEAD: usize = 12;

/// Another text has another number (FNV-1a).
fn number(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |number, byte| (number ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

/// The finished shader for this text.
pub fn find(text: &str) -> Option<&'static [u8]> {
    find_in(ALL, number(text))
}

fn find_in(mut all: &[u8], number: u64) -> Option<&[u8]> {
    while let Some((head, rest)) = all.split_at_checked(HEAD) {
        let long = u32::from_le_bytes(head[8..].try_into().ok()?);
        let (code, next) = rest.split_at_checked(long as usize)?;
        if head[..8] == number.to_le_bytes() {
            return Some(code);
        }
        all = next;
    }
    None
}

/// How it stands in the file. For the program that makes it.
pub fn entry(text: &str, code: &[u8]) -> Vec<u8> {
    let long = code.len() as u32;
    [&number(text).to_le_bytes()[..], &long.to_le_bytes(), code].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_one_is_found_again() {
        let all = [entry("one", b"first"), entry("two", b""), entry("three", b"the last")].concat();
        assert_eq!(find_in(&all, number("one")), Some(&b"first"[..]));
        assert_eq!(find_in(&all, number("two")), Some(&b""[..]));
        assert_eq!(find_in(&all, number("three")), Some(&b"the last"[..]));
        assert_eq!(find_in(&all, number("four")), None);
        assert_eq!(find_in(&all[..all.len() - 1], number("three")), None, "a file that was cut off");
        assert_eq!(find_in(&all[..5], number("one")), None);
    }

    /// Whoever changes a shader has to finish it again.
    #[test]
    fn none_is_missing() {
        let missing: Vec<String> = crate::shaders()
            .unwrap()
            .into_iter()
            .filter(|(_, shader)| find(&shader.text).is_none())
            .map(|(name, _)| name)
            .collect();
        assert!(missing.is_empty(), "examples/finish.rs has to compile these again: {missing:?}");
    }
}
