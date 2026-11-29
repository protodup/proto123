use crate::book::{Book, HOST};
use proto123_coord::CellRange;
use proto123_formula::{Formula, RefTarget, evaluate};
use proto123_value::{ErrorKind, MAX_TEXT, Value};

fn run(body: &str, book: &Book) -> Value {
    evaluate(&Formula::parse(body).unwrap().expr, HOST, book)
}

fn num(n: f64) -> Value {
    Value::Number(n)
}

fn text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn err(kind: ErrorKind) -> Value {
    Value::Error(kind)
}

#[test]
fn arithmetic_operators_and_precedence() {
    let s = Book::single();
    assert_eq!(run("2+3*4", &s), num(14.0));
    assert_eq!(run("(2+3)*4", &s), num(20.0));
    assert_eq!(run("-2^2", &s), num(4.0));
    assert_eq!(run("2^3^2", &s), num(64.0));
    assert_eq!(run("10/4", &s), num(2.5));
    assert_eq!(run("+5", &s), num(5.0));
}

#[test]
fn empty_and_bool_operands_coerce() {
    let s = Book::single().on_host("A1", Value::Bool(true));
    assert_eq!(run("A1+B1", &s), num(1.0));
    assert_eq!(run("TRUE*4", &s), num(4.0));
    assert_eq!(run("C1", &s), num(0.0));
}

#[test]
fn aggregates_over_ranges_skip_text_empty_and_bool() {
    let s = Book::single()
        .on_host("A1", num(120.0))
        .on_host("A2", num(80.0))
        .on_host("A3", text("note"))
        .on_host("A4", Value::Bool(true));
    assert_eq!(run("SUM(A1:A4)", &s), num(200.0));
    assert_eq!(run("COUNT(A1:A4)", &s), num(2.0));
    assert_eq!(run("AVERAGE(A1:A2)", &s), num(100.0));
    assert_eq!(run("MIN(A1:A2)", &s), num(80.0));
    assert_eq!(run("MAX(A1:A2,500)", &s), num(500.0));
}

#[test]
fn aggregates_mix_direct_args_and_ranges() {
    let s = Book::single().on_host("A1", num(1.0));
    assert_eq!(run("SUM(A1,2,TRUE)", &s), num(4.0));
}

#[test]
fn direct_text_argument_is_value_error() {
    let s = Book::single().on_host("A1", text("x"));
    assert_eq!(run("SUM(A1)", &s), err(ErrorKind::Value));
    // Inside a range the same text is skipped, not an error.
    assert_eq!(run("SUM(A1:A1)", &s), num(0.0));
}

#[test]
fn unknown_function_is_name_error() {
    assert_eq!(run("SUMM(1)", &Book::single()), err(ErrorKind::Name));
}

#[test]
fn formula_reading_empty_is_zero_at_top_level() {
    assert_eq!(run("A1", &Book::single()), num(0.0));
}

#[test]
fn references_list_cells_and_ranges() {
    let f = Formula::parse("SUM(A1:A2)+B3").unwrap();
    let targets: Vec<RefTarget> = f.references().iter().map(|r| r.target).collect();
    assert_eq!(
        targets,
        vec![
            RefTarget::Range(CellRange::parse("A1:A2").unwrap()),
            RefTarget::Cell(proto123_coord::RefAddr::parse("B3").unwrap().addr),
        ]
    );
}

#[test]
fn division_by_an_empty_cell_is_div0() {
    let s = Book::single().on_host("B1", Value::Empty);
    assert_eq!(run("10/B1", &s), err(ErrorKind::Div0));
}

#[test]
fn arithmetic_on_text_is_value_error() {
    let s = Book::single().on_host("A1", text("abc"));
    assert_eq!(run("A1+1", &s), err(ErrorKind::Value));
}

#[test]
fn first_error_left_to_right_wins() {
    let s = Book::single();
    assert_eq!(run("#REF!+#DIV/0!", &s), err(ErrorKind::Ref));
    assert_eq!(run("#NAME?*A1+#VALUE!", &s), err(ErrorKind::Name));
}

#[test]
fn average_and_aggregates_over_nothing() {
    let s = Book::single();
    assert_eq!(run("AVERAGE(A1:A3)", &s), err(ErrorKind::Div0));
    assert_eq!(run("SUM(A1:A3)", &s), num(0.0));
    assert_eq!(run("MIN(A1:A3)", &s), num(0.0));
    assert_eq!(run("COUNT(A1:A3)", &s), num(0.0));
}

#[test]
fn overflow_to_infinity_is_value_error() {
    assert_eq!(run("10^400", &Book::single()), err(ErrorKind::Value));
}

#[test]
fn error_inside_a_range_spreads_to_the_aggregate() {
    let s = Book::single()
        .on_host("A1", num(1.0))
        .on_host("A2", err(ErrorKind::Div0));
    assert_eq!(run("SUM(A1:A2)", &s), err(ErrorKind::Div0));
}

// ---- Spec 002 additions (contracts/formula-grammar.md §3) ----

