//! L0 value types: numbers, text, booleans, error tokens, typed numbers, and FR-006 display
//! formatting.

mod datetime;
mod display;
mod parse;

pub use datetime::{
    date_to_serial, format_clock_time, format_iso_date, format_iso_datetime, format_iso_duration,
    format_short_date, parse_clock_time, parse_iso_date, parse_iso_datetime, parse_iso_duration,
    serial_to_date,
};
pub use display::{format_full, format_general};
pub use parse::parse_plain_number;

use std::fmt;

/// Longest text a cell can hold, in Unicode code points (FR-063).
pub const MAX_TEXT: usize = 32_767;

/// Spreadsheet error kinds with their display tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    Div0,
    Ref,
    Name,
    Value,
    Circ,
}

impl ErrorKind {
    pub fn token(self) -> &'static str {
        match self {
            Self::Div0 => "#DIV/0!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Value => "#VALUE!",
            Self::Circ => "#CIRC!",
        }
    }
}

/// Three ASCII upper-case letters (ISO 4217 shape).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CurrencyCode([u8; 3]);

impl CurrencyCode {
    /// `None` unless `code` is exactly three ASCII upper-case letters.
    pub fn new(code: &str) -> Option<Self> {
        match *code.as_bytes() {
            [a, b, c] if [a, b, c].iter().all(u8::is_ascii_uppercase) => Some(Self([a, b, c])),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

/// What a number means for display (research R13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumKind {
    /// Stored as the ratio: `25%` is `0.25`.
    Percent,
    Currency(Option<CurrencyCode>),
    /// Days since `1899-12-30`, a whole number.
    Date,
    /// Days since `1899-12-30`, with a fraction for the time of day.
    DateTime,
    /// A duration in days; may be negative or at least one.
    Time,
}

/// A number with a display kind. `value` is always finite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypedNumber {
    kind: NumKind,
    value: f64,
}

impl TypedNumber {
    /// `None` when `value` is not finite.
    pub fn new(kind: NumKind, value: f64) -> Option<Self> {
        value.is_finite().then_some(Self { kind, value })
    }

    pub fn kind(&self) -> NumKind {
        self.kind
    }

    pub fn value(&self) -> f64 {
        self.value
    }
}

/// A computed or entered cell value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    /// Always finite (see [`Value::number`]).
    Number(f64),
    /// At most [`MAX_TEXT`] code points (see [`Value::text`]).
    Text(String),
    Bool(bool),
    Error(ErrorKind),
    /// Acts as its number in arithmetic, comparisons, and aggregates.
    Typed(TypedNumber),
}

impl Value {
    /// Wraps a float, mapping non-finite results to `#VALUE!` so the invariant holds.
    pub fn number(n: f64) -> Self {
        if n.is_finite() {
            Self::Number(n)
        } else {
            Self::Error(ErrorKind::Value)
        }
    }

    /// Wraps text, mapping text longer than [`MAX_TEXT`] code points to `#VALUE!`.
    pub fn text(s: impl Into<String>) -> Self {
        let s = s.into();
        if s.chars().take(MAX_TEXT + 1).count() > MAX_TEXT {
            Self::Error(ErrorKind::Value)
        } else {
            Self::Text(s)
        }
    }

    /// The number this value acts as: a `Number`, or a `Typed` value's number.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Typed(t) => Some(t.value()),
            _ => None,
        }
    }

    /// Text shown in the grid for this value at the given cell width (FR-005, FR-006).
    pub fn grid_text(&self, width: usize) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Number(n) => format_general(*n, width),
            Self::Text(s) => s.clone(),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
            Self::Error(e) => e.token().to_owned(),
            Self::Typed(t) => t.grid_text(width),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => f.write_str(&format_full(*n)),
            Self::Typed(t) => f.write_str(&t.formula_text()),
            other => f.write_str(&other.grid_text(usize::MAX)),
        }
    }
}
