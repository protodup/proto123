//! L2 calculation: the workbook plus its dependency graph. `CalcBook::apply` is the only
//! writer of cell contents; it recalculates the dirty subgraph once, in dependency order.

mod graph;

pub use graph::{CellKey, DependencyGraph, Precedents};

use proto123_coord::{CellAddr, CellRange, SheetId};
use proto123_formula::{CellSource, Formula, evaluate};
use proto123_model::{CellContent, Sheet, Workbook, WorkbookError, Worksheet};
use proto123_value::{ErrorKind, Value};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::LazyLock;

/// The sheet every single-sheet caller acts on until the engine has an active sheet (Spec 002
/// T034). `Workbook::new` always creates this sheet first.
pub const FIRST_SHEET: SheetId = SheetId(0);

/// Returned by `sheet()` if the first sheet is ever missing. Never reached while `CalcBook`
/// keeps `FIRST_SHEET`; it keeps the accessor total without a panic.
static EMPTY_SHEET: LazyLock<Sheet> = LazyLock::new(Sheet::new);

/// What one `apply` evaluated and what changed on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecalcReport {
    /// Formula cells recalculated (changed formulas and their transitive dependents),
    /// each once, in dependency order; cycle members are listed last. Its length is the
    /// SC-003 count.
    pub evaluated: Vec<CellKey>,
    /// Cells, including changed constants, whose computed value differs from before.
    pub changed_display: Vec<CellKey>,
}

#[derive(Clone, Debug, Default)]
pub struct CalcBook {
    workbook: Workbook,
    graph: DependencyGraph,
}

/// Reads sheets for the evaluator without copying them. Names resolve against the book.
struct BookSource<'a>(&'a Workbook);

impl CellSource for BookSource<'_> {
    fn resolve(&self, name: &str) -> Option<SheetId> {
        self.0.find(name)
    }

    fn span(&self, first: SheetId, last: SheetId) -> Option<Vec<SheetId>> {
        self.0.span(first, last)
    }

    fn value(&self, sheet: SheetId, addr: CellAddr) -> Value {
        self.0
            .sheet(sheet)
            .map_or(Value::Empty, |s| s.cells.value(addr))
    }

    fn for_each_in_range(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellAddr, &Value),
    ) {
        if let Some(s) = self.0.sheet(sheet) {
            s.cells
                .for_each_populated_in(range, |addr, cell| f(addr, &cell.value));
        }
    }
}

