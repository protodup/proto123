//! Guarded XML reader (research R4). Wraps `quick-xml`'s namespace-aware reader and enforces the
//! hostile-input rules: depth limit, no DOCTYPE, only the five predefined entities and legal
//! numeric references, UTF-8 only. Elements are matched by namespace URI, never by prefix.
//!
//! Events stream one at a time, so memory does not grow with document size.

use crate::error::{LimitKind, PackageError, XmlError};
use crate::limits::ReadLimits;
use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event as QEvent};
use quick_xml::name::{NamespaceResolver, QName, ResolveResult};

/// One attribute with its namespace URI resolved. Values are unescaped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub namespace: String,
    pub local_name: String,
    pub value: String,
}

/// An element start with its name and attributes. Namespace declarations are not attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub namespace: String,
    pub local_name: String,
    pub attributes: Vec<Attr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Start(Start),
    /// Character data. Entity references arrive as their own `Text` events; concatenate them.
    Text(String),
    End {
        namespace: String,
        local_name: String,
    },
}

pub struct GuardedReader<'a> {
    reader: NsReader<&'a [u8]>,
    buf: Vec<u8>,
    depth: u32,
    max_depth: u32,
    /// The `End` owed after an empty element `<x/>`.
    pending_end: Option<Event>,
    /// Reported before any content when the input starts with a UTF-16 byte-order mark.
    start_error: Option<PackageError>,
    finished: bool,
}

impl<'a> GuardedReader<'a> {
    pub fn new(xml: &'a [u8], limits: &ReadLimits) -> Self {
        let start_error = (xml.starts_with(&[0xFF, 0xFE]) || xml.starts_with(&[0xFE, 0xFF]))
            .then_some(PackageError::Xml(XmlError::Encoding));
        Self {
            reader: NsReader::from_reader(xml),
            buf: Vec::new(),
            depth: 0,
            max_depth: limits.xml_depth,
            pending_end: None,
            start_error,
            finished: false,
        }
    }

    fn enter(&mut self) -> Result<(), PackageError> {
        self.depth += 1;
        if self.depth > self.max_depth {
            return Err(PackageError::Limit(LimitKind::XmlDepth));
        }
        Ok(())
    }

    fn step(&mut self) -> Result<Option<Event>, PackageError> {
        loop {
            self.buf.clear();
            let (ns, event) = self
                .reader
                .read_resolved_event_into(&mut self.buf)
                .map_err(|_| PackageError::Xml(XmlError::Malformed))?;
            match event {
                QEvent::Start(e) => {
                    let namespace = namespace_of(ns)?;
                    let start = start_of(self.reader.resolver(), namespace, &e)?;
                    self.enter()?;
                    return Ok(Some(Event::Start(start)));
                }
                QEvent::Empty(e) => {
                    let namespace = namespace_of(ns)?;
                    let start = start_of(self.reader.resolver(), namespace.clone(), &e)?;
                    self.enter()?;
                    self.depth -= 1;
                    self.pending_end = Some(Event::End {
                        namespace,
                        local_name: start.local_name.clone(),
                    });
                    return Ok(Some(Event::Start(start)));
                }
                QEvent::End(e) => {
                    let namespace = namespace_of(ns)?;
                    self.depth = self.depth.saturating_sub(1);
                    return Ok(Some(Event::End {
                        namespace,
                        local_name: e.local_name().as_ref().to_owned(),
                    }));
                }
                QEvent::Text(t) => {
                    return Ok(Some(Event::Text(t.into_inner().into_owned())));
                }
                QEvent::CData(c) => {
                    return Ok(Some(Event::Text(c.into_inner().into_owned())));
                }
                QEvent::GeneralRef(r) => {
                    let name: &str = &r;
                    let ch = if r.is_char_ref() {
                        let code = r
                            .resolve_char_ref()
                            .map_err(|_| PackageError::Xml(XmlError::Reference))?;
                        code.ok_or(PackageError::Xml(XmlError::Reference))?
                    } else {
                        predefined(name).ok_or(PackageError::Xml(XmlError::Reference))?
                    };
                    if !is_xml_char(ch) {
                        return Err(PackageError::Xml(XmlError::Reference));
                    }
                    return Ok(Some(Event::Text(ch.to_string())));
                }
                QEvent::DocType(_) => return Err(PackageError::Xml(XmlError::Doctype)),
                QEvent::Decl(d) => match d.encoding() {
                    None => {}
                    Some(Ok(encoding)) if encoding.eq_ignore_ascii_case("utf-8") => {}
                    Some(Ok(_)) => return Err(PackageError::Xml(XmlError::Encoding)),
                    Some(Err(_)) => return Err(PackageError::Xml(XmlError::Malformed)),
                },
                QEvent::Eof => {
                    if self.depth != 0 {
                        return Err(PackageError::Xml(XmlError::Malformed));
                    }
                    return Ok(None);
                }
                QEvent::Comment(_) | QEvent::PI(_) => {}
            }
        }
    }
}