#[test]
fn quickstart_exact_values() {
    let s = Book::single();
    assert_eq!(run("\"a\"&1", &s), text("a1"));
    assert_eq!(run("1+2&3", &s), text("33"));
    assert_eq!(run("\"A\"=\"a\"", &s), Value::Bool(true));
    assert_eq!(run("1<\"a\"", &s), Value::Bool(true));
    assert_eq!(run("\"a\"<TRUE", &s), Value::Bool(true));
    assert_eq!(run("50%", &s), num(0.5));
    assert_eq!(run("-50%", &s), num(-0.5));
    assert_eq!(run("2^50%", &s), num(2f64.powf(0.5)));
    assert_eq!(run("NOW()", &s), err(ErrorKind::Name));
}

#[test]
fn empty_compares_as_zero_against_numbers_and_empty_text_against_text() {
    let s = Book::single();
    assert_eq!(run("C1=0", &s), Value::Bool(true));
    assert_eq!(run("C1=\"\"", &s), Value::Bool(true));
    assert_eq!(run("C1=C2", &s), Value::Bool(true));
}

#[test]
fn bool_orders_false_before_true_and_types_rank_number_text_bool() {
    let s = Book::single();
    assert_eq!(run("FALSE<TRUE", &s), Value::Bool(true));
    assert_eq!(run("TRUE<>FALSE", &s), Value::Bool(true));
    assert_eq!(run("5<\"5\"", &s), Value::Bool(true));
    assert_eq!(run("\"zzz\"<TRUE", &s), Value::Bool(true));
}

#[test]
fn leftmost_error_wins_for_the_new_operators() {
    let s = Book::single();
    assert_eq!(run("#REF!&#DIV/0!", &s), err(ErrorKind::Ref));
    assert_eq!(run("#REF!=#DIV/0!", &s), err(ErrorKind::Ref));
    assert_eq!(run("1<#VALUE!", &s), err(ErrorKind::Value));
    assert_eq!(run("#DIV/0!%", &s), err(ErrorKind::Div0));
}

#[test]
fn missing_sheet_is_ref_error() {
    assert_eq!(run("Missing!A1", &Book::single()), err(ErrorKind::Ref));
}

#[test]
fn reference_across_sheets_needs_one_value_so_it_is_value_error() {
    let s = Book::new(&["Jan", "Feb", "Mar"]).put("Feb", "B2", num(5.0));
    assert_eq!(run("Jan:Mar!B2", &s), err(ErrorKind::Value));
}

#[test]
fn sum_across_sheets_visits_each_sheet_in_tab_order() {
    let s = Book::new(&["Jan", "Feb", "Mar"])
        .put("Jan", "B2", num(1.0))
        .put("Feb", "B2", num(10.0))
        .put("Mar", "B2", num(100.0))
        .put("Feb", "B3", num(1000.0));
    assert_eq!(run("SUM(Jan:Mar!B2)", &s), num(111.0));
    // The span is normalized: reversed ends give the same sheets in tab order.
    assert_eq!(run("SUM(Mar:Jan!B2)", &s), num(111.0));
    assert_eq!(run("SUM(Jan:Mar!B2:B3)", &s), num(1111.0));
}

#[test]
fn concatenation_past_the_text_limit_is_value_error() {
    let long = "x".repeat(20_000);
    let s = Book::single()
        .on_host("A1", text(&long))
        .on_host("A2", text(&long));
    assert_eq!(run("A1&A2", &s), err(ErrorKind::Value));
    // Exactly at the limit still concatenates.
    let half = "y".repeat(MAX_TEXT / 2);
    let s = Book::single()
        .on_host("A1", text(&half))
        .on_host("A2", text(&half));
    assert!(matches!(run("A1&A2", &s), Value::Text(t) if t.chars().count() == MAX_TEXT / 2 * 2));
}

// ---- IF and CONCATENATE (spec 003, US1 and US2) ----

#[test]
fn if_returns_the_chosen_branch_with_its_type() {
    let s = Book::single()
        .on_host("A1", num(0.0))
        .on_host("B1", num(7.0));
    assert_eq!(run("IF(A1=0;B1;\"\")", &s), num(7.0));
    assert_eq!(run("IF(A1<>0;B1;\"\")", &s), text(""));
    assert_eq!(run("IF(TRUE();\"x\";1)", &s), text("x"));
    assert_eq!(run("IF(FALSE();1;TRUE)", &s), Value::Bool(true));
    assert_eq!(run("IF(1>0;1/0;2)", &s), err(ErrorKind::Div0));
    assert_eq!(run("if(1>0;1;2)", &s), num(1.0));
}

#[test]
fn if_with_two_arguments_gives_false_when_the_condition_is_false() {
    let s = Book::single().on_host("A1", num(1.0));
    assert_eq!(run("IF(A1>5;\"big\")", &s), Value::Bool(false));
    assert_eq!(run("IF(A1<5;\"small\")", &s), text("small"));
}

#[test]
fn nested_if_picks_the_middle_branch() {
    let s = Book::single().on_host("A1", num(7.0));
    assert_eq!(
        run("IF(A1>10;\"high\";IF(A1>5;\"mid\";\"low\"))", &s),
        text("mid")
    );
}

