//! Yiddish text folded for comparing: no vowel marks, the double letters as two letters,
//! lower case, and words separated by single spaces.
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub fn normalize(text: &str) -> String {
    text.nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace('װ', "וו")
        .replace('ײ', "יי")
        .replace('ױ', "וי")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
