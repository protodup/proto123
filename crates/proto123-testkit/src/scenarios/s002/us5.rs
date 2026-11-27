//! Shared US5 scenario (T105; spec US5 Independent Test): open `classify.csv`, save as `.ods`,
//! reopen, and compare. The reference is the source's own load through the engine, so the check is
//! that the saved and reopened workbook keeps every cell's type and value on both hosts.

use crate::fake_host::FakeHost;
use crate::replay_into;
use crate::scenarios::s002::CLOCK;
use proto123_engine::{Effect, HostKind, Session, StringKey, files};
use proto123_model::CellContent;
use proto123_theme::high_contrast;
use proto123_tui::RawEvent;

/// The fixture: every FR-031 rule, in the corpus.
pub const CSV: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../corpus/valid/classify.csv"
));
pub const CSV_NAME: &str = "classify.csv";
/// The name Save proposes for the opened file (FR-059).
pub const SAVED_NAME: &str = "classify.ods";
/// The sheet the CSV loads into: the base name of the file (contract §3).
pub const SHEET: &str = "classify";

/// What the scenario must show at its end, on either host.
#[derive(Debug)]
pub struct Outcome {
    pub sheet: String,
    /// The populated cells of the reopened workbook.
    pub cells: Cells,
    pub status: Option<StringKey>,
    pub unsaved: bool,
    /// The save reached the host: a file on native, a download on web.
    pub saved: bool,
}

/// The fake host: the CSV is on disk and is the next picker answer (web).
pub fn host() -> FakeHost {
    let mut host = FakeHost::new(CLOCK);
    host.files.insert(CSV_NAME.to_owned(), CSV.to_vec());
    host.picks
        .push_back(Some((CSV_NAME.to_owned(), CSV.to_vec())));
    host
}

/// Open the CSV, Save (the proposed name is taken as it is), then open the saved file again. Native
/// types the path; web uses the picker, and the download is the next picker answer.
pub fn script(kind: HostKind) -> String {
    match kind {
        HostKind::Native => format!("<c-o>{CSV_NAME}<enter><c-s><enter><c-o>{SAVED_NAME}<enter>"),
        HostKind::Web => "<c-o><c-s><enter><c-o>".to_owned(),
    }
}

/// Populated cells of the first sheet, as `(row, col)` and content, in address order.
type Cells = Vec<((u32, u32), CellContent)>;

fn first_sheet_cells(workbook: &proto123_model::Workbook) -> Cells {
    let mut cells: Cells = workbook
        .sheets()
        .first()
        .map(|sheet| {
            sheet
                .cells
                .iter()
                .map(|(addr, cell)| ((addr.row(), addr.col()), cell.content.clone()))
                .collect()
        })
        .unwrap_or_default();
    cells.sort_by_key(|(at, _)| *at);
    cells
}

/// Replays `events` on one host and returns the state it ends in.
pub fn run(kind: HostKind, events: &[RawEvent]) -> Outcome {
    let mut session = Session::new(high_contrast(), kind);
    let mut fake = host();
    replay_into(&mut session, events, &mut fake);
    let workbook = session.calc().workbook();
    let saved = fake.files.contains_key(SAVED_NAME)
        || fake
            .recorded
            .iter()
            .any(|effect| matches!(effect, Effect::Download { name, .. } if name == SAVED_NAME));
    Outcome {
        sheet: workbook
            .sheets()
            .first()
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        cells: first_sheet_cells(workbook),
        status: session.status().map(|status| status.key),
        unsaved: session.document().unsaved,
        saved,
    }
}

/// The cells a direct load of the source holds, in the same order `run` reports them.
fn reference() -> Result<Cells, String> {
    let decoded = files::decode(CSV_NAME, CSV).map_err(|e| format!("reference load: {e:?}"))?;
    Ok(first_sheet_cells(&decoded.workbook))
}

/// Checks the end state on `kind`: the sheet named after the file, every cell equal to the
/// reference by content, the file saved as `.ods`, and the workbook no longer unsaved.
pub fn check(kind: HostKind, events: &[RawEvent]) -> Result<(), String> {
    let got = run(kind, events);
    let want = reference()?;
    let fail = |why: &str| Err(format!("us5 on {kind:?}: {why}: got {got:?}"));
    if got.sheet != SHEET {
        return fail("the sheet is named after the file");
    }
    if got.status != Some(StringKey::StatusLoaded) {
        return fail("the reopened file reports Loaded");
    }
    if got.unsaved || !got.saved {
        return fail("the save completed and cleared unsaved");
    }
    if got.cells.len() != want.len() {
        return fail("the reopened cell count matches the source");
    }
    for ((at, have), (_, expect)) in got.cells.iter().zip(&want) {
        if !have.same_content(expect) {
            return fail(&format!("cell {at:?} changed through save and reopen"));
        }
    }
    Ok(())
}
