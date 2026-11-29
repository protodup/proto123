//! `.ods` reader and round-trip contract (T047; contracts/ods-mapping.md §3, FR-029 to FR-031,
//! FR-054). Hand-built packages come from `proto123-package`'s writer, with one byte patch for
//! the extra-field rule, which that writer never produces.

use crate::common::{fixture_workbook, formula, protected, save_meta};
use proto123_model::{CellContent, Workbook};
use proto123_ods::{OdsError, read_ods, write_ods};
use proto123_package::{PackageWriter, ReadLimits};

const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";
const DOS_TIME: u32 = 0x5A21_6000;
const NS: &str = r##"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""##;

fn document(body: &str) -> String {
    format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {NS} office:version="1.3"><office:automatic-styles/><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"##
    )
}

fn table(name: &str, rows: &str) -> String {
    format!(r##"<table:table table:name="{name}"><table:table-column/>{rows}</table:table>"##)
}

fn manifest(extra_entry: &str) -> String {
    format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest {NS} manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="{MIMETYPE}" manifest:version="1.3"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>{extra_entry}</manifest:manifest>"##
    )
}

const META: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3"><office:meta/></office:document-meta>"##;

const STYLES: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" office:version="1.3"><office:styles/><office:master-styles/></office:document-styles>"##;

/// Writes the parts in the given order: `(name, bytes, deflate?)`.
fn package(parts: &[(&str, Vec<u8>, bool)]) -> Vec<u8> {
    let mut writer = PackageWriter::new();
    for (name, data, deflate) in parts {
        if *deflate {
            writer.add_deflated(name, data);
        } else {
            writer.add_stored(name, data);
        }
    }
    writer.finish(DOS_TIME)
}

/// A conformant spreadsheet package around `content`, with the mimetype first and stored.
fn ods(content: &str) -> Vec<u8> {
    ods_with(&manifest(""), content)
}

fn ods_with(manifest_xml: &str, content: &str) -> Vec<u8> {
    package(&[
        ("mimetype", MIMETYPE.as_bytes().to_vec(), false),
        (
            "META-INF/manifest.xml",
            manifest_xml.as_bytes().to_vec(),
            true,
        ),
        ("meta.xml", META.as_bytes().to_vec(), true),
        ("styles.xml", STYLES.as_bytes().to_vec(), true),
        ("content.xml", document(content).into_bytes(), true),
    ])
}

fn read(bytes: &[u8]) -> Result<proto123_package::Loaded, OdsError> {
    read_ods(bytes, &ReadLimits::default())
}

/// Adds a 4-byte local extra field to the first entry (the mimetype) and shifts every later
/// offset by four, so the central directory stays the truth.
fn with_mimetype_extra_field(bytes: &[u8]) -> Vec<u8> {
    let name_len = usize::from(u16::from_le_bytes([bytes[26], bytes[27]]));
    let insert_at = 30 + name_len;
    let mut out = bytes.to_vec();
    out[28..30].copy_from_slice(&4u16.to_le_bytes());
    out.splice(insert_at..insert_at, [0xAD, 0xDE, 0, 0]);

    let end = out.len();
    let cd_at = |out: &[u8], at: usize| {
        u32::from_le_bytes(out[at..at + 4].try_into().expect("4 bytes")) as usize
    };
    let cd_offset = cd_at(&out, end - 6) + 4;
    out[end - 6..end - 2].copy_from_slice(&(cd_offset as u32).to_le_bytes());

    let mut at = cd_offset;
    while out[at..at + 4] == [0x50, 0x4b, 0x01, 0x02] {
        let offset_at = at + 42;
        let local = cd_at(&out, offset_at) + 4;
        out[offset_at..offset_at + 4].copy_from_slice(&(local as u32).to_le_bytes());
        let name = usize::from(u16::from_le_bytes([out[at + 28], out[at + 29]]));
        let extra = usize::from(u16::from_le_bytes([out[at + 30], out[at + 31]]));
        let comment = usize::from(u16::from_le_bytes([out[at + 32], out[at + 33]]));
        at += 46 + name + extra + comment;
    }
    out
}

/// Every populated cell of every sheet in `original` is present in `loaded` with the same
/// content, and no extra cells appear.
fn assert_same_workbook(original: &Workbook, loaded: &Workbook) {
    let names = |wb: &Workbook| {
        wb.sheets()
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(original), names(loaded));

    for (a, b) in original.sheets().iter().zip(loaded.sheets()) {
        let mut checked = 0;
        for (at, cell) in a.cells.iter() {
            let other = b
                .cells
                .cell(at)
                .unwrap_or_else(|| panic!("{}!{}{} missing", b.name, at.col(), at.row()));
            assert!(
                cell.content.same_content(&other.content),
                "{}!{}:{} differs: {:?} vs {:?}",
                b.name,
                at.col(),
                at.row(),
                cell.content,
                other.content
            );
            checked += 1;
        }
        assert_eq!(checked, b.cells.populated(), "extra cells on {}", b.name);
    }
}

