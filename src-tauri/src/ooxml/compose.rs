use std::collections::HashMap;
use std::io::Write;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::package::{DocxPackage, MediaPart};
use super::xmltree::W_NS;

#[derive(Clone)]
pub struct DescriptionBlock {
    pub source_file: String,
    pub raw_xml: String,
    pub images: HashMap<String, MediaPart>,
}

#[derive(Clone)]
pub struct ComposedQuestion {
    pub uid: String,
    pub source_file: String,
    pub raw_xml: String,
    pub images: HashMap<String, MediaPart>,
}

/// Accumulates styles across every source file scanned for an exam, then writes a brand-new
/// `.docx` whose body is built from raw XML fragments sliced out of those same source files.
#[derive(Default)]
pub struct DocxComposer {
    styles: HashMap<String, String>,
    doc_defaults: Option<String>,
}

impl DocxComposer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn collect_styles(&mut self, pkg: &DocxPackage) {
        let Some(styles_xml) = &pkg.styles_xml else {
            return;
        };
        let Ok(doc) = roxmltree::Document::parse(styles_xml) else {
            return;
        };
        let root = doc.root_element();

        if self.doc_defaults.is_none() {
            if let Some(dd) = root
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "docDefaults" && n.tag_name().namespace() == Some(W_NS))
            {
                self.doc_defaults = Some(styles_xml[dd.range()].to_string());
            }
        }

        for style in root
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "style" && n.tag_name().namespace() == Some(W_NS))
        {
            if let Some(id) = style.attribute((W_NS, "styleId")) {
                self.styles
                    .entry(id.to_string())
                    .or_insert_with(|| styles_xml[style.range()].to_string());
            }
        }
    }

    /// Composes a full-format exam: each selected question/description is rendered as its
    /// original `<w:tbl>`, grouped by source file so every file's "#DESC#" block (if any)
    /// precedes that file's own selected questions.
    pub fn compose_table_exam(
        &self,
        questions: &[ComposedQuestion],
        descriptions: &[DescriptionBlock],
        heading: impl Fn(usize, &str) -> String,
    ) -> Result<Vec<u8>, String> {
        let mut registry = MediaRegistry::new();
        let mut body = String::new();
        let mut index = 1usize;

        for (_file, group) in group_by_source_file(questions, descriptions) {
            if let Some(descs) = group.descriptions {
                for d in descs {
                    body.push_str(&registry.register_and_patch(&d.raw_xml, &d.images));
                    body.push_str(EMPTY_PARAGRAPH);
                }
            }
            for q in group.questions {
                body.push_str(&paragraph_text(&heading(index, &q.uid)));
                body.push_str(&registry.register_and_patch(&q.raw_xml, &q.images));
                body.push_str(EMPTY_PARAGRAPH);
                index += 1;
            }
        }

        self.write_docx(&body, &registry)
    }

    /// Composes the "paper exam" format from an already-ordered, already-grouped sequence of
    /// plain-text lines: no tables, images or styles — exactly the lines the caller provides.
    pub fn write_plain_text_docx(&self, paragraphs: &[String]) -> Result<Vec<u8>, String> {
        let mut body = String::new();
        for p in paragraphs {
            body.push_str(&paragraph_text(p));
        }
        self.write_docx(&body, &MediaRegistry::new())
    }

    /// Wraps a caller-built body fragment (arbitrary paragraphs/tables XML, e.g. a fixed cover
    /// sheet template) into a complete, standalone `.docx`.
    pub fn write_raw_body_docx(&self, body_fragment: &str) -> Result<Vec<u8>, String> {
        self.write_docx(body_fragment, &MediaRegistry::new())
    }

    fn write_docx(&self, body_fragments: &str, registry: &MediaRegistry) -> Result<Vec<u8>, String> {
        let document_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {DOC_NAMESPACES}>
<w:body>
{body_fragments}
<w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>
</w:body>
</w:document>"#
        );

        let styles_xml = self.build_styles_xml();

        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
"#,
        );
        for (rid, filename, _) in &registry.items {
            rels.push_str(&format!(
                r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{filename}"/>
"#
            ));
        }
        rels.push_str("</Relationships>");

        let mut extensions: Vec<&str> = registry.items.iter().map(|(_, f, _)| ext_of(f)).collect();
        extensions.sort_unstable();
        extensions.dedup();
        let mut image_defaults = String::new();
        for ext in extensions {
            let ct = content_type_for_ext(ext);
            image_defaults.push_str(&format!(r#"<Default Extension="{ext}" ContentType="{ct}"/>"#));
        }

        let content_types = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
{image_defaults}
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#
        );

        const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

        let mut buf = Vec::new();
        {
            let cursor = std::io::Cursor::new(&mut buf);
            let mut zip = ZipWriter::new(cursor);
            let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

            write_entry(&mut zip, "[Content_Types].xml", content_types.as_bytes(), opts)?;
            write_entry(&mut zip, "_rels/.rels", ROOT_RELS.as_bytes(), opts)?;
            write_entry(&mut zip, "word/document.xml", document_xml.as_bytes(), opts)?;
            write_entry(&mut zip, "word/styles.xml", styles_xml.as_bytes(), opts)?;
            write_entry(&mut zip, "word/_rels/document.xml.rels", rels.as_bytes(), opts)?;
            for (_, filename, media) in &registry.items {
                write_entry(&mut zip, &format!("word/media/{filename}"), &media.data, opts)?;
            }

            zip.finish().map_err(|e| format!("Không ghi được file docx: {e}"))?;
        }

        Ok(buf)
    }

    fn build_styles_xml(&self) -> String {
        let mut s = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" mc:Ignorable="w14" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
"#,
        );
        if let Some(dd) = &self.doc_defaults {
            s.push_str(dd);
        }
        for style in self.styles.values() {
            s.push_str(style);
        }
        s.push_str("</w:styles>");
        s
    }
}

