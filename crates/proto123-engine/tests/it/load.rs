//! Load URL, Open, New, failure reasons, detection, busy rules, cancel, and quit (T077, T080;
//! contracts/host-io.md §5, data-model "Load", research R9, R18, FR-015, FR-021, FR-036 to
//! FR-039, FR-061, SC-009).

use crate::common::{addr, session, type_keys};
use proto123_engine::files::encode;
use proto123_engine::url::Url;
use proto123_engine::{
    Command, ConfirmKind, Effect, FetchMode, HostKind, IoError, Mode, PendingKind, Prompt,
    PromptButton, Session, Source, StatusKind, StringKey, Then, UtcMillis,
};
use proto123_model::{CellContent, Workbook};
use proto123_package::PackageWriter;

const NOW: UtcMillis = UtcMillis(1_700_000_000_000);
const DOS_TIME: u32 = 0x5A21_6000;
const MIMETYPE_ODS: &str = "application/vnd.oasis.opendocument.spreadsheet";
const MIMETYPE_TEXT: &str = "application/vnd.oasis.opendocument.text";
const PAGE: &str = "https://example.org/app/index.html";

fn web() -> Session {
    let mut s = Session::new(proto123_theme::high_contrast(), HostKind::Web);
    s.set_web_page(Some(PAGE), false);
    s
}

/// Everything a failed load or a refused command must leave as it was (SC-009).
fn snapshot(s: &Session) -> (Vec<u8>, bool, bool, bool) {
    (
        encode(s.calc().workbook(), NOW),
        s.can_undo(),
        s.can_redo(),
        s.document().unsaved,
    )
}

fn commit_value(s: &mut Session, text: &str) {
    type_keys(s, text);
    s.dispatch(Command::CellCommitEdit(Then::Stay));
}

/// Makes the workbook unsaved, so a replacing command asks first.
fn dirty(s: &mut Session) {
    commit_value(s, "7");
}

fn type_prompt(s: &mut Session, text: &str) {
    for c in text.chars() {
        s.dispatch(Command::PromptInput(c));
    }
}

/// The effects the last commands queued, without the unsaved-state notices.
fn effects(s: &mut Session) -> Vec<Effect> {
    s.take_effects(NOW)
        .into_iter()
        .filter(|e| !matches!(e, Effect::UnsavedChanged(_)))
        .collect()
}

fn status_key(s: &Session) -> Option<StringKey> {
    s.status().map(|st| st.key)
}

/// Queues a Load URL of `address` on native, or on web, and returns the fetch it queued.
fn load_url(s: &mut Session, address: &str) -> (u64, String, FetchMode) {
    s.dispatch(Command::FileLoadUrl);
    s.dispatch(Command::PromptOpenText {
        kind: proto123_engine::TextKind::Url,
        initial: String::new(),
    });
    type_prompt(s, address);
    s.dispatch(Command::PromptSubmit);
    match effects(s).as_slice() {
        [
            Effect::Fetch {
                token, url, mode, ..
            },
        ] => (*token, url.clone(), *mode),
        other => panic!("expected one fetch, got {other:?}"),
    }
}

/// A `.ods` package holding one number and an optional `content` body.
fn budget_bytes(value: f64) -> Vec<u8> {
    let mut wb = Workbook::new();
    let id = wb.sheets()[0].id;
    wb.set_name(id, "Budget").expect("unique name");
    wb.sheet_mut(id)
        .expect("sheet")
        .cells
        .set_content(addr("A1"), Some(CellContent::Number(value)));
    encode(&wb, NOW)
}

fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = PackageWriter::new();
    for (name, data) in parts {
        if *name == "mimetype" {
            writer.add_stored(name, data);
        } else {
            writer.add_deflated(name, data);
        }
    }
    writer.finish(DOS_TIME)
}

/// A package of `mimetype` `media` and nothing else a reader needs: no content, so the reader
/// reports the media type (text documents) or the missing manifest.
fn other_odf(media: &str) -> Vec<u8> {
    zip(&[("mimetype", media.as_bytes())])
}

/// A compound file: the signature, then a stream named `stream` in UTF-16LE.
fn compound(stream: &str) -> Vec<u8> {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend([0u8; 56]);
    bytes.extend(stream.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

/// A spreadsheet package whose `content.xml` holds `automatic` styles and `body` as its table.
fn ods_with_content(automatic: &str, body: &str) -> Vec<u8> {
    const NS: &str = r##"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""##;
    let manifest = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest {NS} manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="{MIMETYPE_ODS}" manifest:version="1.3"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/></manifest:manifest>"##
    );
    let content = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {NS} office:version="1.3"><office:automatic-styles>{automatic}</office:automatic-styles><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"##
    );
    let meta = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3"><office:meta/></office:document-meta>"##;
    let styles = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" office:version="1.3"><office:styles/><office:master-styles/></office:document-styles>"##;
    zip(&[
        ("mimetype", MIMETYPE_ODS.as_bytes()),
        ("META-INF/manifest.xml", manifest.as_bytes()),
        ("meta.xml", meta.as_bytes()),
        ("styles.xml", styles.as_bytes()),
        ("content.xml", content.as_bytes()),
    ])
}

