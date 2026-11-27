use crate::ast::{Expr, SheetRef, SheetSpan, same_name};
use proto123_coord::{CellRange, RefAddr};
use proto123_value::ErrorKind;

/// How a single cell reference is rewritten during a range move or custom remap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefRemap {
    Keep,
    To(RefAddr),
    Invalid,
}

/// Where a formula sits during a Range Move (FR-005). A reference without a sheet part is
/// redirected only when its host is the moved sheet; a reference naming the moved sheet is
/// redirected from any host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveHost<'a> {
    pub host_is_moved_sheet: bool,
    pub moved_sheet: &'a str,
}

impl Expr {
    /// Shifts every relative reference by `(dc, dr)` (used by Range Copy).
    /// Absolute `$` parts stay fixed; any reference shifted off the grid becomes `#REF!`.
    pub fn shifted(&self, dc: i64, dr: i64) -> Self {
        match self {
            Self::Number(_) | Self::Text(_) | Self::Bool(_) | Self::ErrorLit(_) => self.clone(),
            Self::Ref { sheet, at } => match at.shifted(dc, dr) {
                Some(at) => Self::Ref {
                    sheet: sheet.clone(),
                    at,
                },
                None => Self::ErrorLit(ErrorKind::Ref),
            },
            Self::Range { sheet, start, end } => {
                match (start.shifted(dc, dr), end.shifted(dc, dr)) {
                    (Some(start), Some(end)) => Self::Range {
                        sheet: sheet.clone(),
                        start,
                        end,
                    },
                    _ => Self::ErrorLit(ErrorKind::Ref),
                }
            }
            Self::Unary(op, inner) => Self::Unary(*op, Box::new(inner.shifted(dc, dr))),
            Self::Binary(op, lhs, rhs) => Self::Binary(
                *op,
                Box::new(lhs.shifted(dc, dr)),
                Box::new(rhs.shifted(dc, dr)),
            ),
            Self::Call { name, args } => Self::Call {
                name: name.clone(),
                args: args.iter().map(|a| a.shifted(dc, dr)).collect(),
            },
        }
    }

    /// Rewrites every reference using `f`. `Invalid` turns the reference or range into `#REF!`.
    pub fn remap(&self, f: &dyn Fn(RefAddr) -> RefRemap) -> Self {
        match self {
            Self::Number(_) | Self::Text(_) | Self::Bool(_) | Self::ErrorLit(_) => self.clone(),
            Self::Ref { sheet, at } => match f(*at) {
                RefRemap::Keep => self.clone(),
                RefRemap::To(n) => Self::Ref {
                    sheet: sheet.clone(),
                    at: n,
                },
                RefRemap::Invalid => Self::ErrorLit(ErrorKind::Ref),
            },
            Self::Range { sheet, start, end } => {
                let ra = match f(*start) {
                    RefRemap::Keep => Some(*start),
                    RefRemap::To(n) => Some(n),
                    RefRemap::Invalid => None,
                };
                let rb = match f(*end) {
                    RefRemap::Keep => Some(*end),
                    RefRemap::To(n) => Some(n),
                    RefRemap::Invalid => None,
                };
                match (ra, rb) {
                    (Some(start), Some(end)) => Self::Range {
                        sheet: sheet.clone(),
                        start,
                        end,
                    },
                    _ => Self::ErrorLit(ErrorKind::Ref),
                }
            }
            Self::Unary(op, inner) => Self::Unary(*op, Box::new(inner.remap(f))),
            Self::Binary(op, lhs, rhs) => {
                Self::Binary(*op, Box::new(lhs.remap(f)), Box::new(rhs.remap(f)))
            }
            Self::Call { name, args } => Self::Call {
                name: name.clone(),
                args: args.iter().map(|a| a.remap(f)).collect(),
            },
        }
    }

    /// Rewrites references for a Range Move from `src` by `(dc, dr)` overwriting `dest` (FR-020).
    /// - Single refs inside `src` follow by `(dc, dr)` regardless of `$` flags.
    /// - Single refs to `dest` outside `src` (overwritten cells) become `#REF!`.
    /// - Range refs follow only when the entire range lies inside `src`; otherwise unchanged.
    ///
    /// References that do not reach the moved sheet (see [`MoveHost`]) are unchanged.
    pub fn remap_move(
        &self,
        src: CellRange,
        dc: i64,
        dr: i64,
        dest: CellRange,
        host: MoveHost,
    ) -> Self {
        match self {
            Self::Number(_) | Self::Text(_) | Self::Bool(_) | Self::ErrorLit(_) => self.clone(),
            Self::Ref { sheet, at } => {
                if !targets_moved(sheet.as_ref(), host) {
                    self.clone()
                } else if src.contains(at.addr) {
                    at.addr
                        .offset(dc, dr)
                        .map_or(Self::ErrorLit(ErrorKind::Ref), |addr| Self::Ref {
                            sheet: sheet.clone(),
                            at: RefAddr { addr, ..*at },
                        })
                } else if dest.contains(at.addr) {
                    Self::ErrorLit(ErrorKind::Ref)
                } else {
                    self.clone()
                }
            }
            Self::Range { sheet, start, end } => {
                if !targets_moved(sheet.as_ref(), host) {
                    return self.clone();
                }
                let rng = CellRange::new(start.addr, end.addr);
                if src.contains(rng.start()) && src.contains(rng.end()) {
                    match (start.addr.offset(dc, dr), end.addr.offset(dc, dr)) {
                        (Some(na), Some(nb)) => Self::Range {
                            sheet: sheet.clone(),
                            start: RefAddr { addr: na, ..*start },
                            end: RefAddr { addr: nb, ..*end },
                        },
                        _ => Self::ErrorLit(ErrorKind::Ref),
                    }
                } else {
                    self.clone()
                }
            }
            Self::Unary(op, inner) => {
                Self::Unary(*op, Box::new(inner.remap_move(src, dc, dr, dest, host)))
            }
            Self::Binary(op, lhs, rhs) => Self::Binary(
                *op,
                Box::new(lhs.remap_move(src, dc, dr, dest, host)),
                Box::new(rhs.remap_move(src, dc, dr, dest, host)),
            ),
            Self::Call { name, args } => Self::Call {
                name: name.clone(),
                args: args
                    .iter()
                    .map(|a| a.remap_move(src, dc, dr, dest, host))
                    .collect(),
            },
        }
    }

