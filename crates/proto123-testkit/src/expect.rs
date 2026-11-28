//! `.expect` files: the expected result of loading a valid fixture (T128; corpus/README.md,
//! contracts/corpus-and-xtask.md §1). `parse` reads the text and names the line of any error;
//! `check` compares a load with it: every listed cell by content and displayed value, every
//! populated cell listed, and the load report.

use proto123_calc::CalcBook;
use proto123_coord::{CellAddr, col_letters, letters_to_col};
use proto123_engine::left_out_label;
use proto123_model::{Alignment, CellContent};
use proto123_package::{LeftOut, LoadReport, Loaded};
use proto123_value::{ErrorKind, NumKind, Value, parse_iso_date, parse_iso_datetime};
use std::collections::BTreeSet;
use std::fmt;

/// Every left-out kind, so a warning label can be matched back to its kind.
const LEFT_OUT_KINDS: [LeftOut; 14] = [
    LeftOut::NumberFormats,
    LeftOut::CellFormatting,
    LeftOut::RichTextFormatting,
    LeftOut::MergedCells,
    LeftOut::Comments,
    LeftOut::DrawingsAndCharts,
    LeftOut::ChartOrDialogSheets,
    LeftOut::HiddenContent,
    LeftOut::RowHeights,
    LeftOut::ColumnWidths,
    LeftOut::NamedRanges,
    LeftOut::OtherSheetContent,
    LeftOut::CalculationSettings,
    LeftOut::CurrencyCode,
];

/// A parsed `.expect` file.
#[derive(Clone, Debug, PartialEq)]
pub struct Expect {
    /// Sheet names in tab order, when the file lists them.
    pub sheets: Option<Vec<String>>,
    pub cells: Vec<ExpectCell>,
    /// The load report. `None` means the load must report nothing.
    pub warning: Option<Warning>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExpectCell {
    pub sheet: String,
    pub addr: CellAddr,
    pub want: Want,
}

/// What a listed cell holds after load.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Number(f64),
    Text {
        align: Alignment,
        text: String,
    },
    Bool(bool),
    /// A date or date-time (its serial day count), or a time, percent, or currency (its number).
    Typed {
        kind: TypedKind,
        value: f64,
    },
    /// A formula: its canonical text and the value it shows after recalculation.
    Formula {
        source: String,
        shown: Shown,
    },
    /// A protected formula: its `of:` source and the fixed value it shows.
    Protected {
        source: String,
        shown: Shown,
    },
}

/// The display kinds a `typed` line can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypedKind {
    Date,
    DateTime,
    Time,
    Percent,
    /// A currency amount whose code is not kept (an `office:currency` that is not three letters).
    Currency,
}

impl TypedKind {
    fn num_kind(self) -> NumKind {
        match self {
            Self::Date => NumKind::Date,
            Self::DateTime => NumKind::DateTime,
            Self::Time => NumKind::Time,
            Self::Percent => NumKind::Percent,
            Self::Currency => NumKind::Currency(None),
        }
    }
}

/// A value shown in the grid after recalculation.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(ErrorKind),
}

/// The load report a `warning` line lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub left_out: BTreeSet<LeftOut>,
    pub protected: u32,
    pub values: u32,
    pub csv_unparsed: u32,
}

/// A malformed `.expect` file. `line` is 1-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ExpectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "expect line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ExpectError {}

/// Parses an `.expect` file. A `#` that starts a line (after blanks) is a comment; a `#` inside
/// a quoted string or after a keyword (`#DIV/0!`) is text.
pub fn parse(text: &str) -> Result<Expect, ExpectError> {
    let mut expect = Expect {
        sheets: None,
        cells: Vec::new(),
        warning: None,
    };
    for (index, raw) in text.lines().enumerate() {
        let line_no = index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fail = |message: String| ExpectError {
            line: line_no,
            message,
        };
        let mut cur = Cursor::new(line);
        let keyword = cur.word().unwrap_or_default();
        match keyword {
            "sheets" => {
                if expect.sheets.is_some() {
                    return Err(fail("a second `sheets` line".to_owned()));
                }
                expect.sheets = Some(cur.sheet_names().map_err(fail)?);
            }
            "cell" => {
                let cell = cur.cell().map_err(fail)?;
                expect.cells.push(cell);
            }
            "warning" => {
                if expect.warning.is_some() {
                    return Err(fail("a second `warning` line".to_owned()));
                }
                expect.warning = Some(cur.warning().map_err(fail)?);
            }
            "" => return Err(fail("expected `sheets`, `cell`, or `warning`".to_owned())),
            other => return Err(fail(format!("unknown line kind `{other}`"))),
        }
        cur.end().map_err(fail)?;
    }
    Ok(expect)
}

