//! The multi-sheet workbook: tab order, unique names and ids, and the column widths and
//! metadata that round-trip through files (Spec 002 data-model "Workbook").

use crate::sheet::Sheet;
use proto123_coord::SheetId;

/// Most sheets a workbook may hold (FR-001).
pub const MAX_SHEETS: usize = 256;
/// Longest sheet name, in code points (FR-012).
pub const MAX_NAME_CHARS: usize = 100;

const FORBIDDEN_NAME_CHARS: [char; 7] = ['[', ']', '*', '?', ':', '/', '\\'];
const LENGTH_UNITS: [&str; 6] = ["in", "cm", "mm", "pt", "pc", "px"];

/// Why a proposed sheet name is refused (FR-012).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameRule {
    Empty,
    TooLong,
    Duplicate,
    ForbiddenChar(char),
    QuoteAtEdge,
}

/// Why a workbook operation was refused. Refused operations change nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkbookError {
    NoSuchSheet,
    TooManySheets,
    DuplicateId,
    DuplicateName,
    BadIndex,
    LastSheet,
    Name(NameRule),
}

/// A column width as the ODF length text it was read as (`^[0-9]+(\.[0-9]+)?(in|cm|mm|pt|pc|px)$`).
/// Kept as text so it round-trips exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColWidth(String);

impl ColWidth {
    /// `None` unless `text` is a non-negative decimal with one of the ODF length units.
    pub fn parse(text: &str) -> Option<Self> {
        let unit = LENGTH_UNITS.iter().find(|u| text.ends_with(**u))?;
        let number = &text[..text.len() - unit.len()];
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let valid = match number.split_once('.') {
            Some((int, frac)) => digits(int) && digits(frac),
            None => digits(number),
        };
        valid.then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A run of equally wide columns: `count` columns from `start` (zero-based).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnRun {
    pub start: u32,
    pub count: u32,
    pub width: ColWidth,
}

/// Runs sorted by `start`, non-overlapping, inside the grid.
pub type ColumnRuns = Vec<ColumnRun>;

/// One worksheet: its identity, name, cells, and column widths.
#[derive(Clone, Debug, PartialEq)]
pub struct Worksheet {
    pub id: SheetId,
    pub name: String,
    pub cells: Sheet,
    pub columns: ColumnRuns,
}

impl Worksheet {
    pub fn new(id: SheetId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            cells: Sheet::new(),
            columns: ColumnRuns::new(),
        }
    }
}

/// Document-level metadata that is not cell content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocMeta {
    /// ISO 8601 date-time kept verbatim from the file (FR-027).
    pub created: Option<String>,
}

/// A workbook: between 1 and `MAX_SHEETS` sheets in tab order. Sheet ids are never reused.
#[derive(Clone, Debug, PartialEq)]
pub struct Workbook {
    sheets: Vec<Worksheet>,
    next_id: u32,
    pub meta: DocMeta,
}

impl Default for Workbook {
    fn default() -> Self {
        Self::new()
    }
}

impl Workbook {
    /// A new workbook with one empty sheet named `Sheet1`.
    pub fn new() -> Self {
        let mut wb = Self {
            sheets: Vec::new(),
            next_id: 0,
            meta: DocMeta::default(),
        };
        let id = wb.alloc_id();
        wb.sheets.push(Worksheet::new(id, "Sheet1"));
        wb
    }

    /// The sheets in tab order.
    pub fn sheets(&self) -> &[Worksheet] {
        &self.sheets
    }

