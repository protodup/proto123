//! RFC 4180 CSV and TSV import (contracts/csv-import.md; FR-031 to FR-033, FR-063). Read only:
//! Proto123 never writes CSV or TSV (constitution Principle IV).

mod classify;
mod parse;

use proto123_coord::CellAddr;
use proto123_model::Workbook;
use proto123_package::{LoadReport, Loaded, ReadLimits};

/// The field separator of the source (FR-032).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    Comma,
    Tab,
}

impl Delimiter {
    pub fn as_char(self) -> char {
        match self {
            Self::Comma => ',',
            Self::Tab => '\t',
        }
    }
}

/// Why a CSV or TSV source was rejected, and the line where the problem is (FR-063, US6 scenario 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvError {
    pub line: u32,
    pub kind: CsvErrorKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvErrorKind {
    /// The line is where the quoted field began.
    UnterminatedQuote,
    /// The line holds the first byte that is not UTF-8.
    InvalidUtf8,
    TooManyRows,
    TooManyColumns,
    TextTooLong,
    TooManyCells,
    /// Reported at line 1: the input is refused before any of it is read.
    InputTooLarge,
}

/// Reads CSV or TSV bytes into one sheet named `sheet_name`, or `Sheet1` when that name cannot be
/// a sheet name. Each field is classified as FR-031 describes, and formulas are not calculated here.
pub fn read_csv(
    bytes: &[u8],
    delimiter: Delimiter,
    sheet_name: &str,
    limits: &ReadLimits,
) -> Result<Loaded, CsvError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limits.input_bytes {
        return Err(CsvError {
            line: 1,
            kind: CsvErrorKind::InputTooLarge,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|error| CsvError {
        line: line_of_byte(bytes, error.valid_up_to()),
        kind: CsvErrorKind::InvalidUtf8,
    })?;
    // A leading byte-order mark is not data (contract §1).
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let records = parse::tokenize(text, delimiter.as_char(), limits)?;
    build(&records, sheet_name, limits)
}

/// The 1-based line that holds byte `index`: one more than the line ends before it.
fn line_of_byte(bytes: &[u8], index: usize) -> u32 {
    let before = bytes
        .get(..index)
        .unwrap_or_default()
        .iter()
        .filter(|&&b| b == b'\n')
        .count();
    u32::try_from(before).unwrap_or(u32::MAX).saturating_add(1)
}

fn build(
    records: &[Vec<parse::Field>],
    sheet_name: &str,
    limits: &ReadLimits,
) -> Result<Loaded, CsvError> {
    let mut workbook = Workbook::new();
    let Some(id) = workbook.sheets().first().map(|sheet| sheet.id) else {
        // `Workbook::new` always has its first sheet; an empty book is the honest fallback.
        return Ok(Loaded {
            workbook,
            report: LoadReport::default(),
        });
    };
    // A name the workbook would refuse keeps the default `Sheet1` (contract §3).
    let name = if workbook.check_new_name(sheet_name, None).is_ok() {
        sheet_name
    } else {
        "Sheet1"
    };
    // The name was checked above, so the default sheet keeps `Sheet1` only when it is refused.
    let _ = workbook.set_name(id, name);

    let mut report = LoadReport::default();
    let mut populated: u64 = 0;
    for (row, fields) in records.iter().enumerate() {
        for (col, field) in fields.iter().enumerate() {
            if field.text.is_empty() {
                continue;
            }
            let too_many_rows = CsvError {
                line: field.line,
                kind: CsvErrorKind::TooManyRows,
            };
            let addr = u32::try_from(col)
                .ok()
                .zip(u32::try_from(row).ok())
                .and_then(|(col, row)| CellAddr::new(col, row))
                .ok_or(too_many_rows)?;
            populated += 1;
            if populated > limits.cells {
                return Err(CsvError {
                    line: field.line,
                    kind: CsvErrorKind::TooManyCells,
                });
            }
            let (content, unparsed) = classify::classify(&field.text);
            if unparsed {
                report.unparsed_csv_formulas += 1;
            }
            if let Some(sheet) = workbook.sheet_mut(id) {
                sheet.cells.set_content(addr, Some(content));
            }
        }
    }
    Ok(Loaded { workbook, report })
}
