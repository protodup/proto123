use proto123_formula::{Formula, ProtectedFormula};
use proto123_value::{TypedNumber, Value, format_full};

/// Horizontal alignment of a label. Numbers are always right-aligned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Left,
    Right,
    Center,
}

/// What the user entered into a cell (the raw input, not the computed value).
#[derive(Clone, Debug, PartialEq)]
pub enum CellContent {
    /// Always finite; the engine rejects non-finite entries before they reach here.
    Number(f64),
    /// `prefix` is the alignment prefix the user typed (`'`, `"`, `^`), kept for the formula bar.
    /// `text` is at most `MAX_TEXT` code points and may contain `\n` and `\t`.
    Label {
        text: String,
        align: Alignment,
        prefix: Option<char>,
    },
    Formula(Formula),
    Bool(bool),
    Typed(TypedNumber),
    /// A formula the language cannot represent, kept as its original text (FR-054).
    Protected(ProtectedFormula),
}

impl CellContent {
    /// The fixed value of a cell that is not calculated. `None` for formulas, which the calc layer
    /// computes.
    pub fn constant_value(&self) -> Option<Value> {
        match self {
            Self::Number(n) => Some(Value::Number(*n)),
            Self::Label { text, .. } => Some(Value::Text(text.clone())),
            Self::Bool(b) => Some(Value::Bool(*b)),
            Self::Typed(t) => Some(Value::Typed(*t)),
            // A protected formula is never calculated: it always shows its fixed error (FR-054).
            Self::Protected(p) => Some(p.value()),
            Self::Formula(_) => None,
        }
    }

    /// Text the formula bar shows for this content (contracts/formula-grammar.md).
    pub fn formula_bar_text(&self) -> String {
        match self {
            Self::Number(n) => format_full(*n),
            Self::Label { text, prefix, .. } => match prefix {
                Some(p) => format!("{p}{text}"),
                None => text.clone(),
            },
            Self::Formula(f) => f.canonical.clone(),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            Self::Typed(t) => t.formula_text(),
            Self::Protected(p) => p.formula_bar_text(),
        }
    }

    /// Equality for round-trip checks (research R16, R17). Labels compare by text and
    /// alignment, so the typed prefix does not matter. Numbers compare bit-for-bit, so `-0`
    /// and `0` differ. Everything else compares by value.
    pub fn same_content(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.to_bits() == b.to_bits(),
            (
                Self::Label {
                    text: ta,
                    align: aa,
                    ..
                },
                Self::Label {
                    text: tb,
                    align: ab,
                    ..
                },
            ) => ta == tb && aa == ab,
            (Self::Typed(a), Self::Typed(b)) => {
                a.kind() == b.kind() && a.value().to_bits() == b.value().to_bits()
            }
            (a, b) => a == b,
        }
    }
}

/// The alignment prefix a left-aligned label needs to read back as text (research R16). A label
/// starting with a digit, a sign, or a prefix character would otherwise read as another kind of
/// content, so the formula bar shows `'` in front of it.
pub fn left_label_prefix(text: &str) -> Option<char> {
    match text.chars().next() {
        Some(c) if c.is_ascii_digit() || "-+.=@'\"^".contains(c) => Some('\''),
        None => Some('\''),
        _ => None,
    }
}