const EMPTY_PARAGRAPH: &str = "<w:p/>";

/// A raw XML fragment sliced out of a document (e.g. one `<w:tbl>`) loses the namespace
/// declarations that lived on its ancestor `<w:document>` root. Re-wrap it so the fragment can
/// be parsed standalone (used when we need to re-read a previously-cloned table's text).
pub fn wrap_fragment_as_document(raw_xml: &str) -> String {
    format!(r#"<root {DOC_NAMESPACES}>{raw_xml}</root>"#)
}

const DOC_NAMESPACES: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" xmlns:w16se="http://schemas.microsoft.com/office/word/2015/wordml/symex" xmlns:w16cid="http://schemas.microsoft.com/office/word/2016/wordml/cid" xmlns:w16="http://schemas.microsoft.com/office/word/2018/wordml" xmlns:wp14="http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="w14 w15 w16se w16cid w16 wp14""#;

fn write_entry<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    data: &[u8],
    opts: SimpleFileOptions,
) -> Result<(), String> {
    zip.start_file(name, opts)
        .map_err(|e| format!("Không tạo được mục '{name}' trong file docx: {e}"))?;
    zip.write_all(data)
        .map_err(|e| format!("Không ghi được nội dung '{name}': {e}"))
}

pub fn paragraph_text(text: &str) -> String {
    format!(
        r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        xml_escape(text)
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

struct MediaRegistry {
    next_id: u32,
    items: Vec<(String, String, MediaPart)>,
}

impl MediaRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }

    /// Finds every `r:embed="rIdX"` inside `raw_xml`, and for each one found in `images`,
    /// registers a new unique media part and rewrites the attribute to point at it.
    fn register_and_patch(&mut self, raw_xml: &str, images: &HashMap<String, MediaPart>) -> String {
        if images.is_empty() {
            return raw_xml.to_string();
        }

        let mut result = String::with_capacity(raw_xml.len());
        let mut remaining = raw_xml;
        let needle = "r:embed=\"";
        let mut local_map: HashMap<String, String> = HashMap::new();

        loop {
            match remaining.find(needle) {
                None => {
                    result.push_str(remaining);
                    break;
                }
                Some(pos) => {
                    let (before, after_needle_start) = remaining.split_at(pos + needle.len());
                    result.push_str(before);

                    let end = after_needle_start.find('"').unwrap_or(after_needle_start.len());
                    let old_rid = &after_needle_start[..end];

                    let new_rid = match images.get(old_rid) {
                        Some(media) => local_map
                            .entry(old_rid.to_string())
                            .or_insert_with(|| {
                                let ext = ext_for_content_type(&media.content_type);
                                let filename = format!("image{}.{}", self.next_id, ext);
                                let rid = format!("rIdImg{}", self.next_id);
                                self.next_id += 1;
                                self.items.push((rid.clone(), filename, media.clone()));
                                rid
                            })
                            .clone(),
                        None => old_rid.to_string(),
                    };

                    result.push_str(&new_rid);
                    remaining = &after_needle_start[end..];
                }
            }
        }

        result
    }
}

fn ext_for_content_type(ct: &str) -> &'static str {
    match ct {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/tiff" => "tif",
        "image/x-emf" => "emf",
        "image/x-wmf" => "wmf",
        "image/svg+xml" => "svg",
        _ => "bin",
    }
}

fn ext_of(filename: &str) -> &str {
    filename.rsplit('.').next().unwrap_or("bin")
}

fn content_type_for_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" => "image/tiff",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

pub struct FileGroup<'a> {
    pub descriptions: Option<Vec<&'a DescriptionBlock>>,
    pub questions: Vec<&'a ComposedQuestion>,
}

/// Groups `questions` by source file (preserving first-occurrence order, exactly like
/// `selectedQuestions.GroupBy(q => q.SourceFile)` in the C# version) and pairs each group
/// with that file's description blocks, if any.
pub fn group_by_source_file<'a>(
    questions: &'a [ComposedQuestion],
    descriptions: &'a [DescriptionBlock],
) -> Vec<(String, FileGroup<'a>)> {
    let mut desc_by_file: HashMap<String, Vec<&DescriptionBlock>> = HashMap::new();
    for d in descriptions {
        desc_by_file.entry(d.source_file.clone()).or_default().push(d);
    }

    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&ComposedQuestion>> = HashMap::new();
    for q in questions.iter() {
        if !groups.contains_key(&q.source_file) {
            order.push(q.source_file.clone());
        }
        groups.entry(q.source_file.clone()).or_default().push(q);
    }

    order
        .into_iter()
        .map(move |file| {
            let questions = groups.remove(&file).unwrap_or_default();
            let descriptions = desc_by_file.remove(&file);
            (file, FileGroup { descriptions, questions })
        })
        .collect()
}
