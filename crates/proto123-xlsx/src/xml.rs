//! Namespace URIs and attribute helpers shared by the `.xlsx` part readers (ECMA-376 Part 1).

use proto123_package::Start;

pub(crate) const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub(crate) const NS_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(crate) const NS_PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
pub(crate) const NS_CONTENT_TYPES: &str =
    "http://schemas.openxmlformats.org/package/2006/content-types";
/// The strict-variant namespace root; its presence marks a strict package (FR-058).
pub(crate) const STRICT_MARKER: &str = "purl.oclc.org/ooxml";

/// An attribute with no namespace prefix (`r`, `t`, `name`).
pub(crate) fn attr<'s>(start: &'s Start, local: &str) -> Option<&'s str> {
    start
        .attributes
        .iter()
        .find(|a| a.namespace.is_empty() && a.local_name == local)
        .map(|a| a.value.as_str())
}

/// An attribute in the relationships namespace (`r:id`).
pub(crate) fn rel_attr<'s>(start: &'s Start, local: &str) -> Option<&'s str> {
    start
        .attributes
        .iter()
        .find(|a| a.namespace == NS_REL && a.local_name == local)
        .map(|a| a.value.as_str())
}