impl Iterator for GuardedReader<'_> {
    type Item = Result<Event, PackageError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        if let Some(error) = self.start_error.take() {
            self.finished = true;
            return Some(Err(error));
        }
        if let Some(end) = self.pending_end.take() {
            return Some(Ok(end));
        }
        match self.step() {
            Ok(Some(event)) => Some(Ok(event)),
            Ok(None) => {
                self.finished = true;
                None
            }
            Err(error) => {
                self.finished = true;
                Some(Err(error))
            }
        }
    }
}

fn namespace_of(resolved: ResolveResult<'_>) -> Result<String, PackageError> {
    match resolved {
        ResolveResult::Bound(ns) => Ok(ns.0.to_owned()),
        ResolveResult::Unbound => Ok(String::new()),
        ResolveResult::Unknown(_) => Err(PackageError::Xml(XmlError::Malformed)),
    }
}

fn start_of(
    resolver: &NamespaceResolver,
    namespace: String,
    e: &BytesStart<'_>,
) -> Result<Start, PackageError> {
    let mut attributes = Vec::new();
    for attribute in e.attributes() {
        let attribute = attribute.map_err(|_| PackageError::Xml(XmlError::Malformed))?;
        let key: QName<'_> = attribute.key;
        if key.as_ref() == "xmlns" || key.as_ref().starts_with("xmlns:") {
            continue;
        }
        let (resolved, local) = resolver.resolve_attribute(key);
        attributes.push(Attr {
            namespace: namespace_of(resolved)?,
            local_name: local.as_ref().to_owned(),
            value: unescape_guarded(&attribute.value)?,
        });
    }
    Ok(Start {
        namespace,
        local_name: e.local_name().as_ref().to_owned(),
        attributes,
    })
}

/// The five predefined entities.
fn predefined(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

/// XML 1.0 `Char`, excluding the non-characters (U+FDD0..U+FDEF and each plane's FFFE/FFFF).
fn is_xml_char(c: char) -> bool {
    let code = u32::from(c);
    let in_range = matches!(
        c,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'
    );
    in_range && !(0xFDD0..=0xFDEF).contains(&code) && (code & 0xFFFE) != 0xFFFE
}

/// Resolves the references in an attribute value, applying the same rules as element text.
fn unescape_guarded(raw: &str) -> Result<String, PackageError> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(rest.get(..amp).unwrap_or_default());
        let after = rest.get(amp + 1..).unwrap_or_default();
        let semi = after
            .find(';')
            .ok_or(PackageError::Xml(XmlError::Malformed))?;
        let name = after.get(..semi).unwrap_or_default();
        let ch = if let Some(hex) = name.strip_prefix("#x") {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(dec) = name.strip_prefix('#') {
            dec.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            predefined(name)
        };
        let ch = ch
            .filter(|c| is_xml_char(*c))
            .ok_or(PackageError::Xml(XmlError::Reference))?;
        out.push(ch);
        rest = after.get(semi + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    Ok(out)
}
