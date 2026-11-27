//! Shared US1 scenario (T062, spec US1): a two-sheet workbook is opened, values are entered on the
//! first sheet, it is saved as `.ods`, started over, and reopened. The keys are shared by both
//! hosts. Reopening differs by host (the native path prompt, the web picker), so the runner
//! performs the commands each host's keys produce for that step.

use crate::fake_host::FakeHost;
use crate::scenarios::s002::CLOCK;
use crate::{Snapshot, replay_into, snapshot_of};
use proto123_coord::{CellAddr, RefAddr, SheetId};
use proto123_engine::{
    Command, ConfirmKind, Document, HostKind, Prompt, PromptButton, Session, Source, files,
};
use proto123_model::{CellContent, Workbook, Worksheet};
use proto123_theme::high_contrast;
use proto123_tui::RawEvent;

/// The first sheet's file name, which the save prompt proposes.
pub const SAVED_NAME: &str = "Budget.ods";

/// The keys from the start of the scenario to the end of its save: two numbers, a right-aligned
/// label, a centred label, `=TRUE`, and a sum, then Ctrl+S and Enter on the proposed name.
pub const SCRIPT: &str =
    "120<enter>80<enter>\"Right<enter>^Center<enter>=TRUE<enter>=SUM(A1:A2)<enter><c-s><enter>";

/// The starting workbook: `Budget` with a number, and a second sheet `Costs` with its own content.
pub fn start_document() -> Workbook {
    let mut wb = Workbook::new();
    if let Some(first) = wb.sheets().first().map(|s| s.id) {
        let _ = wb.set_name(first, "Budget");
    }
    let id = wb.alloc_id();
    let index = wb.sheets().len();
    let _ = wb.insert_sheet(index, Worksheet::new(id, "Costs"));
    put(&mut wb, id, "B2", CellContent::Number(5.0));
    wb
}

fn put(wb: &mut Workbook, id: SheetId, at: &str, content: CellContent) {
    let addr = RefAddr::parse(at).map(|r| r.addr);
    if let (Some(sheet), Some(addr)) = (wb.sheet_mut(id), addr) {
        sheet.cells.set_content(addr, Some(content));
    }
}

/// A session holding the start document, as if it had just been opened (FR-020).
pub fn loaded_session(kind: HostKind) -> Result<Session, String> {
    let bytes = files::encode(&start_document(), CLOCK);
    let files::Decoded {
        workbook, format, ..
    } = files::decode(SAVED_NAME, &bytes).map_err(|e| format!("start document: {e:?}"))?;
    let mut session = Session::new(high_contrast(), kind);
    session.replace_workbook(
        workbook,
        Document {
            name: "Budget".to_owned(),
            source: Source::Picked(SAVED_NAME.to_owned()),
            format,
            unsaved: false,
            revision: 0,
        },
    );
    Ok(session)
}

/// What the round trip showed: the state after saving and after reopening, and whether the
/// reopened workbook equals the saved one (content, not display) and the second sheet is intact.
#[derive(Debug, PartialEq)]
pub struct RoundTrip {
    pub saved: Snapshot,
    pub reopened: Snapshot,
    pub same_workbook: bool,
    pub costs_unchanged: bool,
}

/// Runs the scenario's translated events, saves, starts over, and reopens on `kind`.
pub fn round_trip(events: &[RawEvent], kind: HostKind) -> Result<RoundTrip, String> {
    let mut host = FakeHost::new(CLOCK);
    let mut session = loaded_session(kind)?;
    let saved = replay_into(&mut session, events, &mut host);
    if session.document().unsaved {
        return Err("the save did not clear the unsaved flag".to_owned());
    }
    let saved_book = session.calc().workbook().clone();

    session.dispatch(Command::FileNewWorkbook);
    reopen(&mut session, &mut host, kind);
    let reopened = snapshot_of(&session);
    Ok(RoundTrip {
        saved,
        reopened,
        same_workbook: same_workbook(&saved_book, session.calc().workbook()),
        costs_unchanged: sheet_cells(&saved_book, "Costs")
            == sheet_cells(&start_document(), "Costs"),
    })
}

