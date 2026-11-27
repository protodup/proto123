//! Startup loading and Push Server (T092; contracts/host-io.md §5, data-model "HostKind,
//! StartupConfig", FR-015, FR-036 to FR-040, FR-045).

use crate::common::{session, type_keys};
use proto123_engine::files::encode;
use proto123_engine::{
    Command, DETAIL_MAX_CHARS, Effect, FetchMode, HostKind, IoError, Session, StartupConfig,
    StringKey, Then, UtcMillis,
};

const NOW: UtcMillis = UtcMillis(1_700_000_000_000);
const PAGE: &str = "https://example.org/app/index.html";

fn web(config: StartupConfig) -> Session {
    let mut s = Session::new(proto123_theme::high_contrast(), HostKind::Web);
    s.start(config);
    s
}

fn native(config: StartupConfig) -> Session {
    let mut s = session();
    s.start(config);
    s
}

fn page_with(query: &str) -> StartupConfig {
    StartupConfig {
        page_url: Some(format!("{PAGE}{query}")),
        ..StartupConfig::default()
    }
}

/// The effects queued so far, with the unsaved-state notices left out.
fn effects(s: &mut Session) -> Vec<Effect> {
    s.take_effects(NOW)
        .into_iter()
        .filter(|e| !matches!(e, Effect::UnsavedChanged(_)))
        .collect()
}

fn status_key(s: &Session) -> Option<StringKey> {
    s.status().map(|st| st.key)
}

fn commit_value(s: &mut Session, text: &str) {
    type_keys(s, text);
    s.dispatch(Command::CellCommitEdit(Then::Stay));
}

fn push_config() -> StartupConfig {
    StartupConfig {
        push_configured: true,
        ..StartupConfig::default()
    }
}

/// The fetch a startup queued, as `(url, mode)`.
fn fetch_of(effects: &[Effect]) -> Option<(String, FetchMode, u64)> {
    effects.iter().find_map(|e| match e {
        Effect::Fetch {
            url, mode, token, ..
        } => Some((url.clone(), *mode, *token)),
        _ => None,
    })
}

#[test]
fn web_startup_fetches_the_query_file_from_the_same_origin() {
    let mut s = web(page_with("?file=/data/a.ods"));
    let queued = effects(&mut s);
    assert_eq!(
        fetch_of(&queued).map(|(url, mode, _)| (url, mode)),
        Some((
            "https://example.org/data/a.ods".to_owned(),
            FetchMode::SameOrigin
        ))
    );
    assert_eq!(queued.len(), 1, "nothing else is queued: {queued:?}");
    assert_eq!(status_key(&s), Some(StringKey::StatusLoading));
}

#[test]
fn the_configured_file_is_used_only_without_the_query_parameter() {
    let config = StartupConfig {
        initial_file: Some("budget.ods".to_owned()),
        ..page_with("")
    };
    let mut s = web(config);
    let (url, _, _) = fetch_of(&effects(&mut s)).expect("configured file fetched");
    assert_eq!(url, "https://example.org/app/budget.ods");

    let config = StartupConfig {
        initial_file: Some("budget.ods".to_owned()),
        ..page_with("?file=/data/a.ods")
    };
    let mut s = web(config);
    let (url, _, _) = fetch_of(&effects(&mut s)).expect("query file fetched");
    assert_eq!(url, "https://example.org/data/a.ods");
}

#[test]
fn an_empty_query_parameter_falls_back_to_the_configured_file() {
    let config = StartupConfig {
        initial_file: Some("budget.ods".to_owned()),
        ..page_with("?file=")
    };
    let mut s = web(config);
    let (url, _, _) = fetch_of(&effects(&mut s)).expect("configured file fetched");
    assert_eq!(url, "https://example.org/app/budget.ods");
}

