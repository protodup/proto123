//! Shared strings (contracts/xlsx-import.md §3): plain text, the joined text of rich runs, and
//! `_xHHHH_` escapes. Phonetic runs are skipped.

use crate::error::XlsxError;
use crate::xml::NS_MAIN;
use proto123_package::{Event, GuardedReader, ReadLimits};

/// The table in index order, and whether any entry had rich-text runs.
pub(crate) struct SharedStrings {
    pub items: Vec<String>,
    pub rich: bool,
}

pub(crate) fn parse_sst(xml: &[u8], limits: &ReadLimits) -> Result<SharedStrings, XlsxError> {
    let mut items = Vec::new();
    let mut rich = false;
    let mut current: Option<String> = None;
    let mut in_text = false;
    let mut in_phonetic = false;
    for event in GuardedReader::new(xml, limits) {
        match event? {
            Event::Start(start) if start.namespace == NS_MAIN => match start.local_name.as_str() {
                "si" => current = Some(String::new()),
                "r" if current.is_some() => rich = true,
                "rPh" => in_phonetic = true,
                "t" => in_text = true,
                _ => {}
            },
            Event::Text(text) => {
                if in_text
                    && !in_phonetic
                    && let Some(buffer) = current.as_mut()
                {
                    buffer.push_str(&text);
                }
            }
            Event::End {
                namespace,
                local_name,
            } if namespace == NS_MAIN => match local_name.as_str() {
                "si" => {
                    let raw = current.take().unwrap_or_default();
                    let text = decode_escapes(&raw);
                    if text.chars().count() > limits.text_chars {
                        return Err(proto123_package::PackageError::Limit(
                            proto123_package::LimitKind::TextLength,
                        )
                        .into());
                    }
                    items.push(text);
                }
                "t" => in_text = false,
                "rPh" => in_phonetic = false,
                _ => {}
            },
            _ => {}
        }
    }
    Ok(SharedStrings { items, rich })
}

/// Replaces each `_xHHHH_` with the character it names. Anything else, including a malformed
/// escape, is kept as written.
pub(crate) fn decode_escapes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        match escape_at(&chars, i) {
            Some((decoded, len)) => {
                out.push(decoded);
                i += len;
            }
            None => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The character and length of an `_xHHHH_` escape starting at `at`.
fn escape_at(chars: &[char], at: usize) -> Option<(char, usize)> {
    if chars.get(at) != Some(&'_') || chars.get(at + 1) != Some(&'x') {
        return None;
    }
    let hex: String = chars.get(at + 2..at + 6)?.iter().collect();
    if chars.get(at + 6) != Some(&'_') || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let code = u32::from_str_radix(&hex, 16).ok()?;
    Some((char::from_u32(code)?, 7))
}
