use roxmltree::Node;

use crate::ooxml::{cell_text, find_cells, find_rows, find_tables, DocxPackage};
use super::difficulty::{EASY_CANDIDATES, HARD_CANDIDATES, MEDIUM_CANDIDATES};
use super::text_util::normalize_contains;

pub const UID_CANDIDATES: &[&str] = &["UID", "Mã", "Ma", "ID", "STT"];
pub const QUESTIONS_IN_EXAM_CANDIDATES: &[&str] = &["Số câu trong đề"];
pub const QUESTIONS_TO_COMPOSE_CANDIDATES: &[&str] = &["Số câu cần biên soạn"];
pub const EXPECTED_COUNT_CANDIDATES: &[&str] = &["Số câu dự kiến trong đề"];

#[derive(Debug, Clone, serde::Serialize)]
pub struct BlueprintGrid {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn read_blueprint_grid(path: &str) -> Result<BlueprintGrid, String> {
    let pkg = DocxPackage::open(path)?;
    let doc = roxmltree::Document::parse(&pkg.document_xml)
        .map_err(|e| format!("Không đọc được nội dung file Blueprint: {e}"))?;

    let body = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "body")
        .ok_or_else(|| "Không đọc được nội dung file Blueprint.".to_string())?;

    let tables = find_tables(body);
    if tables.is_empty() {
        return Err("Không tìm thấy bảng (table) nào trong file Blueprint.".to_string());
    }

    // Blueprint files sometimes carry a small metadata table (e.g. course code) before the
    // actual grid, so prefer the table whose header row looks like the real blueprint grid.
    let table = tables
        .iter()
        .find(|t| looks_like_blueprint_grid(**t))
        .copied()
        .unwrap_or(tables[0]);

    Ok(table_to_grid(table))
}

fn looks_like_blueprint_grid(table: Node) -> bool {
    let rows = find_rows(table);
    let Some(first_row) = rows.first() else {
        return false;
    };
    let header_cells: Vec<String> = find_cells(*first_row).iter().map(|c| cell_text(*c)).collect();
    if header_cells.len() < 3 {
        return false;
    }

    let has_match = |candidates: &[&str]| {
        header_cells
            .iter()
            .any(|h| candidates.iter().any(|c| normalize_contains(h, c)))
    };

    has_match(UID_CANDIDATES)
        && (has_match(EASY_CANDIDATES) || has_match(MEDIUM_CANDIDATES) || has_match(HARD_CANDIDATES))
}

fn table_to_grid(table: Node) -> BlueprintGrid {
    let rows = find_rows(table);
    if rows.is_empty() {
        return BlueprintGrid { headers: Vec::new(), rows: Vec::new() };
    }

    let rows_text: Vec<Vec<String>> = rows
        .iter()
        .map(|r| find_cells(*r).iter().map(|c| cell_text(*c)).collect())
        .collect();

    let column_count = rows_text.iter().map(|r| r.len()).max().unwrap_or(0);
    let header_source = &rows_text[0];

    let mut headers: Vec<String> = Vec::with_capacity(column_count);
    for i in 0..column_count {
        let raw = header_source
            .get(i)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Column{}", i + 1));
        headers.push(make_unique(&headers, raw));
    }

    let mut data_rows = Vec::new();
    for row_text in rows_text.iter().skip(1) {
        let mut row = Vec::with_capacity(column_count);
        for i in 0..column_count {
            row.push(row_text.get(i).cloned().unwrap_or_default());
        }
        data_rows.push(row);
    }

    BlueprintGrid { headers, rows: data_rows }
}

fn make_unique(existing: &[String], base: String) -> String {
    if !existing.contains(&base) {
        return base;
    }
    let mut suffix = 1;
    loop {
        let candidate = format!("{base}_{suffix}");
        if !existing.contains(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct McqColumnIndices {
    pub uid: Option<usize>,
    pub easy: Option<usize>,
    pub medium: Option<usize>,
    pub hard: Option<usize>,
    pub questions_in_exam: Option<usize>,
    pub questions_to_compose: Option<usize>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EssayColumnIndices {
    pub uid: Option<usize>,
    pub expected_count: Option<usize>,
}

fn resolve_uid_index(headers: &[String]) -> Option<usize> {
    find_column_index(headers, UID_CANDIDATES).or(if headers.is_empty() { None } else { Some(0) })
}

pub fn resolve_mcq_columns(headers: &[String]) -> McqColumnIndices {
    McqColumnIndices {
        uid: resolve_uid_index(headers),
        easy: find_column_index(headers, EASY_CANDIDATES),
        medium: find_column_index(headers, MEDIUM_CANDIDATES),
        hard: find_column_index(headers, HARD_CANDIDATES),
        questions_in_exam: find_column_index(headers, QUESTIONS_IN_EXAM_CANDIDATES),
        questions_to_compose: find_column_index(headers, QUESTIONS_TO_COMPOSE_CANDIDATES),
    }
}

pub fn resolve_essay_columns(headers: &[String]) -> EssayColumnIndices {
    EssayColumnIndices {
        uid: resolve_uid_index(headers),
        expected_count: find_column_index(headers, EXPECTED_COUNT_CANDIDATES),
    }
}

/// Finds the index of the column whose header matches one of `candidates`, preferring an exact
/// (diacritic/case-insensitive) match and falling back to a substring match.
pub fn find_column_index(headers: &[String], candidates: &[&str]) -> Option<usize> {
    for candidate in candidates {
        if let Some(i) = headers.iter().position(|h| super::text_util::normalize_eq(h, candidate)) {
            return Some(i);
        }
    }
    for candidate in candidates {
        if let Some(i) = headers.iter().position(|h| normalize_contains(h, candidate)) {
            return Some(i);
        }
    }
    None
}