#[test]
fn a_cross_origin_startup_file_is_refused_unless_the_site_allows_it() {
    let refused = page_with("?file=https://files.example.net/a.ods");
    let mut s = web(refused.clone());
    assert!(
        effects(&mut s).is_empty(),
        "a refused startup load queues nothing"
    );
    assert_eq!(status_key(&s), Some(StringKey::StatusCrossOriginRefused));

    let allowed = StartupConfig {
        allow_cross_origin: true,
        ..refused
    };
    let mut s = web(allowed);
    let (url, mode, _) = fetch_of(&effects(&mut s)).expect("allowed fetch queued");
    assert_eq!(url, "https://files.example.net/a.ods");
    assert_eq!(mode, FetchMode::Cors);
}

#[test]
fn a_failed_startup_load_leaves_the_empty_workbook_with_the_reason() {
    let mut s = web(page_with("?file=/data/missing.ods"));
    let (_, _, token) = fetch_of(&effects(&mut s)).expect("startup fetch");
    s.dispatch(Command::IoFailed {
        token,
        error: IoError::Http { status: 404 },
    });
    assert_eq!(status_key(&s), Some(StringKey::StatusIoHttp));
    let empty = session();
    assert_eq!(
        encode(s.calc().workbook(), NOW),
        encode(empty.calc().workbook(), NOW),
        "the workbook is still the empty one"
    );
    assert!(!s.document().unsaved);
}

#[test]
fn native_startup_reads_a_path_and_fetches_a_web_address() {
    let mut s = native(StartupConfig {
        startup_source: Some("budget.ods".to_owned()),
        ..StartupConfig::default()
    });
    let queued = effects(&mut s);
    assert!(
        matches!(queued.as_slice(), [Effect::ReadFile { path, .. }] if path == "budget.ods"),
        "a path is read: {queued:?}"
    );

    let mut s = native(StartupConfig {
        startup_source: Some("https://example.org/a.ods".to_owned()),
        ..StartupConfig::default()
    });
    let (url, mode, _) = fetch_of(&effects(&mut s)).expect("web address fetched");
    assert_eq!(url, "https://example.org/a.ods");
    assert_eq!(mode, FetchMode::Cors);
}

#[test]
fn push_without_a_configured_destination_shows_the_reason_and_sends_nothing() {
    let mut s = native(StartupConfig::default());
    s.dispatch(Command::FilePushServer);
    assert_eq!(status_key(&s), Some(StringKey::StatusPushNotConfigured));
    assert!(effects(&mut s).is_empty());
}

#[test]
fn a_second_push_while_one_is_pending_is_refused() {
    let mut s = native(push_config());
    s.dispatch(Command::FilePushServer);
    assert!(matches!(effects(&mut s).as_slice(), [Effect::Push { .. }]));
    s.dispatch(Command::FilePushServer);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    assert!(effects(&mut s).is_empty());
}

#[test]
fn push_bytes_are_the_save_bytes_at_the_same_time() {
    let mut s = native(push_config());
    commit_value(&mut s, "7");
    s.dispatch(Command::FilePushServer);
    let queued = effects(&mut s);
    let Some(Effect::Push { name, bytes, .. }) = queued.first() else {
        panic!("a push effect: {queued:?}");
    };
    assert_eq!(name, &s.document().proposed_ods_name());
    assert_eq!(bytes, &encode(s.calc().workbook(), NOW));
}

#[test]
fn an_edit_while_a_push_is_pending_does_not_change_the_sent_bytes() {
    let mut s = native(push_config());
    commit_value(&mut s, "7");
    s.dispatch(Command::FilePushServer);
    let sent = effects(&mut s);
    let before = encode(s.calc().workbook(), NOW);

    commit_value(&mut s, "8");
    let Some(Effect::Push { bytes, .. }) = sent.first() else {
        panic!("a push effect: {sent:?}");
    };
    assert_eq!(bytes, &before, "the bytes were fixed when the push started");
    assert_ne!(
        encode(s.calc().workbook(), NOW),
        before,
        "the edit did land"
    );
}

