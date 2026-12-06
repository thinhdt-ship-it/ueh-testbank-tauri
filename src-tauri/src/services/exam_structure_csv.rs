use std::fs;

use super::csv_util::{escape_field, parse_csv_line};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExamStructureRow {
    pub uid: String,
    pub easy: i32,
    pub medium: i32,
    pub hard: i32,
}

const HEADER_LINE: &str = "UID,SoCauDe,SoCauTB,SoCauKho";

pub fn export(path: &str, rows: &[ExamStructureRow]) -> Result<(), String> {
    let mut out = String::from(HEADER_LINE);
    out.push('\n');
    for row in rows {
        out.push_str(&format!(
            "{},{},{},{}\n",
            escape_field(&row.uid),
            row.easy,
            row.medium,
            row.hard
        ));
    }
    fs::write(path, out.as_bytes()).map_err(|e| format!("Không ghi được file: {e}"))
}

pub fn import(path: &str) -> Result<Vec<ExamStructureRow>, String> {
    let content = fs::read_to_string(path).map_err(|e| format!("Không đọc được file: {e}"))?;
    let mut result = Vec::new();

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
    }

    Ok(result)
}
