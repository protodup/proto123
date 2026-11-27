//! Save and open through the host I/O protocol (T048; contracts/commands.md "Files",
//! contracts/host-io.md, data-model "Save (native)", "Load", and "Unsaved flag", FR-015 to
//! FR-021, FR-045, SC-009).

use crate::common::{addr, session, type_keys};
use proto123_engine::files::encode;
use proto123_engine::io::{MAX_INPUT_BYTES, PICKER_ACCEPT};
use proto123_engine::{
    Command, ConfirmKind, Effect, HostKind, IoError, Prompt, PromptButton, Session, Source,
    SourceFormat, StringKey, TextKind, Then, UtcMillis,
};
use proto123_model::{Alignment, CellContent, Workbook};
use proto123_theme::high_contrast;

const NOW: UtcMillis = UtcMillis(1_700_000_000_000);
const ODS_MIME: &str = "application/vnd.oasis.opendocument.spreadsheet";

fn web() -> Session {
    Session::new(high_contrast(), HostKind::Web)
}

fn commit_value(s: &mut Session, text: &str) {
    type_keys(s, text);
    s.dispatch(Command::CellCommitEdit(Then::Stay));
}

/// The single file effect the last command queued. `UnsavedChanged` is a separate notice and is
/// not counted.
fn only_effect(s: &mut Session) -> Effect {
    let mut effects: Vec<Effect> = s
        .take_effects(NOW)
        .into_iter()
        .filter(|e| !matches!(e, Effect::UnsavedChanged(_)))
        .collect();
    assert_eq!(effects.len(), 1, "one file effect expected");
    effects.remove(0)
}

fn token_of(effect: &Effect) -> u64 {
    match effect {
        Effect::WriteFile { token, .. } | Effect::ReadFile { token, .. } => *token,
        other => panic!("no token on {other:?}"),
    }
}

/// Types `text` into the open text prompt, one character at a time.
fn type_prompt(s: &mut Session, text: &str) {
    for c in text.chars() {
        s.dispatch(Command::PromptInput(c));
    }
}

/// A `.ods` file holding one number, saved as `Budget.ods`.
fn budget_file(value: f64) -> Vec<u8> {
    let mut wb = Workbook::new();
    let id = wb.sheets()[0].id;
    wb.set_name(id, "Budget").expect("unique name");
    wb.sheet_mut(id)
        .expect("sheet")
        .cells
        .set_content(addr("A1"), Some(CellContent::Number(value)));
    encode(&wb, NOW)
}

/// Opens `name` natively: the file is read, and the host answers with `bytes`.
fn open_native(s: &mut Session, name: &str, bytes: Vec<u8>) {
    s.dispatch(Command::FileOpen);
    type_prompt(s, name);
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(s));
    s.dispatch(Command::IoLoaded {
        token,
        name: name.to_owned(),
        bytes,
        resolved: Some(format!("/home/user/{name}")),
    });
}

#[test]
fn the_save_prompt_is_prefilled_with_the_proposed_name() {
    let mut s = session();
    s.dispatch(Command::FileSave);
    assert!(matches!(
        s.prompt(),
        Some(Prompt::Text { kind: TextKind::SavePath, text, .. }) if text == "workbook.ods"
    ));
}

#[test]
fn after_an_open_the_save_prompt_proposes_the_loaded_name() {
    let mut s = session();
    open_native(&mut s, "Budget.ods", budget_file(1.0));

    s.dispatch(Command::FileSave);
    assert!(matches!(
        s.prompt(),
        Some(Prompt::Text { kind: TextKind::SavePath, text, .. }) if text == "Budget.ods"
    ));
}

#[test]
fn a_save_name_gets_ods_appended_unless_it_already_ends_in_ods_in_any_case() {
    for (typed, expected) in [
        ("report", "report.ods"),
        ("Report.ODS", "Report.ODS"),
        ("notes.xlsx", "notes.xlsx.ods"),
    ] {
        let mut s = session();
        s.dispatch(Command::PromptOpenText {
            kind: TextKind::SavePath,
            initial: typed.to_owned(),
        });
        s.dispatch(Command::PromptSubmit);
        assert!(
            matches!(
                only_effect(&mut s),
                Effect::WriteFile { ref path, .. } if path == expected
            ),
            "{typed} should save as {expected}"
        );
    }
}

