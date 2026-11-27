//! OpenFormula mapping (contracts/formula-grammar.md §4). A body is translated to canonical
//! text, and the canonical parser builds the AST, so both grammars share one parser and one
//! set of precedence rules. Constructs the language has no AST form for are `Unsupported`.

use crate::ast::{Expr, same_name};
use crate::print::{canonical_sheet, print_of as print_body};
use crate::{Flavour, Formula};
use proto123_coord::{RefAddr, RefSyntax};

/// Why an OpenFormula body was not read into the language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfError {
    /// A valid OpenFormula construct with no AST form here.
    Unsupported(Construct),
    /// Malformed text.
    Syntax,
}

/// The unsupported constructs, named after the contract's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construct {
    /// `~`, the union operator.
    Union,
    /// `!`, the intersection operator.
    Intersection,
    /// `{…}`, an inline array.
    InlineArray,
    /// A whole column or row, such as `[.A:.A]` or `[.1:.1]`.
    WholeAxis,
    /// A bare name that is not a function call.
    NamedExpression,
    /// A reference into another document, such as `['file:x.ods'#$Sheet1.A1]`.
    ExternalDocument,
    /// Any other token the language has no form for, such as `#N/A`.
    Other,
}

const ERROR_TOKENS: [&str; 5] = ["#REF!", "#DIV/0!", "#NAME?", "#VALUE!", "#CIRC!"];

/// Reads an OpenFormula body (the text after `of:=`).
pub fn parse_of(body: &str) -> Result<Expr, OfError> {
    let canonical = translate(body)?;
    Formula::parse(&canonical, Flavour::Canonical)
        .map(|f| f.expr)
        .map_err(|_| OfError::Syntax)
}

/// Writes an expression as an OpenFormula body (without `of:=`).
pub fn print_of(expr: &Expr) -> String {
    print_body(expr)
}

/// Translates an OpenFormula body to canonical formula text.
fn translate(body: &str) -> Result<String, OfError> {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        match c {
            c if c.is_whitespace() => {
                out.push(c);
                i += 1;
            }
            '"' => {
                let end = string_end(&chars, i)?;
                out.extend(chars.get(i..end).unwrap_or(&[]));
                i = end;
            }
            '\'' => {
                // A quoted name outside brackets is only meaningful before `#` (another document).
                let end = quoted_end(&chars, i)?;
                if chars.get(end) == Some(&'#') {
                    return Err(OfError::Unsupported(Construct::ExternalDocument));
                }
                return Err(OfError::Syntax);
            }
            '[' => {
                let end = bracket_end(&chars, i)?;
                let inner: String = chars.get(i + 1..end).unwrap_or(&[]).iter().collect();
                out.push_str(&translate_ref(&inner)?);
                i = end + 1;
            }
            '~' => return Err(OfError::Unsupported(Construct::Union)),
            '!' => return Err(OfError::Unsupported(Construct::Intersection)),
            '{' | '}' => return Err(OfError::Unsupported(Construct::InlineArray)),
            '#' => {
                let rest: String = chars.get(i..).unwrap_or(&[]).iter().collect();
                match ERROR_TOKENS.iter().find(|t| rest.starts_with(*t)) {
                    Some(token) => {
                        out.push_str(token);
                        i += token.chars().count();
                    }
                    None => return Err(OfError::Unsupported(Construct::Other)),
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                // Numbers pass through; the canonical parser checks the exact syntax.
                let start = i;
                i = skip_while(&chars, i, |c| c.is_ascii_digit() || c == '.');
                if matches!(chars.get(i), Some('e' | 'E')) {
                    i += 1;
                    if matches!(chars.get(i), Some('+' | '-')) {
                        i += 1;
                    }
                    i = skip_while(&chars, i, |c| c.is_ascii_digit());
                }
                out.extend(chars.get(start..i).unwrap_or(&[]));
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                i = skip_while(&chars, i, |c| c.is_alphanumeric() || matches!(c, '_' | '.'));
                let word: String = chars.get(start..i).unwrap_or(&[]).iter().collect();
                let is_bool =
                    word.eq_ignore_ascii_case("TRUE") || word.eq_ignore_ascii_case("FALSE");
                let j = skip_while(&chars, i, char::is_whitespace);
                if chars.get(j) == Some(&'(') {
                    // `TRUE()` and `FALSE()` read as the constants (contract §4).
                    let k = skip_while(&chars, j + 1, char::is_whitespace);
                    if is_bool && chars.get(k) == Some(&')') {
                        out.push_str(&word.to_ascii_uppercase());
                        i = k + 1;
                    } else {
                        out.push_str(&word);
                    }
                } else if is_bool {
                    out.push_str(&word.to_ascii_uppercase());
                } else {
                    // A bare name is a named expression in OpenFormula (not a reference).
                    return Err(OfError::Unsupported(Construct::NamedExpression));
                }
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '%' | '=' | '<' | '>' | '(' | ')' | ';' => {
                out.push(c);
                i += 1;
            }
            _ => return Err(OfError::Syntax),
        }
    }
    Ok(out)
}

/// First index at or after `from` whose character fails `keep`.
fn skip_while(chars: &[char], from: usize, keep: impl Fn(char) -> bool) -> usize {
    let mut i = from;
    while chars.get(i).is_some_and(|&c| keep(c)) {
        i += 1;
    }
    i
}

/// Index just past the closing `"` of the string literal starting at `open`.
fn string_end(chars: &[char], open: usize) -> Result<usize, OfError> {
    closing_quote(chars, open, '"')
}

/// Shared scan for `"…"` and `'…'`: a doubled quote is an escaped quote.
fn closing_quote(chars: &[char], open: usize, quote: char) -> Result<usize, OfError> {
    let mut i = open + 1;
    while let Some(&c) = chars.get(i) {
        if c == quote {
            if chars.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return Ok(i + 1);
        }
        i += 1;
    }
    Err(OfError::Syntax)
}

/// Index just past the closing `'` of the quoted name starting at `open`.
fn quoted_end(chars: &[char], open: usize) -> Result<usize, OfError> {
    closing_quote(chars, open, '\'')
}

/// Index of the `]` that closes the bracket opened at `open`, skipping quoted names.
fn bracket_end(chars: &[char], open: usize) -> Result<usize, OfError> {
    let mut i = open + 1;
    while let Some(&c) = chars.get(i) {
        match c {
            '\'' => i = quoted_end(chars, i)?,
            ']' => return Ok(i),
            _ => i += 1,
        }
    }
    Err(OfError::Syntax)
}

/// Splits on `:` outside quoted names.
fn split_ends(inner: &str) -> Result<Vec<String>, OfError> {
    let chars: Vec<char> = inner.chars().collect();
    let mut parts = vec![String::new()];
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if let Some(current) = parts.last_mut() {
            match c {
                '\'' => {
                    let end = quoted_end(&chars, i)?;
                    current.extend(chars.get(i..end).unwrap_or(&[]));
                    i = end;
                    continue;
                }
                ':' => parts.push(String::new()),
                c => current.push(c),
            }
        }
        i += 1;
    }
    Ok(parts)
}

