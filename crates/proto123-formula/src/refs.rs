//! Reference extraction for the dependency graph and sheet-name lookup.

use crate::Formula;
use crate::ast::{Expr, SheetSpan, same_name};
use proto123_coord::{CellAddr, CellRange};

/// The cells one reference reads: a single cell or a rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefTarget {
    Cell(CellAddr),
    Range(CellRange),
}

/// One reference a formula reads: its sheet part (`None` is the host sheet) and its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormulaRef<'a> {
    pub sheet: Option<&'a SheetSpan>,
    pub target: RefTarget,
}

impl Formula {
    /// Every cell and range reference the formula reads, in source order, with its sheet part.
    pub fn references(&self) -> Vec<FormulaRef<'_>> {
        let mut out = Vec::new();
        collect(&self.expr, &mut out);
        out
    }

    /// Every sheet name the formula mentions, each listed once (ignoring case), in source
    /// order. Used to find formulas to re-resolve when the sheet set changes.
    pub fn sheet_names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        collect_names(&self.expr, &mut names);
        names
    }
}

fn collect<'a>(expr: &'a Expr, out: &mut Vec<FormulaRef<'a>>) {
    match expr {
        Expr::Ref { sheet, at } => out.push(FormulaRef {
            sheet: sheet.as_ref(),
            target: RefTarget::Cell(at.addr),
        }),
        Expr::Range { sheet, start, end } => out.push(FormulaRef {
            sheet: sheet.as_ref(),
            target: RefTarget::Range(CellRange::new(start.addr, end.addr)),
        }),
        Expr::Unary(_, operand) => collect(operand, out),
        Expr::Binary(_, lhs, rhs) => {
            collect(lhs, out);
            collect(rhs, out);
        }
        Expr::Call { args, .. } => {
            for arg in args {
                collect(arg, out);
            }
        }
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::ErrorLit(_) => {}
    }
}

fn collect_names<'a>(expr: &'a Expr, names: &mut Vec<&'a str>) {
    match expr {
        Expr::Ref { sheet, .. } | Expr::Range { sheet, .. } => {
            if let Some(span) = sheet {
                let parts: Vec<&str> = match span {
                    SheetSpan::One(s) => vec![s.name.as_str()],
                    SheetSpan::Across(a, b) => vec![a.name.as_str(), b.name.as_str()],
                };
                for name in parts {
                    if !names.iter().any(|known| same_name(known, name)) {
                        names.push(name);
                    }
                }
            }
        }
        Expr::Unary(_, operand) => collect_names(operand, names),
        Expr::Binary(_, lhs, rhs) => {
            collect_names(lhs, names);
            collect_names(rhs, names);
        }
        Expr::Call { args, .. } => {
            for arg in args {
                collect_names(arg, names);
            }
        }
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::ErrorLit(_) => {}
    }
}
