use super::text_util::normalize_eq;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

pub const EASY_CANDIDATES: &[&str] = &["Dễ", "De"];
pub const MEDIUM_CANDIDATES: &[&str] = &["TB", "Trung bình", "Trung Binh"];
pub const HARD_CANDIDATES: &[&str] = &["Khó", "Kho"];

impl Difficulty {
    pub fn classify(text: &str) -> Option<Difficulty> {
        if EASY_CANDIDATES.iter().any(|c| normalize_eq(text, c)) {
            return Some(Difficulty::Easy);
        }
        if MEDIUM_CANDIDATES.iter().any(|c| normalize_eq(text, c)) {
            return Some(Difficulty::Medium);
        }
        if HARD_CANDIDATES.iter().any(|c| normalize_eq(text, c)) {
            return Some(Difficulty::Hard);
        }
        None
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Dễ",
            Difficulty::Medium => "TB",
            Difficulty::Hard => "Khó",
        }
    }
}