#[test]
fn an_empty_save_name_keeps_the_prompt_open_with_a_diagnostic() {
    let mut s = session();
    s.dispatch(Command::PromptOpenText {
        kind: TextKind::SavePath,
        initial: String::new(),
    });
    s.dispatch(Command::PromptSubmit);

    assert!(matches!(
        s.prompt(),
        Some(Prompt::Text {
            kind: TextKind::SavePath,
            ..
        })
    ));
    assert_eq!(
        s.status().map(|st| st.key),
        Some(StringKey::DiagFileNameEmpty)
    );
    assert!(s.take_effects(NOW).is_empty());
}

#[test]
fn a_native_save_queues_a_write_that_does_not_overwrite_yet() {
    let mut s = session();
    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);

    let expected = encode(s.calc().workbook(), NOW);
    match only_effect(&mut s) {
        Effect::WriteFile {
            path,
            bytes,
            overwrite,
            source,
            ..
        } => {
            assert_eq!(path, "workbook.ods");
            assert!(!overwrite);
            assert_eq!(source, None);
            assert_eq!(bytes, expected);
        }
        other => panic!("expected WriteFile, got {other:?}"),
    }
}

#[test]
fn an_exists_failure_asks_before_overwriting_with_no_focused() {
    let mut s = session();
    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));

    s.dispatch(Command::IoFailed {
        token,
        error: IoError::Exists,
    });

    assert!(matches!(
        s.prompt(),
        Some(Prompt::Confirm {
            kind: ConfirmKind::Overwrite { path },
            focus: PromptButton::No,
        }) if path == "workbook.ods"
    ));
}

#[test]
fn confirming_the_overwrite_queues_the_write_with_overwrite_set() {
    let mut s = session();
    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));
    s.dispatch(Command::IoFailed {
        token,
        error: IoError::Exists,
    });

    s.dispatch(Command::PromptFocus(PromptButton::Yes));
    s.dispatch(Command::PromptSubmit);

    assert!(matches!(
        only_effect(&mut s),
        Effect::WriteFile { ref path, overwrite: true, .. } if path == "workbook.ods"
    ));
}

#[test]
fn a_completed_save_clears_unsaved_and_records_the_file_it_wrote() {
    let mut s = session();
    commit_value(&mut s, "1");
    assert!(s.document().unsaved);

    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));
    s.dispatch(Command::IoWritten {
        token,
        resolved_path: "/work/workbook.ods".to_owned(),
    });

    let doc = s.document();
    assert!(!doc.unsaved);
    assert_eq!(doc.source, Source::Path("/work/workbook.ods".to_owned()));
    assert_eq!(doc.name, "workbook");
    assert_eq!(doc.format, SourceFormat::Ods);
}

#[test]
fn an_edit_made_while_the_save_runs_keeps_the_document_unsaved() {
    let mut s = session();
    commit_value(&mut s, "1");

    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));
    s.dispatch(Command::NavSelectCell(addr("B2")));
    commit_value(&mut s, "2");
    s.dispatch(Command::IoWritten {
        token,
        resolved_path: "/work/workbook.ods".to_owned(),
    });

    assert!(s.document().unsaved, "the second edit is not in the file");
    assert_eq!(
        s.document().source,
        Source::Path("/work/workbook.ods".to_owned())
    );
}

#[test]
fn any_other_failure_leaves_the_workbook_history_and_unsaved_flag_alone() {
    let mut s = session();
    commit_value(&mut s, "1");
    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));

    let cells = |s: &Session| {
        let mut out = Vec::new();
        for ws in s.calc().workbook().sheets() {
            for (at, cell) in ws.cells.iter() {
                out.push((ws.id.0, at.col(), at.row(), cell.content.clone()));
            }
        }
        out
    };
    let before = (cells(&s), s.can_undo(), s.can_redo(), s.document().unsaved);

    s.dispatch(Command::IoFailed {
        token,
        error: IoError::Permission,
    });

    assert_eq!(
        (cells(&s), s.can_undo(), s.can_redo(), s.document().unsaved),
        before
    );
    assert_eq!(
        s.status().map(|st| st.key),
        Some(StringKey::StatusIoPermission)
    );
}

