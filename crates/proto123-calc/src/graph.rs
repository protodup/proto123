//! Dependency graph over sheet-qualified cells: what each formula reads, the reverse edges
//! used to find dependents, and the sheet names each formula mentions (Spec 002 data-model
//! "DependencyGraph").

use proto123_coord::{CellAddr, CellRange, SheetId};
use proto123_formula::{Formula, RefTarget, SheetSpan};
use proto123_model::{Workbook, fold_name};
use std::collections::{HashMap, HashSet};

/// A cell on one sheet: the node of the dependency graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellKey {
    pub sheet: SheetId,
    pub addr: CellAddr,
}

/// The cells and ranges one formula reads, each on the sheet it names, plus the folded sheet
/// names it mentions (whether or not they resolve).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Precedents {
    pub cells: Vec<CellKey>,
    pub ranges: Vec<(SheetId, CellRange)>,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DependencyGraph {
    precedents: HashMap<CellKey, Precedents>,
    cell_dependents: HashMap<CellKey, HashSet<CellKey>>,
    range_dependents: HashMap<SheetId, Vec<(CellRange, CellKey)>>,
    name_dependents: HashMap<String, HashSet<CellKey>>,
}

impl DependencyGraph {
    /// Replaces the precedents of `key` (`None` removes the formula). Sheet names are resolved
    /// against `book` at this moment; a name that does not resolve adds no cell edges but is
    /// still registered in `name_dependents`, so a later sheet of that name can find it.
    pub fn set_formula(&mut self, key: CellKey, formula: Option<&Formula>, book: &Workbook) {
        self.remove(key);
        let Some(formula) = formula else {
            return;
        };
        let mut precedents = Precedents::default();
        for name in formula.sheet_names() {
            let folded = fold_name(name);
            self.name_dependents
                .entry(folded.clone())
                .or_default()
                .insert(key);
            precedents.names.push(folded);
        }
        let mut seen_cells = HashSet::new();
        for reference in formula.references() {
            for sheet in target_sheets(reference.sheet, key.sheet, book) {
                match reference.target {
                    RefTarget::Cell(addr) => {
                        let read = CellKey { sheet, addr };
                        if seen_cells.insert(read) {
                            precedents.cells.push(read);
                            self.cell_dependents.entry(read).or_default().insert(key);
                        }
                    }
                    RefTarget::Range(range) => {
                        precedents.ranges.push((sheet, range));
                        self.range_dependents
                            .entry(sheet)
                            .or_default()
                            .push((range, key));
                    }
                }
            }
        }
        self.precedents.insert(key, precedents);
    }

    fn remove(&mut self, key: CellKey) {
        let Some(old) = self.precedents.remove(&key) else {
            return;
        };
        for cell in old.cells {
            if let Some(set) = self.cell_dependents.get_mut(&cell) {
                set.remove(&key);
                if set.is_empty() {
                    self.cell_dependents.remove(&cell);
                }
            }
        }
        for (sheet, _) in &old.ranges {
            if let Some(list) = self.range_dependents.get_mut(sheet) {
                list.retain(|(_, f)| *f != key);
                if list.is_empty() {
                    self.range_dependents.remove(sheet);
                }
            }
        }
        for name in old.names {
            if let Some(set) = self.name_dependents.get_mut(&name) {
                set.remove(&key);
                if set.is_empty() {
                    self.name_dependents.remove(&name);
                }
            }
        }
    }

    /// Distinct formula cells that read `key` directly or through a range on its sheet.
    pub fn dependents_of(&self, key: CellKey) -> Vec<CellKey> {
        let mut out: HashSet<CellKey> = self.cell_dependents.get(&key).cloned().unwrap_or_default();
        if let Some(list) = self.range_dependents.get(&key.sheet) {
            for (range, formula) in list {
                if range.contains(key.addr) {
                    out.insert(*formula);
                }
            }
        }
        sorted(out)
    }

    /// Distinct formula cells that read any cell in `range` on `sheet`, directly or through an
    /// intersecting range on that sheet.
    pub fn dependents_of_range(&self, sheet: SheetId, range: CellRange) -> Vec<CellKey> {
        let mut out: HashSet<CellKey> = HashSet::new();
        for (cell, deps) in &self.cell_dependents {
            if cell.sheet == sheet && range.contains(cell.addr) {
                out.extend(deps.iter().copied());
            }
        }
        if let Some(list) = self.range_dependents.get(&sheet) {
            for (r, formula) in list {
                let intersects = r.start().col() <= range.end().col()
                    && range.start().col() <= r.end().col()
                    && r.start().row() <= range.end().row()
                    && range.start().row() <= r.end().row();
                if intersects {
                    out.insert(*formula);
                }
            }
        }
        sorted(out)
    }

    /// Every formula cell that mentions any sheet name, resolved or not. These are the only
    /// formulas a change to the sheet set can re-resolve.
    pub fn formulas_naming_sheets(&self) -> Vec<CellKey> {
        let all: HashSet<CellKey> = self.name_dependents.values().flatten().copied().collect();
        sorted(all)
    }

    /// Formula cells that mention the sheet name `name` (ignoring case), resolved or not.
    pub fn dependents_of_name(&self, name: &str) -> Vec<CellKey> {
        self.name_dependents
            .get(&fold_name(name))
            .map_or_else(Vec::new, |set| sorted(set.clone()))
    }

    pub fn precedents(&self, key: CellKey) -> Option<&Precedents> {
        self.precedents.get(&key)
    }
}

/// The sheets a reference reads: the host for a sheet-less reference, the named sheet, or every
/// sheet in a span. Names that do not resolve read no sheet.
fn target_sheets(span: Option<&SheetSpan>, host: SheetId, book: &Workbook) -> Vec<SheetId> {
    match span {
        None => vec![host],
        Some(SheetSpan::One(name)) => book.find(&name.name).into_iter().collect(),
        Some(SheetSpan::Across(first, last)) => {
            match (book.find(&first.name), book.find(&last.name)) {
                (Some(a), Some(b)) => book.span(a, b).unwrap_or_default(),
                _ => Vec::new(),
            }
        }
    }
}

fn sorted(set: HashSet<CellKey>) -> Vec<CellKey> {
    let mut list: Vec<CellKey> = set.into_iter().collect();
    list.sort_unstable();
    list
}
