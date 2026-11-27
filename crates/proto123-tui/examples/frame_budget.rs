//! Reference-workload frame budget measurement (SC-002, research R14).
//! Builds a 10,000-cell / 5,000-formula sheet and reports p50/p99 input->buffer-ready time
//! for arrow, click, drag, and wheel events using `ratatui::backend::TestBackend`.
//!
//! `--sheets N --cells M` measures the multi-sheet budget instead (SC-008): N sheets of M cells
//! each, where every sheet after the first refers to `Sheet1`. It reports the p99 of a sheet
//! switch and of an edit to a cell that another sheet depends on, and exits with status 1 when
//! either p99 is 16 ms or more.

use proto123_coord::CellAddr;
use proto123_engine::{Command, Document, HostKind, Redraw, Session, Then};
use proto123_formula::{Flavour, Formula};
use proto123_model::{CellContent, Workbook, Worksheet};
use proto123_theme::high_contrast;
use proto123_tui::{Button, InputMapper, Key, LayoutMap, Mods, Pos, RawEvent, RawKind, render};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::time::{Duration, Instant};

/// The SC-008 budget for one sheet switch or one dependent edit.
const BUDGET: Duration = Duration::from_millis(16);

fn build_reference_session() -> Session {
    let mut s = Session::new(high_contrast(), HostKind::Native);
    for row in 0..5_000u32 {
        if let Some(a) = CellAddr::new(0, row) {
            s.dispatch(Command::NavSelectCell(a));
            s.dispatch(Command::CellBeginEntry('1'));
            s.dispatch(Command::CellCommitEdit(Then::Stay));
        }
        if let Some(b) = CellAddr::new(1, row) {
            s.dispatch(Command::NavSelectCell(b));
            s.dispatch(Command::CellBeginEntry('='));
            for c in format!("A{}*2+1", row + 1).chars() {
                s.dispatch(Command::CellEditInput(c));
            }
            s.dispatch(Command::CellCommitEdit(Then::Stay));
        }
    }
    s.dispatch(Command::NavSelectCell(CellAddr::ORIGIN));
    s
}

fn measure_kind(
    name: &str,
    session: &mut Session,
    mapper: &mut InputMapper,
    terminal: &mut Terminal<TestBackend>,
    layout: &mut LayoutMap,
    events: &[RawKind],
) {
    let mut samples: Vec<Duration> = Vec::with_capacity(events.len());
    for (idx, kind) in events.iter().enumerate() {
        let start = Instant::now();
        let raw = RawEvent {
            t_ms: u64::try_from(idx + 1).unwrap_or(1) * 16,
            kind: *kind,
        };
        let mut redraw = Redraw::None;
        for cmd in mapper.map(raw, layout, session) {
            let out = session.dispatch(cmd);
            if out.redraw == Redraw::Full {
                redraw = Redraw::Full;
            } else if out.redraw == Redraw::Regions && redraw == Redraw::None {
                redraw = Redraw::Regions;
            }
        }
        if redraw == Redraw::Full {
            let _ = terminal.clear();
        }
        if redraw != Redraw::None {
            let mut next = LayoutMap::default();
            let _ = terminal.draw(|f| {
                next = render(session, f.area(), f.buffer_mut());
            });
            *layout = next;
        }
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    let len = samples.len();
    let p50 = samples.get(len / 2).copied().unwrap_or_default();
    let p99 = samples
        .get((len * 99) / 100)
        .or_else(|| samples.last())
        .copied()
        .unwrap_or_default();
    println!(
        "frame_budget {name:<8} n={len:<4} p50={:.3}ms p99={:.3}ms",
        p50.as_secs_f64() * 1_000.0,
        p99.as_secs_f64() * 1_000.0
    );
}

/// `--sheets N --cells M` from the command line, if given.
fn sheet_args() -> Option<(u32, u32)> {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse::<u32>().ok())
    };
    let sheets = value("--sheets")?;
    Some((sheets.clamp(1, 256), value("--cells").unwrap_or(10_000)))
}

