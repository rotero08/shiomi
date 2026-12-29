//! Text for people. English sentences are the keys, and the other language lives in one table.

use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

use serde::{Deserialize, Serialize};

use crate::system;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    English,
    Spanish,
}

impl Default for Language {
    /// The best guess for a computer that was never asked.
    fn default() -> Self {
        let set = system::language();
        if set.is_some_and(|name| name.starts_with("es")) { Language::Spanish } else { Language::English }
    }
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::Spanish];
    /// Always in the language itself.
    pub fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Spanish => "Español",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);
static SPANISH: &str = include_str!("../words/es.tsv");

pub fn set_language(language: Language) {
    CURRENT.store(language as u8, Ordering::Relaxed);
}

fn is_spanish() -> bool {
    CURRENT.load(Ordering::Relaxed) == Language::Spanish as u8
}

/// One line per sentence, English and translation with a tab between them.
fn lines(text: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t'))
}

/// The sentence in the person's language. Text without a translation stays English. Where one English word has two
/// meanings, the key says which: "Normal|size".
pub fn t(english: &'static str) -> &'static str {
    translation(english).unwrap_or_else(|| english.split_once('|').map_or(english, |(text, _)| text))
}

fn translation(english: &str) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    if !is_spanish() {
        return None;
    }
    TABLE.get_or_init(|| lines(SPANISH).collect()).get(english).copied()
}

/// A reason that was put together somewhere else, for example "the game's screen: no graphics card was found". Every
/// part that is in the table gets translated.
pub fn known(text: &str) -> String {
    let parts: Vec<&str> = text.split(": ").map(|part| translation(part).unwrap_or(part)).collect();
    parts.join(": ")
}

/// Like `t`, with `{}` places filled in order.
pub fn tf(english: &'static str, values: &[&dyn std::fmt::Display]) -> String {
    let mut parts = t(english).split("{}");
    let mut out = parts.next().unwrap_or_default().to_owned();
    let mut values = values.iter();
    for part in parts {
        if let Some(value) = values.next() {
            out.push_str(&value.to_string());
        }
        out.push_str(part);
    }
    out
}

/// 1.50 as "1.5", or "1,5" in Spanish.
pub fn decimal(number: f64, places: usize) -> String {
    let text = format!("{number:.places$}");
    let short = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if is_spanish() { short.replace('.', ",") } else { short.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_are_filled_in_order() {
        assert_eq!(tf("{} of {} files", &[&2, &"three"]), "2 of three files");
        assert_eq!(t("Normal|size"), "Normal");
        assert_eq!(known("the start file: gone"), "the start file: gone");
        assert_eq!((decimal(1.5, 2), decimal(2.0, 2), decimal(10.0, 0)), ("1.5".into(), "2".into(), "10".into()));
    }

    #[test]
    fn every_translation_fits_its_sentence() {
        let mut seen = std::collections::HashSet::new();
        for line in SPANISH.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (english, spanish) = line.split_once('\t').unwrap_or_else(|| panic!("no tab in: {line}"));
            assert_eq!(english.matches("{}").count(), spanish.matches("{}").count(), "{english}");
            assert!(!spanish.trim().is_empty() && !spanish.contains('\t'), "{english}");
            assert!(seen.insert(english), "twice: {english}");
        }
    }
}
