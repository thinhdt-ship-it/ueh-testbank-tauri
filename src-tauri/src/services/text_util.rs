use unicode_normalization::UnicodeNormalization;

/// Case/diacritic-insensitive comparison key for Vietnamese text: trims, strips combining
/// diacritical marks (U+0300-U+036F, what NFD decomposes Vietnamese tone marks into), then
/// replaces "đ"/"Đ" (which NFD does NOT decompose, since it is its own letter, not d+mark).
pub fn normalize(text: &str) -> String {
    let trimmed = text.trim();
    let decomposed: String = trimmed.nfd().collect();
    let stripped: String = decomposed
        .chars()
        .filter(|c| !is_combining_mark(*c))
        .collect();
    let replaced: String = stripped
        .chars()
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            other => other,
        })
        .collect();
    replaced.nfc().collect()
}

fn is_combining_mark(c: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&c)
}

pub fn normalize_eq(a: &str, b: &str) -> bool {
    normalize(a).eq_ignore_ascii_case(&normalize(b))
}

pub fn normalize_contains(haystack: &str, needle: &str) -> bool {
    normalize(haystack)
        .to_ascii_lowercase()
        .contains(&normalize(needle).to_ascii_lowercase())
}