/// Builds `sheets` sheets with `cells` populated cells each: a number in column A and, in column
/// B, a formula on the same row. Sheets after the first read `Sheet1` in their formulas.
fn build_multi_sheet(sheets: u32, cells: u32) -> Workbook {
    let mut wb = Workbook::new();
    let Some(first) = wb.sheets().first().map(|s| s.id) else {
        return wb;
    };
    for k in 1..sheets {
        let id = wb.alloc_id();
        let index = wb.sheets().len();
        let _ = wb.insert_sheet(index, Worksheet::new(id, format!("Sheet{}", k + 1)));
    }
    let ids: Vec<_> = wb.sheets().iter().map(|s| s.id).collect();
    let rows = cells / 2;
    for id in ids {
        let on_first = id == first;
        for row in 0..rows {
            let (Some(a), Some(b)) = (CellAddr::new(0, row), CellAddr::new(1, row)) else {
                continue;
            };
            let body = if on_first {
                format!("A{}*2+1", row + 1)
            } else {
                format!("Sheet1!A{}*2+1", row + 1)
            };
            let formula = Formula::parse(&body, Flavour::Canonical).ok();
            if let (Some(sheet), Some(formula)) = (wb.sheet_mut(id), formula) {
                sheet
                    .cells
                    .set_content(a, Some(CellContent::Number(f64::from(row) + 1.0)));
                sheet
                    .cells
                    .set_content(b, Some(CellContent::Formula(formula)));
            }
        }
    }
    wb
}

