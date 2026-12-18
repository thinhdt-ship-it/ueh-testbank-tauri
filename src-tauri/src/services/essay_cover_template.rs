use crate::ooxml::{DocxComposer, MediaRegistry};

/// Values for the "{...}" fields on the official UEH exam cover sheet. Every field here was
/// shown highlighted in the source template, meaning the lecturer (GV) fills it in before
/// export; everything else on the page (headings, student-info blanks, "Hết", labels) is fixed.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CoverInfo {
    pub subject: String,
    pub class_info: String,
    pub duration_minutes: String,
    pub materials_note: String,
    pub approver: String,
}

impl Default for CoverInfo {
    fn default() -> Self {
        Self {
            subject: String::new(),
            class_info: "Hệ/Khóa:………………….., Mã lớp HP:………………….".to_string(),
            duration_minutes: "90".to_string(),
            materials_note: "SINH VIÊN ĐƯỢC SỬ DỤNG TÀI LIỆU".to_string(),
            approver: String::new(),
        }
    }
}

/// `content_xml` is body-level OOXML (paragraphs, tables, drawings) placed between the student
/// info lines and "Hết"; `composer`/`registry` must be the ones its fragments came through, so
/// their styles, namespaces and images are carried into the output.
pub fn write_cover_sheet_docx(
    output_path: &str,
    info: &CoverInfo,
    content_xml: &str,
    composer: &DocxComposer,
    registry: &MediaRegistry,
) -> Result<(), String> {
    let body = build_body(info, content_xml);
    let bytes = composer.write_raw_body_docx(&body, registry)?;
    std::fs::write(output_path, bytes).map_err(|e| format!("Không ghi được file: {e}"))
}

/// A plain body-text paragraph in the cover sheet's own formatting (e.g. "Câu 1:").
pub fn content_paragraph(text: &str) -> String {
    left(&[run(text, false, false, false, BODY_SZ)])
}

// Font sizes are in half-points (OOXML's w:sz unit), so 24 = 12pt.
const HEADER_SZ: &str = "26"; // 13pt — "BỘ GIÁO DỤC...", "KỲ THI..."
const TITLE_SZ: &str = "24"; // 12pt — Đề thi môn / Hệ-Khóa / Thời gian / Ghi chú
const STUDENT_SZ: &str = "20"; // 10pt — kept small so the dotted blanks fit on one line
const BODY_SZ: &str = "24"; // 12pt — exam content, "Hết", "DUYỆT ĐỀ THI"

/// Single-spaced, with a small gap after each paragraph instead of Word's default spacing —
/// this is what keeps the cover sheet compact instead of spread across extra vertical space.
const TIGHT_SPACING: &str = r#"<w:spacing w:before="0" w:after="40" w:line="240" w:lineRule="auto"/>"#;

fn build_body(info: &CoverInfo, content_xml: &str) -> String {
    let mut s = String::new();

    s.push_str(&header_table());
    s.push_str(EMPTY_P);

    s.push_str(&centered_mixed("Đề thi môn: ", &info.subject));
    s.push_str(&centered(&[run(&info.class_info, true, false, false, TITLE_SZ)]));
    s.push_str(&centered_duration(&info.duration_minutes));
    s.push_str(&centered(&[run(&info.materials_note.to_uppercase(), true, false, false, TITLE_SZ)]));

    s.push_str(&left(&[run(
        "Họ và tên thí sinh:........................................... Số báo danh/Stt: ....................",
        false,
        true,
        false,
        STUDENT_SZ,
    )]));
    s.push_str(&left(&[run(
        "Lớp:..............................................................................................",
        false,
        true,
        false,
        STUDENT_SZ,
    )]));
    s.push_str(EMPTY_P);

    s.push_str(content_xml);

    s.push_str(EMPTY_P);
    s.push_str(&centered(&[run("--- Hết ----", false, false, false, BODY_SZ)]));
    s.push_str(EMPTY_P);
    s.push_str(&right(&[run("DUYỆT ĐỀ THI", true, false, false, BODY_SZ)]));
    s.push_str(EMPTY_P);
    s.push_str(&right(&[run(&info.approver, true, false, false, BODY_SZ)]));

    s
}

