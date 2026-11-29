//! `.ods` writer (contracts/ods-mapping.md §1–§2; FR-023 to FR-028). Deterministic: sheets,
//! rows, and cells are written in sorted order, attributes in a fixed order, and the save time
//! comes from the caller, so two saves of one workbook are byte-identical.

use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use proto123_formula::print_of;
use proto123_model::{Alignment, Cell, CellContent, Workbook, Worksheet};
use proto123_package::PackageWriter;
use proto123_value::{NumKind, TypedNumber, Value, format_full};
use std::collections::BTreeMap;

pub const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";
const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""#;
const XML_DECL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
/// Width of the grid text for typed values; wide enough that the digits are not cut.
const DISPLAY_WIDTH: usize = 32;

/// What `meta.xml` records about the save: its UTC time and the generator name.
#[derive(Clone, Copy, Debug)]
pub struct SaveMeta<'a> {
    pub saved_at: NaiveDateTime,
    pub generator: &'a str,
}

/// Writes `workbook` as a complete ODF 1.3 spreadsheet package. Infallible: the model already
/// obeys every format limit.
pub fn write_ods(workbook: &Workbook, meta: &SaveMeta<'_>) -> Vec<u8> {
    let mut styles = Styles::default();
    let body = spreadsheet_body(workbook, &mut styles);
    let content = content_xml(&body, &styles);

    let mut package = PackageWriter::new();
    package.add_stored("mimetype", MIMETYPE.as_bytes());
    package.add_deflated("META-INF/manifest.xml", manifest_xml().as_bytes());
    package.add_deflated("meta.xml", meta_xml(workbook, meta).as_bytes());
    package.add_deflated("styles.xml", styles_xml().as_bytes());
    package.add_deflated("content.xml", content.as_bytes());
    package.finish(dos_time(meta.saved_at))
}

/// Automatic styles the body refers to, in first-use order.
#[derive(Default)]
struct Styles {
    column_widths: Vec<String>,
    right: bool,
    center: bool,
}

impl Styles {
    fn column_style(&mut self, width: &str) -> String {
        let index = match self.column_widths.iter().position(|w| w == width) {
            Some(index) => index,
            None => {
                self.column_widths.push(width.to_owned());
                self.column_widths.len() - 1
            }
        };
        format!("co{}", index + 1)
    }
}

fn spreadsheet_body(workbook: &Workbook, styles: &mut Styles) -> String {
    let mut out = String::new();
    for sheet in workbook.sheets() {
        table(sheet, styles, &mut out);
    }
    out
}

fn table(sheet: &Worksheet, styles: &mut Styles, out: &mut String) {
    let grid = grid_of(sheet);
    let last_row = grid.keys().next_back().map_or(0, |(row, _)| *row);
    let last_col = last_column(sheet, &grid);

    out.push_str(&format!(
        r#"<table:table table:name="{}" table:style-name="ta1">"#,
        escape_attr(&sheet.name)
    ));
    columns(sheet, last_col, styles, out);

    let mut row = 0;
    while row <= last_row {
        let cells = grid.range((row, 0)..=(row, u32::MAX));
        let populated: BTreeMap<u32, &Cell> = cells.map(|((_, col), cell)| (*col, *cell)).collect();
        if populated.is_empty() {
            let run_end =
                next_populated_row(&grid, row).map_or(last_row + 1, |r| r.min(last_row + 1));
            let count = run_end - row;
            out.push_str(&repeated_row(count));
            row = run_end;
        } else {
            out.push_str("<table:table-row>");
            cells_of_row(&populated, styles, out);
            out.push_str("</table:table-row>");
            row += 1;
        }
    }
    out.push_str("</table:table>");
}

/// The first row after `row` that holds a populated cell.
fn next_populated_row(grid: &BTreeMap<(u32, u32), &Cell>, row: u32) -> Option<u32> {
    grid.range((row + 1, 0)..).next().map(|((r, _), _)| *r)
}

fn repeated_row(count: u32) -> String {
    if count > 1 {
        format!(
            r#"<table:table-row table:number-rows-repeated="{count}"><table:table-cell/></table:table-row>"#
        )
    } else {
        "<table:table-row><table:table-cell/></table:table-row>".to_owned()
    }
}

