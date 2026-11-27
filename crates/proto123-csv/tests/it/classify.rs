//! FR-031 classification, quoting, line ends, and sheet naming (T100; contracts/csv-import.md
//! §1 to §3).

use proto123_coord::RefAddr;
use proto123_csv::{Delimiter, read_csv};
use proto123_model::{Alignment, CellContent};
use proto123_package::{Loaded, ReadLimits};
use proto123_value::NumKind;

fn load_with(text: &str, delimiter: Delimiter, name: &str) -> Loaded {
    read_csv(text.as_bytes(), delimiter, name, &ReadLimits::default()).expect("a valid file")
}

fn load(text: &str) -> Loaded {
    load_with(text, Delimiter::Comma, "data")
}

/// The content of `a1` on the first sheet, or `None` when the cell is empty.
fn cell(loaded: &Loaded, a1: &str) -> Option<CellContent> {
    let addr = RefAddr::parse(a1).expect("address").addr;
    loaded
        .workbook
        .sheets()
        .first()?
        .cells
        .cell(addr)
        .map(|c| c.content.clone())
}

/// The content of the single field `text`, read as the only cell of a one-field file.
fn classified(text: &str) -> CellContent {
    cell(&load(&format!("{text}\n")), "A1").expect("a populated cell")
}

fn label(text: &str, prefix: Option<char>) -> CellContent {
    CellContent::Label {
        text: text.to_owned(),
        align: Alignment::Left,
        prefix,
    }
}

#[test]
fn rules_apply_in_the_order_of_the_contract() {
    // Row 1: an empty field is no cell at all.
    let loaded = load("a,,b\n");
    assert_eq!(cell(&loaded, "B1"), None);
    assert_eq!(cell(&loaded, "C1"), Some(label("b", None)));

    // Row 2: a formula. Quoting does not change it.
    assert!(matches!(classified("=1+2"), CellContent::Formula(_)));
    assert!(matches!(classified("\"=1+2\""), CellContent::Formula(_)));

    // Row 3: a leading apostrophe is removed and the text is left-aligned.
    assert_eq!(classified("'x"), label("x", None));
    assert_eq!(classified("\"'x\""), label("x", None));
}

#[test]
fn an_unparsable_formula_stays_text_and_is_counted() {
    let loaded = load("=1+\n=SUM(A1:A2)\nplain\n");
    assert_eq!(cell(&loaded, "A1"), Some(label("=1+", Some('\''))));
    assert!(matches!(cell(&loaded, "A2"), Some(CellContent::Formula(_))));
    assert_eq!(loaded.report.unparsed_csv_formulas, 1);
}

#[test]
fn plain_numbers_keep_their_value_and_leading_zeros_stay_text() {
    assert_eq!(classified("42"), CellContent::Number(42.0));
    assert_eq!(classified("0"), CellContent::Number(0.0));
    assert_eq!(classified("0.5"), CellContent::Number(0.5));
    assert_eq!(classified("-3.25"), CellContent::Number(-3.25));
    assert_eq!(classified("1e3"), CellContent::Number(1000.0));
    // `007` is text, and its formula-bar form needs the apostrophe to read back as text.
    assert_eq!(classified("007"), label("007", Some('\'')));
    assert_eq!(classified("-007"), label("-007", Some('\'')));
    // A number too large for a finite value is text, never infinity.
    assert_eq!(
        classified(&"9".repeat(400)),
        label(&"9".repeat(400), Some('\''))
    );
}

#[test]
fn percentages_store_the_ratio() {
    let CellContent::Typed(t) = classified("25%") else {
        panic!("a percentage");
    };
    assert_eq!(t.kind(), NumKind::Percent);
    assert_eq!(t.value(), 0.25);
}

#[test]
fn dates_and_date_times_are_typed_and_checked_by_calendar() {
    let CellContent::Typed(date) = classified("2026-11-27") else {
        panic!("a date");
    };
    assert_eq!(date.kind(), NumKind::Date);
    assert_eq!(date.value(), 46353.0);

    let CellContent::Typed(stamp) = classified("2026-11-27T10:30") else {
        panic!("a date-time");
    };
    assert_eq!(stamp.kind(), NumKind::DateTime);
    assert_eq!(stamp.value(), 46353.4375);

    assert_eq!(
        classified("2026-11-27 10:30"),
        classified("2026-11-27T10:30")
    );
    // Not valid in the calendar: text.
    assert_eq!(classified("2026-02-30"), label("2026-02-30", Some('\'')));
    assert_eq!(classified("2026-1-5"), label("2026-1-5", Some('\'')));
}

