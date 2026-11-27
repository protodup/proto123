//! Native HTTP worker tests (T079; contracts/host-io.md §2 and §4, research R23, FR-040). Each
//! test serves from a `127.0.0.1` listener on an ephemeral port.

use proto123_engine::{Command, Effect, FetchMode, IoError};
use proto123_term::effects::{Runner, result_command};
use proto123_term::http::{Done, fetch};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: u64 = 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// Serves one connection: reads the request, waits `hold`, then writes `response`.
fn serve(response: Vec<u8>, hold: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let port = listener.local_addr().expect("address").port();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut request = [0u8; 4096];
        let _ = stream.read(&mut request);
        thread::sleep(hold);
        let _ = stream.write_all(&response);
        let _ = stream.flush();
    });
    format!("http://127.0.0.1:{port}/files/a.ods")
}

fn ok(body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

fn status(code: u16) -> Vec<u8> {
    format!("HTTP/1.1 {code} Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .into_bytes()
}

#[test]
fn a_200_answer_loads_with_the_last_path_segment_as_its_name() {
    let url = serve(ok(b"payload"), Duration::ZERO);
    let bytes = fetch(&url, LIMIT, TIMEOUT).expect("fetched");
    assert_eq!(bytes, b"payload");

    let command = result_command(Done {
        token: 3,
        url,
        result: Ok(bytes),
    });
    assert_eq!(
        command,
        Command::IoLoaded {
            token: 3,
            name: "a.ods".to_owned(),
            bytes: b"payload".to_vec(),
            resolved: None,
        }
    );
}

#[test]
fn a_404_answer_is_an_http_failure_with_its_status() {
    let url = serve(status(404), Duration::ZERO);
    assert_eq!(
        fetch(&url, LIMIT, TIMEOUT),
        Err(IoError::Http { status: 404 })
    );
}

#[test]
fn a_body_over_the_limit_is_too_large() {
    let url = serve(ok(&[b'x'; 100]), Duration::ZERO);
    assert_eq!(fetch(&url, 10, TIMEOUT), Err(IoError::TooLarge));
}

#[test]
fn a_stalled_server_times_out_with_the_adapter_limit() {
    let url = serve(ok(b"late"), Duration::from_secs(3));
    let started = Instant::now();
    assert_eq!(
        fetch(&url, LIMIT, Duration::from_millis(300)),
        Err(IoError::Timeout)
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the limit must end the wait"
    );
}

#[test]
fn a_connection_refused_is_a_network_failure_without_library_text() {
    // Port 9 on loopback has no listener here, so the connection is refused.
    let result = fetch("http://127.0.0.1:9/a.ods", LIMIT, TIMEOUT);
    assert_eq!(result, Err(IoError::Network));
}

#[test]
fn a_cancelled_fetchs_late_result_is_dropped() {
    let url = serve(ok(b"late"), Duration::from_millis(200));
    let mut runner = Runner::with_timeout(TIMEOUT);
    let effect = Effect::Fetch {
        token: 7,
        url,
        mode: FetchMode::Cors,
        max_bytes: LIMIT,
    };
    assert_eq!(runner.run(effect), proto123_term::effects::Step::Nothing);
    assert_eq!(runner.in_flight(), 1);

    assert_eq!(
        runner.run(Effect::CancelFetch { token: 7 }),
        proto123_term::effects::Step::Nothing
    );
    assert_eq!(runner.in_flight(), 0, "a cancelled fetch no longer waits");

    // Give the worker time to finish, then check that its result was dropped.
    thread::sleep(Duration::from_millis(600));
    assert!(runner.try_results().is_empty());
}

#[test]
fn a_fetch_that_finishes_is_delivered_once() {
    let url = serve(ok(b"done"), Duration::ZERO);
    let mut runner = Runner::with_timeout(TIMEOUT);
    runner.run(Effect::Fetch {
        token: 9,
        url,
        mode: FetchMode::SameOrigin,
        max_bytes: LIMIT,
    });
    let mut results = Vec::new();
    let started = Instant::now();
    while results.is_empty() && started.elapsed() < TIMEOUT {
        results.extend(runner.try_results());
        thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(
        results.as_slice(),
        [Command::IoLoaded { token: 9, .. }]
    ));
    assert!(runner.try_results().is_empty());
    assert_eq!(runner.in_flight(), 0);
}
