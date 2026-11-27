//! L3 `.ods` codec: reads and writes ODF 1.3 spreadsheet packages (contracts/ods-mapping.md).

mod error;
mod leftout;
mod read;
mod write;

pub use error::OdsError;
pub use proto123_package::{Loaded, ReadLimits};
pub use read::read_ods;
pub use write::{SaveMeta, write_ods};
