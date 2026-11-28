//! `.xlsx` flavour of the formula grammar (contracts/formula-grammar.md §2, research R15).
use proto123_formula::{Expr, Flavour, Formula, ParseError, ParseErrorKind, SheetRef, SheetSpan};

fn xlsx(body: &str) -> Result<Formula, ParseError> {
    Formula::parse(body, Flavour::Xlsx)
}

fn canon(body: &str) -> String {
    xlsx(body).expect("parses").canonical
}

#[test]
fn future_function_prefixes_are_removed() {
    assert_eq!(canon("_xlfn.XLOOKUP(A1)"), "=XLOOKUP(A1)");
    assert_eq!(canon("_xlws.FILTER(A1:A3)"), "=FILTER(A1:A3)");
    assert_eq!(canon("_xludf.MYFUNC(1,2)"), "=MYFUNC(1,2)");
}

#[test]
fn quoted_span_is_a_range_across_sheets() {
    let f = xlsx("'Jan:Mar'!B2").expect("parses");
    assert_eq!(
        f.expr,
        Expr::Ref {
            sheet: Some(SheetSpan::Across(
                SheetRef {
                    name: "Jan".to_owned(),
                    abs: false
                },
                SheetRef {
                    name: "Mar".to_owned(),
                    abs: false
                },
            )),
            at: proto123_coord::RefAddr::parse("B2").expect("ref"),
        }
    );
    assert_eq!(canon("'Jan:Mar'!B2"), "=Jan:Mar!B2");
}

#[test]
fn quoted_names_without_a_colon_stay_single_sheets() {
    assert_eq!(canon("'Costs 2026'!B2*2"), "='Costs 2026'!B2*2");
}

#[test]
fn constructs_without_a_proto123_form_are_untranslatable() {
    for body in [
        "[Table1]",
        "[1]Sheet1!A1",
        "{1,2}",
        "TOTAL",
        "A:A",
        "1:1",
        "#N/A",
    ] {
        let err = xlsx(body).expect_err(body);
        assert_eq!(err.kind, ParseErrorKind::Untranslatable, "{body}");
    }
}

#[test]
fn space_intersection_is_a_parse_failure() {
    assert!(xlsx("A1 B1").is_err());
}

#[test]
fn the_five_error_literals_still_parse() {
    assert_eq!(canon("#DIV/0!+1"), "=#DIV/0!+1");
    assert_eq!(canon("#NAME?"), "=#NAME?");
}

#[test]
fn canonical_flavour_rejects_the_xlsx_only_forms() {
    assert!(Formula::parse("_xlfn.X(1)", Flavour::Canonical).is_ok());
    assert!(Formula::parse("[Table1]", Flavour::Canonical).is_err());
}