#[test]
fn new_open_and_load_url_ask_first_and_no_or_esc_changes_nothing() {
    for command in [
        Command::FileNewWorkbook,
        Command::FileOpen,
        Command::FileLoadUrl,
    ] {
        let mut s = session();
        dirty(&mut s);
        let before = snapshot(&s);

        s.dispatch(command.clone());
        assert_eq!(s.mode(), Mode::Dialog, "{command:?} must ask first");
        assert!(
            matches!(
                s.prompt(),
                Some(Prompt::Confirm {
                    focus: PromptButton::No,
                    ..
                })
            ),
            "{command:?} must focus No: {:?}",
            s.prompt()
        );

        s.dispatch(Command::PromptCancel);
        assert_eq!(
            snapshot(&s),
            before,
            "No/Esc must change nothing for {command:?}"
        );
        assert_eq!(s.mode(), Mode::Ready);
    }
}

#[test]
fn load_url_on_a_clean_workbook_queues_one_fetch_and_marks_it_pending() {
    let mut s = session();
    let (_, url, _) = load_url(&mut s, "https://example.org/a.ods");
    assert_eq!(url, "https://example.org/a.ods");
    assert!(matches!(
        s.pending().map(|p| &p.kind),
        Some(PendingKind::Fetch {
            cancellable: true,
            ..
        })
    ));
}

#[test]
fn every_failure_path_shows_its_reason_and_leaves_the_state_unchanged() {
    let cases = [
        (IoError::NotFound, StringKey::StatusIoNotFound),
        (IoError::Permission, StringKey::StatusIoPermission),
        (IoError::Network, StringKey::StatusIoNetwork),
        (IoError::Http { status: 404 }, StringKey::StatusIoHttp),
        (IoError::TooLarge, StringKey::StatusIoTooLarge),
        (IoError::Timeout, StringKey::StatusIoTimeout),
    ];
    for (error, key) in cases {
        let mut s = session();
        dirty(&mut s);
        let before = snapshot(&s);
        let (token, _, _) = load_url(&mut s, "https://example.org/a.ods");

        s.dispatch(Command::IoFailed {
            token,
            error: error.clone(),
        });
        assert_eq!(status_key(&s), Some(key), "{error:?}");
        assert_eq!(snapshot(&s), before, "{error:?} must change nothing");
        assert!(s.pending().is_none());
    }
}

#[test]
fn an_open_that_cannot_be_read_keeps_the_workbook_undo_and_unsaved_state() {
    let mut s = session();
    dirty(&mut s);
    let before = snapshot(&s);
    s.dispatch(Command::FileOpen);
    s.dispatch(Command::PromptOpenText {
        kind: proto123_engine::TextKind::OpenPath,
        initial: String::new(),
    });
    type_prompt(&mut s, "missing.ods");
    s.dispatch(Command::PromptSubmit);
    let token = match effects(&mut s).as_slice() {
        [Effect::ReadFile { token, .. }] => *token,
        other => panic!("expected a read, got {other:?}"),
    };
    s.dispatch(Command::IoFailed {
        token,
        error: IoError::NotFound,
    });
    assert_eq!(status_key(&s), Some(StringKey::StatusIoNotFound));
    assert_eq!(snapshot(&s), before);
}

