//! Left-out content detection (T078; contracts/ods-mapping.md §5, research R19, FR-022, FR-054).
//! One hand-built package per trigger reports exactly that kind. A plain package reports nothing,
//! and a protected formula is counted and written back unchanged.

use crate::common::{protected, save_meta};
use proto123_ods::{read_ods, write_ods};
use proto123_package::{LeftOut, PackageWriter, ReadLimits};
use std::collections::BTreeSet;

const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";
const DOS_TIME: u32 = 0x5A21_6000;
const NS: &str = r##"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""##;

const META: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3"><office:meta/></office:document-meta>"##;

const STYLES: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" office:version="1.3"><office:styles/><office:master-styles/></office:document-styles>"##;

/// A package whose `content.xml` has `automatic` styles and `body` inside `office:spreadsheet`.
fn ods(automatic: &str, body: &str) -> Vec<u8> {
    let manifest = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest {NS} manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="{MIMETYPE}" manifest:version="1.3"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/></manifest:manifest>"##
    );
    let content = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {NS} office:version="1.3"><office:automatic-styles>{automatic}</office:automatic-styles><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"##
    );
    let mut writer = PackageWriter::new();
    writer.add_stored("mimetype", MIMETYPE.as_bytes());
    writer.add_deflated("META-INF/manifest.xml", manifest.as_bytes());
    writer.add_deflated("meta.xml", META.as_bytes());
    writer.add_deflated("styles.xml", STYLES.as_bytes());
    writer.add_deflated("content.xml", content.as_bytes());
    writer.finish(DOS_TIME)
}

/// A one-sheet package with one table of `rows`.
fn sheet(automatic: &str, table_attrs: &str, rows: &str) -> Vec<u8> {
    ods(
        automatic,
        &format!(
            r##"<table:table table:name="Sheet1"{table_attrs}><table:table-column/>{rows}</table:table>"##
        ),
    )
}

/// The left-out kinds the reader reports for `bytes`.
fn kinds(bytes: &[u8]) -> BTreeSet<LeftOut> {
    read_ods(bytes, &ReadLimits::default())
        .expect("the package reads")
        .report
        .left_out
}

fn only(kind: LeftOut) -> BTreeSet<LeftOut> {
    BTreeSet::from([kind])
}

const TEXT_CELL: &str = r##"<table:table-row><table:table-cell office:value-type="string"><text:p>plain</text:p></table:table-cell></table:table-row>"##;

#[test]
fn a_number_format_on_a_value_cell_is_reported() {
    let automatic =
        r##"<style:style style:name="N1" style:family="table-cell" style:data-style-name="N2"/>"##;
    let rows = r##"<table:table-row><table:table-cell table:style-name="N1" office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell></table:table-row>"##;
    assert_eq!(
        kinds(&sheet(automatic, "", rows)),
        only(LeftOut::NumberFormats)
    );
}

#[test]
fn cell_formatting_on_a_text_cell_is_reported() {
    let automatic = r##"<style:style style:name="C1" style:family="table-cell"><style:table-cell-properties fo:background-color="#ff0000"/></style:style>"##;
    let rows = r##"<table:table-row><table:table-cell table:style-name="C1" office:value-type="string"><text:p>x</text:p></table:table-cell></table:table-row>"##;
    assert_eq!(
        kinds(&sheet(automatic, "", rows)),
        only(LeftOut::CellFormatting)
    );
}

#[test]
fn a_centred_number_cell_is_cell_formatting() {
    let automatic = r##"<style:style style:name="P1" style:family="table-cell"><style:paragraph-properties fo:text-align="center"/></style:style>"##;
    let rows = r##"<table:table-row><table:table-cell table:style-name="P1" office:value-type="float" office:value="2"><text:p>2</text:p></table:table-cell></table:table-row>"##;
    assert_eq!(
        kinds(&sheet(automatic, "", rows)),
        only(LeftOut::CellFormatting)
    );
}

#[test]
fn rich_text_in_a_cell_is_reported() {
    let rows = r##"<table:table-row><table:table-cell office:value-type="string"><text:p>a <text:span>b</text:span></text:p></table:table-cell></table:table-row>"##;
    assert_eq!(
        kinds(&sheet("", "", rows)),
        only(LeftOut::RichTextFormatting)
    );
}

#[test]
fn a_merged_cell_is_reported() {
    let rows = r##"<table:table-row><table:table-cell table:number-columns-spanned="2" office:value-type="string"><text:p>m</text:p></table:table-cell><table:covered-table-cell/></table:table-row>"##;
    assert_eq!(kinds(&sheet("", "", rows)), only(LeftOut::MergedCells));
}

#[test]
fn a_comment_is_reported() {
    let rows = r##"<table:table-row><table:table-cell office:value-type="string"><text:p>c</text:p><office:annotation><text:p>note</text:p></office:annotation></table:table-cell></table:table-row>"##;
    assert_eq!(kinds(&sheet("", "", rows)), only(LeftOut::Comments));
}

