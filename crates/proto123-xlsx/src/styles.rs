//! Cell formats: number-format ids and codes, and the `cellXfs` table a cell's `s` indexes
//! (contracts/xlsx-import.md §3, §6).

use crate::dates::{self, Class};
use crate::error::XlsxError;
use crate::xml::NS_MAIN;
use proto123_package::{Event, GuardedReader, ReadLimits};
use std::collections::HashMap;

/// One `cellXfs/xf`: its number format, and whether it adds fonts, fills, borders, or alignment,
/// which the slice does not model (reported as cell formatting).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Xf {
    pub num_fmt: u32,
    pub formatted: bool,
}

#[derive(Debug)]
pub(crate) struct Styles {
    codes: HashMap<u32, String>,
    xfs: Vec<Xf>,
}

impl Styles {
    /// The styles of a package without a styles part: the default format only.
    pub(crate) fn none() -> Self {
        Self {
            codes: HashMap::new(),
            xfs: vec![Xf {
                num_fmt: 0,
                formatted: false,
            }],
        }
    }

    pub(crate) fn xf(&self, index: u32) -> Option<Xf> {
        self.xfs.get(usize::try_from(index).ok()?).copied()
    }

    /// The class of a number format id, custom codes first.
    pub(crate) fn class_of(&self, num_fmt: u32) -> Class {
        match self.codes.get(&num_fmt) {
            Some(code) => dates::custom(code),
            None => dates::builtin(num_fmt),
        }
    }
}

pub(crate) fn parse_styles(xml: &[u8], limits: &ReadLimits) -> Result<Styles, XlsxError> {
    let mut codes = HashMap::new();
    let mut xfs: Vec<Xf> = Vec::new();
    let mut in_cell_xfs = false;
    let mut current: Option<usize> = None;
    for event in GuardedReader::new(xml, limits) {
        match event? {
            Event::Start(start) if start.namespace == NS_MAIN => match start.local_name.as_str() {
                "numFmt" => {
                    let id = number_attr(&start, "numFmtId")?;
                    if let (Some(id), Some(code)) = (id, crate::xml::attr(&start, "formatCode")) {
                        codes.insert(id, code.to_owned());
                    }
                }
                "cellXfs" => in_cell_xfs = true,
                "xf" if in_cell_xfs => {
                    let num_fmt = number_attr(&start, "numFmtId")?.unwrap_or(0);
                    let formatted = ["fontId", "fillId", "borderId"].iter().any(|name| {
                        number_attr(&start, name)
                            .ok()
                            .flatten()
                            .is_some_and(|v| v != 0)
                    });
                    xfs.push(Xf { num_fmt, formatted });
                    current = Some(xfs.len() - 1);
                }
                "alignment" => {
                    if let (Some(index), Some(_)) =
                        (current, crate::xml::attr(&start, "horizontal"))
                        && let Some(xf) = xfs.get_mut(index)
                    {
                        xf.formatted = true;
                    }
                }
                _ => {}
            },
            Event::End {
                namespace,
                local_name,
            } if namespace == NS_MAIN => match local_name.as_str() {
                "cellXfs" => in_cell_xfs = false,
                "xf" => current = None,
                _ => {}
            },
            _ => {}
        }
    }
    if xfs.is_empty() {
        xfs.push(Xf {
            num_fmt: 0,
            formatted: false,
        });
    }
    Ok(Styles { codes, xfs })
}

/// A numeric attribute, or `None` when absent. A value that is not a number is `BadValue`.
fn number_attr(start: &proto123_package::Start, name: &str) -> Result<Option<u32>, XlsxError> {
    match crate::xml::attr(start, name) {
        None => Ok(None),
        Some(text) => text
            .parse::<u32>()
            .map(Some)
            .map_err(|_| XlsxError::BadValue(name.to_owned())),
    }
}
