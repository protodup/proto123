use proto123_formula::{Expr, Formula, ParseErrorKind, SheetRef, SheetSpan};

fn canon(body: &str) -> String {
    Formula::parse(body).expect("parses").canonical
}

fn parse(body: &str) -> Result<Formula, proto123_formula::ParseError> {
    Formula::parse(body)
}

#[test]
fn canonical_upper_cases_names_and_uses_commas() {
    assert_eq!(canon("sum(a1;a2)"), "=SUM(A1,A2)");
    assert_eq!(canon("sum(A1:b3)"), "=SUM(A1:B3)");
    assert_eq!(canon("$a$1"), "=$A$1");
}

#[test]
fn minimal_parentheses_keep_required_grouping() {
    assert_eq!(canon("(A1+B1)*C1"), "=(A1+B1)*C1");
    assert_eq!(canon("A1-(B1-C1)"), "=A1-(B1-C1)");
    assert_eq!(canon("(A1-B1)-C1"), "=A1-B1-C1");
    assert_eq!(canon("A1+(B1*C1)"), "=A1+B1*C1");
    assert_eq!(canon("2^(3^2)"), "=2^(3^2)");
    assert_eq!(canon("(2^3)^2"), "=2^3^2");
}

#[test]
fn round_trip_on_a_table_of_formulas() {
    let table = [
        "=SUM(A1:A2)",
        "=A1-(B1-C1)",
        "=-2^2",
        "=2^3^2",
        "=(A1+B1)*C1/2",
        "=AVERAGE(A1:B3,5,TRUE)",
        "=10/B1",
        "=SUMM(A1:A3)",
        "=#REF!+1",
        "=-(A1+B1)",
        "=A1--B1",
        "=\"a\"\"b\"&1",
        "=1+2&3",
        "=1<2=TRUE",
        "=-50%",
        "=2^50%",
        "=Jan:Mar!B2:C4",
        "='Costs 2026'!B2*2",
        "=$Sheet2!A1",
        "=SUM(Jan:Mar!B2)",
    ];
    for text in table {
        let first = parse(text.trim_start_matches('=')).expect("parses");
        let second = parse(first.canonical.trim_start_matches('=')).expect("reparses");
        assert_eq!(first.expr, second.expr, "round trip of {text}");
        assert_eq!(
            first.canonical, second.canonical,
            "stable canonical of {text}"
        );
    }
}

#[test]
fn at_shorthand_is_accepted_for_functions_only() {
    assert_eq!(canon("@SUM(A1)"), "=SUM(A1)");
    assert!(parse("@A1").is_err());
}

#[test]
fn literals_and_bare_names() {
    assert_eq!(canon("true"), "=TRUE");
    assert!(matches!(parse("1.5E3").unwrap().expr, Expr::Number(n) if n == 1500.0));
    assert!(matches!(parse("TOTAL").unwrap().expr, Expr::ErrorLit(_)));
}

#[test]
fn out_of_grid_reference_is_ref_error_not_syntax_error() {
    let f = parse("XFE1+1").expect("parses");
    assert!(matches!(f.expr, Expr::Binary(_, _, _)));
    assert_eq!(canon("XFE1"), "=#REF!");
}

#[test]
fn unclosed_paren_reports_position_and_kind() {
    let err = parse("SUM(A1:").unwrap_err();
    assert_eq!(err.kind, ParseErrorKind::UnexpectedEnd);
    let err = parse("SUM(A1").unwrap_err();
    assert_eq!(err.kind, ParseErrorKind::UnclosedParen);
    assert_eq!(err.pos, 6);
}

#[test]
fn length_and_depth_limits_are_enforced() {
    let long = "1+".repeat(5_000) + "1";
    assert_eq!(parse(&long).unwrap_err().kind, ParseErrorKind::TooLong);
    let deep = "(".repeat(300) + "1" + &")".repeat(300);
    assert_eq!(parse(&deep).unwrap_err().kind, ParseErrorKind::TooDeep);
    let many_open = "(".repeat(100_000);
    assert!(parse(&many_open).is_err());
}

// ---- Spec 002 grammar (contracts/formula-grammar.md §1) ----

#[test]
fn string_literals_double_their_quotes() {
    let f = parse("\"a\"\"b\"").unwrap();
    assert_eq!(f.expr, Expr::Text("a\"b".to_owned()));
    assert_eq!(f.canonical, "=\"a\"\"b\"");
    assert!(parse("\"open").is_err());
}

#[test]
fn string_literals_are_bounded_by_the_formula_length_limit() {
    // The formula length cap (8,192) is below the 32,767 text limit, so an over-long literal
    // is caught by the length check before the literal check can see it.
    let at_cap = format!("\"{}\"", "a".repeat(8_190));
    assert!(parse(&at_cap).is_ok());
    let over_cap = format!("\"{}\"", "a".repeat(8_200));
    assert_eq!(parse(&over_cap).unwrap_err().kind, ParseErrorKind::TooLong);
}

#[test]
fn precedence_examples_from_the_contract() {
    assert_eq!(canon("-2^2"), "=-2^2");
    assert_eq!(canon("2^3^2"), "=2^3^2");
    assert_eq!(canon("-50%"), "=-50%");
    assert_eq!(canon("2^50%"), "=2^50%");
    assert_eq!(canon("1+2&3"), "=1+2&3");
    assert_eq!(canon("1<2=TRUE"), "=1<2=TRUE");
    // Left-associative: `1<2=TRUE` is `(1<2)=TRUE`, not `1<(2=TRUE)`.
    assert_eq!(canon("1<(2=TRUE)"), "=1<(2=TRUE)");
}

