//! Number-format classification and date systems (contracts/xlsx-import.md §3; research R14).
//! Dates and times go through `proto123_value`'s `chrono` helpers, never through hand-written
//! calendar arithmetic.

use chrono::NaiveDate;
use proto123_value::{date_to_serial, serial_to_date};

/// What a stored number means under its cell's number format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// A number shown as written. `reported` when the format is not `General`, so the load
    /// report can say number formats were left out.
    Plain {
        reported: bool,
    },
    Percent,
    Date,
    DateTime,
    Time,
}

/// The class of a built-in format id (ECMA-376 Part 1, §18.8.30).
pub(crate) fn builtin(id: u32) -> Class {
    match id {
        0 | 1 => Class::Plain { reported: false },
        9 | 10 => Class::Percent,
        14..=17 | 27..=36 | 50..=58 => Class::Date,
        22 => Class::DateTime,
        18..=21 | 45..=47 => Class::Time,
        _ => Class::Plain { reported: true },
    }
}

/// The class of a custom format code, from its first section (contract §3).
pub(crate) fn custom(code: &str) -> Class {
    if code.eq_ignore_ascii_case("General") {
        return Class::Plain { reported: false };
    }
    let scan = scan(first_section(code));
    let date = scan
        .iter()
        .any(|t| matches!(t, Token::Year | Token::Day | Token::Month));
    let time = scan
        .iter()
        .any(|t| matches!(t, Token::Hour | Token::Minute | Token::Second));
    let hour_or_second = scan
        .iter()
        .any(|t| matches!(t, Token::Hour | Token::Second));
    match (date, time) {
        (true, _) if hour_or_second => Class::DateTime,
        (true, _) => Class::Date,
        (false, true) => Class::Time,
        (false, false) if scan.contains(&Token::Percent) => Class::Percent,
        (false, false) => Class::Plain { reported: true },
    }
}

/// The internal serial (days since `1899-12-30`) of a stored `serial`. `None` for the 1900
/// system's phantom day `60`, which has no date, so the value stays a plain number (R14).
pub(crate) fn internal_serial(serial: f64, date1904: bool) -> Option<f64> {
    if date1904 {
        let offset = date_to_serial(NaiveDate::from_ymd_opt(1904, 1, 1)?)?;
        return Some(serial + offset);
    }
    if (1.0..60.0).contains(&serial) {
        Some(serial + 1.0)
    } else if serial == 60.0 {
        None
    } else {
        Some(serial)
    }
}

/// Whether an internal serial is inside the calendar range `chrono` can show.
pub(crate) fn in_calendar(internal: f64) -> bool {
    serial_to_date(internal).is_some()
}

/// The first section of a format code: text before the first `;` outside quotes and brackets.
fn first_section(code: &str) -> &str {
    let mut quoted = false;
    let mut bracket = false;
    let mut escaped = false;
    for (i, c) in code.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted {
            quoted = c != '"';
        } else if bracket {
            bracket = c != ']';
        } else {
            match c {
                '\\' => escaped = true,
                '"' => quoted = true,
                '[' => bracket = true,
                ';' => return code.get(..i).unwrap_or(code),
                _ => {}
            }
        }
    }
    code
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Year,
    Day,
    /// `m` as a month: a date part.
    Month,
    /// `m` as a minute: after an hour or before a second.
    Minute,
    Hour,
    Second,
    Percent,
}

/// The date and time letters of a format section, outside quotes, escapes, and colour or
/// condition brackets. Elapsed-time brackets (`[h]`, `[mm]`, `[ss]`) count as time parts.
/// A run of `m` is one token, resolved as a minute or a month from its neighbours.
fn scan(section: &str) -> Vec<Token> {
    let chars: Vec<char> = section.chars().collect();
    let mut raw: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut quoted = false;
    let mut previous_m = false;
    while let Some(&c) = chars.get(i) {
        if quoted {
            quoted = c != '"';
            i += 1;
            continue;
        }
        let is_m = c.eq_ignore_ascii_case(&'m');
        if is_m && previous_m {
            i += 1;
            continue;
        }
        previous_m = is_m;
        match c {
            '"' => {
                quoted = true;
                i += 1;
            }
            '\\' => i += 2,
            '[' => {
                let end = chars
                    .get(i..)
                    .and_then(|rest| rest.iter().position(|&x| x == ']'))
                    .map_or(chars.len(), |p| i + p);
                let body = chars.get(i + 1..end).unwrap_or_default();
                match body.first().map(char::to_ascii_lowercase) {
                    Some('h') => raw.push(Token::Hour),
                    Some('m') => raw.push(Token::Minute),
                    Some('s') => raw.push(Token::Second),
                    _ => {}
                }
                i = end + 1;
            }
            '%' => {
                raw.push(Token::Percent);
                i += 1;
            }
            _ => {
                let meridiem = meridiem_len(&chars, i);
                if meridiem > 0 {
                    i += meridiem;
                    previous_m = false;
                    continue;
                }
                match c.to_ascii_lowercase() {
                    'y' => raw.push(Token::Year),
                    'd' => raw.push(Token::Day),
                    'h' => raw.push(Token::Hour),
                    's' => raw.push(Token::Second),
                    'm' => raw.push(Token::Minute),
                    _ => {}
                }
                i += 1;
            }
        }
    }
    resolve_months(raw)
}

/// Length of an `AM/PM` or `A/P` marker starting at `at`: its letters are not date parts. Zero
/// when no marker starts there.
fn meridiem_len(chars: &[char], at: usize) -> usize {
    let rest: String = chars
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take(5)
        .collect::<String>()
        .to_ascii_lowercase();
    if rest.starts_with("am/pm") {
        5
    } else if rest.starts_with("a/p") {
        3
    } else {
        0
    }
}

/// `m` runs that follow an hour or come before a second are minutes; the rest are months.
fn resolve_months(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = tokens.clone();
    for (i, token) in tokens.iter().enumerate() {
        if *token != Token::Minute {
            continue;
        }
        let prev = tokens
            .get(..i)
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|t| **t != Token::Minute);
        let next = tokens.get(i + 1..).unwrap_or_default().first();
        let minute = matches!(prev, Some(Token::Hour)) || matches!(next, Some(Token::Second));
        if let Some(slot) = out.get_mut(i)
            && !minute
        {
            *slot = Token::Month;
        }
    }
    out
}
