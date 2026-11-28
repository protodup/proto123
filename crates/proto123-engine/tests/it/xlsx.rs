//! `.xlsx` opening through the host I/O protocol (T122; contracts/xlsx-import.md, FR-055 to
//! FR-059). Packages are built here from their XML parts, as a spreadsheet suite would write them.

use crate::common::{addr, session};
use proto123_engine::{Command, Effect, Session, SourceFormat, StringKey, UtcMillis};
use proto123_model::CellContent;
use proto123_package::PackageWriter;
use proto123_value::{ErrorKind, Value};

const NOW: UtcMillis = UtcMillis(1_700_000_000_000);
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WORKBOOK_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";

fn package(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut writer = PackageWriter::new();
    for (name, data) in parts {
        writer.add_deflated(name, data);
    }
    writer.finish(0x0021_0000)
}

fn content_types(workbook_type: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{workbook_type}"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#
    )
}

fn root_rels() -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    )
    .into_bytes()
}

/// A one-sheet workbook named `Data`, with `rows` as its `sheetData`.
fn one_sheet_book(rows: &str) -> Vec<u8> {
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#
    );
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
    );
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>"#
    );
    package(&[
        (
            "[Content_Types].xml",
            content_types(WORKBOOK_TYPE).into_bytes(),
        ),
        ("_rels/.rels", root_rels()),
        ("xl/workbook.xml", workbook.into_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.into_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.into_bytes()),
    ])
}

/// Opens `name` natively with `bytes`, as the host would answer a read.
fn open(name: &str, bytes: Vec<u8>) -> Session {
    let mut s = session();
    s.dispatch(Command::FileOpen);
    for c in name.chars() {
        s.dispatch(Command::PromptInput(c));
    }
    s.dispatch(Command::PromptSubmit);
    let token = s
        .take_effects(NOW)
        .into_iter()
        .find_map(|e| match e {
            Effect::ReadFile { token, .. } => Some(token),
            _ => None,
        })
        .expect("a read was queued");
    s.dispatch(Command::IoLoaded {
        token,
        name: name.to_owned(),
        bytes,
        resolved: Some(format!("/home/user/{name}")),
    });
    s
}

fn status_key(s: &Session) -> StringKey {
    s.status().expect("a status").key
}

fn content_at(s: &Session, a1: &str) -> Option<CellContent> {
    s.calc()
        .workbook()
        .sheets()
        .first()
        .and_then(|sheet| sheet.cells.cell(addr(a1)))
        .map(|cell| cell.content.clone())
}

fn value_at(s: &Session, a1: &str) -> Value {
    let sheet = s.calc().workbook().sheets().first().map(|sheet| sheet.id);
    s.calc().value(sheet.expect("a sheet"), addr(a1))
}

#[test]
fn an_xlsx_workbook_opens_and_proposes_an_ods_name() {
    let rows = r#"<row r="1"><c r="A1"><v>2</v></c></row><row r="2"><c r="A2"><f>A1*5</f><v>10</v></c></row>"#;
    let s = open("book.xlsx", one_sheet_book(rows));
    assert_eq!(s.document().format, SourceFormat::Xlsx);
    assert_eq!(s.document().name, "book");
    assert_eq!(s.document().proposed_ods_name(), "book.ods");
    assert_eq!(s.calc().workbook().sheets()[0].name, "Data");
    assert_eq!(value_at(&s, "A2"), Value::Number(10.0));
}

#[test]
fn a_name_with_no_matching_sheet_shows_ref_error_after_loading() {
    let rows = r#"<row r="1"><c r="A1"><f>Missing!A1</f><v>0</v></c></row>"#;
    let s = open("refs.xlsx", one_sheet_book(rows));
    assert_eq!(value_at(&s, "A1"), Value::Error(ErrorKind::Ref));
}

#[test]
fn formulas_kept_as_their_values_are_named_in_the_load_warning() {
    let rows = r#"<row r="1"><c r="A1"><f t="array" ref="A1">B1:B2</f><v>4</v></c></row>"#;
    let s = open("array.xlsx", one_sheet_book(rows));
    let status = s.status().expect("a status");
    assert_eq!(status.key, StringKey::StatusLoadedWithWarning);
    assert!(status.args.kinds.contains(&StringKey::LeftOutValuesKept));
    assert_eq!(content_at(&s, "A1"), Some(CellContent::Number(4.0)));
}

#[test]
fn a_legacy_xls_file_is_rejected_by_its_compound_signature() {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend([0u8; 56]);
    let s = open("legacy.xls", bytes);
    assert_eq!(status_key(&s), StringKey::StatusLoadBinaryWorkbook);
}

#[test]
fn an_encrypted_workbook_is_rejected_as_encrypted() {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend([0u8; 56]);
    bytes.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    let s = open("locked.xlsx", bytes);
    assert_eq!(status_key(&s), StringKey::StatusLoadEncrypted);
}

#[test]
fn a_macro_enabled_package_is_rejected_by_its_main_content_type() {
    let macro_type = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
    let bytes = package(&[
        (
            "[Content_Types].xml",
            content_types(macro_type).into_bytes(),
        ),
        ("_rels/.rels", root_rels()),
        (
            "xl/workbook.xml",
            format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"/>"#).into_bytes(),
        ),
    ]);
    let s = open("macro.xlsm", bytes);
    assert_eq!(status_key(&s), StringKey::StatusLoadMacroWorkbook);
}

#[test]
fn a_binary_workbook_is_rejected_by_its_main_content_type() {
    let binary_type = "application/vnd.ms-excel.sheet.binary.macroEnabled.main";
    let bytes = package(&[
        (
            "[Content_Types].xml",
            content_types(binary_type).into_bytes(),
        ),
        ("_rels/.rels", root_rels()),
        (
            "xl/workbook.xml",
            format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"/>"#).into_bytes(),
        ),
    ]);
    let s = open("book.xlsb", bytes);
    assert_eq!(status_key(&s), StringKey::StatusLoadBinaryWorkbook);
}

#[test]
fn a_strict_ooxml_workbook_is_rejected_with_its_own_message() {
    let strict_workbook = r#"<workbook xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main" xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships"><sheets/></workbook>"#;
    let bytes = package(&[
        (
            "[Content_Types].xml",
            content_types(WORKBOOK_TYPE).into_bytes(),
        ),
        ("_rels/.rels", root_rels()),
        ("xl/workbook.xml", strict_workbook.as_bytes().to_vec()),
    ]);
    let s = open("strict.xlsx", bytes);
    assert_eq!(status_key(&s), StringKey::StatusLoadStrictWorkbook);
}

#[test]
fn a_damaged_xlsx_is_rejected_and_names_its_cause() {
    let s = open("broken.xlsx", b"PK\x03\x04 not really a zip".to_vec());
    assert_eq!(status_key(&s), StringKey::StatusLoadDamaged);
}
