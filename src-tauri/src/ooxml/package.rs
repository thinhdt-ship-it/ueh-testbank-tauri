use std::collections::HashMap;
use std::fs::File;
use std::io::Read;

use zip::ZipArchive;

#[derive(Clone)]
pub struct MediaPart {
    pub content_type: String,
    pub data: Vec<u8>,
}

/// A `.docx` opened into memory: the raw `document.xml`/`styles.xml` text (so callers can
/// byte-slice arbitrary fragments out of them) plus resolved image relationships, keyed by rId.
pub struct DocxPackage {
    pub document_xml: String,
    pub styles_xml: Option<String>,
    /// rId -> media part (only image relationships are resolved; that is all exam content needs).
    pub image_rels: HashMap<String, MediaPart>,
}

impl DocxPackage {
    pub fn open(path: &str) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Không mở được file '{path}': {e}"))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| format!("File '{path}' không phải định dạng .docx hợp lệ: {e}"))?;

        let document_xml = read_entry_text(&mut archive, "word/document.xml")
            .ok_or_else(|| format!("File '{path}' thiếu word/document.xml."))?;
        let styles_xml = read_entry_text(&mut archive, "word/styles.xml");
        let rels_xml = read_entry_text(&mut archive, "word/_rels/document.xml.rels");

        let mut image_rels = HashMap::new();
        if let Some(rels_xml) = rels_xml {
            let targets = parse_image_relationships(&rels_xml);
            for (rid, target) in targets {
                let full_path = resolve_part_path(&target);
                if let Some(data) = read_entry_bytes(&mut archive, &full_path) {
                    let content_type = guess_image_content_type(&full_path);
                    image_rels.insert(rid, MediaPart { content_type, data });
                }
            }
        }

        Ok(DocxPackage {
            document_xml,
            styles_xml,
            image_rels,
        })
    }
}

fn read_entry_text<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>, name: &str) -> Option<String> {
    read_entry_bytes(archive, name).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn read_entry_bytes<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let mut entry = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// `word/_rels/document.xml.rels` targets are relative to `word/`; resolve `../media/x.png`
/// (rare) and the common `media/x.png` form into a path rooted at the zip entry.
fn resolve_part_path(target: &str) -> String {
    if let Some(rest) = target.strip_prefix("../") {
        rest.to_string()
    } else {
        format!("word/{target}")
    }
}

fn guess_image_content_type(path: &str) -> String {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// Returns (rId, Target) pairs for relationships whose Type ends in "/image".
fn parse_image_relationships(rels_xml: &str) -> Vec<(String, String)> {
    let doc = match roxmltree::Document::parse(rels_xml) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };

    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Relationship")
        .filter_map(|n| {
            let rel_type = n.attribute("Type")?;
            if !rel_type.ends_with("/image") {
                return None;
            }
            let id = n.attribute("Id")?.to_string();
            let target = n.attribute("Target")?.to_string();
            Some((id, target))
        })
        .collect()
}
