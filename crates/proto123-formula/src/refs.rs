//! Reference extraction for the dependency graph and sheet-name lookup.

use crate::Formula;
use crate::ast::{Expr, SheetSpan, same_name};
use proto123_coord::{CellAddr, CellRange};

impl Formula {
    /// Every single-cell and range reference the formula reads, in source order. Sheet parts
    /// are not reported here; the graph keys references by sheet (Spec 002 T028).
    pub fn references(&self) -> (Vec<CellAddr>, Vec<CellRange>) {
        let mut cells = Vec::new();
        let mut ranges = Vec::new();
        collect(&self.expr, &mut cells, &mut ranges);
        (cells, ranges)
    }

    /// Every sheet name the formula mentions, each listed once (ignoring case), in source
    /// order. Used to find formulas to re-resolve when the sheet set changes.
    pub fn sheet_names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        collect_names(&self.expr, &mut names);
        names
    }
}

fn collect(expr: &Expr, cells: &mut Vec<CellAddr>, ranges: &mut Vec<CellRange>) {
    match expr {
        Expr::Ref { at, .. } => cells.push(at.addr),
        Expr::Range { start, end, .. } => ranges.push(CellRange::new(start.addr, end.addr)),
        Expr::Unary(_, operand) => collect(operand, cells, ranges),
        Expr::Binary(_, lhs, rhs) => {
            collect(lhs, cells, ranges);
            collect(rhs, cells, ranges);
        }
        Expr::Call { args, .. } => {
            for arg in args {
                collect(arg, cells, ranges);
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
