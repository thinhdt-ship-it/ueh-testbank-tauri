use std::fs;

use super::csv_util::{escape_field, parse_csv_line};
use super::essay_cover_template::CoverInfo;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExamStructureRow {
    pub uid: String,
    pub easy: i32,
    pub medium: i32,
    pub hard: i32,
}

const HEADER_LINE: &str = "UID,SoCauDe,SoCauTB,SoCauKho,Subject,ClassInfo,DurationMinutes,MaterialsNote,Approver";

/// Exam info is repeated on every row (same layout as the essay mapping CSV); only the first
/// row's values are read back. Old 4-column files still import, with default exam info.
pub fn export(path: &str, rows: &[ExamStructureRow], cover: &CoverInfo) -> Result<(), String> {
    let mut out = String::from(HEADER_LINE);
    out.push('\n');
    for row in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            escape_field(&row.uid),
            row.easy,
            row.medium,
            row.hard,
            escape_field(&cover.subject),
            escape_field(&cover.class_info),
            escape_field(&cover.duration_minutes),
            escape_field(&cover.materials_note),
            escape_field(&cover.approver)
        ));
    }
    fs::write(path, out.as_bytes()).map_err(|e| format!("Không ghi được file: {e}"))
}

pub fn import(path: &str) -> Result<(Vec<ExamStructureRow>, CoverInfo), String> {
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
        if fields.len() < 4 {
            continue;
        }
        result.push(ExamStructureRow {
            uid: fields[0].clone(),
            easy: fields[1].parse().unwrap_or(0),
            medium: fields[2].parse().unwrap_or(0),
            hard: fields[3].parse().unwrap_or(0),
        });

        if cover.is_none() && fields.len() >= 9 {
            cover = Some(CoverInfo {
                subject: fields[4].clone(),
                class_info: fields[5].clone(),
                duration_minutes: fields[6].clone(),
                materials_note: fields[7].clone(),
                approver: fields[8].clone(),
            });
        }
    }

    Ok((result, cover.unwrap_or_default()))
}
