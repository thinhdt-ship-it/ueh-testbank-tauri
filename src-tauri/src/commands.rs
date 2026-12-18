use std::collections::HashMap;
use std::sync::Mutex;

use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::services::blueprint::{self, BlueprintGrid, EssayColumnIndices, McqColumnIndices};
use crate::services::essay_composer::{self, EssayExtractionResult, EssayMapping};
use crate::services::essay_cover_template::CoverInfo;
use crate::services::essay_structure_csv::{self, EssayStructureRow};
use crate::services::exam_composer::{self, ExamRowRequest};
use crate::services::exam_structure_csv::{self, ExamStructureRow};
use crate::services::file_discovery;
use crate::services::text_util::normalize;

#[derive(Default)]
pub struct AppState {
    pub essay_last_extraction: Mutex<Option<EssayExtractionResult>>,
}

#[derive(serde::Serialize)]
pub struct ExportSummary {
    pub count: usize,
    pub warnings: Vec<String>,
}

#[derive(serde::Serialize)]
pub struct BankCount {
    pub easy: i32,
    pub medium: i32,
    pub hard: i32,
}

#[derive(serde::Deserialize)]
pub struct EssayMappingInput {
    pub uid: String,
    pub expected_count: i32,
    pub file_names: Vec<String>,
}

fn join(folder: &str, filename: &str) -> String {
    std::path::Path::new(folder)
        .join(filename)
        .to_string_lossy()
        .into_owned()
}

#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[tauri::command]
pub async fn pick_open_file(app: tauri::AppHandle, extension: String) -> Option<String> {
    app.dialog()
        .file()
        .add_filter(&extension, &[extension.as_str()])
        .blocking_pick_file()
        .map(|p| p.to_string())
}

#[tauri::command]
pub async fn pick_save_file(app: tauri::AppHandle, default_name: String, extension: String) -> Option<String> {
    app.dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter(&extension, &[extension.as_str()])
        .blocking_save_file()
        .map(|p| p.to_string())
}

#[tauri::command]
pub fn find_blueprint_file(folder: String) -> Option<String> {
    file_discovery::find_blueprint_file(&folder).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn read_blueprint(folder: String) -> Result<BlueprintGrid, String> {
    let path = file_discovery::find_blueprint_file(&folder)
        .ok_or_else(|| "Không tìm thấy file Blueprint.docx trong thư mục đã chọn.".to_string())?;
    blueprint::read_blueprint_grid(path.to_str().unwrap_or_default())
}

#[tauri::command]
pub fn resolve_mcq_columns(headers: Vec<String>) -> McqColumnIndices {
    blueprint::resolve_mcq_columns(&headers)
}

#[tauri::command]
pub fn resolve_essay_columns(headers: Vec<String>) -> EssayColumnIndices {
    blueprint::resolve_essay_columns(&headers)
}

#[tauri::command]
pub fn list_detail_file_names(folder: String) -> Vec<String> {
    file_discovery::find_detail_files(&folder)
        .into_iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect()
}

#[tauri::command]
pub fn find_single_csv_file(folder: String) -> Option<String> {
    let entries: Vec<_> = std::fs::read_dir(&folder)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("csv")).unwrap_or(false)
        })
        .collect();

    if entries.len() == 1 {
        Some(entries[0].to_string_lossy().into_owned())
    } else {
        None
    }
}

#[tauri::command]
pub fn normalize_uid(uid: String) -> String {
    normalize(&uid).to_uppercase()
}

/// Scans every detail file once and returns, per normalized UID, how many Easy/Medium/Hard
/// questions exist for it — the frontend looks these up per blueprint row for the "ngân hàng"
/// columns and the readiness status.
#[tauri::command]
pub fn compute_bank_counts(folder: String) -> Result<HashMap<String, BankCount>, String> {
    let files = exam_composer::find_detail_files_as_strings(&folder);
    let extraction = exam_composer::extract_questions(&files);

    let mut counts: HashMap<String, (i32, i32, i32)> = HashMap::new();
    for q in &extraction.questions {
        let key = normalize(&q.uid).to_uppercase();
        let entry = counts.entry(key).or_default();
        match q.difficulty {
            crate::services::difficulty::Difficulty::Easy => entry.0 += 1,
            crate::services::difficulty::Difficulty::Medium => entry.1 += 1,
            crate::services::difficulty::Difficulty::Hard => entry.2 += 1,
        }
    }

    Ok(counts
        .into_iter()
        .map(|(k, (e, m, h))| (k, BankCount { easy: e, medium: m, hard: h }))
        .collect())
}