    /// Renames every sheet reference named `old` (ignoring case) to `new`, keeping `$`
    /// flags. Returns `None` when nothing names `old` (FR-011, contract §5).
    pub fn rename_sheet(&self, old: &str, new: &str) -> Option<Self> {
        let mut changed = false;
        let out = self.renamed(old, new, &mut changed);
        changed.then_some(out)
    }

    /// Every across-sheet span (`First:Last!`) replaced by the pair `f` returns for its ends.
    pub(crate) fn mapped_across(
        &self,
        f: &dyn Fn(&SheetRef, &SheetRef) -> (SheetRef, SheetRef),
    ) -> Self {
        let span = |sheet: &Option<SheetSpan>| sheet.as_ref().map(|s| mapped_span(s, f));
        match self {
            Self::Number(_) | Self::Text(_) | Self::Bool(_) | Self::ErrorLit(_) => self.clone(),
            Self::Ref { sheet, at } => Self::Ref {
                sheet: span(sheet),
                at: *at,
            },
            Self::Range { sheet, start, end } => Self::Range {
                sheet: span(sheet),
                start: *start,
                end: *end,
            },
            Self::Unary(op, inner) => Self::Unary(*op, Box::new(inner.mapped_across(f))),
            Self::Binary(op, lhs, rhs) => Self::Binary(
                *op,
                Box::new(lhs.mapped_across(f)),
                Box::new(rhs.mapped_across(f)),
            ),
            Self::Call { name, args } => Self::Call {
                name: name.clone(),
                args: args.iter().map(|a| a.mapped_across(f)).collect(),
            },
        }
    }

    fn renamed(&self, old: &str, new: &str, changed: &mut bool) -> Self {
        match self {
            Self::Number(_) | Self::Text(_) | Self::Bool(_) | Self::ErrorLit(_) => self.clone(),
            Self::Ref { sheet, at } => Self::Ref {
                sheet: sheet.as_ref().map(|s| renamed_span(s, old, new, changed)),
                at: *at,
            },
            Self::Range { sheet, start, end } => Self::Range {
                sheet: sheet.as_ref().map(|s| renamed_span(s, old, new, changed)),
                start: *start,
                end: *end,
            },
            Self::Unary(op, inner) => Self::Unary(*op, Box::new(inner.renamed(old, new, changed))),
            Self::Binary(op, lhs, rhs) => Self::Binary(
                *op,
                Box::new(lhs.renamed(old, new, changed)),
                Box::new(rhs.renamed(old, new, changed)),
            ),
            Self::Call { name, args } => Self::Call {
                name: name.clone(),
                args: args.iter().map(|a| a.renamed(old, new, changed)).collect(),
            },
        }
    }
}

/// True when a reference's sheet part reaches the moved sheet (see [`MoveHost`]).
fn targets_moved(sheet: Option<&SheetSpan>, host: MoveHost) -> bool {
    match sheet {
        None => host.host_is_moved_sheet,
        Some(SheetSpan::One(s)) => same_name(&s.name, host.moved_sheet),
        Some(SheetSpan::Across(a, b)) => {
            same_name(&a.name, host.moved_sheet) || same_name(&b.name, host.moved_sheet)
        }
    }
}

fn mapped_span(
    span: &SheetSpan,
    f: &dyn Fn(&SheetRef, &SheetRef) -> (SheetRef, SheetRef),
) -> SheetSpan {
    match span {
        SheetSpan::One(_) => span.clone(),
        SheetSpan::Across(a, b) => {
            let (first, last) = f(a, b);
            SheetSpan::Across(first, last)
        }
    }
}

fn renamed_span(span: &SheetSpan, old: &str, new: &str, changed: &mut bool) -> SheetSpan {
    match span {
        SheetSpan::One(s) => SheetSpan::One(renamed_sheet(s, old, new, changed)),
        SheetSpan::Across(a, b) => SheetSpan::Across(
            renamed_sheet(a, old, new, changed),
            renamed_sheet(b, old, new, changed),
        ),
    }
}

fn renamed_sheet(sheet: &SheetRef, old: &str, new: &str, changed: &mut bool) -> SheetRef {
    if same_name(&sheet.name, old) {
        *changed = true;
        SheetRef {
            name: new.to_owned(),
            abs: sheet.abs,
        }
    } else {
        sheet.clone()
    }
}
