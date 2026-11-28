//! Cell and style tests (contracts/xlsx-import.md §3, §4, §6; T115).

use crate::support::{Book, sheet_data, sst, styles, worksheet};
use proto123_coord::RefAddr;
use proto123_model::CellContent;
use proto123_package::{LeftOut, Loaded, ReadLimits};
use proto123_value::{NumKind, parse_iso_date};
use proto123_xlsx::{XlsxError, read_xlsx};

fn load(book: &Book) -> Loaded {
    read_xlsx(&book.bytes(), &ReadLimits::default()).expect("loads")
}

fn try_load(book: &Book) -> Result<Loaded, XlsxError> {
    read_xlsx(&book.bytes(), &ReadLimits::default())
}

/// The content of `a1` on the first sheet, or `None` for an empty cell.
fn at(loaded: &Loaded, a1: &str) -> Option<CellContent> {
    let addr = RefAddr::parse(a1).expect("reference").addr;
    loaded
        .workbook
        .sheets()
        .first()
        .and_then(|sheet| sheet.cells.cell(addr))
        .map(|cell| cell.content.clone())
}

fn kind_of(content: &Option<CellContent>) -> Option<NumKind> {
    match content {
        Some(CellContent::Typed(t)) => Some(t.kind()),
        _ => None,
    }
}

fn number_of(content: &Option<CellContent>) -> Option<f64> {
    match content {
        Some(CellContent::Number(n)) => Some(*n),
        Some(CellContent::Typed(t)) => Some(t.value()),
        _ => None,
    }
}

fn one_sheet(rows: &str) -> Book {
    Book::new().sheet("Sheet1", worksheet(&sheet_data(rows)))
}

#[test]
fn each_value_type_follows_its_t_attribute() {
    let book = Book {
        sst: Some(sst("<si><t>hello</t></si>")),
        ..one_sheet(
            r#"<row r="1"><c r="A1"><v>1.5</v></c><c r="B1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>inline</t></is></c><c r="D1" t="str"><v>text</v></c><c r="E1" t="b"><v>1</v></c><c r="F1" t="e"><v>#DIV/0!</v></c><c r="G1" t="d"><v>2026-11-26</v></c></row>"#,
        )
    };
    let loaded = load(&book);
    assert_eq!(at(&loaded, "A1"), Some(CellContent::Number(1.5)));
    assert_eq!(
        at(&loaded, "B1").map(|c| c.formula_bar_text()),
        Some("hello".to_owned())
    );
    assert_eq!(
        at(&loaded, "C1").map(|c| c.formula_bar_text()),
        Some("inline".to_owned())
    );
    assert_eq!(
        at(&loaded, "D1").map(|c| c.formula_bar_text()),
        Some("text".to_owned())
    );
    assert_eq!(at(&loaded, "E1"), Some(CellContent::Bool(true)));
    assert_eq!(
        at(&loaded, "F1").map(|c| c.formula_bar_text()),
        Some("=#DIV/0!".to_owned())
    );
    let date = parse_iso_date("2026-11-26").expect("date");
    match at(&loaded, "G1") {
        Some(CellContent::Typed(t)) => {
            assert_eq!(t.kind(), NumKind::Date);
            assert_eq!(t.value(), date);
        }
        other => panic!("expected a date, got {other:?}"),
    }
}

#[test]
fn a_missing_r_follows_the_previous_position() {
    let book = one_sheet(
        r#"<row r="5"><c r="A5"><v>1</v></c></row><row><c><v>2</v></c><c><v>3</v></c></row><row><c><v>4</v></c></row>"#,
    );
    let loaded = load(&book);
    assert_eq!(number_of(&at(&loaded, "A6")), Some(2.0));
    assert_eq!(number_of(&at(&loaded, "B6")), Some(3.0));
    assert_eq!(number_of(&at(&loaded, "A7")), Some(4.0));
}

