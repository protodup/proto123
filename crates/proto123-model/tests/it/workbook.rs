use proto123_coord::SheetId;
use proto123_model::{ColWidth, MAX_SHEETS, NameRule, Workbook, WorkbookError, Worksheet};

fn names(wb: &Workbook) -> Vec<String> {
    wb.sheets().iter().map(|s| s.name.clone()).collect()
}

/// A missing sheet maps to an id no sheet has, so the assertion that uses it fails.
fn id_of(wb: &Workbook, name: &str) -> SheetId {
    wb.find(name).unwrap_or(SheetId(u32::MAX))
}

#[test]
fn check_new_name_reports_each_rule() {
    let wb = Workbook::new();
    assert_eq!(wb.check_new_name("", None), Err(NameRule::Empty));
    let long = "a".repeat(101);
    assert_eq!(wb.check_new_name(&long, None), Err(NameRule::TooLong));
    assert_eq!(wb.check_new_name("sheet1", None), Err(NameRule::Duplicate));
    for c in ['[', ']', '*', '?', ':', '/', '\\'] {
        let name = format!("a{c}b");
        assert_eq!(
            wb.check_new_name(&name, None),
            Err(NameRule::ForbiddenChar(c))
        );
    }
    assert_eq!(wb.check_new_name("'x", None), Err(NameRule::QuoteAtEdge));
    assert_eq!(wb.check_new_name("x'", None), Err(NameRule::QuoteAtEdge));
}

#[test]
fn check_new_name_counts_code_points_and_accepts_the_old_name() {
    let wb = Workbook::new();
    let hundred = "é".repeat(100);
    assert_eq!(wb.check_new_name(&hundred, None), Ok(()));
    let sheet1 = id_of(&wb, "Sheet1");
    assert_eq!(wb.check_new_name("Sheet1", Some(sheet1)), Ok(()));
}

#[test]
fn find_ignores_case() {
    let wb = Workbook::new();
    assert_eq!(wb.find("SHEET1"), Some(id_of(&wb, "Sheet1")));
    assert_eq!(wb.find("missing"), None);
}

#[test]
fn next_default_name_picks_the_smallest_unused_number() {
    let mut wb = Workbook::new();
    assert_eq!(wb.next_default_name(), "Sheet2");
    let id = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(id, "Sheet3")).unwrap();
    assert_eq!(wb.next_default_name(), "Sheet2");
    let id = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(id, "sheet2")).unwrap();
    assert_eq!(wb.next_default_name(), "Sheet4");
}

#[test]
fn span_returns_tab_order_for_reversed_ends() {
    let mut wb = Workbook::new();
    let a = id_of(&wb, "Sheet1");
    let id = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(id, "B")).unwrap();
    let id = wb.alloc_id();
    wb.insert_sheet(2, Worksheet::new(id, "C")).unwrap();
    let c = id_of(&wb, "C");
    let b = id_of(&wb, "B");
    assert_eq!(wb.span(c, a), Some(vec![a, b, c]));
    assert_eq!(wb.span(a, c), Some(vec![a, b, c]));
    assert_eq!(wb.span(a, SheetId(999)), None);
}

#[test]
fn ids_are_never_reused_after_remove() {
    let mut wb = Workbook::new();
    let first = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(first, "Extra")).unwrap();
    wb.remove_sheet(first).unwrap();
    let second = wb.alloc_id();
    assert_ne!(first, second);
}

#[test]
fn the_last_sheet_cannot_be_removed() {
    let mut wb = Workbook::new();
    let only = id_of(&wb, "Sheet1");
    assert_eq!(wb.remove_sheet(only), Err(WorkbookError::LastSheet));
    assert_eq!(names(&wb), vec!["Sheet1".to_string()]);
}

#[test]
fn more_than_256_sheets_are_refused() {
    let mut wb = Workbook::new();
    for _ in 1..MAX_SHEETS {
        let id = wb.alloc_id();
        let name = format!("S{}", id.0);
        wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, name))
            .unwrap();
    }
    assert_eq!(wb.sheets().len(), MAX_SHEETS);
    let id = wb.alloc_id();
    assert_eq!(
        wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, "Overflow")),
        Err(WorkbookError::TooManySheets)
    );
}

#[test]
fn set_name_checks_the_rules_and_keeps_the_old_name_on_failure() {
    let mut wb = Workbook::new();
    let id = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(id, "Other")).unwrap();
    let sheet1 = id_of(&wb, "Sheet1");
    assert_eq!(
        wb.set_name(sheet1, "other"),
        Err(WorkbookError::Name(NameRule::Duplicate))
    );
    assert_eq!(wb.set_name(sheet1, "Main"), Ok(()));
    assert_eq!(names(&wb), vec!["Main".to_string(), "Other".to_string()]);
}

#[test]
fn populated_counts_cells_on_every_sheet() {
    use proto123_coord::CellAddr;
    use proto123_model::CellContent;
    let mut wb = Workbook::new();
    let sheet1 = id_of(&wb, "Sheet1");
    let id = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(id, "Two")).unwrap();
    let addr = CellAddr::new(0, 0).unwrap();
    wb.sheet_mut(sheet1)
        .unwrap()
        .cells
        .set_content(addr, Some(CellContent::Number(1.0)));
    wb.sheet_mut(id)
        .unwrap()
        .cells
        .set_content(addr, Some(CellContent::Number(2.0)));
    assert_eq!(wb.populated(), 2);
    assert!(!wb.is_empty());
}

#[test]
fn col_width_accepts_odf_lengths_and_rejects_the_rest() {
    assert!(ColWidth::parse("0.889in").is_some());
    assert!(ColWidth::parse("2cm").is_some());
    assert!(ColWidth::parse("12px").is_some());
    assert!(ColWidth::parse("1e2in").is_none());
    assert!(ColWidth::parse("-1cm").is_none());
    assert!(ColWidth::parse("3em").is_none());
}
