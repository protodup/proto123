//! Shared US3 scenarios (T091; spec US3 Independent Test): discard confirmation, open, load from a
//! URL, each failure path with unchanged state, the busy refusal, and `Esc` cancel. Every case
//! replays through `FakeHost` on the web and native hosts and must end in the same state. The keys
//! are shared except where a host's own dialog differs (Open: a path prompt on native, the
//! picker on web), so those cases take a per-host script.

use crate::fake_host::{FakeHost, Response};
use crate::scenarios::s002::CLOCK;
use crate::{Snapshot, replay_into};
use proto123_coord::RefAddr;
use proto123_engine::{HostKind, Session, StringKey, files};
use proto123_model::{CellContent, Workbook};
use proto123_theme::high_contrast;
use proto123_tui::RawEvent;

/// The page a web session runs on. Relative addresses resolve against it (FR-036).
pub const PAGE: &str = "https://example.org/app/index.html";
/// Same origin as the page: fetched in same-origin mode on web.
pub const BUDGET_URL: &str = "https://example.org/app/budget.ods";
/// Answers 404.
pub const MISSING_URL: &str = "https://example.org/app/missing.ods";
/// Answers with bytes that are not a package.
pub const BROKEN_URL: &str = "https://example.org/app/broken.ods";
/// Clears the native prompt's prefilled `https://` (the web prompt starts empty).
const CLEAR: &str = "<end><bs><bs><bs><bs><bs><bs><bs><bs>";

/// What a case must show at its end, on either host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub snapshot: Snapshot,
    pub status: Option<StringKey>,
}

/// One shared case: its keys (per host where they differ), whether fetches stay pending, and the
/// state it must end in.
pub struct Case {
    pub name: &'static str,
    pub script: fn(HostKind) -> String,
    pub hold_fetches: bool,
    pub expect: Outcome,
}

fn outcome(active: &str, cells: &[(&str, &str)], status: Option<StringKey>) -> Outcome {
    Outcome {
        snapshot: Snapshot {
            mode: proto123_engine::Mode::Ready,
            active: active.to_owned(),
            cells: cells
                .iter()
                .map(|(a, v)| ((*a).to_owned(), (*v).to_owned()))
                .collect(),
        },
        status,
    }
}

/// The cases, in the order the specification lists them.
pub fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "us3_load_url_into_an_empty_workbook",
            script: |_| format!("/FL{CLEAR}{BUDGET_URL}<enter>"),
            hold_fetches: false,
            expect: outcome("A1", &[("A1", "42")], Some(StringKey::StatusLoaded)),
        },
        Case {
            name: "us3_discard_no_keeps_the_work",
            script: |_| "7<enter>/FL<esc>".to_owned(),
            hold_fetches: false,
            expect: outcome("A2", &[("A1", "7")], None),
        },
        Case {
            name: "us3_discard_yes_then_load_url_replaces_the_work",
            script: |_| format!("7<enter>/FL<left><enter>{CLEAR}{BUDGET_URL}<enter>"),
            hold_fetches: false,
            expect: outcome("A1", &[("A1", "42")], Some(StringKey::StatusLoaded)),
        },
        Case {
            name: "us3_missing_url_keeps_the_work",
            script: |_| format!("7<enter>/FL<left><enter>{CLEAR}{MISSING_URL}<enter>"),
            hold_fetches: false,
            expect: outcome("A2", &[("A1", "7")], Some(StringKey::StatusIoHttp)),
        },
        Case {
            name: "us3_corrupt_url_keeps_the_work",
            script: |_| format!("7<enter>/FL<left><enter>{CLEAR}{BROKEN_URL}<enter>"),
            hold_fetches: false,
            expect: outcome("A2", &[("A1", "7")], Some(StringKey::StatusLoadNotPackage)),
        },
        Case {
            name: "us3_open_after_discard_confirmation",
            script: open_script,
            hold_fetches: false,
            expect: outcome("A1", &[("A1", "42")], Some(StringKey::StatusLoaded)),
        },
        Case {
            name: "us3_busy_refuses_edits_while_a_load_is_pending",
            script: |_| format!("/FL{CLEAR}{BUDGET_URL}<enter><right><c-z>"),
            hold_fetches: true,
            expect: outcome("B1", &[], Some(StringKey::StatusIoBusy)),
        },
        Case {
            name: "us3_esc_cancels_a_pending_load",
            script: |_| format!("/FL{CLEAR}{BUDGET_URL}<enter><esc>"),
            hold_fetches: true,
            expect: outcome("A1", &[], Some(StringKey::StatusLoadCancelled)),
        },
    ]
}

/// Open after the discard question: a path prompt on native, the picker on web.
fn open_script(kind: HostKind) -> String {
    match kind {
        HostKind::Native => "7<enter><c-o><left><enter>budget.ods<enter>".to_owned(),
        HostKind::Web => "7<enter><c-o><left><enter>".to_owned(),
    }
}

/// The fixture both hosts share: a workbook holding 42 at `A1` under every name a case loads.
pub fn budget_bytes() -> Vec<u8> {
    let mut wb = Workbook::new();
    let Some(id) = wb.sheets().first().map(|s| s.id) else {
        return files::encode(&wb, CLOCK);
    };
    let _ = wb.set_name(id, "Budget");
    if let (Some(sheet), Some(addr)) = (wb.sheet_mut(id), RefAddr::parse("A1").map(|r| r.addr)) {
        sheet
            .cells
            .set_content(addr, Some(CellContent::Number(42.0)));
    }
    files::encode(&wb, CLOCK)
}

/// The fake host every case runs against.
pub fn host() -> FakeHost {
    let mut host = FakeHost::new(CLOCK);
    host.urls
        .insert(BUDGET_URL.to_owned(), Response::Body(budget_bytes()));
    host.urls
        .insert(MISSING_URL.to_owned(), Response::Status(404));
    host.urls.insert(
        BROKEN_URL.to_owned(),
        Response::Body(b"not a package".to_vec()),
    );
    host.files.insert("budget.ods".to_owned(), budget_bytes());
    host.picks
        .push_back(Some(("budget.ods".to_owned(), budget_bytes())));
    host
}

/// Replays `events` for one case on one host and returns the state it ends in.
pub fn run(case: &Case, kind: HostKind, events: &[RawEvent]) -> Outcome {
    let mut session = Session::new(high_contrast(), kind);
    if kind == HostKind::Web {
        session.set_web_page(Some(PAGE), false);
    }
    let mut fake = host();
    fake.hold_fetches = case.hold_fetches;
    let snapshot = replay_into(&mut session, events, &mut fake);
    Outcome {
        snapshot,
        status: session.status().map(|status| status.key),
    }
}

/// Checks that a case ends in its expected state on `kind`.
pub fn check(case: &Case, kind: HostKind, events: &[RawEvent]) -> Result<(), String> {
    let got = run(case, kind, events);
    if got == case.expect {
        Ok(())
    } else {
        Err(format!(
            "{} on {kind:?}: expected {:?}, got {got:?}",
            case.name, case.expect
        ))
    }
}
