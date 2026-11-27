//! Guarded XML reader contract (T045; research R4, data-model `GuardedReader`).
//! The reader is driven through one helper so the test file stays put if its event type changes.

use proto123_package::{Event, GuardedReader, LimitKind, PackageError, ReadLimits};

const ODF_OFFICE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";

/// Start elements in document order as `(namespace URI, local name)`, or the first guard error.
fn elements(xml: &[u8]) -> Result<Vec<(String, String)>, PackageError> {
    let mut found = Vec::new();
    for event in GuardedReader::new(xml, &ReadLimits::default()) {
        if let Event::Start(start) = event? {
            found.push((start.namespace, start.local_name));
        }
    }
    Ok(found)
}

/// All character data in document order, entity references included.
fn text_of(xml: &[u8]) -> Result<String, PackageError> {
    let mut out = String::new();
    for event in GuardedReader::new(xml, &ReadLimits::default()) {
        if let Event::Text(text) = event? {
            out.push_str(&text);
        }
    }
    Ok(out)
}

fn nested(depth: usize) -> Vec<u8> {
    let mut xml = "<a>".repeat(depth);
    xml.push_str(&"</a>".repeat(depth));
    xml.into_bytes()
}

#[test]
fn depth_128_is_accepted() {
    let found = elements(&nested(128)).expect("depth 128 is within the limit");
    assert_eq!(found.len(), 128);
}

#[test]
fn depth_129_is_rejected() {
    assert_eq!(
        elements(&nested(129)).map(|_| ()),
        Err(PackageError::Limit(LimitKind::XmlDepth))
    );
}

#[test]
fn a_very_deep_document_is_refused_without_recursion() {
    // Recursion over 100,000 levels would overflow the stack; the depth guard must stop first.
    let xml = "<a>".repeat(100_000);
    assert_eq!(
        elements(xml.as_bytes()).map(|_| ()),
        Err(PackageError::Limit(LimitKind::XmlDepth))
    );
}

#[test]
fn any_doctype_is_rejected_even_when_it_declares_no_entity() {
    let xml = br#"<!DOCTYPE x><x/>"#;
    assert!(matches!(elements(xml), Err(PackageError::Xml(_))));
}

#[test]
fn an_entity_declaration_is_rejected_so_nothing_can_expand() {
    let xml = br#"<!DOCTYPE x [<!ENTITY e "boom">]><x>&e;</x>"#;
    assert!(matches!(elements(xml), Err(PackageError::Xml(_))));
}

#[test]
fn the_five_predefined_entities_are_accepted() {
    let text = text_of(b"<t>&amp;&lt;&gt;&quot;&apos;</t>").expect("predefined entities");
    assert_eq!(text, "&<>\"'");
}

#[test]
fn valid_numeric_references_are_accepted() {
    let text = text_of("<t>&#x41;&#66;&#x1F600;</t>".as_bytes()).expect("numeric references");
    assert_eq!(text, "AB\u{1F600}");
}

#[test]
fn surrogate_and_non_character_references_are_rejected() {
    for reference in ["&#xD800;", "&#xDFFF;", "&#xFFFE;", "&#xFDD0;", "&#x110000;"] {
        let xml = format!("<t>{reference}</t>");
        assert!(
            matches!(text_of(xml.as_bytes()), Err(PackageError::Xml(_))),
            "{reference} should be refused"
        );
    }
}

#[test]
fn an_undefined_entity_is_rejected() {
    assert!(matches!(
        text_of(b"<t>&nbsp;</t>"),
        Err(PackageError::Xml(_))
    ));
}

#[test]
fn a_utf16_byte_order_mark_is_rejected() {
    let mut xml = vec![0xFF, 0xFE];
    xml.extend("<t/>".encode_utf16().flat_map(u16::to_le_bytes));
    assert!(matches!(elements(&xml), Err(PackageError::Xml(_))));
}

#[test]
fn a_non_utf8_declared_encoding_is_rejected() {
    let xml = br#"<?xml version="1.0" encoding="ISO-8859-1"?><t/>"#;
    assert!(matches!(elements(xml), Err(PackageError::Xml(_))));
}

#[test]
fn a_utf8_declared_encoding_is_accepted() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?><t/>"#;
    assert!(elements(xml).is_ok());
}

#[test]
fn odf_elements_are_found_by_namespace_uri_not_prefix() {
    let xml =
        format!(r#"<o:document-content xmlns:o="{ODF_OFFICE_NS}"><o:body/></o:document-content>"#);
    let found = elements(xml.as_bytes()).expect("well-formed");

    assert_eq!(
        found[0],
        (ODF_OFFICE_NS.to_owned(), "document-content".to_owned())
    );
    assert_eq!(found[1], (ODF_OFFICE_NS.to_owned(), "body".to_owned()));
}
