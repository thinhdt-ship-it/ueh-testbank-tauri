use rand::seq::SliceRandom;
use rand::thread_rng;

use crate::ooxml::{
    cell_text, find_cells, find_rows, find_tables, group_by_source_file, images_referenced_by, ComposedQuestion,
    DescriptionBlock, DocxComposer, DocxPackage, MediaRegistry,
};
use crate::services::essay_cover_template::{content_paragraph, write_cover_sheet_docx, CoverInfo};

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
/// in from `cover`) followed by the exam content, grouped by source file so each file's "#DESC#"
/// block precedes that file's own selected questions. Only the content cells are kept, but
/// copied whole — text, images, shapes and nested tables — not the surrounding question table.
pub fn compose_paper_document(
    output_path: &str,
    extraction: &EssayExtractionResult,
    cover: &CoverInfo,
) -> Result<(), String> {
    let composer = &extraction.composer;
    let mut registry = MediaRegistry::new();
    let mut content = String::new();
    let mut index = 1usize;

    for (_file, group) in group_by_source_file(&extraction.selected, &extraction.descriptions) {
        if let Some(descs) = group.descriptions {
            for d in descs {
                let blocks = description_content_xml(composer, &d.raw_xml)?;
                content.push_str(&registry.register_and_patch(&blocks, &d.images));
            }
        }
        for q in group.questions {
            content.push_str(&content_paragraph(&format!("Câu {index}:")));
            let blocks = question_content_xml(composer, &q.raw_xml)?;
            content.push_str(&registry.register_and_patch(&blocks, &q.images));
            index += 1;
        }
    }

    write_cover_sheet_docx(output_path, cover, &content, composer, &registry)
}

/// The question's content: row 1, column 2 of its table.
fn question_content_xml(composer: &DocxComposer, raw_xml: &str) -> Result<String, String> {
    let wrapped = composer.wrap_fragment(raw_xml);
    let doc = roxmltree::Document::parse(&wrapped).map_err(|e| format!("Không đọc được nội dung câu hỏi: {e}"))?;
    let Some(table) = first_table_child(doc.root_element()) else {
        return Ok(String::new());
    };
    let rows = find_rows(table);
    let cell = rows.first().and_then(|row| find_cells(*row).get(1).copied());
    Ok(cell.map(|c| cell_blocks(&wrapped, c)).unwrap_or_default())
}

/// Every non-empty cell of a "#DESC#" table except the marker cell itself, since we don't assume
/// a fixed layout for shared context/passage content the way question tables have one.
fn description_content_xml(composer: &DocxComposer, raw_xml: &str) -> Result<String, String> {
    let wrapped = composer.wrap_fragment(raw_xml);
    let doc = roxmltree::Document::parse(&wrapped).map_err(|e| format!("Không đọc được nội dung #DESC#: {e}"))?;
    let Some(table) = first_table_child(doc.root_element()) else {
        return Ok(String::new());
    };

    let mut xml = String::new();
    for (r, row) in find_rows(table).iter().enumerate() {
        for (c, cell) in find_cells(*row).iter().enumerate() {
            if (r, c) != (0, 0) && cell_has_content(*cell) {
                xml.push_str(&cell_blocks(&wrapped, *cell));
            }
        }
    }
    Ok(xml)
}

/// A cell's block-level children (paragraphs, nested tables, content controls) as raw XML from
/// `source`, i.e. everything except its `w:tcPr`.
fn cell_blocks(source: &str, cell: roxmltree::Node) -> String {
    cell.children()
        .filter(|n| n.is_element() && n.tag_name().name() != "tcPr")
        .map(|n| &source[n.range()])
        .collect()
}

fn cell_has_content(cell: roxmltree::Node) -> bool {
    !cell_text(cell).trim().is_empty()
        || cell
            .descendants()
            .any(|n| matches!(n.tag_name().name(), "drawing" | "pict" | "object" | "tbl"))
}

fn first_table_child<'a, 'input>(root: roxmltree::Node<'a, 'input>) -> Option<roxmltree::Node<'a, 'input>> {
    root.children()
        .find(|n| n.is_element() && n.tag_name().name() == "tbl")
}
