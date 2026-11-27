//! Shared US4 scenarios (T099; spec US4 Independent Test): startup loading from `?file=` on the web
//! and from the positional argument on native (the FR-051 difference), and Push Server success and
//! failure. Each case replays through `FakeHost` on both hosts. Startup differs by host, so each
//! case takes its startup configuration and its expected state per host.

use crate::fake_host::FakeHost;
use crate::scenarios::s002::{CLOCK, us3};
use crate::{Snapshot, replay_into};
use proto123_engine::{HostKind, Mode, Session, StartupConfig, StringKey, files};
use proto123_theme::high_contrast;
use proto123_tui::RawEvent;
use std::collections::BTreeMap;

/// The page a web session runs on (shared with US3).
const PAGE: &str = us3::PAGE;

/// What a pushed file must match once the case ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pushed {
    pub name: String,
    /// The pushed bytes equal what a local save would write at the same time (FR-038).
    pub matches_save: bool,
}

/// What a case must show at its end, on either host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub snapshot: Snapshot,
    pub status: Option<StringKey>,
    pub unsaved: bool,
    pub pushed: Option<Pushed>,
}

/// One shared case: its startup configuration and push behavior, and the state it must end in.
pub struct Case {
    pub name: &'static str,
    pub startup: fn(HostKind) -> StartupConfig,
    pub script: fn(HostKind) -> String,
    /// The message every push answers with, when the server refuses it.
    pub push_failure: Option<&'static str>,
    pub expect: fn(HostKind) -> Outcome,
}

fn outcome(
    active: &str,
    cells: &[(&str, &str)],
    status: Option<StringKey>,
    unsaved: bool,
    pushed: Option<Pushed>,
) -> Outcome {
    Outcome {
        snapshot: Snapshot {
            mode: Mode::Ready,
            active: active.to_owned(),
            cells: cells
                .iter()
                .map(|(a, v)| ((*a).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        },
        status,
        unsaved,
        pushed,
    }
}

/// A configuration with the host's page (web) or nothing (native), and push as given.
fn base(kind: HostKind, push_configured: bool) -> StartupConfig {
    StartupConfig {
        page_url: (kind == HostKind::Web).then(|| PAGE.to_owned()),
        push_configured,
        ..StartupConfig::default()
    }
}

fn budget_startup(kind: HostKind) -> StartupConfig {
    match kind {
        HostKind::Web => StartupConfig {
            page_url: Some(format!("{PAGE}?file=/app/budget.ods")),
            ..StartupConfig::default()
        },
        HostKind::Native => StartupConfig {
            startup_source: Some("budget.ods".to_owned()),
            ..StartupConfig::default()
        },
    }
}

fn missing_startup(kind: HostKind) -> StartupConfig {
    match kind {
        HostKind::Web => StartupConfig {
            page_url: Some(format!("{PAGE}?file=/app/missing.ods")),
            ..StartupConfig::default()
        },
        HostKind::Native => StartupConfig {
            startup_source: Some("missing.ods".to_owned()),
            ..StartupConfig::default()
        },
    }
}

fn pushing(kind: HostKind) -> StartupConfig {
    base(kind, true)
}

fn not_pushing(kind: HostKind) -> StartupConfig {
    base(kind, false)
}

/// The workbook name a new document is saved and pushed under (FR-017).
const PUSH_NAME: &str = "workbook.ods";

/// The cases, in the order the specification lists them.
pub fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "us4_startup_loads_the_named_file",
            startup: budget_startup,
            script: |_| String::new(),
            push_failure: None,
            expect: |_| {
                outcome(
                    "A1",
                    &[("A1", "42")],
                    Some(StringKey::StatusLoaded),
                    false,
                    None,
                )
            },
        },
        Case {
            name: "us4_failed_startup_leaves_an_empty_workbook",
            startup: missing_startup,
            script: |_| String::new(),
            push_failure: None,
            expect: |kind| match kind {
                HostKind::Web => outcome("A1", &[], Some(StringKey::StatusIoHttp), false, None),
                HostKind::Native => {
                    outcome("A1", &[], Some(StringKey::StatusIoNotFound), false, None)
                }
            },
        },
        Case {
            name: "us4_push_sends_the_workbook_to_the_server",
            startup: pushing,
            script: |_| "7<enter>/FP".to_owned(),
            push_failure: None,
            expect: |_| {
                outcome(
                    "A2",
                    &[("A1", "7")],
                    Some(StringKey::StatusPushed),
                    false,
                    Some(Pushed {
                        name: PUSH_NAME.to_owned(),
                        matches_save: true,
                    }),
                )
            },
        },
        Case {
            name: "us4_failed_push_keeps_the_workbook_unsaved",
            startup: pushing,
            script: |_| "7<enter>/FP".to_owned(),
            push_failure: Some("connection refused"),
            expect: |_| {
                outcome(
                    "A2",
                    &[("A1", "7")],
                    Some(StringKey::StatusPushFailed),
                    true,
                    None,
                )
            },
        },
        Case {
            name: "us4_push_without_a_destination_sends_nothing",
            startup: not_pushing,
            script: |_| "7<enter>/FP".to_owned(),
            push_failure: None,
            expect: |_| {
                outcome(
                    "A2",
                    &[("A1", "7")],
                    Some(StringKey::StatusPushNotConfigured),
                    true,
                    None,
                )
            },
        },
    ]
}

/// Replays `events` for one case on one host and returns the state it ends in.
pub fn run(case: &Case, kind: HostKind, events: &[RawEvent]) -> Outcome {
    let mut session = Session::new(high_contrast(), kind);
    let mut fake: FakeHost = us3::host();
    fake.push_failure = case.push_failure.map(str::to_owned);
    session.start((case.startup)(kind));
    fake.run(&mut session);
    let snapshot = replay_into(&mut session, events, &mut fake);
    let pushed = fake.pushes.last().map(|(name, bytes)| Pushed {
        name: name.clone(),
        matches_save: *bytes == files::encode(session.calc().workbook(), CLOCK),
    });
    Outcome {
        snapshot,
        status: session.status().map(|status| status.key),
        unsaved: session.document().unsaved,
        pushed,
    }
}

/// Checks that a case ends in its expected state on `kind`.
pub fn check(case: &Case, kind: HostKind, events: &[RawEvent]) -> Result<(), String> {
    let got = run(case, kind, events);
    let expected = (case.expect)(kind);
    if got == expected {
        Ok(())
    } else {
        Err(format!(
            "{} on {kind:?}: expected {expected:?}, got {got:?}",
            case.name
        ))
    }
}
