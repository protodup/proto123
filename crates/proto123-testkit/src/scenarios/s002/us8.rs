//! Shared US8 scenario (T125; spec US8 Independent Test): open `xlsx-formulas.xlsx`, change an
//! input, check that its dependents recalculate, save as `.ods`, reopen, and check again. The
//! formulas span sheets, a quoted sheet name, and a shared block, so one edit shows each form.

use crate::fake_host::FakeHost;
use crate::replay_into;
use crate::scenarios::s002::CLOCK;
use proto123_coord::SheetId;
use proto123_engine::{Effect, HostKind, Session, StringKey};
use proto123_model::CellContent;
use proto123_theme::high_contrast;
use proto123_tui::RawEvent;
use proto123_value::Value;

/// The fixture: relative, absolute, cross-sheet, quoted, across-sheet, and shared formulas.
pub const XLSX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../corpus/valid/xlsx-formulas.xlsx"
));
pub const XLSX_NAME: &str = "xlsx-formulas.xlsx";
/// The name Save proposes for the opened file (FR-059).
pub const SAVED_NAME: &str = "xlsx-formulas.ods";
/// The sheets in tab order as the workbook loads them.
pub const SHEETS: [&str; 6] = ["Main", "Other", "Costs 2026", "Jan", "Feb", "Mar"];

/// What the scenario must show at its end, on either host.
#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub sheets: Vec<String>,
    /// Shown values on `Main`, in the order of `CHECKED`.
    pub values: Vec<Value>,
    /// Canonical text of two formulas that span sheets, kept through save and reopen.
    pub cross_sheet: [Option<String>; 2],
    pub status: Option<StringKey>,
    pub unsaved: bool,
    /// The save reached the host: a file on native, a download on web.
    pub saved: bool,
}

/// The `Main` cells the scenario checks: `A1` is the edited input.
pub const CHECKED: [&str; 6] = ["A1", "B1", "C1", "D1", "B2", "C2"];

/// The values after the edit `A1 := 7` on `Main`: the dependents recalculate, and the rest hold.
pub const EXPECTED_VALUES: [f64; 6] = [7.0, 10.0, 70.0, 14.0, 14.0, 30.0];

/// The fake host: the workbook is on disk and is the next picker answer (web).
pub fn host() -> FakeHost {
    let mut host = FakeHost::new(CLOCK);
    host.files.insert(XLSX_NAME.to_owned(), XLSX.to_vec());
    host.picks
        .push_back(Some((XLSX_NAME.to_owned(), XLSX.to_vec())));
    host
}

/// Open the workbook, type 7 into `A1`, Save (the proposed name is taken as it is), then open the
/// saved file again. Native types the paths; web uses the picker, and the download is the next
/// picker answer.
pub fn script(kind: HostKind) -> String {
    match kind {
        HostKind::Native => {
            format!("<c-o>{XLSX_NAME}<enter>7<enter><c-s><enter><c-o>{SAVED_NAME}<enter>")
        }
        HostKind::Web => "<c-o>7<enter><c-s><enter><c-o>".to_owned(),
    }
}

fn main_sheet(session: &Session) -> Option<SheetId> {
    session
        .calc()
        .workbook()
        .sheets()
        .first()
        .map(|sheet| sheet.id)
}

fn content_text(session: &Session, a1: &str) -> Option<String> {
    let sheet = session.calc().workbook().sheets().first()?;
    let addr = proto123_coord::RefAddr::parse(a1)?.addr;
    match &sheet.cells.cell(addr)?.content {
        CellContent::Formula(f) => Some(f.canonical.clone()),
        other => Some(other.formula_bar_text()),
    }
}

/// Replays `events` on one host and returns the state it ends in.
pub fn run(kind: HostKind, events: &[RawEvent]) -> Outcome {
    let mut session = Session::new(high_contrast(), kind);
    let mut fake = host();
    replay_into(&mut session, events, &mut fake);
    let saved = fake.files.contains_key(SAVED_NAME)
        || fake
            .recorded
            .iter()
            .any(|effect| matches!(effect, Effect::Download { name, .. } if name == SAVED_NAME));
    let values = match main_sheet(&session) {
        Some(sheet) => CHECKED
            .iter()
            .map(|a1| {
                let addr = proto123_coord::RefAddr::parse(a1).map(|r| r.addr);
                addr.map_or(Value::Empty, |addr| session.calc().value(sheet, addr))
            })
            .collect(),
        None => Vec::new(),
    };
    Outcome {
        sheets: session
            .calc()
            .workbook()
            .sheets()
            .iter()
            .map(|s| s.name.clone())
            .collect(),
        values,
        cross_sheet: [content_text(&session, "B4"), content_text(&session, "B5")],
        status: session.status().map(|status| status.key),
        unsaved: session.document().unsaved,
        saved,
    }
}

/// Checks the end state on `kind`: the six sheets in tab order, the edited input and its
/// dependents recalculated, the cross-sheet formulas unchanged, and the file saved and reopened.
pub fn check(kind: HostKind, events: &[RawEvent]) -> Result<(), String> {
    let got = run(kind, events);
    let fail = |why: &str| Err(format!("us8 on {kind:?}: {why}: got {got:?}"));
    if got.sheets != SHEETS {
        return fail("the sheets load in tab order");
    }
    let want: Vec<Value> = EXPECTED_VALUES.iter().map(|n| Value::Number(*n)).collect();
    if got.values != want {
        return fail("the edit reaches every dependent and nothing else changes");
    }
    let cross = [
        Some("='Costs 2026'!A1".to_owned()),
        Some("=SUM(Jan:Mar!B2)".to_owned()),
    ];
    if got.cross_sheet != cross {
        return fail("the cross-sheet formulas keep their text through save and reopen");
    }
    if got.status != Some(StringKey::StatusLoaded) {
        return fail("the reopened file reports Loaded");
    }
    if got.unsaved || !got.saved {
        return fail("the save completed and cleared unsaved");
    }
    Ok(())
}
