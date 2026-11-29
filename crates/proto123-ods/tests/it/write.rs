//! `.ods` writer contract (T046; contracts/ods-mapping.md §1–§2, FR-023 to FR-028, SC-005).
//! Exact substrings are asserted because the writer's output is deterministic by contract.

use crate::common::{fixture_workbook, formula, label, protected, put, save_meta, sheet_id, typed};
use proto123_coord::{CellAddr, MAX_COL, MAX_ROW};
use proto123_model::{Alignment, CellContent, DocMeta, Workbook};
use proto123_package::{Budget, Package, ReadLimits};
use proto123_value::{CurrencyCode, ErrorKind, NumKind, Value};

const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";

fn part(bytes: &[u8], name: &str) -> String {
    let package = Package::open(bytes, &ReadLimits::default()).expect("valid package");
    let mut budget = Budget::new(ReadLimits::default().decompressed_bytes);
    let data = package.read(name, &mut budget).expect("part present");
    String::from_utf8(data).expect("UTF-8 part")
}

fn content(bytes: &[u8]) -> String {
    part(bytes, "content.xml")
}

/// A workbook whose only sheet holds one cell at `at`, and the content.xml it writes.
fn one_cell(at: &str, content_value: CellContent, cached: Option<Value>) -> String {
    let mut wb = Workbook::new();
    put(&mut wb, 0, at, content_value, cached);
    content(&proto123_ods::write_ods(&wb, &save_meta()))
}