// Explicit tight spacing: the output carries the source files' paragraph defaults, which would
// otherwise make every blank line on the cover sheet taller.
const EMPTY_P: &str = r#"<w:p><w:pPr><w:spacing w:before="0" w:after="40" w:line="240" w:lineRule="auto"/></w:pPr></w:p>"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn header_table() -> String {
    format!(
        r#"<w:tbl>
<w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>
<w:top w:val="nil"/><w:left w:val="nil"/><w:bottom w:val="nil"/><w:right w:val="nil"/>
<w:insideH w:val="nil"/><w:insideV w:val="nil"/>
</w:tblBorders></w:tblPr>
<w:tblGrid><w:gridCol w:w="4800"/><w:gridCol w:w="4800"/></w:tblGrid>
<w:tr>
<w:tc><w:tcPr><w:tcW w:w="4800" w:type="dxa"/></w:tcPr>
{left_p1}{left_p2}{left_p3}
</w:tc>
<w:tc><w:tcPr><w:tcW w:w="4800" w:type="dxa"/></w:tcPr>
{right_p1}{right_p2}
</w:tc>
</w:tr>
</w:tbl>"#,
        left_p1 = centered(&[run("BỘ GIÁO DỤC VÀ ĐÀO TẠO", true, false, false, HEADER_SZ)]),
        left_p2 = centered(&[run("ĐẠI HỌC KINH TẾ", true, false, false, HEADER_SZ)]),
        left_p3 = centered_bottom_border(&[run("THÀNH PHỐ HỒ CHÍ MINH", true, false, false, HEADER_SZ)]),
        right_p1 = centered(&[run("KỲ THI", true, false, false, HEADER_SZ)]),
        right_p2 = centered(&[run("KẾT THÚC HỌC PHẦN", true, false, true, HEADER_SZ)]),
    )
}

/// One `<w:r>` run with the given formatting; `size` is in half-points (OOXML `w:sz`).
fn run(text: &str, bold: bool, italic: bool, underline: bool, size: &str) -> String {
    // CT_RPr requires a fixed child order: b, i, ..., sz, szCs, ..., u, ...
    let b = if bold { "<w:b/>" } else { "" };
    let i = if italic { "<w:i/>" } else { "" };
    let u = if underline { r#"<w:u w:val="single"/>"# } else { "" };
    format!(
        r#"<w:r><w:rPr>{b}{i}<w:sz w:val="{size}"/><w:szCs w:val="{size}"/>{u}</w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
        esc(text)
    )
}

fn centered(runs: &[String]) -> String {
    format!(
        r#"<w:p><w:pPr>{TIGHT_SPACING}<w:jc w:val="center"/></w:pPr>{}</w:p>"#,
        runs.concat()
    )
}

fn centered_bottom_border(runs: &[String]) -> String {
    // CT_PPr requires pBdr before spacing before jc.
    format!(
        r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr>{TIGHT_SPACING}<w:jc w:val="center"/></w:pPr>{}</w:p>"#,
        runs.concat()
    )
}

fn left(runs: &[String]) -> String {
    format!(r#"<w:p><w:pPr>{TIGHT_SPACING}</w:pPr>{}</w:p>"#, runs.concat())
}

fn right(runs: &[String]) -> String {
    format!(
        r#"<w:p><w:pPr>{TIGHT_SPACING}<w:jc w:val="right"/></w:pPr>{}</w:p>"#,
        runs.concat()
    )
}

/// "Đề thi môn: " (bold label) followed by the subject value (also bold, per the template).
fn centered_mixed(label: &str, value: &str) -> String {
    centered(&[run(label, true, false, false, TITLE_SZ), run(value, true, false, false, TITLE_SZ)])
}

fn centered_duration(minutes: &str) -> String {
    centered(&[
        run(&format!("Thời gian làm bài: {minutes} phút "), true, false, false, TITLE_SZ),
        run("(không kể thời gian phát đề)", false, true, false, TITLE_SZ),
    ])
}
