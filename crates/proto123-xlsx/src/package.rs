//! Content types and relationships (ECMA-376 Part 2; contracts/xlsx-import.md §1). Relationship
//! targets resolve against the folder of their source part and never leave the package.

use crate::error::XlsxError;
use crate::xml::{NS_CONTENT_TYPES, NS_PKG_REL, attr};
use proto123_package::{Event, GuardedReader, ReadLimits};

/// One `Relationship` element. `external` targets are never read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Relationship {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub external: bool,
}

/// Every relationship in a `.rels` part.
pub(crate) fn parse_rels(xml: &[u8], limits: &ReadLimits) -> Result<Vec<Relationship>, XlsxError> {
    let mut out = Vec::new();
    for event in GuardedReader::new(xml, limits) {
        let Event::Start(start) = event? else {
            continue;
        };
        if start.namespace != NS_PKG_REL || start.local_name != "Relationship" {
            continue;
        }
        let id = attr(&start, "Id").unwrap_or_default().to_owned();
        let kind = attr(&start, "Type").unwrap_or_default().to_owned();
        let target = attr(&start, "Target").unwrap_or_default().to_owned();
        let external = attr(&start, "TargetMode") == Some("External");
        out.push(Relationship {
            id,
            kind,
            target,
            external,
        });
    }
    Ok(out)
}

/// The first relationship whose type ends with `suffix` (`/worksheet`, `/officeDocument`).
/// Strict and transitional type URIs differ only in their prefix, so the suffix is the test.
pub(crate) fn of_type<'r>(rels: &'r [Relationship], suffix: &str) -> Option<&'r Relationship> {
    rels.iter()
        .find(|r| !r.external && r.kind.ends_with(suffix))
}

/// The `_rels` part that belongs to `part` (`xl/workbook.xml` → `xl/_rels/workbook.xml.rels`).
pub(crate) fn rels_part_of(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((folder, file)) => format!("{folder}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// Resolves `target` against the folder of `source_part`. A leading `/` is absolute. `..`
/// segments that would leave the package make the target missing.
pub(crate) fn resolve(source_part: &str, target: &str) -> Result<String, XlsxError> {
    let missing = || XlsxError::MissingRelationship(target.to_owned());
    let mut segments: Vec<&str> = Vec::new();
    let joined;
    let path = if let Some(absolute) = target.strip_prefix('/') {
        absolute
    } else {
        let folder = source_part
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        joined = if folder.is_empty() {
            target.to_owned()
        } else {
            format!("{folder}/{target}")
        };
        joined.as_str()
    };
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop().ok_or_else(missing)?;
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        return Err(missing());
    }
    Ok(segments.join("/"))
}

/// The content type of each `Override` part, as `(part name, content type)`.
pub(crate) fn overrides(
    xml: &[u8],
    limits: &ReadLimits,
) -> Result<Vec<(String, String)>, XlsxError> {
    let mut out = Vec::new();
    for event in GuardedReader::new(xml, limits) {
        let Event::Start(start) = event? else {
            continue;
        };
        if start.namespace != NS_CONTENT_TYPES || start.local_name != "Override" {
            continue;
        }
        if let (Some(part), Some(kind)) = (attr(&start, "PartName"), attr(&start, "ContentType")) {
            out.push((part.trim_start_matches('/').to_owned(), kind.to_owned()));
        }
    }
    Ok(out)
}
