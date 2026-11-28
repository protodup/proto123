//! L3 package container: a ZIP reader and writer with resource budgets, and a guarded XML reader
//! shared by the `.ods` and `.xlsx` codecs (Spec 002 research R2, R4).

mod bytes;
mod error;
mod limits;
mod report;
mod xml;
mod zip_read;
mod zip_write;

pub use error::{LimitKind, PackageError, XmlError};
pub use limits::{Budget, ReadLimits};
pub use quick_xml::escape::escape;
pub use report::{LeftOut, LoadReport, Loaded};
pub use xml::{Attr, Event, GuardedReader, Start};
pub use zip_read::{LocalHeader, Package};
pub use zip_write::PackageWriter;