#[test]
fn corrupt_unsupported_and_mismatched_files_show_their_reason_and_change_nothing() {
    let cases: Vec<(&str, Vec<u8>, StringKey)> = vec![
        // A `.ods` name over plain text is not a package, never CSV (research R18).
        (
            "not-a-zip.ods",
            b"just some text\n".to_vec(),
            StringKey::StatusLoadNotPackage,
        ),
        // A valid signature with a broken body is damaged, not "not a package".
        (
            "broken.ods",
            b"PK\x03\x04 not really a zip".to_vec(),
            StringKey::StatusLoadDamaged,
        ),
        (
            "text.odt",
            other_odf(MIMETYPE_TEXT),
            StringKey::StatusLoadNotSpreadsheet,
        ),
        (
            "other.zip",
            zip(&[("readme.txt", b"hello")]),
            StringKey::StatusLoadUnsupported,
        ),
        (
            "book.xlsx",
            zip(&[(
                "[Content_Types].xml",
                br#"<Types><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#,
            )]),
            StringKey::StatusLoadXlsxNotYet,
        ),
        (
            "macro.xlsm",
            zip(&[(
                "[Content_Types].xml",
                br#"<Types><Override ContentType="application/vnd.ms-excel.sheet.macroEnabled.main+xml"/></Types>"#,
            )]),
            StringKey::StatusLoadMacroWorkbook,
        ),
        (
            "book.xlsb",
            zip(&[(
                "[Content_Types].xml",
                br#"<Types><Override ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/></Types>"#,
            )]),
            StringKey::StatusLoadBinaryWorkbook,
        ),
        (
            "locked.xls",
            compound("EncryptedPackage"),
            StringKey::StatusLoadEncrypted,
        ),
        (
            "legacy.xls",
            compound("Workbook"),
            StringKey::StatusLoadBinaryWorkbook,
        ),
    ];
    for (name, bytes, key) in cases {
        let mut s = session();
        dirty(&mut s);
        let before = snapshot(&s);
        s.dispatch(Command::FileOpen);
        s.dispatch(Command::PromptOpenText {
            kind: proto123_engine::TextKind::OpenPath,
            initial: String::new(),
        });
        type_prompt(&mut s, name);
        s.dispatch(Command::PromptSubmit);
        let token = match effects(&mut s).as_slice() {
            [Effect::ReadFile { token, .. }] => *token,
            other => panic!("expected a read for {name}, got {other:?}"),
        };
        s.dispatch(Command::IoLoaded {
            token,
            name: name.to_owned(),
            bytes,
            resolved: Some(format!("/home/user/{name}")),
        });
        assert_eq!(status_key(&s), Some(key), "{name}");
        assert_eq!(snapshot(&s), before, "{name} must change nothing");
    }
}

#[test]
fn a_package_is_chosen_by_its_content_not_its_name() {
    // An `.ods` package named `.xlsx` loads as a spreadsheet.
    let mut s = session();
    s.dispatch(Command::FileOpen);
    s.dispatch(Command::PromptOpenText {
        kind: proto123_engine::TextKind::OpenPath,
        initial: String::new(),
    });
    type_prompt(&mut s, "wrong-name.xlsx");
    s.dispatch(Command::PromptSubmit);
    let token = match effects(&mut s).as_slice() {
        [Effect::ReadFile { token, .. }] => *token,
        other => panic!("expected a read, got {other:?}"),
    };
    s.dispatch(Command::IoLoaded {
        token,
        name: "wrong-name.xlsx".to_owned(),
        bytes: budget_bytes(42.0),
        resolved: Some("/home/user/wrong-name.xlsx".to_owned()),
    });
    assert_eq!(status_key(&s), Some(StringKey::StatusLoaded));
    assert_eq!(s.document().name, "wrong-name");
}

#[test]
fn a_file_with_left_out_content_shows_one_deterministic_warning() {
    let body = r##"<table:table table:name="Sheet1"><table:table-column/><table:table-row><table:table-cell office:value-type="string"><text:p>c</text:p><office:annotation><text:p>note</text:p></office:annotation></table:table-cell></table:table-row></table:table>"##;
    let bytes = ods_with_content("", body);
    let mut s = session();
    s.dispatch(Command::FileOpen);
    s.dispatch(Command::PromptOpenText {
        kind: proto123_engine::TextKind::OpenPath,
        initial: String::new(),
    });
    type_prompt(&mut s, "notes.ods");
    s.dispatch(Command::PromptSubmit);
    let token = match effects(&mut s).as_slice() {
        [Effect::ReadFile { token, .. }] => *token,
        other => panic!("expected a read, got {other:?}"),
    };
    s.dispatch(Command::IoLoaded {
        token,
        name: "notes.ods".to_owned(),
        bytes,
        resolved: Some("/home/user/notes.ods".to_owned()),
    });
    assert_eq!(status_key(&s), Some(StringKey::StatusLoadedWithWarning));
    assert_eq!(
        s.status().map(|st| st.message()),
        Some("Loaded notes. Left out: comments.".to_owned())
    );
}

#[test]
fn a_second_open_or_load_url_while_one_is_pending_is_busy() {
    let mut s = session();
    load_url(&mut s, "https://example.org/a.ods");
    let before = snapshot(&s);

    s.dispatch(Command::FileLoadUrl);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    s.dispatch(Command::FileOpen);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    assert_eq!(snapshot(&s), before);
}

