use proto123_calc::{CalcBook, CellKey, FIRST_SHEET};
use proto123_coord::{CellAddr, RefAddr};
use proto123_formula::Formula;
use proto123_model::CellContent;
use proto123_value::{ErrorKind, Value};

fn at(text: &str) -> CellAddr {
    RefAddr::parse(text).unwrap().addr
}

/// The formula cell `text` on the first sheet, as the report lists it.
fn key(text: &str) -> CellKey {
    CellKey {
        sheet: FIRST_SHEET,
        addr: at(text),
    }
}

fn num(n: f64) -> Option<CellContent> {
    Some(CellContent::Number(n))
}

fn formula(body: &str) -> Option<CellContent> {
    Some(CellContent::Formula(Formula::parse(body).unwrap()))
}

#[test]
fn sum_updates_when_an_input_changes() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), num(120.0)),
        (FIRST_SHEET, at("A2"), num(80.0)),
        (FIRST_SHEET, at("A3"), formula("SUM(A1:A2)")),
    ]);
    assert_eq!(calc.value(FIRST_SHEET, at("A3")), Value::Number(200.0));
    calc.apply(&[(FIRST_SHEET, at("A1"), num(150.0))]);
    assert_eq!(calc.value(FIRST_SHEET, at("A3")), Value::Number(230.0));
}

#[test]
fn evaluates_exactly_the_transitive_dependents_once_in_order() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), num(1.0)),
        (FIRST_SHEET, at("B1"), formula("A1+1")),
        (FIRST_SHEET, at("C1"), formula("B1*2")),
    ]);
    let report = calc.apply(&[(FIRST_SHEET, at("A1"), num(5.0))]);
    assert_eq!(report.evaluated, vec![key("B1"), key("C1")]);
    assert_eq!(calc.value(FIRST_SHEET, at("C1")), Value::Number(12.0));
}

#[test]
fn unrelated_cells_are_not_evaluated() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), num(1.0)),
        (FIRST_SHEET, at("B1"), formula("A1+1")),
        (FIRST_SHEET, at("D9"), formula("7*6")),
    ]);
    let report = calc.apply(&[(FIRST_SHEET, at("A1"), num(2.0))]);
    assert!(!report.evaluated.contains(&key("D9")));
    assert_eq!(report.evaluated, vec![key("B1")]);
}

#[test]
fn sc003_ten_dependents_of_ten_thousand_formulas() {
    let mut calc = CalcBook::new();
    let mut batch = vec![(FIRST_SHEET, at("A1"), num(1.0))];
    for i in 0..10u32 {
        let addr = CellAddr::new(1, 100 + i).unwrap();
        batch.push((FIRST_SHEET, addr, formula("A1*2")));
    }
    for i in 0..9_990u32 {
        let addr = CellAddr::new(3, 100 + i).unwrap();
        batch.push((FIRST_SHEET, addr, formula("C1+1")));
    }
    calc.apply(&batch);
    let report = calc.apply(&[(FIRST_SHEET, at("A1"), num(9.0))]);
    assert_eq!(report.evaluated.len(), 10);
}

#[test]
fn self_reference_shows_circ() {
    let mut calc = CalcBook::new();
    calc.apply(&[(FIRST_SHEET, at("A1"), formula("A1+1"))]);
    assert_eq!(
        calc.value(FIRST_SHEET, at("A1")),
        Value::Error(ErrorKind::Circ)
    );
}

#[test]
fn two_cycle_with_dependent_and_recovery() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), formula("B1")),
        (FIRST_SHEET, at("B1"), formula("A1")),
        (FIRST_SHEET, at("C1"), formula("A1+1")),
    ]);
    assert_eq!(
        calc.value(FIRST_SHEET, at("A1")),
        Value::Error(ErrorKind::Circ)
    );
    assert_eq!(
        calc.value(FIRST_SHEET, at("B1")),
        Value::Error(ErrorKind::Circ)
    );
    assert_eq!(
        calc.value(FIRST_SHEET, at("C1")),
        Value::Error(ErrorKind::Circ)
    );
    calc.apply(&[(FIRST_SHEET, at("B1"), num(4.0))]);
    assert_eq!(calc.value(FIRST_SHEET, at("A1")), Value::Number(4.0));
    assert_eq!(calc.value(FIRST_SHEET, at("C1")), Value::Number(5.0));
}

