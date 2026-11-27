use proto123_coord::RefAddr;
use proto123_value::ErrorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Plus,
    /// Postfix `%`: divides by 100.
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    /// `&`
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    /// Binding power of the operator: `(left, right)`. Every operator is left-associative
    /// (contracts/formula-grammar.md §1).
    pub(crate) fn binding_power(self) -> (u8, u8) {
        match self {
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge => (2, 3),
            Self::Concat => (5, 6),
            Self::Add | Self::Sub => (10, 11),
            Self::Mul | Self::Div => (20, 21),
            Self::Pow => (30, 31),
        }
    }

    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Pow => "^",
            Self::Concat => "&",
            Self::Eq => "=",
            Self::Ne => "<>",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
        }
    }
}

/// Binding power of prefix `+`/`-`: tighter than `^`, so `-2^2` is `(-2)^2`.
pub(crate) const PREFIX_BP: u8 = 40;
/// Binding power of postfix `%`: tighter than `^` (so `2^50%` is `2^0.5`), looser than prefix.
pub(crate) const POSTFIX_BP: u8 = 35;

/// A sheet name as written in a formula, with its `$` flag (FR-003).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetRef {
    pub name: String,
    pub abs: bool,
}

/// The sheet part of a reference: one sheet, or a span `Jan:Mar` across sheets (FR-062).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetSpan {
    One(SheetRef),
    Across(SheetRef, SheetRef),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    ErrorLit(ErrorKind),
    /// A single cell. `sheet: None` means the host sheet of the formula.
    Ref {
        sheet: Option<SheetSpan>,
        at: RefAddr,
    },
    /// A rectangle of cells, with the same sheet rules as `Ref`.
    Range {
        sheet: Option<SheetSpan>,
        start: RefAddr,
        end: RefAddr,
    },
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `name` is stored upper-case.
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

/// Sheet names compare ignoring case (Spec 002 data model, `SheetRef.name`).
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
