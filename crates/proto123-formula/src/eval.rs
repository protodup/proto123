//! Evaluator (contracts/formula-grammar.md §3). Iterative over the cell source; recursion is
//! bounded by the parser's nesting cap, never by sheet size.

use crate::ast::{BinOp, Expr, SheetSpan, UnOp};
use proto123_coord::{CellAddr, CellRange, RefAddr, SheetId};
use proto123_value::{ErrorKind, MAX_TEXT, Value, format_full};
use std::cmp::Ordering;

/// Read access to the workbook. `for_each_in_range` must visit only populated cells, in
/// row-major order, so `=SUM(A1:XFD1048576)` costs the number of populated cells.
pub trait CellSource {
    /// The sheet with this name, compared ignoring case.
    fn resolve(&self, name: &str) -> Option<SheetId>;
    /// Every sheet from `first` to `last` inclusive, in tab order whichever end comes first.
    fn span(&self, first: SheetId, last: SheetId) -> Option<Vec<SheetId>>;
    fn value(&self, sheet: SheetId, addr: CellAddr) -> Value;
    fn for_each_in_range(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellAddr, &Value),
    );
}

/// Evaluates a formula on `host`. A formula that yields an empty reference reads as `0`.
pub fn evaluate(expr: &Expr, host: SheetId, src: &dyn CellSource) -> Value {
    match eval(expr, host, src) {
        Value::Empty => Value::Number(0.0),
        other => other,
    }
}

fn eval(expr: &Expr, host: SheetId, src: &dyn CellSource) -> Value {
    match expr {
        Expr::Number(n) => Value::number(*n),
        Expr::Text(s) => Value::text(s.clone()),
        Expr::Bool(b) => Value::Bool(*b),
        Expr::ErrorLit(kind) => Value::Error(*kind),
        Expr::Ref { sheet, at } => single_value(sheet.as_ref(), *at, host, src),
        // A range is only meaningful as an aggregate argument.
        Expr::Range { .. } => Value::Error(ErrorKind::Value),
        Expr::Unary(op, operand) => {
            let x = match scalar(eval(operand, host, src)) {
                Ok(x) => x,
                Err(e) => return Value::Error(e),
            };
            match op {
                UnOp::Neg => Value::number(-x),
                UnOp::Plus => Value::number(x),
                UnOp::Percent => Value::number(x / 100.0),
            }
        }
        Expr::Binary(op, lhs, rhs) => {
            let a = eval(lhs, host, src);
            let b = eval(rhs, host, src);
            binary(*op, a, b)
        }
        Expr::Call { name, args } => call(name, args, host, src),
    }
}

/// One cell's value. A reference across sheets needs several values, so it is `#VALUE!` here.
fn single_value(
    sheet: Option<&SheetSpan>,
    at: RefAddr,
    host: SheetId,
    src: &dyn CellSource,
) -> Value {
    match sheet {
        None => src.value(host, at.addr),
        Some(SheetSpan::One(name)) => match src.resolve(&name.name) {
            Some(id) => src.value(id, at.addr),
            None => Value::Error(ErrorKind::Ref),
        },
        Some(SheetSpan::Across(_, _)) => Value::Error(ErrorKind::Value),
    }
}

/// The sheets a reference or range covers, in tab order.
fn sheets_of(
    sheet: Option<&SheetSpan>,
    host: SheetId,
    src: &dyn CellSource,
) -> Result<Vec<SheetId>, ErrorKind> {
    match sheet {
        None => Ok(vec![host]),
        Some(SheetSpan::One(name)) => src
            .resolve(&name.name)
            .map(|id| vec![id])
            .ok_or(ErrorKind::Ref),
        Some(SheetSpan::Across(a, b)) => {
            let first = src.resolve(&a.name).ok_or(ErrorKind::Ref)?;
            let last = src.resolve(&b.name).ok_or(ErrorKind::Ref)?;
            src.span(first, last).ok_or(ErrorKind::Ref)
        }
    }
}

/// Coerces a value to a number for arithmetic: Empty → 0, Bool → 1/0, Text → `#VALUE!`.
fn scalar(v: Value) -> Result<f64, ErrorKind> {
    match v {
        Value::Empty => Ok(0.0),
        Value::Number(n) => Ok(n),
        Value::Typed(t) => Ok(t.value()),
        Value::Bool(b) => Ok(if b { 1.0 } else { 0.0 }),
        Value::Text(_) => Err(ErrorKind::Value),
        Value::Error(e) => Err(e),
    }
}