#[test]
fn every_content_kind_formula_form_and_sheet_survives_a_write_and_read() {
    let original = fixture_workbook();
    let loaded = read(&write_ods(&original, &save_meta())).expect("own output reads back");

    assert_same_workbook(&original, &loaded.workbook);
    assert!(
        loaded.report.left_out.is_empty(),
        "{:?}",
        loaded.report.left_out
    );
    assert_eq!(loaded.report.protected_formulas, 1);
    assert_eq!(loaded.report.formulas_as_values, 0);
}

#[test]
fn column_widths_and_creation_date_survive() {
    let original = fixture_workbook();
    let loaded = read(&write_ods(&original, &save_meta())).expect("own output reads back");

    assert_eq!(
        loaded.workbook.sheets()[0].columns,
        original.sheets()[0].columns
    );
    assert_eq!(loaded.workbook.meta.created, original.meta.created);
}

#[test]
fn a_repeated_formula_cell_is_shifted_by_its_offset_for_each_copy() {
    // Row 1 is empty so the formula in row 2 refers to row 1 without referring to itself.
    let body = table(
        "Shift",
        r##"<table:table-row table:number-rows-repeated="1"><table:table-cell/></table:table-row><table:table-row><table:table-cell table:formula="of:=[.A1]+1" office:value-type="float" office:value="2" table:number-columns-repeated="3"/></table:table-row>"##,
    );
    let loaded = read(&ods(&body)).expect("well-formed package");
    let sheet = &loaded.workbook.sheets()[0];

    // The first copy is written for A2; each later copy moves the reference one column right.
    let expected = [("A2", "A1+1"), ("B2", "B1+1"), ("C2", "C1+1")];
    for (at, text) in expected {
        let cell = sheet.cells.cell(crate::common::addr(at)).expect(at);
        assert!(cell.content.same_content(&formula(text)), "{at}");
    }
}

#[test]
fn grouped_rows_and_columns_read_as_ungrouped() {
    let body = r##"<table:table table:name="Grouped"><table:table-column/><table:table-header-columns><table:table-column/></table:table-header-columns><table:table-header-rows><table:table-row><table:table-cell office:value-type="float" office:value="1"/></table:table-row></table:table-header-rows><table:table-row-group><table:table-row><table:table-cell office:value-type="float" office:value="2"/></table:table-row></table:table-row-group></table:table>"##;
    let loaded = read(&ods(body)).expect("well-formed package");
    let sheet = &loaded.workbook.sheets()[0];

    let a1 = sheet.cells.cell(crate::common::addr("A1")).expect("A1");
    let a2 = sheet.cells.cell(crate::common::addr("A2")).expect("A2");
    assert!(a1.content.same_content(&CellContent::Number(1.0)));
    assert!(a2.content.same_content(&CellContent::Number(2.0)));
}

#[test]
fn empty_repeats_past_the_grid_edge_load_with_no_cells() {
    let body = table(
        "Edge",
        r##"<table:table-row table:number-rows-repeated="2000000"><table:table-cell table:number-columns-repeated="99999999"/></table:table-row>"##,
    );
    let loaded = read(&ods(&body)).expect("empty repeats are position only");
    assert_eq!(loaded.workbook.sheets()[0].cells.populated(), 0);
}

#[test]
fn a_mimetype_that_is_not_first_is_rejected() {
    let bytes = package(&[
        ("META-INF/manifest.xml", manifest("").into_bytes(), true),
        ("mimetype", MIMETYPE.as_bytes().to_vec(), false),
        ("content.xml", document("").into_bytes(), true),
    ]);
    assert!(matches!(read(&bytes), Err(OdsError::MimetypeNotFirst)));
}

#[test]
fn a_compressed_mimetype_is_rejected() {
    let bytes = package(&[
        ("mimetype", MIMETYPE.as_bytes().to_vec(), true),
        ("META-INF/manifest.xml", manifest("").into_bytes(), true),
        ("content.xml", document("").into_bytes(), true),
    ]);
    assert!(matches!(read(&bytes), Err(OdsError::MimetypeCompressed)));
}

#[test]
fn a_mimetype_with_an_extra_field_is_rejected() {
    let bytes = with_mimetype_extra_field(&ods(""));
    assert!(matches!(read(&bytes), Err(OdsError::MimetypeExtraField)));
}

#[test]
fn a_mimetype_with_the_wrong_bytes_is_rejected() {
    for wrong in [
        "text/plain",
        "application/vnd.oasis.opendocument.spreadsheet\n",
    ] {
        let bytes = package(&[
            ("mimetype", wrong.as_bytes().to_vec(), false),
            ("META-INF/manifest.xml", manifest("").into_bytes(), true),
            ("content.xml", document("").into_bytes(), true),
        ]);
        assert!(
            matches!(read(&bytes), Err(OdsError::MimetypeWrongBytes)),
            "{wrong:?}"
        );
    }
}