#[test]
fn mutating_commands_are_refused_while_a_fetch_is_pending_but_arrows_still_move() {
    let mut s = session();
    commit_value(&mut s, "1");
    load_url(&mut s, "https://example.org/a.ods");
    let before = snapshot(&s);
    let active = s.active();

    type_keys(&mut s, "5");
    s.dispatch(Command::CellCommitEdit(Then::Stay));
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    s.dispatch(Command::CellCancelEdit);
    assert_eq!(s.mode(), Mode::Ready);
    s.dispatch(Command::RangeErase);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    s.dispatch(Command::SheetAdd);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    s.dispatch(Command::EditUndo);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    assert_eq!(snapshot(&s), before);

    s.dispatch(Command::NavMoveRelative { dcol: 1, drow: 0 });
    assert_ne!(s.active(), active, "navigation stays available (FR-039)");
}

#[test]
fn esc_cancels_a_fetch_and_its_late_result_is_ignored() {
    let mut s = session();
    dirty(&mut s);
    let before = snapshot(&s);
    let (token, _, _) = load_url(&mut s, "https://example.org/a.ods");

    s.dispatch(Command::IoCancel);
    assert_eq!(status_key(&s), Some(StringKey::StatusLoadCancelled));
    assert_eq!(
        effects(&mut s),
        vec![Effect::CancelFetch { token }],
        "the host must be told to stop"
    );
    assert!(s.pending().is_none());

    s.dispatch(Command::IoLoaded {
        token,
        name: "a.ods".to_owned(),
        bytes: budget_bytes(1.0),
        resolved: None,
    });
    assert_eq!(snapshot(&s), before, "a late result changes nothing");
    // Every command clears the previous message, and a late result sets none.
    assert_eq!(status_key(&s), None);
}

#[test]
fn native_load_url_starts_at_https_and_loads_the_content_as_a_url_document() {
    let mut s = session();
    s.dispatch(Command::FileLoadUrl);
    match s.prompt() {
        Some(Prompt::Text { text, .. }) => assert_eq!(text, "https://"),
        other => panic!("expected the URL prompt, got {other:?}"),
    }
    s.dispatch(Command::PromptCancel);

    let (token, url, _) = load_url(&mut s, "https://example.org/files/My%20Budget.ods?x=1#top");
    assert_eq!(url, "https://example.org/files/My%20Budget.ods?x=1");
    s.dispatch(Command::IoLoaded {
        token,
        name: "My%20Budget.ods".to_owned(),
        bytes: budget_bytes(9.0),
        resolved: None,
    });
    assert_eq!(status_key(&s), Some(StringKey::StatusLoaded));
    assert_eq!(s.document().name, "My Budget");
    assert_eq!(
        s.document().source,
        Source::Url("https://example.org/files/My%20Budget.ods?x=1".to_owned())
    );
    assert!(!s.document().unsaved);
}

#[test]
fn a_refused_address_keeps_the_prompt_open_with_its_reason() {
    let mut s = session();
    s.dispatch(Command::FileLoadUrl);
    // Native starts with `https://`; clear it and type the refused address instead.
    s.dispatch(Command::PromptCaret(proto123_engine::CaretKey::End));
    for _ in 0.."https://".len() {
        s.dispatch(Command::PromptCaret(proto123_engine::CaretKey::Backspace));
    }
    type_prompt(&mut s, "ftp://example.org/a.ods");
    s.dispatch(Command::PromptSubmit);
    assert_eq!(status_key(&s), Some(StringKey::DiagUrlScheme));
    assert_eq!(
        s.mode(),
        Mode::Dialog,
        "the prompt stays open to correct the address"
    );
    assert!(effects(&mut s).is_empty());
}

#[test]
fn web_load_url_resolves_against_the_page_and_checks_the_origin() {
    // A same-origin relative address is fetched in same-origin mode.
    let mut s = web();
    let (_, url, mode) = load_url(&mut s, "data/budget.ods");
    assert_eq!(url, "https://example.org/app/data/budget.ods");
    assert_eq!(mode, FetchMode::SameOrigin);

    // A cross-origin address is refused, without a fetch, while the site does not allow it.
    let mut s = web();
    s.dispatch(Command::FileLoadUrl);
    type_prompt(&mut s, "https://other.example/b.ods");
    s.dispatch(Command::PromptSubmit);
    assert_eq!(status_key(&s), Some(StringKey::StatusCrossOriginRefused));
    assert!(effects(&mut s).is_empty());
    assert!(s.pending().is_none());

    // With cross-origin files allowed, the same address is fetched in CORS mode.
    let mut s = Session::new(proto123_theme::high_contrast(), HostKind::Web);
    s.set_web_page(Some(PAGE), true);
    let (_, _, mode) = load_url(&mut s, "https://other.example/b.ods");
    assert_eq!(mode, FetchMode::Cors);
}

