use crate::common::{addr, session, type_keys};
use proto123_engine::{
    Command, ConfirmKind, Continuation, Document, Prompt, Session, Source, SourceFormat, Then,
};
use proto123_model::Workbook;

fn commit_value(s: &mut Session, text: &str) {
    type_keys(s, text);
    s.dispatch(Command::CellCommitEdit(Then::Stay));
}

#[test]
fn a_new_session_is_an_unsaved_free_workbook_named_workbook() {
    let s = session();
    let d = s.document();
    assert!(!d.unsaved);
    assert_eq!(d.name, "workbook");
    assert_eq!(d.format, SourceFormat::New);
    assert_eq!(d.source, Source::None);
    assert_eq!(d.proposed_ods_name(), "workbook.ods");
}

#[test]
fn every_applied_step_marks_unsaved_and_advances_the_revision() {
    let mut s = session();
    commit_value(&mut s, "1");
    assert!(s.document().unsaved);
    assert_eq!(s.document().revision, 1);

    s.dispatch(Command::EditUndo);
    assert!(s.document().unsaved, "undo is a step too");
    assert_eq!(s.document().revision, 2);

    s.dispatch(Command::EditRedo);
    assert_eq!(s.document().revision, 3);
}

#[test]
fn new_asks_for_confirmation_only_when_unsaved() {
    let mut s = session();
    s.dispatch(Command::FileNewWorkbook);
    assert!(
        s.prompt().is_none(),
        "a saved, empty workbook starts over silently"
    );

    commit_value(&mut s, "1");
    s.dispatch(Command::FileNewWorkbook);
    assert!(matches!(
        s.prompt(),
        Some(Prompt::Confirm {
            kind: ConfirmKind::Discard(Continuation::New),
            ..
        })
    ));
}

#[test]
fn a_replaced_workbook_starts_saved_under_its_own_name() {
    let mut s = session();
    commit_value(&mut s, "1");
    s.replace_workbook(
        Workbook::new(),
        Document {
            name: "Costs".to_owned(),
            source: Source::Path("/data/Costs.ods".to_owned()),
            format: SourceFormat::Ods,
            unsaved: true,
            revision: 0,
        },
    );
    let d = s.document();
    assert!(
        !d.unsaved,
        "a loaded document is saved, whatever the caller passed"
    );
    assert!(
        d.revision > 1,
        "the revision keeps counting so old saves cannot match"
    );
    assert_eq!(d.proposed_ods_name(), "Costs.ods");
    assert_eq!(s.active(), addr("A1"));
    assert!(!s.can_undo());
}
