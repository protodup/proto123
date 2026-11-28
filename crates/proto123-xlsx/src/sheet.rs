//! Worksheet parts (contracts/xlsx-import.md §4–§6): cells, formulas with shared-formula
//! expansion, and the content the slice leaves out.

use crate::dates::{self, Class};
use crate::error::XlsxError;
use crate::styles::{Styles, Xf};
use crate::xml::{NS_MAIN, attr};
use proto123_coord::{CellAddr, MAX_COL, MAX_ROW, RefAddr, RefSyntax};
use proto123_formula::{Expr, Flavour, Formula};
use proto123_model::{Alignment, CellContent, Worksheet, left_label_prefix};
use proto123_package::{
    Event, GuardedReader, LeftOut, LimitKind, LoadReport, PackageError, ReadLimits, Start,
};
use proto123_value::{ErrorKind, NumKind, TypedNumber, parse_iso_date, parse_iso_datetime};
use std::collections::HashMap;

/// What a worksheet reader needs from the rest of the workbook.
pub(crate) struct Context<'a> {
    pub sst: &'a [String],
    pub styles: &'a Styles,
    pub date1904: bool,
    pub limits: &'a ReadLimits,
}

/// Counts shared by every sheet of one load: the report and the populated cells (FR-057).
#[derive(Default)]
pub(crate) struct Tally {
    pub report: LoadReport,
    pub populated: u64,
}

/// Reads one worksheet part into `sheet`.
pub(crate) fn read_sheet(
    xml: &[u8],
    ctx: &Context<'_>,
    tally: &mut Tally,
    sheet: &mut Worksheet,
) -> Result<(), XlsxError> {
    let mut reader = SheetReader {
        ctx,
        tally,
        sheet,
        masters: HashMap::new(),
        row: None,
        last_row: None,
        next_col: Some(0),
        cell: None,
        collect: None,
        in_inline: false,
        in_phonetic: false,
    };
    for event in GuardedReader::new(xml, ctx.limits) {
        match event? {
            Event::Start(start) => reader.start(&start)?,
            Event::Text(text) => reader.text(&text),
            Event::End {
                namespace,
                local_name,
            } => reader.end(&namespace, &local_name)?,
        }
    }
    Ok(())
}

/// Which text the current element collects.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Collect {
    Formula,
    Value,
    Inline,
}

/// The `f` element's attributes (ECMA-376 §18.3.1.40).
struct FormulaAttrs {
    kind: Option<String>,
    shared_index: Option<u32>,
}

/// One `c` element while it is read.
struct CellState {
    /// The `r` attribute as written, for messages.
    reference: String,
    /// The position, or `None` when `r` is outside the grid or malformed.
    pos: Option<CellAddr>,
    t: Option<String>,
    s: Option<String>,
    formula: Option<FormulaAttrs>,
    formula_text: String,
    value: Option<String>,
    inline: Option<String>,
    inline_rich: bool,
}

struct SheetReader<'a> {
    ctx: &'a Context<'a>,
    tally: &'a mut Tally,
    sheet: &'a mut Worksheet,
    /// Shared-formula masters by index: the origin and its formula, or `None` when the master
    /// could not be translated (its dependents then keep their stored values).
    masters: HashMap<u32, Option<(CellAddr, Formula)>>,
    /// The current row, or `None` when its `r` is outside the grid.
    row: Option<u32>,
    /// The last row index, for rows without `r`.
    last_row: Option<u32>,
    /// The next column for a cell without `r`, or `None` after an unplaceable cell.
    next_col: Option<u32>,
    cell: Option<CellState>,
    collect: Option<Collect>,
    in_inline: bool,
    in_phonetic: bool,
}