/// A position on one `.expect` line.
struct Cursor<'a> {
    rest: &'a str,
}

impl<'a> Cursor<'a> {
    fn new(line: &'a str) -> Self {
        Self { rest: line }
    }

    fn skip_spaces(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// The next space-delimited word, or `None` at the end of the line.
    fn word(&mut self) -> Option<&'a str> {
        self.skip_spaces();
        if self.rest.is_empty() {
            return None;
        }
        let end = self.rest.find(' ').unwrap_or(self.rest.len());
        let (word, tail) = self.rest.split_at(end);
        self.rest = tail;
        Some(word)
    }

    fn expect_word(&mut self, what: &str) -> Result<&'a str, String> {
        self.word()
            .ok_or_else(|| format!("expected {what} at the end of the line"))
    }

    fn number(&mut self, what: &str) -> Result<f64, String> {
        let word = self.expect_word(what)?;
        let value: f64 = word
            .parse()
            .map_err(|_| format!("{what} `{word}` is not a number"))?;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(format!("{what} `{word}` is not finite"))
        }
    }

    /// A `"…"` string with `\"`, `\\`, `\n`, and `\t` escapes.
    fn quoted(&mut self) -> Result<String, String> {
        self.skip_spaces();
        let Some(body) = self.rest.strip_prefix('"') else {
            return Err("expected a quoted string".to_owned());
        };
        let mut out = String::new();
        let mut chars = body.char_indices();
        while let Some((index, c)) = chars.next() {
            match c {
                '"' => {
                    self.rest = &body[index + 1..];
                    return Ok(out);
                }
                '\\' => match chars.next() {
                    Some((_, '"')) => out.push('"'),
                    Some((_, '\\')) => out.push('\\'),
                    Some((_, 'n')) => out.push('\n'),
                    Some((_, 't')) => out.push('\t'),
                    Some((_, other)) => return Err(format!("unknown escape `\\{other}`")),
                    None => break,
                },
                other => out.push(other),
            }
        }
        Err("unterminated quoted string".to_owned())
    }

    fn arrow(&mut self) -> Result<(), String> {
        match self.word() {
            Some("->") => Ok(()),
            _ => Err("expected `->` before the shown value".to_owned()),
        }
    }

    fn shown(&mut self) -> Result<Shown, String> {
        match self.expect_word("a shown value")? {
            "number" => Ok(Shown::Number(self.number("number")?)),
            "text" => Ok(Shown::Text(self.quoted()?)),
            "bool" => Ok(Shown::Bool(self.boolean()?)),
            "error" => {
                let token = self.expect_word("an error token")?;
                error_from_token(token)
                    .map(Shown::Error)
                    .ok_or_else(|| format!("unknown error token `{token}`"))
            }
            other => Err(format!("unknown shown kind `{other}`")),
        }
    }

    fn boolean(&mut self) -> Result<bool, String> {
        match self.expect_word("TRUE or FALSE")? {
            "TRUE" => Ok(true),
            "FALSE" => Ok(false),
            other => Err(format!("`{other}` is not TRUE or FALSE")),
        }
    }

    /// Sheet names, bare or in single quotes, separated by commas.
    fn sheet_names(&mut self) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        loop {
            self.skip_spaces();
            if self.rest.is_empty() {
                break;
            }
            names.push(self.sheet_name()?);
            self.skip_spaces();
            match self.rest.strip_prefix(',') {
                Some(tail) => self.rest = tail,
                None if self.rest.is_empty() => break,
                None => return Err("expected `,` between sheet names".to_owned()),
            }
        }
        if names.is_empty() {
            return Err("`sheets` names no sheet".to_owned());
        }
        Ok(names)
    }

    /// A sheet name, bare (up to `,`, `!`, or a space) or in single quotes.
    fn sheet_name(&mut self) -> Result<String, String> {
        if let Some(body) = self.rest.strip_prefix('\'') {
            let end = body
                .find('\'')
                .ok_or_else(|| "unterminated sheet name".to_owned())?;
            self.rest = &body[end + 1..];
            return Ok(body[..end].to_owned());
        }
        let end = self.rest.find([',', '!', ' ']).unwrap_or(self.rest.len());
        let (name, tail) = self.rest.split_at(end);
        if name.is_empty() {
            return Err("expected a sheet name".to_owned());
        }
        self.rest = tail;
        Ok(name.to_owned())
    }

    fn cell(&mut self) -> Result<ExpectCell, String> {
        self.skip_spaces();
        let sheet = self.sheet_name()?;
        let rest = self
            .rest
            .strip_prefix('!')
            .ok_or_else(|| "expected `!` after the sheet name".to_owned())?;
        self.rest = rest;
        let addr_text = self.expect_word("a cell address")?;
        let addr =
            parse_addr(addr_text).ok_or_else(|| format!("`{addr_text}` is not a cell address"))?;
        let want = match self.expect_word("a value kind")? {
            "number" => Want::Number(self.number("number")?),
            "text" => {
                let align = match self.expect_word("an alignment")? {
                    "left" => Alignment::Left,
                    "right" => Alignment::Right,
                    "center" => Alignment::Center,
                    other => return Err(format!("unknown alignment `{other}`")),
                };
                Want::Text {
                    align,
                    text: self.quoted()?,
                }
            }
            "bool" => Want::Bool(self.boolean()?),
            "formula" => {
                let source = self.quoted()?;
                self.arrow()?;
                Want::Formula {
                    source,
                    shown: self.shown()?,
                }
            }
            "protected" => {
                let source = self.quoted()?;
                self.arrow()?;
                Want::Protected {
                    source,
                    shown: self.shown()?,
                }
            }
            "typed" => self.typed()?,
            other => return Err(format!("unknown value kind `{other}`")),
        };
        Ok(ExpectCell { sheet, addr, want })
    }

    /// `typed date|datetime <ISO 8601>` or `typed time|percent|currency <number>`.
    fn typed(&mut self) -> Result<Want, String> {
        let (kind, value) = match self.expect_word("a typed kind")? {
            "date" => {
                let text = self.expect_word("an ISO date")?;
                let serial = parse_iso_date(text)
                    .ok_or_else(|| format!("`{text}` is not a valid ISO date"))?;
                (TypedKind::Date, serial)
            }
            "datetime" => {
                let text = self.expect_word("an ISO date-time")?;
                let serial = parse_iso_datetime(text)
                    .ok_or_else(|| format!("`{text}` is not a valid ISO date-time"))?;
                (TypedKind::DateTime, serial)
            }
            "time" => (TypedKind::Time, self.number("time")?),
            "percent" => (TypedKind::Percent, self.number("percent")?),
            "currency" => (TypedKind::Currency, self.number("currency")?),
            other => return Err(format!("unknown typed kind `{other}`")),
        };
        Ok(Want::Typed { kind, value })
    }

    fn warning(&mut self) -> Result<Warning, String> {
        match self.expect_word("`left-out`")? {
            "left-out" => {}
            other => return Err(format!("expected `left-out`, found `{other}`")),
        }
        let labels = self.quoted()?;
        let left_out = parse_left_out(&labels)?;
        let (mut protected, mut values, mut csv_unparsed) = (None, None, None);
        while let Some(key) = self.word() {
            let word = self.expect_word(key)?;
            let count: u32 = word
                .parse()
                .map_err(|_| format!("`{key}` must be a whole number, not `{word}`"))?;
            let slot = match key {
                "protected" => &mut protected,
                "values" => &mut values,
                "csv-unparsed" => &mut csv_unparsed,
                other => return Err(format!("unknown warning count `{other}`")),
            };
            if slot.is_some() {
                return Err(format!("`{key}` is given twice"));
            }
            *slot = Some(count);
        }
        match (protected, values, csv_unparsed) {
            (Some(protected), Some(values), Some(csv_unparsed)) => Ok(Warning {
                left_out,
                protected,
                values,
                csv_unparsed,
            }),
            _ => Err("a warning needs `protected`, `values`, and `csv-unparsed` counts".to_owned()),
        }
    }

    /// Fails when anything is left on the line.
    fn end(&mut self) -> Result<(), String> {
        self.skip_spaces();
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(format!("unexpected text `{}`", self.rest))
        }
    }
}

