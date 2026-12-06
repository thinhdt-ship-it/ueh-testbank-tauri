use std::fs;
use std::path::{Path, PathBuf};

const BLUEPRINT_FILE_NAME: &str = "blueprint.docx";

/// Word/Office creates a hidden "~$name.docx" lock file alongside any document open for editing.
pub fn is_lock_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with("~$"))
        .unwrap_or(false)
}

pub fn find_blueprint_file(folder: &str) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            !is_lock_file(p)
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case(BLUEPRINT_FILE_NAME))
                    .unwrap_or(false)
        })
}

pub fn find_detail_files(folder: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            if is_lock_file(p) {
                return false;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_word_doc = ext == "doc" || ext == "docx";
            let is_blueprint = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(BLUEPRINT_FILE_NAME))
                .unwrap_or(false);
            is_word_doc && !is_blueprint
        })
        .collect()
}
