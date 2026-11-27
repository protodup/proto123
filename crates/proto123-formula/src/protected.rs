use proto123_value::{ErrorKind, Value};

/// A formula the language cannot represent, kept as its original `table:formula` text
/// (Spec 002 FR-054). It shows `#NAME?`, is written back byte for byte, and is never shifted,
/// remapped, or renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtectedFormula {
    source: String,
}

impl ProtectedFormula {
    /// `None` unless `source` is an OpenFormula value, which starts with `of:`.
    pub fn new(source: String) -> Option<Self> {
        source.starts_with("of:").then_some(Self { source })
    }

    /// The original attribute value, verbatim.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// `=` followed by the text after the first `:=`, or the whole value when there is none.
    pub fn formula_bar_text(&self) -> String {
        match self.source.split_once(":=") {
            Some((_, body)) => format!("={body}"),
            None => self.source.clone(),
        }
    }

    pub fn value(&self) -> Value {
        Value::Error(ErrorKind::Name)
    }
}