/// Times each batch of commands from input to a drawn buffer and prints the p50 and p99.
fn measure_batches(
    name: &str,
    session: &mut Session,
    terminal: &mut Terminal<TestBackend>,
    layout: &mut LayoutMap,
    batches: &[Vec<Command>],
) -> Duration {
    let mut samples: Vec<Duration> = Vec::with_capacity(batches.len());
    for batch in batches {
        let start = Instant::now();
        let mut redraw = Redraw::None;
        for cmd in batch {
            let out = session.dispatch(cmd.clone());
            if out.redraw == Redraw::Full {
                redraw = Redraw::Full;
            } else if out.redraw == Redraw::Regions && redraw == Redraw::None {
                redraw = Redraw::Regions;
            }
        }
        if redraw == Redraw::Full {
            let _ = terminal.clear();
        }
        if redraw != Redraw::None {
            let mut next = LayoutMap::default();
            let _ = terminal.draw(|f| {
                next = render(session, f.area(), f.buffer_mut());
            });
            *layout = next;
        }
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    let len = samples.len();
    let p50 = samples.get(len / 2).copied().unwrap_or_default();
    let p99 = samples
        .get((len * 99) / 100)
        .or_else(|| samples.last())
        .copied()
        .unwrap_or_default();
    println!(
        "frame_budget {name:<8} n={len:<4} p50={:.3}ms p99={:.3}ms",
        p50.as_secs_f64() * 1_000.0,
        p99.as_secs_f64() * 1_000.0
    );
    p99
}

/// SC-008: a sheet switch and an edit that other sheets depend on, each under 16 ms at the 99th
/// percentile, on a workbook of `sheets` sheets with `cells` populated cells each.
fn sheet_budget(sheets: u32, cells: u32) {
    let wb = build_multi_sheet(sheets, cells);
    let mut session = Session::new(high_contrast(), HostKind::Native);
    session.replace_workbook(wb, Document::new());
    let Ok(mut terminal) = Terminal::new(TestBackend::new(80, 24));
    let mut layout = LayoutMap::default();
    session.dispatch(Command::SessionResize { cols: 80, rows: 22 });
    let _ = terminal.draw(|f| {
        layout = render(&session, f.area(), f.buffer_mut());
    });
    println!("multi-sheet: sheets={sheets} populated cells per sheet={cells}");

    let switches: Vec<Vec<Command>> = (0..200u32)
        .map(|i| vec![Command::SheetSelect((i as usize) % sheets as usize)])
        .collect();
    let switch_p99 = measure_batches(
        "switch",
        &mut session,
        &mut terminal,
        &mut layout,
        &switches,
    );

    session.dispatch(Command::SheetSelect(0));
    session.dispatch(Command::NavSelectCell(CellAddr::ORIGIN));
    let edits: Vec<Vec<Command>> = (0..200u32)
        .map(|i| {
            let digit = char::from_digit(1 + i % 8, 10).unwrap_or('1');
            vec![
                Command::CellBeginEntry(digit),
                Command::CellCommitEdit(Then::Stay),
            ]
        })
        .collect();
    let edit_p99 = measure_batches("edit", &mut session, &mut terminal, &mut layout, &edits);

    let within = switch_p99 < BUDGET && edit_p99 < BUDGET;
    println!(
        "frame_budget multi-sheet budget {} (16 ms at p99)",
        if within { "met" } else { "NOT met" }
    );
    if !within {
        std::process::exit(1);
    }
}

fn main() {
    if let Some((sheets, cells)) = sheet_args() {
        sheet_budget(sheets, cells);
        return;
    }
    let mut session = build_reference_session();
    let mut mapper = InputMapper::new(session.theme().metrics);
    let Ok(mut terminal) = Terminal::new(TestBackend::new(80, 24));
    let mut layout = LayoutMap::default();
    for cmd in mapper.map(
        RawEvent {
            t_ms: 0,
            kind: RawKind::Resize { cols: 80, rows: 24 },
        },
        &layout,
        &session,
    ) {
        session.dispatch(cmd);
    }
    let _ = terminal.draw(|f| {
        layout = render(&session, f.area(), f.buffer_mut());
    });

    println!(
        "reference sheet populated cells: {}",
        session.calc().sheet().populated()
    );

    let arrows: Vec<RawKind> = (0..200)
        .map(|i| RawKind::Key {
            key: if i % 2 == 0 { Key::Down } else { Key::Right },
            mods: Mods::default(),
        })
        .collect();
    measure_kind(
        "arrow",
        &mut session,
        &mut mapper,
        &mut terminal,
        &mut layout,
        &arrows,
    );

    let clicks: Vec<RawKind> = (0..200)
        .flat_map(|i| {
            let col = 6 + ((i as u16 * 9) % 60);
            let row = 4 + (i as u16 % 15);
            [
                RawKind::PointerDown {
                    at: Pos::Cell { col, row },
                    button: Button::Left,
                    mods: Mods::default(),
                },
                RawKind::PointerUp {
                    at: Pos::Cell { col, row },
                    button: Button::Left,
                    mods: Mods::default(),
                },
            ]
        })
        .collect();
    measure_kind(
        "click",
        &mut session,
        &mut mapper,
        &mut terminal,
        &mut layout,
        &clicks,
    );

    let mut drags = vec![RawKind::PointerDown {
        at: Pos::Cell { col: 6, row: 4 },
        button: Button::Left,
        mods: Mods::default(),
    }];
    for i in 0..200u16 {
        drags.push(RawKind::PointerMove {
            at: Pos::Cell {
                col: 6 + (i % 5) * 9,
                row: 4 + (i % 15),
            },
            buttons_down: true,
            mods: Mods::default(),
        });
    }
    drags.push(RawKind::PointerUp {
        at: Pos::Cell { col: 15, row: 10 },
        button: Button::Left,
        mods: Mods::default(),
    });
    measure_kind(
        "drag",
        &mut session,
        &mut mapper,
        &mut terminal,
        &mut layout,
        &drags,
    );

    let wheels: Vec<RawKind> = (0..200)
        .map(|i| RawKind::Wheel {
            dx: 0,
            dy: if i % 2 == 0 { 1 } else { -1 },
            mods: Mods::default(),
        })
        .collect();
    measure_kind(
        "wheel",
        &mut session,
        &mut mapper,
        &mut terminal,
        &mut layout,
        &wheels,
    );
}
