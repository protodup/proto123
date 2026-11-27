use proto123_coord::{CellAddr, RefAddr};
use proto123_engine::{CaretKey, Command, HostKind, Session, Then};
use proto123_theme::{GridMetrics, high_contrast};
use proto123_tui::{InputMapper, Key, Mods, RawEvent, RawKind, render};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

fn key(k: Key) -> RawKind {
    RawKind::Key {
        key: k,
        mods: Mods::default(),
    }
}

fn event(kind: RawKind) -> RawEvent {
    RawEvent { t_ms: 0, kind }
}

fn ready_session() -> (Session, proto123_tui::LayoutMap) {
    let mut s = Session::new(high_contrast(), HostKind::Native);
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let resize = mapper.map(
        event(RawKind::Resize { cols: 80, rows: 24 }),
        &proto123_tui::LayoutMap::default(),
        &s,
    );
    for c in resize {
        s.dispatch(c);
    }
    let map = render(&s, area, &mut buf);
    (s, map)
}

#[test]
fn arrows_map_to_relative_moves_in_ready() {
    let (s, map) = ready_session();
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let cmds = mapper.map(event(key(Key::Right)), &map, &s);
    assert_eq!(cmds, vec![Command::NavMoveRelative { dcol: 1, drow: 0 }]);
}

#[test]
fn ctrl_s_and_ctrl_o_save_and_open_from_ready() {
    let (s, map) = ready_session();
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    let press = |c: char| RawKind::Key {
        key: Key::Char(c),
        mods: ctrl,
    };
    assert_eq!(
        mapper.map(event(press('s')), &map, &s),
        vec![Command::FileSave]
    );
    assert_eq!(
        mapper.map(event(press('o')), &map, &s),
        vec![Command::FileOpen]
    );
}

#[test]
fn printable_key_starts_an_entry_and_enter_commits_downward() {
    let (mut s, map) = ready_session();
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    for c in mapper.map(event(key(Key::Char('5'))), &map, &s) {
        s.dispatch(c);
    }
    assert_eq!(s.mode(), proto123_engine::Mode::Value);
    let cmds = mapper.map(event(key(Key::Enter)), &map, &s);
    assert_eq!(
        cmds,
        vec![Command::CellCommitEdit(Then::Move { dcol: 0, drow: 1 })]
    );
}

#[test]
fn left_in_edit_is_a_caret_key_not_a_commit() {
    let (mut s, map) = ready_session();
    s.dispatch(Command::CellBeginEdit);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let cmds = mapper.map(event(key(Key::Left)), &map, &s);
    assert_eq!(cmds, vec![Command::CellEditCaret(CaretKey::Left)]);
}

#[test]
fn nothing_mutates_below_the_minimum_size() {
    let (s, _) = ready_session();
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let empty = proto123_tui::LayoutMap::default();
    assert!(
        mapper
            .map(event(key(Key::Char('1'))), &empty, &s)
            .is_empty()
    );
    assert!(mapper.map(event(key(Key::Right)), &empty, &s).is_empty());
}

#[test]
fn resize_passes_through_as_visible_grid_size() {
    let s = Session::new(high_contrast(), HostKind::Native);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let cmds = mapper.map(
        event(RawKind::Resize { cols: 80, rows: 24 }),
        &proto123_tui::LayoutMap::default(),
        &s,
    );
    assert_eq!(cmds, vec![Command::SessionResize { cols: 8, rows: 20 }]);
    let below = mapper.map(
        event(RawKind::Resize { cols: 79, rows: 24 }),
        &proto123_tui::LayoutMap::default(),
        &s,
    );
    assert!(below.is_empty());
}

#[test]
fn a1_lookup_helper_is_consistent() {
    assert_eq!(RefAddr::parse("A1").unwrap().addr, CellAddr::ORIGIN);
}

// Dialog prompts (Spec 002 T033): text-field caret clicks, Ok/Cancel and Yes/No buttons, the
// No default, and hover focus on every button (FR-015, FR-017, FR-019).

use proto123_engine::{Mode, Prompt, PromptButton, StringKey, TextKind, text};
use proto123_value::Value;

fn addr_of(s: &str) -> CellAddr {
    RefAddr::parse(s).unwrap().addr
}
use proto123_tui::{Button, HitTarget, LayoutMap, Pos};

fn draw(s: &Session) -> LayoutMap {
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    render(s, area, &mut buf)
}

