use std::io::Write;
use std::path::PathBuf;

use tauri_app_lib::services::blueprint::read_blueprint_grid;
use tauri_app_lib::services::essay_composer;
use tauri_app_lib::services::essay_structure_csv;
use tauri_app_lib::services::exam_composer::{self, ExamRowRequest};
use tauri_app_lib::services::exam_structure_csv;
use tauri_app_lib::ooxml::{find_tables, type_marker, DocxPackage};

const TABLE_GRID_STYLE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:style w:type="table" w:styleId="TableGrid">
<w:name w:val="Table Grid"/>
<w:basedOn w:val="TableNormal"/>
<w:tblPr><w:tblBorders>
<w:top w:val="single" w:color="auto" w:sz="4" w:space="0"/>
<w:left w:val="single" w:color="auto" w:sz="4" w:space="0"/>
<w:bottom w:val="single" w:color="auto" w:sz="4" w:space="0"/>
<w:right w:val="single" w:color="auto" w:sz="4" w:space="0"/>
<w:insideH w:val="single" w:color="auto" w:sz="4" w:space="0"/>
<w:insideV w:val="single" w:color="auto" w:sz="4" w:space="0"/>
</w:tblBorders></w:tblPr>
</w:style>
</w:styles>"#;

const DOC_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" mc:Ignorable="w14" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;