#[test]
fn a_web_save_downloads_the_bytes_stamped_at_drain_time_and_clears_unsaved() {
    let mut s = web();
    commit_value(&mut s, "1");

    s.dispatch(Command::FileSave);
    s.dispatch(Command::PromptSubmit);

    let expected = encode(s.calc().workbook(), NOW);
    let effects = s.take_effects(NOW);
    assert!(effects.contains(&Effect::Download {
        name: "workbook.ods".to_owned(),
        bytes: expected,
        mime: ODS_MIME.to_owned(),
    }));
    assert!(!s.document().unsaved);
}

#[test]
fn a_native_open_reads_the_typed_path_up_to_the_input_limit() {
    let mut s = session();
    s.dispatch(Command::FileOpen);
    type_prompt(&mut s, "budget.ods");
    s.dispatch(Command::PromptSubmit);

    assert!(matches!(
        only_effect(&mut s),
        Effect::ReadFile { ref path, max_bytes, .. }
            if path == "budget.ods" && max_bytes == MAX_INPUT_BYTES
    ));
}

#[test]
fn a_web_open_asks_the_browser_for_a_file_instead() {
    let mut s = web();
    s.dispatch(Command::FileOpen);

    assert!(matches!(
        only_effect(&mut s),
        Effect::PickFile { accept, max_bytes, .. }
            if accept == PICKER_ACCEPT && max_bytes == MAX_INPUT_BYTES
    ));
}

#[test]
fn a_loaded_ods_replaces_the_workbook_with_sheet_one_at_a1_and_no_history() {
    let mut s = session();
    commit_value(&mut s, "1");
    assert!(s.can_undo());

    // Opening with unsaved work asks first; `Yes` discards it.
    s.dispatch(Command::FileOpen);
    assert!(matches!(
        s.prompt(),
        Some(Prompt::Confirm {
            focus: PromptButton::No,
            ..
        })
    ));
    s.dispatch(Command::PromptFocus(PromptButton::Yes));
    s.dispatch(Command::PromptSubmit);
    type_prompt(&mut s, "budget.ods");
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));

    s.dispatch(Command::IoLoaded {
        token,
        name: "budget.ods".to_owned(),
        bytes: budget_file(7.0),
        resolved: Some("/home/user/budget.ods".to_owned()),
    });

    assert_eq!(s.active_sheet(), s.calc().workbook().sheets()[0].id);
    assert_eq!(s.active(), addr("A1"));
    assert!(!s.can_undo());
    assert!(!s.document().unsaved);
    assert_eq!(s.document().name, "budget");
    assert_eq!(s.status().map(|st| st.key), Some(StringKey::StatusLoaded));

    // FR-020: the history was cleared by the load, so undo has nothing to do.
    s.dispatch(Command::EditUndo);
    assert_eq!(
        s.status().map(|st| st.key),
        Some(StringKey::StatusNothingToUndo)
    );
}

#[test]
fn the_reply_announcement_carries_the_saved_downloaded_and_loaded_messages() {
    let mut native = session();
    native.dispatch(Command::FileSave);
    native.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut native));
    let out = native.dispatch(Command::IoWritten {
        token,
        resolved_path: "/work/workbook.ods".to_owned(),
    });
    let saved = native.status().expect("saved status").message();
    assert!(out.announce.is_some_and(|a| a.contains(&saved)));

    let mut browser = web();
    browser.dispatch(Command::FileSave);
    let out = browser.dispatch(Command::PromptSubmit);
    let downloaded = browser.status().expect("downloaded status").message();
    assert!(out.announce.is_some_and(|a| a.contains(&downloaded)));

    let mut loader = session();
    loader.dispatch(Command::FileOpen);
    type_prompt(&mut loader, "budget.ods");
    loader.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut loader));
    let out = loader.dispatch(Command::IoLoaded {
        token,
        name: "budget.ods".to_owned(),
        bytes: budget_file(2.0),
        resolved: None,
    });
    let loaded = loader.status().expect("loaded status").message();
    assert!(out.announce.is_some_and(|a| a.contains(&loaded)));
}

