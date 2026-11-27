//! L1 document model: sparse sheet grid, cell contents, and the multi-sheet workbook.

mod content;
mod sheet;
mod workbook;

pub use content::{Alignment, CellContent, left_label_prefix};
pub use sheet::{Cell, Sheet};
pub use workbook::{
    ColWidth, ColumnRun, ColumnRuns, DocMeta, MAX_NAME_CHARS, MAX_SHEETS, NameRule, Workbook,
    WorkbookError, Worksheet, fold_name,
};