#[test]
fn a_successful_push_clears_unsaved_when_nothing_changed_after_capture() {
    let mut s = native(push_config());
    commit_value(&mut s, "7");
    s.dispatch(Command::FilePushServer);
    let token = match effects(&mut s).first() {
        Some(Effect::Push { token, .. }) => *token,
        other => panic!("a push effect: {other:?}"),
    };
    assert!(s.document().unsaved);
    s.dispatch(Command::IoPushed {
        token,
        result: Ok(()),
    });
    assert!(!s.document().unsaved);
    assert!(
        s.take_effects(NOW).contains(&Effect::UnsavedChanged(false)),
        "the cleared flag is reported to the host"
    );
    assert_eq!(status_key(&s), Some(StringKey::StatusPushed));
}

#[test]
fn a_failed_push_shows_its_message_cut_and_without_control_characters() {
    let mut s = native(push_config());
    commit_value(&mut s, "7");
    s.dispatch(Command::FilePushServer);
    let token = match effects(&mut s).first() {
        Some(Effect::Push { token, .. }) => *token,
        other => panic!("a push effect: {other:?}"),
    };
    let message = format!("bad\u{7}\u{1b}[31m{}", "x".repeat(400));
    s.dispatch(Command::IoPushed {
        token,
        result: Err(message),
    });
    let status = s.status().expect("failure shown");
    assert_eq!(status.key, StringKey::StatusPushFailed);
    let detail = status.args.detail.clone().unwrap_or_default();
    assert_eq!(detail.chars().count(), DETAIL_MAX_CHARS);
    assert!(detail.chars().all(|c| !c.is_control()));
    assert!(detail.starts_with("bad[31m"));
    assert!(
        s.document().unsaved,
        "a failed push keeps the workbook unsaved"
    );
}

#[test]
fn an_edit_during_a_push_keeps_the_workbook_unsaved_after_success() {
    let mut s = native(push_config());
    commit_value(&mut s, "7");
    s.dispatch(Command::FilePushServer);
    let token = match effects(&mut s).first() {
        Some(Effect::Push { token, .. }) => *token,
        other => panic!("a push effect: {other:?}"),
    };
    commit_value(&mut s, "8");
    s.take_effects(NOW);

    s.dispatch(Command::IoPushed {
        token,
        result: Ok(()),
    });
    assert!(s.document().unsaved, "the later edit was not sent");
    assert!(
        !s.take_effects(NOW)
            .iter()
            .any(|e| matches!(e, Effect::UnsavedChanged(_))),
        "no transition is reported when the flag stays set"
    );
}

#[test]
fn push_progress_and_outcome_are_announced() {
    let mut s = native(push_config());
    commit_value(&mut s, "7");
    let started = s.dispatch(Command::FilePushServer);
    assert!(
        started
            .announce
            .as_deref()
            .is_some_and(|a| a.contains("Sending")),
        "start is announced: {:?}",
        started.announce
    );
    let token = match effects(&mut s).first() {
        Some(Effect::Push { token, .. }) => *token,
        other => panic!("a push effect: {other:?}"),
    };
    let done = s.dispatch(Command::IoPushed {
        token,
        result: Ok(()),
    });
    assert!(
        done.announce
            .as_deref()
            .is_some_and(|a| a.contains("Pushed")),
        "success is announced: {:?}",
        done.announce
    );
}

/// Regression: the first layout resize at startup used to clear the status a startup load had just
/// set, so the native loop hid the load's result before anyone read it.
#[test]
fn a_startup_result_survives_the_first_resize() {
    let mut s = native(StartupConfig {
        startup_source: Some("missing.ods".to_owned()),
        ..StartupConfig::default()
    });
    let queued = effects(&mut s);
    let Some(Effect::ReadFile { token, .. }) = queued.first() else {
        panic!("a read effect: {queued:?}");
    };
    s.dispatch(Command::IoFailed {
        token: *token,
        error: IoError::NotFound,
    });
    s.dispatch(Command::SessionResize { cols: 80, rows: 24 });
    assert_eq!(status_key(&s), Some(StringKey::StatusIoNotFound));
}