/// Where the first hit target matching `want` is drawn.
fn rect_of(map: &LayoutMap, want: impl Fn(&HitTarget) -> bool) -> Rect {
    map.entries()
        .iter()
        .find(|(_, t)| want(t))
        .map(|(r, _)| *r)
        .expect("target drawn")
}

fn dialog_session() -> (Session, InputMapper) {
    let (s, _) = ready_session();
    (s, InputMapper::new(GridMetrics::DEFAULT))
}

fn pointer(mapper: &mut InputMapper, s: &mut Session, map: &LayoutMap, col: u16, row: u16) {
    let at = Pos::Cell { col, row };
    let down = mapper.map(
        event(RawKind::PointerDown {
            at,
            button: Button::Left,
            mods: Mods::default(),
        }),
        map,
        s,
    );
    for c in down {
        s.dispatch(c);
    }
    let up = mapper.map(
        event(RawKind::PointerUp {
            at,
            button: Button::Left,
            mods: Mods::default(),
        }),
        map,
        s,
    );
    for c in up {
        s.dispatch(c);
    }
}

fn hover(mapper: &mut InputMapper, s: &mut Session, map: &LayoutMap, col: u16, row: u16) {
    let cmds = mapper.map(
        event(RawKind::PointerMove {
            at: Pos::Cell { col, row },
            buttons_down: false,
            mods: Mods::default(),
        }),
        map,
        s,
    );
    for c in cmds {
        s.dispatch(c);
    }
}

fn button_rect(map: &LayoutMap, button: PromptButton) -> Rect {
    rect_of(map, |t| *t == HitTarget::PromptButton(button))
}

#[test]
fn a_click_in_a_text_field_puts_the_caret_under_it_clamped_to_the_text_end() {
    let (mut s, mut mapper) = dialog_session();
    s.dispatch(Command::PromptOpenText {
        kind: TextKind::SavePath,
        initial: "hello".to_owned(),
    });
    let map = draw(&s);
    let field = rect_of(&map, |t| matches!(t, HitTarget::PromptField { .. }));
    pointer(&mut mapper, &mut s, &map, field.x + 2, field.y);
    assert_eq!(s.prompt().map(Prompt::caret), Some(2));

    let map = draw(&s);
    pointer(&mut mapper, &mut s, &map, field.x + 40, field.y);
    assert_eq!(
        s.prompt().map(Prompt::caret),
        Some(5),
        "clamped to the text end"
    );
}

#[test]
fn ok_and_cancel_buttons_run_on_a_text_prompt() {
    let (mut s, mut mapper) = dialog_session();
    s.dispatch(Command::PromptOpenText {
        kind: TextKind::Url,
        initial: String::new(),
    });
    let map = draw(&s);
    let cancel = button_rect(&map, PromptButton::Cancel);
    pointer(&mut mapper, &mut s, &map, cancel.x, cancel.y);
    assert!(s.prompt().is_none());
    assert_eq!(s.mode(), Mode::Ready);

    s.dispatch(Command::PromptOpenText {
        kind: TextKind::Url,
        initial: String::new(),
    });
    let map = draw(&s);
    let ok = button_rect(&map, PromptButton::Ok);
    pointer(&mut mapper, &mut s, &map, ok.x, ok.y);
    // An empty address is refused with its reason, and the dialog stays open to correct it.
    assert!(
        s.prompt().is_some(),
        "the prompt stays open for a correction"
    );
    let status = s.status().expect("status shown").message();
    assert_eq!(status, text(StringKey::DiagUrlMalformed));
}

#[test]
fn enter_on_a_fresh_confirmation_does_not_discard_the_workbook() {
    let (mut s, mut mapper) = dialog_session();
    for c in mapper.map(event(key(Key::Char('1'))), &draw(&s), &s) {
        s.dispatch(c);
    }
    for c in mapper.map(event(key(Key::Enter)), &draw(&s), &s) {
        s.dispatch(c);
    }
    s.dispatch(Command::FileNewWorkbook);
    assert_eq!(
        s.prompt().and_then(Prompt::focus),
        Some(PromptButton::No),
        "every confirmation defaults to No"
    );
    for c in mapper.map(event(key(Key::Enter)), &draw(&s), &s) {
        s.dispatch(c);
    }
    assert!(s.prompt().is_none());
    assert_eq!(
        s.calc().value(s.active_sheet(), addr_of("A1")),
        Value::Number(1.0)
    );
}

