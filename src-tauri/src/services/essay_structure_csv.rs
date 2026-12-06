use std::fs;

use super::csv_util::{escape_field, parse_csv_line};
use super::essay_cover_template::CoverInfo;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EssayStructureRow {
    pub uid: String,
    pub file_names: Vec<String>,
}

const HEADER_LINE: &str = "UID,Files,Subject,ClassInfo,DurationMinutes,MaterialsNote,Approver";
const FILE_SEPARATOR: char = '|';

/// The cover sheet info ({@link CoverInfo}) isn't per-row, but to keep the GV working with a
/// single file we repeat the same values on every row — easy to read/edit in Excel, and only
/// the first row's values are used when importing.
pub fn export(path: &str, rows: &[EssayStructureRow], cover: &CoverInfo) -> Result<(), String> {
    let mut out = String::from(HEADER_LINE);
    out.push('\n');
    for row in rows {
        let files_field = row.file_names.join(&FILE_SEPARATOR.to_string());
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            escape_field(&row.uid),
            escape_field(&files_field),
            escape_field(&cover.subject),
            escape_field(&cover.class_info),
            escape_field(&cover.duration_minutes),
            escape_field(&cover.materials_note),
            escape_field(&cover.approver)
        ));
    }
    fs::write(path, out.as_bytes()).map_err(|e| format!("Không ghi được file: {e}"))
}

pub fn import(path: &str) -> Result<(Vec<EssayStructureRow>, CoverInfo), String> {
    let content = fs::read_to_string(path).map_err(|e| format!("Không đọc được file: {e}"))?;
    let mut result = Vec::new();
    let mut cover: Option<CoverInfo> = None;

    for (i, line) in content.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields = parse_csv_line(line);
        if i == 0 && fields.first().map(|f| f.eq_ignore_ascii_case("UID")).unwrap_or(false) {
            continue;
        }
        if fields.len() < 2 {
            continue;
        }
        let file_names = fields[1]
            .split(FILE_SEPARATOR)
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty())
            .collect();
        result.push(EssayStructureRow { uid: fields[0].clone(), file_names });

        if cover.is_none() && fields.len() >= 7 {
            cover = Some(CoverInfo {
                subject: fields[2].clone(),
                class_info: fields[3].clone(),
                duration_minutes: fields[4].clone(),
                materials_note: fields[5].clone(),
                approver: fields[6].clone(),
            });
        }
    }

    Ok((result, cover.unwrap_or_default()))
}
