use crate::common::{addr, enter, session, type_keys};
use proto123_coord::SheetId;
use proto123_engine::{CaretKey, Command, Document, Mode, Session, StringKey, Then};
use proto123_model::{CellContent, Workbook, Worksheet};
use proto123_value::{ErrorKind, Value};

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

/// Every sheet name in tab order.
fn names(s: &Session) -> Vec<String> {
    s.calc()
        .workbook()
        .sheets()
        .iter()
        .map(|ws| ws.name.clone())
        .collect()
}

/// A session over the named sheets, in order; the first one is active.
fn sheets_named(list: &[&str]) -> Session {
    let mut wb = Workbook::new();
    wb.set_name(wb.sheets()[0].id, list[0]).unwrap();
    for name in &list[1..] {
        let id = wb.alloc_id();
        wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, *name))
            .unwrap();
    }
    let mut s = session();
    s.replace_workbook(wb, Document::new());
    s
}

/// Opens the rename prompt for the active sheet and types `name` over the prefilled text.
fn rename_active(s: &mut Session, name: &str) {
    s.dispatch(Command::SheetRename);
    let len = s.prompt().map_or(0, |p| p.text().chars().count());
    for _ in 0..len {
        s.dispatch(Command::PromptCaret(CaretKey::Backspace));
    }
    for c in name.chars() {
        s.dispatch(Command::PromptInput(c));
    }
    s.dispatch(Command::PromptSubmit);
}

/// The formula text stored in `sheet`'s `cell`, or `None` when it holds no formula.
fn formula_text(s: &Session, sheet: SheetId, cell: &str) -> Option<String> {
    match s.calc().content(sheet, addr(cell))? {
        CellContent::Formula(f) => Some(f.canonical.clone()),
        _ => None,
    }
}

fn prompt_status(s: &Session) -> StringKey {
    s.status().expect("a status is set").key
}

#[test]
fn add_names_the_smallest_unused_sheet_appends_and_activates_it() {
    let mut s = sheets_named(&["Sheet1", "Sheet3"]);
    s.dispatch(Command::SheetAdd);
    assert_eq!(names(&s), ["Sheet1", "Sheet3", "Sheet2"]);
    assert_eq!(s.active_sheet(), s.calc().workbook().sheets()[2].id);
}

#[test]
fn add_is_refused_at_the_sheet_limit_with_no_change() {
    let mut wb = Workbook::new();
    while wb.sheets().len() < proto123_model::MAX_SHEETS {
        let id = wb.alloc_id();
        wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, format!("S{id:?}")))
            .unwrap();
    }
    let mut s = session();
    s.replace_workbook(wb, Document::new());
    let before = s.calc().workbook().sheets().len();
    s.dispatch(Command::SheetAdd);
    assert_eq!(s.calc().workbook().sheets().len(), before);
    assert_eq!(prompt_status(&s), StringKey::DiagSheetLimit);
    assert!(!s.can_undo());
}

#[test]
fn next_and_previous_stop_at_the_ends_and_select_jumps_to_an_index() {
    let mut s = sheets_named(&["A", "B", "C"]);
    let ids: Vec<SheetId> = s.calc().workbook().sheets().iter().map(|w| w.id).collect();
    s.dispatch(Command::SheetPrevious);
    assert_eq!(
        s.active_sheet(),
        ids[0],
        "previous at the first sheet stays"
    );
    s.dispatch(Command::SheetNext);
    s.dispatch(Command::SheetNext);
    s.dispatch(Command::SheetNext);
    assert_eq!(s.active_sheet(), ids[2], "next at the last sheet stays");
    s.dispatch(Command::SheetSelect(1));
    assert_eq!(s.active_sheet(), ids[1]);
    assert_eq!(s.sheet_position(), (2, 3));
}