/// `A1`-style address (column letters, then a 1-based row).
fn parse_addr(text: &str) -> Option<CellAddr> {
    let split = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = text.split_at(split);
    let col = letters_to_col(letters)?;
    let row: u32 = digits.parse().ok()?;
    let row = row.checked_sub(1)?;
    CellAddr::new(col, row)
}

fn error_from_token(token: &str) -> Option<ErrorKind> {
    [
        ErrorKind::Div0,
        ErrorKind::Ref,
        ErrorKind::Name,
        ErrorKind::Value,
        ErrorKind::Circ,
    ]
    .into_iter()
    .find(|kind| kind.token() == token)
}

/// Splits a warning's label list. Labels may contain commas (`hidden rows, columns, or
/// sheets`), so each label is matched in full rather than split on commas.
fn parse_left_out(labels: &str) -> Result<BTreeSet<LeftOut>, String> {
    let mut out = BTreeSet::new();
    let mut rest = labels;
    while !rest.is_empty() {
        let kind = LEFT_OUT_KINDS
            .iter()
            .copied()
            .find(|kind| {
                let label = left_out_label(*kind);
                rest.strip_prefix(label)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(", "))
            })
            .ok_or_else(|| format!("unknown left-out label at `{rest}`"))?;
        let label = left_out_label(kind);
        out.insert(kind);
        rest = rest[label.len()..].trim_start_matches(", ");
    }
    Ok(out)
}

