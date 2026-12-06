use std::collections::HashMap;

use rand::seq::SliceRandom;
use rand::thread_rng;

use crate::ooxml::{
    cell_text, find_cells, find_rows, find_tables, group_by_source_file, wrap_fragment_as_document, ComposedQuestion,
    DescriptionBlock, DocxComposer, DocxPackage,
};

const DESCRIPTION_MARKER: &str = "#DESC#";

#[derive(Debug, Clone, serde::Deserialize)]
pub struct EssayMapping {
    pub uid: String,
    pub expected_count: i32,
    pub file_paths: Vec<String>,
}

pub struct EssayExtractionResult {
    pub selected: Vec<ComposedQuestion>,
    pub descriptions: Vec<DescriptionBlock>,
    pub warnings: Vec<String>,
    pub composer: DocxComposer,
}

pub fn build_exam(mappings: &[EssayMapping]) -> EssayExtractionResult {
    let mut selected = Vec::new();
    let mut descriptions = Vec::new();
    let mut warnings = Vec::new();
    let mut composer = DocxComposer::new();
    let mut rng = thread_rng();

    for mapping in mappings {
        let mut candidates: Vec<ComposedQuestion> = Vec::new();

        for path in &mapping.file_paths {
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

            composer.collect_styles(&pkg);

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
                let images = extract_images_for_fragment(&raw_xml, &pkg.image_rels);

                if marker
                    .as_deref()
                    .map(|m| m.eq_ignore_ascii_case(DESCRIPTION_MARKER))
                    .unwrap_or(false)
                {
                    descriptions.push(DescriptionBlock { source_file: path.clone(), raw_xml, images });
                    continue;
                }

                candidates.push(ComposedQuestion {
                    uid: mapping.uid.clone(),
                    source_file: path.clone(),
                    raw_xml,
                    images,
                });
            }
        }

        if candidates.is_empty() {
            warnings.push(format!(
                "UID '{}': không tìm thấy câu hỏi nào (table) trong các file đã chọn.",
                mapping.uid
            ));
            continue;
        }

        candidates.shuffle(&mut rng);
        let take = (mapping.expected_count.max(0) as usize).min(candidates.len());
        if take < mapping.expected_count as usize {
            warnings.push(format!(
                "UID '{}': cần {} câu nhưng chỉ có {} câu khả dụng trong file đã chọn.",
                mapping.uid,
                mapping.expected_count,
                candidates.len()
            ));
        }
        selected.extend(candidates.into_iter().take(take));
    }

    EssayExtractionResult { selected, descriptions, warnings, composer }
}

fn extract_images_for_fragment(
    raw_xml: &str,
    image_rels: &HashMap<String, crate::ooxml::MediaPart>,
) -> HashMap<String, crate::ooxml::MediaPart> {
    let mut result = HashMap::new();
    let needle = "r:embed=\"";
    let mut remaining = raw_xml;
    while let Some(pos) = remaining.find(needle) {
        let after = &remaining[pos + needle.len()..];
        let end = after.find('"').unwrap_or(after.len());
        let rid = &after[..end];
        if let Some(media) = image_rels.get(rid) {
            result.insert(rid.to_string(), media.clone());
        }
        remaining = &after[end..];
    }
    result
}

pub fn compose_document(
    output_path: &str,
    extraction: &EssayExtractionResult,
) -> Result<(), String> {
    let bytes = extraction.composer.compose_table_exam(&extraction.selected, &extraction.descriptions, |n, uid| {
        format!("Câu {n} (UID {uid}):")
    })?;
    std::fs::write(output_path, bytes).map_err(|e| format!("Không ghi được file đề thi: {e}"))
}

/// "Paper exam" format: the official exam cover sheet (subject/duration/approver fields filled
/// in from `cover`) followed by the exam content as plain text, grouped by source file so each
/// file's "#DESC#" block precedes that file's own selected questions — mirrors
/// `compose_document`'s grouping, but every table is reduced to the text it actually carries.
pub fn compose_paper_document(
    output_path: &str,
    extraction: &EssayExtractionResult,
    cover: &crate::services::essay_cover_template::CoverInfo,
) -> Result<(), String> {
    let mut lines: Vec<String> = Vec::new();
    let mut index = 1usize;

    for (_file, group) in group_by_source_file(&extraction.selected, &extraction.descriptions) {
        if let Some(descs) = group.descriptions {
            for d in descs {
                lines.extend(description_content_lines(&d.raw_xml));
            }
        }
        for q in group.questions {
            lines.push(format!("Câu {index}:"));
            lines.extend(question_content_lines(&q.raw_xml));
            index += 1;
        }
    }

    crate::services::essay_cover_template::write_cover_sheet_docx(output_path, cover, &lines)
}

fn question_content_lines(raw_xml: &str) -> Vec<String> {
    let wrapped = wrap_fragment_as_document(raw_xml);
    let Ok(doc) = roxmltree::Document::parse(&wrapped) else {
        return vec![String::new()];
    };
    let Some(table) = first_table_child(doc.root_element()) else {
        return vec![String::new()];
    };
    let rows = find_rows(table);
    let Some(first_row) = rows.first() else {
        return vec![String::new()];
    };
    let cells = find_cells(*first_row);
    let Some(content_cell) = cells.get(1) else {
        return vec![String::new()];
    };
    cell_text(*content_cell).split('\n').map(|s| s.to_string()).collect()
}

/// Reads every cell of a "#DESC#" table except the marker cell itself, since we don't assume a
/// fixed layout for shared context/passage content the way question tables have one.
fn description_content_lines(raw_xml: &str) -> Vec<String> {
    let wrapped = wrap_fragment_as_document(raw_xml);
    let Ok(doc) = roxmltree::Document::parse(&wrapped) else {
        return Vec::new();
    };
    let Some(table) = first_table_child(doc.root_element()) else {
        return Vec::new();
    };

    let mut lines = Vec::new();
    for (r, row) in find_rows(table).iter().enumerate() {
        for (c, cell) in find_cells(*row).iter().enumerate() {
            if r == 0 && c == 0 {
                continue;
            }
            let text = cell_text(*cell);
            if !text.trim().is_empty() {
                lines.extend(text.split('\n').map(|s| s.to_string()));
            }
        }
    }
    lines
}

fn first_table_child<'a, 'input>(root: roxmltree::Node<'a, 'input>) -> Option<roxmltree::Node<'a, 'input>> {
    root.children()
        .find(|n| n.is_element() && n.tag_name().name() == "tbl")
}
