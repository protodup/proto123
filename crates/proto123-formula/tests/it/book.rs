//! In-memory workbook for formula tests: sheets in tab order, `SheetId(i)` is the i-th tab.

use proto123_coord::{CellAddr, CellRange, RefAddr, SheetId};
use proto123_formula::CellSource;
use proto123_value::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Book {
    names: Vec<String>,
    cells: Vec<BTreeMap<CellAddr, Value>>,
}

/// The host sheet every test formula is evaluated on.
pub const HOST: SheetId = SheetId(0);

impl Book {
    pub fn new(names: &[&str]) -> Self {
        Self {
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            cells: names.iter().map(|_| BTreeMap::new()).collect(),
        }
    }

    /// One sheet named `Sheet1`.
    pub fn single() -> Self {
        Self::new(&["Sheet1"])
    }

    /// Sets a cell on the named sheet.
    pub fn put(mut self, sheet: &str, addr: &str, value: Value) -> Self {
        let index = self
            .names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(sheet))
            .expect("sheet exists in the test book");
        let at = RefAddr::parse(addr).expect("valid address").addr;
        if let Some(cells) = self.cells.get_mut(index) {
            cells.insert(at, value);
        }
        self
    }

    /// Sets a cell on the host sheet.
    pub fn on_host(self, addr: &str, value: Value) -> Self {
        let name = self.names.first().cloned().unwrap_or_default();
        self.put(&name, addr, value)
    }
}

impl CellSource for Book {
    fn resolve(&self, name: &str) -> Option<SheetId> {
        self.names
            .iter()
            .position(|n| n.to_lowercase() == name.to_lowercase())
            .map(|i| SheetId(i as u32))
    }

    fn span(&self, first: SheetId, last: SheetId) -> Option<Vec<SheetId>> {
        let (a, b) = (first.0 as usize, last.0 as usize);
        if a >= self.names.len() || b >= self.names.len() {
            return None;
        }
        Some((a.min(b)..=a.max(b)).map(|i| SheetId(i as u32)).collect())
    }

    fn value(&self, sheet: SheetId, addr: CellAddr) -> Value {
        self.cells
            .get(sheet.0 as usize)
            .and_then(|cells| cells.get(&addr))
            .cloned()
            .unwrap_or(Value::Empty)
    }

    fn for_each_in_range(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellAddr, &Value),
    ) {
        if let Some(cells) = self.cells.get(sheet.0 as usize) {
            for (addr, v) in cells {
                if range.contains(*addr) {
                    f(*addr, v);
                }
            }
        }
    }
}