/// Builds a table where each row string is a comma-separated list of cell values
/// (e.g. "UID,CLO,Dễ" -> 3 cells), matching how the blueprint grid is really laid out.
fn plain_table(rows: &[&str]) -> String {
    let mut s = String::from(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>"#);
    for row in rows {
        s.push_str("<w:tr>");
        for cell in row.split(',') {
            s.push_str(&format!(
                r#"<w:tc><w:tcPr><w:tcW w:w="5000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{cell}</w:t></w:r></w:p></w:tc>"#
            ));
        }
        s.push_str("</w:tr>");
    }
    s.push_str("</w:tbl>");
    s
}

/// A question table whose difficulty cell (row 3) is wrapped the way real Word dropdown
/// content controls actually serialize it, to prove our SDT-unwrapping handles it.
fn question_table_with_dropdown_difficulty(uid_line: &str, difficulty: &str, image_rid: Option<&str>) -> String {
    let image_run = match image_rid {
        None => String::new(),
        Some(rid) => format!(
            r#"<w:r><w:drawing><wp:inline><wp:extent cx="990000" cy="792000"/><wp:docPr id="1" name="Picture 1"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="Picture 1"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="990000" cy="792000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        ),
    };

    format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>
<w:tr><w:tc><w:tcPr><w:tcW w:w="5000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>#MC#</w:t></w:r>{image_run}</w:p></w:tc></w:tr>
<w:tr><w:tc><w:tcPr><w:tcW w:w="5000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{uid_line}</w:t></w:r></w:p></w:tc></w:tr>
<w:tr>
<w:sdt>
<w:sdtPr><w:alias w:val="MucDo"/><w:id w:val="123456"/><w:dropDownList>
<w:listItem w:value="Choose an item."/>
<w:listItem w:displayText="Dễ" w:value="Dễ"/>
<w:listItem w:displayText="TB" w:value="TB"/>
<w:listItem w:displayText="Khó" w:value="Khó"/>
</w:dropDownList></w:sdtPr>
<w:sdtContent><w:tc><w:tcPr><w:tcW w:w="5000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{difficulty}</w:t></w:r></w:p></w:tc></w:sdtContent>
</w:sdt>
</w:tr>
</w:tbl>"#
    )
}

fn desc_table(file_label: &str) -> String {
    plain_table(&["#DESC#", &format!("Ngữ cảnh dùng chung của {file_label}")])
}

struct TestDocxBuilder {
    tables_xml: Vec<String>,
    styles_xml: Option<&'static str>,
    images: Vec<(String, String, Vec<u8>, &'static str)>, // rid, filename, bytes, content_type
    root_namespaces: Option<String>,
}

impl TestDocxBuilder {
    fn new() -> Self {
        Self { tables_xml: Vec::new(), styles_xml: None, images: Vec::new(), root_namespaces: None }
    }

    fn with_root_namespaces(mut self, namespaces: &str) -> Self {
        self.root_namespaces = Some(namespaces.to_string());
        self
    }

    fn with_table(mut self, xml: String) -> Self {
        self.tables_xml.push(xml);
        self
    }

    fn with_table_grid_style(mut self) -> Self {
        self.styles_xml = Some(TABLE_GRID_STYLE_XML);
        self
    }

    fn with_image(mut self, rid: &str, filename: &str, bytes: Vec<u8>) -> Self {
        self.images.push((rid.to_string(), filename.to_string(), bytes, "image/png"));
        self
    }

    fn write(self, path: &PathBuf) {
        let body: String = self.tables_xml.join("<w:p/>");
        let namespaces = self.root_namespaces.as_deref().unwrap_or(DOC_NS);
        let document_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {namespaces}><w:body>{body}<w:sectPr/></w:body></w:document>"#
        );

        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
"#,
        );
        for (rid, filename, _, _) in &self.images {
            rels.push_str(&format!(
                r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{filename}"/>
"#
            ));
        }
        rels.push_str("</Relationships>");

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Default Extension="png" ContentType="image/png"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

        const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

        let file = std::fs::File::create(path).expect("create test docx");
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();

        zip.start_file("[Content_Types].xml", opts).unwrap();
        zip.write_all(content_types.as_bytes()).unwrap();
        zip.start_file("_rels/.rels", opts).unwrap();
        zip.write_all(ROOT_RELS.as_bytes()).unwrap();
        zip.start_file("word/document.xml", opts).unwrap();
        zip.write_all(document_xml.as_bytes()).unwrap();
        zip.start_file("word/styles.xml", opts).unwrap();
        zip.write_all(self.styles_xml.unwrap_or("<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"/>").as_bytes()).unwrap();
        zip.start_file("word/_rels/document.xml.rels", opts).unwrap();
        zip.write_all(rels.as_bytes()).unwrap();
        for (_, filename, bytes, _) in &self.images {
            zip.start_file(format!("word/media/{filename}"), opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tauri_exam_test_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn blueprint_picks_the_real_grid_table_not_the_metadata_table() {
    let dir = temp_dir("blueprint");
    let path = dir.join("Blueprint.docx");

    TestDocxBuilder::new()
        .with_table(plain_table(&["#MAHP#", "BUS503366"]))
        .with_table(plain_table(&[
            "UID,CLO,Dễ,TB,Khó",
            "1,CLO1,3,2,1",
            "2,CLO2,2,3,1",
        ]))
        .write(&path);

    let grid = read_blueprint_grid(path.to_str().unwrap()).expect("read blueprint");
    assert_eq!(grid.headers, vec!["UID", "CLO", "Dễ", "TB", "Khó"]);
    assert_eq!(grid.rows.len(), 2);
    assert_eq!(grid.rows[0][0], "1");
}

#[test]
fn mcq_extracts_ignores_desc_and_groups_output_by_file() {
    let dir = temp_dir("mcq");

    let tiny_png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xB5, 0x1C, 0x0C, 0x02, 0x00, 0x00, 0x00,
        0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x64, 0x60, 0x00, 0x00, 0x00, 0x06, 0x00, 0x02, 0x30, 0x81,
        0xD0, 0x2F, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let file_a = dir.join("fileA.docx");
    TestDocxBuilder::new()
        .with_table_grid_style()
        .with_table(desc_table("fileA"))
        .with_table(question_table_with_dropdown_difficulty("1,q1", "Dễ", Some("rIdPic1")))
        .with_table(question_table_with_dropdown_difficulty("1,q2", "TB", None))
        .with_image("rIdPic1", "image1.png", tiny_png.clone())
        .write(&file_a);

    let file_b = dir.join("fileB.docx");
    TestDocxBuilder::new()
        .with_table_grid_style()
        .with_table(desc_table("fileB"))
        .with_table(question_table_with_dropdown_difficulty("2,q1", "Khó", None))
        .write(&file_b);

    let files = vec![file_a.to_string_lossy().into_owned(), file_b.to_string_lossy().into_owned()];
    let extraction = exam_composer::extract_questions(&files);
    assert!(extraction.warnings.is_empty(), "warnings: {:?}", extraction.warnings);
    assert_eq!(extraction.questions.len(), 3, "DESC tables must not count as questions");
    assert_eq!(extraction.descriptions.len(), 2);

    let requests = vec![
        ExamRowRequest { uid: "1".into(), easy: 1, medium: 1, hard: 0 },
        ExamRowRequest { uid: "2".into(), easy: 0, medium: 0, hard: 1 },
    ];
    let selection = exam_composer::select_questions(&extraction.questions, &requests);
    assert!(selection.warnings.is_empty(), "warnings: {:?}", selection.warnings);
    assert_eq!(selection.selected.len(), 3);

    let out_path = dir.join("output.docx");
    let cover = tauri_app_lib::services::essay_cover_template::CoverInfo {
        subject: "Lý thuyết tài chính".into(),
        approver: "TS. Trần Văn C".into(),
        ..Default::default()
    };
    exam_composer::compose_document(
        out_path.to_str().unwrap(),
        &selection.selected,
        &extraction.descriptions,
        &extraction.composer,
        &cover,
    )
    .expect("compose");

    let pkg = DocxPackage::open(out_path.to_str().unwrap()).expect("reopen output");
    let doc = roxmltree::Document::parse(&pkg.document_xml).unwrap();
    let body = doc.descendants().find(|n| n.tag_name().name() == "body").unwrap();
    let tables = find_tables(body);

    let text: String = body.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect();
    for expected in ["BỘ GIÁO DỤC VÀ ĐÀO TẠO", "Lý thuyết tài chính", "Họ và tên thí sinh", "Hết", "DUYỆT ĐỀ THI", "TS. Trần Văn C"] {
        assert!(text.contains(expected), "cover sheet text '{expected}' missing");
    }

    // Expect: cover header, then DESC(A), q, q, DESC(B), q — grouped per file.
    assert_eq!(tables.len(), 6);
    let markers: Vec<Option<String>> = tables.iter().skip(1).map(|t| type_marker(*t)).collect();
    assert_eq!(markers[0].as_deref(), Some("#DESC#"));
    assert_eq!(markers[1].as_deref(), Some("#MC#"));
    assert_eq!(markers[2].as_deref(), Some("#MC#"));
    assert_eq!(markers[3].as_deref(), Some("#DESC#"));
    assert_eq!(markers[4].as_deref(), Some("#MC#"));

    // TableGrid style (border) must have been merged into the output.
    let styles_xml = pkg.styles_xml.expect("styles.xml present");
    assert!(styles_xml.contains("TableGrid"), "TableGrid style missing from merged styles");

    // The image must have been copied into the new package with a remapped relationship id.
    assert_eq!(pkg.image_rels.len(), 1, "exactly one image should have been carried over");
    let (_, media) = pkg.image_rels.iter().next().unwrap();
    assert_eq!(media.data, tiny_png, "image bytes must round-trip exactly");
}

#[test]
fn mcq_selection_shortage_is_reported_and_partially_filled() {
    let dir = temp_dir("shortage");
    let file_a = dir.join("fileA.docx");
    TestDocxBuilder::new()
        .with_table_grid_style()
        .with_table(question_table_with_dropdown_difficulty("1,q1", "Khó", None))
        .write(&file_a);

    let files = vec![file_a.to_string_lossy().into_owned()];
    let extraction = exam_composer::extract_questions(&files);
    let requests = vec![ExamRowRequest { uid: "1".into(), easy: 0, medium: 0, hard: 5 }];
    let selection = exam_composer::select_questions(&extraction.questions, &requests);

    assert_eq!(selection.selected.len(), 1);
    assert_eq!(selection.warnings.len(), 1);
    assert!(selection.warnings[0].contains("cần 5 câu nhưng chỉ có 1"));
}

#[test]
fn essay_paper_format_extracts_row1_col2_text_and_groups_desc_by_file() {
    let dir = temp_dir("essay_paper");

    // Essay question table: row0 = (label, content) — paper format reads row0's 2nd cell.
    fn essay_question(content: &str) -> String {
        format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="5000"/></w:tblGrid>
<w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>Nội dung</w:t></w:r></w:p></w:tc><w:tc><w:tcPr/><w:p><w:r><w:t>{content}</w:t></w:r></w:p></w:tc></w:tr>
</w:tbl>"#
        )
    }
    fn essay_desc(text: &str) -> String {
        format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="5000"/></w:tblGrid>
<w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>#DESC#</w:t></w:r></w:p></w:tc><w:tc><w:tcPr/><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc></w:tr>
</w:tbl>"#
        )
    }

    let file_a = dir.join("essayA.docx");
    TestDocxBuilder::new()
        .with_table(essay_desc("Ngữ cảnh A"))
        .with_table(essay_question("Đề câu A1"))
        .with_table(essay_question("Đề câu A2"))
        .write(&file_a);

    let mappings = vec![essay_composer::EssayMapping {
        uid: "1".into(),
        expected_count: 2,
        file_paths: vec![file_a.to_string_lossy().into_owned()],
    }];

    let extraction = essay_composer::build_exam(&mappings);
    assert!(extraction.warnings.is_empty(), "warnings: {:?}", extraction.warnings);
    assert_eq!(extraction.selected.len(), 2);

    let out_path = dir.join("paper.docx");
    let cover = tauri_app_lib::services::essay_cover_template::CoverInfo::default();
    essay_composer::compose_paper_document(out_path.to_str().unwrap(), &extraction, &cover).expect("compose paper");

    let pkg = DocxPackage::open(out_path.to_str().unwrap()).expect("reopen paper output");
    let doc = roxmltree::Document::parse(&pkg.document_xml).unwrap();
    let body = doc.descendants().find(|n| n.tag_name().name() == "body").unwrap();

    assert_eq!(
        find_tables(body).len(),
        1,
        "paper format must contain only the cover sheet's header table, no question tables"
    );

    let paragraphs: Vec<String> = body
        .descendants()
        .filter(|n| n.tag_name().name() == "p")
        .map(|p| {
            p.descendants()
                .filter(|n| n.tag_name().name() == "t")
                .filter_map(|t| t.text())
                .collect::<String>()
        })
        .collect();

    assert!(paragraphs.contains(&"Ngữ cảnh A".to_string()));
    assert!(paragraphs.contains(&"Câu 1:".to_string()));
    assert!(paragraphs.contains(&"Câu 2:".to_string()));
    assert!(paragraphs.iter().any(|p| p.starts_with("Đề câu A")));
}

#[test]
fn exam_structure_csv_round_trips_including_commas() {
    let dir = temp_dir("csv_mcq");
    let path = dir.join("structure.csv");
    let rows = vec![
        exam_structure_csv::ExamStructureRow { uid: "1".into(), easy: 2, medium: 1, hard: 0 },
        exam_structure_csv::ExamStructureRow { uid: "UID, with comma".into(), easy: 0, medium: 3, hard: 1 },
    ];
    let cover = tauri_app_lib::services::essay_cover_template::CoverInfo {
        subject: "Kinh tế vi mô, phần 1".into(),
        class_info: "Hệ/Khóa: CQ K49, Mã lớp HP: 24C1ECO50100101".into(),
        duration_minutes: "60".into(),
        materials_note: "SINH VIÊN KHÔNG ĐƯỢC SỬ DỤNG TÀI LIỆU".into(),
        approver: "TS. Nguyễn Văn A".into(),
    };
    exam_structure_csv::export(path.to_str().unwrap(), &rows, &cover).unwrap();
    let (imported, imported_cover) = exam_structure_csv::import(path.to_str().unwrap()).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[1].uid, "UID, with comma");
    assert_eq!(imported[1].medium, 3);
    assert_eq!(imported_cover.subject, cover.subject);
    assert_eq!(imported_cover.class_info, cover.class_info);
    assert_eq!(imported_cover.duration_minutes, "60");
    assert_eq!(imported_cover.materials_note, cover.materials_note);
    assert_eq!(imported_cover.approver, cover.approver);
}

#[test]
fn exam_structure_csv_imports_legacy_four_column_file() {
    let dir = temp_dir("csv_mcq_legacy");
    let path = dir.join("legacy.csv");
    std::fs::write(&path, "UID,SoCauDe,SoCauTB,SoCauKho\n1,2,1,0\n2,0,3,1\n").unwrap();
    let (imported, cover) = exam_structure_csv::import(path.to_str().unwrap()).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[1].hard, 1);
    assert_eq!(cover.duration_minutes, "90");
}

#[test]
fn essay_cover_sheet_renders_filled_fields_and_exam_content() {
    use tauri_app_lib::ooxml::{DocxComposer, MediaRegistry};
    use tauri_app_lib::services::essay_cover_template::{content_paragraph, write_cover_sheet_docx, CoverInfo};

    let dir = temp_dir("cover_sheet");
    let out_path = dir.join("DeThiTuLuan_ThiGiay.docx");

    let cover = CoverInfo {
        subject: "Chuẩn mực đạo đức trong lĩnh vực Tài chính – Ngân hàng".into(),
        class_info: "Hệ/Khóa:Chính quy K49, Mã lớp HP:1234".into(),
        duration_minutes: "75".into(),
        materials_note: "Sinh viên được sử dụng tài liệu".into(),
        approver: "Nguyễn Văn A".into(),
    };
    let content_xml = content_paragraph("Câu 1:") + &content_paragraph("Nội dung câu hỏi đầu tiên");

    write_cover_sheet_docx(
        out_path.to_str().unwrap(),
        &cover,
        &content_xml,
        &DocxComposer::new(),
        &MediaRegistry::new(),
    )
    .expect("write cover sheet");

    let pkg = DocxPackage::open(out_path.to_str().unwrap()).expect("reopen cover sheet");
    let doc = roxmltree::Document::parse(&pkg.document_xml).unwrap();
    let full_text = doc.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect::<String>();

    assert!(full_text.contains("BỘ GIÁO DỤC VÀ ĐÀO TẠO"));
    assert!(full_text.contains("KẾT THÚC HỌC PHẦN"));
    assert!(full_text.contains(&cover.subject));
    assert!(full_text.contains("75"));
    assert!(full_text.contains("SINH VIÊN ĐƯỢC SỬ DỤNG TÀI LIỆU") || full_text.to_uppercase().contains("SINH VIÊN ĐƯỢC SỬ DỤNG TÀI LIỆU"));
    assert!(full_text.contains("Hết"));
    assert!(full_text.contains("DUYỆT ĐỀ THI"));
    assert!(full_text.contains("Nguyễn Văn A"));
    assert!(full_text.contains("Nội dung câu hỏi đầu tiên"));

    let body = doc.descendants().find(|n| n.tag_name().name() == "body").unwrap();
    assert_eq!(find_tables(body).len(), 1, "only the header table should be present, no other tables");
}

#[test]
fn essay_structure_csv_round_trips_files_and_cover_info_together() {
    use tauri_app_lib::services::essay_cover_template::CoverInfo;

    let dir = temp_dir("csv_essay");
    let path = dir.join("essay_structure.csv");
    let rows = vec![
        essay_structure_csv::EssayStructureRow {
            uid: "1".into(),
            file_names: vec!["cau 1.docx".into(), "cau 2.docx".into()],
        },
        essay_structure_csv::EssayStructureRow { uid: "2".into(), file_names: vec!["cau 3.docx".into()] },
    ];
    let cover = CoverInfo {
        subject: "Môn kiểm thử".into(),
        class_info: "Hệ/Khóa:K49".into(),
        duration_minutes: "60".into(),
        materials_note: "Không sử dụng tài liệu".into(),
        approver: "Trần Thị B".into(),
    };

    essay_structure_csv::export(path.to_str().unwrap(), &rows, &cover).unwrap();
    let (imported_rows, imported_cover) = essay_structure_csv::import(path.to_str().unwrap()).unwrap();

    assert_eq!(imported_rows[0].file_names, vec!["cau 1.docx", "cau 2.docx"]);
    assert_eq!(imported_rows[1].file_names, vec!["cau 3.docx"]);
    assert_eq!(imported_cover.subject, cover.subject);
    assert_eq!(imported_cover.approver, cover.approver);
    assert_eq!(imported_cover.duration_minutes, cover.duration_minutes);
}

/// Root namespaces of a real Word file whose diagram is drawn with Word shapes: the shape
/// prefixes plus `w16du`, which only the source file declares (not in the composer's defaults).
const SHAPE_DOC_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:w16du="http://schemas.microsoft.com/office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="w16du""#;

/// A paragraph holding a shape-group diagram (with text in a shape) and its VML fallback image,
/// referenced via `r:id` rather than `r:embed`.
fn shape_diagram_paragraph(fallback_image_rid: &str) -> String {
    format!(
        r#"<w:p><w:r w16du:dateUtc="2026-01-01T00:00:00Z"><mc:AlternateContent><mc:Choice Requires="wpg"><w:drawing><wp:inline><wp:extent cx="2000000" cy="1000000"/><wp:docPr id="10" name="Group 10"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr/><wps:wsp><wps:cNvPr id="11" name="Box A"/><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>Quốc gia A</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape id="_x0000_s1" style="width:157pt;height:79pt"><v:imagedata r:id="{fallback_image_rid}" o:title=""/></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#
    )
}

const NESTED_DATA_TABLE: &str = r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr><w:tblGrid><w:gridCol w:w="2500"/><w:gridCol w:w="2500"/></w:tblGrid><w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>Năm</w:t></w:r></w:p></w:tc><w:tc><w:tcPr/><w:p><w:r><w:t>GDP</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;

/// An essay question whose content cell (row 1, col 2) holds text, a shape diagram and a nested
/// data table.
fn shape_question_table(fallback_image_rid: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="5000"/></w:tblGrid>
<w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>#WRITE#1</w:t></w:r></w:p></w:tc>
<w:tc><w:tcPr/>
<w:p><w:r><w:t>Cho sơ đồ sau:</w:t></w:r></w:p>
{diagram}
{NESTED_DATA_TABLE}
<w:p/>
</w:tc></w:tr>
<w:tr><w:tc><w:tcPr/><w:p/></w:tc><w:tc><w:tcPr/><w:p><w:r><w:t>Tiêu chí chấm điểm 1</w:t></w:r></w:p></w:tc></w:tr>
</w:tbl>"#,
        diagram = shape_diagram_paragraph(fallback_image_rid)
    )
}

/// An MCQ question (marker row with the stem, UID row, difficulty row) whose stem contains a
/// shape diagram and a nested data table.
fn shape_mcq_question_table(fallback_image_rid: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>
<w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>#MC#</w:t></w:r></w:p>{diagram}{NESTED_DATA_TABLE}<w:p/></w:tc></w:tr>
<w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>1,q1</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>Dễ</w:t></w:r></w:p></w:tc></w:tr>
</w:tbl>"#,
        diagram = shape_diagram_paragraph(fallback_image_rid)
    )
}

