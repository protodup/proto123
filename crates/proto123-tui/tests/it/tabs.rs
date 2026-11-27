//! The sheet tab bar: window selection, labels, drawn targets, and the non-color active cue
//! (Spec 002 FR-006..FR-008, data-model "Tab bar layout").

use proto123_engine::{Command, Document, HostKind, Session, SheetHit};
use proto123_model::{Workbook, Worksheet};
use proto123_theme::{GlyphSet, ThemeId, for_id, high_contrast};
use proto123_tui::{EdgeDir, HitTarget, LayoutMap, TabWindow, render, tab_label, tab_window};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

const SCREEN: Rect = Rect::new(0, 0, 80, 24);
/// The status row, where the tab bar lives.
const BAR_Y: u16 = 23;

fn session_named(names: &[&str], theme: ThemeId) -> Session {
    let mut wb = Workbook::new();
    wb.set_name(wb.sheets()[0].id, names[0]).unwrap();
    for name in &names[1..] {
        let id = wb.alloc_id();
        wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, *name))
            .unwrap();
    }
    let mut s = Session::new(for_id(theme), HostKind::Native);
    s.replace_workbook(wb, Document::new());
    s.dispatch(Command::SessionResize { cols: 80, rows: 22 });
    s
}

fn draw(s: &Session, area: Rect) -> (Buffer, LayoutMap) {
    let mut buf = Buffer::empty(area);
    let map = render(s, area, &mut buf);
    (buf, map)
}

fn row_text(buf: &Buffer, y: u16) -> String {
    let area = *buf.area();
    (0..area.width)
        .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_owned()))
        .collect()
}

fn rect_of(map: &LayoutMap, target: HitTarget) -> Rect {
    map.entries()
        .iter()
        .find(|(_, t)| *t == target)
        .map(|(r, _)| *r)
        .unwrap_or_else(|| panic!("no drawn rect for {target:?}"))
}

#[test]
fn window_starts_at_tab_zero_when_everything_through_the_active_tab_fits() {
    let names = ["Sheet1", "Two", "Three"];
    assert_eq!(
        tab_window(&names, 1, 60),
        TabWindow {
            first: 0,
            last: 2,
            left_marker: false,
            right_marker: false,
        }
    );
}

