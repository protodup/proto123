use proto123_calc::{CalcBook, CellKey};
use proto123_coord::{CellAddr, RefAddr, SheetId};
use proto123_formula::{Flavour, Formula};
use proto123_model::{CellContent, Workbook, Worksheet};
use proto123_value::{ErrorKind, Value};

fn at(text: &str) -> CellAddr {
    RefAddr::parse(text).unwrap().addr
}

fn add_sheet(wb: &mut Workbook, name: &str) -> SheetId {
    let id = wb.alloc_id();
    wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, name))
        .unwrap();
    id
}

fn put(wb: &mut Workbook, sheet: SheetId, cell: &str, content: CellContent) {
    wb.sheet_mut(sheet)
        .unwrap()
        .cells
        .set_content(at(cell), Some(content));
}

fn number(n: f64) -> CellContent {
    CellContent::Number(n)
}

fn formula(body: &str) -> CellContent {
    CellContent::Formula(Formula::parse(body, Flavour::Canonical).unwrap())
}

#[test]
fn an_edit_on_a_sheet_with_a_space_recalculates_only_its_cross_sheet_dependent() {
    let mut wb = Workbook::new();
    let income = wb.find("Sheet1").unwrap();
    let costs = add_sheet(&mut wb, "Costs 2026");
    let other = add_sheet(&mut wb, "Other");
    put(&mut wb, costs, "B2", number(10.0));
    put(&mut wb, income, "A1", formula("'Costs 2026'!B2*2"));
    put(&mut wb, other, "A5", formula("1+1"));

    let (mut book, _) = CalcBook::from_workbook(wb);
    assert_eq!(book.value(income, at("A1")), Value::number(20.0));

    let report = book.apply(&[(costs, at("B2"), Some(number(20.0)))]);
    assert_eq!(book.value(income, at("A1")), Value::number(40.0));
    assert_eq!(
        report.evaluated,
        vec![CellKey {
            sheet: income,
            addr: at("A1")
        }]
    );
}

#[test]
fn a_reference_to_a_missing_sheet_is_ref() {
    let mut wb = Workbook::new();
    let s1 = wb.find("Sheet1").unwrap();
    put(&mut wb, s1, "A1", formula("Missing!A1"));
    let (book, _) = CalcBook::from_workbook(wb);
    assert_eq!(book.value(s1, at("A1")), Value::Error(ErrorKind::Ref));
}

#[test]
fn a_cycle_across_three_sheets_is_circ_on_every_member() {
    let mut wb = Workbook::new();
    let jan = wb.find("Sheet1").unwrap();
    let feb = add_sheet(&mut wb, "Feb");
    let mar = add_sheet(&mut wb, "Mar");
    put(&mut wb, jan, "A1", formula("Feb!A1+1"));
    put(&mut wb, feb, "A1", formula("Mar!A1+1"));
    put(&mut wb, mar, "A1", formula("Sheet1!A1+1"));
    let (book, _) = CalcBook::from_workbook(wb);
    for sheet in [jan, feb, mar] {
        assert_eq!(book.value(sheet, at("A1")), Value::Error(ErrorKind::Circ));
    }
}

#[test]
fn a_sum_across_a_sheet_span_follows_each_sheet_in_the_span() {
    let mut wb = Workbook::new();
    let jan = wb.find("Sheet1").unwrap();
    wb.set_name(jan, "Jan").unwrap();
    let feb = add_sheet(&mut wb, "Feb");
    let mar = add_sheet(&mut wb, "Mar");
    let total = add_sheet(&mut wb, "Total");
    put(&mut wb, jan, "B2", number(1.0));
    put(&mut wb, feb, "B2", number(2.0));
    put(&mut wb, mar, "B2", number(3.0));
    put(&mut wb, total, "A1", formula("SUM(Jan:Mar!B2)"));
    let (mut book, _) = CalcBook::from_workbook(wb);
    assert_eq!(book.value(total, at("A1")), Value::number(6.0));

    let report = book.apply(&[(feb, at("B2"), Some(number(5.0)))]);
    assert_eq!(book.value(total, at("A1")), Value::number(9.0));
    assert_eq!(
        report.evaluated,
        vec![CellKey {
            sheet: total,
            addr: at("A1")
        }]
    );
}

#[test]
fn from_workbook_evaluates_each_formula_once_in_dependency_order() {
    let mut wb = Workbook::new();
    let s1 = wb.find("Sheet1").unwrap();
    let s2 = add_sheet(&mut wb, "Sheet2");
    put(&mut wb, s1, "A1", number(2.0));
    put(&mut wb, s1, "A2", formula("Sheet2!A1*2"));
    put(&mut wb, s2, "A1", formula("Sheet1!A1+1"));

    let (book, report) = CalcBook::from_workbook(wb);
    assert_eq!(report.evaluated.len(), 2);
    let pos = |key: CellKey| report.evaluated.iter().position(|k| *k == key);
    let inner = pos(CellKey {
        sheet: s2,
        addr: at("A1"),
    });
    let outer = pos(CellKey {
        sheet: s1,
        addr: at("A2"),
    });
    assert!(inner.is_some() && outer.is_some());
    assert!(inner < outer, "precedent must be evaluated first");
    assert_eq!(book.value(s1, at("A2")), Value::number(6.0));
}

