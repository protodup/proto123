use crate::delta::{SheetChange, Step};
use proto123_calc::{CalcBook, CellKey};
use proto123_coord::{CellAddr, CellRange, MAX_COL, MAX_ROW, SheetId};
use proto123_formula::MoveHost;
use proto123_model::CellContent;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Pure atomic spreadsheet mutations. Each variant plans a reversible [`Step`] for one sheet
/// against a read-only [`CalcBook`] without mutating it (research R10).
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    SetCell {
        addr: CellAddr,
        content: Option<CellContent>,
    },
    Erase {
        range: CellRange,
    },
    Copy {
        src: CellRange,
        dest: CellRange,
    },
    Move {
        src: CellRange,
        dest: CellRange,
    },
}

/// Planned cell contents keyed by sheet and cell; `None` erases.
type Planned = BTreeMap<CellKey, Option<CellContent>>;

impl Op {
    /// The step that applies this op to `sheet`. Empty when the op changes nothing or `sheet`
    /// does not exist.
    pub fn plan(&self, calc: &CalcBook, sheet: SheetId) -> Step {
        match self {
            Self::SetCell { addr, content } => plan_set_cell(calc, sheet, *addr, content.clone()),
            Self::Erase { range } => plan_erase(calc, sheet, *range),
            Self::Copy { src, dest } => plan_copy(calc, sheet, *src, *dest),
            Self::Move { src, dest } => plan_move(calc, sheet, *src, *dest),
        }
    }
}

fn plan_set_cell(
    calc: &CalcBook,
    sheet: SheetId,
    addr: CellAddr,
    after: Option<CellContent>,
) -> Step {
    let before = calc.content(sheet, addr).cloned();
    if before == after {
        return Step::default();
    }
    Step {
        cells: vec![(sheet, addr, before, after)],
        structure: None,
    }
}

fn plan_erase(calc: &CalcBook, sheet: SheetId, range: CellRange) -> Step {
    let mut cells = Vec::new();
    if let Some(ws) = calc.workbook().sheet(sheet) {
        ws.cells.for_each_populated_in(range, |addr, cell| {
            cells.push((sheet, addr, Some(cell.content.clone()), None));
        });
    }
    Step {
        cells,
        structure: None,
    }
}

fn plan_copy(calc: &CalcBook, sheet: SheetId, src: CellRange, dest: CellRange) -> Step {
    let Some(ws) = calc.workbook().sheet(sheet) else {
        return Step::default();
    };
    let mut captured: HashMap<(u32, u32), CellContent> = HashMap::new();
    ws.cells.for_each_populated_in(src, |addr, cell| {
        let oc = addr.col().saturating_sub(src.start().col());
        let or = addr.row().saturating_sub(src.start().row());
        captured.insert((oc, or), cell.content.clone());
    });

    let tiles_x = if dest.width() >= src.width() {
        (dest.width() / src.width()).max(1)
    } else {
        1
    };
    let tiles_y = if dest.height() >= src.height() {
        (dest.height() / src.height()).max(1)
    } else {
        1
    };

    let span_w = tiles_x.saturating_mul(src.width());
    let span_h = tiles_y.saturating_mul(src.height());
    let end_col = dest
        .start()
        .col()
        .saturating_add(span_w.saturating_sub(1))
        .min(MAX_COL);
    let end_row = dest
        .start()
        .row()
        .saturating_add(span_h.saturating_sub(1))
        .min(MAX_ROW);
    let Some(end_addr) = CellAddr::new(end_col, end_row) else {
        return Step::default();
    };
    let target_rect = CellRange::new(dest.start(), end_addr);

    let mut planned: Planned = BTreeMap::new();
    ws.cells.for_each_populated_in(target_rect, |addr, _| {
        planned.insert(CellKey { sheet, addr }, None);
    });

    if captured.is_empty() {
        return build_step(calc, planned);
    }

    // Bound hostile huge-tile copies so a multi-million-cell paste cannot hang or OOM.
    let total_writes = u64::from(tiles_x)
        .saturating_mul(u64::from(tiles_y))
        .saturating_mul(u64::try_from(captured.len()).unwrap_or(u64::MAX));
    if total_writes > 250_000 {
        return Step::default();
    }

    for ty in 0..tiles_y {
        for tx in 0..tiles_x {
            let base_c = dest
                .start()
                .col()
                .saturating_add(tx.saturating_mul(src.width()));
            let base_r = dest
                .start()
                .row()
                .saturating_add(ty.saturating_mul(src.height()));
            let dc = i64::from(base_c) - i64::from(src.start().col());
            let dr = i64::from(base_r) - i64::from(src.start().row());
            for (&(oc, or), content) in &captured {
                let Some(target) =
                    CellAddr::new(base_c.saturating_add(oc), base_r.saturating_add(or))
                else {
                    continue;
                };
                // Shifting keeps each reference's sheet part (Spec 002 US2 scenario 3).
                let shifted = match content {
                    CellContent::Formula(f) => CellContent::Formula(f.shifted(dc, dr)),
                    other => other.clone(),
                };
                planned.insert(
                    CellKey {
                        sheet,
                        addr: target,
                    },
                    Some(shifted),
                );
            }
        }
    }

    build_step(calc, planned)
}

