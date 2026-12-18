mod package;
mod xmltree;
mod compose;

pub use package::{DocxPackage, MediaPart};
pub use xmltree::{cell_text, find_cells, find_rows, find_tables, type_marker, W_NS};
pub use compose::{
    group_by_source_file, images_referenced_by, table_exam_body, wrap_fragment_as_document, ComposedQuestion,
    DescriptionBlock, DocxComposer, FileGroup, MediaRegistry,
};

pub type OoxmlResult<T> = Result<T, String>;