#[test]
fn a_drawing_in_a_table_is_reported() {
    let body = r##"<table:table table:name="Sheet1"><table:shapes><draw:frame/></table:shapes><table:table-column/>{TEXT_CELL}</table:table>"##
        .replace("{TEXT_CELL}", TEXT_CELL);
    assert_eq!(kinds(&ods("", &body)), only(LeftOut::DrawingsAndCharts));
}

#[test]
fn a_hidden_row_is_reported() {
    let rows = r##"<table:table-row table:visibility="collapse"><table:table-cell office:value-type="float" office:value="3"><text:p>3</text:p></table:table-cell></table:table-row>"##;
    assert_eq!(kinds(&sheet("", "", rows)), only(LeftOut::HiddenContent));
}

#[test]
fn a_hidden_sheet_is_reported() {
    let automatic = r##"<style:style style:name="T1" style:family="table"><style:table-properties table:display="false"/></style:style>"##;
    let rows = TEXT_CELL;
    assert_eq!(
        kinds(&sheet(automatic, r##" table:style-name="T1""##, rows)),
        only(LeftOut::HiddenContent)
    );
}

#[test]
fn a_fixed_row_height_is_reported() {
    let automatic = r##"<style:style style:name="R1" style:family="table-row"><style:table-row-properties style:use-optimal-row-height="false"/></style:style>"##;
    let rows = r##"<table:table-row table:style-name="R1"><table:table-cell office:value-type="string"><text:p>r</text:p></table:table-cell></table:table-row>"##;
    assert_eq!(
        kinds(&sheet(automatic, "", rows)),
        only(LeftOut::RowHeights)
    );
}

#[test]
fn a_named_range_is_reported() {
    let body = r##"<table:named-expressions><table:named-range table:name="Rate" table:base-cell-address="Sheet1.$A$1" table:cell-range-address="Sheet1.$A$1"/></table:named-expressions><table:table table:name="Sheet1"><table:table-column/>{TEXT_CELL}</table:table>"##
        .replace("{TEXT_CELL}", TEXT_CELL);
    assert_eq!(kinds(&ods("", &body)), only(LeftOut::NamedRanges));
}

#[test]
fn other_sheet_content_is_reported_for_a_protected_table() {
    assert_eq!(
        kinds(&sheet("", r##" table:protected="true""##, TEXT_CELL)),
        only(LeftOut::OtherSheetContent)
    );
}

#[test]
fn a_conditional_format_is_other_sheet_content() {
    let rows = r##"<table:table-row><table:table-cell office:value-type="string"><text:p>c</text:p></table:table-cell></table:table-row>"##;
    let body = format!(
        r##"<table:table table:name="Sheet1"><calcext:conditional-formats/><table:table-column/>{rows}</table:table>"##
    );
    assert_eq!(kinds(&ods("", &body)), only(LeftOut::OtherSheetContent));
}

#[test]
fn a_null_date_other_than_the_default_is_a_calculation_setting() {
    let body = r##"<table:calculation-settings><table:null-date table:date-value="1904-01-01"/></table:calculation-settings><table:table table:name="Sheet1"><table:table-column/>"##.to_owned()
        + TEXT_CELL
        + "</table:table>";
    assert_eq!(kinds(&ods("", &body)), only(LeftOut::CalculationSettings));
}

#[test]
fn an_invalid_currency_code_is_reported() {
    let rows = r##"<table:table-row><table:table-cell office:value-type="currency" office:value="4" office:currency="us1"><text:p>4</text:p></table:table-cell></table:table-row>"##;
    assert_eq!(kinds(&sheet("", "", rows)), only(LeftOut::CurrencyCode));
}

#[test]
fn a_plain_package_with_default_styles_reports_nothing() {
    let automatic = r##"<style:style style:name="R1" style:family="table-row"><style:table-row-properties style:use-optimal-row-height="true"/></style:style><style:style style:name="C1" style:family="table-cell"><style:table-cell-properties style:vertical-align="automatic"/></style:style>"##;
    let rows = r##"<table:table-row table:style-name="R1"><table:table-cell table:style-name="C1" office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>text</text:p></table:table-cell></table:table-row>"##;
    assert!(kinds(&sheet(automatic, "", rows)).is_empty());
}

#[test]
fn a_protected_formula_is_counted_and_written_back_unchanged() {
    let source = "of:=[.A1]~[.B1]";
    let rows = format!(
        r##"<table:table-row><table:table-cell table:formula="{source}" office:value-type="string" office:string-value="#NAME?"/></table:table-row>"##
    );
    let loaded = read_ods(&sheet("", "", &rows), &ReadLimits::default()).expect("reads");
    assert_eq!(loaded.report.protected_formulas, 1);
    let saved = write_ods(&loaded.workbook, &save_meta());
    let again = read_ods(&saved, &ReadLimits::default()).expect("re-reads");
    let cell = again
        .workbook
        .sheets()
        .first()
        .and_then(|s| s.cells.cell(crate::common::addr("A1")))
        .expect("A1 is populated");
    assert!(cell.content.same_content(&protected(source)));
}
