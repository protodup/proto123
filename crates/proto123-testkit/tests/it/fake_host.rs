use proto123_engine::{Effect, FetchMode, HostKind, Intent, PendingKind, Session, UtcMillis};
use proto123_testkit::fake_host::{FakeHost, Response};
use proto123_theme::high_contrast;

const CLOCK: UtcMillis = UtcMillis(1_700_000_000_000);

fn session() -> Session {
    Session::new(high_contrast(), HostKind::Native)
}

fn code_of(s: &Session) -> Option<&'static str> {
    s.status().and_then(|st| st.args.code)
}

#[test]
fn a_missing_file_fails_with_its_code_and_clears_the_pending_read() {
    let mut s = session();
    let token = s.start_pending(PendingKind::ReadFile).expect("idle");
    s.queue(Intent::ReadFile {
        token,
        path: "/no/such.ods".to_owned(),
    });
    let mut host = FakeHost::new(CLOCK);
    host.run(&mut s);

    assert!(s.pending().is_none());
    assert_eq!(code_of(&s), Some("not_found"));
    assert_eq!(
        host.recorded,
        vec![Effect::ReadFile {
            token,
            path: "/no/such.ods".to_owned(),
            max_bytes: proto123_engine::io::MAX_INPUT_BYTES,
        }]
    );
}

#[test]
fn a_fetched_body_clears_the_pending_fetch_and_reports_why_it_is_not_loaded() {
    let mut s = session();
    let token = s
        .start_pending(PendingKind::Fetch {
            cancellable: true,
            url: "https://example.org/a.ods".to_owned(),
        })
        .expect("idle");
    s.queue(Intent::Fetch {
        token,
        url: "https://example.test/a.ods".to_owned(),
        mode: FetchMode::Cors,
    });
    let mut host = FakeHost::new(CLOCK);
    host.urls.insert(
        "https://example.test/a.ods".to_owned(),
        Response::Body(vec![0x50, 0x4b]),
    );
    host.run(&mut s);

    assert!(s.pending().is_none());
    // Two bytes named `.ods` are not a package (research R18): the load says so.
    assert_eq!(
        s.status().map(|st| st.key),
        Some(proto123_engine::StringKey::StatusLoadNotPackage)
    );
}

#[test]
fn an_http_error_reports_its_status_and_an_unknown_url_reports_network() {
    let mut s = session();
    let token = s
        .start_pending(PendingKind::Fetch {
            cancellable: true,
            url: "https://example.org/a.ods".to_owned(),
        })
        .expect("idle");
    s.queue(Intent::Fetch {
        token,
        url: "https://example.test/missing.ods".to_owned(),
        mode: FetchMode::Cors,
    });
    let mut host = FakeHost::new(CLOCK);
    host.urls.insert(
        "https://example.test/missing.ods".to_owned(),
        Response::Status(404),
    );
    host.run(&mut s);
    assert_eq!(code_of(&s), Some("http"));
    assert_eq!(s.status().and_then(|st| st.args.count), Some(404));

    let token = s
        .start_pending(PendingKind::Fetch {
            cancellable: true,
            url: "https://example.org/a.ods".to_owned(),
        })
        .expect("idle after a failure");
    s.queue(Intent::Fetch {
        token,
        url: "https://nowhere.test/a.ods".to_owned(),
        mode: FetchMode::Cors,
    });
    host.run(&mut s);
    assert_eq!(code_of(&s), Some("network"));
}

#[test]
fn an_empty_picker_queue_cancels_and_a_chosen_file_is_loaded() {
    let mut s = session();
    let token = s.start_pick();
    s.queue(Intent::PickFile { token });
    let mut host = FakeHost::new(CLOCK);
    host.run(&mut s);
    assert_eq!(
        host.recorded,
        vec![Effect::PickFile {
            token,
            accept: proto123_engine::io::PICKER_ACCEPT,
            max_bytes: proto123_engine::io::MAX_INPUT_BYTES
        }]
    );
    assert!(s.pending().is_none());
    assert!(s.status().is_none());

    host.picks
        .push_back(Some(("book.ods".to_owned(), vec![0x50, 0x4b])));
    let token = s.start_pick();
    s.queue(Intent::PickFile { token });
    host.run(&mut s);
    assert!(s.pending().is_none());
    // Two bytes are not an .ods package: the load is refused and says so (FR-021).
    assert_eq!(
        s.status().map(|st| st.key),
        Some(proto123_engine::StringKey::StatusLoadNotPackage)
    );
}

#[test]
fn a_cancel_is_recorded_and_reports_nothing() {
    let mut s = session();
    let token = s
        .start_pending(PendingKind::Fetch {
            cancellable: true,
            url: "https://example.org/a.ods".to_owned(),
        })
        .expect("idle");
    s.queue(Intent::CancelFetch { token });
    let mut host = FakeHost::new(CLOCK);
    host.run(&mut s);
    assert_eq!(host.recorded, vec![Effect::CancelFetch { token }]);
    assert!(s.status().is_none());
}
