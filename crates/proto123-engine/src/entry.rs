//! Entry classification (contracts/formula-grammar.md §1): turns the committed buffer
//! into the cell content it means, or a syntax error with its character position.

use proto123_formula::{Flavour, Formula};
use proto123_model::{Alignment, CellContent};
use proto123_value::{MAX_TEXT, parse_plain_number};

/// A rejected entry: the character index in the buffer and whether the quote hint applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryError {
    pub pos: usize,
    /// True when the entry did not start with `=`, `+`, or `@`, so an apostrophe would fix it.
    pub quote_hint: bool,
}

/// True when `content` is text longer than `MAX_TEXT` code points (FR-063). A formula is bounded
/// by the formula length limit, which is far below that, so only a label can exceed it.
pub fn text_too_long(content: Option<&CellContent>) -> bool {
    match content {
        Some(CellContent::Label { text, .. }) => text.chars().take(MAX_TEXT + 1).count() > MAX_TEXT,
        _ => false,
    }
}

/// Classifies a committed buffer. `Ok(None)` means erase the cell.
pub fn classify_entry(buffer: &str) -> Result<Option<CellContent>, EntryError> {
    if buffer.is_empty() {
        return Ok(None);
    }
    let trimmed = buffer.trim();
    if let Some(n) = parse_plain_number(trimmed) {
        return if n.is_finite() {
            Ok(Some(CellContent::Number(n)))
        } else {
            Err(EntryError {
                pos: 0,
                quote_hint: false,
            })
        };
    }

    let lead = buffer.trim_start();
    let lead_offset = buffer.chars().count() - lead.chars().count();
    let first = lead.chars().next();

    if let Some(prefix @ ('\'' | '"' | '^')) = first {
        let align = match prefix {
            '\'' => Alignment::Left,
            '"' => Alignment::Right,
            _ => Alignment::Center,
        };
        let text: String = lead.chars().skip(1).collect();
        return Ok(Some(CellContent::Label {
            text,
            align,
            prefix: Some(prefix),
        }));
    }

    let is_formula_start = matches!(first, Some('=' | '+' | '-' | '.' | '(' | '@'))
        || first.is_some_and(|c| c.is_ascii_digit());
    if is_formula_start {
        let quote_hint = !matches!(first, Some('=' | '+' | '@'));
        let stripped = usize::from(matches!(first, Some('=' | '+')));
        let body: String = lead.chars().skip(stripped).collect();
        return match Formula::parse(&body, Flavour::Canonical) {
            Ok(formula) => Ok(Some(CellContent::Formula(formula))),
            Err(e) => Err(EntryError {
                pos: lead_offset + stripped + e.pos,
                quote_hint,
            }),
        };
    }

    Ok(Some(CellContent::Label {
        text: buffer.to_owned(),
        align: Alignment::Left,
        prefix: None,
    }))
}
