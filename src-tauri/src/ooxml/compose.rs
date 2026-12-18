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
    /// (prefix, uri) declared on source `<w:document>` roots beyond `DEFAULT_NAMESPACES` — cloned
    /// fragments (shapes, charts, ink…) use them, and an undeclared prefix makes the output unreadable.
    extra_namespaces: Vec<(String, String)>,
    extra_ignorable: Vec<String>,
}

impl DocxComposer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Gathers everything a fragment cloned from `pkg` may depend on: styles and root namespaces.
    pub fn collect(&mut self, pkg: &DocxPackage) {
        self.collect_namespaces(pkg);
        self.collect_styles(pkg);
    }

    fn collect_namespaces(&mut self, pkg: &DocxPackage) {
        let Ok(doc) = roxmltree::Document::parse(&pkg.document_xml) else {
            return;
        };
        let root = doc.root_element();
        for ns in root.namespaces() {
            let Some(prefix) = ns.name() else { continue };
            let known = DEFAULT_NAMESPACES.iter().any(|(p, _)| *p == prefix)
                || self.extra_namespaces.iter().any(|(p, _)| p == prefix);
            if !known {
                self.extra_namespaces.push((prefix.to_string(), ns.uri().to_string()));
            }
        }
        if let Some(ignorable) = root.attribute((MC_NS, "Ignorable")) {
            for prefix in ignorable.split_whitespace() {
                if !DEFAULT_IGNORABLE.contains(&prefix) && !self.extra_ignorable.iter().any(|p| p == prefix) {
                    self.extra_ignorable.push(prefix.to_string());
                }
            }
        }
    }

    fn root_namespace_attrs(&self) -> String {
        let mut attrs = String::new();
        let declared = DEFAULT_NAMESPACES
            .iter()
            .map(|(p, u)| (*p, *u))
            .chain(self.extra_namespaces.iter().map(|(p, u)| (p.as_str(), u.as_str())));
        for (prefix, uri) in declared {
            attrs.push_str(&format!(r#" xmlns:{prefix}="{}""#, xml_escape_attr(uri)));
        }
        let is_declared = |p: &str| {
            DEFAULT_NAMESPACES.iter().any(|(d, _)| *d == p) || self.extra_namespaces.iter().any(|(d, _)| d == p)
        };
        let ignorable: Vec<&str> = DEFAULT_IGNORABLE
            .iter()
            .copied()
            .chain(self.extra_ignorable.iter().map(String::as_str))
            .filter(|p| is_declared(p))
            .collect();
        attrs.push_str(&format!(r#" mc:Ignorable="{}""#, ignorable.join(" ")));
        attrs
    }

    /// Like `wrap_fragment_as_document`, but also declares every namespace collected from the
    /// source files, so fragments using less common prefixes still parse.
    pub fn wrap_fragment(&self, raw_xml: &str) -> String {
        format!("<root{}>{raw_xml}</root>", self.root_namespace_attrs())
    }

    fn collect_styles(&mut self, pkg: &DocxPackage) {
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
        let body = table_exam_body(&mut registry, questions, descriptions, heading);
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
    /// sheet template) into a complete, standalone `.docx`; `registry` holds the images that
    /// fragments patched through it refer to.
    pub fn write_raw_body_docx(&self, body_fragment: &str, registry: &MediaRegistry) -> Result<Vec<u8>, String> {
        self.write_docx(body_fragment, registry)
    }

    fn write_docx(&self, body_fragments: &str, registry: &MediaRegistry) -> Result<Vec<u8>, String> {
        let namespaces = self.root_namespace_attrs();
        let document_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document{namespaces}>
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

/// Body XML for the full-format exam: each question/description as its original `<w:tbl>`,
/// with images registered in `registry`.
pub fn table_exam_body(
    registry: &mut MediaRegistry,
    questions: &[ComposedQuestion],
    descriptions: &[DescriptionBlock],
    heading: impl Fn(usize, &str) -> String,
) -> String {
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
    body
}

/// A raw XML fragment sliced out of a document (e.g. one `<w:tbl>`) loses the namespace
/// declarations that lived on its ancestor `<w:document>` root. Re-wrap it so the fragment can
/// be parsed standalone (used when we need to re-read a previously-cloned table's text).
pub fn wrap_fragment_as_document(raw_xml: &str) -> String {
    DocxComposer::new().wrap_fragment(raw_xml)
}

const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// Always declared on the output root: the set modern Word writes, including the drawing-canvas,
/// shape, group and ink prefixes used by diagrams drawn directly in Word.
const DEFAULT_NAMESPACES: &[(&str, &str)] = &[
    ("w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
    ("w10", "urn:schemas-microsoft-com:office:word"),
    ("w14", "http://schemas.microsoft.com/office/word/2010/wordml"),
    ("w15", "http://schemas.microsoft.com/office/word/2012/wordml"),
    ("w16se", "http://schemas.microsoft.com/office/word/2015/wordml/symex"),
    ("w16cid", "http://schemas.microsoft.com/office/word/2016/wordml/cid"),
    ("w16", "http://schemas.microsoft.com/office/word/2018/wordml"),
    ("w16cex", "http://schemas.microsoft.com/office/word/2018/wordml/cex"),
    ("wp14", "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing"),
    ("wp", "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"),
    ("wpc", "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas"),
    ("wpg", "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"),
    ("wpi", "http://schemas.microsoft.com/office/word/2010/wordprocessingInk"),
    ("wps", "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"),
    ("wne", "http://schemas.microsoft.com/office/word/2006/wordml"),
    ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("m", "http://schemas.openxmlformats.org/officeDocument/2006/math"),
    ("v", "urn:schemas-microsoft-com:vml"),
    ("o", "urn:schemas-microsoft-com:office:office"),
    ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    ("pic", "http://schemas.openxmlformats.org/drawingml/2006/picture"),
    ("mc", MC_NS),
];

const DEFAULT_IGNORABLE: &[&str] = &["w14", "w15", "w16se", "w16cid", "w16", "w16cex", "wp14"];

fn xml_escape_attr(s: &str) -> String {
    xml_escape(s).replace('"', "&quot;")
}

/// Rewrites every relationship reference (`r:embed="…"` for DrawingML, `r:id="…"` for VML
/// image data) in `raw_xml`; `map` returns the replacement id, or `None` to keep it unchanged.
fn rewrite_rel_refs(raw_xml: &str, mut map: impl FnMut(&str) -> Option<String>) -> String {
    const NEEDLES: [&str; 2] = ["r:embed=\"", "r:id=\""];
    let mut result = String::with_capacity(raw_xml.len());
    let mut rest = raw_xml;
    loop {
        let next = NEEDLES
            .iter()
            .filter_map(|n| find_attr(rest, n).map(|pos| (pos, n.len())))
            .min_by_key(|(pos, _)| *pos);
        let Some((pos, needle_len)) = next else {
            result.push_str(rest);
            return result;
        };
        let value_start = pos + needle_len;
        result.push_str(&rest[..value_start]);
        let after = &rest[value_start..];
        let end = after.find('"').unwrap_or(after.len());
        let old = &after[..end];
        result.push_str(&map(old).unwrap_or_else(|| old.to_string()));
        rest = &after[end..];
    }
}

/// Finds `needle` only where it starts a whole attribute name (preceded by whitespace).
fn find_attr(haystack: &str, needle: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(needle) {
        let abs = offset + pos;
        if abs > 0 && haystack.as_bytes()[abs - 1].is_ascii_whitespace() {
            return Some(abs);
        }
        offset = abs + needle.len();
    }
    None
}

/// The image relationships of `images` (keyed by source rId) that `raw_xml` actually refers to.
pub fn images_referenced_by(raw_xml: &str, images: &HashMap<String, MediaPart>) -> HashMap<String, MediaPart> {
    let mut found = HashMap::new();
    rewrite_rel_refs(raw_xml, |rid| {
        if let Some(media) = images.get(rid) {
            found.insert(rid.to_string(), media.clone());
        }
        None
    });
    found
}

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

pub struct MediaRegistry {
    next_id: u32,
    items: Vec<(String, String, MediaPart)>,
}

impl Default for MediaRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }

    /// For every image reference in `raw_xml` found in `images`, registers a new unique media
    /// part and rewrites the reference to point at it.
    pub fn register_and_patch(&mut self, raw_xml: &str, images: &HashMap<String, MediaPart>) -> String {
        if images.is_empty() {
            return raw_xml.to_string();
        }
        let mut local_map: HashMap<String, String> = HashMap::new();
        rewrite_rel_refs(raw_xml, |old_rid| {
            let media = images.get(old_rid)?;
            Some(
                local_map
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
            )
        })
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
