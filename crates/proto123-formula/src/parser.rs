use crate::Flavour;
use crate::ast::{BinOp, Expr, POSTFIX_BP, PREFIX_BP, SheetRef, SheetSpan, UnOp};
use crate::lexer::{Op, Tok, Token, lex};
use proto123_coord::{RefAddr, RefSyntax};
use proto123_value::ErrorKind;

/// Longest accepted formula body, in characters.
pub const MAX_LEN: usize = 8_192;
/// Deepest accepted nesting of parentheses, calls, and prefix operators.
pub const MAX_DEPTH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseErrorKind {
    /// A token that cannot start or continue an expression here.
    Unexpected,
    UnexpectedEnd,
    UnclosedParen,
    /// A character or token that belongs to no grammar rule.
    UnknownToken,
    TooLong,
    TooDeep,
    /// A string literal over 32,767 code points (Spec 002 FR-063).
    TextTooLong,
    /// An `.xlsx` construct with no Proto123 form (contracts/formula-grammar.md §2): structured
    /// or external references, inline arrays, named expressions, whole columns or rows, or an
    /// error literal outside the five tokens. The importer keeps the stored value instead.
    Untranslatable,
}

/// A syntax error with the character index where it was detected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub pos: usize,
    pub kind: ParseErrorKind,
}

pub(crate) fn parse_body(body: &str, flavour: Flavour) -> Result<Expr, ParseError> {
    let chars: Vec<char> = body.chars().collect();
    if chars.len() > MAX_LEN {
        return Err(ParseError {
            pos: MAX_LEN,
            kind: ParseErrorKind::TooLong,
        });
    }
    let tokens = lex(&chars, flavour)?;
    let mut p = Parser {
        tokens,
        i: 0,
        depth: 0,
        end: chars.len(),
        flavour,
    };
    if p.tokens.is_empty() {
        return Err(ParseError {
            pos: 0,
            kind: ParseErrorKind::UnexpectedEnd,
        });
    }
    let expr = p.parse_bp(0)?;
    match p.peek_token() {
        None => Ok(expr),
        // A trailing reference or sheet part is a space intersection or a whole-column range
        // (`A1 B1`, `1:1`), which the `.xlsx` flavour cannot represent.
        Some(t) if flavour == Flavour::Xlsx && matches!(t.tok, Tok::Colon | Tok::Word(_)) => {
            Err(ParseError {
                pos: t.pos,
                kind: ParseErrorKind::Untranslatable,
            })
        }
        Some(t) => Err(ParseError {
            pos: t.pos,
            kind: ParseErrorKind::Unexpected,
        }),
    }
}

/// A bare sheet name (`Sheet2`, `$Março`, `_x.y`): unicode letter or `_` first, then letters,
/// digits, `_`, or `.`. A leading `$` sets the absolute flag.
fn bare_sheet(word: &str) -> Option<SheetRef> {
    let (abs, name) = match word.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, word),
    };
    let mut chars = name.chars();
    let first = chars.next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    if !chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')) {
        return None;
    }
    Some(SheetRef {
        name: name.to_owned(),
        abs,
    })
}

/// An infix or postfix operator, as the Pratt loop sees it.
enum Infix {
    Bin(BinOp),
    Percent,
}

fn infix_of(op: Op) -> Infix {
    match op {
        Op::Plus => Infix::Bin(BinOp::Add),
        Op::Minus => Infix::Bin(BinOp::Sub),
        Op::Star => Infix::Bin(BinOp::Mul),
        Op::Slash => Infix::Bin(BinOp::Div),
        Op::Caret => Infix::Bin(BinOp::Pow),
        Op::Amp => Infix::Bin(BinOp::Concat),
        Op::Eq => Infix::Bin(BinOp::Eq),
        Op::Ne => Infix::Bin(BinOp::Ne),
        Op::Lt => Infix::Bin(BinOp::Lt),
        Op::Le => Infix::Bin(BinOp::Le),
        Op::Gt => Infix::Bin(BinOp::Gt),
        Op::Ge => Infix::Bin(BinOp::Ge),
        Op::Percent => Infix::Percent,
    }
}

struct Parser {
    tokens: Vec<Token>,
    i: usize,
    depth: usize,
    end: usize,
    flavour: Flavour,
}

