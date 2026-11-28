//! `.xlsx` import (contracts/xlsx-import.md; FR-055 to FR-058). Read only: Proto123 never writes
//! this format. The reader follows ECMA-376 Parts 1 and 2 (clean room, constitution rule 24).
//! Everything the slice does not model is reported in the load report, never dropped silently.

mod dates;
mod error;
mod package;
mod sheet;
mod sst;
mod styles;
mod workbook;
mod xml;

pub use error::{XlsxError, XlsxKind};

use crate::package::{Relationship, of_type, overrides, parse_rels, rels_part_of, resolve};
use crate::sheet::{Context, Tally, read_sheet};
use crate::styles::{Styles, parse_styles};
use crate::workbook::parse_workbook;
use crate::xml::STRICT_MARKER;
use proto123_coord::SheetId;
use proto123_model::{Workbook, Worksheet, fold_name};
use proto123_package::{Budget, LeftOut, LoadReport, Loaded, Package, PackageError, ReadLimits};

/// The signature of a compound (OLE2) file, which legacy and encrypted workbooks use.
const COMPOUND_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Reads an `.xlsx` package into a workbook. Each refusal is typed; nothing panics on bad input.
pub fn read_xlsx(bytes: &[u8], limits: &ReadLimits) -> Result<Loaded, XlsxError> {
    if bytes.starts_with(&COMPOUND_SIGNATURE) {
        let kind = if contains_utf16le(bytes, "EncryptedPackage") {
            XlsxKind::Encrypted
        } else {
            XlsxKind::LegacyBinary
        };
        return Err(XlsxError::Unsupported(kind));
    }
    let package = Package::open(bytes, limits)?;
    let mut budget = Budget::new(limits.decompressed_bytes);

    let root_rels = parse_rels(
        &read_required(&package, "_rels/.rels", &mut budget)?,
        limits,
    )?;
    let office = of_type(&root_rels, "/officeDocument")
        .ok_or_else(|| XlsxError::MissingPart("workbook".to_owned()))?;
    let workbook_path = resolve("", &office.target)?;

    let types = read_required(&package, "[Content_Types].xml", &mut budget)?;
    let content_types = overrides(&types, limits)?;
    if let Some((_, kind)) = content_types
        .iter()
        .find(|(part, _)| *part == workbook_path)
    {
        if kind.contains("sheet.binary.macroEnabled.main") {
            return Err(XlsxError::Unsupported(XlsxKind::Binary));
        }
        if kind.contains("sheet.macroEnabled.main") {
            return Err(XlsxError::Unsupported(XlsxKind::MacroEnabled));
        }
    }

    let workbook_xml = read_required(&package, &workbook_path, &mut budget)?;
    let types_text = String::from_utf8_lossy(&types);
    let workbook_text = String::from_utf8_lossy(&workbook_xml);
    if types_text.contains(STRICT_MARKER) || workbook_text.contains(STRICT_MARKER) {
        return Err(XlsxError::Unsupported(XlsxKind::Strict));
    }
    let part = parse_workbook(&workbook_xml, limits)?;

    let mut report = LoadReport::default();
    let wb_rels = read_rels(&package, &rels_part_of(&workbook_path), limits, &mut budget)?;
    note_external(&wb_rels, &mut report);

    let (sst, rich) = match of_type(&wb_rels, "/sharedStrings") {
        Some(rel) => {
            let part_name = resolve(&workbook_path, &rel.target)
                .map_err(|_| XlsxError::MissingRelationship(rel.target.clone()))?;
            let xml = read_target(&package, &part_name, &rel.target, &mut budget)?;
            let shared = sst::parse_sst(&xml, limits)?;
            (shared.items, shared.rich)
        }
        None => (Vec::new(), false),
    };
    if rich {
        report.left_out.insert(LeftOut::RichTextFormatting);
    }
    let styles = match of_type(&wb_rels, "/styles") {
        Some(rel) => {
            let part_name = resolve(&workbook_path, &rel.target)
                .map_err(|_| XlsxError::MissingRelationship(rel.target.clone()))?;
            let xml = read_target(&package, &part_name, &rel.target, &mut budget)?;
            parse_styles(&xml, limits)?
        }
        None => Styles::none(),
    };

    let mut workbook = Workbook::new();
    let mut targets: Vec<(String, String, String, SheetId)> = Vec::new();
    for entry in &part.sheets {
        let rel = wb_rels
            .iter()
            .find(|r| r.id == entry.rel_id && !r.external)
            .ok_or_else(|| XlsxError::MissingRelationship(entry.rel_id.clone()))?;
        if !rel.kind.ends_with("/worksheet") {
            report.left_out.insert(LeftOut::ChartOrDialogSheets);
            continue;
        }
        if targets.len() >= limits.sheets {
            return Err(PackageError::Limit(proto123_package::LimitKind::Sheets).into());
        }
        let folded = fold_name(&entry.name);
        // The workbook's default sheet is not a candidate: the first worksheet takes its place.
        if targets
            .iter()
            .any(|(name, _, _, _)| fold_name(name) == folded)
        {
            return Err(XlsxError::DuplicateSheetName(entry.name.clone()));
        }
        let part_name = resolve(&workbook_path, &rel.target)?;
        let id = add_sheet(&mut workbook, &entry.name, targets.is_empty())?;
        if entry.hidden {
            report.left_out.insert(LeftOut::HiddenContent);
        }
        targets.push((entry.name.clone(), part_name, rel.target.clone(), id));
    }
    if targets.is_empty() {
        return Err(XlsxError::BadValue("no worksheets".to_owned()));
    }
    if part.defined_names {
        report.left_out.insert(LeftOut::NamedRanges);
    }

    let mut tally = Tally {
        report,
        populated: 0,
    };
    for (_, part_name, target, id) in targets {
        let xml = read_target(&package, &part_name, &target, &mut budget)?;
        let sheet_rels = read_rels(&package, &rels_part_of(&part_name), limits, &mut budget)?;
        note_external(&sheet_rels, &mut tally.report);
        if sheet_rels.iter().any(|r| r.kind.ends_with("/comments")) {
            tally.report.left_out.insert(LeftOut::Comments);
        }
        let ctx = Context {
            sst: &sst,
            styles: &styles,
            date1904: part.date1904,
            limits,
        };
        let sheet = workbook
            .sheet_mut(id)
            .ok_or_else(|| XlsxError::BadValue("sheet".to_owned()))?;
        read_sheet(&xml, &ctx, &mut tally, sheet)?;
    }
    Ok(Loaded {
        workbook,
        report: tally.report,
    })
}

