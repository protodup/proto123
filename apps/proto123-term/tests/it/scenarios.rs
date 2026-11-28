use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use proto123_engine::HostKind;
use proto123_term::translate::translate;
use proto123_testkit::scenarios::s002::{us1, us2, us3, us4, us5, us8};
use proto123_testkit::{
    TargetTranslate, check_target_with_theme, replay_with_theme, scenarios, translate_script,
};
use proto123_theme::CapabilityProfile;
use proto123_tui::{Button, Key, Mods, Pos, RawEvent, RawKind};

struct Native;

fn key_code(key: Key) -> KeyCode {
    match key {
        Key::Char(c) => KeyCode::Char(c),
        Key::Enter => KeyCode::Enter,
        Key::Esc => KeyCode::Esc,
        Key::Tab => KeyCode::Tab,
        Key::BackTab => KeyCode::BackTab,
        Key::Backspace => KeyCode::Backspace,
        Key::Delete => KeyCode::Delete,
        Key::Left => KeyCode::Left,
        Key::Right => KeyCode::Right,
        Key::Up => KeyCode::Up,
        Key::Down => KeyCode::Down,
        Key::Home => KeyCode::Home,
        Key::End => KeyCode::End,
        Key::PageUp => KeyCode::PageUp,
        Key::PageDown => KeyCode::PageDown,
        Key::F(n) => KeyCode::F(n),
        Key::Other => KeyCode::Null,
    }
}

impl TargetTranslate for Native {
    type Event = Event;

    fn key_event(&self, key: Key, mods: Mods) -> Event {
        let mut m = KeyModifiers::empty();
        m.set(KeyModifiers::SHIFT, mods.shift);
        m.set(KeyModifiers::CONTROL, mods.ctrl);
        m.set(KeyModifiers::ALT, mods.alt);
        m.set(KeyModifiers::SUPER, mods.meta);
        Event::Key(KeyEvent::new(key_code(key), m))
    }

    fn resize_event(&self, cols: u16, rows: u16) -> Event {
        Event::Resize(cols, rows)
    }

    fn pointer_event(&self, kind: RawKind) -> Option<Event> {
        let ct_mods = |mods: Mods| {
            let mut m = KeyModifiers::empty();
            m.set(KeyModifiers::SHIFT, mods.shift);
            m.set(KeyModifiers::CONTROL, mods.ctrl);
            m.set(KeyModifiers::ALT, mods.alt);
            m.set(KeyModifiers::SUPER, mods.meta);
            m
        };
        let ct_btn = |btn: Button| match btn {
            Button::Left => MouseButton::Left,
            Button::Middle => MouseButton::Middle,
            Button::Right => MouseButton::Right,
        };
        match kind {
            RawKind::PointerDown {
                at: Pos::Cell { col, row },
                button,
                mods,
            } => Some(Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(ct_btn(button)),
                column: col,
                row,
                modifiers: ct_mods(mods),
            })),
            RawKind::PointerMove {
                at: Pos::Cell { col, row },
                buttons_down,
                mods,
            } => Some(Event::Mouse(MouseEvent {
                kind: if buttons_down {
                    MouseEventKind::Drag(MouseButton::Left)
                } else {
                    MouseEventKind::Moved
                },
                column: col,
                row,
                modifiers: ct_mods(mods),
            })),
            RawKind::PointerUp {
                at: Pos::Cell { col, row },
                button,
                mods,
            } => Some(Event::Mouse(MouseEvent {
                kind: MouseEventKind::Up(ct_btn(button)),
                column: col,
                row,
                modifiers: ct_mods(mods),
            })),
            RawKind::Wheel { dx, dy, mods } => {
                let kind = if dy > 0 {
                    MouseEventKind::ScrollDown
                } else if dy < 0 {
                    MouseEventKind::ScrollUp
                } else if dx > 0 {
                    MouseEventKind::ScrollRight
                } else {
                    MouseEventKind::ScrollLeft
                };
                Some(Event::Mouse(MouseEvent {
                    kind,
                    column: 0,
                    row: 0,
                    modifiers: ct_mods(mods),
                }))
            }
            _ => None,
        }
    }

    fn translate(&self, event: Event, t_ms: u64) -> Option<RawEvent> {
        translate(event, t_ms)
    }
}

