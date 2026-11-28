//! Package tests (contracts/xlsx-import.md §1, §7; T114): content types, relationships, the
//! refusals that come before any part is read, and the shared decompression budget.

use crate::support::{Book, content_types, relationship, root_rels, sheet_data, worksheet, zip};
use proto123_package::{LeftOut, LimitKind, PackageError, ReadLimits};
use proto123_xlsx::{XlsxError, XlsxKind, read_xlsx};

const ONE_CELL: &str = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;

fn one_sheet() -> Book {
    Book::new().sheet("Sheet1", worksheet(&sheet_data(ONE_CELL)))
}

fn load(bytes: &[u8]) -> Result<proto123_package::Loaded, XlsxError> {
    read_xlsx(bytes, &ReadLimits::default())
}

#[test]
fn the_main_content_type_continues() {
    assert!(load(&one_sheet().bytes()).is_ok());
}

#[test]
fn macro_enabled_and_binary_main_parts_are_refused_by_kind() {
    let macro_book = Book {
        main_type: Some("application/vnd.ms-excel.sheet.macroEnabled.main+xml".to_owned()),
        ..one_sheet()
    };
    assert_eq!(
        load(&macro_book.bytes()),
        Err(XlsxError::Unsupported(XlsxKind::MacroEnabled))
    );
    let binary_book = Book {
        main_type: Some("application/vnd.ms-excel.sheet.binary.macroEnabled.main".to_owned()),
        ..one_sheet()
    };
    assert_eq!(
        load(&binary_book.bytes()),
        Err(XlsxError::Unsupported(XlsxKind::Binary))
    );
}

#[test]
fn strict_namespaces_in_the_workbook_are_refused() {
    let strict = Book {
        workbook_xml: Some(
            r#"<?xml version="1.0"?><workbook xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main" xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships"><sheets><sheet name="Sheet1" r:id="rId1"/></sheets></workbook>"#
                .to_owned(),
        ),
        ..one_sheet()
    };
    assert_eq!(
        load(&strict.bytes()),
        Err(XlsxError::Unsupported(XlsxKind::Strict))
    );
}

#[test]
fn compound_files_are_encrypted_or_legacy_before_any_package_read() {
    let compound = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    let mut encrypted = compound.to_vec();
    encrypted.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(
        load(&encrypted),
        Err(XlsxError::Unsupported(XlsxKind::Encrypted))
    );
    assert_eq!(
        load(&compound),
        Err(XlsxError::Unsupported(XlsxKind::LegacyBinary))
    );
}

#[test]
fn relationship_targets_resolve_against_the_source_folder() {
    let absolute = Book {
        targets: vec!["/xl/worksheets/sheet1.xml".to_owned()],
        ..one_sheet()
    };
    assert!(load(&absolute.bytes()).is_ok());
    let climbing = Book {
        targets: vec!["../xl/worksheets/sheet1.xml".to_owned()],
        ..one_sheet()
    };
    assert!(load(&climbing.bytes()).is_ok());
}

#[test]
fn a_target_above_the_root_is_missing() {
    let above = Book {
        targets: vec!["../../worksheets/sheet1.xml".to_owned()],
        ..one_sheet()
    };
    assert_eq!(
        load(&above.bytes()),
        Err(XlsxError::MissingRelationship(
            "../../worksheets/sheet1.xml".to_owned()
        ))
    );
}

#[test]
fn a_target_naming_no_part_is_missing_relationship() {
    let missing = Book {
        targets: vec!["worksheets/missing.xml".to_owned()],
        ..one_sheet()
    };
    assert_eq!(
        load(&missing.bytes()),
        Err(XlsxError::MissingRelationship(
            "worksheets/missing.xml".to_owned()
        ))
    );
}

#[test]
fn external_targets_are_skipped_and_reported() {
    let external = Book {
        workbook_rels_extra: relationship("rId9", "hyperlink", "https://example.invalid/", true),
        ..one_sheet()
    };
    let loaded = load(&external.bytes()).expect("loads");
    assert!(loaded.report.left_out.contains(&LeftOut::OtherSheetContent));
}

#[test]
fn a_package_with_no_workbook_is_missing_part() {
    let no_office = zip(&[
        (
            "_rels/.rels".to_owned(),
            root_rels("xl/workbook.xml")
                .replace("officeDocument", "image")
                .into_bytes(),
        ),
        (
            "[Content_Types].xml".to_owned(),
            content_types(&[]).into_bytes(),
        ),
    ]);
    assert_eq!(
        load(&no_office),
        Err(XlsxError::MissingPart("workbook".to_owned()))
    );
    let no_root = zip(&[(
        "[Content_Types].xml".to_owned(),
        content_types(&[]).into_bytes(),
    )]);
    assert_eq!(
        load(&no_root),
        Err(XlsxError::MissingPart("_rels/.rels".to_owned()))
    );
}

#[test]
fn every_part_read_shares_one_decompression_budget() {
    let book = one_sheet();
    let parts = book.parts();
    // The parts read for a one-sheet load: root rels, content types, workbook, workbook rels,
    // and the sheet. The sheet's own rels part is optional and absent, so it costs nothing.
    let needed = [
        "_rels/.rels",
        "[Content_Types].xml",
        "xl/workbook.xml",
        "xl/_rels/workbook.xml.rels",
        "xl/worksheets/sheet1.xml",
    ]
    .iter()
    .map(|name| {
        parts
            .iter()
            .find(|(n, _)| n == name)
            .map_or(0, |(_, d)| d.len() as u64)
    })
    .sum::<u64>();
    let exact = ReadLimits {
        decompressed_bytes: needed,
        ..ReadLimits::default()
    };
    assert!(read_xlsx(&book.bytes(), &exact).is_ok());
    let short = ReadLimits {
        decompressed_bytes: needed - 1,
        ..ReadLimits::default()
    };
    assert_eq!(
        read_xlsx(&book.bytes(), &short),
        Err(XlsxError::Package(PackageError::Limit(
            LimitKind::Decompressed
        )))
    );
}

#[test]
fn a_package_that_is_not_zip_is_a_package_error() {
    assert!(matches!(
        load(b"PK\x03\x04 not really"),
        Err(XlsxError::Package(_))
    ));
}

#[test]
fn an_unknown_relationship_id_on_a_sheet_is_missing_relationship() {
    let book = Book {
        workbook_xml: Some(
            r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId77"/></sheets></workbook>"#
                .to_owned(),
        ),
        ..one_sheet()
    };
    assert_eq!(
        load(&book.bytes()),
        Err(XlsxError::MissingRelationship("rId77".to_owned()))
    );
}