#[test]
fn a_reversed_across_sheet_span_loads_in_tab_order() {
    use proto123_engine::files::decode;
    use proto123_formula::{Flavour, Formula};
    use proto123_model::Worksheet;

    let mut wb = Workbook::new();
    let jan = wb.sheets()[0].id;
    wb.set_name(jan, "Jan").unwrap();
    let mar = wb.alloc_id();
    wb.insert_sheet(1, Worksheet::new(mar, "Mar")).unwrap();
    let formula = Formula::parse("SUM(Mar:Jan!B2)", Flavour::Canonical).unwrap();
    wb.sheet_mut(jan)
        .unwrap()
        .cells
        .set_content(addr("A1"), Some(CellContent::Formula(formula)));
    let bytes = encode(&wb, proto123_engine::UtcMillis(0));

    let loaded = decode("span.ods", &bytes).unwrap().workbook;
    let CellContent::Formula(f) = loaded
        .sheet(jan)
        .unwrap()
        .cells
        .cell(addr("A1"))
        .unwrap()
        .content
        .clone()
    else {
        panic!("A1 is a formula after the load");
    };
    assert_eq!(f.canonical, "=SUM(Jan:Mar!B2)");
}

/// The content of `a1` on the first sheet, if the cell is populated.
fn content_at(s: &Session, a1: &str) -> Option<CellContent> {
    s.calc()
        .workbook()
        .sheets()
        .first()
        .and_then(|sheet| sheet.cells.cell(addr(a1)))
        .map(|cell| cell.content.clone())
}

#[test]
fn a_csv_file_loads_as_one_sheet_named_after_it_and_saves_as_ods() {
    let mut s = session();
    open_native(&mut s, "classify.csv", b"number,42\nlabel,x\n".to_vec());
    assert_eq!(s.document().format, SourceFormat::Csv);
    assert_eq!(s.document().name, "classify");
    assert_eq!(s.document().proposed_ods_name(), "classify.ods");
    let sheets = s.calc().workbook().sheets();
    assert_eq!(sheets.len(), 1);
    assert_eq!(sheets[0].name, "classify");
    assert_eq!(content_at(&s, "B1"), Some(CellContent::Number(42.0)));
    assert!(matches!(content_at(&s, "B2"), Some(CellContent::Label { text, .. }) if text == "x"));
    assert!(
        s.status()
            .is_some_and(|st| st.key == StringKey::StatusLoaded)
    );
}

#[test]
fn tsv_and_tab_files_split_on_tabs_whatever_the_extension_case() {
    for name in ["data.TSV", "data.tab"] {
        let mut s = session();
        open_native(&mut s, name, b"a\tb,c\n".to_vec());
        assert_eq!(s.document().format, SourceFormat::Tsv, "{name}");
        assert!(
            matches!(content_at(&s, "A1"), Some(CellContent::Label { text, align: Alignment::Left, .. }) if text == "a")
        );
        assert!(
            matches!(content_at(&s, "B1"), Some(CellContent::Label { text, .. }) if text == "b,c")
        );
    }
}

#[test]
fn a_formula_that_does_not_parse_loads_as_text_and_the_warning_names_it() {
    let mut s = session();
    open_native(&mut s, "notes.csv", b"=1+\n".to_vec());
    let status = s.status().expect("a load status");
    assert_eq!(status.key, StringKey::StatusLoadedWithWarning);
    assert!(status.args.kinds.contains(&StringKey::LeftOutCsvUnparsed));
    assert!(matches!(content_at(&s, "A1"), Some(CellContent::Label { text, .. }) if text == "=1+"));
}

#[test]
fn a_rejected_csv_names_its_line_and_leaves_the_workbook_alone() {
    let mut s = session();
    commit_value(&mut s, "7");
    let before = encode(s.calc().workbook(), NOW);
    let (can_undo, unsaved) = (s.can_undo(), s.document().unsaved);

    s.dispatch(Command::FileOpen);
    s.dispatch(Command::PromptFocus(PromptButton::Yes));
    s.dispatch(Command::PromptSubmit);
    type_prompt(&mut s, "bad.csv");
    s.dispatch(Command::PromptSubmit);
    let token = token_of(&only_effect(&mut s));
    s.dispatch(Command::IoLoaded {
        token,
        name: "bad.csv".to_owned(),
        bytes: b"a,b\n\"open\nmore".to_vec(),
        resolved: None,
    });

    let status = s.status().expect("the rejection is shown");
    assert_eq!(status.key, StringKey::StatusCsvUnterminatedQuote);
    assert_eq!(status.args.line, Some(2));
    assert_eq!(
        encode(s.calc().workbook(), NOW),
        before,
        "the workbook is untouched"
    );
    assert_eq!((s.can_undo(), s.document().unsaved), (can_undo, unsaved));
}