#[test]
fn every_shared_scenario_replays_on_full_and_console_profiles() {
    let full = CapabilityProfile::detect(Some("xterm-256color"), Some("truecolor")).theme();
    let console = CapabilityProfile::detect(Some("linux"), None).theme();
    for scenario in scenarios::all() {
        check_target_with_theme(&Native, &scenario, full).unwrap();
        check_target_with_theme(&Native, &scenario, console).unwrap();
    }
}

#[test]
fn keyboard_only_scenarios_complete_without_mouse_events() {
    let console = CapabilityProfile::detect(Some("linux"), None).theme();
    for scenario in scenarios::all()
        .into_iter()
        .filter(|s| !s.name.starts_with("us4_"))
    {
        let kinds = proto123_testkit::core_kinds(scenario.script).unwrap();
        assert!(
            kinds
                .iter()
                .all(|k| matches!(k, RawKind::Key { .. } | RawKind::Resize { .. })),
            "scenario {} contained pointer event",
            scenario.name
        );
        check_target_with_theme(&Native, &scenario, console).unwrap();
    }
}

/// T062: the shared US1 keys, through the terminal's own translation, save and reopen on the
/// native host; the native-only overwrite and failed-save cases hold too.
#[test]
fn us1_save_and_reopen_through_terminal_keys() {
    let events = translate_script(&Native, us1::SCRIPT).expect("terminal translation");
    let round = us1::round_trip(&events, HostKind::Native).expect("round trip");
    assert_eq!(
        round.reopened.cells, round.saved.cells,
        "reopened cells and values match"
    );
    assert_eq!(round.reopened.mode, proto123_engine::Mode::Ready);
    assert_eq!(
        round.reopened.active, "A1",
        "a reopened file starts at A1 (FR-020)"
    );
    assert!(
        round.same_workbook,
        "reopened workbook has the same content"
    );
    assert!(round.costs_unchanged, "the second sheet is untouched");
    us1::native_save_asks_before_overwriting(&events).expect("overwrite asks first");
    us1::failed_save_keeps_the_state(&events).expect("failed save changes nothing");
}

/// T074: the shared US2 keyboard and mouse scripts, through the terminal's translation, end in the
/// shared sheet state; the keyboard script undoes and redoes every add and rename on the way.
#[test]
fn us2_sheets_through_terminal_keys_and_mouse() {
    let theme = CapabilityProfile::detect(Some("xterm-256color"), Some("truecolor")).theme();
    let keys = translate_script(&Native, us2::KEYS).expect("terminal translation");
    let (session, _) = replay_with_theme(&keys, theme);
    assert_eq!(us2::summary(&session), us2::expected_keys());

    let mouse = translate_script(&Native, us2::MOUSE).expect("terminal translation");
    let (session, _) = replay_with_theme(&mouse, theme);
    assert_eq!(us2::summary(&session), us2::expected_mouse());
}

#[test]
fn us3_load_discard_and_failures_through_terminal_keys() {
    for case in us3::cases() {
        let script = (case.script)(HostKind::Native);
        let events = translate_script(&Native, &script).expect("terminal translation");
        us3::check(&case, HostKind::Native, &events).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// T099: startup from the positional argument and Push Server success and failure, through the
/// terminal's own translation, end in the shared state on the native host.
#[test]
fn us4_startup_and_push_through_terminal_keys() {
    for case in us4::cases() {
        let script = (case.script)(HostKind::Native);
        let events = translate_script(&Native, &script).expect("terminal translation");
        us4::check(&case, HostKind::Native, &events).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// T105: open `classify.csv`, save as `.ods`, and reopen, through this target's own translation.
#[test]
fn us5_csv_open_save_and_reopen_through_native_keys() {
    let script = us5::script(HostKind::Native);
    let events = translate_script(&Native, &script).expect("native translation");
    us5::check(HostKind::Native, &events).unwrap_or_else(|e| panic!("{e}"));
}

/// T125: open `xlsx-formulas.xlsx`, change an input, check the dependents, save as `.ods`, and
/// reopen, through this target's own translation.
#[test]
fn us8_xlsx_open_edit_save_and_reopen_through_native_keys() {
    let script = us8::script(HostKind::Native);
    let events = translate_script(&Native, &script).expect("native translation");
    us8::check(HostKind::Native, &events).unwrap_or_else(|e| panic!("{e}"));
}
