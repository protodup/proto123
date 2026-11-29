//! Printers (contracts/formula-grammar.md §1 canonical, §4 OpenFormula). One precedence
//! routine serves both styles, so `parse(print(e)) == e` depends on a single set of rules.

use crate::ast::{Expr, POSTFIX_BP, PREFIX_BP, SheetRef, SheetSpan, UnOp};
use proto123_coord::{RefAddr, RefSyntax};
use proto123_value::format_full;

/// Binding power of an atom: never needs parentheses.
const ATOM_BP: u8 = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Canonical,
    OpenFormula,
}

pub(crate) fn print(expr: &Expr) -> String {
    print_expr(expr, Style::Canonical)
}

/// OpenFormula body (without the `of:=` prefix).
pub(crate) fn print_of(expr: &Expr) -> String {
    print_expr(expr, Style::OpenFormula)
}

fn bp_of(expr: &Expr) -> u8 {
    match expr {
        Expr::Binary(op, _, _) => op.binding_power().0,
        Expr::Unary(UnOp::Percent, _) => POSTFIX_BP,
        Expr::Unary(_, _) => PREFIX_BP,
        _ => ATOM_BP,
    }
}

/// Prints `child`, wrapping it in parentheses when its binding power is below `required`.
fn print_child(child: &Expr, required: u8, style: Style) -> String {
    let text = print_expr(child, style);
    if bp_of(child) < required {
        format!("({text})")
    } else {
        text
    }
}

fn print_expr(expr: &Expr, style: Style) -> String {
    match expr {
        Expr::Number(n) => format_full(*n),
        Expr::Text(s) => format!("\"{}\"", s.replace('"', "\"\"")),
        // OpenFormula has no logical literal: a bare name is a named expression, so the
        // constants are written as empty calls (spec 003, research R6).
        Expr::Bool(b) => match (style, b) {
            (Style::OpenFormula, true) => "TRUE()".to_owned(),
            (Style::OpenFormula, false) => "FALSE()".to_owned(),
            (Style::Canonical, true) => "TRUE".to_owned(),
            (Style::Canonical, false) => "FALSE".to_owned(),
        },
        Expr::ErrorLit(kind) => kind.token().to_owned(),
        Expr::Ref { sheet, at } => match style {
            Style::Canonical => format!("{}{at}", canonical_span(sheet.as_ref())),
            Style::OpenFormula => of_reference(sheet.as_ref(), *at, None),
        },
        Expr::Range { sheet, start, end } => match style {
            Style::Canonical => format!("{}{start}:{end}", canonical_span(sheet.as_ref())),
            Style::OpenFormula => of_reference(sheet.as_ref(), *start, Some(*end)),
        },
        Expr::Unary(op, operand) => match op {
            UnOp::Neg => format!("-{}", print_child(operand, PREFIX_BP, style)),
            UnOp::Plus => format!("+{}", print_child(operand, PREFIX_BP, style)),
            UnOp::Percent => format!("{}%", print_child(operand, POSTFIX_BP, style)),
        },
        Expr::Binary(op, lhs, rhs) => {
            let (left_bp, right_bp) = op.binding_power();
            // Left-assoc: the left operand may share the operator's power; the right may not.
            format!(
                "{}{}{}",
                print_child(lhs, left_bp, style),
                op.symbol(),
                print_child(rhs, right_bp, style)
            )
        }
        Expr::Call { name, args } => {
            let sep = match style {
                Style::Canonical => ",",
                Style::OpenFormula => ";",
            };
            let parts: Vec<String> = args.iter().map(|a| print_expr(a, style)).collect();
            format!("{name}({})", parts.join(sep))
        }
    }
}

/// Canonical sheet prefix: `Name!`, `$Name!`, `'Costs 2026'!`, or `Jan:Mar!` for a span.
fn canonical_span(sheet: Option<&SheetSpan>) -> String {
    match sheet {
        None => String::new(),
        Some(SheetSpan::One(s)) => format!("{}!", canonical_name(s)),
        Some(SheetSpan::Across(a, b)) => format!("{}:{}!", canonical_name(a), canonical_name(b)),
    }
}

fn canonical_name(sheet: &SheetRef) -> String {
    let abs = if sheet.abs { "$" } else { "" };
    format!("{abs}{}", canonical_quote(&sheet.name))
}

/// Bare only when it matches `[A-Za-z_][A-Za-z0-9_.]*`, is not reference-shaped, and is not
/// `TRUE`/`FALSE`; otherwise quoted with `'` doubled (contract §1).
fn canonical_quote(name: &str) -> String {
    let mut chars = name.chars();
    let bare = match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {
            chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && matches!(RefAddr::classify(name), RefSyntax::NotARef)
                && !name.eq_ignore_ascii_case("TRUE")
                && !name.eq_ignore_ascii_case("FALSE")
        }
        _ => false,
    };
    if bare {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// OpenFormula sheet name: quoted when it has anything other than letters, digits, and `_`,
/// or starts with a digit (contract §4).
fn of_quote(name: &str) -> String {
    let mut chars = name.chars();
    let bare = match chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {
            chars.all(|c| c.is_alphanumeric() || c == '_')
        }
        _ => false,
    };
    if bare {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

fn of_name(sheet: &SheetRef) -> String {
    let abs = if sheet.abs { "$" } else { "" };
    format!("{abs}{}", of_quote(&sheet.name))
}

/// An OpenFormula reference (contract §4). A single reference has `end == None`; a range
/// always prints both ends. A span across sheets always prints both sheet parts, so a
/// single cell `Jan:Mar!B2` prints `[Jan.B2:Mar.B2]`.
fn of_reference(sheet: Option<&SheetSpan>, start: RefAddr, end: Option<RefAddr>) -> String {
    let body = match (sheet, end) {
        (None, None) => format!(".{start}"),
        (None, Some(end)) => format!(".{start}:.{end}"),
        (Some(SheetSpan::One(s)), None) => format!("{}.{start}", of_name(s)),
        (Some(SheetSpan::One(s)), Some(end)) => format!("{}.{start}:.{end}", of_name(s)),
        (Some(SheetSpan::Across(a, b)), end) => {
            let end = end.unwrap_or(start);
            format!("{}.{start}:{}.{end}", of_name(a), of_name(b))
        }
    };
    format!("[{body}]")
}

/// Canonical text of one sheet name, with its `$` flag, for other modules that build
/// canonical formula text (the OpenFormula translator).
pub(crate) fn canonical_sheet(name: &str, abs: bool) -> String {
    canonical_name(&SheetRef {
        name: name.to_owned(),
        abs,
    })
}
