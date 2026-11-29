//! `.ods` reader (contracts/ods-mapping.md §3; FR-022, FR-026, FR-029, FR-030, FR-054). One
//! streaming pass over `content.xml` builds the workbook. Styles and the manifest come first
//! because cells need alignment and columns need widths.

use crate::error::OdsError;
use crate::leftout::{self, StyleFacts};
use crate::write::MIMETYPE;
use chrono::{NaiveDate, NaiveDateTime};
use proto123_coord::{CellAddr, MAX_COL, SheetId};
use proto123_formula::{Formula, OfError, ProtectedFormula, parse_of};
use proto123_model::{
    Alignment, CellContent, ColWidth, ColumnRun, Workbook, Worksheet, fold_name, left_label_prefix,
};
use proto123_package::{
    Budget, Event, GuardedReader, LeftOut, LimitKind, LoadReport, Loaded, Package, PackageError,
    ReadLimits, Start,
};
use proto123_value::{CurrencyCode, NumKind, TypedNumber};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) const NS_OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
pub(crate) const NS_TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
pub(crate) const NS_TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
pub(crate) const NS_STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
pub(crate) const NS_FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const NS_META: &str = "urn:oasis:names:tc:opendocument:xmlns:meta:1.0";
const NS_MANIFEST: &str = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0";
const MANIFEST_PATH: &str = "META-INF/manifest.xml";
const CONTENT_PATH: &str = "content.xml";
const STYLES_PATH: &str = "styles.xml";
const META_PATH: &str = "meta.xml";
/// Parent-style links followed when resolving an inherited property (ods-mapping §3 rule 7).
const MAX_STYLE_DEPTH: usize = 8;
/// Bytes per ODF date serial day.
const MICROS_PER_DAY: f64 = 86_400_000_000.0;

/// Reads an `.ods` package. Every failure is a typed `OdsError`; nothing panics on bad input.
pub fn read_ods(bytes: &[u8], limits: &ReadLimits) -> Result<Loaded, OdsError> {
    let package = Package::open(bytes, limits)?;
    check_mimetype(&package, limits)?;
    let mut budget = Budget::new(limits.decompressed_bytes);

    let manifest = match package.read(MANIFEST_PATH, &mut budget) {
        Ok(data) => data,
        Err(PackageError::MissingPart(_)) => {
            return Err(OdsError::ManifestMismatch(MANIFEST_PATH.to_owned()));
        }
        Err(error) => return Err(error.into()),
    };
    for path in manifest_paths(&manifest, limits)? {
        // The root "/" and directory entries (trailing "/", e.g. `Configurations2/`) name
        // containers, not parts; ODF 1.2 §3.3 does not require a ZIP entry for them.
        if path == "/" || path.ends_with('/') {
            continue;
        }
        if !package.names().any(|name| name == path) {
            return Err(OdsError::ManifestMismatch(path));
        }
    }
    if !package.names().any(|name| name == CONTENT_PATH) {
        return Err(OdsError::ManifestMismatch(CONTENT_PATH.to_owned()));
    }

    let mut styles = StyleTable::default();
    if let Some(xml) = optional_part(&package, STYLES_PATH, &mut budget)? {
        styles.collect(&xml, limits)?;
    }
    let content = package.read(CONTENT_PATH, &mut budget)?;
    styles.collect(&content, limits)?;
    let created = match optional_part(&package, META_PATH, &mut budget)? {
        Some(xml) => creation_date(&xml, limits)?,
        None => None,
    };

    let mut builder = Builder::new(&styles, limits);
    for event in GuardedReader::new(&content, limits) {
        match event? {
            Event::Start(start) => builder.start(start)?,
            Event::Text(text) => builder.text(&text),
            Event::End {
                namespace,
                local_name,
            } => builder.end(&namespace, &local_name)?,
        }
    }
    builder.finish(created)
}

