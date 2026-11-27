use crate::book::{Book, HOST};
use proto123_formula::{Flavour, Formula, evaluate};

fn shown(body: &str) -> String {
    let book = Book::single();
    let formula = Formula::parse(body, Flavour::Canonical).unwrap();
    evaluate(&formula.expr, HOST, &book).grid_text(9)
}

#[test]
fn float_noise_is_hidden_at_grid_width() {
    assert_eq!(shown("0.1+0.2"), "0.3");
    assert_eq!(shown("1-0.9"), "0.1");
}

#[test]
fn unknown_function_keeps_its_canonical_text_for_editing() {
    let f = Formula::parse("summ(A1:A3)", Flavour::Canonical).unwrap();
    assert_eq!(f.canonical, "=SUMM(A1:A3)");
    assert_eq!(shown("SUMM(A1:A3)"), "#NAME?");
}

#[test]
fn booleans_take_part_in_arithmetic_as_one_and_zero() {
    assert_eq!(shown("TRUE+TRUE"), "2");
    assert_eq!(shown("FALSE*5"), "0");
}