fn cells_of_row(populated: &BTreeMap<u32, &Cell>, styles: &mut Styles, out: &mut String) {
    let mut next_col = 0;
    for (col, cell) in populated {
        if *col > next_col {
            out.push_str(&repeated_empty_cell(col - next_col));
        }
        cell_xml(cell, styles, out);
        next_col = col + 1;
    }
}

fn repeated_empty_cell(count: u32) -> String {
    if count > 1 {
        format!(r#"<table:table-cell table:number-columns-repeated="{count}"/>"#)
    } else {
        "<table:table-cell/>".to_owned()
    }
}

/// Every populated cell keyed by `(row, column)`, sorted.
fn grid_of(sheet: &Worksheet) -> BTreeMap<(u32, u32), &Cell> {
    sheet
        .cells
        .iter()
        .map(|(addr, cell)| ((addr.row(), addr.col()), cell))
        .collect()
}

/// The last column that holds a cell or lies under a column run, or 0.
fn last_column(sheet: &Worksheet, grid: &BTreeMap<(u32, u32), &Cell>) -> u32 {
    let from_cells = grid.keys().map(|(_, col)| *col).max().unwrap_or(0);
    let from_runs = sheet
        .columns
        .iter()
        .map(|run| run.start + run.count - 1)
        .max()
        .unwrap_or(0);
    from_cells.max(from_runs)
}

/// `table:table-column` elements covering columns `0..=last_col`: runs carry their width, gaps
/// are plain repeated columns.
fn columns(sheet: &Worksheet, last_col: u32, styles: &mut Styles, out: &mut String) {
    let end = last_col + 1;
    let mut col = 0;
    while col < end {
        match sheet
            .columns
            .iter()
            .find(|run| run.start <= col && col < run.start + run.count)
        {
            Some(run) => {
                let count = (run.start + run.count).min(end) - col;
                let style = styles.column_style(run.width.as_str());
                out.push_str(&format!(
                    r#"<table:table-column table:style-name="{style}" table:number-columns-repeated="{count}"/>"#
                ));
                col += count;
            }
            None => {
                let next_run = sheet
                    .columns
                    .iter()
                    .filter(|run| run.start > col)
                    .map(|run| run.start)
                    .min()
                    .unwrap_or(end)
                    .min(end);
                out.push_str(&if next_run - col > 1 {
                    format!(
                        r#"<table:table-column table:number-columns-repeated="{}"/>"#,
                        next_run - col
                    )
                } else {
                    "<table:table-column/>".to_owned()
                });
                col = next_run;
            }
        }
    }
}

fn cell_xml(cell: &Cell, styles: &mut Styles, out: &mut String) {
    let (attrs, paragraphs) = match &cell.content {
        CellContent::Number(n) => (float_attrs(*n), paragraph(&format_full(*n))),
        CellContent::Bool(b) => (bool_attrs(*b), paragraph(if *b { "TRUE" } else { "FALSE" })),
        CellContent::Typed(t) => {
            let attrs = typed_attrs(t);
            (attrs, paragraph(&t.grid_text(DISPLAY_WIDTH)))
        }
        CellContent::Label { text, align, .. } => {
            let style = match align {
                Alignment::Right => {
                    styles.right = true;
                    r#" table:style-name="ceR""#
                }
                Alignment::Center => {
                    styles.center = true;
                    r#" table:style-name="ceC""#
                }
                Alignment::Left => "",
            };
            (
                format!(r#"office:value-type="string"{style}"#),
                label_paragraphs(text),
            )
        }
        CellContent::Formula(formula) => {
            let attrs = format!(
                r#"table:formula="{}" {}"#,
                escape_attr(&format!("of:={}", print_of(&formula.expr))),
                value_attrs(&cell.value)
            );
            (attrs, paragraph(&display_of(&cell.value)))
        }
        CellContent::Protected(protected) => (
            format!(
                r##"table:formula="{}" office:value-type="string" office:string-value="#NAME?""##,
                escape_attr(protected.source())
            ),
            paragraph("#NAME?"),
        ),
    };
    out.push_str(&format!(
        "<table:table-cell {attrs}>{paragraphs}</table:table-cell>"
    ));
}

/// Attributes for a cached formula result.
fn value_attrs(value: &Value) -> String {
    match value {
        Value::Empty => float_attrs(0.0),
        Value::Number(n) => float_attrs(*n),
        Value::Text(s) => format!(
            r#"office:value-type="string" office:string-value="{}""#,
            escape_attr(s)
        ),
        Value::Bool(b) => bool_attrs(*b),
        Value::Error(e) => format!(
            r#"office:value-type="string" office:string-value="{}""#,
            e.token()
        ),
        Value::Typed(t) => typed_attrs(t),
    }
}

fn display_of(value: &Value) -> String {
    match value {
        Value::Empty => String::new(),
        Value::Number(n) => format_full(*n),
        Value::Text(s) => s.clone(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Value::Error(e) => e.token().to_owned(),
        Value::Typed(t) => t.grid_text(DISPLAY_WIDTH),
    }
}

fn float_attrs(n: f64) -> String {
    format!(
        r#"office:value-type="float" office:value="{}""#,
        number_text(n)
    )
}

fn bool_attrs(b: bool) -> String {
    format!(
        r#"office:value-type="boolean" office:boolean-value="{}""#,
        if b { "true" } else { "false" }
    )
}

/// Attributes for a typed number. Dates whose serial cannot be converted fall back to a float so
/// the value is kept.
fn typed_attrs(t: &TypedNumber) -> String {
    let value = t.value();
    match t.kind() {
        NumKind::Percent => format!(
            r#"office:value-type="percentage" office:value="{}""#,
            number_text(value)
        ),
        NumKind::Currency(code) => {
            let currency = code
                .map(|c| format!(r#" office:currency="{}""#, c.as_str()))
                .unwrap_or_default();
            format!(
                r#"office:value-type="currency" office:value="{}"{currency}"#,
                number_text(value)
            )
        }
        NumKind::Date => match serial_to_datetime(value) {
            Some(at) => format!(
                r#"office:value-type="date" office:date-value="{}""#,
                at.format("%Y-%m-%d")
            ),
            None => float_attrs(value),
        },
        NumKind::DateTime => match serial_to_datetime(value) {
            Some(at) => format!(
                r#"office:value-type="date" office:date-value="{}""#,
                iso_datetime(at)
            ),
            None => float_attrs(value),
        },
        NumKind::Time => format!(
            r#"office:value-type="time" office:time-value="{}""#,
            duration_text(value)
        ),
    }
}

/// Shortest round-trip form, in exponent notation outside `[1e-5, 1e15)` (ods-mapping §2).
fn number_text(n: f64) -> String {
    let magnitude = n.abs();
    if n == 0.0 || (1e-5..1e15).contains(&magnitude) {
        format!("{n}")
    } else {
        format!("{n:e}")
    }
}

/// Days since 1899-12-30 to a date-time, rounded to the microsecond.
fn serial_to_datetime(days: f64) -> Option<NaiveDateTime> {
    let micros = (days * 86_400_000_000.0).round();
    if !micros.is_finite() || micros.abs() > 9.0e18 {
        return None;
    }
    epoch()
        .and_hms_opt(0, 0, 0)?
        .checked_add_signed(TimeDelta::microseconds(micros as i64))
}

fn epoch() -> NaiveDate {
    // Fixed, valid date; the fallback is unreachable but keeps the function panic-free.
    NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or(NaiveDate::MIN)
}

fn iso_datetime(at: NaiveDateTime) -> String {
    if at.nanosecond() == 0 {
        at.format("%Y-%m-%dT%H:%M:%S").to_string()
    } else {
        at.format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
    }
}

/// ISO 8601 duration `PT…` for a time of day in days, with a leading `-` when negative.
fn duration_text(days: f64) -> String {
    let total = (days.abs() * 86_400_000_000.0).round() as i64;
    let sign = if days < 0.0 && total != 0 { "-" } else { "" };
    let hours = total / 3_600_000_000;
    let minutes = (total / 60_000_000) % 60;
    let micros = total % 60_000_000;
    let seconds = micros / 1_000_000;
    let fraction = micros % 1_000_000;
    if fraction == 0 {
        format!("{sign}PT{hours:02}H{minutes:02}M{seconds:02}S")
    } else {
        let digits = format!("{fraction:06}");
        let trimmed = digits.trim_end_matches('0');
        format!("{sign}PT{hours:02}H{minutes:02}M{seconds:02}.{trimmed}S")
    }
}

/// One `text:p` per line of a label. Tabs become `text:tab`; a run of `k` spaces becomes one
/// space and `text:s` with `c = k - 1`.
fn label_paragraphs(text: &str) -> String {
    text.split('\n').map(label_line).collect()
}

fn label_line(line: &str) -> String {
    let mut out = String::from("<text:p>");
    let mut spaces = 0;
    let flush = |out: &mut String, spaces: &mut usize| {
        match *spaces {
            0 => {}
            1 => out.push(' '),
            n => out.push_str(&format!(r#" <text:s text:c="{}"/>"#, n - 1)),
        }
        *spaces = 0;
    };
    for c in line.chars() {
        if c == ' ' {
            spaces += 1;
            continue;
        }
        flush(&mut out, &mut spaces);
        match c {
            '\t' => out.push_str("<text:tab/>"),
            other => out.push_str(&escape_text(other.encode_utf8(&mut [0; 4]))),
        }
    }
    flush(&mut out, &mut spaces);
    out.push_str("</text:p>");
    out
}

fn paragraph(text: &str) -> String {
    format!("<text:p>{}</text:p>", escape_text(text))
}

fn content_xml(body: &str, styles: &Styles) -> String {
    let mut automatic = String::new();
    for (index, width) in styles.column_widths.iter().enumerate() {
        automatic.push_str(&format!(
            r#"<style:style style:name="co{}" style:family="table-column"><style:table-column-properties style:column-width="{}"/></style:style>"#,
            index + 1,
            escape_attr(width)
        ));
    }
    automatic.push_str(
        r#"<style:style style:name="ta1" style:family="table" style:master-page-name="Default"/>"#,
    );
    if styles.right {
        automatic.push_str(r#"<style:style style:name="ceR" style:family="table-cell"><style:paragraph-properties fo:text-align="end"/></style:style>"#);
    }
    if styles.center {
        automatic.push_str(r#"<style:style style:name="ceC" style:family="table-cell"><style:paragraph-properties fo:text-align="center"/></style:style>"#);
    }
    format!(
        r#"{XML_DECL}
<office:document-content {NS} xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" office:version="1.3"><office:automatic-styles>{automatic}</office:automatic-styles><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"#
    )
}

fn styles_xml() -> String {
    format!(
        r#"{XML_DECL}
<office:document-styles {NS} office:version="1.3"><office:styles/><office:automatic-styles><style:page-layout style:name="pm1"><style:page-layout-properties fo:page-width="21cm" fo:page-height="29.7cm"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name="Default" style:page-layout-name="pm1"/></office:master-styles></office:document-styles>"#
    )
}

fn manifest_xml() -> String {
    format!(
        r#"{XML_DECL}
<manifest:manifest {NS} manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="{MIMETYPE}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/></manifest:manifest>"#
    )
}

fn meta_xml(workbook: &Workbook, meta: &SaveMeta<'_>) -> String {
    let saved = format!("{}Z", meta.saved_at.format("%Y-%m-%dT%H:%M:%S"));
    let created = workbook
        .meta
        .created
        .clone()
        .unwrap_or_else(|| saved.clone());
    format!(
        r#"{XML_DECL}
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" office:version="1.3"><office:meta><meta:generator>{}</meta:generator><meta:creation-date>{}</meta:creation-date><dc:date>{saved}</dc:date></office:meta></office:document-meta>"#,
        escape_text(meta.generator),
        escape_text(&created)
    )
}

/// DOS date-time: date in the high 16 bits, time in the low 16 bits. Years before 1980 clamp.
fn dos_time(at: NaiveDateTime) -> u32 {
    let year = (at.year().max(1980) - 1980) as u32;
    let date = (year << 9) | (at.month() << 5) | at.day();
    let time = (at.hour() << 11) | (at.minute() << 5) | (at.second() / 2);
    (date << 16) | time
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

fn escape_attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            other => out.push_str(&escape_text(other.encode_utf8(&mut [0; 4]))),
        }
    }
    out
}