impl CalcBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the dependency graph and evaluates every formula once, in dependency order.
    pub fn from_workbook(workbook: Workbook) -> (Self, RecalcReport) {
        let mut book = Self {
            workbook,
            graph: DependencyGraph::default(),
        };
        let mut formulas: Vec<(CellKey, Formula)> = Vec::new();
        for ws in book.workbook.sheets() {
            for (addr, cell) in ws.cells.iter() {
                if let CellContent::Formula(f) = &cell.content {
                    formulas.push((CellKey { sheet: ws.id, addr }, f.clone()));
                }
            }
        }
        for (key, formula) in &formulas {
            book.graph.set_formula(*key, Some(formula), &book.workbook);
        }
        let roots: Vec<CellKey> = formulas.iter().map(|(key, _)| *key).collect();
        let report = book.recalc_with_old(&roots, HashMap::new());
        (book, report)
    }

    /// A sheet id never used in this book; the engine gives it to a new sheet.
    pub fn alloc_sheet_id(&mut self) -> SheetId {
        self.workbook.alloc_id()
    }

    pub fn workbook(&self) -> &Workbook {
        &self.workbook
    }

    /// The cells of the first sheet (see `FIRST_SHEET`).
    pub fn sheet(&self) -> &Sheet {
        self.workbook
            .sheet(FIRST_SHEET)
            .map_or(&EMPTY_SHEET, |s| &s.cells)
    }

    pub fn graph(&self) -> &DependencyGraph {
        &self.graph
    }

    pub fn value(&self, sheet: SheetId, addr: CellAddr) -> Value {
        self.workbook
            .sheet(sheet)
            .map_or(Value::Empty, |s| s.cells.value(addr))
    }

    pub fn content(&self, sheet: SheetId, addr: CellAddr) -> Option<&CellContent> {
        self.workbook
            .sheet(sheet)?
            .cells
            .cell(addr)
            .map(|c| &c.content)
    }

    /// Applies content changes (`None` erases), updates the graph, and recalculates every
    /// formula downstream of a change exactly once.
    pub fn apply(&mut self, changes: &[(SheetId, CellAddr, Option<CellContent>)]) -> RecalcReport {
        // Pre-change values, so the report compares against what was on screen.
        let mut old_values: HashMap<CellKey, Value> = HashMap::new();
        let mut changed: Vec<CellKey> = Vec::new();
        for (sheet, addr, content) in changes {
            let key = CellKey {
                sheet: *sheet,
                addr: *addr,
            };
            if let Entry::Vacant(slot) = old_values.entry(key) {
                slot.insert(self.value(*sheet, *addr));
                changed.push(key);
            }
            let formula = match content {
                Some(CellContent::Formula(f)) => Some(f),
                _ => None,
            };
            self.graph.set_formula(key, formula, &self.workbook);
            if let Some(ws) = self.workbook.sheet_mut(*sheet) {
                ws.cells.set_content(*addr, content.clone());
            }
        }
        self.recalc_with_old(&changed, old_values)
    }

    /// Inserts a sheet at tab position `index`. Formulas that named the sheet before it existed
    /// (or whose cross-sheet ranges now cover it) re-resolve and recalculate.
    pub fn add_sheet(
        &mut self,
        index: usize,
        sheet: Worksheet,
    ) -> Result<RecalcReport, WorkbookError> {
        let snapshot = self.snapshot(&self.graph.formulas_naming_sheets());
        self.workbook.insert_sheet(index, sheet)?;
        Ok(self.resync(snapshot))
    }

    /// Removes a sheet. Its own formulas leave the graph; formulas on other sheets that named it
    /// evaluate to `#REF!` (or a shorter span) and recalculate.
    pub fn remove_sheet(&mut self, id: SheetId) -> Result<RecalcReport, WorkbookError> {
        let own = self.formula_keys_on(id);
        let mut keys = self.graph.formulas_naming_sheets();
        keys.extend(own);
        keys.sort_unstable();
        keys.dedup();
        let snapshot = self.snapshot(&keys);
        self.workbook.remove_sheet(id)?;
        Ok(self.resync(snapshot))
    }

    /// Renames a sheet and re-resolves every formula that names the old or the new name.
    /// Formula text is not rewritten here; the caller applies the rewrites as cell changes.
    pub fn rename_sheet(&mut self, id: SheetId, new: &str) -> Result<RecalcReport, WorkbookError> {
        let snapshot = self.snapshot(&self.graph.formulas_naming_sheets());
        self.workbook.set_name(id, new)?;
        Ok(self.resync(snapshot))
    }

    fn formula_keys_on(&self, sheet: SheetId) -> Vec<CellKey> {
        let Some(ws) = self.workbook.sheet(sheet) else {
            return Vec::new();
        };
        ws.cells
            .iter()
            .filter(|(_, cell)| matches!(cell.content, CellContent::Formula(_)))
            .map(|(addr, _)| CellKey { sheet, addr })
            .collect()
    }

    /// The precedents and value of each key before a change to the sheet set.
    fn snapshot(&self, keys: &[CellKey]) -> Vec<(CellKey, Option<Precedents>, Value)> {
        keys.iter()
            .map(|key| {
                (
                    *key,
                    self.graph.precedents(*key).cloned(),
                    self.value(key.sheet, key.addr),
                )
            })
            .collect()
    }

    /// Re-registers each snapshotted formula against the current sheet set. A formula whose
    /// precedents changed becomes a root of the recalculation, with its pre-change value.
    fn resync(&mut self, snapshot: Vec<(CellKey, Option<Precedents>, Value)>) -> RecalcReport {
        let mut roots = Vec::new();
        let mut old_values = HashMap::new();
        for (key, old_precedents, old_value) in snapshot {
            let formula = match self.content(key.sheet, key.addr) {
                Some(CellContent::Formula(f)) => Some(f.clone()),
                _ => None,
            };
            self.graph
                .set_formula(key, formula.as_ref(), &self.workbook);
            if formula.is_some() && self.graph.precedents(key).cloned() != old_precedents {
                roots.push(key);
                old_values.insert(key, old_value);
            }
        }
        self.recalc_with_old(&roots, old_values)
    }

    /// Recalculates everything downstream of `changed` (including the roots themselves).
    fn recalc_with_old(
        &mut self,
        changed: &[CellKey],
        old_values: HashMap<CellKey, Value>,
    ) -> RecalcReport {
        let (dirty, successors) = self.collect_dirty(changed);
        let order = topo_order(&dirty, &successors);
        let processed: HashSet<CellKey> = order.iter().copied().collect();

        let mut report = RecalcReport::default();
        for key in &order {
            let before = old_values
                .get(key)
                .cloned()
                .unwrap_or_else(|| self.value(key.sheet, key.addr));
            let after = match self.content(key.sheet, key.addr) {
                Some(CellContent::Formula(f)) => {
                    let v = evaluate(&f.expr, key.sheet, &BookSource(&self.workbook));
                    self.set_cached(*key, v.clone());
                    report.evaluated.push(*key);
                    v
                }
                Some(_) => self.value(key.sheet, key.addr),
                None => Value::Empty,
            };
            if before != after {
                report.changed_display.push(*key);
            }
        }

        // Formulas never reached by Kahn sit on a cycle or downstream of one: `#CIRC!` (FR-014).
        let mut unreached: Vec<CellKey> = dirty
            .iter()
            .copied()
            .filter(|k| {
                !processed.contains(k)
                    && matches!(self.content(k.sheet, k.addr), Some(CellContent::Formula(_)))
            })
            .collect();
        unreached.sort_unstable();
        for key in unreached {
            let before = old_values
                .get(&key)
                .cloned()
                .unwrap_or_else(|| self.value(key.sheet, key.addr));
            let circ = Value::Error(ErrorKind::Circ);
            self.set_cached(key, circ.clone());
            report.evaluated.push(key);
            if before != circ {
                report.changed_display.push(key);
            }
        }
        report
    }

    fn set_cached(&mut self, key: CellKey, value: Value) {
        if let Some(ws) = self.workbook.sheet_mut(key.sheet) {
            ws.cells.set_value(key.addr, value);
        }
    }

    /// Breadth-first walk from the changed cells over reverse edges, recording every edge
    /// `source → dependent` so the topological pass can order them.
    fn collect_dirty(
        &self,
        changed: &[CellKey],
    ) -> (HashSet<CellKey>, HashMap<CellKey, Vec<CellKey>>) {
        let mut dirty: HashSet<CellKey> = changed.iter().copied().collect();
        let mut successors: HashMap<CellKey, Vec<CellKey>> = HashMap::new();
        let mut queue: VecDeque<CellKey> = changed.iter().copied().collect();
        while let Some(source) = queue.pop_front() {
            for dependent in self.graph.dependents_of(source) {
                successors.entry(source).or_default().push(dependent);
                if dirty.insert(dependent) {
                    queue.push_back(dependent);
                }
            }
        }
        (dirty, successors)
    }
}

/// Kahn's algorithm over the recorded edges. Returns the nodes that reached in-degree zero,
/// in dependency order. Nodes never returned are on a cycle or downstream of one.
fn topo_order<K: Copy + Eq + Hash + Ord>(
    dirty: &HashSet<K>,
    successors: &HashMap<K, Vec<K>>,
) -> Vec<K> {
    let mut indegree: HashMap<K, usize> = dirty.iter().map(|a| (*a, 0)).collect();
    for targets in successors.values() {
        for t in targets {
            if let Some(d) = indegree.get_mut(t) {
                *d += 1;
            }
        }
    }
    let mut zero: Vec<K> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(a, _)| *a)
        .collect();
    zero.sort_unstable();
    let mut ready: VecDeque<K> = zero.into();
    let mut order = Vec::with_capacity(dirty.len());
    while let Some(node) = ready.pop_front() {
        order.push(node);
        if let Some(targets) = successors.get(&node) {
            for t in targets {
                if let Some(d) = indegree.get_mut(t) {
                    *d -= 1;
                    if *d == 0 {
                        ready.push_back(*t);
                    }
                }
            }
        }
    }
    order
}