#[test]
fn clicking_yes_on_the_confirmation_starts_a_new_workbook() {
    let (mut s, mut mapper) = dialog_session();
    s.dispatch(Command::CellBeginEntry('1'));
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    s.dispatch(Command::FileNewWorkbook);
    let map = draw(&s);
    let no = button_rect(&map, PromptButton::No);
    pointer(&mut mapper, &mut s, &map, no.x, no.y);
    assert!(s.prompt().is_none(), "No cancels");

    s.dispatch(Command::FileNewWorkbook);
    let map = draw(&s);
    let yes = button_rect(&map, PromptButton::Yes);
    pointer(&mut mapper, &mut s, &map, yes.x, yes.y);
    assert!(s.calc().workbook().is_empty());
    assert_eq!(s.mode(), Mode::Ready);
}

#[test]
fn hovering_each_button_focuses_it() {
    let (mut s, mut mapper) = dialog_session();
    s.dispatch(Command::CellBeginEntry('1'));
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    s.dispatch(Command::FileNewWorkbook);
    let map = draw(&s);
    for button in [PromptButton::Yes, PromptButton::No] {
        let r = button_rect(&map, button);
        hover(&mut mapper, &mut s, &map, r.x, r.y);
        assert_eq!(s.prompt().and_then(Prompt::focus), Some(button));
    }

    s.dispatch(Command::PromptCancel);
    s.dispatch(Command::PromptOpenText {
        kind: TextKind::OpenPath,
        initial: String::new(),
    });
    let map = draw(&s);
    for button in [PromptButton::Cancel, PromptButton::Ok] {
        let r = button_rect(&map, button);
        hover(&mut mapper, &mut s, &map, r.x, r.y);
        assert_eq!(s.prompt().and_then(Prompt::focus), Some(button));
    }
}

/// A ready session over the named sheets, drawn once so the layout map has the tab bar.
fn tab_bar_session(names: &[&str]) -> (Session, proto123_tui::LayoutMap) {
    let mut wb = proto123_model::Workbook::new();
    wb.set_name(wb.sheets()[0].id, names[0]).unwrap();
    for name in &names[1..] {
        let id = wb.alloc_id();
        wb.insert_sheet(wb.sheets().len(), proto123_model::Worksheet::new(id, *name))
            .unwrap();
    }
    let mut s = Session::new(high_contrast(), HostKind::Native);
    s.replace_workbook(wb, proto123_engine::Document::new());
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    s.dispatch(Command::SessionResize { cols: 80, rows: 22 });
    let map = render(&s, area, &mut buf);
    (s, map)
}

/// The grid row of the tab bar (the status row of an 80×24 screen).
const TAB_ROW: u16 = 23;

/// The first column of the drawn target `want` on the tab bar.
fn bar_col(map: &proto123_tui::LayoutMap, want: proto123_tui::HitTarget) -> u16 {
    map.entries()
        .iter()
        .find(|(_, t)| *t == want)
        .map(|(r, _)| r.x)
        .unwrap_or_else(|| panic!("{want:?} not drawn"))
}

fn click_at(
    mapper: &mut InputMapper,
    s: &Session,
    map: &proto123_tui::LayoutMap,
    col: u16,
    row: u16,
    t_ms: u64,
) -> Vec<Command> {
    mapper.map(
        RawEvent {
            t_ms,
            kind: RawKind::PointerDown {
                at: Pos::Cell { col, row },
                button: proto123_tui::Button::Left,
                mods: proto123_tui::Mods::default(),
            },
        },
        map,
        s,
    )
}

#[test]
fn ctrl_page_keys_switch_sheets_in_ready() {
    let (s, map) = tab_bar_session(&["Sheet1", "Two"]);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let ctrl = proto123_tui::Mods {
        ctrl: true,
        ..proto123_tui::Mods::default()
    };
    let down = mapper.map(
        event(RawKind::Key {
            key: Key::PageDown,
            mods: ctrl,
        }),
        &map,
        &s,
    );
    assert_eq!(down, vec![Command::SheetNext]);
    let up = mapper.map(
        event(RawKind::Key {
            key: Key::PageUp,
            mods: ctrl,
        }),
        &map,
        &s,
    );
    assert_eq!(up, vec![Command::SheetPrevious]);
    let plain = mapper.map(
        event(RawKind::Key {
            key: Key::PageDown,
            mods: proto123_tui::Mods::default(),
        }),
        &map,
        &s,
    );
    assert_eq!(
        plain,
        vec![Command::NavPageScroll {
            horizontal: false,
            dir: 1
        }],
        "plain Page Down still scrolls the grid"
    );
}

