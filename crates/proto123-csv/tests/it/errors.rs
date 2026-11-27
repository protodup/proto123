//! Rejections name the line of the problem (T101; contracts/csv-import.md §1, US6 scenario 6).

use proto123_csv::{CsvError, CsvErrorKind, Delimiter, read_csv};
use proto123_package::ReadLimits;

fn reject_with(bytes: &[u8], limits: &ReadLimits) -> CsvError {
    read_csv(bytes, Delimiter::Comma, "data", limits).expect_err("the file is refused")
}

fn reject(bytes: &[u8]) -> CsvError {
    reject_with(bytes, &ReadLimits::default())
}

#[test]
fn an_unterminated_quote_names_the_line_where_the_field_began() {
    assert_eq!(
        reject(b"a,b\n\"open\nmore\n"),
        CsvError {
            line: 2,
            kind: CsvErrorKind::UnterminatedQuote
        }
    );
    assert_eq!(
        reject(b"x\n\"a\nb\nc"),
        CsvError {
            line: 2,
            kind: CsvErrorKind::UnterminatedQuote
        }
    );
}

#[test]
fn invalid_utf8_names_the_line_of_the_first_bad_byte() {
    assert_eq!(
        reject(b"ok\nbad\xff\nlater\xc3\n"),
        CsvError {
            line: 2,
            kind: CsvErrorKind::InvalidUtf8
        }
    );
    assert_eq!(reject(b"\xff").line, 1);
    assert_eq!(reject(b"a\n\nb\xc3").line, 3);
}

#[test]
fn more_rows_than_the_sheet_holds_names_the_first_row_past_the_limit() {
    // One empty row per line: row 1 048 577 is the first one past the limit.
    let text = "\n".repeat(1_048_577);
    assert_eq!(
        reject(text.as_bytes()),
        CsvError {
            line: 1_048_577,
            kind: CsvErrorKind::TooManyRows
        }
    );
}

#[test]
fn more_columns_than_the_sheet_holds_names_the_row() {
    // 16 385 fields on line 3: field 16 385 is the first one past the limit.
    let mut text = String::from("a\nb\n");
    text.push_str(&",".repeat(16_384));
    text.push('\n');
    assert_eq!(
        reject(text.as_bytes()),
        CsvError {
            line: 3,
            kind: CsvErrorKind::TooManyColumns
        }
    );
}

#[test]
fn a_text_over_the_length_limit_names_its_line() {
    let text = format!("a\n{}\n", "x".repeat(32_768));
    assert_eq!(
        reject(text.as_bytes()),
        CsvError {
            line: 2,
            kind: CsvErrorKind::TextTooLong
        }
    );
}

#[test]
fn more_populated_cells_than_the_limit_names_the_cell_that_goes_over() {
    let limits = ReadLimits {
        cells: 2,
        ..ReadLimits::default()
    };
    assert_eq!(
        reject_with(b"a,b\nc\n", &limits),
        CsvError {
            line: 2,
            kind: CsvErrorKind::TooManyCells
        }
    );
}

#[test]
fn an_input_over_the_byte_limit_is_refused_at_line_one() {
    let limits = ReadLimits {
        input_bytes: 3,
        ..ReadLimits::default()
    };
    assert_eq!(
        reject_with(b"abcd", &limits),
        CsvError {
            line: 1,
            kind: CsvErrorKind::InputTooLarge
        }
    );
}
