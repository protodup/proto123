//! Typed failures of the package layer (data-model `PackageError`, `LimitKind`). None carries a
//! raw library or OS message, so every variant maps to a catalog string (FR-030).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    InputSize,
    Decompressed,
    XmlDepth,
    Sheets,
    Cells,
    TextLength,
    GridBounds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmlError {
    /// Not well-formed XML, or a construct the guarded reader does not accept at all.
    Malformed,
    /// A `DOCTYPE` declaration (entity expansion is never allowed).
    Doctype,
    /// An entity other than the five predefined ones, or a character reference that is not a
    /// legal XML character.
    Reference,
    /// A byte-order mark or a declared encoding other than UTF-8.
    Encoding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageError {
    NotZip,
    Truncated,
    /// Structurally invalid data; the string names what was wrong.
    Corrupt(&'static str),
    Encrypted,
    UnsupportedCompression(u16),
    TooManyEntries,
    DuplicateEntry,
    MissingPart(String),
    Limit(LimitKind),
    Xml(XmlError),
}
