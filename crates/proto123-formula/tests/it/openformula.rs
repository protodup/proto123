use proto123_formula::{
    Construct, Expr, Formula, OfError, ProtectedFormula, SheetRef, SheetSpan, parse_of, print_of,
};

/// Canonical text for the same expression, parsed by the canonical grammar.
fn canonical_expr(canonical_body: &str) -> Expr {
    Formula::parse(canonical_body).unwrap().expr
}

/// Every row of contracts/formula-grammar.md §4, in both directions: the body reads to the
/// expected expression, and the expression prints back to the same body.
#[test]
fn contract_table_reads_and_prints_both_ways() {
    let table = [
        ("[.A1]", "A1"),
        ("[.$A$1]", "$A$1"),
        ("[.A1:.B10]", "A1:B10"),
        ("[Sheet2.A1]", "Sheet2!A1"),
        ("['Costs 2026'.B2]", "'Costs 2026'!B2"),
        ("['It''s'.A1]", "'It''s'!A1"),
        ("[$Sheet2.A1]", "$Sheet2!A1"),
        ("[$'Costs 2026'.B2]", "$'Costs 2026'!B2"),
        ("[S.A1:.B2]", "S!A1:B2"),
        ("[Jan.B2:Mar.C4]", "Jan:Mar!B2:C4"),
        ("[Jan.B2:Mar.B2]", "Jan:Mar!B2"),
    ];
    for (of, canonical) in table {
        let read = parse_of(of).unwrap_or_else(|e| panic!("{of} should read: {e:?}"));
        assert_eq!(read, canonical_expr(canonical), "read of {of}");
        assert_eq!(print_of(&read), of, "print of {of}");
    }
}

#[test]
fn functions_strings_booleans_and_errors_in_openformula() {
    assert_eq!(
        parse_of("SUM([.A1];[.B1])").unwrap(),
        canonical_expr("SUM(A1,B1)")
    );
    assert_eq!(parse_of("NOW()").unwrap(), canonical_expr("NOW()"));
    assert_eq!(
        parse_of("\"a\"\"b\"").unwrap(),
        canonical_expr("\"a\"\"b\"")
    );
    assert_eq!(parse_of("TRUE").unwrap(), canonical_expr("TRUE"));
    assert_eq!(parse_of("TRUE()").unwrap(), canonical_expr("TRUE"));
    assert_eq!(parse_of("FALSE()").unwrap(), canonical_expr("FALSE"));
    assert_eq!(parse_of("#DIV/0!").unwrap(), canonical_expr("#DIV/0!"));
    assert_eq!(
        parse_of("[.#REF!]").unwrap(),
        Expr::ErrorLit(proto123_value::ErrorKind::Ref)
    );
    assert_eq!(
        parse_of("[#REF!]").unwrap(),
        Expr::ErrorLit(proto123_value::ErrorKind::Ref)
    );
}

#[test]
fn operators_read_with_the_canonical_precedence() {
    assert_eq!(parse_of("1+2&3").unwrap(), canonical_expr("1+2&3"));
    assert_eq!(parse_of("2^50%").unwrap(), canonical_expr("2^50%"));
    assert_eq!(parse_of("1<>2").unwrap(), canonical_expr("1<>2"));
}

#[test]
fn a_range_end_without_a_sheet_uses_the_start_sheet() {
    let read = parse_of("[S.A1:.B2]").unwrap();
    assert_eq!(
        read,
        Expr::Range {
            sheet: Some(SheetSpan::One(SheetRef {
                name: "S".to_owned(),
                abs: false,
            })),
            start: proto123_coord::RefAddr::parse("A1").unwrap(),
            end: proto123_coord::RefAddr::parse("B2").unwrap(),
        }
    );
}