#[test]
fn mcq_question_with_shapes_image_and_nested_table_exports_readable_docx() {
    let dir = temp_dir("mcq_shapes");
    let source = dir.join("cau.docx");
    TestDocxBuilder::new()
        .with_root_namespaces(SHAPE_DOC_NS)
        .with_table_grid_style()
        .with_image("rIdFallback", "fallback.png", vec![0x89, 0x50, 0x4E, 0x47])
        .with_table(shape_mcq_question_table("rIdFallback"))
        .write(&source);

    let extraction = exam_composer::extract_questions(&[source.to_string_lossy().into_owned()]);
    assert_eq!(extraction.questions.len(), 1, "warnings: {:?}", extraction.warnings);
    let selection = exam_composer::select_questions(
        &extraction.questions,
        &[ExamRowRequest { uid: "1".into(), easy: 1, medium: 0, hard: 0 }],
    );
    assert_eq!(selection.selected.len(), 1);

    let out_path = dir.join("DeThi.docx");
    let cover = tauri_app_lib::services::essay_cover_template::CoverInfo::default();
    exam_composer::compose_document(
        out_path.to_str().unwrap(),
        &selection.selected,
        &extraction.descriptions,
        &extraction.composer,
        &cover,
    )
    .expect("compose");

    let pkg = DocxPackage::open(out_path.to_str().unwrap()).expect("reopen output");
    let doc = roxmltree::Document::parse(&pkg.document_xml).expect("output must be well-formed XML");
    let body = doc.descendants().find(|n| n.tag_name().name() == "body").unwrap();
    let text: String = body.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect();
    assert!(text.contains("Quốc gia A") && text.contains("GDP"));
    assert!(body.descendants().any(|n| n.tag_name().name() == "wgp"));
    let imagedata_rid = body
        .descendants()
        .find(|n| n.tag_name().name() == "imagedata")
        .and_then(|n| n.attribute(("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id")))
        .expect("VML fallback image reference");
    assert!(pkg.image_rels.contains_key(imagedata_rid));
}