#[test]
fn clicking_a_tab_selects_it_and_double_clicking_renames_it() {
    let (s, map) = tab_bar_session(&["Sheet1", "Two"]);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let two = bar_col(&map, proto123_tui::HitTarget::SheetTab(1));
    assert_eq!(
        click_at(&mut mapper, &s, &map, two, TAB_ROW, 0),
        vec![Command::SheetSelect(1)]
    );
    assert_eq!(
        click_at(&mut mapper, &s, &map, two, TAB_ROW, 200),
        vec![Command::SheetSelect(1), Command::SheetRename],
        "a second press on the same tab within 500 ms renames it"
    );
}

#[test]
fn clicking_the_add_button_adds_a_sheet() {
    let (s, map) = tab_bar_session(&["Sheet1"]);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let add = bar_col(&map, proto123_tui::HitTarget::AddSheet);
    assert_eq!(
        click_at(&mut mapper, &s, &map, add, TAB_ROW, 0),
        vec![Command::SheetAdd]
    );
}

#[test]
fn clicking_a_scroll_marker_selects_the_nearest_hidden_sheet_on_that_side() {
    let names: Vec<String> = (1..=30).map(|n| format!("Sheet{n:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (s, map) = tab_bar_session(&refs);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let right = bar_col(
        &map,
        proto123_tui::HitTarget::TabMarker(proto123_tui::EdgeDir::Right),
    );
    let visible_last = map
        .entries()
        .iter()
        .filter_map(|(_, t)| match t {
            proto123_tui::HitTarget::SheetTab(i) => Some(*i),
            _ => None,
        })
        .max()
        .unwrap();
    assert_eq!(
        click_at(&mut mapper, &s, &map, right, TAB_ROW, 0),
        vec![Command::SheetSelect(visible_last + 1)]
    );
}

#[test]
fn pointer_motion_over_the_bar_reports_the_hover_once() {
    let (s, map) = tab_bar_session(&["Sheet1", "Two"]);
    let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
    let two = bar_col(&map, proto123_tui::HitTarget::SheetTab(1));
    let motion = |col: u16, row: u16| {
        event(RawKind::PointerMove {
            at: Pos::Cell { col, row },
            buttons_down: false,
            mods: proto123_tui::Mods::default(),
        })
    };
    assert_eq!(
        mapper.map(motion(two, TAB_ROW), &map, &s),
        vec![Command::SheetHover(Some(proto123_engine::SheetHit::Tab(1)))]
    );
    assert!(
        mapper.map(motion(two + 1, TAB_ROW), &map, &s).is_empty(),
        "moving within the same tab reports nothing new"
    );
    assert_eq!(
        mapper.map(motion(5, 10), &map, &s),
        vec![Command::SheetHover(None)],
        "leaving the bar clears the hover"
    );
}

fn key_with(session: &mut Session, mapper: &mut InputMapper, key: Key, mods: Mods) -> Vec<Command> {
    let raw = RawEvent {
        t_ms: 0,
        kind: RawKind::Key { key, mods },
    };
    let layout = draw(session);
    mapper.map(raw, &layout, session)
}

#[test]
fn ctrl_q_quits_the_native_app_and_is_not_mapped_on_the_web() {
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    let mut native = Session::new(high_contrast(), HostKind::Native);
    let mut mapper = InputMapper::new(high_contrast().metrics);
    assert_eq!(
        key_with(&mut native, &mut mapper, Key::Char('q'), ctrl),
        vec![Command::AppQuit]
    );

    // On the web `Ctrl+Q` is left to the browser: no command, and nothing consumed.
    let mut web = Session::new(high_contrast(), HostKind::Web);
    let mut mapper = InputMapper::new(high_contrast().metrics);
    assert!(key_with(&mut web, &mut mapper, Key::Char('q'), ctrl).is_empty());
}

#[test]
fn esc_cancels_a_pending_fetch_and_does_nothing_else_in_ready() {
    let mut s = Session::new(high_contrast(), HostKind::Native);
    let mut mapper = InputMapper::new(high_contrast().metrics);
    assert!(key_with(&mut s, &mut mapper, Key::Esc, Mods::default()).is_empty());

    s.start_pending(proto123_engine::PendingKind::Fetch {
        cancellable: true,
        url: "https://example.org/a.ods".to_owned(),
    })
    .expect("idle");
    assert_eq!(
        key_with(&mut s, &mut mapper, Key::Esc, Mods::default()),
        vec![Command::IoCancel]
    );
}