    /// A fresh id, never returned before in this workbook.
    pub fn alloc_id(&mut self) -> SheetId {
        let id = SheetId(self.next_id);
        // Reaching u32::MAX would take four billion sheet creations; it cannot happen in a session.
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn sheet(&self, id: SheetId) -> Option<&Worksheet> {
        self.sheets.iter().find(|s| s.id == id)
    }

    pub fn sheet_mut(&mut self, id: SheetId) -> Option<&mut Worksheet> {
        self.sheets.iter_mut().find(|s| s.id == id)
    }

    pub fn index_of(&self, id: SheetId) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == id)
    }

    /// The sheet whose name equals `name` ignoring case.
    pub fn find(&self, name: &str) -> Option<SheetId> {
        let wanted = fold_name(name);
        self.sheets
            .iter()
            .find(|s| fold_name(&s.name) == wanted)
            .map(|s| s.id)
    }

    /// The sheets from `a` to `b` inclusive, in tab order whichever end comes first.
    pub fn span(&self, a: SheetId, b: SheetId) -> Option<Vec<SheetId>> {
        let ia = self.index_of(a)?;
        let ib = self.index_of(b)?;
        let (lo, hi) = (ia.min(ib), ia.max(ib));
        Some(self.sheets.get(lo..=hi)?.iter().map(|s| s.id).collect())
    }

    /// Inserts a sheet at tab position `index`. Its name is checked for uniqueness only: names
    /// read from a file skip the rules of `check_new_name` (spec Edge Cases).
    pub fn insert_sheet(&mut self, index: usize, sheet: Worksheet) -> Result<(), WorkbookError> {
        if self.sheets.len() >= MAX_SHEETS {
            return Err(WorkbookError::TooManySheets);
        }
        if index > self.sheets.len() {
            return Err(WorkbookError::BadIndex);
        }
        if self.sheet(sheet.id).is_some() {
            return Err(WorkbookError::DuplicateId);
        }
        if self.find(&sheet.name).is_some() {
            return Err(WorkbookError::DuplicateName);
        }
        self.sheets.insert(index, sheet);
        Ok(())
    }

    /// Removes a sheet and returns it. The last sheet cannot be removed.
    pub fn remove_sheet(&mut self, id: SheetId) -> Result<Worksheet, WorkbookError> {
        let index = self.index_of(id).ok_or(WorkbookError::NoSuchSheet)?;
        if self.sheets.len() == 1 {
            return Err(WorkbookError::LastSheet);
        }
        Ok(self.sheets.remove(index))
    }

    /// Renames a sheet after the full name rules, keeping the old name on refusal.
    pub fn set_name(&mut self, id: SheetId, name: &str) -> Result<(), WorkbookError> {
        self.index_of(id).ok_or(WorkbookError::NoSuchSheet)?;
        self.check_new_name(name, Some(id))
            .map_err(WorkbookError::Name)?;
        if let Some(sheet) = self.sheet_mut(id) {
            sheet.name = name.to_string();
        }
        Ok(())
    }

    /// Checks a proposed name (FR-012). `except` is the sheet being renamed, which may keep
    /// its own name.
    pub fn check_new_name(&self, name: &str, except: Option<SheetId>) -> Result<(), NameRule> {
        if name.is_empty() {
            return Err(NameRule::Empty);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(NameRule::TooLong);
        }
        if let Some(c) = name.chars().find(|c| FORBIDDEN_NAME_CHARS.contains(c)) {
            return Err(NameRule::ForbiddenChar(c));
        }
        if name.starts_with('\'') || name.ends_with('\'') {
            return Err(NameRule::QuoteAtEdge);
        }
        match self.find(name) {
            Some(existing) if Some(existing) != except => Err(NameRule::Duplicate),
            _ => Ok(()),
        }
    }

    /// The smallest `SheetN` (N ≥ 1) not used by any sheet, ignoring case (FR-010).
    pub fn next_default_name(&self) -> String {
        (1..)
            .map(|n| format!("Sheet{n}"))
            .find(|name| self.find(name).is_none())
            .unwrap_or_default()
    }

    /// Populated cells across every sheet.
    pub fn populated(&self) -> usize {
        self.sheets.iter().map(|s| s.cells.populated()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.populated() == 0
    }
}

/// Case-insensitive key for sheet-name comparison.
pub fn fold_name(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}
