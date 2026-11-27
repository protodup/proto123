//! Shared US2 scenarios (T074, spec US2 Independent Test): sheets added, renamed, and switched,
//! once with the keyboard and the `/Worksheet` menu and once with the mouse, plus undo and redo of
//! every add and rename. The scripts are shared by both hosts; the runner in each app's tests
//! performs them through that host's own translation.

use proto123_coord::CellAddr;
use proto123_engine::{Prompt, Session};
use proto123_model::{Cell, CellContent};

/// Keyboard only: `/Worksheet Add` twice, rename the third sheet to `Costs` through
/// `/Worksheet Rename`, enter 10 in its B2, put `=Costs!B2*2` on the first sheet after switching
/// with Ctrl+PgUp, rename `Costs` to `Ledger` (its formula follows), then undo and redo all six
/// steps.
pub const KEYS: &str = "/wa/wa/wr<bs><bs><bs><bs><bs><bs>Costs<enter>\
<right><down>10<enter>\
<c-pgup><c-pgup>=Costs!B2*2<enter>\
<c-pgdn><c-pgdn>/wr<bs><bs><bs><bs><bs>Ledger<enter>\
<c-z><c-z><c-z><c-z><c-z><c-z>\
<c-y><c-y><c-y><c-y><c-y><c-y>";

/// Mouse only, from a single sheet: `[+]` adds two sheets; a tab click switches; a double-click on
/// a tab opens its rename prompt. Cell coordinates are for an 80×24 screen, where the tab bar is
/// on row 23: `[+]` is at columns 10, then 18; the tabs of three sheets start at 0, 8, and 16.
pub const MOUSE: &str = "<pdown:10,23><pup:10,23>\
<pdown:18,23><pup:18,23>\
<pdown:2,23><pup:2,23>\
<pdown:10,23><pup:10,23><pdown:10,23><pup:10,23>";

/// What both hosts must end with, across every sheet: names, active sheet, the rename prompt, and
/// every formula and displayed value in tab order.
#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    pub names: Vec<String>,
    pub active: String,
    pub active_cell: String,
    pub prompt: Option<String>,
    /// `(sheet, address, canonical formula)`.
    pub formulas: Vec<(String, String, String)>,
    /// `(sheet, address, displayed value)`.
    pub values: Vec<(String, String, String)>,
}

/// The state of `session` in the shared terms.
pub fn summary(session: &Session) -> Summary {
    let book = session.calc();
    let wb = book.workbook();
    let mut formulas = Vec::new();
    let mut values = Vec::new();
    for ws in wb.sheets() {
        let mut cells: Vec<(CellAddr, &Cell)> = ws.cells.iter().collect();
        cells.sort_by_key(|(at, _)| (at.row(), at.col()));
        for (at, cell) in cells {
            if let CellContent::Formula(f) = &cell.content {
                formulas.push((ws.name.clone(), at.to_string(), f.canonical.clone()));
            }
            values.push((
                ws.name.clone(),
                at.to_string(),
                book.value(ws.id, at).to_string(),
            ));
        }
    }
    let active = wb
        .sheet(session.active_sheet())
        .map(|s| s.name.clone())
        .unwrap_or_default();
    Summary {
        names: wb.sheets().iter().map(|s| s.name.clone()).collect(),
        active,
        active_cell: session.active().to_string(),
        prompt: match session.prompt() {
            Some(Prompt::Text { text, .. }) => Some(text.clone()),
            _ => None,
        },
        formulas,
        values,
    }
}

/// The end state of [`KEYS`]: all six steps undone and redone, so the workbook holds both
/// added sheets, the renamed `Ledger`, and the formula that follows its name. Sheet1 is active
/// again at A2, where the last entry left its cursor.
pub fn expected_keys() -> Summary {
    let pair = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
    Summary {
        names: vec!["Sheet1".into(), "Sheet2".into(), "Ledger".into()],
        active: "Sheet1".into(),
        active_cell: "A2".into(),
        prompt: None,
        formulas: vec![pair("Sheet1", "A1", "=Ledger!B2*2")],
        values: vec![pair("Sheet1", "A1", "20"), pair("Ledger", "B2", "10")],
    }
}

/// The end state of [`MOUSE`]: three sheets, the second active, its rename prompt open.
pub fn expected_mouse() -> Summary {
    Summary {
        names: vec!["Sheet1".into(), "Sheet2".into(), "Sheet3".into()],
        active: "Sheet2".into(),
        active_cell: "A1".into(),
        prompt: Some("Sheet2".into()),
        formulas: Vec::new(),
        values: Vec::new(),
    }
}
