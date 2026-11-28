//! `.expect` parser (T126; corpus/README.md, contracts/corpus-and-xtask.md §1): every line kind,
//! comments, quoted sheet names, escapes, and a clear error naming the line for malformed input.

use proto123_engine::left_out_label;
use proto123_model::Alignment;
use proto123_package::LeftOut;
use proto123_testkit::expect::{ExpectCell, Shown, TypedKind, Want, Warning, parse};
use proto123_value::ErrorKind;
use std::collections::BTreeSet;

/// The serial day count of 2026-11-27 (days since 1899-12-30), computed independently.
const SERIAL_2026_11_27: f64 = 46_353.0;

fn cell(sheet: &str, addr: proto123_coord::CellAddr, want: Want) -> ExpectCell {
    ExpectCell {
        sheet: sheet.to_owned(),
        addr,
        want,
    }
}

fn addr(text: &str) -> proto123_coord::CellAddr {
    let split = text.find(|c: char| c.is_ascii_digit()).expect("digits");
    let col = proto123_coord::letters_to_col(&text[..split]).expect("column");
    let row: u32 = text[split..].parse().expect("row");
    proto123_coord::CellAddr::new(col, row - 1).expect("address")
}

#[test]
fn every_line_kind_parses_to_its_values() {
    let text = r#"
# A comment line, then every line kind.
sheets Income, 'Costs 2026', Summary
cell Income!A1 number 1.5
cell Income!B2 text right "Total"
cell Income!C2 bool TRUE
cell Income!C3 formula "=SUM(A1:A10)" -> number 55
cell Income!D4 typed date 2026-11-27
cell Income!D5 typed datetime 2026-11-27T10:30
cell Income!D6 typed time 0.4375
cell Income!D7 typed percent 0.25
cell Summary!A1 protected "of:=[.A1]~[.B1]" -> error #NAME?
cell Summary!A2 formula "=#DIV/0!" -> error #DIV/0!
cell Summary!A3 text center "centred"
warning left-out "comments, hidden rows, columns, or sheets" protected 1 values 2 csv-unparsed 0
"#;
    let parsed = parse(text).expect("parses");

    assert_eq!(
        parsed.sheets,
        Some(vec![
            "Income".to_owned(),
            "Costs 2026".to_owned(),
            "Summary".to_owned()
        ])
    );
    assert_eq!(
        parsed.cells,
        vec![
            cell("Income", addr("A1"), Want::Number(1.5)),
            cell(
                "Income",
                addr("B2"),
                Want::Text {
                    align: Alignment::Right,
                    text: "Total".to_owned()
                }
            ),
            cell("Income", addr("C2"), Want::Bool(true)),
            cell(
                "Income",
                addr("C3"),
                Want::Formula {
                    source: "=SUM(A1:A10)".to_owned(),
                    shown: Shown::Number(55.0)
                }
            ),
            cell(
                "Income",
                addr("D4"),
                Want::Typed {
                    kind: TypedKind::Date,
                    value: SERIAL_2026_11_27
                }
            ),
            cell(
                "Income",
                addr("D5"),
                Want::Typed {
                    kind: TypedKind::DateTime,
                    value: SERIAL_2026_11_27 + 0.4375
                }
            ),
            cell(
                "Income",
                addr("D6"),
                Want::Typed {
                    kind: TypedKind::Time,
                    value: 0.4375
                }
            ),
            cell(
                "Income",
                addr("D7"),
                Want::Typed {
                    kind: TypedKind::Percent,
                    value: 0.25
                }
            ),
            cell(
                "Summary",
                addr("A1"),
                Want::Protected {
                    source: "of:=[.A1]~[.B1]".to_owned(),
                    shown: Shown::Error(ErrorKind::Name)
                }
            ),
            cell(
                "Summary",
                addr("A2"),
                Want::Formula {
                    source: "=#DIV/0!".to_owned(),
                    shown: Shown::Error(ErrorKind::Div0)
                }
            ),
            cell(
                "Summary",
                addr("A3"),
                Want::Text {
                    align: Alignment::Center,
                    text: "centred".to_owned()
                }
            ),
        ]
    );
    let expected_left_out: BTreeSet<LeftOut> = [LeftOut::Comments, LeftOut::HiddenContent]
        .into_iter()
        .collect();
    assert_eq!(
        parsed.warning,
        Some(Warning {
            left_out: expected_left_out,
            protected: 1,
            values: 2,
            csv_unparsed: 0,
        })
    );
}