#[test]
fn switching_announces_the_sheet_position() {
    let mut s = sheets_named(&["Sheet1", "Costs", "Other"]);
    let outcome = s.dispatch(Command::SheetNext);
    assert!(
        outcome
            .announce
            .as_deref()
            .is_some_and(|a| a.contains("Costs, sheet 2 of 3")),
        "got {:?}",
        outcome.announce
    );
}

#[test]
fn each_sheet_restores_its_own_cursor_selection_and_scroll() {
    let mut s = sheets_named(&["Sheet1", "Two"]);
    s.dispatch(Command::NavSelectCell(addr("C3")));
    s.dispatch(Command::NavExtendSelection(addr("D5")));
    s.dispatch(Command::SheetNext);
    s.dispatch(Command::NavSelectCell(addr("B2")));
    s.dispatch(Command::SheetPrevious);
    assert_eq!(s.active(), addr("D5"));
    assert_eq!(s.anchor(), Some(addr("C3")));
    s.dispatch(Command::SheetNext);
    assert_eq!(s.active(), addr("B2"));
    assert_eq!(s.anchor(), None);
}

#[test]
fn rename_prompt_is_prefilled_with_the_current_name() {
    let mut s = sheets_named(&["Costs"]);
    s.dispatch(Command::SheetRename);
    assert_eq!(s.mode(), Mode::Dialog);
    assert_eq!(
        s.prompt().map(|p| p.text().to_owned()),
        Some("Costs".to_owned())
    );
}

#[test]
fn each_name_rule_keeps_the_prompt_open_with_its_diagnostic() {
    let cases = [
        ("", StringKey::DiagSheetNameEmpty),
        ("a/b", StringKey::DiagSheetNameForbiddenChar),
        ("'quoted", StringKey::DiagSheetNameQuoteAtEdge),
        ("TWO", StringKey::DiagSheetNameDuplicate),
        (&"x".repeat(101), StringKey::DiagSheetNameTooLong),
    ];
    for (name, key) in cases {
        let mut s = sheets_named(&["Sheet1", "Two"]);
        rename_active(&mut s, name);
        assert_eq!(s.mode(), Mode::Dialog, "prompt stays open for {name:?}");
        assert_eq!(prompt_status(&s), key, "diagnostic for {name:?}");
        assert_eq!(names(&s)[0], "Sheet1");
    }
}

#[test]
fn an_unchanged_name_closes_the_prompt_with_no_undo_step() {
    let mut s = sheets_named(&["Costs"]);
    rename_active(&mut s, "Costs");
    assert_eq!(s.mode(), Mode::Ready);
    assert!(!s.can_undo());
}

#[test]
fn rename_rewrites_formulas_on_every_sheet_and_keeps_values() {
    let mut s = sheets_named(&["Sheet1", "Costs 2026"]);
    s.dispatch(Command::SheetNext);
    type_keys(&mut s, "7");
    enter(&mut s);
    s.dispatch(Command::SheetPrevious);
    s.dispatch(Command::NavSelectCell(addr("A1")));
    type_keys(&mut s, "='Costs 2026'!A1*2");
    enter(&mut s);
    let s1 = s.active_sheet();
    assert_eq!(s.calc().value(s1, addr("A1")), Value::number(14.0));

    s.dispatch(Command::SheetNext);
    rename_active(&mut s, "Costs");
    assert_eq!(prompt_status(&s), StringKey::StatusSheetRenamed);
    assert_eq!(formula_text(&s, s1, "A1").as_deref(), Some("=Costs!A1*2"));
    assert_eq!(s.calc().value(s1, addr("A1")), Value::number(14.0));
}

#[test]
fn a_formula_naming_a_missing_sheet_recovers_when_it_is_added() {
    let mut s = sheets_named(&["Sheet1"]);
    s.dispatch(Command::NavSelectCell(addr("A1")));
    type_keys(&mut s, "=Missing!A1");
    enter(&mut s);
    let s1 = s.active_sheet();
    assert_eq!(s.calc().value(s1, addr("A1")), Value::Error(ErrorKind::Ref));

    s.dispatch(Command::SheetAdd);
    rename_active(&mut s, "Missing");
    s.dispatch(Command::NavSelectCell(addr("A1")));
    s.dispatch(Command::SheetPrevious);
    assert_eq!(s.calc().value(s1, addr("A1")), Value::Number(0.0));
}

