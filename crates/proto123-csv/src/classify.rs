//! FR-031 classification of one non-empty field, in the order of contracts/csv-import.md §2.
//! Quoting never changes the result, because the field text is already unquoted.

use proto123_formula::{Flavour, Formula};
use proto123_model::{Alignment, CellContent, left_label_prefix};
use proto123_value::{
    NumKind, TypedNumber, parse_clock_time, parse_iso_date, parse_iso_datetime, parse_plain_number,
};

/// The content of `field`, and whether it is a `=` formula that did not parse (kept as text).
pub(crate) fn classify(field: &str) -> (CellContent, bool) {
    if let Some(body) = field.strip_prefix('=') {
        return match Formula::parse(body, Flavour::Canonical) {
            Ok(formula) => (CellContent::Formula(formula), false),
            Err(_) => (label(field), true),
        };
    }
    if let Some(text) = field.strip_prefix('\'') {
        return (label(text), false);
    }
    (plain(field), false)
}

/// Rules 4 to 9. Rules 4 to 7 match the trimmed text; rule 8 and the label keep the field as it is.
fn plain(field: &str) -> CellContent {
    let trimmed = field.trim_matches(' ');
    if let Some(value) = number(trimmed) {
        return CellContent::Number(value);
    }
    if let Some(value) = trimmed.strip_suffix('%').and_then(number)
        && let Some(typed) = typed(NumKind::Percent, value / 100.0)
    {
        return typed;
    }
    if let Some(value) = parse_iso_date(trimmed)
        && let Some(typed) = typed(NumKind::Date, value)
    {
        return typed;
    }
    if let Some(value) = parse_iso_datetime(trimmed)
        && let Some(typed) = typed(NumKind::DateTime, value)
    {
        return typed;
    }
    if let Some(value) = parse_clock_time(trimmed)
        && let Some(typed) = typed(NumKind::Time, value)
    {
        return typed;
    }
    if field.eq_ignore_ascii_case("TRUE") {
        return CellContent::Bool(true);
    }
    if field.eq_ignore_ascii_case("FALSE") {
        return CellContent::Bool(false);
    }
    label(field)
}

/// A plain number whose integer part has no leading zero (`007` stays text; `0.5` is a number).
fn number(text: &str) -> Option<f64> {
    let value = parse_plain_number(text)?;
    let unsigned = text.trim_start_matches(['+', '-']);
    let integer = unsigned.split(['.', 'e', 'E']).next().unwrap_or_default();
    let leading_zero = integer.len() > 1 && integer.starts_with('0');
    (value.is_finite() && !leading_zero).then_some(value)
}

fn typed(kind: NumKind, value: f64) -> Option<CellContent> {
    TypedNumber::new(kind, value).map(CellContent::Typed)
}

fn label(text: &str) -> CellContent {
    CellContent::Label {
        text: text.to_owned(),
        align: Alignment::Left,
        prefix: left_label_prefix(text),
    }
}
