use crate::Flavour;
use crate::parser::{ParseError, ParseErrorKind};
use proto123_value::{ErrorKind, MAX_TEXT};

/// Arithmetic, concatenation, comparison, and postfix percent operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Amp,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Percent,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Number(f64),
    /// A string literal, with `""` already undone.
    Text(String),
    /// An identifier, reference, or unquoted sheet name (`SUM`, `A1`, `$B$2`, `Março`).
    Word(String),
    /// A quoted sheet name `'Costs 2026'`, with `''` already undone; `abs` for `$'…'`.
    Quoted {
        name: String,
        abs: bool,
    },
    ErrorLit(ErrorKind),
    Op(Op),
    LParen,
    RParen,
    /// `,` or `;`
    Sep,
    Colon,
    /// `!` after a sheet name.
    Bang,
    At,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Token {
    pub tok: Tok,
    /// Character index in the source.
    pub pos: usize,
}

const ERROR_LITERALS: [(&str, ErrorKind); 5] = [
    ("#REF!", ErrorKind::Ref),
    ("#DIV/0!", ErrorKind::Div0),
    ("#NAME?", ErrorKind::Name),
    ("#VALUE!", ErrorKind::Value),
    ("#CIRC!", ErrorKind::Circ),
];

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '$' || c == '_'
}

fn is_word_part(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '$' | '_' | '.')
}

fn err(pos: usize, kind: ParseErrorKind) -> ParseError {
    ParseError { pos, kind }
}

/// Reads a `'…'` name starting at `open` (the index of the opening quote). Returns the
/// unescaped name and the index just past the closing quote.
fn read_quoted(src: &[char], open: usize) -> Result<(String, usize), ParseError> {
    let mut name = String::new();
    let mut i = open + 1;
    loop {
        match src.get(i) {
            None => return Err(err(open, ParseErrorKind::UnknownToken)),
            Some('\'') if src.get(i + 1) == Some(&'\'') => {
                name.push('\'');
                i += 2;
            }
            Some('\'') => return Ok((name, i + 1)),
            Some(&c) => {
                name.push(c);
                i += 1;
            }
        }
    }
}

/// Reads a `"…"` literal starting at `open`, enforcing the Spec 002 text limit.
fn read_text(src: &[char], open: usize) -> Result<(String, usize), ParseError> {
    let mut text = String::new();
    let mut count = 0usize;
    let mut i = open + 1;
    loop {
        match src.get(i) {
            None => return Err(err(open, ParseErrorKind::UnknownToken)),
            Some('"') if src.get(i + 1) == Some(&'"') => {
                text.push('"');
                count += 1;
                i += 2;
            }
            Some('"') => {
                if count > MAX_TEXT {
                    return Err(err(open, ParseErrorKind::TextTooLong));
                }
                return Ok((text, i + 1));
            }
            Some(&c) => {
                text.push(c);
                count += 1;
                i += 1;
            }
        }
        if count > MAX_TEXT {
            return Err(err(open, ParseErrorKind::TextTooLong));
        }
    }
}

fn starts_with_at(src: &[char], at: usize, text: &str) -> bool {
    text.chars()
        .enumerate()
        .all(|(k, c)| src.get(at + k) == Some(&c))
}

/// The error for a character with no token. In the `.xlsx` flavour it is an untranslatable
/// construct (`[`, `{`, an unknown error literal), not a typing mistake.
fn unknown(flavour: Flavour, pos: usize) -> ParseError {
    match flavour {
        Flavour::Canonical => err(pos, ParseErrorKind::UnknownToken),
        Flavour::Xlsx => err(pos, ParseErrorKind::Untranslatable),
    }
}

pub(crate) fn lex(src: &[char], flavour: Flavour) -> Result<Vec<Token>, ParseError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let c = src.get(i).copied().unwrap_or('\0');
        let pos = i;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let tok = match c {
            '+' => {
                i += 1;
                Tok::Op(Op::Plus)
            }
            '-' => {
                i += 1;
                Tok::Op(Op::Minus)
            }
            '*' => {
                i += 1;
                Tok::Op(Op::Star)
            }
            '/' => {
                i += 1;
                Tok::Op(Op::Slash)
            }
            '^' => {
                i += 1;
                Tok::Op(Op::Caret)
            }
            '&' => {
                i += 1;
                Tok::Op(Op::Amp)
            }
            '%' => {
                i += 1;
                Tok::Op(Op::Percent)
            }
            '=' => {
                i += 1;
                Tok::Op(Op::Eq)
            }
            '<' => match src.get(i + 1) {
                Some('=') => {
                    i += 2;
                    Tok::Op(Op::Le)
                }
                Some('>') => {
                    i += 2;
                    Tok::Op(Op::Ne)
                }
                _ => {
                    i += 1;
                    Tok::Op(Op::Lt)
                }
            },
            '>' => match src.get(i + 1) {
                Some('=') => {
                    i += 2;
                    Tok::Op(Op::Ge)
                }
                _ => {
                    i += 1;
                    Tok::Op(Op::Gt)
                }
            },
            '(' => {
                i += 1;
                Tok::LParen
            }
            ')' => {
                i += 1;
                Tok::RParen
            }
            ',' | ';' => {
                i += 1;
                Tok::Sep
            }
            ':' => {
                i += 1;
                Tok::Colon
            }
            '!' => {
                i += 1;
                Tok::Bang
            }
            '@' => {
                i += 1;
                Tok::At
            }
            '"' => {
                let (text, next) = read_text(src, i)?;
                i = next;
                Tok::Text(text)
            }
            '\'' => {
                let (name, next) = read_quoted(src, i)?;
                i = next;
                Tok::Quoted { name, abs: false }
            }
            '$' if src.get(i + 1) == Some(&'\'') => {
                let (name, next) = read_quoted(src, i + 1)?;
                i = next;
                Tok::Quoted { name, abs: true }
            }
            '#' => {
                let hit = ERROR_LITERALS
                    .iter()
                    .find(|(text, _)| starts_with_at(src, i, text));
                match hit {
                    Some((text, kind)) => {
                        i += text.chars().count();
                        Tok::ErrorLit(*kind)
                    }
                    None => return Err(unknown(flavour, pos)),
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                while src.get(i).is_some_and(char::is_ascii_digit) {
                    i += 1;
                }
                if src.get(i) == Some(&'.') {
                    i += 1;
                    while src.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                }
                if matches!(src.get(i), Some('e' | 'E')) {
                    let mut j = i + 1;
                    if matches!(src.get(j), Some('+' | '-')) {
                        j += 1;
                    }
                    if src.get(j).is_some_and(char::is_ascii_digit) {
                        while src.get(j).is_some_and(char::is_ascii_digit) {
                            j += 1;
                        }
                        i = j;
                    }
                }
                let text: String = src.get(start..i).unwrap_or(&[]).iter().collect();
                match text.parse::<f64>() {
                    Ok(n) => Tok::Number(n),
                    Err(_) => return Err(err(pos, ParseErrorKind::UnknownToken)),
                }
            }
            c if is_word_start(c) => {
                let start = i;
                while src.get(i).is_some_and(|&ch| is_word_part(ch)) {
                    i += 1;
                }
                Tok::Word(src.get(start..i).unwrap_or(&[]).iter().collect())
            }
            _ => return Err(unknown(flavour, pos)),
        };
        out.push(Token { tok, pos });
    }
    Ok(out)
}