/// The logical value of an `IF` condition (data-model.md "Condition → logical"). Text is
/// refused, so `"TRUE"` and `""` are not silently read as logical values.
fn condition(v: Value) -> Result<bool, ErrorKind> {
    match v {
        Value::Empty => Ok(false),
        Value::Number(n) => Ok(n != 0.0),
        Value::Typed(t) => Ok(t.value() != 0.0),
        Value::Bool(b) => Ok(b),
        Value::Text(_) => Err(ErrorKind::Value),
        Value::Error(e) => Err(e),
    }
}

fn binary(op: BinOp, a: Value, b: Value) -> Value {
    // Errors propagate: the leftmost error operand wins for every operator (FR-053).
    if let Value::Error(e) = a {
        return Value::Error(e);
    }
    if let Value::Error(e) = b {
        return Value::Error(e);
    }
    match op {
        BinOp::Concat => concat(a, b),
        BinOp::Eq => Value::Bool(compare(&a, &b) == Ordering::Equal),
        BinOp::Ne => Value::Bool(compare(&a, &b) != Ordering::Equal),
        BinOp::Lt => Value::Bool(compare(&a, &b) == Ordering::Less),
        BinOp::Le => Value::Bool(compare(&a, &b) != Ordering::Greater),
        BinOp::Gt => Value::Bool(compare(&a, &b) == Ordering::Greater),
        BinOp::Ge => Value::Bool(compare(&a, &b) != Ordering::Less),
        arithmetic => match (scalar(a), scalar(b)) {
            (Ok(x), Ok(y)) => arithmetic_op(arithmetic, x, y),
            (Err(e), _) | (_, Err(e)) => Value::Error(e),
        },
    }
}

fn arithmetic_op(op: BinOp, a: f64, b: f64) -> Value {
    match op {
        BinOp::Add => Value::number(a + b),
        BinOp::Sub => Value::number(a - b),
        BinOp::Mul => Value::number(a * b),
        BinOp::Div => {
            if b == 0.0 {
                Value::Error(ErrorKind::Div0)
            } else {
                Value::number(a / b)
            }
        }
        BinOp::Pow => Value::number(a.powf(b)),
        // Comparison and concatenation never reach this function.
        _ => Value::Error(ErrorKind::Value),
    }
}

/// A concatenation operand. Text stays as it is, so its length can be checked without
/// building the joined text.
enum Piece {
    Text(String),
    Built(String),
}

impl Piece {
    fn of(v: Value) -> Self {
        match v {
            Value::Text(s) => Self::Text(s),
            Value::Number(n) => Self::Built(format_full(n)),
            Value::Typed(t) => Self::Built(format_full(t.value())),
            Value::Bool(b) => Self::Built(if b { "TRUE" } else { "FALSE" }.to_owned()),
            // Empty and errors (errors were handled earlier) contribute no text.
            Value::Empty | Value::Error(_) => Self::Built(String::new()),
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Text(s) | Self::Built(s) => s,
        }
    }
}

fn concat(a: Value, b: Value) -> Value {
    let (a, b) = (Piece::of(a), Piece::of(b));
    let len = a.text().chars().count() + b.text().chars().count();
    if len > MAX_TEXT {
        return Value::Error(ErrorKind::Value);
    }
    let mut out = String::with_capacity(a.text().len() + b.text().len());
    out.push_str(a.text());
    out.push_str(b.text());
    Value::Text(out)
}

/// Type rank used when two values are of different types: Number < Text < Boolean.
fn rank(v: &Value) -> u8 {
    match v {
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        _ => 0,
    }
}

/// An Empty operand reads as `0` against a number, `""` against text, and `FALSE` against a
/// Boolean (the contract fixes only the first two; Boolean follows the same zero-value idea).
fn empty_as(other: &Value) -> Value {
    match other {
        Value::Text(_) => Value::Text(String::new()),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Number(0.0),
    }
}

