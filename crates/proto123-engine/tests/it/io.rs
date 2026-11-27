use crate::common::{session, type_keys};
use proto123_engine::io::{IoBusy, MAX_INPUT_BYTES, PICKER_ACCEPT};
use proto123_engine::{
    Command, CommandId, Document, Effect, Intent, IoError, PendingKind, REGISTRY, Session, Then,
    UtcMillis,
};
use proto123_model::{CellContent, Workbook};

const NOW: UtcMillis = UtcMillis(1_700_000_000_000);

/// Everything a failed or stale result must leave alone: the cells on every sheet, the undo and
/// redo availability, and the unsaved flag.
#[derive(Debug, PartialEq)]
struct Snapshot {
    cells: Vec<(u32, u32, u32, CellContent)>,
    can_undo: bool,
    can_redo: bool,
    unsaved: bool,
}

fn snapshot(s: &Session) -> Snapshot {
    let mut cells = Vec::new();
    for ws in s.calc().workbook().sheets() {
        for (addr, cell) in ws.cells.iter() {
            cells.push((ws.id.0, addr.col(), addr.row(), cell.content.clone()));
        }
    }
    cells.sort_by_key(|c| (c.0, c.1, c.2));
    Snapshot {
        cells,
        can_undo: s.can_undo(),
        can_redo: s.can_redo(),
        unsaved: s.document().unsaved,
    }
}

fn commit(s: &mut Session, text: &str) {
    type_keys(s, text);
    s.dispatch(Command::CellCommitEdit(Then::Stay));
}

#[test]
fn queued_effects_come_out_in_order_and_the_queue_empties() {
    let mut s = session();
    s.queue(Intent::CancelFetch { token: 5 });
    s.queue(Intent::UnsavedChanged(true));
    assert_eq!(
        s.take_effects(NOW),
        vec![
            Effect::CancelFetch { token: 5 },
            Effect::UnsavedChanged(true)
        ]
    );
    assert!(s.take_effects(NOW).is_empty());
}

#[test]
fn a_picker_effect_carries_the_core_accept_list_and_size_limit() {
    let mut s = session();
    let token = s.start_pick();
    s.queue(Intent::PickFile { token });
    assert_eq!(
        s.take_effects(NOW),
        vec![Effect::PickFile {
            token,
            accept: PICKER_ACCEPT,
            max_bytes: MAX_INPUT_BYTES,
        }]
    );
}

#[test]
fn only_one_operation_is_pending_at_a_time() {
    let mut s = session();
    let token = s
        .start_pending(PendingKind::ReadFile)
        .expect("nothing pending yet");
    let push = PendingKind::Push {
        name: "a.ods".to_owned(),
        revision: 0,
    };
    assert_eq!(s.start_pending(push), Err(IoBusy));
    assert_eq!(s.pending().map(|p| p.token), Some(token));
}

#[test]
fn each_unsaved_transition_is_queued_exactly_once() {
    let mut s = session();
    commit(&mut s, "1");
    commit(&mut s, "2");
    assert_eq!(s.take_effects(NOW), vec![Effect::UnsavedChanged(true)]);

    s.replace_workbook(Workbook::new(), Document::new());
    assert_eq!(s.take_effects(NOW), vec![Effect::UnsavedChanged(false)]);

    s.replace_workbook(Workbook::new(), Document::new());
    assert!(s.take_effects(NOW).is_empty(), "no transition, no effect");
}

#[test]
fn stale_or_unknown_results_change_nothing() {
    let mut s = session();
    commit(&mut s, "1");
    s.take_effects(NOW);
    let token = s.start_pending(PendingKind::ReadFile).expect("idle");
    let before = snapshot(&s);

    let stale = token + 1;
    let results = [
        Command::IoLoaded {
            token: stale,
            name: "late.ods".to_owned(),
            bytes: vec![0x50, 0x4b],
            resolved: None,
        },
        Command::IoFailed {
            token: stale,
            error: IoError::Network,
        },
        Command::IoWritten {
            token: 0,
            resolved_path: "/late.ods".to_owned(),
        },
        Command::IoPushed {
            token: stale,
            result: Err("late".to_owned()),
        },
        Command::IoPickerCancelled { token: stale },
        Command::IoCancel,
    ];
    for command in results {
        s.dispatch(command);
        assert_eq!(snapshot(&s), before);
        assert!(s.status().is_none());
    }
    assert_eq!(s.pending().map(|p| p.token), Some(token));
}

#[test]
fn a_failure_for_the_pending_token_clears_it_and_names_the_code() {
    let mut s = session();
    let token = s.start_pending(PendingKind::ReadFile).expect("idle");
    s.dispatch(Command::IoFailed {
        token,
        error: IoError::NotFound,
    });
    assert!(s.pending().is_none());
    assert_eq!(
        s.status().map(|st| st.message()),
        Some("The file was not found".to_owned())
    );
}

#[test]
fn a_cancelled_failure_is_silent() {
    let mut s = session();
    let token = s
        .start_pending(PendingKind::Fetch {
            cancellable: true,
            url: "https://example.org/a.ods".to_owned(),
        })
        .expect("idle");
    s.dispatch(Command::IoFailed {
        token,
        error: IoError::Cancelled,
    });
    assert!(s.pending().is_none());
    assert!(s.status().is_none());
}

#[test]
fn escape_cancels_a_pending_fetch_and_ignores_its_late_result() {
    let mut s = session();
    let token = s
        .start_pending(PendingKind::Fetch {
            cancellable: true,
            url: "https://example.org/a.ods".to_owned(),
        })
        .expect("idle");
    s.dispatch(Command::IoCancel);
    assert!(s.pending().is_none());
    assert_eq!(s.take_effects(NOW), vec![Effect::CancelFetch { token }]);

    let before = snapshot(&s);
    s.dispatch(Command::IoLoaded {
        token,
        name: "late.ods".to_owned(),
        bytes: Vec::new(),
        resolved: None,
    });
    assert_eq!(snapshot(&s), before);
}

#[test]
fn a_cancelled_picker_changes_nothing() {
    let mut s = session();
    let token = s.start_pick();
    let before = snapshot(&s);
    s.dispatch(Command::IoPickerCancelled { token });
    assert_eq!(snapshot(&s), before);
    assert!(s.pending().is_none());
}

#[test]
fn every_result_command_is_registered() {
    for id in [
        CommandId::IoLoaded,
        CommandId::IoFailed,
        CommandId::IoWritten,
        CommandId::IoPushed,
        CommandId::IoPickerCancelled,
        CommandId::IoCancel,
    ] {
        assert!(REGISTRY.iter().any(|spec| spec.id == id), "{id:?} missing");
    }
}
