use crate::common::{addr, session, type_keys};
use proto123_coord::SheetId;
use proto123_engine::{Command, Document, Mode, Session, Then};
use proto123_model::{Workbook, Worksheet};
use proto123_value::Value;

/// A session over two sheets: `Sheet1` (id 0, active) and `Two` (id 1).
fn two_sheets() -> Session {
    let mut wb = Workbook::new();
    let id = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(id, "Two"))
        .expect("second sheet fits");
    let mut s = session();
    s.replace_workbook(wb, Document::new());
    s
}

const SECOND: SheetId = SheetId(1);

#[test]
fn switching_restores_each_sheets_own_cursor() {
    let mut s = two_sheets();
    s.dispatch(Command::NavSelectCell(addr("C3")));
    assert!(s.switch_sheet(SECOND));
    assert_eq!(s.active_sheet(), SECOND);
    assert_eq!(s.active(), addr("A1"), "a sheet never shown starts at A1");

    s.dispatch(Command::NavSelectCell(addr("B2")));
    assert!(s.switch_sheet(SheetId(0)));
    assert_eq!(s.active(), addr("C3"));
    assert!(s.switch_sheet(SECOND));
    assert_eq!(s.active(), addr("B2"));
}

#[test]
fn entry_lands_on_the_active_sheet_only() {
    let mut s = two_sheets();
    s.switch_sheet(SECOND);
    type_keys(&mut s, "7");
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    assert_eq!(s.calc().value(SECOND, addr("A1")), Value::Number(7.0));
    assert_eq!(s.calc().value(SheetId(0), addr("A1")), Value::Empty);
}

#[test]
fn switching_is_refused_while_an_entry_is_open_and_changes_nothing() {
    let mut s = two_sheets();
    s.dispatch(Command::NavSelectCell(addr("B2")));
    type_keys(&mut s, "x");
    assert_eq!(s.mode(), Mode::Label);
    assert!(!s.switch_sheet(SECOND));
    assert_eq!(s.active_sheet(), SheetId(0));
    assert_eq!(s.active(), addr("B2"));
}

#[test]
fn switching_to_the_active_or_an_unknown_sheet_is_a_no_op() {
    let mut s = two_sheets();
    assert!(!s.switch_sheet(SheetId(0)));
    assert!(!s.switch_sheet(SheetId(99)));
    assert_eq!(s.active_sheet(), SheetId(0));
}