/// The `.xlsx` future-function prefixes that are dropped from a function name (contract §2).
const XLSX_PREFIXES: [&str; 3] = ["_xlfn.", "_xlws.", "_xludf."];

impl Parser {
    fn peek_token(&self) -> Option<&Token> {
        self.tokens.get(self.i)
    }

    fn peek(&self) -> Option<&Tok> {
        self.peek_token().map(|t| &t.tok)
    }

    fn bump(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.i).cloned();
        self.i += 1;
        t
    }

    fn error_here(&self, kind: ParseErrorKind) -> ParseError {
        let pos = self.peek_token().map_or(self.end, |t| t.pos);
        ParseError { pos, kind }
    }

    fn enter(&mut self) -> Result<(), ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error_here(ParseErrorKind::TooDeep));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Pratt loop: parses an expression whose infix operators bind at least `min_bp`.
    fn parse_bp(&mut self, min_bp: u8) -> Result<Expr, ParseError> {
        self.enter()?;
        let result = self.parse_bp_inner(min_bp);
        self.leave();
        result
    }

    fn parse_bp_inner(&mut self, min_bp: u8) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_prefix()?;
        while let Some(Tok::Op(op)) = self.peek() {
            match infix_of(*op) {
                Infix::Percent => {
                    if POSTFIX_BP < min_bp {
                        break;
                    }
                    self.bump();
                    lhs = Expr::Unary(UnOp::Percent, Box::new(lhs));
                }
                Infix::Bin(op) => {
                    let (lbp, rbp) = op.binding_power();
                    if lbp < min_bp {
                        break;
                    }
                    self.bump();
                    let rhs = self.parse_bp(rbp)?;
                    lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
                }
            }
        }
        Ok(lhs)
    }

    fn parse_prefix(&mut self) -> Result<Expr, ParseError> {
        let op = match self.peek() {
            Some(Tok::Op(Op::Minus)) => Some(UnOp::Neg),
            Some(Tok::Op(Op::Plus)) => Some(UnOp::Plus),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let operand = self.parse_bp(PREFIX_BP)?;
            return Ok(Expr::Unary(op, Box::new(operand)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        // `@` before a function name is accepted shorthand: `@SUM(...)` == `SUM(...)`.
        if matches!(self.peek(), Some(Tok::At)) {
            let at = self.bump().map_or(self.end, |t| t.pos);
            let is_call = matches!(
                self.tokens.get(self.i),
                Some(Token {
                    tok: Tok::Word(_),
                    ..
                })
            ) && matches!(
                self.tokens.get(self.i + 1),
                Some(Token {
                    tok: Tok::LParen,
                    ..
                })
            );
            if !is_call {
                return Err(ParseError {
                    pos: at,
                    kind: ParseErrorKind::Unexpected,
                });
            }
        }
        let Some(token) = self.bump() else {
            return Err(ParseError {
                pos: self.end,
                kind: ParseErrorKind::UnexpectedEnd,
            });
        };
        match token.tok {
            Tok::Number(n) => Ok(Expr::Number(n)),
            Tok::Text(s) => Ok(Expr::Text(s)),
            Tok::ErrorLit(kind) => Ok(Expr::ErrorLit(kind)),
            Tok::LParen => {
                let inner = self.parse_bp(0)?;
                self.expect_rparen()?;
                Ok(inner)
            }
            Tok::Word(word) => self.parse_word(word),
            Tok::Quoted { name, abs } => {
                // `'Jan:Mar'!B2` is a range across sheets in the `.xlsx` flavour (FR-056).
                if self.flavour == Flavour::Xlsx
                    && matches!(self.peek(), Some(Tok::Bang))
                    && let Some((first, second)) = name.split_once(':')
                    && !first.is_empty()
                    && !second.is_empty()
                    && !second.contains(':')
                {
                    self.bump();
                    let span = SheetSpan::Across(
                        SheetRef {
                            name: first.to_owned(),
                            abs,
                        },
                        SheetRef {
                            name: second.to_owned(),
                            abs: false,
                        },
                    );
                    return self.parse_sheet_target(span);
                }
                let first = SheetRef { name, abs };
                if matches!(self.peek(), Some(Tok::Bang)) || self.across_ahead() {
                    self.parse_sheet_led(first)
                } else {
                    Err(ParseError {
                        pos: token.pos,
                        kind: ParseErrorKind::Unexpected,
                    })
                }
            }
            _ => Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            }),
        }
    }

    fn expect_rparen(&mut self) -> Result<(), ParseError> {
        match self.peek() {
            Some(Tok::RParen) => {
                self.bump();
                Ok(())
            }
            None => Err(ParseError {
                pos: self.end,
                kind: ParseErrorKind::UnclosedParen,
            }),
            Some(_) => Err(self.error_here(ParseErrorKind::Unexpected)),
        }
    }

    /// True when the next tokens are `: name !`, the span form `Jan:Mar!B2`.
    fn across_ahead(&self) -> bool {
        matches!(
            self.tokens.get(self.i),
            Some(Token {
                tok: Tok::Colon,
                ..
            })
        ) && matches!(
            self.tokens.get(self.i + 1),
            Some(Token {
                tok: Tok::Word(_) | Tok::Quoted { .. },
                ..
            })
        ) && matches!(
            self.tokens.get(self.i + 2),
            Some(Token { tok: Tok::Bang, .. })
        )
    }

    /// A sheet name token: a bare word or a quoted name.
    fn sheet_name_token(&mut self) -> Result<SheetRef, ParseError> {
        let Some(token) = self.bump() else {
            return Err(ParseError {
                pos: self.end,
                kind: ParseErrorKind::UnexpectedEnd,
            });
        };
        match token.tok {
            Tok::Word(word) => bare_sheet(&word).ok_or(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            }),
            Tok::Quoted { name, abs } => Ok(SheetRef { name, abs }),
            _ => Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            }),
        }
    }

    /// Parses the sheet part after its first name: `!` for one sheet, or `:name!` for a span.
    fn parse_sheet_led(&mut self, first: SheetRef) -> Result<Expr, ParseError> {
        let span = match self.peek() {
            Some(Tok::Bang) => {
                self.bump();
                SheetSpan::One(first)
            }
            Some(Tok::Colon) => {
                self.bump();
                let second = self.sheet_name_token()?;
                match self.bump() {
                    Some(Token { tok: Tok::Bang, .. }) => SheetSpan::Across(first, second),
                    _ => return Err(self.error_here(ParseErrorKind::Unexpected)),
                }
            }
            _ => return Err(self.error_here(ParseErrorKind::Unexpected)),
        };
        self.parse_sheet_target(span)
    }

    /// The reference or range after a sheet part. A range has one sheet part, so
    /// `Sheet1!A1:Sheet2!B2` is a syntax error.
    fn parse_sheet_target(&mut self, span: SheetSpan) -> Result<Expr, ParseError> {
        let Some(token) = self.bump() else {
            return Err(ParseError {
                pos: self.end,
                kind: ParseErrorKind::UnexpectedEnd,
            });
        };
        let Tok::Word(word) = token.tok else {
            return Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            });
        };
        match RefAddr::classify(&word) {
            RefSyntax::Valid(first) => {
                if matches!(self.peek(), Some(Tok::Colon)) {
                    self.bump();
                    let Some(end_token) = self.bump() else {
                        return Err(ParseError {
                            pos: self.end,
                            kind: ParseErrorKind::UnexpectedEnd,
                        });
                    };
                    let Tok::Word(end_word) = end_token.tok else {
                        return Err(ParseError {
                            pos: end_token.pos,
                            kind: ParseErrorKind::Unexpected,
                        });
                    };
                    match RefAddr::classify(&end_word) {
                        RefSyntax::Valid(end) => Ok(Expr::Range {
                            sheet: Some(span),
                            start: first,
                            end,
                        }),
                        RefSyntax::OutOfGrid => Ok(Expr::ErrorLit(ErrorKind::Ref)),
                        RefSyntax::NotARef => Err(ParseError {
                            pos: end_token.pos,
                            kind: ParseErrorKind::Unexpected,
                        }),
                    }
                } else {
                    Ok(Expr::Ref {
                        sheet: Some(span),
                        at: first,
                    })
                }
            }
            RefSyntax::OutOfGrid => Ok(Expr::ErrorLit(ErrorKind::Ref)),
            RefSyntax::NotARef => Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            }),
        }
    }

    fn parse_word(&mut self, word: String) -> Result<Expr, ParseError> {
        if matches!(self.peek(), Some(Tok::LParen)) {
            return self.parse_call(word);
        }
        let sheet_follows = matches!(self.peek(), Some(Tok::Bang)) || self.across_ahead();
        if let Some(first) = bare_sheet(&word).filter(|_| sheet_follows) {
            return self.parse_sheet_led(first);
        }
        if word.eq_ignore_ascii_case("TRUE") {
            return Ok(Expr::Bool(true));
        }
        if word.eq_ignore_ascii_case("FALSE") {
            return Ok(Expr::Bool(false));
        }
        match RefAddr::classify(&word) {
            RefSyntax::Valid(first) => {
                if matches!(self.peek(), Some(Tok::Colon)) {
                    self.bump();
                    return self.parse_range_end(first);
                }
                Ok(Expr::Ref {
                    sheet: None,
                    at: first,
                })
            }
            RefSyntax::OutOfGrid => {
                // Out-of-grid references are `#REF!` values, not syntax errors (R8).
                if matches!(self.peek(), Some(Tok::Colon)) {
                    self.bump();
                    self.parse_range_end_lenient()?;
                }
                Ok(Expr::ErrorLit(ErrorKind::Ref))
            }
            RefSyntax::NotARef => match self.flavour {
                // A bare name (not a function call) is an unknown name: `#NAME?`.
                Flavour::Canonical => Ok(Expr::ErrorLit(ErrorKind::Name)),
                // In `.xlsx` it is a named expression, which has no Proto123 form.
                Flavour::Xlsx => Err(ParseError {
                    pos: self
                        .tokens
                        .get(self.i.saturating_sub(1))
                        .map_or(0, |t| t.pos),
                    kind: ParseErrorKind::Untranslatable,
                }),
            },
        }
    }

    fn parse_range_end(&mut self, first: RefAddr) -> Result<Expr, ParseError> {
        let Some(token) = self.bump() else {
            return Err(ParseError {
                pos: self.end,
                kind: ParseErrorKind::UnexpectedEnd,
            });
        };
        let Tok::Word(word) = token.tok else {
            return Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            });
        };
        match RefAddr::classify(&word) {
            RefSyntax::Valid(second) => Ok(Expr::Range {
                sheet: None,
                start: first,
                end: second,
            }),
            RefSyntax::OutOfGrid => Ok(Expr::ErrorLit(ErrorKind::Ref)),
            RefSyntax::NotARef => Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            }),
        }
    }

    fn parse_range_end_lenient(&mut self) -> Result<(), ParseError> {
        let Some(token) = self.bump() else {
            return Err(ParseError {
                pos: self.end,
                kind: ParseErrorKind::UnexpectedEnd,
            });
        };
        match token.tok {
            Tok::Word(word) if !matches!(RefAddr::classify(&word), RefSyntax::NotARef) => Ok(()),
            _ => Err(ParseError {
                pos: token.pos,
                kind: ParseErrorKind::Unexpected,
            }),
        }
    }

    fn parse_call(&mut self, word: String) -> Result<Expr, ParseError> {
        let word = match self.flavour {
            Flavour::Canonical => word,
            Flavour::Xlsx => XLSX_PREFIXES
                .iter()
                .find_map(|prefix| word.strip_prefix(prefix).map(str::to_owned))
                .unwrap_or(word),
        };
        // Consume '('.
        self.bump();
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Tok::RParen)) {
            self.bump();
            return Ok(Expr::Call {
                name: word.to_ascii_uppercase(),
                args,
            });
        }
        loop {
            args.push(self.parse_bp(0)?);
            match self.peek() {
                Some(Tok::Sep) => {
                    self.bump();
                }
                Some(Tok::RParen) => {
                    self.bump();
                    break;
                }
                None => {
                    return Err(ParseError {
                        pos: self.end,
                        kind: ParseErrorKind::UnclosedParen,
                    });
                }
                Some(_) => return Err(self.error_here(ParseErrorKind::Unexpected)),
            }
        }
        Ok(Expr::Call {
            name: word.to_ascii_uppercase(),
            args,
        })
    }
}