#[test]
fn another_opendocument_type_is_not_a_spreadsheet() {
    let text = "application/vnd.oasis.opendocument.text";
    let bytes = package(&[
        ("mimetype", text.as_bytes().to_vec(), false),
        ("META-INF/manifest.xml", manifest("").into_bytes(), true),
        ("content.xml", document("").into_bytes(), true),
    ]);
    assert!(matches!(
        read(&bytes),
        Err(OdsError::NotSpreadsheet { media_type }) if media_type == text
    ));
}

#[test]
fn an_encrypted_package_is_rejected() {
    let entry = r##"<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"><manifest:encryption-data manifest:checksum-type="urn:oasis:names:tc:opendocument:sha256-1k"/></manifest:file-entry>"##;
    let bytes = ods_with(&manifest(entry), "");
    assert!(matches!(read(&bytes), Err(OdsError::EncryptedPackage)));
}

#[test]
fn a_manifest_entry_for_a_missing_part_is_rejected() {
    let entry = r##"<manifest:file-entry manifest:full-path="Pictures/missing.png" manifest:media-type="image/png"/>"##;
    let bytes = ods_with(&manifest(entry), "");
    assert!(matches!(
        read(&bytes),
        Err(OdsError::ManifestMismatch(path)) if path == "Pictures/missing.png"
    ));
}

#[test]
fn a_manifest_directory_entry_without_a_zip_entry_is_accepted() {
    // LibreOffice lists `Configurations2/` as a directory; the ZIP holds only its children.
    let entry = r##"<manifest:file-entry manifest:full-path="Configurations2/" manifest:media-type="application/vnd.sun.xml.ui.configuration"/>"##;
    let bytes = ods_with(&manifest(entry), &table("Sheet1", ""));
    assert!(read(&bytes).is_ok());
}

#[test]
fn sheet_names_that_differ_only_in_case_are_rejected() {
    let body = format!("{}{}", table("Income", ""), table("income", ""));
    assert!(matches!(
        read(&ods(&body)),
        Err(OdsError::DuplicateSheetName(_))
    ));
}

#[test]
fn an_unparsable_value_attribute_is_a_bad_value() {
    let body = table(
        "Bad",
        r##"<table:table-row><table:table-cell office:value-type="float" office:value="not-a-number"/></table:table-row>"##,
    );
    assert!(matches!(
        read(&ods(&body)),
        Err(OdsError::BadValue { part, .. }) if part == "content.xml"
    ));
}

#[test]
fn an_openformula_with_an_unknown_prefix_loads_as_its_cached_value() {
    let body = table(
        "Prefix",
        r##"<table:table-row><table:table-cell table:formula="oooc:=[.A1]+1" office:value-type="float" office:value="2"/></table:table-row>"##,
    );
    let loaded = read(&ods(&body)).expect("well-formed package");
    let cell = loaded.workbook.sheets()[0]
        .cells
        .cell(crate::common::addr("A1"))
        .expect("A1");

    assert!(cell.content.same_content(&CellContent::Number(2.0)));
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn an_msoxl_formula_loads_as_its_cached_value() {
    let body = table(
        "Ms",
        r##"<table:table-row><table:table-cell table:formula="msoxl:=A1+1" office:value-type="float" office:value="2"/></table:table-row>"##,
    );
    let loaded = read(&ods(&body)).expect("well-formed package");
    let cell = loaded.workbook.sheets()[0]
        .cells
        .cell(crate::common::addr("A1"))
        .expect("A1");

    assert!(cell.content.same_content(&CellContent::Number(2.0)));
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn an_openformula_syntax_error_loads_as_its_cached_value() {
    let body = table(
        "Syntax",
        r##"<table:table-row><table:table-cell table:formula="of:=[.A1" office:value-type="float" office:value="3"/></table:table-row>"##,
    );
    let loaded = read(&ods(&body)).expect("well-formed package");
    let cell = loaded.workbook.sheets()[0]
        .cells
        .cell(crate::common::addr("A1"))
        .expect("A1");

    assert!(cell.content.same_content(&CellContent::Number(3.0)));
    assert_eq!(loaded.report.formulas_as_values, 1);
}

#[test]
fn an_openformula_that_uses_an_unsupported_construct_is_protected() {
    let body = table(
        "Protected",
        r##"<table:table-row><table:table-cell table:formula="of:=[.A1]~[.B1]" office:value-type="string" office:string-value="#NAME?"/></table:table-row>"##,
    );
    let loaded = read(&ods(&body)).expect("well-formed package");
    let cell = loaded.workbook.sheets()[0]
        .cells
        .cell(crate::common::addr("A1"))
        .expect("A1");

    assert!(cell.content.same_content(&protected("of:=[.A1]~[.B1]")));
    assert_eq!(loaded.report.protected_formulas, 1);
    assert_eq!(loaded.report.formulas_as_values, 0);
}