#[test]
fn comparison_and_concatenation_operators_parse() {
    assert_eq!(canon("A1<>B1"), "=A1<>B1");
    assert_eq!(canon("A1<=B1"), "=A1<=B1");
    assert_eq!(canon("A1>=B1"), "=A1>=B1");
    assert_eq!(canon("A1>B1"), "=A1>B1");
    assert_eq!(canon("A1&B1"), "=A1&B1");
}

#[test]
fn dotted_and_zero_argument_calls() {
    assert_eq!(canon("now()"), "=NOW()");
    assert_eq!(canon("f.dist(1)"), "=F.DIST(1)");
}

fn sheet(name: &str, abs: bool) -> SheetRef {
    SheetRef {
        name: name.to_owned(),
        abs,
    }
}

#[test]
fn sheet_prefixes_parse_to_their_sheet_part() {
    let f = parse("Sheet2!A1").unwrap();
    assert!(matches!(
        f.expr,
        Expr::Ref { sheet: Some(SheetSpan::One(ref s)), .. } if *s == sheet("Sheet2", false)
    ));
    let f = parse("'Costs 2026'!B2").unwrap();
    assert!(matches!(
        f.expr,
        Expr::Ref { sheet: Some(SheetSpan::One(ref s)), .. } if *s == sheet("Costs 2026", false)
    ));
    let f = parse("$Sheet2!A1").unwrap();
    assert!(matches!(
        f.expr,
        Expr::Ref { sheet: Some(SheetSpan::One(ref s)), .. } if *s == sheet("Sheet2", true)
    ));
    let f = parse("'It''s'!A1").unwrap();
    assert!(matches!(
        f.expr,
        Expr::Ref { sheet: Some(SheetSpan::One(ref s)), .. } if *s == sheet("It's", false)
    ));
    let f = parse("Março!A1").unwrap();
    assert!(matches!(
        f.expr,
        Expr::Ref { sheet: Some(SheetSpan::One(ref s)), .. } if *s == sheet("Março", false)
    ));
}

#[test]
fn span_across_sheets_parses_for_ranges_and_single_cells() {
    let range = parse("Jan:Mar!B2:C4").unwrap();
    assert!(matches!(
        range.expr,
        Expr::Range { sheet: Some(SheetSpan::Across(ref a, ref b)), .. }
            if *a == sheet("Jan", false) && *b == sheet("Mar", false)
    ));
    let cell = parse("Jan:Mar!B2").unwrap();
    assert!(matches!(
        cell.expr,
        Expr::Ref {
            sheet: Some(SheetSpan::Across(_, _)),
            ..
        }
    ));
    let on_one = parse("Sheet1!A1:B2").unwrap();
    assert!(matches!(
        on_one.expr,
        Expr::Range {
            sheet: Some(SheetSpan::One(_)),
            ..
        }
    ));
}

#[test]
fn a_range_has_one_sheet_part() {
    assert!(parse("Sheet1!A1:Sheet2!B2").is_err());
}

#[test]
fn canonical_printing_quotes_names_that_need_it() {
    assert_eq!(canon("'A1'!B2"), "='A1'!B2");
    assert_eq!(canon("'TRUE'!A1"), "='TRUE'!A1");
    assert_eq!(canon("'Costs 2026'!B2"), "='Costs 2026'!B2");
    assert_eq!(canon("Sheet_1.x!A1"), "=Sheet_1.x!A1");
    assert_eq!(canon("'It''s'!A1"), "='It''s'!A1");
    assert_eq!(canon("'Março'!A1"), "='Março'!A1");
    assert_eq!(canon("$Sheet2!A1"), "=$Sheet2!A1");
}

#[test]
fn sheet_forms_round_trip_through_canonical_text() {
    for body in [
        "'Costs 2026'!B2*2",
        "Jan:Mar!B2:C4",
        "SUM(Jan:Mar!B2)",
        "'A1'!B2+'TRUE'!A1",
        "$'Costs 2026'!B2",
    ] {
        let first = parse(body).unwrap();
        let second = parse(first.canonical.trim_start_matches('=')).unwrap();
        assert_eq!(first.expr, second.expr, "round trip of {body}");
    }
}

#[test]
fn empty_logical_calls_parse_to_the_constants() {
    for body in ["TRUE()", "true()", "FALSE( )", "@FALSE()", "false()"] {
        let expr = parse(body).unwrap().expr;
        assert!(
            matches!(expr, proto123_formula::Expr::Bool(_)),
            "{body} should parse to a Bool constant, got {expr:?}"
        );
        let bare = if body.to_ascii_uppercase().contains("TRUE") {
            "TRUE"
        } else {
            "FALSE"
        };
        assert_eq!(
            expr,
            parse(bare).unwrap().expr,
            "{body} equals the bare constant"
        );
    }
    assert_eq!(canon("FALSE()"), "=FALSE");
    assert_eq!(canon("TRUE()"), "=TRUE");
}

#[test]
fn logical_names_with_arguments_stay_calls() {
    let expr = parse("TRUE(1)").unwrap().expr;
    assert!(
        matches!(&expr, proto123_formula::Expr::Call { name, .. } if name == "TRUE"),
        "TRUE(1) should stay a call, got {expr:?}"
    );
}
