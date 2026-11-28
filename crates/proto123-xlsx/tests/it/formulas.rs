//! Formula translation tests (contracts/xlsx-import.md §5, contracts/formula-grammar.md §2;
//! T116).

use crate::support::{Book, sheet_data, worksheet};
use proto123_coord::RefAddr;
use proto123_model::CellContent;
use proto123_package::{Loaded, ReadLimits};
use proto123_xlsx::read_xlsx;

fn load(rows: &str) -> Loaded {
    let book = Book::new().sheet("Sheet1", worksheet(&sheet_data(rows)));
    read_xlsx(&book.bytes(), &ReadLimits::default()).expect("loads")
}

fn at(loaded: &Loaded, a1: &str) -> Option<CellContent> {
    let addr = RefAddr::parse(a1).expect("reference").addr;
    loaded
        .workbook
        .sheets()
        .first()
        .and_then(|sheet| sheet.cells.cell(addr))
        .map(|cell| cell.content.clone())
}

fn canonical(loaded: &Loaded, a1: &str) -> String {
    match at(loaded, a1) {
        Some(CellContent::Formula(f)) => f.canonical,
        other => panic!("{a1}: expected a formula, got {other:?}"),
    }
}

#[test]
fn relative_absolute_cross_sheet_quoted_and_across_references_are_canonical() {
    let loaded = load(
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>A1+$A$1</f><v>2</v></c><c r="C1"><f>Sheet2!A1</f><v>0</v></c><c r="D1"><f>'Costs 2026'!B2</f><v>0</v></c><c r="E1"><f>Jan:Mar!B2</f><v>0</v></c><c r="F1"><f>'Jan:Mar'!B2:C4</f><v>0</v></c></row>"#,
    );
    assert_eq!(canonical(&loaded, "B1"), "=A1+$A$1");
    assert_eq!(canonical(&loaded, "C1"), "=Sheet2!A1");
    assert_eq!(canonical(&loaded, "D1"), "='Costs 2026'!B2");
    assert_eq!(canonical(&loaded, "E1"), "=Jan:Mar!B2");
    assert_eq!(canonical(&loaded, "F1"), "=Jan:Mar!B2:C4");
}

#[test]
fn a_shared_formula_block_expands_with_shifted_references() {
    let loaded = load(
        r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2"><f t="shared" ref="B2:B4" si="0">A2*2</f><v>2</v></c></row><row r="3"><c r="A3"><v>2</v></c><c r="B3"><f t="shared" si="0"/><v>4</v></c></row><row r="4"><c r="A4"><v>3</v></c><c r="B4"><f t="shared" si="0"/><v>6</v></c></row>"#,
    );
    assert_eq!(canonical(&loaded, "B2"), "=A2*2");
    assert_eq!(canonical(&loaded, "B3"), "=A3*2");
    assert_eq!(canonical(&loaded, "B4"), "=A4*2");
}

#[test]
fn a_shared_shift_off_the_grid_is_ref_error() {
    // The master C2 holds `B2`; the dependent A3 is two columns left and one row down, which
    // moves `B2` to column -1.
    let loaded = load(
        r#"<row r="2"><c r="B2"><v>1</v></c><c r="C2"><f t="shared" ref="C2:C3" si="1">B2</f><v>1</v></c></row><row r="3"><c r="A3"><f t="shared" si="1"/><v>0</v></c></row>"#,
    );
    assert_eq!(canonical(&loaded, "A3"), "=#REF!");
}

#[test]
fn a_shared_dependent_with_no_master_keeps_its_value_and_is_counted() {
    let loaded = load(r#"<row r="5"><c r="E5"><f t="shared" si="9"/><v>5</v></c></row>"#);
    assert_eq!(at(&loaded, "E5"), Some(CellContent::Number(5.0)));
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn array_formulas_keep_their_stored_value_and_are_counted() {
    let loaded = load(r#"<row r="1"><c r="F1"><f t="array" ref="F1">A1:A2</f><v>3</v></c></row>"#);
    assert_eq!(at(&loaded, "F1"), Some(CellContent::Number(3.0)));
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn an_untranslatable_formula_with_no_stored_value_is_name_error_and_counted() {
    let loaded = load(r#"<row r="1"><c r="G1"><f t="array" ref="G1">A1:A2</f></c></row>"#);
    assert_eq!(canonical(&loaded, "G1"), "=#NAME?");
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn a_structured_reference_keeps_its_stored_value() {
    let loaded = load(r#"<row r="1"><c r="H1"><f>Table1[Col]</f><v>7</v></c></row>"#);
    assert_eq!(at(&loaded, "H1"), Some(CellContent::Number(7.0)));
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn future_function_prefixes_are_dropped() {
    let loaded = load(r#"<row r="1"><c r="A1"><f>_xlfn.SUM(B1:B2)</f><v>0</v></c></row>"#);
    assert_eq!(canonical(&loaded, "A1"), "=SUM(B1:B2)");
}

#[test]
fn a_name_with_no_matching_sheet_is_kept_as_written_for_evaluation() {
    // Resolution happens after every sheet is loaded (FR-003); the engine shows `#REF!` (T122).
    let loaded = load(r#"<row r="1"><c r="A1"><f>Missing!A1</f><v>0</v></c></row>"#);
    assert_eq!(canonical(&loaded, "A1"), "=Missing!A1");
}