#[test]
fn erasing_an_input_propagates_as_zero() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), num(3.0)),
        (FIRST_SHEET, at("B1"), formula("A1*2")),
    ]);
    calc.apply(&[(FIRST_SHEET, at("A1"), None)]);
    assert_eq!(calc.value(FIRST_SHEET, at("B1")), Value::Number(0.0));
}

// ---- IF recalculation (spec 003, US1) ----

fn cell_num(n: f64) -> Option<CellContent> {
    Some(CellContent::Number(n))
}

#[test]
fn if_column_feeds_a_sum() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), cell_num(0.0)),
        (FIRST_SHEET, at("B1"), cell_num(7.0)),
        (FIRST_SHEET, at("A2"), cell_num(3.0)),
        (FIRST_SHEET, at("B2"), cell_num(9.0)),
        (FIRST_SHEET, at("A3"), cell_num(0.0)),
        (FIRST_SHEET, at("B3"), cell_num(4.0)),
        (FIRST_SHEET, at("C1"), formula("IF(A1=0;B1;\"\")")),
        (FIRST_SHEET, at("C2"), formula("IF(A2=0;B2;\"\")")),
        (FIRST_SHEET, at("C3"), formula("IF(A3=0;B3;\"\")")),
        (FIRST_SHEET, at("C4"), formula("SUM(C1:C3)")),
    ]);
    assert_eq!(calc.value(FIRST_SHEET, at("C1")), Value::Number(7.0));
    assert_eq!(
        calc.value(FIRST_SHEET, at("C2")),
        Value::Text(String::new())
    );
    assert_eq!(calc.value(FIRST_SHEET, at("C3")), Value::Number(4.0));
    assert_eq!(calc.value(FIRST_SHEET, at("C4")), Value::Number(11.0));
}

#[test]
fn if_clamp_recalculates_when_its_input_changes() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), cell_num(-5.0)),
        (FIRST_SHEET, at("B1"), formula("IF(A1<0;0;A1)")),
    ]);
    assert_eq!(calc.value(FIRST_SHEET, at("B1")), Value::Number(0.0));
    calc.apply(&[(FIRST_SHEET, at("A1"), cell_num(4.0))]);
    assert_eq!(calc.value(FIRST_SHEET, at("B1")), Value::Number(4.0));
}

#[test]
fn if_sees_a_branch_that_was_not_taken_when_it_becomes_the_taken_one() {
    let mut calc = CalcBook::new();
    calc.apply(&[
        (FIRST_SHEET, at("A1"), cell_num(1.0)),
        (FIRST_SHEET, at("B1"), cell_num(2.0)),
        (FIRST_SHEET, at("C1"), cell_num(5.0)),
        (FIRST_SHEET, at("D1"), formula("IF(A1;B1;C1)")),
        (FIRST_SHEET, at("E1"), formula("SUM(D1)")),
    ]);
    assert_eq!(calc.value(FIRST_SHEET, at("D1")), Value::Number(2.0));
    calc.apply(&[(FIRST_SHEET, at("C1"), cell_num(9.0))]);
    assert_eq!(calc.value(FIRST_SHEET, at("D1")), Value::Number(2.0));
    calc.apply(&[(FIRST_SHEET, at("A1"), cell_num(0.0))]);
    assert_eq!(calc.value(FIRST_SHEET, at("D1")), Value::Number(9.0));
    assert_eq!(calc.value(FIRST_SHEET, at("E1")), Value::Number(9.0));
}