#[test]
fn a_hash_in_text_is_not_a_comment_and_an_empty_warning_is_allowed() {
    let text = "cell S!A1 text left \"# not a comment\"\nwarning left-out \"\" protected 0 values 0 csv-unparsed 0\n";
    let parsed = parse(text).expect("parses");
    assert_eq!(
        parsed.cells[0].want,
        Want::Text {
            align: Alignment::Left,
            text: "# not a comment".to_owned()
        }
    );
    let warning = parsed.warning.expect("warning");
    assert!(warning.left_out.is_empty());
    assert_eq!(parsed.sheets, None, "sheets is optional");
}

#[test]
fn quoted_sheet_names_and_string_escapes_round_trip_their_text() {
    let text = r#"cell 'Costs 2026'!A1 text left "a \"b\", c"
cell Notes!B21 text left "line one\nline two\tend"
"#;
    let parsed = parse(text).expect("parses");
    assert_eq!(parsed.cells[0].sheet, "Costs 2026");
    assert_eq!(
        parsed.cells[0].want,
        Want::Text {
            align: Alignment::Left,
            text: "a \"b\", c".to_owned()
        }
    );
    assert_eq!(
        parsed.cells[1].want,
        Want::Text {
            align: Alignment::Left,
            text: "line one\nline two\tend".to_owned()
        }
    );
}

#[test]
fn a_warning_label_is_matched_whole_so_its_commas_are_not_separators() {
    let text = "warning left-out \"hidden rows, columns, or sheets, merged cells\" protected 0 values 0 csv-unparsed 0\n";
    let warning = parse(text).expect("parses").warning.expect("warning");
    assert_eq!(
        warning.left_out,
        [LeftOut::HiddenContent, LeftOut::MergedCells]
            .into_iter()
            .collect::<BTreeSet<_>>()
    );
    assert_eq!(
        left_out_label(LeftOut::HiddenContent),
        "hidden rows, columns, or sheets"
    );
}

#[test]
fn malformed_lines_are_rejected_naming_their_line() {
    let cases: [(&str, usize, &str); 9] = [
        (
            "sheets Income\ncell Income!A1 number abc\n",
            2,
            "not a number",
        ),
        (
            "sheets Income\n\ncell Income!A1 flavour 2\n",
            3,
            "unknown value kind",
        ),
        ("cell Income!A1 text middle \"x\"\n", 1, "unknown alignment"),
        ("cell Income!A1 text left \"open\n", 1, "unterminated"),
        (
            "cell Income!A1 text left \"bad \\q\"\n",
            1,
            "unknown escape",
        ),
        ("cell Income!Z0 number 1\n", 1, "not a cell address"),
        (
            "cell Income!A1 typed date 2026-02-30\n",
            1,
            "not a valid ISO date",
        ),
        ("cell Income!A1 number 1 extra\n", 1, "unexpected text"),
        (
            "warning left-out \"moons\" protected 0 values 0 csv-unparsed 0\n",
            1,
            "unknown left-out label",
        ),
    ];
    for (text, line, message) in cases {
        let error = parse(text).expect_err(text);
        assert_eq!(error.line, line, "{text:?}");
        assert!(
            error.message.contains(message),
            "{text:?}: {}",
            error.message
        );
        assert!(
            error
                .to_string()
                .starts_with(&format!("expect line {line}:"))
        );
    }
}

#[test]
fn a_warning_needs_all_three_counts() {
    let error = parse("warning left-out \"\" protected 0 values 0\n").expect_err("missing count");
    assert_eq!(error.line, 1);
    assert!(error.message.contains("csv-unparsed"), "{}", error.message);
}

#[test]
fn every_committed_expect_file_parses() {
    let valid = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/valid");
    let mut count = 0;
    for entry in std::fs::read_dir(&valid).expect("corpus/valid") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|ext| ext == "expect") {
            let text = std::fs::read_to_string(&path).expect("readable");
            if let Err(error) = parse(&text) {
                panic!("{}: {error}", path.display());
            }
            count += 1;
        }
    }
    assert!(
        count >= 6,
        "the committed corpus has its .expect files ({count})"
    );
}

#[test]
fn every_committed_valid_fixture_loads_as_its_expect_file_says() {
    use proto123_package::Loaded;
    use proto123_testkit::expect::check;
    let valid = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/valid");
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(&valid).expect("corpus/valid") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|ext| ext != "expect") {
            continue;
        }
        let fixture = path.with_extension("");
        let name = fixture
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&path).expect("readable");
        let expect = parse(&text).expect("parses");
        let bytes = std::fs::read(&fixture).expect("fixture");
        let decoded = match proto123_engine::files::decode(&name, &bytes) {
            Ok(decoded) => decoded,
            Err(error) => {
                failures.push(format!("{name}: does not load: {error:?}"));
                continue;
            }
        };
        let loaded = Loaded {
            workbook: decoded.workbook,
            report: decoded.report,
        };
        for problem in check(&expect, &loaded) {
            failures.push(format!("{name}: {problem}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