#[test]
fn times_are_typed_and_spaces_are_trimmed_only_for_rows_four_to_seven() {
    let CellContent::Typed(time) = classified("10:30") else {
        panic!("a time");
    };
    assert_eq!(time.kind(), NumKind::Time);
    assert_eq!(time.value(), 0.4375);
    assert!(matches!(classified("1:05:30.5"), CellContent::Typed(_)));
    assert_eq!(classified("10:60"), label("10:60", Some('\'')));

    // Rows 4 to 7 trim surrounding spaces before matching.
    assert_eq!(classified("  42  "), CellContent::Number(42.0));
    assert!(matches!(classified(" 2026-11-27 "), CellContent::Typed(_)));
    // Row 8 does not trim, so padded TRUE is text.
    assert_eq!(classified(" TRUE "), label(" TRUE ", None));
}

#[test]
fn booleans_ignore_case() {
    assert_eq!(classified("TRUE"), CellContent::Bool(true));
    assert_eq!(classified("false"), CellContent::Bool(false));
    assert_eq!(classified("True"), CellContent::Bool(true));
}

#[test]
fn other_text_is_a_left_label_and_a_leading_digit_gets_the_apostrophe() {
    assert_eq!(classified("plain words"), label("plain words", None));
    assert_eq!(classified("2nd place"), label("2nd place", Some('\'')));
    assert_eq!(classified("%25"), label("%25", None));
}

#[test]
fn quoted_fields_keep_delimiters_doubled_quotes_and_line_breaks() {
    let loaded = load("\"a \"\"b\"\", c\",\"line one\nline two\"\n");
    assert_eq!(cell(&loaded, "A1"), Some(label("a \"b\", c", None)));
    assert_eq!(cell(&loaded, "B1"), Some(label("line one\nline two", None)));
}

#[test]
fn text_after_a_closing_quote_is_appended_as_written() {
    let loaded = load("\"ab\"cd,e\n");
    assert_eq!(cell(&loaded, "A1"), Some(label("abcd", None)));
    assert_eq!(cell(&loaded, "B1"), Some(label("e", None)));
}

#[test]
fn a_byte_order_mark_is_skipped() {
    let loaded = load("\u{feff}a,b\n");
    assert_eq!(cell(&loaded, "A1"), Some(label("a", None)));
}

#[test]
fn crlf_and_lf_end_lines_and_a_lone_carriage_return_is_data() {
    let crlf = load("a\r\nb\r\n");
    let lf = load("a\nb\n");
    assert_eq!(cell(&crlf, "A2"), Some(label("b", None)));
    assert_eq!(cell(&crlf, "A1"), cell(&lf, "A1"));
    assert_eq!(cell(&crlf, "A2"), cell(&lf, "A2"));
    assert_eq!(cell(&crlf, "A3"), None, "no row after the final line end");

    let lone = load("a\rb\n");
    assert_eq!(cell(&lone, "A1"), Some(label("a\rb", None)));
    assert_eq!(cell(&lone, "A2"), None);
}

#[test]
fn ragged_rows_are_allowed_and_missing_fields_are_empty() {
    let loaded = load("a\nb,c,d\n");
    assert_eq!(cell(&loaded, "A1"), Some(label("a", None)));
    assert_eq!(cell(&loaded, "B1"), None);
    assert_eq!(cell(&loaded, "C2"), Some(label("d", None)));
}

#[test]
fn empty_input_is_one_empty_sheet() {
    let loaded = load("");
    assert_eq!(loaded.workbook.sheets().len(), 1);
    assert_eq!(loaded.workbook.populated(), 0);
}

#[test]
fn the_delimiter_decides_how_fields_split() {
    let comma = load_with("a\tb,c\n", Delimiter::Comma, "data");
    assert_eq!(cell(&comma, "A1"), Some(label("a\tb", None)));
    assert_eq!(cell(&comma, "B1"), Some(label("c", None)));

    let tab = load_with("a\tb,c\n", Delimiter::Tab, "data");
    assert_eq!(cell(&tab, "A1"), Some(label("a", None)));
    assert_eq!(cell(&tab, "B1"), Some(label("b,c", None)));
}

#[test]
fn the_sheet_is_named_after_the_source_or_falls_back_to_sheet1() {
    assert_eq!(
        load_with("a\n", Delimiter::Comma, "Budget 2026")
            .workbook
            .sheets()[0]
            .name,
        "Budget 2026"
    );
    assert_eq!(
        load_with("a\n", Delimiter::Comma, "").workbook.sheets()[0].name,
        "Sheet1"
    );
    assert_eq!(
        load_with("a\n", Delimiter::Comma, "a:b").workbook.sheets()[0].name,
        "Sheet1"
    );
}
