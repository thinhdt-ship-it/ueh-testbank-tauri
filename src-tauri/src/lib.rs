pub mod commands;
pub mod ooxml;
pub mod services;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::pick_folder,
            commands::pick_open_file,
            commands::pick_save_file,
            commands::find_blueprint_file,
            commands::read_blueprint,
            commands::resolve_mcq_columns,
            commands::resolve_essay_columns,
            commands::list_detail_file_names,
            commands::find_single_csv_file,
            commands::normalize_uid,
            commands::compute_bank_counts,
            commands::export_exam_word,
            commands::export_exam_structure_csv,
            commands::import_exam_structure_csv,
            commands::export_essay_structure_csv,
            commands::import_essay_structure_csv,
            commands::essay_build_and_export_word,
            commands::essay_export_paper,
            commands::essay_reset_draw,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