#[test]
fn essay_question_with_shapes_image_and_nested_table_exports_in_both_formats() {
    let dir = temp_dir("essay_shapes");
    let source = dir.join("cau.DOCX");
    TestDocxBuilder::new()
        .with_root_namespaces(SHAPE_DOC_NS)
        .with_table_grid_style()
        .with_image("rIdFallback", "fallback.png", vec![0x89, 0x50, 0x4E, 0x47])
        .with_table(shape_question_table("rIdFallback"))
        .write(&source);

    let mappings = vec![essay_composer::EssayMapping {
        uid: "1".into(),
        expected_count: 1,
        file_paths: vec![source.to_string_lossy().into_owned()],
    }];
    let extraction = essay_composer::build_exam(&mappings);
    assert!(extraction.warnings.is_empty(), "warnings: {:?}", extraction.warnings);
    assert_eq!(extraction.selected.len(), 1);

    let word_path = dir.join("DeThiTuLuan.docx");
    essay_composer::compose_document(word_path.to_str().unwrap(), &extraction).expect("compose word");
    let paper_path = dir.join("DeThiTuLuan_ThiGiay.docx");
    let cover = tauri_app_lib::services::essay_cover_template::CoverInfo::default();
    essay_composer::compose_paper_document(paper_path.to_str().unwrap(), &extraction, &cover).expect("compose paper");

    for path in [&word_path, &paper_path] {
        let pkg = DocxPackage::open(path.to_str().unwrap()).expect("reopen output");
        let doc = roxmltree::Document::parse(&pkg.document_xml)
            .unwrap_or_else(|e| panic!("{} is not well-formed XML: {e}", path.display()));
        let root = doc.root_element();
        let ignorable = root
            .attribute(("http://schemas.openxmlformats.org/markup-compatibility/2006", "Ignorable"))
            .unwrap_or("");
        assert!(ignorable.split_whitespace().any(|p| p == "w16du"), "source-only ignorable prefix must carry over");

        let body = doc.descendants().find(|n| n.tag_name().name() == "body").unwrap();
        let text: String = body.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect();
        assert!(text.contains("Cho sơ đồ sau:"), "{}", path.display());
        assert!(text.contains("Quốc gia A"), "shape text missing in {}", path.display());
        assert!(text.contains("Năm") && text.contains("GDP"), "nested table missing in {}", path.display());
        assert!(body.descendants().any(|n| n.tag_name().name() == "wgp"), "diagram missing in {}", path.display());

        let imagedata_rid = body
            .descendants()
            .find(|n| n.tag_name().name() == "imagedata")
            .and_then(|n| n.attribute(("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id")))
            .expect("VML fallback image reference");
        assert!(
            pkg.image_rels.contains_key(imagedata_rid),
            "fallback image '{imagedata_rid}' has no relationship in {}",
            path.display()
        );
    }

    let paper = DocxPackage::open(paper_path.to_str().unwrap()).unwrap();
    let paper_doc = roxmltree::Document::parse(&paper.document_xml).unwrap();
    let paper_text: String =
        paper_doc.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect();
    assert!(paper_text.contains("Câu 1:"));
    assert!(!paper_text.contains("#WRITE#"), "paper format keeps only the content cell");
    assert!(!paper_text.contains("Tiêu chí chấm điểm"), "paper format must not include grading rows");
}
