//! Native HTTP worker tests (T079; contracts/host-io.md §2 and §4, research R23, FR-040). Each
//! test serves from a `127.0.0.1` listener on an ephemeral port.

use proto123_engine::{Command, Effect, FetchMode, IoError};
use proto123_term::effects::{Runner, Step, result_command};
use proto123_term::http::{Done, PushMethod, PushTarget, fetch, push};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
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

    let command = result_command(Done::Fetched {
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

/// Serves one connection: captures the request it receives (head and body), then answers with
/// `answer`. The captured request comes back on the channel.
fn capture(answer: Vec<u8>) -> (String, Receiver<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let port = listener.local_addr().expect("address").port();
    let (sent, received) = mpsc::channel();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = stream.set_read_timeout(Some(TIMEOUT));
        let request = read_request(&mut stream);
        let _ = stream.write_all(&answer);
        let _ = stream.flush();
        let _ = sent.send(request);
    });
    (format!("http://127.0.0.1:{port}/files/a.ods"), received)
}

/// Reads one request: its head, and as many body bytes as its `Content-Length` announces.
fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).unwrap_or(0);
        if read == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..read]);
        let Some(head_end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&data[..head_end]).to_ascii_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        if data.len() >= head_end + 4 + length {
            break;
        }
    }
    data
}

fn head_of(request: &[u8]) -> String {
    let end = request
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(request.len());
    String::from_utf8_lossy(&request[..end]).to_ascii_lowercase()
}

fn target(url: String, method: PushMethod, token: Option<&str>) -> PushTarget {
    PushTarget {
        url,
        method,
        token: token.map(str::to_owned),
    }
}

const ODS_TYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";

#[test]
fn put_sends_the_body_with_the_document_type_and_attachment_name() {
    let (url, received) = capture(ok(b""));
    let bytes = b"PK\x03\x04package".to_vec();
    push(
        &target(url, PushMethod::Put, None),
        "budget.ods",
        &bytes,
        TIMEOUT,
    )
    .expect("pushed");
    let request = received.recv().expect("request captured");
    let head = head_of(&request);
    assert!(head.starts_with("put /files/a.ods "), "head: {head}");
    assert!(
        head.contains(&format!("content-type: {ODS_TYPE}")),
        "head: {head}"
    );
    assert!(
        head.contains("content-disposition: attachment; filename=\"budget.ods\""),
        "head: {head}"
    );
    assert!(request.ends_with(&bytes), "the body is the package");
}

#[test]
fn post_sends_the_same_request_with_post() {
    let (url, received) = capture(ok(b""));
    push(
        &target(url, PushMethod::Post, None),
        "budget.ods",
        b"body",
        TIMEOUT,
    )
    .expect("pushed");
    let head = head_of(&received.recv().expect("request captured"));
    assert!(head.starts_with("post /files/a.ods "), "head: {head}");
}

#[test]
fn the_bearer_token_is_sent_only_when_the_target_has_one() {
    let (url, received) = capture(ok(b""));
    push(
        &target(url, PushMethod::Put, Some("s3cret-token")),
        "a.ods",
        b"body",
        TIMEOUT,
    )
    .expect("pushed");
    let head = head_of(&received.recv().expect("request captured"));
    assert!(
        head.contains("authorization: bearer s3cret-token"),
        "head: {head}"
    );

    let (url, received) = capture(ok(b""));
    push(
        &target(url, PushMethod::Put, None),
        "a.ods",
        b"body",
        TIMEOUT,
    )
    .expect("pushed");
    let head = head_of(&received.recv().expect("request captured"));
    assert!(
        !head.contains("authorization"),
        "no token, no header: {head}"
    );
}

#[test]
fn a_non_2xx_answer_is_an_http_failure_and_a_redirect_is_not_followed() {
    let (url, _) = capture(status(500));
    assert_eq!(
        push(&target(url, PushMethod::Put, None), "a.ods", b"x", TIMEOUT),
        Err(IoError::Http { status: 500 })
    );

    // The location is unreachable: following it would fail with a network error instead.
    let redirect = b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
    let (url, _) = capture(redirect);
    assert_eq!(
        push(
            &target(url, PushMethod::Post, Some("tok")),
            "a.ods",
            b"x",
            TIMEOUT
        ),
        Err(IoError::Http { status: 302 })
    );
}

#[test]
fn a_push_failure_names_neither_the_endpoint_nor_the_token() {
    let secret = "s3cret-token-value";
    let url = "http://127.0.0.1:9/private/a.ods".to_owned();
    let result = push(
        &target(url, PushMethod::Put, Some(secret)),
        "a.ods",
        b"x",
        TIMEOUT,
    );
    assert_eq!(result, Err(IoError::Network));

    let command = result_command(Done::Pushed { token: 4, result });
    let text = format!("{command:?}");
    assert!(!text.contains(secret), "token leaked: {text}");
    assert!(!text.contains("127.0.0.1"), "endpoint leaked: {text}");
    assert_eq!(
        command,
        Command::IoPushed {
            token: 4,
            result: Err("network".to_owned()),
        }
    );
}

#[test]
fn a_push_target_debug_text_hides_the_token() {
    let text = format!(
        "{:?}",
        target(
            "https://example.org/save".to_owned(),
            PushMethod::Put,
            Some("s3cret-token-value")
        )
    );
    assert!(!text.contains("s3cret-token-value"), "token shown: {text}");
    assert!(!text.contains("example.org"), "endpoint shown: {text}");
}

#[test]
fn a_finished_push_reaches_the_core_as_io_pushed_once() {
    let (url, _) = capture(ok(b""));
    let mut runner = Runner::with_timeout(TIMEOUT).with_push(target(url, PushMethod::Put, None));
    let step = runner.run(Effect::Push {
        token: 11,
        name: "a.ods".to_owned(),
        bytes: b"body".to_vec(),
    });
    assert_eq!(step, Step::Nothing);
    assert_eq!(runner.in_flight(), 1, "a push keeps the loop polling");

    let mut results = Vec::new();
    let started = Instant::now();
    while results.is_empty() && started.elapsed() < TIMEOUT {
        results.extend(runner.try_results());
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        results,
        vec![Command::IoPushed {
            token: 11,
            result: Ok(()),
        }]
    );
    assert_eq!(runner.in_flight(), 0);
}

#[test]
fn a_push_without_a_destination_answers_with_a_failure_and_sends_nothing() {
    let mut runner = Runner::with_timeout(TIMEOUT);
    let step = runner.run(Effect::Push {
        token: 2,
        name: "a.ods".to_owned(),
        bytes: Vec::new(),
    });
    assert!(matches!(
        step,
        Step::Result(Command::IoPushed {
            token: 2,
            result: Err(_)
        })
    ));
    assert_eq!(runner.in_flight(), 0);
}