/// Adds a worksheet at the end of the tab order. The first one takes the workbook's default
/// sheet, which is renamed.
fn add_sheet(workbook: &mut Workbook, name: &str, first: bool) -> Result<SheetId, XlsxError> {
    if first {
        let id = workbook
            .sheets()
            .first()
            .map(|sheet| sheet.id)
            .ok_or_else(|| XlsxError::BadValue("sheet".to_owned()))?;
        workbook
            .set_name(id, name)
            .map_err(|_| XlsxError::BadValue("sheet name".to_owned()))?;
        return Ok(id);
    }
    let id = workbook.alloc_id();
    let index = workbook.sheets().len();
    workbook
        .insert_sheet(index, Worksheet::new(id, name))
        .map_err(|_| XlsxError::BadValue("sheet name".to_owned()))?;
    Ok(id)
}

fn note_external(rels: &[Relationship], report: &mut LoadReport) {
    if rels.iter().any(|r| r.external) {
        report.left_out.insert(LeftOut::OtherSheetContent);
    }
}

/// A relationships part, or none when the package has no such part.
fn read_rels(
    package: &Package<'_>,
    part: &str,
    limits: &ReadLimits,
    budget: &mut Budget,
) -> Result<Vec<Relationship>, XlsxError> {
    match package.read(part, budget) {
        Ok(xml) => parse_rels(&xml, limits),
        Err(PackageError::MissingPart(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn read_required(
    package: &Package<'_>,
    part: &str,
    budget: &mut Budget,
) -> Result<Vec<u8>, XlsxError> {
    package.read(part, budget).map_err(|error| match error {
        PackageError::MissingPart(_) => XlsxError::MissingPart(part.to_owned()),
        other => other.into(),
    })
}

/// A part a relationship names: a missing one is `MissingRelationship` (contract §1).
fn read_target(
    package: &Package<'_>,
    part: &str,
    target: &str,
    budget: &mut Budget,
) -> Result<Vec<u8>, XlsxError> {
    package.read(part, budget).map_err(|error| match error {
        PackageError::MissingPart(_) => XlsxError::MissingRelationship(target.to_owned()),
        other => other.into(),
    })
}

/// Whether `needle` occurs in `bytes` as UTF-16LE text.
fn contains_utf16le(bytes: &[u8], needle: &str) -> bool {
    let encoded: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.windows(encoded.len()).any(|window| window == encoded)
}
