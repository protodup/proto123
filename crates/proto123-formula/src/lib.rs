//! L1 formula language: lexer, Pratt parser, AST, canonical and OpenFormula printers,
//! reference extraction, sheet rewrites, the evaluator over an abstract [`CellSource`], and
//! the protected form for formulas the language cannot represent.

mod ast;
mod eval;
mod lexer;
mod openformula;
mod parser;
mod print;
mod protected;
mod refs;
mod rewrite;

pub use ast::{BinOp, Expr, SheetRef, SheetSpan, UnOp};
pub use eval::{CellSource, evaluate};
pub use openformula::{Construct, OfError, parse_of, print_of};
pub use parser::{MAX_DEPTH, MAX_LEN, ParseError, ParseErrorKind};
pub use protected::ProtectedFormula;
pub use refs::{FormulaRef, RefTarget};
pub use rewrite::{MoveHost, RefRemap};

use proto123_coord::{CellRange, RefAddr};

/// How a formula body is spelled. Only the canonical grammar exists so far; the `.xlsx`
/// flavour arrives with its importer (contract §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    Canonical,
}

/// A parsed formula. `canonical` always starts with `=` and re-parses to an equal `expr`.
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    pub expr: Expr,
    pub canonical: String,
}

impl Formula {
    /// Parses a formula body (the text after the leading `=`, `+`, or `@`).
    pub fn parse(body: &str, flavour: Flavour) -> Result<Self, ParseError> {
        let expr = match flavour {
            Flavour::Canonical => parser::parse_body(body)?,
        };
        Ok(Self::from_expr(expr))
    }

    /// Builds a formula from an expression, computing its canonical text.
    pub fn from_expr(expr: Expr) -> Self {
        let canonical = format!("={}", print::print(&expr));
        Self { expr, canonical }
    }

    /// Returns a copy with relative references shifted by `(dc, dr)` and canonical text updated.
    pub fn shifted(&self, dc: i64, dr: i64) -> Self {
        Self::from_expr(self.expr.shifted(dc, dr))
    }

    /// Returns a copy with references rewritten by `f` and canonical text updated.
    pub fn remap(&self, f: &dyn Fn(RefAddr) -> RefRemap) -> Self {
        Self::from_expr(self.expr.remap(f))
    }

    /// Returns a copy with references rewritten for a Range Move (FR-020, FR-005).
    pub fn remap_move(
        &self,
        src: CellRange,
        dc: i64,
        dr: i64,
        dest: CellRange,
        host: MoveHost,
    ) -> Self {
        Self::from_expr(self.expr.remap_move(src, dc, dr, dest, host))
    }

    /// Returns a copy with every across-sheet span (`First:Last!`) replaced by the pair `f`
    /// returns for its two ends. The engine uses it to put reversed ends into tab order (FR-062).
    pub fn map_across(&self, f: &dyn Fn(&SheetRef, &SheetRef) -> (SheetRef, SheetRef)) -> Self {
        Self::from_expr(self.expr.mapped_across(f))
    }

    /// Returns a copy with every reference to sheet `old` renamed to `new`, or `None` when the
    /// formula does not name `old` (FR-011).
    pub fn rename_sheet(&self, old: &str, new: &str) -> Option<Self> {
        self.expr.rename_sheet(old, new).map(Self::from_expr)
    }
}