fn plan_move(calc: &CalcBook, sheet: SheetId, src: CellRange, dest: CellRange) -> Step {
    let dc = i64::from(dest.start().col()) - i64::from(src.start().col());
    let dr = i64::from(dest.start().row()) - i64::from(src.start().row());
    if dc == 0 && dr == 0 {
        return Step::default();
    }
    let Some(ws) = calc.workbook().sheet(sheet) else {
        return Step::default();
    };

    let Some(dest_end_col) = dest
        .start()
        .col()
        .checked_add(src.width().saturating_sub(1))
    else {
        return Step::default();
    };
    let Some(dest_end_row) = dest
        .start()
        .row()
        .checked_add(src.height().saturating_sub(1))
    else {
        return Step::default();
    };
    let Some(dest_end) = CellAddr::new(dest_end_col, dest_end_row) else {
        return Step::default();
    };
    let dest_rect = CellRange::new(dest.start(), dest_end);

    // References to the moved sheet follow the move; references to any other sheet do not.
    let moved_host = MoveHost {
        host_is_moved_sheet: true,
        moved_sheet: &ws.name,
    };

    let mut captured: Vec<(CellAddr, CellContent)> = Vec::new();
    let mut planned: Planned = BTreeMap::new();
    ws.cells.for_each_populated_in(src, |addr, cell| {
        captured.push((addr, cell.content.clone()));
        planned.insert(CellKey { sheet, addr }, None);
    });
    ws.cells.for_each_populated_in(dest_rect, |addr, _| {
        planned.insert(CellKey { sheet, addr }, None);
    });

    for (old_addr, content) in captured {
        let Some(new_addr) = old_addr.offset(dc, dr) else {
            continue;
        };
        let next = match content {
            CellContent::Formula(f) => {
                CellContent::Formula(f.remap_move(src, dc, dr, dest_rect, moved_host))
            }
            other => other,
        };
        planned.insert(
            CellKey {
                sheet,
                addr: new_addr,
            },
            Some(next),
        );
    }

    // Every formula that reads the source or destination cells, on any sheet (FR-020, FR-062).
    let mut dependents: HashSet<CellKey> = calc
        .graph()
        .dependents_of_range(sheet, src)
        .into_iter()
        .collect();
    dependents.extend(calc.graph().dependents_of_range(sheet, dest_rect));
    for dep in dependents {
        if dep.sheet == sheet && (src.contains(dep.addr) || dest_rect.contains(dep.addr)) {
            continue;
        }
        if let Some(CellContent::Formula(f)) = calc.content(dep.sheet, dep.addr) {
            let host = MoveHost {
                host_is_moved_sheet: dep.sheet == sheet,
                moved_sheet: &ws.name,
            };
            let rewritten = f.remap_move(src, dc, dr, dest_rect, host);
            if rewritten != *f {
                planned.insert(dep, Some(CellContent::Formula(rewritten)));
            }
        }
    }

    build_step(calc, planned)
}

/// Pairs each planned content with the cell's current content, keeping only real changes.
fn build_step(calc: &CalcBook, planned: Planned) -> Step {
    let mut cells = Vec::new();
    for (key, after) in planned {
        let before = calc.content(key.sheet, key.addr).cloned();
        if before != after {
            cells.push((key.sheet, key.addr, before, after));
        }
    }
    Step {
        cells,
        structure: None,
    }
}

/// The step that adds the empty sheet `id` at tab position `index` (FR-010). Undo removes it.
pub fn add_sheet(id: SheetId, index: usize, name: String) -> Step {
    Step {
        cells: Vec::new(),
        structure: Some(SheetChange::Add { id, index, name }),
    }
}

/// The step that renames sheet `id` to `new`. Every formula on every sheet that names the old
/// name is rewritten in the same step (FR-012, US2 scenario 6). Empty when `id` does not exist.
pub fn rename_sheet(calc: &CalcBook, id: SheetId, new: &str) -> Step {
    let Some(old) = calc.workbook().sheet(id).map(|s| s.name.clone()) else {
        return Step::default();
    };
    let mut cells = Vec::new();
    for ws in calc.workbook().sheets() {
        for (addr, cell) in ws.cells.iter() {
            let CellContent::Formula(f) = &cell.content else {
                continue;
            };
            if let Some(rewritten) = f.rename_sheet(&old, new) {
                cells.push((
                    ws.id,
                    addr,
                    Some(CellContent::Formula(f.clone())),
                    Some(CellContent::Formula(rewritten)),
                ));
            }
        }
    }
    Step {
        cells,
        structure: Some(SheetChange::Rename {
            id,
            old,
            new: new.to_owned(),
        }),
    }
}
