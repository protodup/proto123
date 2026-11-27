use proto123_engine::{Command, HostKind, Session, Then};
use proto123_theme::high_contrast;
use proto123_tui::render;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

fn row_text(s: &Session, y: u16) -> String {
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    render(s, area, &mut buf);
    (0..80)
        .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_owned()))
        .collect()
}

fn session_with(label: &str, at_col: u16) -> Session {
    let mut s = Session::new(high_contrast(), HostKind::Native);
    s.dispatch(Command::SessionResize { cols: 8, rows: 20 });
    for _ in 0..at_col {
        s.dispatch(Command::NavMoveRelative { dcol: 1, drow: 0 });
    }
    s.dispatch(Command::CellBeginEntry('\''));
    for c in label.chars() {
        s.dispatch(Command::CellEditInput(c));
    }
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    s
}

#[test]
fn long_label_spills_over_empty_neighbours() {
    let s = session_with("Quarterly total", 0);
    assert!(
        row_text(&s, 3).contains("Quarterly total"),
        "{}",
        row_text(&s, 3)
    );
}

#[test]
fn long_label_is_cut_at_the_first_non_empty_neighbour() {
    let mut s = session_with("Quarterly total", 0);
    s.dispatch(Command::NavMoveRelative { dcol: 1, drow: 0 });
    s.dispatch(Command::CellBeginEntry('X'));
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    let text = row_text(&s, 3);
    assert!(text.contains("Quarter"), "{text}");
    assert!(!text.contains("Quarterly total"), "{text}");
}

#[test]
fn oversized_number_never_shows_truncated_digits() {
    let mut s = Session::new(high_contrast(), HostKind::Native);
    s.dispatch(Command::SessionResize { cols: 8, rows: 20 });
    s.dispatch(Command::CellBeginEntry('1'));
    for c in "23456789012".chars() {
        s.dispatch(Command::CellEditInput(c));
    }
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    let text = row_text(&s, 3);
    assert!(text.contains("1.235E+11"), "{text}");
}

#[test]
fn error_tokens_use_the_error_token_colour_and_the_error_status_too() {
    let mut s = Session::new(high_contrast(), HostKind::Native);
    s.dispatch(Command::SessionResize { cols: 8, rows: 20 });
    s.dispatch(Command::CellBeginEntry('='));
    for c in "10/B1".chars() {
        s.dispatch(Command::CellEditInput(c));
    }
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    s.dispatch(Command::NavMoveRelative { dcol: 1, drow: 0 });
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    render(&s, area, &mut buf);
    // "#DIV/0!" is right-aligned in A1's 9 columns: starts at x = 5 + 2.
    let cell = buf.cell((7, 3)).expect("A1 drawn");
    assert_eq!(cell.symbol(), "#");
    assert_eq!(
        cell.fg,
        ratatui::style::Color::Rgb(255, 255, 0),
        "error token colour"
    );

    // A syntax error puts the error status in the error token colour as well.
    s.dispatch(Command::CellBeginEntry('='));
    s.dispatch(Command::CellEditInput('('));
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    let mut buf = Buffer::empty(area);
    render(&s, area, &mut buf);
    // The status message follows the sheet tab bar on the same row, so find its first column.
    let message = s.status().expect("status set").message();
    let row: String = (0..80)
        .map(|x| buf.cell((x, 23)).expect("status row").symbol().to_owned())
        .collect();
    let x = row
        .find(&message)
        .expect("status message drawn on the status row");
    let status = buf
        .cell((u16::try_from(x).unwrap(), 23))
        .expect("status drawn");
    assert_eq!(
        status.fg,
        ratatui::style::Color::Rgb(255, 255, 0),
        "error status colour"
    );
}

fn one_cell(content: proto123_model::CellContent) -> Session {
    use proto123_engine::Document;
    use proto123_model::Workbook;
    let mut wb = Workbook::new();
    if let Some(sheet) = wb.sheet_mut(proto123_coord::SheetId(0)) {
        sheet
            .cells
            .set_content(proto123_coord::CellAddr::ORIGIN, Some(content));
    }
    let mut s = Session::new(high_contrast(), HostKind::Native);
    s.dispatch(Command::SessionResize { cols: 8, rows: 20 });
    s.replace_workbook(wb, Document::new());
    s
}

#[test]
fn control_characters_in_a_label_draw_as_spaces() {
    // Tabs cannot be typed into a cell (they are refused at entry), but a label read from a file
    // may hold one; it must still draw as a space.
    let s = one_cell(proto123_model::CellContent::Label {
        text: "a\tb".to_owned(),
        align: proto123_model::Alignment::Left,
        prefix: None,
    });
    let text = row_text(&s, 3);
    assert!(text.contains("a b"), "{text}");
    assert!(!text.contains('\t'), "{text:?}");
}

#[test]
fn a_boolean_result_shows_true_or_false() {
    let s = one_cell(proto123_model::CellContent::Bool(true));
    assert!(row_text(&s, 3).contains("TRUE"), "{}", row_text(&s, 3));
}

#[test]
fn a_typed_date_shows_its_grid_text_and_the_control_line_tag() {
    use proto123_model::CellContent;
    use proto123_value::{NumKind, TypedNumber, format_iso_date, format_short_date};
    let serial = 46_000.0;
    let typed = TypedNumber::new(NumKind::Date, serial).expect("finite date");
    let s = one_cell(CellContent::Typed(typed));
    let grid = format_short_date(serial).expect("in range");
    assert!(row_text(&s, 3).contains(&grid), "{}", row_text(&s, 3));
    let control = row_text(&s, 0);
    assert!(control.contains("(D)"), "{control}");
    assert!(
        control.contains(&format_iso_date(serial).expect("in range")),
        "{control}"
    );
}

#[test]
fn a_protected_formula_shows_name_error_and_its_original_text_in_the_formula_bar() {
    use proto123_formula::ProtectedFormula;
    use proto123_model::CellContent;
    let source = "of:=VLOOKUP(A1;B1:C2;2;0)".to_owned();
    let protected = ProtectedFormula::new(source).expect("of: source");
    let s = one_cell(CellContent::Protected(protected));
    assert!(row_text(&s, 3).contains("#NAME?"), "{}", row_text(&s, 3));
    assert!(
        row_text(&s, 0).contains("=VLOOKUP(A1;B1:C2;2;0)"),
        "{}",
        row_text(&s, 0)
    );
}