fn value_at(book: &CalcBook, sheet: SheetId, cell: &str) -> Value {
    book.value(sheet, at(cell))
}

#[test]
fn add_sheet_resolves_formulas_registered_under_the_new_name() {
    let mut wb = Workbook::new();
    let s1 = wb.find("Sheet1").unwrap();
    put(&mut wb, s1, "A1", formula("Costs!B2*2"));
    let (mut book, _) = CalcBook::from_workbook(wb);
    assert_eq!(value_at(&book, s1, "A1"), Value::Error(ErrorKind::Ref));

    let costs = SheetId(1);
    let mut sheet = Worksheet::new(costs, "Costs");
    sheet.cells.set_content(at("B2"), Some(number(21.0)));
    let report = book.add_sheet(1, sheet).unwrap();

    assert_eq!(value_at(&book, s1, "A1"), Value::number(42.0));
    assert_eq!(
        report.evaluated,
        vec![CellKey {
            sheet: s1,
            addr: at("A1")
        }]
    );
}

#[test]
fn rename_sheet_re_resolves_both_names_and_recalculates_only_affected_formulas() {
    let mut wb = Workbook::new();
    let s1 = wb.find("Sheet1").unwrap();
    let costs = add_sheet(&mut wb, "Costs");
    let other = add_sheet(&mut wb, "Other");
    put(&mut wb, costs, "B2", number(10.0));
    put(&mut wb, other, "A1", number(1.0));
    put(&mut wb, s1, "A1", formula("Ledger!B2*2"));
    put(&mut wb, s1, "A2", formula("Other!A1+1"));
    let (mut book, _) = CalcBook::from_workbook(wb);
    assert_eq!(value_at(&book, s1, "A1"), Value::Error(ErrorKind::Ref));

    let report = book.rename_sheet(costs, "Ledger").unwrap();
    assert_eq!(value_at(&book, s1, "A1"), Value::number(20.0));
    assert_eq!(value_at(&book, s1, "A2"), Value::number(2.0));
    assert_eq!(
        report.evaluated,
        vec![CellKey {
            sheet: s1,
            addr: at("A1")
        }]
    );

    book.rename_sheet(costs, "Costs").unwrap();
    assert_eq!(value_at(&book, s1, "A1"), Value::Error(ErrorKind::Ref));
}

#[test]
fn remove_sheet_turns_references_into_ref_and_drops_its_formulas() {
    let mut wb = Workbook::new();
    let s1 = wb.find("Sheet1").unwrap();
    let costs = add_sheet(&mut wb, "Costs");
    put(&mut wb, costs, "B2", number(10.0));
    put(&mut wb, costs, "C1", formula("B2+1"));
    put(&mut wb, s1, "A1", formula("Costs!B2*2"));
    let (mut book, _) = CalcBook::from_workbook(wb);
    assert_eq!(value_at(&book, s1, "A1"), Value::number(20.0));

    let report = book.remove_sheet(costs).unwrap();
    assert_eq!(value_at(&book, s1, "A1"), Value::Error(ErrorKind::Ref));
    assert_eq!(
        report.evaluated,
        vec![CellKey {
            sheet: s1,
            addr: at("A1")
        }]
    );
    assert!(
        book.graph()
            .precedents(CellKey {
                sheet: costs,
                addr: at("C1")
            })
            .is_none()
    );
}

#[test]
fn an_across_sheet_range_gains_a_sheet_added_between_its_ends() {
    let mut wb = Workbook::new();
    let jan = wb.find("Sheet1").unwrap();
    wb.set_name(jan, "Jan").unwrap();
    let mar = add_sheet(&mut wb, "Mar");
    let total = add_sheet(&mut wb, "Total");
    put(&mut wb, jan, "B2", number(1.0));
    put(&mut wb, mar, "B2", number(3.0));
    put(&mut wb, total, "A1", formula("SUM(Jan:Mar!B2)"));
    let (mut book, _) = CalcBook::from_workbook(wb);
    assert_eq!(value_at(&book, total, "A1"), Value::number(4.0));

    let feb = SheetId(10);
    let mut sheet = Worksheet::new(feb, "Feb");
    sheet.cells.set_content(at("B2"), Some(number(100.0)));
    book.add_sheet(1, sheet).unwrap();
    assert_eq!(value_at(&book, total, "A1"), Value::number(104.0));
}
