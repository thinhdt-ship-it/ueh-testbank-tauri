use std::collections::HashMap;

use rand::seq::SliceRandom;
use rand::thread_rng;

use crate::ooxml::{
    cell_text, find_cells, find_rows, find_tables, images_referenced_by, table_exam_body, ComposedQuestion,
    DescriptionBlock, DocxComposer, DocxPackage, MediaRegistry,
};
use crate::services::essay_cover_template::{write_cover_sheet_docx, CoverInfo};
use super::difficulty::Difficulty;
use super::file_discovery::is_lock_file;

const DESCRIPTION_MARKER: &str = "#DESC#";

#[derive(Clone)]
pub struct ExamQuestion {
    pub uid: String,
    pub difficulty: Difficulty,
    pub source_file: String,
    pub raw_xml: String,
    pub images: HashMap<String, crate::ooxml::MediaPart>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ExamRowRequest {
    pub uid: String,
    pub easy: i32,
    pub medium: i32,
    pub hard: i32,
}

pub struct ExtractionResult {
    pub questions: Vec<ExamQuestion>,
    pub descriptions: Vec<DescriptionBlock>,
    pub warnings: Vec<String>,
    pub composer: DocxComposer,
}

pub fn extract_questions(detail_file_paths: &[String]) -> ExtractionResult {
    let mut questions = Vec::new();
    let mut descriptions = Vec::new();
    let mut warnings = Vec::new();
    let mut composer = DocxComposer::new();

    for path in detail_file_paths {
        let file_name = std::path::Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path)
            .to_string();

        let pkg = match DocxPackage::open(path) {
            Ok(p) => p,
            Err(e) => {
                warnings.push(format!("Không thể đọc file '{file_name}': {e}"));
                continue;
            }
        };

        composer.collect(&pkg);

        let doc = match roxmltree::Document::parse(&pkg.document_xml) {
            Ok(d) => d,
            Err(e) => {
                warnings.push(format!("Không thể đọc file '{file_name}': {e}"));
                continue;
            }
        };
        let Some(body) = doc
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "body")
        else {
            warnings.push(format!("Không đọc được nội dung file: {file_name}"));
            continue;
        };

        for table in find_tables(body) {
            let marker = crate::ooxml::type_marker(table);
            let raw_xml = pkg.document_xml[table.range()].to_string();
            let images = images_referenced_by(&raw_xml, &pkg.image_rels);

            if marker.as_deref().map(|m| m.eq_ignore_ascii_case(DESCRIPTION_MARKER)).unwrap_or(false) {
                descriptions.push(DescriptionBlock { source_file: path.clone(), raw_xml, images });
                continue;
            }

            if let Some(q) = try_extract_question(table, path, &raw_xml, images) {
                questions.push(q);
            }
        }
    }

    ExtractionResult { questions, descriptions, warnings, composer }
}

fn try_extract_question(
    table: roxmltree::Node,
    source_file: &str,
    raw_xml: &str,
    images: HashMap<String, crate::ooxml::MediaPart>,
) -> Option<ExamQuestion> {
    let rows = find_rows(table);
    if rows.len() < 3 {
        return None;
    }

    let uid_text = first_cell_text(rows[1]);
    let uid = uid_text.split(',').next().unwrap_or("").trim().to_string();
    if uid.is_empty() {
        return None;
    }

    let difficulty_text = first_cell_text(rows[2]);
    let difficulty = Difficulty::classify(&difficulty_text)?;

    Some(ExamQuestion {
        uid,
        difficulty,
        source_file: source_file.to_string(),
        raw_xml: raw_xml.to_string(),
        images,
    })
}

fn first_cell_text(row: roxmltree::Node) -> String {
    find_cells(row).first().map(|c| cell_text(*c)).unwrap_or_default()
}

pub struct SelectionResult {
    pub selected: Vec<ExamQuestion>,
    pub warnings: Vec<String>,
}

pub fn select_questions(pool: &[ExamQuestion], requests: &[ExamRowRequest]) -> SelectionResult {
    let mut warnings = Vec::new();
    let mut selected = Vec::new();
    let mut rng = thread_rng();

    let mut lookup: HashMap<(String, Difficulty), Vec<&ExamQuestion>> = HashMap::new();
    for q in pool {
        lookup.entry((q.uid.trim().to_uppercase(), q.difficulty)).or_default().push(q);
    }

    for req in requests {
        let uid_key = req.uid.trim().to_uppercase();
        for (difficulty, count) in [
            (Difficulty::Easy, req.easy),
            (Difficulty::Medium, req.medium),
            (Difficulty::Hard, req.hard),
        ] {
            if count <= 0 {
                continue;
            }
            let key = (uid_key.clone(), difficulty);
            match lookup.get(&key) {
                None => {
                    warnings.push(format!(
                        "UID '{}' - {}: cần {} câu nhưng không có câu nào trong ngân hàng đề.",
                        req.uid,
                        difficulty.display_label(),
                        count
                    ));
                }
                Some(candidates) => {
                    let mut shuffled: Vec<&ExamQuestion> = candidates.clone();
                    shuffled.shuffle(&mut rng);
                    let take = (count as usize).min(shuffled.len());
                    if take < count as usize {
                        warnings.push(format!(
                            "UID '{}' - {}: cần {} câu nhưng chỉ có {} câu khả dụng.",
                            req.uid,
                            difficulty.display_label(),
                            count,
                            shuffled.len()
                        ));
                    }
                    selected.extend(shuffled.into_iter().take(take).cloned());
                }
            }
        }
    }

    SelectionResult { selected, warnings }
}

/// The MCQ exam: the official cover sheet filled from `cover`, with the selected question tables
/// (each file's "#DESC#" block first) as its content.
pub fn compose_document(
    output_path: &str,
    selected: &[ExamQuestion],
    descriptions: &[DescriptionBlock],
    composer: &DocxComposer,
    cover: &CoverInfo,
) -> Result<(), String> {
    let composed: Vec<ComposedQuestion> = selected
        .iter()
        .map(|q| ComposedQuestion {
            uid: q.uid.clone(),
            source_file: q.source_file.clone(),
            raw_xml: q.raw_xml.clone(),
            images: q.images.clone(),
        })
        .collect();

    let mut registry = MediaRegistry::new();
    let content = table_exam_body(&mut registry, &composed, descriptions, |n, _uid| format!("Câu {n}:"));
    write_cover_sheet_docx(output_path, cover, &content, composer, &registry)
}

pub fn find_detail_files_as_strings(folder: &str) -> Vec<String> {
    super::file_discovery::find_detail_files(folder)
        .into_iter()
        .filter(|p| !is_lock_file(p))
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}
