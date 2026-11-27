//! Left-out content detection (contracts/ods-mapping.md §5, FR-022, research R19). Each rule here
//! names one warning kind and the exact XML that triggers it. Anything not listed is either
//! modelled by the slice or not user content, so a plain file from an ODF suite reports nothing.

use crate::read::{NS_FO, NS_OFFICE, NS_STYLE, NS_TABLE, NS_TEXT, StyleTable};
use proto123_package::{LeftOut, Start};

const NS_DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const NS_CALCEXT: &str = "urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0";
/// The null date an ODF workbook uses by default (ods-mapping §5, calculation settings).
const DEFAULT_NULL_DATE: &str = "1899-12-30";

/// The style properties a warning rule asks about, collected while a style is read.
#[derive(Default)]
pub(crate) struct StyleFacts {
    /// `style:data-style-name` on the style itself: a number format.
    pub(crate) data_style: bool,
    /// `style:text-properties`: character formatting.
    pub(crate) text_props: bool,
    /// `style:table-cell-properties` with an attribute other than `style:vertical-align`.
    pub(crate) cell_props: bool,
    /// `style:paragraph-properties` with an attribute other than `fo:text-align`.
    pub(crate) para_props: bool,
    /// `style:paragraph-properties` with `fo:text-align`: alignment, which a number cell may not
    /// carry (the rule is in `cell`).
    pub(crate) align: bool,
    /// `style:table-row-properties` with `style:use-optimal-row-height="false"`.
    pub(crate) fixed_row_height: bool,
    /// `style:table-properties` with `table:display="false"`: a hidden sheet.
    pub(crate) hidden_table: bool,
}

impl StyleFacts {
    /// Records what one property element of a style says (called by the style reader).
    pub(crate) fn note(&mut self, start: &Start) {
        let ns = start.namespace.as_str();
        let local = start.local_name.as_str();
        let has_other = |skip: (&str, &str)| {
            start
                .attributes
                .iter()
                .any(|a| (a.namespace.as_str(), a.local_name.as_str()) != skip)
        };
        match (ns, local) {
            (NS_STYLE, "text-properties") => self.text_props = true,
            (NS_STYLE, "table-cell-properties") => {
                self.cell_props |= has_other((NS_STYLE, "vertical-align"));
            }
            (NS_STYLE, "paragraph-properties") => {
                self.align |= attribute(start, NS_FO, "text-align").is_some();
                self.para_props |= has_other((NS_FO, "text-align"));
            }
            (NS_STYLE, "table-row-properties") => {
                self.fixed_row_height |=
                    attribute(start, NS_STYLE, "use-optimal-row-height") == Some("false");
            }
            (NS_STYLE, "table-properties") => {
                self.hidden_table |= attribute(start, NS_TABLE, "display") == Some("false");
            }
            _ => {}
        }
    }

    /// Records the `style:data-style-name` of the style element itself.
    pub(crate) fn note_style(&mut self, start: &Start) {
        self.data_style |= attribute(start, NS_STYLE, "data-style-name").is_some();
    }
}

/// Kinds a non-cell element reveals. `in_cell` is set between a cell's start and end tags.
pub(crate) fn element(start: &Start, in_cell: bool, styles: &StyleTable) -> Vec<LeftOut> {
    let ns = start.namespace.as_str();
    let local = start.local_name.as_str();
    let one = |kind: LeftOut| vec![kind];
    match (ns, local) {
        (NS_TABLE, "table-row") => {
            let mut kinds = Vec::new();
            let fixed = attribute(start, NS_TABLE, "style-name")
                .is_some_and(|style| styles.chain_has(style, |d| d.facts.fixed_row_height));
            if fixed {
                kinds.push(LeftOut::RowHeights);
            }
            if hidden(start, NS_TABLE, "visibility") {
                kinds.push(LeftOut::HiddenContent);
            }
            kinds
        }
        (NS_TABLE, "table-column") => {
            if hidden(start, NS_TABLE, "visibility") {
                one(LeftOut::HiddenContent)
            } else {
                Vec::new()
            }
        }
        (NS_TABLE, "table") => {
            let mut kinds = Vec::new();
            if attribute(start, NS_TABLE, "protected") == Some("true") {
                kinds.push(LeftOut::OtherSheetContent);
            }
            let hidden_sheet = attribute(start, NS_TABLE, "style-name")
                .is_some_and(|style| styles.chain_has(style, |d| d.facts.hidden_table));
            if hidden_sheet {
                kinds.push(LeftOut::HiddenContent);
            }
            kinds
        }
        (NS_TABLE, "table-cell") => {
            let spans = ["number-columns-spanned", "number-rows-spanned"]
                .iter()
                .any(|name| {
                    attribute(start, NS_TABLE, name)
                        .and_then(|text| text.parse::<u32>().ok())
                        .is_some_and(|count| count > 1)
                });
            if spans {
                one(LeftOut::MergedCells)
            } else {
                Vec::new()
            }
        }
        (NS_OFFICE, "annotation") => one(LeftOut::Comments),
        (NS_TABLE, "shapes") | (NS_DRAW, _) => one(LeftOut::DrawingsAndCharts),
        (NS_TABLE, "named-range" | "named-expression") => one(LeftOut::NamedRanges),
        (NS_TABLE, "content-validations" | "database-ranges" | "data-pilot-tables")
        | (NS_TABLE, "dde-links" | "label-ranges" | "print-ranges")
        | (NS_CALCEXT, "conditional-formats") => one(LeftOut::OtherSheetContent),
        (NS_TABLE, "null-date") => {
            let date = attribute(start, NS_TABLE, "date-value");
            if date.is_some_and(|d| d != DEFAULT_NULL_DATE) {
                one(LeftOut::CalculationSettings)
            } else {
                Vec::new()
            }
        }
        (NS_TEXT, "span" | "a" | "note") if in_cell => one(LeftOut::RichTextFormatting),
        _ => Vec::new(),
    }
}

/// Kinds a cell's own style reveals. `value_type` is the cell's `office:value-type`, if any.
pub(crate) fn cell(
    value_type: Option<&str>,
    style: Option<&str>,
    styles: &StyleTable,
) -> Vec<LeftOut> {
    let Some(style) = style else {
        return Vec::new();
    };
    let mut kinds = Vec::new();
    if value_type.is_some() && styles.chain_has(style, |d| d.facts.data_style) {
        kinds.push(LeftOut::NumberFormats);
    }
    let formatted = styles.chain_has(style, |d| {
        d.facts.text_props || d.facts.cell_props || d.facts.para_props
    });
    // Alignment is kept for text cells only; a number cell that carries it is not modelled.
    let number_aligned = value_type.is_some_and(|kind| kind != "string")
        && styles.chain_has(style, |d| d.facts.align);
    if formatted || number_aligned {
        kinds.push(LeftOut::CellFormatting);
    }
    kinds
}

fn hidden(start: &Start, ns: &str, local: &str) -> bool {
    attribute(start, ns, local).is_some_and(|value| value != "visible")
}

fn attribute<'s>(start: &'s Start, namespace: &str, local: &str) -> Option<&'s str> {
    start
        .attributes
        .iter()
        .find(|a| a.namespace == namespace && a.local_name == local)
        .map(|a| a.value.as_str())
}