#[test]
fn window_grows_outward_from_the_active_tab_when_tabs_do_not_fit() {
    // Each tab is its five-cell name plus two cells of brackets or padding: seven cells each.
    let names: Vec<String> = (1..=10).map(|n| format!("Tab{n:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    // Active is Tab07 (index 6). Growing right then left, five tabs plus markers fit in 30.
    assert_eq!(
        tab_window(&refs, 6, 30),
        TabWindow {
            first: 5,
            last: 8,
            left_marker: true,
            right_marker: true,
        }
    );
}

#[test]
fn markers_appear_only_on_sides_with_hidden_tabs() {
    let names: Vec<String> = (1..=10).map(|n| format!("Tab{n:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let last = tab_window(&refs, 9, 30);
    assert!(last.left_marker && !last.right_marker);
    assert_eq!(last.last, 9);
    let first = tab_window(&refs, 0, 30);
    assert!(!first.left_marker && first.right_marker);
    assert_eq!(first.first, 0);
}

#[test]
fn names_over_twenty_four_cells_are_cut_to_twenty_three_and_an_ellipsis() {
    let long = "a".repeat(30);
    let box_label = tab_label(&long, GlyphSet::Box);
    assert_eq!(box_label.chars().count(), 24);
    assert!(box_label.ends_with('…'));
    let ascii_label = tab_label(&long, GlyphSet::Ascii);
    assert_eq!(ascii_label.chars().count(), 24);
    assert!(ascii_label.ends_with('~'));
    assert_eq!(tab_label("Costs", GlyphSet::Box), "Costs");
}

#[test]
fn layout_map_has_a_target_for_each_drawn_tab_the_add_button_and_markers() {
    let s = session_named(&["Sheet1", "Two"], ThemeId::HighContrast);
    let (buf, map) = draw(&s, SCREEN);
    let second = rect_of(&map, HitTarget::SheetTab(1));
    assert_eq!(second.y, BAR_Y);
    let drawn: String = (second.x..second.x + second.width)
        .map(|x| buf.cell((x, BAR_Y)).unwrap().symbol().to_owned())
        .collect();
    assert_eq!(drawn, " Two ");

    let add = rect_of(&map, HitTarget::AddSheet);
    let add_text: String = (add.x..add.x + add.width)
        .map(|x| buf.cell((x, BAR_Y)).unwrap().symbol().to_owned())
        .collect();
    assert_eq!(add_text, "[+]");
    assert_eq!(
        add.x,
        second.x + second.width + 1,
        "[+] follows a one-cell gap"
    );
    assert!(row_text(&buf, BAR_Y).starts_with("[Sheet1] Two  [+]"));
}

#[test]
fn a_right_marker_is_drawn_and_targets_the_hidden_side() {
    let names: Vec<String> = (1..=30).map(|n| format!("Sheet{n:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut wb = Workbook::new();
    wb.set_name(wb.sheets()[0].id, refs[0]).unwrap();
    for name in &refs[1..] {
        let id = wb.alloc_id();
        wb.insert_sheet(wb.sheets().len(), Worksheet::new(id, *name))
            .unwrap();
    }
    let mut s = Session::new(high_contrast(), HostKind::Native);
    s.replace_workbook(wb, Document::new());
    s.dispatch(Command::SessionResize { cols: 80, rows: 22 });
    let (buf, map) = draw(&s, SCREEN);
    let marker = rect_of(&map, HitTarget::TabMarker(EdgeDir::Right));
    assert_eq!(buf.cell((marker.x, BAR_Y)).unwrap().symbol(), ">");
    assert!(
        map.entries()
            .iter()
            .all(|(_, t)| *t != HitTarget::TabMarker(EdgeDir::Left)),
        "the first tab is visible, so no left marker"
    );
}

#[test]
fn the_active_tab_is_marked_with_brackets_and_its_own_colors() {
    let s = session_named(&["Sheet1", "Two"], ThemeId::Mono);
    let (buf, map) = draw(&s, SCREEN);
    let active = rect_of(&map, HitTarget::SheetTab(0));
    let text: String = (active.x..active.x + active.width)
        .map(|x| buf.cell((x, BAR_Y)).unwrap().symbol().to_owned())
        .collect();
    assert_eq!(text, "[Sheet1]");
    let tokens = for_id(ThemeId::Mono).tokens;
    let cell = buf.cell((active.x, BAR_Y)).unwrap();
    assert_eq!(cell.bg, proto123_theme_color(tokens.tab_active.bg));
}

fn proto123_theme_color(c: proto123_theme::Color) -> ratatui::style::Color {
    match c {
        proto123_theme::Color::Rgb(r, g, b) => ratatui::style::Color::Rgb(r, g, b),
        proto123_theme::Color::Ansi16(_) => ratatui::style::Color::Reset,
    }
}

#[test]
fn hover_highlights_a_tab_and_the_add_button() {
    let mut s = session_named(&["Sheet1", "Two"], ThemeId::HighContrast);
    let tokens = high_contrast().tokens;
    s.dispatch(Command::SheetHover(Some(SheetHit::Tab(1))));
    let (buf, map) = draw(&s, SCREEN);
    let tab = rect_of(&map, HitTarget::SheetTab(1));
    let hover_bg = proto123_theme_color(tokens.tab_hover.bg);
    assert_eq!(buf.cell((tab.x, BAR_Y)).unwrap().bg, hover_bg);

    s.dispatch(Command::SheetHover(Some(SheetHit::Add)));
    let (buf, map) = draw(&s, SCREEN);
    let add = rect_of(&map, HitTarget::AddSheet);
    assert_eq!(buf.cell((add.x, BAR_Y)).unwrap().bg, hover_bg);
}