/// Total order for comparison operators (contract §3). Text compares ignoring case.
fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Empty, Value::Empty) => return Ordering::Equal,
        (Value::Empty, other) => return compare(&empty_as(other), other),
        (other, Value::Empty) => return compare(other, &empty_as(other)),
        _ => {}
    }
    if let (Some(x), Some(y)) = (a.as_number(), b.as_number()) {
        return x.partial_cmp(&y).unwrap_or(Ordering::Equal);
    }
    match (a, b) {
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

#[derive(Clone, Copy)]
enum Agg {
    Sum,
    Average,
    Min,
    Max,
    Count,
}

#[derive(Default)]
struct Acc {
    sum: f64,
    count: u64,
    min: Option<f64>,
    max: Option<f64>,
    /// The first error seen, left to right (range cells in row-major order).
    err: Option<ErrorKind>,
}

impl Acc {
    fn push(&mut self, n: f64) {
        self.sum += n;
        self.count += 1;
        self.min = Some(self.min.map_or(n, |m| m.min(n)));
        self.max = Some(self.max.map_or(n, |m| m.max(n)));
    }

    fn note_error(&mut self, e: ErrorKind) {
        if self.err.is_none() {
            self.err = Some(e);
        }
    }

    fn finish(self, agg: Agg) -> Value {
        if let Some(e) = self.err {
            return Value::Error(e);
        }
        match agg {
            Agg::Sum => Value::number(self.sum),
            Agg::Average => {
                if self.count == 0 {
                    Value::Error(ErrorKind::Div0)
                } else {
                    Value::number(self.sum / self.count as f64)
                }
            }
            Agg::Min => Value::number(self.min.unwrap_or(0.0)),
            Agg::Max => Value::number(self.max.unwrap_or(0.0)),
            Agg::Count => Value::number(self.count as f64),
        }
    }
}

/// Aggregates every populated cell of a range, sheet by sheet in tab order (FR-062).
fn aggregate_range(
    acc: &mut Acc,
    sheet: Option<&SheetSpan>,
    range: CellRange,
    host: SheetId,
    src: &dyn CellSource,
) {
    match sheets_of(sheet, host, src) {
        Ok(ids) => {
            for id in ids {
                src.for_each_in_range(id, range, &mut |_, v| match v {
                    Value::Number(n) => acc.push(*n),
                    Value::Typed(t) => acc.push(t.value()),
                    Value::Error(e) => acc.note_error(*e),
                    // Text, Bool, and Empty cells inside a range are skipped.
                    _ => {}
                });
            }
        }
        Err(e) => acc.note_error(e),
    }
}

/// `IF(condition; then; otherwise)`. Only the chosen branch is evaluated, so an error or an
/// unknown function in the other branch has no effect (FR-006, FR-010).
fn if_call(args: &[Expr], host: SheetId, src: &dyn CellSource) -> Value {
    let (condition_arg, then_arg, otherwise_arg) = match args {
        [c, t] => (c, t, None),
        [c, t, f] => (c, t, Some(f)),
        _ => return Value::Error(ErrorKind::Value),
    };
    let taken = match condition(eval(condition_arg, host, src)) {
        Ok(true) => Some(then_arg),
        Ok(false) => otherwise_arg,
        Err(e) => return Value::Error(e),
    };
    match taken {
        Some(branch) => eval(branch, host, src),
        None => Value::Bool(false),
    }
}

/// `CONCATENATE(a1; …; an)` is the left fold of `&` over its arguments, so it gives the same
/// text, first error, and length rule by construction (spec 003, research R3).
fn concatenate(args: &[Expr], host: SheetId, src: &dyn CellSource) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    args.iter().fold(Value::Text(String::new()), |acc, arg| {
        binary(BinOp::Concat, acc, eval(arg, host, src))
    })
}

fn call(name: &str, args: &[Expr], host: SheetId, src: &dyn CellSource) -> Value {
    match name {
        "IF" => return if_call(args, host, src),
        "CONCATENATE" => return concatenate(args, host, src),
        _ => {}
    }
    let agg = match name {
        "SUM" => Agg::Sum,
        "AVERAGE" => Agg::Average,
        "MIN" => Agg::Min,
        "MAX" => Agg::Max,
        "COUNT" => Agg::Count,
        _ => return Value::Error(ErrorKind::Name),
    };
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let mut acc = Acc::default();
    for arg in args {
        match arg {
            Expr::Range { sheet, start, end } => {
                let range = CellRange::new(start.addr, end.addr);
                aggregate_range(&mut acc, sheet.as_ref(), range, host, src);
            }
            // A single cell across sheets aggregates like a one-cell range (FR-062).
            Expr::Ref {
                sheet: Some(span @ SheetSpan::Across(_, _)),
                at,
            } => {
                let range = CellRange::new(at.addr, at.addr);
                aggregate_range(&mut acc, Some(span), range, host, src);
            }
            other => match eval(other, host, src) {
                Value::Number(n) => acc.push(n),
                Value::Typed(t) => acc.push(t.value()),
                Value::Bool(b) => acc.push(if b { 1.0 } else { 0.0 }),
                Value::Empty => {}
                Value::Error(e) => acc.note_error(e),
                // A direct text argument is a type error, not a skipped value.
                Value::Text(_) => acc.note_error(ErrorKind::Value),
            },
        }
    }
    acc.finish(agg)
}