#[test]
fn the_web_prompt_starts_empty_and_a_page_without_a_url_refuses_cross_origin() {
    let mut s = Session::new(proto123_theme::high_contrast(), HostKind::Web);
    s.dispatch(Command::FileLoadUrl);
    match s.prompt() {
        Some(Prompt::Text { text, .. }) => assert!(text.is_empty()),
        other => panic!("expected the URL prompt, got {other:?}"),
    }
    s.dispatch(Command::PromptCancel);

    s.dispatch(Command::FileLoadUrl);
    type_prompt(&mut s, "https://example.org/a.ods");
    s.dispatch(Command::PromptSubmit);
    assert_eq!(status_key(&s), Some(StringKey::StatusCrossOriginRefused));
}

#[test]
fn the_url_policy_resolves_relative_addresses_only_against_a_page() {
    let page = Url::parse(PAGE).expect("page");
    assert_eq!(
        page.resolve("../x.ods").map(|u| u.to_string()),
        Ok("https://example.org/x.ods".to_owned())
    );
}

#[test]
fn app_quit_without_changes_quits_and_with_changes_asks_first_focused_on_no() {
    let mut s = session();
    s.dispatch(Command::AppQuit);
    assert_eq!(effects(&mut s), vec![Effect::Quit]);

    let mut s = session();
    dirty(&mut s);
    s.dispatch(Command::AppQuit);
    assert!(matches!(
        s.prompt(),
        Some(Prompt::Confirm {
            kind: ConfirmKind::Quit,
            focus: PromptButton::No
        })
    ));
    assert!(effects(&mut s).is_empty(), "Enter alone never quits");

    s.dispatch(Command::PromptCancel);
    assert!(effects(&mut s).is_empty());

    s.dispatch(Command::AppQuit);
    s.dispatch(Command::PromptFocus(PromptButton::Yes));
    s.dispatch(Command::PromptSubmit);
    assert_eq!(effects(&mut s), vec![Effect::Quit]);
}

#[test]
fn app_quit_waits_for_a_push_but_not_for_a_fetch() {
    let mut s = session();
    s.start_pending(PendingKind::Push {
        name: "a.ods".to_owned(),
        revision: 0,
    })
    .expect("nothing pending");
    s.dispatch(Command::AppQuit);
    assert_eq!(status_key(&s), Some(StringKey::StatusIoBusy));
    assert!(effects(&mut s).is_empty());

    let mut s = session();
    load_url(&mut s, "https://example.org/a.ods");
    s.dispatch(Command::AppQuit);
    assert_eq!(effects(&mut s), vec![Effect::Quit]);
}

#[test]
fn quit_is_not_a_web_action() {
    let mut s = web();
    s.dispatch(Command::AppQuit);
    assert!(effects(&mut s).is_empty());
    assert_eq!(status_key(&s), Some(StringKey::StatusNotAvailable));
}

/// The corpus file `name` in `corpus/hostile`.
fn hostile(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../corpus/hostile/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("hostile fixture")
}

#[test]
fn a_package_over_a_limit_names_that_limit_and_leaves_unsaved_edits_alone() {
    // Each file breaks one limit of `ReadLimits` (corpus/hostile, EXPECT).
    let cases = [
        ("bomb.ods", "Limit(Decompressed)"),
        ("deep-xml.ods", "Limit(XmlDepth)"),
        ("too-many-cells.ods", "Limit(Cells)"),
    ];
    for (name, limit) in cases {
        let mut s = session();
        dirty(&mut s);
        let before = snapshot(&s);
        s.dispatch(Command::FileOpen);
        s.dispatch(Command::PromptOpenText {
            kind: proto123_engine::TextKind::OpenPath,
            initial: String::new(),
        });
        type_prompt(&mut s, name);
        s.dispatch(Command::PromptSubmit);
        let token = match effects(&mut s).as_slice() {
            [Effect::ReadFile { token, .. }] => *token,
            other => panic!("expected a read for {name}, got {other:?}"),
        };
        s.dispatch(Command::IoLoaded {
            token,
            name: name.to_owned(),
            bytes: hostile(name),
            resolved: Some(format!("/home/user/{name}")),
        });
        let status = s.status().expect("a status");
        assert_eq!(status.kind, StatusKind::Error, "{name}");
        let message = status.message();
        assert!(
            message.contains(limit),
            "{name} must name {limit}: {message}"
        );
        assert_eq!(snapshot(&s), before, "{name} must change nothing");
    }
}
