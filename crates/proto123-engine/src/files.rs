//! Spreadsheet files as the engine sees them (Spec 002 T057, T082): the save encoding, the load
//! decoding, the content-first format detection (research R18), and the naming rules shared by
//! Save and Open (FR-015 to FR-021).

use crate::document::SourceFormat;
use crate::io::UtcMillis;
use crate::sheets::normalize_spans;
use chrono::DateTime;
use proto123_csv::{CsvError, Delimiter};
use proto123_model::{CellContent, Workbook};
use proto123_ods::{OdsError, SaveMeta, read_ods, write_ods};
use proto123_package::{Budget, LoadReport, Loaded, Package, ReadLimits};
use proto123_xlsx::{XlsxError, read_xlsx};

/// Media type of the `.ods` package (contracts/ods-mapping.md §1).
pub const ODS_MIME: &str = "application/vnd.oasis.opendocument.spreadsheet";
const GENERATOR: &str = concat!("Proto123/", env!("CARGO_PKG_VERSION"));
/// The signature of a compound (OLE2) file, which legacy and encrypted workbooks use.
const COMPOUND_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Extensions that name a package format. A file under one of them that is not a package is
/// corrupt, not text (research R18).
const PACKAGE_EXTENSIONS: &[&str] = &["ods", "ots", "odt", "xlsx", "xlsm", "xlsb", "xls"];

/// What a file's bytes say it is (research R18). Decided from content first; the name only
/// decides between CSV and TSV and marks a non-package file as corrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A package with a `mimetype` entry. The `.ods` reader checks its media type.
    Ods,
    /// An OOXML workbook (`.xlsx`), in the transitional or the strict variant.
    Xlsx,
    /// A macro-enabled OOXML workbook (`.xlsm`).
    MacroXlsx,
    /// A binary OOXML workbook (`.xlsb`).
    BinaryXlsx,
    /// A ZIP package that is neither ODF nor OOXML.
    OtherZip,
    /// A compound file with the `EncryptedPackage` stream.
    Encrypted,
    /// A compound file without an encryption stream: a legacy binary spreadsheet.
    LegacyBinary,
    /// Not a package, though its name claims one.
    NotPackage,
    Csv,
    Tsv,
}

/// Why a file could not be loaded. None carries raw library text (FR-040).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// The content is a kind this build does not read yet, or is not a readable kind at all.
    Unsupported(Kind),
    Ods(OdsError),
    /// A CSV or TSV file rejected at a line (FR-063).
    Csv(CsvError),
    /// An `.xlsx` workbook that cannot be read (FR-055 to FR-058).
    Xlsx(XlsxError),
}

/// A decoded file: the workbook, its load report, and the format it was read from.
pub struct Decoded {
    pub workbook: Workbook,
    pub report: LoadReport,
    pub format: SourceFormat,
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

/// Decides what `bytes` are. `name` is used only for the CSV/TSV choice and to flag a
/// non-package file that claims a package extension.
pub fn detect(name: &str, bytes: &[u8]) -> Kind {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return detect_zip(bytes);
    }
    if bytes.starts_with(&COMPOUND_SIGNATURE) {
        return if contains_utf16le(bytes, "EncryptedPackage") {
            Kind::Encrypted
        } else {
            Kind::LegacyBinary
        };
    }
    let extension = extension_of(name);
    if PACKAGE_EXTENSIONS.contains(&extension.as_str()) {
        return Kind::NotPackage;
    }
    match extension.as_str() {
        "tsv" | "tab" => Kind::Tsv,
        _ => Kind::Csv,
    }
}

/// A ZIP is ODF when it has `mimetype`, OOXML when it has `[Content_Types].xml` whose main part
/// has a workbook content type, and otherwise an unsupported package. A ZIP that cannot be
/// opened goes to the `.ods` reader, which reports the exact package rule it broke.
fn detect_zip(bytes: &[u8]) -> Kind {
    let limits = ReadLimits::default();
    let Ok(package) = Package::open(bytes, &limits) else {
        return Kind::Ods;
    };
    let names: Vec<&str> = package.names().collect();
    if names.contains(&"mimetype") {
        return Kind::Ods;
    }
    if !names.contains(&"[Content_Types].xml") {
        return Kind::OtherZip;
    }
    let mut budget = Budget::new(limits.decompressed_bytes);
    let Ok(types) = package.read("[Content_Types].xml", &mut budget) else {
        return Kind::OtherZip;
    };
    let types = String::from_utf8_lossy(&types);
    if types.contains("sheet.binary.macroEnabled.main") {
        Kind::BinaryXlsx
    } else if types.contains("macroEnabled.main+xml") {
        Kind::MacroXlsx
    } else if types.contains("spreadsheetml.sheet.main+xml") {
        Kind::Xlsx
    } else {
        Kind::OtherZip
    }
}

/// Reads a loaded file by its content: `.ods`, `.xlsx`, and CSV or TSV. The other kinds are
/// `Unsupported` (FR-058).
pub fn decode(name: &str, bytes: &[u8]) -> Result<Decoded, FileError> {
    match detect(name, bytes) {
        Kind::Csv => read_text_sheet(name, bytes, Delimiter::Comma, SourceFormat::Csv),
        Kind::Tsv => read_text_sheet(name, bytes, Delimiter::Tab, SourceFormat::Tsv),
        Kind::Ods => {
            let Loaded {
                mut workbook,
                report,
            } = read_ods(bytes, &ReadLimits::default()).map_err(FileError::Ods)?;
            normalize_formula_spans(&mut workbook);
            Ok(Decoded {
                workbook,
                report,
                format: SourceFormat::Ods,
            })
        }
        Kind::Xlsx => {
            let Loaded {
                mut workbook,
                report,
            } = read_xlsx(bytes, &ReadLimits::default()).map_err(FileError::Xlsx)?;
            normalize_formula_spans(&mut workbook);
            Ok(Decoded {
                workbook,
                report,
                format: SourceFormat::Xlsx,
            })
        }
        other => Err(FileError::Unsupported(other)),
    }
}

/// A CSV or TSV file as one sheet named after the file (FR-031, contracts/csv-import.md §3).
fn read_text_sheet(
    name: &str,
    bytes: &[u8],
    delimiter: Delimiter,
    format: SourceFormat,
) -> Result<Decoded, FileError> {
    let Loaded { workbook, report } = proto123_csv::read_csv(
        bytes,
        delimiter,
        &document_name(name),
        &ReadLimits::default(),
    )
    .map_err(FileError::Csv)?;
    Ok(Decoded {
        workbook,
        report,
        format,
    })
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

/// The lower-cased extension of a file name, or empty when it has none.
fn extension_of(name: &str) -> String {
    match base_name(name).rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Whether `needle` occurs in `bytes` as UTF-16LE text.
fn contains_utf16le(bytes: &[u8], needle: &str) -> bool {
    let encoded: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.windows(encoded.len()).any(|window| window == encoded)
}
