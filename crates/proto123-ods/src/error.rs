//! Typed failures of the `.ods` codec (data-model `OdsError`). Each variant names the rule it
//! broke; none carries a raw library message (FR-030).

use proto123_package::PackageError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OdsError {
    Package(PackageError),
    /// A valid ODF package of another type, such as text or presentation.
    NotSpreadsheet {
        media_type: String,
    },
    MimetypeNotFirst,
    MimetypeCompressed,
    MimetypeExtraField,
    MimetypeWrongBytes,
    EncryptedPackage,
    /// The manifest names a part that is missing, or a required part is not in the package.
    ManifestMismatch(String),
    DuplicateSheetName(String),
    /// A value that cannot be read as its declared type; `part` names the XML part.
    BadValue {
        part: &'static str,
        detail: String,
    },
    /// A populated cell outside the grid.
    Coordinate,
}

impl From<PackageError> for OdsError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}
