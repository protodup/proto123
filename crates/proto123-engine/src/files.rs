//! Spreadsheet files as the engine sees them (Spec 002 T057): the save encoding, the load
//! decoding, and the naming rules shared by Save and Open (FR-015 to FR-021).

use crate::document::SourceFormat;
use crate::io::UtcMillis;
use crate::sheets::normalize_spans;
use chrono::DateTime;
use proto123_model::{CellContent, Workbook};
use proto123_ods::{OdsError, SaveMeta, read_ods, write_ods};
use proto123_package::{LoadReport, Loaded, ReadLimits};

/// Media type of the `.ods` package (contracts/ods-mapping.md §1).
pub const ODS_MIME: &str = "application/vnd.oasis.opendocument.spreadsheet";
const GENERATOR: &str = concat!("Proto123/", env!("CARGO_PKG_VERSION"));

/// Why a file could not be loaded. None carries raw library text (FR-040).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// The file type is not one this build reads.
    Unsupported,
    Ods(OdsError),
}

/// The workbook as an `.ods` package, saved at `now` (UTC, from the host clock).
pub fn encode(workbook: &Workbook, now: UtcMillis) -> Vec<u8> {
    let saved_at = DateTime::from_timestamp_millis(i64::try_from(now.0).unwrap_or(i64::MAX))
        .map_or(DateTime::UNIX_EPOCH.naive_utc(), |at| at.naive_utc());
    write_ods(
        workbook,
        &SaveMeta {
            saved_at,
            generator: GENERATOR,
        },
    )
}

/// Reads a loaded file. Only `.ods` is read so far; other types are `Unsupported` until their
/// stories add readers.
pub fn decode(name: &str, bytes: &[u8]) -> Result<(Workbook, LoadReport, SourceFormat), FileError> {
    if !has_extension(name, "ods") {
        return Err(FileError::Unsupported);
    }
    let Loaded {
        mut workbook,
        report,
    } = read_ods(bytes, &ReadLimits::default()).map_err(FileError::Ods)?;
    normalize_formula_spans(&mut workbook);
    Ok((workbook, report, SourceFormat::Ods))
}

/// Puts every reversed across-sheet span in tab order (FR-062), so a loaded formula reads the
/// same as one typed in tab order.
fn normalize_formula_spans(workbook: &mut Workbook) {
    let mut fixes = Vec::new();
    for ws in workbook.sheets() {
        for (addr, cell) in ws.cells.iter() {
            if let CellContent::Formula(f) = &cell.content {
                let normal = normalize_spans(workbook, f.clone());
                if normal != *f {
                    fixes.push((ws.id, addr, normal));
                }
            }
        }
    }
    for (sheet, addr, formula) in fixes {
        if let Some(ws) = workbook.sheet_mut(sheet) {
            ws.cells
                .set_content(addr, Some(CellContent::Formula(formula)));
        }
    }
}

/// The document name: the base name without its extension (data-model `Document.name`).
pub fn document_name(file: &str) -> String {
    let base = base_name(file);
    match base.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => base.to_owned(),
    }
}

/// The last path segment, for `/` and `\` separators alike.
pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn has_extension(name: &str, extension: &str) -> bool {
    base_name(name)
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
}