/// Every mismatch between a load and its `.expect`, each naming its cell. Empty when it matches.
/// Formulas are recalculated with `CalcBook` first, the way a session opens a document.
pub fn check(expect: &Expect, loaded: &Loaded) -> Vec<String> {
    let mut problems = check_cells(expect, loaded);
    let wanted_report = match &expect.warning {
        None => LoadReport::default(),
        Some(w) => LoadReport {
            left_out: w.left_out.clone(),
            protected_formulas: w.protected,
            formulas_as_values: w.values,
            unparsed_csv_formulas: w.csv_unparsed,
        },
    };
    if loaded.report != wanted_report {
        problems.push(format!(
            "warning: expected {wanted_report:?}, got {:?}",
            loaded.report
        ));
    }
    problems
}

/// The sheet names and cells only, without the load report. A file that has been saved and read
/// again no longer carries the content the first load left out, so its report differs (FR-022).
pub fn check_cells(expect: &Expect, loaded: &Loaded) -> Vec<String> {
    let mut problems = Vec::new();
    let workbook = &loaded.workbook;
    if let Some(names) = &expect.sheets {
        let actual: Vec<&str> = workbook.sheets().iter().map(|s| s.name.as_str()).collect();
        let wanted: Vec<&str> = names.iter().map(String::as_str).collect();
        if actual != wanted {
            problems.push(format!("sheets: expected {wanted:?}, got {actual:?}"));
        }
    }

    let (book, _) = CalcBook::from_workbook(workbook.clone());
    let mut listed = BTreeSet::new();
    for cell in &expect.cells {
        let label = format!("{}!{}", cell.sheet, address_text(cell.addr));
        let Some(sheet) = workbook.sheets().iter().find(|s| s.name == cell.sheet) else {
            problems.push(format!("{label}: no such sheet"));
            continue;
        };
        listed.insert((sheet.id, cell.addr));
        if let Err(message) = compare(&book, sheet.id, cell) {
            problems.push(format!("{label}: {message}"));
        }
    }

    for sheet in workbook.sheets() {
        for (addr, _) in sheet.cells.iter() {
            if !listed.contains(&(sheet.id, addr)) {
                problems.push(format!(
                    "{}!{}: populated but not listed",
                    sheet.name,
                    address_text(addr)
                ));
            }
        }
    }

    problems
}

fn address_text(addr: CellAddr) -> String {
    format!("{}{}", col_letters(addr.col()), addr.row() + 1)
}

fn compare(
    book: &CalcBook,
    sheet: proto123_coord::SheetId,
    cell: &ExpectCell,
) -> Result<(), String> {
    let Some(content) = book.content(sheet, cell.addr) else {
        return Err(format!("expected {:?}, but the cell is empty", cell.want));
    };
    let value = book.value(sheet, cell.addr);
    let matched = match (&cell.want, content) {
        (Want::Number(n), CellContent::Number(m)) => n.to_bits() == m.to_bits(),
        (
            Want::Text { align, text },
            CellContent::Label {
                text: t, align: a, ..
            },
        ) => text == t && align == a,
        (Want::Bool(b), CellContent::Bool(c)) => b == c,
        (Want::Typed { kind, value: v }, CellContent::Typed(t)) => {
            t.kind() == kind.num_kind() && t.value().to_bits() == v.to_bits()
        }
        (Want::Formula { source, shown }, CellContent::Formula(f)) => {
            f.canonical == *source && shown_matches(shown, &value)
        }
        (Want::Protected { source, shown }, CellContent::Protected(p)) => {
            p.source() == source && shown_matches(shown, &value)
        }
        _ => false,
    };
    if matched {
        Ok(())
    } else {
        Err(format!(
            "expected {:?}, got content {content:?} showing {value}",
            cell.want
        ))
    }
}

fn shown_matches(shown: &Shown, value: &Value) -> bool {
    match (shown, value) {
        (Shown::Number(n), Value::Number(m)) => n.to_bits() == m.to_bits(),
        (Shown::Number(n), Value::Typed(t)) => n.to_bits() == t.value().to_bits(),
        (Shown::Text(s), Value::Text(t)) => s == t,
        (Shown::Text(s), Value::Empty) => s.is_empty(),
        (Shown::Bool(b), Value::Bool(c)) => b == c,
        (Shown::Error(k), Value::Error(e)) => k == e,
        _ => false,
    }
}