/// The reopen step for each host: the path prompt on native, the picker on web.
fn reopen(session: &mut Session, host: &mut FakeHost, kind: HostKind) {
    session.dispatch(Command::FileOpen);
    if kind == HostKind::Native {
        for c in SAVED_NAME.chars() {
            session.dispatch(Command::PromptInput(c));
        }
        session.dispatch(Command::PromptSubmit);
    }
    host.run(session);
}

/// Native only: a save over a file that is not the document's own asks first, and "No" (the
/// default) leaves the file and the unsaved flag as they were.
pub fn native_save_asks_before_overwriting(events: &[RawEvent]) -> Result<(), String> {
    let mut host = FakeHost::new(CLOCK);
    host.files
        .insert(SAVED_NAME.to_owned(), b"someone else's".to_vec());
    let mut session = loaded_session(HostKind::Native)?;
    replay_into(&mut session, before_save(events), &mut host);
    session.dispatch(Command::FileSave);
    session.dispatch(Command::PromptSubmit);
    host.run(&mut session);
    match session.prompt() {
        Some(Prompt::Confirm {
            kind: ConfirmKind::Overwrite { path },
            focus: PromptButton::No,
        }) if path == SAVED_NAME => {}
        other => return Err(format!("expected the overwrite question, got {other:?}")),
    }
    if host.files.get(SAVED_NAME).map(Vec::as_slice) != Some(b"someone else's".as_slice()) {
        return Err("the file was changed before the question was answered".to_owned());
    }
    if !session.document().unsaved {
        return Err("the document was marked saved".to_owned());
    }
    Ok(())
}

/// Native only: a failed write leaves the workbook, its history, and the unsaved flag as they
/// were before the save, and says what failed.
pub fn failed_save_keeps_the_state(events: &[RawEvent]) -> Result<(), String> {
    let mut host = FakeHost::new(CLOCK);
    host.fail_writes = true;
    let mut session = loaded_session(HostKind::Native)?;
    let before = replay_into(&mut session, before_save(events), &mut host);
    let book_before = session.calc().workbook().clone();
    let undo_before = session.can_undo();
    session.dispatch(Command::FileSave);
    session.dispatch(Command::PromptSubmit);
    host.run(&mut session);
    if snapshot_of(&session) != before {
        return Err("a failed save changed the cells".to_owned());
    }
    if !same_workbook(&book_before, session.calc().workbook()) {
        return Err("a failed save changed the workbook".to_owned());
    }
    if session.can_undo() != undo_before || !session.document().unsaved {
        return Err("a failed save changed the history or the unsaved flag".to_owned());
    }
    Ok(())
}

/// The events before the save: the script ends with Ctrl+S and Enter.
fn before_save(events: &[RawEvent]) -> &[RawEvent] {
    events
        .get(..events.len().saturating_sub(2))
        .unwrap_or(events)
}

/// The sheet named `name` as `(address, content)` pairs in row-major order.
fn sheet_cells(wb: &Workbook, name: &str) -> Vec<(CellAddr, CellContent)> {
    let Some(sheet) = wb.sheets().iter().find(|s| s.name == name) else {
        return Vec::new();
    };
    let mut cells: Vec<(CellAddr, CellContent)> = sheet
        .cells
        .iter()
        .map(|(at, cell)| (at, cell.content.clone()))
        .collect();
    cells.sort_by_key(|(at, _)| (at.row(), at.col()));
    cells
}

/// Same sheets in order with the same names and, cell for cell, the same content (labels compare
/// by text and alignment, numbers bit for bit: `same_content`).
fn same_workbook(a: &Workbook, b: &Workbook) -> bool {
    let names = |wb: &Workbook| {
        wb.sheets()
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>()
    };
    if names(a) != names(b) {
        return false;
    }
    a.sheets().iter().zip(b.sheets()).all(|(x, y)| {
        let (xs, ys) = (sheet_cells(a, &x.name), sheet_cells(b, &y.name));
        xs.len() == ys.len()
            && xs
                .iter()
                .zip(&ys)
                .all(|((ax, cx), (ay, cy))| ax == ay && cx.same_content(cy))
    })
}