/// One end of an OpenFormula reference: an optional sheet and a cell.
struct End {
    /// `(name, abs)` when the end names a sheet.
    sheet: Option<(String, bool)>,
    /// The cell as written, without the leading `.`.
    cell: String,
}

fn parse_end(part: &str) -> Result<End, OfError> {
    let dot = part.rfind('.').ok_or(OfError::Syntax)?;
    let sheet_text = &part[..dot];
    let cell = part[dot + 1..].to_owned();
    match RefAddr::classify(&cell) {
        RefSyntax::Valid(_) | RefSyntax::OutOfGrid => {}
        RefSyntax::NotARef => {
            let whole_axis = !cell.is_empty()
                && (cell.chars().all(char::is_alphabetic)
                    || cell.chars().all(|c| c.is_ascii_digit()));
            return Err(if whole_axis {
                OfError::Unsupported(Construct::WholeAxis)
            } else {
                OfError::Syntax
            });
        }
    }
    let sheet = if sheet_text.is_empty() {
        None
    } else {
        let (abs, rest) = match sheet_text.strip_prefix('$') {
            Some(rest) => (true, rest),
            None => (false, sheet_text),
        };
        let name = if let Some(inner) = rest.strip_prefix('\'') {
            let body = inner.strip_suffix('\'').ok_or(OfError::Syntax)?;
            body.replace("''", "'")
        } else {
            rest.to_owned()
        };
        if name.is_empty() {
            return Err(OfError::Syntax);
        }
        Some((name, abs))
    };
    Ok(End { sheet, cell })
}

/// Canonical text for one bracketed reference, or `#REF!` for the error forms.
fn translate_ref(inner: &str) -> Result<String, OfError> {
    if inner == "#REF!" || inner == ".#REF!" {
        return Ok("#REF!".to_owned());
    }
    if inner.contains('#') {
        // Anything else with `#` names another document (`'file:…'#…`).
        return Err(OfError::Unsupported(Construct::ExternalDocument));
    }
    let parts = split_ends(inner)?;
    let ends: Vec<End> = parts
        .iter()
        .map(|p| parse_end(p))
        .collect::<Result<_, _>>()?;
    match ends.as_slice() {
        [single] => Ok(match &single.sheet {
            None => single.cell.clone(),
            Some((name, abs)) => format!("{}!{}", canonical_sheet(name, *abs), single.cell),
        }),
        [start, end] => Ok(translate_range(start, end)?),
        _ => Err(OfError::Syntax),
    }
}

/// A range or a span across sheets. The end without a sheet uses the start's sheet
/// (contract §4). Two sheets with one cell read as a single reference across sheets, which
/// is how the table prints `Ref { Across(Jan, Mar), B2 }`.
fn translate_range(start: &End, end: &End) -> Result<String, OfError> {
    let end_sheet = match (&start.sheet, &end.sheet) {
        (None, None) => None,
        (None, Some(_)) => return Err(OfError::Syntax),
        (Some(s), None) => Some(s.clone()),
        (Some(_), Some(e)) => Some(e.clone()),
    };
    match (&start.sheet, end_sheet) {
        (None, _) => Ok(format!("{}:{}", start.cell, end.cell)),
        (Some((sn, sa)), Some((en, _))) if same_name(sn, &en) => Ok(format!(
            "{}!{}:{}",
            canonical_sheet(sn, *sa),
            start.cell,
            end.cell
        )),
        (Some((sn, sa)), Some((en, ea))) => {
            let span = format!("{}:{}", canonical_sheet(sn, *sa), canonical_sheet(&en, ea));
            if start.cell == end.cell {
                Ok(format!("{span}!{}", start.cell))
            } else {
                Ok(format!("{span}!{}:{}", start.cell, end.cell))
            }
        }
        (Some((sn, sa)), None) => Ok(format!(
            "{}!{}:{}",
            canonical_sheet(sn, *sa),
            start.cell,
            end.cell
        )),
    }
}
