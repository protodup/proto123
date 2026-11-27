//! Seeded-defect tests for the ODF validator (T049): a conforming package passes, and each seeded
//! defect is reported under its rule name.

use proto123_package::PackageWriter;
use proto123_testkit::odf::{MIMETYPE, Violation, validate};

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""#;

type Part = (&'static str, Vec<u8>, bool);

fn content(cell: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {NS} office:version="1.3"><office:automatic-styles/><office:body><office:spreadsheet><table:table table:name="S"><table:table-column/><table:table-row><table:table-cell office:value-type="float" office:value="1"/>{cell}</table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#
    )
}

fn manifest(version: &str, entries: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest {NS} manifest:version="{version}"><manifest:file-entry manifest:full-path="/" manifest:media-type="{MIMETYPE}" manifest:version="1.3"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>{entries}</manifest:manifest>"#
    )
}

fn styles() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles {NS} office:version="1.3"><office:styles/><office:master-styles/></office:document-styles>"#
    )
}

fn meta() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta {NS} office:version="1.3"><office:meta/></office:document-meta>"#
    )
}

/// The conforming part set; a test changes one part before packaging.
fn conforming() -> Vec<Part> {
    vec![
        ("mimetype", MIMETYPE.as_bytes().to_vec(), false),
        (
            "META-INF/manifest.xml",
            manifest("1.3", "").into_bytes(),
            true,
        ),
        ("meta.xml", meta().into_bytes(), true),
        ("styles.xml", styles().into_bytes(), true),
        ("content.xml", content("").into_bytes(), true),
    ]
}

fn package(parts: &[Part]) -> Vec<u8> {
    let mut writer = PackageWriter::new();
    for (name, data, deflate) in parts {
        if *deflate {
            writer.add_deflated(name, data);
        } else {
            writer.add_stored(name, data);
        }
    }
    writer.finish(0x5A21_6000)
}

fn replace(parts: &mut [Part], name: &str, data: Vec<u8>) {
    for part in parts.iter_mut() {
        if part.0 == name {
            part.1 = data.clone();
        }
    }
}

#[test]
fn a_conforming_package_has_no_violations() {
    assert_eq!(validate(&package(&conforming())), Vec::new());
}

#[test]
fn a_mimetype_that_is_not_first_is_named() {
    let mut parts = conforming();
    parts.swap(0, 1);
    assert!(validate(&package(&parts)).contains(&Violation::MimetypeNotFirst));
}

#[test]
fn a_compressed_mimetype_is_named() {
    let mut parts = conforming();
    parts[0].2 = true;
    assert!(validate(&package(&parts)).contains(&Violation::MimetypeNotStored));
}

#[test]
fn a_mimetype_with_other_bytes_is_named() {
    let mut parts = conforming();
    parts[0].1 = b"text/plain".to_vec();
    assert!(validate(&package(&parts)).contains(&Violation::MimetypeBytes));
}

#[test]
fn a_mimetype_with_an_extra_field_is_named() {
    let bytes = package(&conforming());
    // Insert a four-byte local extra field after the mimetype name; central offsets follow it.
    let name_len = 8;
    let at = 30 + name_len;
    let mut patched = bytes.clone();
    patched[28..30].copy_from_slice(&4u16.to_le_bytes());
    patched.splice(at..at, [0xAD, 0xDE, 0, 0]);
    let cd_offset_at = patched.len() - 6;
    let cd_offset = u32::from_le_bytes(
        patched[cd_offset_at..cd_offset_at + 4]
            .try_into()
            .expect("4 bytes"),
    );
    patched[cd_offset_at..cd_offset_at + 4].copy_from_slice(&(cd_offset + 4).to_le_bytes());
    let mut central = (cd_offset + 4) as usize;
    while patched[central..central + 4] == [0x50, 0x4b, 0x01, 0x02] {
        let field = central + 42;
        let offset = u32::from_le_bytes(patched[field..field + 4].try_into().expect("4 bytes"));
        patched[field..field + 4].copy_from_slice(&(offset + 4).to_le_bytes());
        let name = u16::from_le_bytes([patched[central + 28], patched[central + 29]]) as usize;
        let extra = u16::from_le_bytes([patched[central + 30], patched[central + 31]]) as usize;
        let comment = u16::from_le_bytes([patched[central + 32], patched[central + 33]]) as usize;
        central += 46 + name + extra + comment;
    }
    assert!(validate(&patched).contains(&Violation::MimetypeExtraField));
}

#[test]
fn a_missing_part_is_named() {
    let mut parts = conforming();
    parts.retain(|p| p.0 != "content.xml");
    assert!(validate(&package(&parts)).contains(&Violation::MissingPart("content.xml")));
}

#[test]
fn malformed_xml_is_named() {
    let mut parts = conforming();
    replace(
        &mut parts,
        "content.xml",
        b"<office:document-content>".to_vec(),
    );
    assert!(validate(&package(&parts)).contains(&Violation::MalformedXml("content.xml")));
}

#[test]
fn a_root_element_in_the_wrong_namespace_is_named() {
    let mut parts = conforming();
    replace(&mut parts, "styles.xml", meta().into_bytes());
    assert!(validate(&package(&parts)).contains(&Violation::RootElement("styles.xml")));
}

#[test]
fn a_wrong_office_version_is_named() {
    let mut parts = conforming();
    replace(
        &mut parts,
        "content.xml",
        content("")
            .replace(r#"office:version="1.3""#, r#"office:version="1.2""#)
            .into_bytes(),
    );
    assert!(validate(&package(&parts)).contains(&Violation::OfficeVersion("content.xml")));
}

#[test]
fn a_wrong_manifest_version_is_named() {
    let mut parts = conforming();
    replace(
        &mut parts,
        "META-INF/manifest.xml",
        manifest("1.2", "").into_bytes(),
    );
    assert!(validate(&package(&parts)).contains(&Violation::ManifestVersion));
}

#[test]
fn a_manifest_entry_for_a_missing_part_is_named() {
    let mut parts = conforming();
    let entry = r#"<manifest:file-entry manifest:full-path="Pictures/x.png" manifest:media-type="image/png"/>"#;
    replace(
        &mut parts,
        "META-INF/manifest.xml",
        manifest("1.3", entry).into_bytes(),
    );
    assert!(
        validate(&package(&parts)).contains(&Violation::ManifestListsMissingPart(
            "Pictures/x.png".to_owned()
        ))
    );
}

#[test]
fn a_part_the_manifest_omits_is_named() {
    let mut parts = conforming();
    let without_styles = manifest("1.3", "").replace(
        r#"<manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>"#,
        "",
    );
    replace(
        &mut parts,
        "META-INF/manifest.xml",
        without_styles.into_bytes(),
    );
    assert!(
        validate(&package(&parts)).contains(&Violation::ManifestOmitsPart("styles.xml".to_owned()))
    );
}

#[test]
fn a_formula_that_is_not_openformula_is_named() {
    let mut parts = conforming();
    replace(
        &mut parts,
        "content.xml",
        content(r#"<table:table-cell table:formula="SUM([.A1])"/>"#).into_bytes(),
    );
    assert!(validate(&package(&parts)).contains(&Violation::FormulaWithoutOf));
}