#[test]
fn undo_and_redo_of_add_keep_the_same_sheet_id() {
    let mut s = sheets_named(&["Sheet1"]);
    s.dispatch(Command::SheetAdd);
    let added = s.active_sheet();
    s.dispatch(Command::EditUndo);
    assert_eq!(names(&s), ["Sheet1"]);
    s.dispatch(Command::EditRedo);
    assert_eq!(names(&s), ["Sheet1", "Sheet2"]);
    assert_eq!(s.calc().workbook().sheets()[1].id, added);
}

#[test]
fn undo_and_redo_of_rename_restore_the_name_and_every_formula() {
    let mut s = sheets_named(&["Sheet1", "Costs"]);
    let costs = s.calc().workbook().sheets()[1].id;
    let s1 = s.calc().workbook().sheets()[0].id;
    s.dispatch(Command::SheetSelect(0));
    s.dispatch(Command::NavSelectCell(addr("A1")));
    type_keys(&mut s, "=Costs!B2+1");
    enter(&mut s);
    let _ = costs;

    s.dispatch(Command::SheetSelect(1));
    rename_active(&mut s, "Ledger");
    assert_eq!(formula_text(&s, s1, "A1").as_deref(), Some("=Ledger!B2+1"));

    s.dispatch(Command::EditUndo);
    assert_eq!(names(&s)[1], "Costs");
    assert_eq!(formula_text(&s, s1, "A1").as_deref(), Some("=Costs!B2+1"));

    s.dispatch(Command::EditRedo);
    assert_eq!(names(&s)[1], "Ledger");
    assert_eq!(formula_text(&s, s1, "A1").as_deref(), Some("=Ledger!B2+1"));
}

#[test]
fn undoing_an_add_while_it_is_active_switches_to_the_sheet_before_it() {
    let mut s = sheets_named(&["Sheet1", "Two"]);
    s.dispatch(Command::SheetAdd);
    let added = s.active_sheet();
    s.dispatch(Command::EditUndo);
    assert_ne!(s.active_sheet(), added);
    assert_eq!(s.active_sheet(), s.calc().workbook().sheets()[1].id);
}

#[test]
fn switching_creates_no_undo_step() {
    let mut s = sheets_named(&["Sheet1", "Two"]);
    s.dispatch(Command::NavSelectCell(addr("B2")));
    type_keys(&mut s, "5");
    enter(&mut s);
    s.dispatch(Command::SheetNext);
    s.dispatch(Command::SheetPrevious);
    s.dispatch(Command::EditUndo);
    assert_eq!(s.calc().value(s.active_sheet(), addr("B2")), Value::Empty);
}

#[test]
fn a_reversed_across_sheet_span_commits_in_tab_order() {
    let mut s = sheets_named(&["Jan", "Feb", "Mar"]);
    s.dispatch(Command::NavSelectCell(addr("A1")));
    type_keys(&mut s, "=SUM(Mar:Jan!B2)");
    enter(&mut s);
    assert_eq!(
        formula_text(&s, s.active_sheet(), "A1").as_deref(),
        Some("=SUM(Jan:Mar!B2)")
    );
}

#[test]
fn add_and_rename_are_announced() {
    let mut s = sheets_named(&["Sheet1"]);
    let added = s.dispatch(Command::SheetAdd).announce.unwrap_or_default();
    assert!(added.contains("Added Sheet2, sheet 2 of 2"), "got {added}");
    s.dispatch(Command::SheetSelect(0));
    let renamed = {
        rename_active(&mut s, "Costs");
        s.status().map(|st| st.message()).unwrap_or_default()
    };
    assert!(renamed.contains("Costs"), "got {renamed}");
}
