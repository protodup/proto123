//! Shared builders for the `.ods` codec tests (T046, T047).

use proto123_coord::{CellAddr, RefAddr, SheetId};
use proto123_formula::{Flavour, Formula, ProtectedFormula};
use proto123_model::{Alignment, CellContent, ColWidth, ColumnRun, Workbook, Worksheet};
use proto123_ods::SaveMeta;
use proto123_value::{CurrencyCode, ErrorKind, NumKind, TypedNumber, Value};

/// Save time used by every golden and determinism test.
pub fn save_meta() -> SaveMeta<'static> {
    SaveMeta {
        saved_at: chrono::NaiveDate::from_ymd_opt(2026, 11, 26)
            .and_then(|d| d.and_hms_opt(14, 30, 0))
            .expect("valid fixed save time"),
        generator: "Proto123/test",
    }
}

pub fn addr(text: &str) -> CellAddr {
    RefAddr::parse(text).expect("valid test address").addr
}

pub fn formula(body: &str) -> CellContent {
    CellContent::Formula(Formula::parse(body, Flavour::Canonical).expect("canonical formula"))
}

pub fn label(text: &str, align: Alignment) -> CellContent {
    CellContent::Label {
        text: text.to_owned(),
        align,
        prefix: None,
    }
}

pub fn typed(kind: NumKind, value: f64) -> CellContent {
    CellContent::Typed(TypedNumber::new(kind, value).expect("finite value"))
}

pub fn protected(source: &str) -> CellContent {
    CellContent::Protected(ProtectedFormula::new(source.to_owned()).expect("an of: formula"))
}

pub fn sheet_id(wb: &Workbook, index: usize) -> SheetId {
    wb.sheets()[index].id
}

/// Places content on sheet `index` at `at`. A formula's cached result is set from `cached`;
/// constants take their value from the content itself.
pub fn put(wb: &mut Workbook, index: usize, at: &str, content: CellContent, cached: Option<Value>) {
    let id = sheet_id(wb, index);
    let ws = wb.sheet_mut(id).expect("sheet exists");
    let a = addr(at);
    ws.cells.set_content(a, Some(content));
    if let Some(value) = cached {
        ws.cells.set_value(a, value);
    }
}

pub fn add_sheet(wb: &mut Workbook, name: &str) {
    let id = wb.alloc_id();
    let index = wb.sheets().len();
    wb.insert_sheet(index, Worksheet::new(id, name))
        .expect("sheet count within limits");
}

/// Three sheets with every content kind, formulas on each sheet (same-sheet, quoted and
/// cross-sheet, absolute, and across-sheet ranges), column widths, and a creation date.
pub fn fixture_workbook() -> Workbook {
    let mut wb = Workbook::new();
    let first = sheet_id(&wb, 0);
    wb.set_name(first, "Income").expect("unique name");
    add_sheet(&mut wb, "Costs 2026");
    add_sheet(&mut wb, "Summary");
    wb.meta.created = Some("2020-02-03T04:05:06".to_owned());

    let id = sheet_id(&wb, 0);
    wb.sheet_mut(id).expect("sheet").columns = vec![ColumnRun {
        start: 0,
        count: 2,
        width: ColWidth::parse("0.889in").expect("valid width"),
    }];

    put(&mut wb, 0, "A1", CellContent::Number(1.5), None);
    put(&mut wb, 0, "B1", CellContent::Number(-0.0), None);
    put(&mut wb, 0, "A2", label("Total", Alignment::Right), None);
    put(&mut wb, 0, "B2", label("Centred", Alignment::Center), None);
    put(&mut wb, 0, "C2", label("left", Alignment::Left), None);
    put(&mut wb, 0, "A3", CellContent::Bool(true), None);
    put(&mut wb, 0, "B3", typed(NumKind::Percent, 0.25), None);
    put(
        &mut wb,
        0,
        "C3",
        typed(NumKind::Currency(CurrencyCode::new("EUR")), 12.5),
        None,
    );
    put(&mut wb, 0, "A4", typed(NumKind::Date, 46_352.0), None);
    put(&mut wb, 0, "B4", typed(NumKind::DateTime, 46_352.5), None);
    put(&mut wb, 0, "C4", typed(NumKind::Time, 0.5), None);
    put(
        &mut wb,
        0,
        "A5",
        label("multi\nline\twith  spaces", Alignment::Left),
        None,
    );
    put(
        &mut wb,
        0,
        "B5",
        protected("of:=[.A1]~[.B1]"),
        Some(Value::Error(ErrorKind::Name)),
    );
    put(
        &mut wb,
        0,
        "A6",
        formula("SUM(A1:A3)"),
        Some(Value::Number(1.5)),
    );
    put(
        &mut wb,
        0,
        "B6",
        formula("A1/0"),
        Some(Value::Error(ErrorKind::Div0)),
    );
    put(
        &mut wb,
        0,
        "C6",
        formula("\"x\"&A1"),
        Some(Value::Text("x1.5".to_owned())),
    );
    put(&mut wb, 0, "D6", formula("TRUE"), Some(Value::Bool(true)));
    put(&mut wb, 0, "E6", formula("A99"), Some(Value::Empty));
    put(
        &mut wb,
        0,
        "A7",
        formula("'Costs 2026'!B2*2"),
        Some(Value::Number(10.0)),
    );

    put(&mut wb, 1, "A1", label("Costs", Alignment::Left), None);
    put(&mut wb, 1, "B2", CellContent::Number(5.0), None);
    put(
        &mut wb,
        1,
        "C2",
        formula("Income!A1*2"),
        Some(Value::Number(3.0)),
    );

    put(
        &mut wb,
        2,
        "A1",
        formula("SUM('Costs 2026'!B2:B3)"),
        Some(Value::Number(5.0)),
    );
    put(
        &mut wb,
        2,
        "B1",
        formula("$Income!A1"),
        Some(Value::Number(1.5)),
    );
    put(
        &mut wb,
        2,
        "C1",
        formula("SUM(Income:'Costs 2026'!A1:B2)"),
        Some(Value::Number(6.5)),
    );
    wb
}