/// The mimetype rules (FR-023): first, stored, no extra field, and exactly the spreadsheet type.
fn check_mimetype(package: &Package<'_>, limits: &ReadLimits) -> Result<(), OdsError> {
    let first = package.first_local().ok_or(OdsError::MimetypeNotFirst)?;
    if first.name != "mimetype" {
        return Err(OdsError::MimetypeNotFirst);
    }
    if first.method != 0 {
        return Err(OdsError::MimetypeCompressed);
    }
    if first.extra_len != 0 {
        return Err(OdsError::MimetypeExtraField);
    }
    let bytes = package.read("mimetype", &mut Budget::new(limits.decompressed_bytes))?;
    if bytes == MIMETYPE.as_bytes() {
        return Ok(());
    }
    // Another OpenDocument type is a different document, not a corrupt spreadsheet.
    let other_odf = bytes.starts_with(b"application/vnd.oasis.opendocument.")
        && bytes.iter().all(|b| b.is_ascii_graphic());
    if other_odf {
        let media_type = String::from_utf8_lossy(&bytes).into_owned();
        return Err(OdsError::NotSpreadsheet { media_type });
    }
    Err(OdsError::MimetypeWrongBytes)
}

fn optional_part(
    package: &Package<'_>,
    name: &str,
    budget: &mut Budget,
) -> Result<Option<Vec<u8>>, OdsError> {
    match package.read(name, budget) {
        Ok(data) => Ok(Some(data)),
        Err(PackageError::MissingPart(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Paths the manifest lists. An encryption element anywhere makes the package unreadable.
fn manifest_paths(xml: &[u8], limits: &ReadLimits) -> Result<Vec<String>, OdsError> {
    let mut paths = Vec::new();
    for event in GuardedReader::new(xml, limits) {
        if let Event::Start(start) = event? {
            if start.namespace != NS_MANIFEST {
                continue;
            }
            match start.local_name.as_str() {
                "encryption-data" => return Err(OdsError::EncryptedPackage),
                "file-entry" => {
                    if let Some(path) = attribute(&start, NS_MANIFEST, "full-path") {
                        paths.push(path.to_owned());
                    }
                }
                _ => {}
            }
        }
    }
    Ok(paths)
}

/// `meta:creation-date` kept verbatim when it is an ISO 8601 date-time (FR-027).
fn creation_date(xml: &[u8], limits: &ReadLimits) -> Result<Option<String>, OdsError> {
    let mut reading = false;
    let mut text = String::new();
    let mut found = None;
    for event in GuardedReader::new(xml, limits) {
        match event? {
            Event::Start(start)
                if start.namespace == NS_META && start.local_name == "creation-date" =>
            {
                reading = true;
            }
            Event::Text(part) if reading => text.push_str(&part),
            Event::End {
                namespace,
                local_name,
            } if reading && namespace == NS_META && local_name == "creation-date" => {
                reading = false;
                if parse_datetime(text.trim()).is_some() {
                    found = Some(text.trim().to_owned());
                }
            }
            _ => {}
        }
    }
    Ok(found)
}

/// Named and automatic styles that cells and columns refer to. Only the properties the reader
/// needs are kept: alignment, column width, and the parent link.
#[derive(Default)]
pub(crate) struct StyleTable {
    styles: HashMap<String, StyleDef>,
}

#[derive(Default)]
pub(crate) struct StyleDef {
    parent: Option<String>,
    align: Option<String>,
    column_width: Option<String>,
    pub(crate) facts: StyleFacts,
}

impl StyleTable {
    fn collect(&mut self, xml: &[u8], limits: &ReadLimits) -> Result<(), OdsError> {
        let mut current: Option<String> = None;
        for event in GuardedReader::new(xml, limits) {
            match event? {
                Event::Start(start)
                    if start.namespace == NS_STYLE && start.local_name == "style" =>
                {
                    if let Some(name) = attribute(&start, NS_STYLE, "name") {
                        let def = self.styles.entry(name.to_owned()).or_default();
                        def.facts.note_style(&start);
                        if def.parent.is_none() {
                            def.parent =
                                attribute(&start, NS_STYLE, "parent-style-name").map(str::to_owned);
                        }
                        current = Some(name.to_owned());
                    }
                }
                Event::Start(start) => {
                    let Some(name) = current.as_ref() else {
                        continue;
                    };
                    let def = self.styles.entry(name.clone()).or_default();
                    def.facts.note(&start);
                    if start.namespace == NS_STYLE && start.local_name == "paragraph-properties" {
                        if def.align.is_none() {
                            def.align = attribute(&start, NS_FO, "text-align").map(str::to_owned);
                        }
                    } else if start.namespace == NS_STYLE
                        && start.local_name == "table-column-properties"
                        && def.column_width.is_none()
                    {
                        def.column_width =
                            attribute(&start, NS_STYLE, "column-width").map(str::to_owned);
                    }
                }
                Event::End {
                    namespace,
                    local_name,
                } if namespace == NS_STYLE && local_name == "style" => {
                    current = None;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether `pick` holds for `style` or any parent it inherits from (bounded, as `inherited`).
    pub(crate) fn chain_has(&self, style: &str, pick: fn(&StyleDef) -> bool) -> bool {
        let mut name = Some(style);
        for _ in 0..MAX_STYLE_DEPTH {
            let Some(def) = name.and_then(|n| self.styles.get(n)) else {
                return false;
            };
            if pick(def) {
                return true;
            }
            name = def.parent.as_deref();
        }
        false
    }

    /// The inherited property `pick` of `style`, following parent links a bounded number of times.
    fn inherited(&self, style: &str, pick: fn(&StyleDef) -> Option<&String>) -> Option<&str> {
        let mut name = Some(style);
        for _ in 0..MAX_STYLE_DEPTH {
            let def = self.styles.get(name?)?;
            if let Some(value) = pick(def) {
                return Some(value.as_str());
            }
            name = def.parent.as_deref();
        }
        None
    }

    fn alignment(&self, style: &str) -> Alignment {
        match self.inherited(style, |d| d.align.as_ref()) {
            Some("end" | "right") => Alignment::Right,
            Some("center") => Alignment::Center,
            _ => Alignment::Left,
        }
    }

    fn column_width(&self, style: &str) -> Option<ColWidth> {
        self.inherited(style, |d| d.column_width.as_ref())
            .and_then(ColWidth::parse)
    }
}

/// One cell's attributes and text, gathered between its start and end tags.
#[derive(Default)]
struct CellState {
    repeat: u32,
    value_type: Option<String>,
    value: Option<String>,
    date: Option<String>,
    time: Option<String>,
    boolean: Option<String>,
    string_value: Option<String>,
    currency: Option<String>,
    formula: Option<String>,
    style: Option<String>,
    paragraphs: Vec<String>,
}

/// A non-empty cell waiting for its row to end, so row repeats can copy it.
struct PendingCell {
    col: u32,
    repeat: u32,
    content: CellContent,
}

struct RowState {
    first: u32,
    repeat: u32,
    col: u32,
    cells: Vec<PendingCell>,
}

struct Builder<'a> {
    limits: &'a ReadLimits,
    styles: &'a StyleTable,
    workbook: Workbook,
    /// The sheet each table start creates, by its folded name.
    names: HashSet<String>,
    sheets: usize,
    sheet: Option<SheetId>,
    /// Next row index in the current table.
    row_pos: u32,
    /// Next column index in the current table, for column runs.
    column_pos: u32,
    row: Option<RowState>,
    cell: Option<CellState>,
    /// The text:p being read, if any.
    para: Option<String>,
    report: LoadReport,
    populated: u64,
    left_out: BTreeSet<LeftOut>,
}

impl<'a> Builder<'a> {
    fn new(styles: &'a StyleTable, limits: &'a ReadLimits) -> Self {
        Self {
            limits,
            styles,
            workbook: Workbook::new(),
            names: HashSet::new(),
            sheets: 0,
            sheet: None,
            row_pos: 0,
            column_pos: 0,
            row: None,
            cell: None,
            para: None,
            report: LoadReport::default(),
            populated: 0,
            left_out: BTreeSet::new(),
        }
    }

    fn start(&mut self, start: Start) -> Result<(), OdsError> {
        for kind in leftout::element(&start, self.cell.is_some(), self.styles) {
            self.left_out.insert(kind);
        }
        match (start.namespace.as_str(), start.local_name.as_str()) {
            (NS_TABLE, "table") => self.begin_table(&start),
            (NS_TABLE, "table-column") => self.column(&start),
            (NS_TABLE, "table-row") => self.begin_row(&start),
            (NS_TABLE, "table-cell") => self.begin_cell(&start),
            (NS_TABLE, "covered-table-cell") => {
                let repeat = repeat_count(&start, "number-columns-repeated")?;
                if let Some(row) = self.row.as_mut() {
                    row.col = row.col.saturating_add(repeat);
                }
                Ok(())
            }
            (NS_TEXT, "p") => {
                if self.cell.is_some() {
                    self.para = Some(String::new());
                }
                Ok(())
            }
            (NS_TEXT, "tab") => {
                if let Some(para) = self.para.as_mut() {
                    para.push('\t');
                }
                Ok(())
            }
            (NS_TEXT, "s") => {
                let count = match attribute(&start, NS_TEXT, "c") {
                    Some(text) => text.parse::<usize>().map_err(|_| bad_value("text:c"))?,
                    None => 1,
                };
                if let Some(para) = self.para.as_mut() {
                    para.extend(std::iter::repeat_n(' ', count));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(para) = self.para.as_mut() {
            para.push_str(text);
        }
    }

    fn end(&mut self, namespace: &str, local_name: &str) -> Result<(), OdsError> {
        match (namespace, local_name) {
            (NS_TEXT, "p") => {
                if let (Some(para), Some(cell)) = (self.para.take(), self.cell.as_mut()) {
                    cell.paragraphs.push(para);
                }
                Ok(())
            }
            (NS_TABLE, "table-cell") => self.end_cell(),
            (NS_TABLE, "table-row") => self.end_row(),
            (NS_TABLE, "table") => {
                self.sheet = None;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn begin_table(&mut self, start: &Start) -> Result<(), OdsError> {
        let name = attribute(start, NS_TABLE, "name").ok_or_else(|| bad_value("table:name"))?;
        if self.sheets >= self.limits.sheets {
            return Err(PackageError::Limit(LimitKind::Sheets).into());
        }
        if !self.names.insert(fold_name(name)) {
            return Err(OdsError::DuplicateSheetName(name.to_owned()));
        }
        let id = if self.sheets == 0 {
            let first = self.workbook.sheets().first().map(|s| s.id);
            let id = first.ok_or_else(|| bad_value("no default sheet"))?;
            self.workbook
                .set_name(id, name)
                .map_err(|_| OdsError::DuplicateSheetName(name.to_owned()))?;
            id
        } else {
            let id = self.workbook.alloc_id();
            let index = self.workbook.sheets().len();
            self.workbook
                .insert_sheet(index, Worksheet::new(id, name))
                .map_err(|_| PackageError::Limit(LimitKind::Sheets))?;
            id
        };
        self.sheets += 1;
        self.sheet = Some(id);
        self.row_pos = 0;
        self.column_pos = 0;
        Ok(())
    }

    /// A `table:table-column`: its width applies to the columns it covers.
    fn column(&mut self, start: &Start) -> Result<(), OdsError> {
        let repeat = repeat_count(start, "number-columns-repeated")?;
        let first = self.column_pos;
        self.column_pos = first.saturating_add(repeat);
        let Some(id) = self.sheet else {
            return Ok(());
        };
        let width = attribute(start, NS_TABLE, "style-name")
            .and_then(|style| self.styles.column_width(style));
        if let (Some(width), true) = (width, first <= MAX_COL) {
            let count = repeat.min(MAX_COL + 1 - first);
            if let Some(sheet) = self.workbook.sheet_mut(id) {
                sheet.columns.push(ColumnRun {
                    start: first,
                    count,
                    width,
                });
            }
        }
        Ok(())
    }

    fn begin_row(&mut self, start: &Start) -> Result<(), OdsError> {
        let repeat = repeat_count(start, "number-rows-repeated")?;
        self.row = Some(RowState {
            first: self.row_pos,
            repeat,
            col: 0,
            cells: Vec::new(),
        });
        Ok(())
    }

    fn begin_cell(&mut self, start: &Start) -> Result<(), OdsError> {
        let attr = |name: &str| {
            attribute(start, NS_TABLE, name)
                .or_else(|| attribute(start, NS_OFFICE, name))
                .map(str::to_owned)
        };
        let value_type = attribute(start, NS_OFFICE, "value-type");
        let style = attribute(start, NS_TABLE, "style-name");
        for kind in leftout::cell(value_type, style, self.styles) {
            self.left_out.insert(kind);
        }
        self.cell = Some(CellState {
            repeat: repeat_count(start, "number-columns-repeated")?,
            value_type: attribute(start, NS_OFFICE, "value-type").map(str::to_owned),
            value: attribute(start, NS_OFFICE, "value").map(str::to_owned),
            date: attribute(start, NS_OFFICE, "date-value").map(str::to_owned),
            time: attribute(start, NS_OFFICE, "time-value").map(str::to_owned),
            boolean: attribute(start, NS_OFFICE, "boolean-value").map(str::to_owned),
            string_value: attribute(start, NS_OFFICE, "string-value").map(str::to_owned),
            currency: attribute(start, NS_OFFICE, "currency").map(str::to_owned),
            formula: attr("formula"),
            style: attribute(start, NS_TABLE, "style-name").map(str::to_owned),
            paragraphs: Vec::new(),
        });
        Ok(())
    }

    fn end_cell(&mut self) -> Result<(), OdsError> {
        let Some(cell) = self.cell.take() else {
            return Ok(());
        };
        let Some(row) = self.row.as_mut() else {
            return Err(bad_value("table-cell outside a row"));
        };
        let empty = cell.value_type.is_none()
            && cell.formula.is_none()
            && cell.paragraphs.iter().all(String::is_empty);
        if empty {
            row.col = row.col.saturating_add(cell.repeat);
            return Ok(());
        }
        let col = row.col;
        row.col = col.saturating_add(cell.repeat);
        let content = self.content_of(&cell)?;
        if let Some(row) = self.row.as_mut() {
            row.cells.push(PendingCell {
                col,
                repeat: cell.repeat,
                content,
            });
        }
        Ok(())
    }

    fn end_row(&mut self) -> Result<(), OdsError> {
        let Some(row) = self.row.take() else {
            return Ok(());
        };
        if row.cells.is_empty() {
            self.row_pos = row.first.saturating_add(row.repeat);
            return Ok(());
        }
        for copy in 0..row.repeat {
            let index = row.first.saturating_add(copy);
            for pending in &row.cells {
                for across in 0..pending.repeat {
                    let content = shifted(&pending.content, across, copy);
                    self.place(pending.col.saturating_add(across), index, content)?;
                }
            }
        }
        self.row_pos = row.first.saturating_add(row.repeat);
        Ok(())
    }

    fn place(&mut self, col: u32, row: u32, content: CellContent) -> Result<(), OdsError> {
        let id = self.sheet.ok_or(OdsError::Coordinate)?;
        let addr = CellAddr::new(col, row).ok_or(OdsError::Coordinate)?;
        self.populated += 1;
        if self.populated > self.limits.cells {
            return Err(PackageError::Limit(LimitKind::Cells).into());
        }
        let sheet = self.workbook.sheet_mut(id).ok_or(OdsError::Coordinate)?;
        sheet.cells.set_content(addr, Some(content));
        Ok(())
    }

    /// The content of a non-empty cell (ods-mapping §3 rule 6). Formulas keep their text; the
    /// workbook is recalculated after loading, so cached results are used only as values.
    fn content_of(&mut self, cell: &CellState) -> Result<CellContent, OdsError> {
        let text = cell.paragraphs.join("\n");
        if text.chars().count() > self.limits.text_chars {
            return Err(PackageError::Limit(LimitKind::TextLength).into());
        }
        let Some(source) = cell.formula.as_deref() else {
            return self.cached(cell)?.ok_or_else(|| bad_value("empty cell"));
        };
        if let Some(body) = source.strip_prefix("of:=") {
            match parse_of(body) {
                Ok(expr) => return Ok(CellContent::Formula(Formula::from_expr(expr))),
                Err(OfError::Unsupported(_)) => {
                    self.report.protected_formulas += 1;
                    let protected = ProtectedFormula::new(source.to_owned())
                        .ok_or_else(|| bad_value("table:formula"))?;
                    return Ok(CellContent::Protected(protected));
                }
                Err(OfError::Syntax) => {}
            }
        }
        // Any other prefix, or an OpenFormula body that does not parse, keeps the cached value.
        self.report.formulas_as_values += 1;
        match self.cached(cell)? {
            Some(content) => Ok(content),
            None => Ok(CellContent::Protected(
                ProtectedFormula::new(source.to_owned())
                    .ok_or_else(|| bad_value("table:formula"))?,
            )),
        }
    }

    /// The constant a cell's `office:value-type` describes.
    fn cached(&mut self, cell: &CellState) -> Result<Option<CellContent>, OdsError> {
        let number = |text: &Option<String>, detail: &'static str| -> Result<f64, OdsError> {
            let parsed = text
                .as_deref()
                .and_then(|t| t.parse::<f64>().ok())
                .filter(|n| n.is_finite());
            parsed.ok_or_else(|| bad_value(detail))
        };
        let typed = |kind: NumKind, value: f64| -> Result<CellContent, OdsError> {
            TypedNumber::new(kind, value)
                .map(CellContent::Typed)
                .ok_or_else(|| bad_value("typed value"))
        };
        match cell.value_type.as_deref() {
            None => {
                let text = cell.paragraphs.join("\n");
                Ok((!text.is_empty()).then(|| CellContent::Label {
                    align: Alignment::Left,
                    prefix: left_label_prefix(&text),
                    text,
                }))
            }
            Some("float") => Ok(Some(CellContent::Number(number(
                &cell.value,
                "office:value",
            )?))),
            Some("percentage") => {
                let value = number(&cell.value, "office:value")?;
                typed(NumKind::Percent, value).map(Some)
            }
            Some("currency") => {
                let value = number(&cell.value, "office:value")?;
                let code = match cell.currency.as_deref() {
                    None => None,
                    Some(text) => {
                        let code = CurrencyCode::new(text);
                        if code.is_none() {
                            self.left_out.insert(LeftOut::CurrencyCode);
                        }
                        code
                    }
                };
                typed(NumKind::Currency(code), value).map(Some)
            }
            Some("date") => {
                let text = cell
                    .date
                    .as_deref()
                    .ok_or_else(|| bad_value("office:date-value"))?;
                let (kind, serial) =
                    date_serial(text).ok_or_else(|| bad_value("office:date-value"))?;
                typed(kind, serial).map(Some)
            }
            Some("time") => {
                let text = cell
                    .time
                    .as_deref()
                    .ok_or_else(|| bad_value("office:time-value"))?;
                let days = clock_days(text).ok_or_else(|| bad_value("office:time-value"))?;
                typed(NumKind::Time, days).map(Some)
            }
            Some("boolean") => match cell.boolean.as_deref() {
                Some("true") => Ok(Some(CellContent::Bool(true))),
                Some("false") => Ok(Some(CellContent::Bool(false))),
                _ => Err(bad_value("office:boolean-value")),
            },
            Some("string") => {
                let text = cell
                    .string_value
                    .clone()
                    .unwrap_or_else(|| cell.paragraphs.join("\n"));
                if text.chars().count() > self.limits.text_chars {
                    return Err(PackageError::Limit(LimitKind::TextLength).into());
                }
                let align = cell
                    .style
                    .as_deref()
                    .map_or(Alignment::Left, |style| self.styles.alignment(style));
                let prefix = match align {
                    Alignment::Right => Some('"'),
                    Alignment::Center => Some('^'),
                    Alignment::Left => left_label_prefix(&text),
                };
                Ok(Some(CellContent::Label {
                    text,
                    align,
                    prefix,
                }))
            }
            Some(_) => Err(bad_value("office:value-type")),
        }
    }

    fn finish(self, created: Option<String>) -> Result<Loaded, OdsError> {
        if self.sheets == 0 {
            return Err(bad_value("no tables"));
        }
        let mut workbook = self.workbook;
        workbook.meta.created = created;
        let mut report = self.report;
        report.left_out = self.left_out;
        Ok(Loaded { workbook, report })
    }
}

/// The content at an offset inside a repeated block: formulas move with it (ods-mapping §3 rule 5).
fn shifted(content: &CellContent, across: u32, down: u32) -> CellContent {
    match content {
        CellContent::Formula(formula) if across != 0 || down != 0 => {
            CellContent::Formula(formula.shifted(i64::from(across), i64::from(down)))
        }
        other => other.clone(),
    }
}

/// A `number-…-repeated` count: at least 1 and within 32 bits (ods-mapping §3 rule 5).
fn repeat_count(start: &Start, name: &str) -> Result<u32, OdsError> {
    match attribute(start, NS_TABLE, name) {
        None => Ok(1),
        Some(text) => match text.parse::<u32>() {
            Ok(count) if count >= 1 => Ok(count),
            _ => Err(bad_value("repeat count")),
        },
    }
}

fn attribute<'s>(start: &'s Start, namespace: &str, local: &str) -> Option<&'s str> {
    start
        .attributes
        .iter()
        .find(|a| a.namespace == namespace && a.local_name == local)
        .map(|a| a.value.as_str())
}

fn bad_value(detail: &str) -> OdsError {
    OdsError::BadValue {
        part: CONTENT_PATH,
        detail: detail.to_owned(),
    }
}

fn epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1899, 12, 30)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .unwrap_or_default()
}

fn parse_datetime(text: &str) -> Option<NaiveDateTime> {
    let text = text.strip_suffix('Z').unwrap_or(text);
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f").ok()
}

/// `date` or `date-time` to a serial day count since 1899-12-30.
fn date_serial(text: &str) -> Option<(NumKind, f64)> {
    if text.contains('T') {
        let at = parse_datetime(text)?;
        let micros = at.signed_duration_since(epoch()).num_microseconds()?;
        Some((NumKind::DateTime, micros as f64 / MICROS_PER_DAY))
    } else {
        let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
        let days = day.signed_duration_since(epoch().date()).num_days();
        Some((NumKind::Date, days as f64))
    }
}

/// An ISO 8601 duration of a clock time (`PT12H30M00S`, optional leading `-`) in days.
fn clock_days(text: &str) -> Option<f64> {
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let rest = rest.strip_prefix("PT")?;
    let (hours, rest) = rest.split_once('H')?;
    let (minutes, rest) = rest.split_once('M')?;
    let (seconds, rest) = rest.split_once('S')?;
    if !rest.is_empty() {
        return None;
    }
    let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if fraction.len() > 6 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let micros_fraction: i64 = format!("{fraction:0<6}").parse().ok()?;
    let total = hours.parse::<i64>().ok()?.checked_mul(3_600_000_000)?
        + minutes.parse::<i64>().ok()?.checked_mul(60_000_000)?
        + whole.parse::<i64>().ok()?.checked_mul(1_000_000)?
        + micros_fraction;
    let days = total as f64 / MICROS_PER_DAY;
    Some(if negative { -days } else { days })
}