#[tauri::command]
pub fn export_exam_word(
    folder: String,
    requests: Vec<ExamRowRequest>,
    output_path: String,
    cover: CoverInfo,
) -> Result<ExportSummary, String> {
    let files = exam_composer::find_detail_files_as_strings(&folder);
    let extraction = exam_composer::extract_questions(&files);
    let selection = exam_composer::select_questions(&extraction.questions, &requests);

    if selection.selected.is_empty() {
        return Err("Không chọn được câu hỏi nào phù hợp để xuất đề thi.".to_string());
    }

    exam_composer::compose_document(
        &output_path,
        &selection.selected,
        &extraction.descriptions,
        &extraction.composer,
        &cover,
    )?;

    let mut warnings = extraction.warnings;
    warnings.extend(selection.warnings);
    Ok(ExportSummary { count: selection.selected.len(), warnings })
}

#[tauri::command]
pub fn export_exam_structure_csv(path: String, rows: Vec<ExamStructureRow>, cover: CoverInfo) -> Result<(), String> {
    exam_structure_csv::export(&path, &rows, &cover)
}

#[derive(serde::Serialize)]
pub struct ExamStructureImport {
    pub rows: Vec<ExamStructureRow>,
    pub cover: CoverInfo,
}

#[tauri::command]
pub fn import_exam_structure_csv(path: String) -> Result<ExamStructureImport, String> {
    let (rows, cover) = exam_structure_csv::import(&path)?;
    Ok(ExamStructureImport { rows, cover })
}

#[derive(serde::Serialize)]
pub struct EssayStructureImport {
    pub rows: Vec<EssayStructureRow>,
    pub cover: CoverInfo,
}

#[tauri::command]
pub fn export_essay_structure_csv(path: String, rows: Vec<EssayStructureRow>, cover: CoverInfo) -> Result<(), String> {
    essay_structure_csv::export(&path, &rows, &cover)
}

#[tauri::command]
pub fn import_essay_structure_csv(path: String) -> Result<EssayStructureImport, String> {
    let (rows, cover) = essay_structure_csv::import(&path)?;
    Ok(EssayStructureImport { rows, cover })
}

/// First call after choosing a folder (or after Reset) performs a fresh random draw and caches
/// it; a second call before Reset reuses the cached draw so repeated exports don't re-randomize.
#[tauri::command]
pub fn essay_build_and_export_word(
    state: State<AppState>,
    folder: String,
    mappings: Vec<EssayMappingInput>,
    output_path: String,
) -> Result<ExportSummary, String> {
    let mut cached = state.essay_last_extraction.lock().map_err(|_| "Lỗi khóa trạng thái nội bộ.".to_string())?;

    if cached.is_none() {
        let built_mappings: Vec<EssayMapping> = mappings
            .into_iter()
            .map(|m| EssayMapping {
                uid: m.uid,
                expected_count: m.expected_count,
                file_paths: m.file_names.iter().map(|f| join(&folder, f)).collect(),
            })
            .collect();

        if built_mappings.is_empty() {
            return Err("Chưa ánh xạ file nào cho các dòng cần biên soạn.".to_string());
        }

        let extraction = essay_composer::build_exam(&built_mappings);
        if extraction.selected.is_empty() {
            return Err("Không chọn được câu hỏi nào phù hợp để xuất đề thi tự luận.".to_string());
        }
        *cached = Some(extraction);
    }

    let extraction = cached.as_ref().unwrap();
    essay_composer::compose_document(&output_path, extraction)?;

    Ok(ExportSummary {
        count: extraction.selected.len(),
        warnings: extraction.warnings.clone(),
    })
}

#[tauri::command]
pub fn essay_export_paper(state: State<AppState>, output_path: String, cover: CoverInfo) -> Result<ExportSummary, String> {
    let cached = state.essay_last_extraction.lock().map_err(|_| "Lỗi khóa trạng thái nội bộ.".to_string())?;
    let extraction = cached.as_ref().ok_or_else(|| {
        "Phải xuất đề thi tự luận (Word) trước khi xuất đề thi giấy. Đề thi giấy sẽ lấy đúng bộ câu hỏi đã xuất.".to_string()
    })?;

    essay_composer::compose_paper_document(&output_path, extraction, &cover)?;

    Ok(ExportSummary {
        count: extraction.selected.len(),
        warnings: extraction.warnings.clone(),
    })
}

#[tauri::command]
pub fn essay_reset_draw(state: State<AppState>) -> Result<(), String> {
    let mut cached = state.essay_last_extraction.lock().map_err(|_| "Lỗi khóa trạng thái nội bộ.".to_string())?;
    *cached = None;
    Ok(())
}

