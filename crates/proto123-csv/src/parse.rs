//! RFC 4180 tokenizer with the relaxations of contracts/csv-import.md §1: quoted fields with
//! doubled quotes, delimiters and line ends inside them, text after a closing quote kept, `\r\n`
//! or `\n` line ends, and a lone `\r` as data. Rows and columns are limited while reading, so a
//! file over a limit is refused at the line where it goes over.

use crate::{CsvError, CsvErrorKind};
use proto123_package::ReadLimits;

/// Rows the sheet holds (contract §1).
const MAX_ROWS: usize = 1_048_576;
/// Fields per row the sheet holds (contract §1).
const MAX_COLUMNS: usize = 16_384;

/// One field as read, with the line where it began.
pub(crate) struct Field {
    pub text: String,
    pub line: u32,
}

/// What came after a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Delimiter,
    Newline,
    Input,
}

/// Splits `text` into rows of fields. Empty input has no rows.
pub(crate) fn tokenize(
    text: &str,
    delimiter: char,
    limits: &ReadLimits,
) -> Result<Vec<Vec<Field>>, CsvError> {
    let mut records = Vec::new();
    let mut scan = Scanner {
        text,
        pos: 0,
        line: 1,
    };
    if text.is_empty() {
        return Ok(records);
    }
    loop {
        if records.len() >= MAX_ROWS {
            return Err(error(scan.line, CsvErrorKind::TooManyRows));
        }
        let mut fields = Vec::new();
        let end = loop {
            if fields.len() >= MAX_COLUMNS {
                return Err(error(scan.line, CsvErrorKind::TooManyColumns));
            }
            let field_line = scan.line;
            let (field_text, end) = scan.field(delimiter, field_line)?;
            if field_text.chars().count() > limits.text_chars {
                return Err(error(field_line, CsvErrorKind::TextTooLong));
            }
            fields.push(Field {
                text: field_text,
                line: field_line,
            });
            if end != End::Delimiter {
                break end;
            }
        };
        records.push(fields);
        // A final line end is optional: no empty row follows it.
        if end == End::Input || scan.at_end() {
            return Ok(records);
        }
    }
}

fn error(line: u32, kind: CsvErrorKind) -> CsvError {
    CsvError { line, kind }
}

struct Scanner<'a> {
    text: &'a str,
    pos: usize,
    line: u32,
}

impl Scanner<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    /// Reads one field that begins at the current position.
    fn field(&mut self, delimiter: char, field_line: u32) -> Result<(String, End), CsvError> {
        let mut out = String::new();
        if self.peek() == Some('"') {
            self.bump();
            loop {
                match self.bump() {
                    None => return Err(error(field_line, CsvErrorKind::UnterminatedQuote)),
                    Some('"') if self.peek() == Some('"') => {
                        self.bump();
                        out.push('"');
                    }
                    Some('"') => break,
                    Some(c) => {
                        if c == '\n' {
                            self.line += 1;
                        }
                        out.push(c);
                    }
                }
            }
        }
        // Unquoted text, or whatever follows a closing quote, up to the next delimiter or line end.
        loop {
            match self.peek() {
                None => return Ok((out, End::Input)),
                Some(c) if c == delimiter => {
                    self.bump();
                    return Ok((out, End::Delimiter));
                }
                Some('\n') => {
                    self.bump();
                    self.line += 1;
                    return Ok((out, End::Newline));
                }
                Some('\r') if self.rest().starts_with("\r\n") => {
                    self.bump();
                    self.bump();
                    self.line += 1;
                    return Ok((out, End::Newline));
                }
                Some(c) => {
                    self.bump();
                    out.push(c);
                }
            }
        }
    }
}
