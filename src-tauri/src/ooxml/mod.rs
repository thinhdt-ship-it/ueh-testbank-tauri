mod package;
mod xmltree;
mod compose;

pub use package::{DocxPackage, MediaPart};
pub use xmltree::{cell_text, find_cells, find_rows, find_tables, type_marker, W_NS};
pub use compose::{
    group_by_source_file, wrap_fragment_as_document, ComposedQuestion, DescriptionBlock, DocxComposer, FileGroup,
};

pub type OoxmlResult<T> = Result<T, String>;