#[test]
fn if_condition_rules_follow_the_data_model() {
    let s = Book::single()
        .on_host("A1", Value::Bool(true))
        .on_host("B1", num(0.0));
    assert_eq!(run("IF(C1;1;2)", &s), num(2.0), "empty is FALSE");
    assert_eq!(run("IF(B1;1;2)", &s), num(2.0), "zero is FALSE");
    assert_eq!(run("IF(5;1;2)", &s), num(1.0), "nonzero is TRUE");
    assert_eq!(run("IF(A1;1;2)", &s), num(1.0), "Boolean is itself");
    assert_eq!(run("IF(\"5\";1;2)", &s), err(ErrorKind::Value));
    assert_eq!(run("IF(\"\";1;2)", &s), err(ErrorKind::Value));
    assert_eq!(run("IF(\"TRUE\";1;2)", &s), err(ErrorKind::Value));
    assert_eq!(run("IF(1/0;1;2)", &s), err(ErrorKind::Div0));
}

#[test]
fn if_skips_the_branch_not_taken() {
    let s = Book::single();
    assert_eq!(run("IF(TRUE();1;1/0)", &s), num(1.0));
    assert_eq!(run("IF(TRUE();NOSUCH();1)", &s), err(ErrorKind::Name));
    assert_eq!(run("IF(FALSE();NOSUCH();1)", &s), num(1.0));
    assert_eq!(run("IF(TRUE();1;A1:A3)", &s), num(1.0));
}

#[test]
fn if_rejects_bad_arity_and_range_arguments() {
    let s = Book::single().on_host("A1", num(1.0));
    assert_eq!(run("IF(1)", &s), err(ErrorKind::Value));
    assert_eq!(run("IF(1;2;3;4)", &s), err(ErrorKind::Value));
    assert_eq!(run("IF(A1:A3;1;2)", &s), err(ErrorKind::Value));
    assert_eq!(run("IF(TRUE();A1:A3;1)", &s), err(ErrorKind::Value));
}

#[test]
fn if_in_a_sum_and_an_unknown_function_in_a_taken_branch() {
    let s = Book::single().on_host("A1", num(-5.0));
    assert_eq!(run("SUM(IF(A1<0;0;A1);IF(A1<0;0;A1))", &s), num(0.0));
    assert_eq!(run("IF(TRUE();NOSUCH(1);2)", &s), err(ErrorKind::Name));
}

#[test]
fn concatenate_joins_like_the_ampersand_operator() {
    let s = Book::single()
        .on_host("A1", text("Rent"))
        .on_host("B1", num(1200.0));
    assert_eq!(run("CONCATENATE(A1;\" - \";B1)", &s), text("Rent - 1200"));
    assert_eq!(run("CONCATENATE(5)", &s), text("5"));
    assert_eq!(run("CONCATENATE(\"x\";C1)", &s), text("x"));
    assert_eq!(run("CONCATENATE(TRUE;FALSE)", &s), text("TRUEFALSE"));
}

#[test]
fn concatenate_passes_on_errors_and_rejects_bad_arguments() {
    let s = Book::single().on_host("A1", err(ErrorKind::Div0));
    assert_eq!(run("CONCATENATE(\"x\";A1)", &s), err(ErrorKind::Div0));
    assert_eq!(
        run("CONCATENATE(\"x\";NOSUCH(1))", &s),
        err(ErrorKind::Name)
    );
    assert_eq!(run("CONCATENATE()", &s), err(ErrorKind::Value));
    let r = Book::single().on_host("A1", num(1.0));
    assert_eq!(run("CONCATENATE(A1:A3)", &r), err(ErrorKind::Value));
}

#[test]
fn concatenate_matches_the_ampersand_chain_on_mixed_arguments() {
    let s = Book::single()
        .on_host("A1", num(2.5))
        .on_host("A2", Value::Bool(false))
        .on_host("A3", text("t"))
        .on_host("A4", err(ErrorKind::Ref))
        .on_host("A5", err(ErrorKind::Div0));
    let cases = [
        ("A1", "A2", "A3"),
        ("A3", "B9", "A1"),
        ("A1", "A4", "A5"),
        ("A5", "A4", "A1"),
    ];
    for (x, y, z) in cases {
        let joined = run(&format!("CONCATENATE({x};{y};{z})"), &s);
        let chain = run(&format!("\"\"&{x}&{y}&{z}"), &s);
        assert_eq!(joined, chain, "CONCATENATE({x};{y};{z})");
    }
}

#[test]
fn concatenate_result_longer_than_the_limit_is_value_error() {
    let long = "x".repeat(MAX_TEXT);
    let s = Book::single().on_host("A1", text(&long));
    assert_eq!(run("CONCATENATE(A1;\"y\")", &s), err(ErrorKind::Value));
}

#[test]
fn logical_constants_compare_and_compute() {
    let s = Book::single();
    assert_eq!(run("FALSE()", &s), Value::Bool(false));
    assert_eq!(run("FALSE()+1", &s), num(1.0));
    assert_eq!(run("IF(1>2;1)=FALSE()", &s), Value::Bool(true));
}