#[test]
fn unsupported_constructs_are_named() {
    let cases = [
        ("[.A1]~[.B1]", Construct::Union),
        ("[.A1]![.B1]", Construct::Intersection),
        ("{1;2}", Construct::InlineArray),
        ("SUM([.A:.A])", Construct::WholeAxis),
        ("SUM([.1:.1])", Construct::WholeAxis),
        ("MyName+1", Construct::NamedExpression),
        ("['file:x.ods'#$Sheet1.A1]", Construct::ExternalDocument),
        ("#N/A", Construct::Other),
    ];
    for (body, construct) in cases {
        assert_eq!(
            parse_of(body),
            Err(OfError::Unsupported(construct)),
            "{body}"
        );
    }
}

#[test]
fn malformed_text_is_a_syntax_error() {
    for body in ["SUM(", "[.A1", "\"open", "1+", "@SUM(1)", "$A$1"] {
        assert_eq!(parse_of(body), Err(OfError::Syntax), "{body}");
    }
}

/// Round trip (SC-014): every expression the canonical parser produces for these formulas
/// prints to OpenFormula and reads back equal.
#[test]
fn round_trip_over_the_canonical_corpus() {
    let corpus = [
        "A1+B2*C3",
        "-2^2",
        "2^3^2",
        "-50%",
        "2^50%",
        "1+2&3",
        "1<2=TRUE",
        "\"a\"\"b\"&1",
        "SUM(A1:B3,5,TRUE)",
        "NOW()",
        "F.DIST(1)",
        "#REF!+1",
        "Sheet2!A1",
        "'Costs 2026'!B2*2",
        "'It''s'!A1",
        "$Sheet2!A1",
        "Jan:Mar!B2",
        "Jan:Mar!B2:C4",
        "SUM(Jan:Mar!B2)",
        "Sheet1!A1:B2",
        "'A1'!B2",
        "'TRUE'!A1",
        "Março!A1",
    ];
    for body in corpus {
        let expr = canonical_expr(body);
        let printed = print_of(&expr);
        assert_eq!(
            parse_of(&printed).unwrap(),
            expr,
            "round trip of {body} via {printed}"
        );
    }
}

#[test]
fn protected_formula_keeps_its_source_and_shows_name_error() {
    let protected = ProtectedFormula::new("of:=[.A1]~[.B1]".to_owned()).unwrap();
    assert_eq!(protected.source(), "of:=[.A1]~[.B1]");
    assert_eq!(protected.formula_bar_text(), "=[.A1]~[.B1]");
    assert_eq!(
        protected.value(),
        proto123_value::Value::Error(proto123_value::ErrorKind::Name)
    );
    assert!(ProtectedFormula::new("=A1".to_owned()).is_none());
}

#[test]
fn logical_constants_print_as_empty_calls_in_openformula() {
    for (expr, body) in [
        (canonical_expr("TRUE"), "TRUE()"),
        (canonical_expr("FALSE"), "FALSE()"),
    ] {
        assert_eq!(print_of(&expr), body);
        assert_eq!(parse_of(&print_of(&expr)).unwrap(), expr);
    }
}

#[test]
fn if_concatenate_and_logical_arithmetic_round_trip_through_openformula() {
    for body in [
        "IF(A1=0,B1,\"\")",
        "IF(A1>5,\"big\")",
        "IF(A1>10,\"high\",IF(A1>5,\"mid\",\"low\"))",
        "CONCATENATE(A1,\" - \",B1)",
        "FALSE()+1",
        "TRUE()+1",
    ] {
        let expr = canonical_expr(body);
        let printed = print_of(&expr);
        assert_eq!(
            parse_of(&printed).unwrap(),
            expr,
            "round trip of {body} via {printed}"
        );
    }
}

#[test]
fn if_and_concatenate_print_with_openformula_separators() {
    assert_eq!(
        print_of(&canonical_expr("IF(A1=0,B1,\"\")")),
        "IF([.A1]=0;[.B1];\"\")"
    );
    assert_eq!(
        print_of(&canonical_expr("CONCATENATE(A1,\" - \",B1)")),
        "CONCATENATE([.A1];\" - \";[.B1])"
    );
}
