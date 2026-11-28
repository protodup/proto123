//! Typed failures of the `.xlsx` reader (data-model `XlsxError`, `XlsxKind`). None carries raw
//! library text, so every variant maps to a catalog string (FR-058, FR-040).

use proto123_package::PackageError;

/// Why a package is refused before its content is read (FR-058).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XlsxKind {
    /// The ISO strict OOXML variant (`http://purl.oclc.org/ooxml/…`).
    Strict,
    /// A macro-enabled workbook (`.xlsm`).
    MacroEnabled,
    /// A binary workbook (`.xlsb`).
    Binary,
    /// A compound file with an `EncryptedPackage` stream.
    Encrypted,
    /// A compound file without encryption: a legacy `.xls` workbook.
    LegacyBinary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XlsxError {
    Package(PackageError),
    Unsupported(XlsxKind),
    /// A part the package must contain is absent (for example the workbook).
    MissingPart(String),
    /// A relationship names a part the package does not contain.
    MissingRelationship(String),
    SharedStringIndex(u32),
    /// A cell reference outside the grid, or not a reference, on a cell that holds content.
    CellReference(String),
    DuplicateCell(String),
    DuplicateSheetName(String),
    /// Any other malformed value; the string names the element or attribute.
    BadValue(String),
}

impl From<PackageError> for XlsxError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}
