//! What a load produced besides the workbook (data-model `Loaded`, `LoadReport`, `LeftOut`).
//! Every reader fills the same report, so warnings have one fixed order (research R19).

use proto123_model::Workbook;
use std::collections::BTreeSet;

/// Content the slice does not model. Declaration order is the fixed warning order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeftOut {
    NumberFormats,
    CellFormatting,
    RichTextFormatting,
    MergedCells,
    Comments,
    DrawingsAndCharts,
    HiddenContent,
    RowHeights,
    NamedRanges,
    OtherSheetContent,
    CalculationSettings,
    CurrencyCode,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    pub left_out: BTreeSet<LeftOut>,
    pub protected_formulas: u32,
    pub formulas_as_values: u32,
    pub unparsed_csv_formulas: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub workbook: Workbook,
    pub report: LoadReport,
}