#[test]
fn the_package_has_the_required_parts_and_the_mimetype_bytes() {
    let bytes = proto123_ods::write_ods(&fixture_workbook(), &save_meta());
    assert_eq!(part(&bytes, "mimetype"), MIMETYPE);
    assert!(part(&bytes, "META-INF/manifest.xml").contains(r##"manifest:version="1.3""##));
    for name in ["content.xml", "styles.xml", "meta.xml"] {
        assert!(
            part(&bytes, name).contains(r##"office:version="1.3""##),
            "{name}"
        );
    }
}

#[test]
fn a_number_is_a_float_with_shortest_round_trip_text() {
    let xml = one_cell("A1", CellContent::Number(0.1), None);
    assert!(xml.contains(r##"office:value-type="float" office:value="0.1""##));
    assert!(xml.contains("<text:p>0.1</text:p>"));
}

#[test]
fn negative_zero_stays_negative_zero() {
    let xml = one_cell("A1", CellContent::Number(-0.0), None);
    assert!(xml.contains(r##"office:value="-0""##));
}

#[test]
fn very_large_and_very_small_numbers_use_exponent_form() {
    let xml = one_cell("A1", CellContent::Number(1e300), None);
    assert!(xml.contains(r##"office:value="1e300""##));
    let shown = proto123_value::format_full(1e300);
    assert!(xml.contains(&format!("<text:p>{shown}</text:p>")));

    let xml = one_cell("A1", CellContent::Number(1.5e-7), None);
    assert!(xml.contains(r##"office:value="1.5e-7""##));
}

#[test]
fn percent_currency_date_datetime_and_time_write_their_typed_attributes() {
    let xml = one_cell("A1", typed(NumKind::Percent, 0.25), None);
    assert!(xml.contains(r##"office:value-type="percentage" office:value="0.25""##));
    assert!(xml.contains("<text:p>25%</text:p>"));

    let xml = one_cell(
        "A1",
        typed(NumKind::Currency(CurrencyCode::new("EUR")), 12.5),
        None,
    );
    assert!(
        xml.contains(r##"office:value-type="currency" office:value="12.5" office:currency="EUR""##)
    );

    let xml = one_cell("A1", typed(NumKind::Date, 46_352.0), None);
    assert!(xml.contains(r##"office:value-type="date" office:date-value="2026-11-26""##));

    let xml = one_cell("A1", typed(NumKind::DateTime, 46_352.5), None);
    assert!(xml.contains(r##"office:date-value="2026-11-26T12:00:00""##));

    let xml = one_cell("A1", typed(NumKind::Time, 0.5), None);
    assert!(xml.contains(r##"office:value-type="time" office:time-value="PT12H00M00S""##));
}

#[test]
fn a_negative_time_has_a_leading_minus_in_its_duration() {
    let xml = one_cell("A1", typed(NumKind::Time, -0.5), None);
    assert!(xml.contains(r##"office:time-value="-PT12H00M00S""##));
}

#[test]
fn booleans_write_boolean_value_and_upper_case_text() {
    let xml = one_cell("A1", CellContent::Bool(false), None);
    assert!(xml.contains(r##"office:value-type="boolean" office:boolean-value="false""##));
    assert!(xml.contains("<text:p>FALSE</text:p>"));
}

#[test]
fn right_and_center_labels_carry_their_paragraph_style_and_left_has_none() {
    let xml = one_cell("A1", label("r", Alignment::Right), None);
    assert!(xml.contains(r##"office:value-type="string" table:style-name="ceR""##));
    assert!(xml.contains(r##"<style:style style:name="ceR""##));

    let xml = one_cell("A1", label("c", Alignment::Center), None);
    assert!(xml.contains(r##"table:style-name="ceC""##));

    let xml = one_cell("A1", label("l", Alignment::Left), None);
    assert!(!xml.contains("ceR") && !xml.contains("ceC"));
}

#[test]
fn formula_cells_write_their_openformula_and_cached_result() {
    let xml = one_cell("A1", formula("SUM(B1:B2)"), Some(Value::Number(3.0)));
    assert!(xml.contains(r##"table:formula="of:="##));
    // The `of:` prefix is a namespace prefix: without this declaration LibreOffice reads the
    // formula as `of:=of:=…` and shows Err:510 (the content root must bind it).
    assert!(
        xml.contains(r#"xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2""#),
        "content.xml must declare the OpenFormula prefix"
    );
    assert!(xml.contains(r##"office:value-type="float" office:value="3""##));

    let xml = one_cell(
        "A1",
        formula("\"x\"&B1"),
        Some(Value::Text("xy".to_owned())),
    );
    assert!(xml.contains(r##"office:value-type="string" office:string-value="xy""##));

    let xml = one_cell("A1", formula("TRUE"), Some(Value::Bool(true)));
    assert!(xml.contains(r##"table:formula="of:=TRUE()""##));
    assert!(xml.contains(r##"office:value-type="boolean" office:boolean-value="true""##));

    let xml = one_cell("A1", formula("FALSE"), Some(Value::Bool(false)));
    assert!(xml.contains(r##"table:formula="of:=FALSE()""##));
    assert!(xml.contains(r##"office:value-type="boolean" office:boolean-value="false""##));

    let xml = one_cell("A1", formula("A2/0"), Some(Value::Error(ErrorKind::Div0)));
    assert!(xml.contains(r##"office:string-value="#DIV/0!""##));
    assert!(
        !xml.contains("office:value="),
        "an error result carries no number"
    );

    let xml = one_cell("A1", formula("B9"), Some(Value::Empty));
    assert!(xml.contains(r##"office:value-type="float" office:value="0""##));
}

#[test]
fn a_protected_formula_is_written_verbatim_with_a_name_error_result() {
    let xml = one_cell(
        "A1",
        protected("of:=[.A1]~[.B1]"),
        Some(Value::Error(ErrorKind::Name)),
    );
    assert!(xml.contains(r##"table:formula="of:=[.A1]~[.B1]""##));
    assert!(xml.contains(r##"office:string-value="#NAME?""##));
    assert!(xml.contains("<text:p>#NAME?</text:p>"));
}

#[test]
fn attribute_values_escape_tab_newline_and_carriage_return_as_references() {
    let xml = one_cell(
        "A1",
        protected("of:=[.A1]\t~\n[.B1]\r"),
        Some(Value::Error(ErrorKind::Name)),
    );
    assert!(xml.contains(r##"table:formula="of:=[.A1]&#9;~&#10;[.B1]&#13;""##));
}

#[test]
fn label_text_escapes_markup_and_splits_paragraphs_tabs_and_space_runs() {
    let xml = one_cell("A1", label("a<&>b", Alignment::Left), None);
    assert!(xml.contains("<text:p>a&lt;&amp;&gt;b</text:p>"));

    let xml = one_cell("A1", label("x\ny", Alignment::Left), None);
    assert!(xml.contains("<text:p>x</text:p><text:p>y</text:p>"));

    let xml = one_cell("A1", label("x\ty", Alignment::Left), None);
    assert!(xml.contains("<text:p>x<text:tab/>y</text:p>"));

    let xml = one_cell("A1", label("x   y", Alignment::Left), None);
    assert!(xml.contains(r##"<text:p>x <text:s text:c="2"/>y</text:p>"##));
}

#[test]
fn repeated_empty_rows_and_columns_are_written_once_with_a_count() {
    let mut wb = Workbook::new();
    put(&mut wb, 0, "A1", CellContent::Number(1.0), None);
    put(&mut wb, 0, "E6", CellContent::Number(2.0), None);
    let xml = content(&proto123_ods::write_ods(&wb, &save_meta()));

    // Rows 2..=5 are empty: one repeated empty row.
    assert!(xml.contains(
        r##"<table:table-row table:number-rows-repeated="4"><table:table-cell/></table:table-row>"##
    ));
    // Row 6 starts with the empty columns A..=D before E6.
    assert!(xml.contains(r##"<table:table-row><table:table-cell table:number-columns-repeated="4"/><table:table-cell office:value-type="float" office:value="2"><text:p>2</text:p></table:table-cell></table:table-row>"##));
}

#[test]
fn an_empty_sheet_has_one_column_and_one_empty_row() {
    let xml = content(&proto123_ods::write_ods(&Workbook::new(), &save_meta()));
    assert_eq!(xml.matches("<table:table-column").count(), 1);
    assert!(xml.contains("<table:table-row><table:table-cell/></table:table-row>"));
}

#[test]
fn every_sheet_of_the_fixture_is_written_in_tab_order() {
    let xml = content(&proto123_ods::write_ods(&fixture_workbook(), &save_meta()));
    let income = xml.find(r##"table:name="Income""##).expect("Income");
    let costs = xml
        .find(r##"table:name="Costs 2026""##)
        .expect("Costs 2026");
    let summary = xml.find(r##"table:name="Summary""##).expect("Summary");
    assert!(income < costs && costs < summary);
}

#[test]
fn meta_xml_names_the_generator_and_the_save_time() {
    let meta = part(
        &proto123_ods::write_ods(&Workbook::new(), &save_meta()),
        "meta.xml",
    );
    assert!(meta.contains("<meta:generator>Proto123/test</meta:generator>"));
    assert!(meta.contains("<dc:date>2026-11-26T14:30:00Z</dc:date>"));
}

#[test]
fn a_kept_creation_date_is_written_and_otherwise_the_save_time_is_used() {
    let mut wb = Workbook::new();
    wb.meta = DocMeta {
        created: Some("2020-02-03T04:05:06".to_owned()),
    };
    let meta = part(&proto123_ods::write_ods(&wb, &save_meta()), "meta.xml");
    assert!(meta.contains("<meta:creation-date>2020-02-03T04:05:06</meta:creation-date>"));

    let meta = part(
        &proto123_ods::write_ods(&Workbook::new(), &save_meta()),
        "meta.xml",
    );
    assert!(meta.contains("<meta:creation-date>2026-11-26T14:30:00Z</meta:creation-date>"));
}

#[test]
fn two_writes_with_the_same_save_meta_are_byte_identical() {
    let wb = fixture_workbook();
    assert_eq!(
        proto123_ods::write_ods(&wb, &save_meta()),
        proto123_ods::write_ods(&wb, &save_meta())
    );
}

#[test]
fn ten_cells_in_the_far_corner_save_under_20_kilobytes() {
    let mut wb = Workbook::new();
    for i in 0..10 {
        let at = CellAddr::new(MAX_COL - i, MAX_ROW - i).expect("grid corner");
        let id = sheet_id(&wb, 0);
        wb.sheet_mut(id)
            .expect("sheet")
            .cells
            .set_content(at, Some(CellContent::Number(f64::from(i))));
    }
    let bytes = proto123_ods::write_ods(&wb, &save_meta());
    assert!(bytes.len() < 20_000, "{} bytes", bytes.len());
}

#[test]
fn the_fixed_fixture_matches_the_committed_golden_file_byte_for_byte() {
    let golden =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/golden/writer.ods");
    let expected =
        std::fs::read(&golden).unwrap_or_else(|e| panic!("golden file {}: {e}", golden.display()));
    assert_eq!(
        proto123_ods::write_ods(&fixture_workbook(), &save_meta()),
        expected
    );
}

#[test]
fn the_fixture_is_a_conformant_package() {
    let bytes = proto123_ods::write_ods(&fixture_workbook(), &save_meta());
    let violations = proto123_testkit::odf::validate(&bytes);
    assert!(violations.is_empty(), "{violations:?}");
}