#[test]
fn an_out_of_grid_or_malformed_reference_on_content_is_refused() {
    let out = Book::new().sheet(
        "Sheet1",
        worksheet(&sheet_data(r#"<row r="1"><c r="XFE1"><v>1</v></c></row>"#)),
    );
    assert_eq!(
        try_load(&out).err(),
        Some(XlsxError::CellReference("XFE1".to_owned()))
    );
    let zero = Book::new().sheet(
        "Sheet1",
        worksheet(&sheet_data(r#"<row r="1"><c r="A0"><v>1</v></c></row>"#)),
    );
    assert_eq!(
        try_load(&zero).err(),
        Some(XlsxError::CellReference("A0".to_owned()))
    );
}

#[test]
fn an_empty_out_of_grid_cell_is_ignored() {
    let book = one_sheet(r#"<row r="1"><c r="XFE1" s="0"/><c r="A1"><v>1</v></c></row>"#);
    assert!(try_load(&book).is_ok());
}

#[test]
fn two_cells_at_one_position_are_refused() {
    let book = one_sheet(r#"<row r="1"><c r="A1"><v>1</v></c><c r="A1"><v>2</v></c></row>"#);
    assert_eq!(
        try_load(&book).err(),
        Some(XlsxError::DuplicateCell("A1".to_owned()))
    );
}

#[test]
fn a_shared_string_index_past_the_table_is_refused() {
    let book = Book {
        sst: Some(sst("<si><t>only</t></si>")),
        ..one_sheet(r#"<row r="1"><c r="A1" t="s"><v>5</v></c></row>"#)
    };
    assert_eq!(try_load(&book).err(), Some(XlsxError::SharedStringIndex(5)));
}

#[test]
fn rich_runs_are_joined_and_phonetic_runs_are_skipped() {
    let book = Book {
        sst: Some(sst(
            r#"<si><r><rPr><b/></rPr><t>Bold </t></r><r><t>text</t></r></si><si><t>x</t><rPh sb="0" eb="1"><t>PHON</t></rPh></si>"#,
        )),
        ..one_sheet(r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>"#)
    };
    let loaded = load(&book);
    assert_eq!(
        at(&loaded, "A1").map(|c| c.formula_bar_text()),
        Some("Bold text".to_owned())
    );
    assert_eq!(
        at(&loaded, "B1").map(|c| c.formula_bar_text()),
        Some("x".to_owned())
    );
    assert!(
        loaded
            .report
            .left_out
            .contains(&LeftOut::RichTextFormatting)
    );
}

#[test]
fn underscore_x_escapes_are_decoded() {
    let book = Book {
        sst: Some(sst("<si><t>a_x0041_b_x00</t></si>")),
        ..one_sheet(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#)
    };
    assert_eq!(
        at(&load(&book), "A1").map(|c| c.formula_bar_text()),
        Some("aAb_x00".to_owned())
    );
}

/// Styles 0..=14 for the format table below; cell `A{n}` uses style `n - 1`.
fn format_book(value: &str) -> Book {
    let num_fmts = concat!(
        r#"<numFmt numFmtId="164" formatCode="mm:ss"/>"#,
        r#"<numFmt numFmtId="165" formatCode="mmm yyyy"/>"#,
        r#"<numFmt numFmtId="166" formatCode="h:mm AM/PM"/>"#,
        r#"<numFmt numFmtId="167" formatCode="m/d/yyyy"/>"#,
        r#"<numFmt numFmtId="168" formatCode="[h]:mm:ss"/>"#,
        r#"<numFmt numFmtId="169" formatCode="0.0%"/>"#,
        r##"<numFmt numFmtId="170" formatCode="#,##0.00"/>"##,
        r#"<numFmt numFmtId="171" formatCode="General"/>"#,
        r#"<numFmt numFmtId="172" formatCode="yyyy-mm-dd hh:mm"/>"#,
        r#"<numFmt numFmtId="173" formatCode="yyyy-mm"/>"#,
    );
    let ids = [
        0, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 14, 22, 9, 2, 18,
    ];
    let xfs: String = ids
        .iter()
        .map(|id| format!(r#"<xf numFmtId="{id}"/>"#))
        .collect();
    let row: String = (0..ids.len())
        .map(|i| format!(r#"<c r="A{}" s="{i}"><v>{value}</v></c>"#, i + 1))
        .collect();
    Book {
        styles: Some(styles(num_fmts, &xfs)),
        ..Book::new().sheet(
            "Sheet1",
            worksheet(&sheet_data(&format!(r#"<row r="1">{row}</row>"#))),
        )
    }
}

#[test]
fn custom_and_built_in_formats_classify_by_their_parts() {
    let loaded = load(&format_book("1.5"));
    let expected = [
        None,                    // 0: General
        Some(NumKind::Time),     // 164: mm:ss (minute before second)
        Some(NumKind::Date),     // 165: mmm yyyy (month)
        Some(NumKind::Time),     // 166: h:mm AM/PM (minute after hour)
        Some(NumKind::Date),     // 167: m/d/yyyy
        Some(NumKind::Time),     // 168: [h]:mm:ss (elapsed)
        Some(NumKind::Percent),  // 169
        None,                    // 170: #,##0.00 is a plain number
        None,                    // 171: General, not reported
        Some(NumKind::DateTime), // 172
        Some(NumKind::Date),     // 173: yyyy-mm (month)
        Some(NumKind::Date),     // 14: built-in
        Some(NumKind::DateTime), // 22: built-in
        Some(NumKind::Percent),  // 9: built-in
        None,                    // 2: built-in 0.00 is a plain number
        Some(NumKind::Time),     // 18: built-in
    ];
    for (i, want) in expected.iter().enumerate() {
        let content = at(&loaded, &format!("A{}", i + 1));
        assert_eq!(kind_of(&content), *want, "style row {}", i + 1);
    }
}

#[test]
fn a_plain_format_other_than_general_is_reported_as_number_formats() {
    let loaded = load(&format_book("1.5"));
    assert!(loaded.report.left_out.contains(&LeftOut::NumberFormats));
    let general_only = Book {
        styles: Some(styles(
            r#"<numFmt numFmtId="171" formatCode="General"/>"#,
            r#"<xf numFmtId="171"/>"#,
        )),
        ..Book::new().sheet(
            "Sheet1",
            worksheet(&sheet_data(
                r#"<row r="1"><c r="A1" s="0"><v>2</v></c></row>"#,
            )),
        )
    };
    assert!(
        !load(&general_only)
            .report
            .left_out
            .contains(&LeftOut::NumberFormats)
    );
}

#[test]
fn the_1900_system_maps_serials_and_reports_the_phantom_day() {
    let book = Book {
        styles: Some(styles("", r#"<xf numFmtId="14"/>"#)),
        ..Book::new().sheet(
            "Sheet1",
            worksheet(&sheet_data(
                r#"<row r="1"><c r="A1" s="0"><v>1</v></c><c r="B1" s="0"><v>59</v></c><c r="C1" s="0"><v>60</v></c><c r="D1" s="0"><v>61</v></c></row>"#,
            )),
        )
    };
    let loaded = load(&book);
    assert_eq!(number_of(&at(&loaded, "A1")), Some(2.0));
    assert_eq!(number_of(&at(&loaded, "B1")), Some(60.0));
    assert_eq!(at(&loaded, "C1"), Some(CellContent::Number(60.0)));
    assert!(loaded.report.left_out.contains(&LeftOut::NumberFormats));
    assert_eq!(number_of(&at(&loaded, "D1")), Some(61.0));
}

#[test]
fn the_1904_system_is_offset_with_chrono() {
    let book = Book {
        date1904: true,
        styles: Some(styles("", r#"<xf numFmtId="14"/>"#)),
        ..Book::new().sheet(
            "Sheet1",
            worksheet(&sheet_data(
                r#"<row r="1"><c r="A1" s="0"><v>0</v></c><c r="B1" s="0"><v>1</v></c></row>"#,
            )),
        )
    };
    let loaded = load(&book);
    // 1904-01-01 is 1462 days after the null date 1899-12-30 (no fixed constant in the code).
    assert_eq!(number_of(&at(&loaded, "A1")), Some(1462.0));
    assert_eq!(number_of(&at(&loaded, "B1")), Some(1463.0));
}

#[test]
fn error_tokens_without_a_proto123_equivalent_become_value_errors() {
    let book = one_sheet(
        r#"<row r="1"><c r="A1" t="e"><v>#N/A</v></c><c r="B1" t="e"><v>#NUM!</v></c><c r="C1" t="e"><v>#NAME?</v></c></row>"#,
    );
    let loaded = load(&book);
    let canonical = |a1: &str| match at(&loaded, a1) {
        Some(CellContent::Formula(f)) => f.canonical,
        other => panic!("{a1}: {other:?}"),
    };
    assert_eq!(canonical("A1"), "=#VALUE!");
    assert_eq!(canonical("B1"), "=#VALUE!");
    assert_eq!(canonical("C1"), "=#NAME?");
}

#[test]
fn a_plain_workbook_reports_nothing() {
    let loaded = load(&one_sheet(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#));
    assert!(loaded.report.left_out.is_empty());
}

/// Each §6 trigger, the worksheet fragment that causes it, and the kind it reports.
fn trigger_cases() -> Vec<(&'static str, &'static str, LeftOut)> {
    vec![
        (
            "mergeCells",
            r#"<mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>"#,
            LeftOut::MergedCells,
        ),
        (
            "cols",
            r#"<cols><col min="1" max="1" width="20" customWidth="1"/></cols>"#,
            LeftOut::ColumnWidths,
        ),
        (
            "hyperlinks",
            r#"<hyperlinks><hyperlink ref="A1" location="Sheet1!A1"/></hyperlinks>"#,
            LeftOut::OtherSheetContent,
        ),
        (
            "dataValidations",
            r#"<dataValidations count="0"/>"#,
            LeftOut::OtherSheetContent,
        ),
        (
            "conditionalFormatting",
            r#"<conditionalFormatting sqref="A1"/>"#,
            LeftOut::OtherSheetContent,
        ),
        (
            "sheetProtection",
            r#"<sheetProtection sheet="1"/>"#,
            LeftOut::OtherSheetContent,
        ),
        (
            "autoFilter",
            r#"<autoFilter ref="A1:A1"/>"#,
            LeftOut::OtherSheetContent,
        ),
        (
            "tableParts",
            r#"<tableParts count="0"/>"#,
            LeftOut::OtherSheetContent,
        ),
        (
            "drawing",
            r#"<drawing r:id="rId5"/>"#,
            LeftOut::DrawingsAndCharts,
        ),
        (
            "legacyDrawing",
            r#"<legacyDrawing r:id="rId6"/>"#,
            LeftOut::DrawingsAndCharts,
        ),
    ]
}

#[test]
fn each_worksheet_trigger_is_reported_once_under_its_kind() {
    for (name, fragment, kind) in trigger_cases() {
        let body =
            format!(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>{fragment}"#);
        let loaded = load(&Book::new().sheet("Sheet1", worksheet(&body)));
        assert!(loaded.report.left_out.contains(&kind), "{name}");
    }
}

#[test]
fn hidden_and_custom_height_rows_and_columns_are_reported() {
    let hidden_row = one_sheet(r#"<row r="1" hidden="1"><c r="A1"><v>1</v></c></row>"#);
    assert!(
        load(&hidden_row)
            .report
            .left_out
            .contains(&LeftOut::HiddenContent)
    );
    let tall = one_sheet(r#"<row r="1" ht="40" customHeight="1"><c r="A1"><v>1</v></c></row>"#);
    assert!(load(&tall).report.left_out.contains(&LeftOut::RowHeights));
    let hidden_col = Book::new().sheet(
        "Sheet1",
        worksheet(r#"<cols><col min="1" max="1" hidden="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#),
    );
    assert!(
        load(&hidden_col)
            .report
            .left_out
            .contains(&LeftOut::HiddenContent)
    );
}

#[test]
fn a_hidden_sheet_loads_and_is_reported() {
    let book = Book::new()
        .sheet(
            "Visible",
            worksheet(&sheet_data(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#)),
        )
        .sheet_state(
            "Hidden",
            "hidden",
            worksheet(&sheet_data(r#"<row r="1"><c r="A1"><v>2</v></c></row>"#)),
        );
    let loaded = load(&book);
    assert_eq!(loaded.workbook.sheets().len(), 2);
    assert!(loaded.report.left_out.contains(&LeftOut::HiddenContent));
}

#[test]
fn a_formatted_style_on_a_populated_cell_is_cell_formatting() {
    let book = Book {
        styles: Some(styles(
            "",
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0"/>"#,
        )),
        ..one_sheet(r#"<row r="1"><c r="A1" s="0"><v>1</v></c></row>"#)
    };
    assert!(
        load(&book)
            .report
            .left_out
            .contains(&LeftOut::CellFormatting)
    );
}

#[test]
fn defined_names_and_chart_sheets_are_reported() {
    let named = Book {
        workbook_tail:
            r#"<definedNames><definedName name="Total">Sheet1!$A$1</definedName></definedNames>"#
                .to_owned(),
        ..one_sheet(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#)
    };
    assert!(load(&named).report.left_out.contains(&LeftOut::NamedRanges));
    let chart = Book {
        kinds: vec!["worksheet".to_owned(), "chartsheet".to_owned()],
        ..Book::new()
            .sheet(
                "Data",
                worksheet(&sheet_data(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#)),
            )
            .sheet("Chart", "<chartsheet/>".to_owned())
    };
    let loaded = load(&chart);
    assert_eq!(loaded.workbook.sheets().len(), 1);
    assert!(
        loaded
            .report
            .left_out
            .contains(&LeftOut::ChartOrDialogSheets)
    );
}

#[test]
fn comments_reached_through_sheet_relationships_are_reported() {
    let book = Book {
        sheet_rels: vec![(
            0,
            crate::support::rels(&[("rId1", "comments", "../comments1.xml", false)]),
        )],
        ..one_sheet(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#)
    };
    assert!(load(&book).report.left_out.contains(&LeftOut::Comments));
}

#[test]
fn a_duplicate_sheet_name_ignoring_case_is_refused() {
    let book = Book::new()
        .sheet(
            "Data",
            worksheet(&sheet_data(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#)),
        )
        .sheet(
            "DATA",
            worksheet(&sheet_data(r#"<row r="1"><c r="A1"><v>2</v></c></row>"#)),
        );
    assert_eq!(
        try_load(&book).err(),
        Some(XlsxError::DuplicateSheetName("DATA".to_owned()))
    );
}

#[test]
fn a_formula_cell_with_no_formula_text_and_a_value_keeps_its_value() {
    let book = one_sheet(r#"<row r="1"><c r="A1"><f/><v>3</v></c></row>"#);
    assert_eq!(number_of(&at(&load(&book), "A1")), Some(3.0));
}
