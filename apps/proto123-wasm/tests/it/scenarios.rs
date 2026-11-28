//! The web target: scenario keys become DOM-shaped `keydown` and canvas-size primitives,
//! which go through the same translation the wasm exports use.

use proto123_engine::{HostKind, Session};
use proto123_testkit::scenarios::s002::{us1, us2, us3, us4, us5, us8};
use proto123_testkit::{
    TargetTranslate, check_target, replay_with_theme, scenarios, translate_script,
};
use proto123_theme::{GridMetrics, high_contrast};
use proto123_tui::{
    Button, CellMetrics, InputMapper, Key, LayoutMap, Mods, Pos, RawEvent, RawKind, render,
};
use proto123_wasm::translate;
use proto123_wasm::translate::keydown;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// A DOM event as the host forwards it.
enum WebEvent {
    KeyDown {
        key: String,
        shift: bool,
        ctrl: bool,
    },
    Pointer {
        kind: u8,
        x: f64,
        y: f64,
        button: i16,
        buttons: u16,
        mods: u8,
    },
    Wheel {
        dx: f64,
        dy: f64,
        mods: u8,
    },
    /// Canvas size in CSS pixels, from the grid metrics.
    Canvas {
        css_w: f64,
        css_h: f64,
    },
}

struct Web;

fn mods_bits(mods: Mods) -> u8 {
    (u8::from(mods.shift))
        | (u8::from(mods.ctrl) << 1)
        | (u8::from(mods.alt) << 2)
        | (u8::from(mods.meta) << 3)
}

fn button_num(btn: Button) -> i16 {
    match btn {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
    }
}

fn dom_name(key: Key) -> String {
    match key {
        Key::Char(c) => c.to_string(),
        Key::Enter => "Enter".to_owned(),
        Key::Esc => "Escape".to_owned(),
        Key::Tab | Key::BackTab => "Tab".to_owned(),
        Key::Backspace => "Backspace".to_owned(),
        Key::Delete => "Delete".to_owned(),
        Key::Left => "ArrowLeft".to_owned(),
        Key::Right => "ArrowRight".to_owned(),
        Key::Up => "ArrowUp".to_owned(),
        Key::Down => "ArrowDown".to_owned(),
        Key::Home => "Home".to_owned(),
        Key::End => "End".to_owned(),
        Key::PageUp => "PageUp".to_owned(),
        Key::PageDown => "PageDown".to_owned(),
        Key::F(n) => format!("F{n}"),
        Key::Other => "Unidentified".to_owned(),
    }
}

impl TargetTranslate for Web {
    type Event = WebEvent;

    fn key_event(&self, key: Key, mods: Mods) -> WebEvent {
        WebEvent::KeyDown {
            key: dom_name(key),
            shift: mods.shift || key == Key::BackTab,
            ctrl: mods.ctrl,
        }
    }

    fn resize_event(&self, cols: u16, rows: u16) -> WebEvent {
        // The canvas size that exactly fits `cols × rows` cells at the theme metrics.
        let m = CellMetrics::from_theme(&GridMetrics::DEFAULT, 1.0);
        WebEvent::Canvas {
            css_w: m.origin_x + f64::from(cols) * m.cell_w,
            css_h: m.origin_y + f64::from(rows) * m.cell_h,
        }
    }

    fn pointer_event(&self, kind: RawKind) -> Option<WebEvent> {
        let m = CellMetrics::from_theme(&GridMetrics::DEFAULT, 1.0);
        let to_px = |at: Pos| match at {
            Pos::Cell { col, row } => (
                m.origin_x + f64::from(col) * m.cell_w + 1.0,
                m.origin_y + f64::from(row) * m.cell_h + 1.0,
            ),
            Pos::Pixel { x, y } => (x, y),
        };
        match kind {
            RawKind::PointerDown { at, button, mods } => {
                let (x, y) = to_px(at);
                Some(WebEvent::Pointer {
                    kind: 0,
                    x,
                    y,
                    button: button_num(button),
                    buttons: 1,
                    mods: mods_bits(mods),
                })
            }
            RawKind::PointerMove {
                at,
                buttons_down,
                mods,
            } => {
                let (x, y) = to_px(at);
                Some(WebEvent::Pointer {
                    kind: 1,
                    x,
                    y,
                    button: 0,
                    buttons: u16::from(buttons_down),
                    mods: mods_bits(mods),
                })
            }
            RawKind::PointerUp { at, button, mods } => {
                let (x, y) = to_px(at);
                Some(WebEvent::Pointer {
                    kind: 2,
                    x,
                    y,
                    button: button_num(button),
                    buttons: 0,
                    mods: mods_bits(mods),
                })
            }
            RawKind::PointerLeave => Some(WebEvent::Pointer {
                kind: 3,
                x: 0.0,
                y: 0.0,
                button: 0,
                buttons: 0,
                mods: 0,
            }),
            RawKind::Wheel { dx, dy, mods } => Some(WebEvent::Wheel {
                dx: f64::from(dx) * 100.0,
                dy: f64::from(dy) * 100.0,
                mods: mods_bits(mods),
            }),
            _ => None,
        }
    }