impl SheetReader<'_> {
    fn left_out(&mut self, kind: LeftOut) {
        self.tally.report.left_out.insert(kind);
    }

    fn start(&mut self, start: &Start) -> Result<(), XlsxError> {
        if start.namespace != NS_MAIN {
            return Ok(());
        }
        match start.local_name.as_str() {
            "row" => self.begin_row(start),
            "c" => {
                self.begin_cell(start);
                Ok(())
            }
            "f" => {
                if let Some(cell) = self.cell.as_mut() {
                    let shared_index = match attr(start, "si") {
                        Some(text) => Some(
                            text.parse::<u32>()
                                .map_err(|_| XlsxError::BadValue("si".to_owned()))?,
                        ),
                        None => None,
                    };
                    cell.formula = Some(FormulaAttrs {
                        kind: attr(start, "t").map(str::to_owned),
                        shared_index,
                    });
                    self.collect = Some(Collect::Formula);
                }
                Ok(())
            }
            "v" => {
                if let Some(cell) = self.cell.as_mut() {
                    cell.value = Some(String::new());
                    self.collect = Some(Collect::Value);
                }
                Ok(())
            }
            "is" => {
                if let Some(cell) = self.cell.as_mut() {
                    cell.inline = Some(String::new());
                    self.in_inline = true;
                }
                Ok(())
            }
            "t" if self.in_inline => {
                self.collect = Some(Collect::Inline);
                Ok(())
            }
            "r" if self.in_inline => {
                if let Some(cell) = self.cell.as_mut() {
                    cell.inline_rich = true;
                }
                Ok(())
            }
            "rPh" if self.in_inline => {
                self.in_phonetic = true;
                Ok(())
            }
            "col" => {
                self.left_out(LeftOut::ColumnWidths);
                if is_true(attr(start, "hidden")) {
                    self.left_out(LeftOut::HiddenContent);
                }
                Ok(())
            }
            "mergeCell" => {
                self.left_out(LeftOut::MergedCells);
                Ok(())
            }
            "hyperlinks"
            | "dataValidations"
            | "conditionalFormatting"
            | "sheetProtection"
            | "autoFilter"
            | "tableParts" => {
                self.left_out(LeftOut::OtherSheetContent);
                Ok(())
            }
            "drawing" | "legacyDrawing" => {
                self.left_out(LeftOut::DrawingsAndCharts);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn text(&mut self, text: &str) {
        let (Some(collect), Some(cell)) = (self.collect, self.cell.as_mut()) else {
            return;
        };
        match collect {
            Collect::Formula => cell.formula_text.push_str(text),
            Collect::Value => {
                if let Some(value) = cell.value.as_mut() {
                    value.push_str(text);
                }
            }
            Collect::Inline => {
                if !self.in_phonetic
                    && let Some(inline) = cell.inline.as_mut()
                {
                    inline.push_str(text);
                }
            }
        }
    }

    fn end(&mut self, namespace: &str, local_name: &str) -> Result<(), XlsxError> {
        if namespace != NS_MAIN {
            return Ok(());
        }
        match local_name {
            "c" => match self.cell.take() {
                Some(cell) => self.finish_cell(cell),
                None => Ok(()),
            },
            "f" | "v" | "t" => {
                self.collect = None;
                Ok(())
            }
            "is" => {
                self.in_inline = false;
                Ok(())
            }
            "rPh" => {
                self.in_phonetic = false;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn begin_row(&mut self, start: &Start) -> Result<(), XlsxError> {
        self.row = match attr(start, "r") {
            Some(text) => text
                .parse::<u32>()
                .ok()
                .and_then(|r| r.checked_sub(1))
                .filter(|row| *row <= MAX_ROW),
            None => match self.last_row {
                Some(last) => last.checked_add(1).filter(|row| *row <= MAX_ROW),
                None => Some(0),
            },
        };
        self.last_row = self.row;
        self.next_col = Some(0);
        if is_true(attr(start, "hidden")) {
            self.left_out(LeftOut::HiddenContent);
        }
        if is_true(attr(start, "customHeight")) {
            self.left_out(LeftOut::RowHeights);
        }
        Ok(())
    }

    fn begin_cell(&mut self, start: &Start) {
        let (pos, reference) = match attr(start, "r") {
            Some(text) => {
                let pos = match RefAddr::classify(text) {
                    RefSyntax::Valid(at) if !at.col_abs && !at.row_abs => Some(at.addr),
                    _ => None,
                };
                self.next_col = pos.and_then(|p| p.col().checked_add(1));
                (pos, text.to_owned())
            }
            None => {
                let pos = match (self.next_col, self.row) {
                    (Some(col), Some(row)) if col <= MAX_COL => {
                        self.next_col = col.checked_add(1);
                        CellAddr::new(col, row)
                    }
                    _ => {
                        self.next_col = None;
                        None
                    }
                };
                (pos, String::new())
            }
        };
        self.cell = Some(CellState {
            reference,
            pos,
            t: attr(start, "t").map(str::to_owned),
            s: attr(start, "s").map(str::to_owned),
            formula: None,
            formula_text: String::new(),
            value: None,
            inline: None,
            inline_rich: false,
        });
    }

    /// Stores a finished cell: its content, or nothing for a formatted blank (contract §4).
    fn finish_cell(&mut self, cell: CellState) -> Result<(), XlsxError> {
        let style = self.style_of(&cell)?;
        let Some(content) = self.content_of(&cell, style)? else {
            return Ok(());
        };
        if style.formatted {
            self.left_out(LeftOut::CellFormatting);
        }
        let addr = cell
            .pos
            .ok_or_else(|| XlsxError::CellReference(placement_name(&cell, self.row)))?;
        if self.sheet.cells.cell(addr).is_some() {
            return Err(XlsxError::DuplicateCell(cell.reference));
        }
        self.tally.populated += 1;
        if self.tally.populated > self.ctx.limits.cells {
            return Err(PackageError::Limit(LimitKind::Cells).into());
        }
        self.sheet.cells.set_content(addr, Some(content));
        Ok(())
    }

    fn style_of(&self, cell: &CellState) -> Result<Xf, XlsxError> {
        let index = match cell.s.as_deref() {
            None => 0,
            Some(text) => text
                .parse::<u32>()
                .map_err(|_| XlsxError::BadValue("s".to_owned()))?,
        };
        self.ctx
            .styles
            .xf(index)
            .ok_or_else(|| XlsxError::BadValue("s".to_owned()))
    }

    /// The content of a cell with a formula or a stored value (contract §4, §5). `None` for a
    /// cell with neither.
    fn content_of(
        &mut self,
        cell: &CellState,
        style: Xf,
    ) -> Result<Option<CellContent>, XlsxError> {
        let class = self.ctx.styles.class_of(style.num_fmt);
        let value = self.value_of(cell, class)?;
        let Some(formula) = cell.formula.as_ref() else {
            return Ok(value);
        };
        let text = cell.formula_text.as_str();
        match formula.kind.as_deref() {
            None | Some("normal") if !text.is_empty() => {
                if let Ok(parsed) = Formula::parse(text, Flavour::Xlsx) {
                    return Ok(Some(CellContent::Formula(parsed)));
                }
            }
            Some("shared") => {
                let index = formula
                    .shared_index
                    .ok_or_else(|| XlsxError::BadValue("si".to_owned()))?;
                if !text.is_empty() {
                    let pos = cell
                        .pos
                        .ok_or_else(|| XlsxError::CellReference(cell.reference.clone()))?;
                    match Formula::parse(text, Flavour::Xlsx) {
                        Ok(parsed) => {
                            self.masters.insert(index, Some((pos, parsed.clone())));
                            return Ok(Some(CellContent::Formula(parsed)));
                        }
                        Err(_) => {
                            self.masters.insert(index, None);
                        }
                    }
                } else if let Some(Some((origin, master))) = self.masters.get(&index) {
                    let pos = cell
                        .pos
                        .ok_or_else(|| XlsxError::CellReference(cell.reference.clone()))?;
                    let dc = i64::from(pos.col()) - i64::from(origin.col());
                    let dr = i64::from(pos.row()) - i64::from(origin.row());
                    return Ok(Some(CellContent::Formula(master.shifted(dc, dr))));
                }
            }
            // Array formulas, data tables, and formulas with no usable text keep their value.
            _ => {}
        }
        self.tally.report.formulas_as_values += 1;
        Ok(Some(value.unwrap_or_else(|| {
            CellContent::Formula(Formula::from_expr(Expr::ErrorLit(ErrorKind::Name)))
        })))
    }

    /// The stored value of a cell by its `t` attribute (contract §4).
    fn value_of(
        &mut self,
        cell: &CellState,
        class: Class,
    ) -> Result<Option<CellContent>, XlsxError> {
        match cell.t.as_deref() {
            None | Some("n") => match cell.value.as_deref() {
                None => Ok(None),
                Some(text) => {
                    let value = parse_number(text)?;
                    Ok(Some(self.number(value, class)))
                }
            },
            Some("s") => {
                let text = required(cell.value.as_deref())?;
                let index = text
                    .parse::<u32>()
                    .map_err(|_| XlsxError::BadValue("v".to_owned()))?;
                let shared = self
                    .ctx
                    .sst
                    .get(usize::try_from(index).unwrap_or(usize::MAX))
                    .ok_or(XlsxError::SharedStringIndex(index))?;
                self.label(shared.clone()).map(Some)
            }
            Some("inlineStr") => match cell.inline.as_deref() {
                None => Ok(None),
                Some(text) => {
                    if cell.inline_rich {
                        self.left_out(LeftOut::RichTextFormatting);
                    }
                    self.label(text.to_owned()).map(Some)
                }
            },
            Some("str") => match cell.value.as_deref() {
                None => Ok(None),
                Some(text) => self.label(text.to_owned()).map(Some),
            },
            Some("b") => match cell.value.as_deref() {
                None => Ok(None),
                Some("1") => Ok(Some(CellContent::Bool(true))),
                Some("0") => Ok(Some(CellContent::Bool(false))),
                Some(_) => Err(XlsxError::BadValue("b".to_owned())),
            },
            Some("e") => match cell.value.as_deref() {
                None => Ok(None),
                Some(token) => Ok(Some(CellContent::Formula(Formula::from_expr(
                    Expr::ErrorLit(error_kind(token)),
                )))),
            },
            Some("d") => {
                let text = required(cell.value.as_deref())?;
                let typed = if text.contains('T') {
                    parse_iso_datetime(text).and_then(|v| TypedNumber::new(NumKind::DateTime, v))
                } else {
                    parse_iso_date(text).and_then(|v| TypedNumber::new(NumKind::Date, v))
                };
                typed
                    .map(|t| Some(CellContent::Typed(t)))
                    .ok_or_else(|| XlsxError::BadValue("d".to_owned()))
            }
            Some(_) => Err(XlsxError::BadValue("t".to_owned())),
        }
    }

    /// A number under its format class (contract §3, research R14). A value a format cannot show
    /// stays a plain number, and the load reports number formats.
    fn number(&mut self, value: f64, class: Class) -> CellContent {
        let date1904 = self.ctx.date1904;
        let typed = |kind: NumKind, v: f64| TypedNumber::new(kind, v).map(CellContent::Typed);
        match class {
            Class::Plain { reported } => {
                if reported {
                    self.left_out(LeftOut::NumberFormats);
                }
                CellContent::Number(value)
            }
            Class::Percent => typed(NumKind::Percent, value).unwrap_or(CellContent::Number(value)),
            Class::Time => typed(NumKind::Time, value).unwrap_or(CellContent::Number(value)),
            Class::Date | Class::DateTime => {
                let internal =
                    dates::internal_serial(value, date1904).filter(|v| dates::in_calendar(*v));
                match internal {
                    Some(serial) if class == Class::Date => {
                        typed(NumKind::Date, serial.floor()).unwrap_or(CellContent::Number(value))
                    }
                    Some(serial) => {
                        typed(NumKind::DateTime, serial).unwrap_or(CellContent::Number(value))
                    }
                    None => {
                        self.left_out(LeftOut::NumberFormats);
                        CellContent::Number(value)
                    }
                }
            }
        }
    }

    fn label(&self, text: String) -> Result<CellContent, XlsxError> {
        if text.chars().count() > self.ctx.limits.text_chars {
            return Err(PackageError::Limit(LimitKind::TextLength).into());
        }
        Ok(CellContent::Label {
            align: Alignment::Left,
            prefix: left_label_prefix(&text),
            text,
        })
    }
}

/// A finite number from `<v>` text (`str::parse::<f64>` accepts `inf` and `NaN`, which are not
/// numbers in a workbook).
fn parse_number(text: &str) -> Result<f64, XlsxError> {
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| XlsxError::BadValue("v".to_owned()))
}

fn required(text: Option<&str>) -> Result<&str, XlsxError> {
    text.ok_or_else(|| XlsxError::BadValue("v".to_owned()))
}

/// The five Proto123 error tokens; every other `.xlsx` error token becomes `#VALUE!` (R13).
fn error_kind(token: &str) -> ErrorKind {
    match token {
        "#DIV/0!" => ErrorKind::Div0,
        "#REF!" => ErrorKind::Ref,
        "#NAME?" => ErrorKind::Name,
        _ => ErrorKind::Value,
    }
}

fn is_true(text: Option<&str>) -> bool {
    matches!(text, Some("1" | "true"))
}

/// The name a cell that could not be placed is reported by: its `r`, or else its row.
fn placement_name(cell: &CellState, row: Option<u32>) -> String {
    if !cell.reference.is_empty() {
        return cell.reference.clone();
    }
    match row {
        Some(row) => format!("row {}", u64::from(row) + 1),
        None => "row ?".to_owned(),
    }
}
