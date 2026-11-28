//! The workbook part (contracts/xlsx-import.md §2): date system, sheets in tab order with their
//! relationship ids and visibility, and whether defined names are present.

use crate::error::XlsxError;
use crate::xml::{NS_MAIN, attr, rel_attr};
use proto123_package::{Event, GuardedReader, ReadLimits};

/// One `sheet` element: its name, its relationship id, and whether it is hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SheetEntry {
    pub name: String,
    pub rel_id: String,
    pub hidden: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WorkbookPart {
    pub date1904: bool,
    pub sheets: Vec<SheetEntry>,
    pub defined_names: bool,
}

pub(crate) fn parse_workbook(xml: &[u8], limits: &ReadLimits) -> Result<WorkbookPart, XlsxError> {
    let mut part = WorkbookPart {
        date1904: false,
        sheets: Vec::new(),
        defined_names: false,
    };
    for event in GuardedReader::new(xml, limits) {
        let Event::Start(start) = event? else {
            continue;
        };
        if start.namespace != NS_MAIN {
            continue;
        }
        match start.local_name.as_str() {
            "workbookPr" => {
                part.date1904 = matches!(attr(&start, "date1904"), Some("1" | "true"));
            }
            "sheet" => {
                let name = attr(&start, "name")
                    .ok_or_else(|| XlsxError::BadValue("sheet name".to_owned()))?;
                let rel_id = rel_attr(&start, "id")
                    .ok_or_else(|| XlsxError::BadValue("sheet r:id".to_owned()))?;
                part.sheets.push(SheetEntry {
                    name: name.to_owned(),
                    rel_id: rel_id.to_owned(),
                    hidden: matches!(attr(&start, "state"), Some("hidden" | "veryHidden")),
                });
            }
            // A defined-name child is what makes `definedNames` non-empty (contract §2).
            "definedName" => part.defined_names = true,
            _ => {}
        }
    }
    Ok(part)
}