    fn translate(&self, event: WebEvent, t_ms: u64) -> Option<RawEvent> {
        let m = CellMetrics::from_theme(&GridMetrics::DEFAULT, 1.0);
        match event {
            WebEvent::KeyDown { key, shift, ctrl } => {
                translate::keydown(&key, shift, ctrl, false, false, t_ms)
            }
            WebEvent::Pointer {
                kind,
                x,
                y,
                button,
                buttons,
                mods,
            } => translate::pointer(
                translate::DomPointer {
                    kind,
                    x,
                    y,
                    button,
                    buttons,
                    mods_bits: mods,
                },
                t_ms,
                &m,
                80,
                24,
            ),
            WebEvent::Wheel { dx, dy, mods } => translate::wheel(dx, dy, mods, t_ms),
            WebEvent::Canvas { css_w, css_h } => Some(translate::resize(css_w, css_h, 1.0, t_ms)),
        }
    }
}

#[test]
fn every_shared_scenario_replays_through_dom_events() {
    for scenario in scenarios::all() {
        if let Err(message) = check_target(&Web, &scenario) {
            panic!("{message}");
        }
    }
}

/// Which keys the page consumes (`preventDefault`, contracts/wasm-bridge.md §2): a key is consumed
/// when the mapper turns it into at least one command. Other keys keep the browser's behavior.
#[test]
fn only_keys_the_core_maps_are_consumed() {
    let session = Session::new(high_contrast(), HostKind::Web);
    let mut mapper = InputMapper::new(session.theme().metrics);
    let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
    let layout: LayoutMap = render(&session, Rect::new(0, 0, 80, 24), &mut buf);
    let mut consumed = |key: &str, ctrl: bool| {
        let raw = keydown(key, false, ctrl, false, false, 0).expect("a DOM key translates");
        !mapper.map(raw, &layout, &session).is_empty()
    };

    for (key, ctrl) in [
        ("ArrowDown", false),
        ("Enter", false),
        ("a", false),
        ("z", true),
    ] {
        assert!(
            consumed(key, ctrl),
            "{key:?} (ctrl={ctrl}) must be consumed"
        );
    }
    for (key, ctrl) in [("r", true), ("F5", false), ("q", true)] {
        assert!(
            !consumed(key, ctrl),
            "{key:?} (ctrl={ctrl}) must reach the browser"
        );
    }
}

/// T062: the shared US1 keys, through the web's own translation, save as a download and reopen
/// through the picker on the web host.
#[test]
fn us1_save_and_reopen_through_web_keys() {
    let events = translate_script(&Web, us1::SCRIPT).expect("web translation");
    let round = us1::round_trip(&events, proto123_engine::HostKind::Web).expect("round trip");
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
}

/// T074: the shared US2 keyboard and mouse scripts, through the web's DOM-shaped translation, end
/// in the shared sheet state; the keyboard script undoes and redoes every add and rename on the way.
#[test]
fn us2_sheets_through_web_keys_and_mouse() {
    let keys = translate_script(&Web, us2::KEYS).expect("web translation");
    let (session, _) = replay_with_theme(&keys, high_contrast());
    assert_eq!(us2::summary(&session), us2::expected_keys());

    let mouse = translate_script(&Web, us2::MOUSE).expect("web translation");
    let (session, _) = replay_with_theme(&mouse, high_contrast());
    assert_eq!(us2::summary(&session), us2::expected_mouse());
}

#[test]
fn us3_load_discard_and_failures_through_web_keys() {
    for case in us3::cases() {
        let script = (case.script)(HostKind::Web);
        let events = translate_script(&Web, &script).expect("web translation");
        us3::check(&case, HostKind::Web, &events).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// T099: startup from `?file=` and Push Server success and failure, through the web's DOM-shaped
/// translation, end in the shared state on the web host.
#[test]
fn us4_startup_and_push_through_web_keys() {
    for case in us4::cases() {
        let script = (case.script)(HostKind::Web);
        let events = translate_script(&Web, &script).expect("web translation");
        us4::check(&case, HostKind::Web, &events).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// T105: open `classify.csv`, save as `.ods`, and reopen, through this target's own translation.
#[test]
fn us5_csv_open_save_and_reopen_through_web_keys() {
    let script = us5::script(HostKind::Web);
    let events = translate_script(&Web, &script).expect("web translation");
    us5::check(HostKind::Web, &events).unwrap_or_else(|e| panic!("{e}"));
}

/// T125: open `xlsx-formulas.xlsx`, change an input, check the dependents, save as `.ods`, and
/// reopen, through this target's own translation.
#[test]
fn us8_xlsx_open_edit_save_and_reopen_through_web_keys() {
    let script = us8::script(HostKind::Web);
    let events = translate_script(&Web, &script).expect("web translation");
    us8::check(HostKind::Web, &events).unwrap_or_else(|e| panic!("{e}"));
}
