//! ODF 1.3 spreadsheet package validator (T049; FR-023, FR-046). It re-reads the bytes with
//! `quick-xml` directly rather than through the codec under test, and names every broken rule.

use proto123_package::{Budget, Package, PackageError, ReadLimits};
use quick_xml::NsReader;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;

pub const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";
const NS_OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const NS_TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const NS_MANIFEST: &str = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0";
const VERSION: &str = "1.3";

/// One broken rule. The variant names are the rule names reported to the conformance check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    MimetypeNotFirst,
    MimetypeNotStored,
    MimetypeExtraField,
    MimetypeBytes,
    MissingPart(&'static str),
    MalformedXml(&'static str),
    RootElement(&'static str),
    OfficeVersion(&'static str),
    ManifestVersion,
    ManifestRootEntry,
    /// A package part that the manifest does not list.
    ManifestOmitsPart(String),
    /// A manifest entry naming a part that is not in the package.
    ManifestListsMissingPart(String),
    /// A `table:formula` that is not `of:=…` OpenFormula.
    FormulaWithoutOf,
    Container(PackageError),
}

const PARTS: [&str; 4] = [
    "content.xml",
    "styles.xml",
    "meta.xml",
    "META-INF/manifest.xml",
];

/// What one pass over a part found.
#[derive(Default)]
struct Scan {
    root: Option<(String, String)>,
    office_version: Option<String>,
    manifest_version: Option<String>,
    /// `(full-path, media-type)` of each manifest `file-entry`.
    entries: Vec<(String, Option<String>)>,
    bad_formulas: usize,
}

/// Every rule violated by `bytes`, in rule order. Empty when the package conforms.
pub fn validate(bytes: &[u8]) -> Vec<Violation> {
    let package = match Package::open(bytes, &ReadLimits::default()) {
        Ok(package) => package,
        Err(error) => return vec![Violation::Container(error)],
    };
    let mut out = Vec::new();
    check_mimetype(&package, &mut out);

    let mut budget = Budget::new(ReadLimits::default().decompressed_bytes);
    let mut scans = Vec::new();
    for part in PARTS {
        match package.read(part, &mut budget) {
            Ok(data) => match scan(&data) {
                Ok(found) => scans.push((part, found)),
                Err(()) => out.push(Violation::MalformedXml(part)),
            },
            Err(PackageError::MissingPart(_)) => out.push(Violation::MissingPart(part)),
            Err(error) => out.push(Violation::Container(error)),
        }
    }

    for (part, found) in &scans {
        check_root(part, found, &mut out);
        if *part == "content.xml" {
            out.extend((0..found.bad_formulas).map(|_| Violation::FormulaWithoutOf));
        }
    }
    if let Some((_, manifest)) = scans.iter().find(|(p, _)| *p == "META-INF/manifest.xml") {
        check_manifest(&package, manifest, &mut out);
    }
    out
}

fn check_mimetype(package: &Package<'_>, out: &mut Vec<Violation>) {
    let Some(first) = package.first_local() else {
        out.push(Violation::MimetypeNotFirst);
        return;
    };
    if first.name != "mimetype" {
        out.push(Violation::MimetypeNotFirst);
        return;
    }
    if first.method != 0 {
        out.push(Violation::MimetypeNotStored);
    }
    if first.extra_len != 0 {
        out.push(Violation::MimetypeExtraField);
    }
    let mut budget = Budget::new(ReadLimits::default().decompressed_bytes);
    if package.read("mimetype", &mut budget).ok().as_deref() != Some(MIMETYPE.as_bytes()) {
        out.push(Violation::MimetypeBytes);
    }
}

fn check_root(part: &'static str, found: &Scan, out: &mut Vec<Violation>) {
    let expected = match part {
        "content.xml" => (NS_OFFICE, "document-content"),
        "styles.xml" => (NS_OFFICE, "document-styles"),
        "meta.xml" => (NS_OFFICE, "document-meta"),
        _ => (NS_MANIFEST, "manifest"),
    };
    let is_root = found
        .root
        .as_ref()
        .is_some_and(|(ns, local)| ns == expected.0 && local == expected.1);
    if !is_root {
        out.push(Violation::RootElement(part));
    }
    if part == "META-INF/manifest.xml" {
        if found.manifest_version.as_deref() != Some(VERSION) {
            out.push(Violation::ManifestVersion);
        }
    } else if found.office_version.as_deref() != Some(VERSION) {
        out.push(Violation::OfficeVersion(part));
    }
}

fn check_manifest(package: &Package<'_>, manifest: &Scan, out: &mut Vec<Violation>) {
    let root_listed = manifest
        .entries
        .iter()
        .any(|(path, media)| path == "/" && media.as_deref() == Some(MIMETYPE));
    if !root_listed {
        out.push(Violation::ManifestRootEntry);
    }
    for (path, _) in &manifest.entries {
        let present = path == "/" || package.names().any(|name| name == path);
        if !present {
            out.push(Violation::ManifestListsMissingPart(path.clone()));
        }
    }
    for name in package.names() {
        if name == "mimetype" || name == "META-INF/manifest.xml" {
            continue;
        }
        if !manifest.entries.iter().any(|(path, _)| path == name) {
            out.push(Violation::ManifestOmitsPart(name.to_owned()));
        }
    }
}

/// One streaming pass: the root element, the office and manifest versions, manifest entries,
/// and `table:formula` values that are not OpenFormula. `Err` when the XML is not well formed.
fn scan(xml: &[u8]) -> Result<Scan, ()> {
    let mut reader = NsReader::from_reader(xml);
    let mut buf = Vec::new();
    let mut found = Scan::default();
    loop {
        buf.clear();
        let (ns, event) = reader.read_resolved_event_into(&mut buf).map_err(|_| ())?;
        let element = match event {
            Event::Start(e) | Event::Empty(e) => e,
            Event::Eof => return Ok(found),
            _ => continue,
        };
        let namespace = match ns {
            ResolveResult::Bound(ns) => ns.0.to_owned(),
            ResolveResult::Unbound => String::new(),
            ResolveResult::Unknown(_) => return Err(()),
        };
        let local = element.local_name().as_ref().to_owned();
        let is_root = found.root.is_none();
        if is_root {
            found.root = Some((namespace.clone(), local.clone()));
        }
        let mut full_path = None;
        let mut media = None;
        for attribute in element.attributes() {
            let attribute = attribute.map_err(|_| ())?;
            let (resolved, attr_local) = reader.resolver().resolve_attribute(attribute.key);
            let attr_ns = match resolved {
                ResolveResult::Bound(ns) => ns.0,
                _ => "",
            };
            let value = attribute.value.as_ref();
            match (attr_ns, attr_local.as_ref()) {
                (NS_OFFICE, "version") if is_root => found.office_version = Some(value.to_owned()),
                (NS_MANIFEST, "version") if is_root => {
                    found.manifest_version = Some(value.to_owned());
                }
                (NS_MANIFEST, "full-path") => full_path = Some(value.to_owned()),
                (NS_MANIFEST, "media-type") => media = Some(value.to_owned()),
                (NS_TABLE, "formula") if !value.starts_with("of:=") => found.bad_formulas += 1,
                _ => {}
            }
        }
        if let Some(path) = full_path {
            found.entries.push((path, media));
        }
    }
}
