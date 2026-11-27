//! Native HTTP worker for `Fetch` and Push Server (contracts/host-io.md §2, research R23, FR-038,
//! FR-040). One request per worker thread, with a 30-second limit. A fetch follows at most 10
//! redirects and reads at most `max_bytes + 1`. A push follows none, so its body and token never
//! reach a second address. Failures become typed `IoError` codes, so no URL or library text reaches
//! the core or the status bar.

use proto123_engine::IoError;
use proto123_engine::files::ODS_MIME;
use std::fmt;
use std::sync::mpsc::Sender;
use std::time::Duration;

/// The limit on one request, from the first byte to the last (research R23).
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Redirects a fetch follows before it fails (contracts/host-io.md §2).
pub const MAX_REDIRECTS: u32 = 10;

/// The method a push uses (`--push-method`, contracts/native-cli.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushMethod {
    Put,
    Post,
}

impl PushMethod {
    /// Parses `PUT` or `POST` in any letter case.
    pub fn parse(text: &str) -> Option<Self> {
        if text.eq_ignore_ascii_case("PUT") {
            Some(Self::Put)
        } else if text.eq_ignore_ascii_case("POST") {
            Some(Self::Post)
        } else {
            None
        }
    }
}

/// Where Push Server sends the workbook, read once at startup (FR-038). The token lives only in
/// this adapter: `Debug` leaves out both the endpoint and the token value (FR-040).
#[derive(Clone, PartialEq, Eq)]
pub struct PushTarget {
    pub url: String,
    pub method: PushMethod,
    /// Sent as `Authorization: Bearer` when present.
    pub token: Option<String>,
}

impl fmt::Debug for PushTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushTarget")
            .field("method", &self.method)
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .finish_non_exhaustive()
    }
}

/// The result of one worker, sent back to the loop with its token.
pub enum Done {
    Fetched {
        token: u64,
        url: String,
        result: Result<Vec<u8>, IoError>,
    },
    Pushed {
        token: u64,
        result: Result<(), IoError>,
    },
}

impl Done {
    pub fn token(&self) -> u64 {
        match self {
            Self::Fetched { token, .. } | Self::Pushed { token, .. } => *token,
        }
    }
}

/// Installs the `ring` TLS provider once, before any request (research R2). A second install is
/// harmless: the first one stays.
pub fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Starts a worker that fetches `url` and sends its result on `done`.
pub fn spawn_fetch(token: u64, url: String, max_bytes: u64, timeout: Duration, done: Sender<Done>) {
    std::thread::spawn(move || {
        let result = fetch(&url, max_bytes, timeout);
        // The loop may have gone away; a result nobody waits for is dropped.
        let _ = done.send(Done::Fetched { token, url, result });
    });
}

/// Starts a worker that sends `bytes` to `target` and sends its result on `done`.
pub fn spawn_push(
    token: u64,
    name: String,
    bytes: Vec<u8>,
    target: PushTarget,
    timeout: Duration,
    done: Sender<Done>,
) {
    std::thread::spawn(move || {
        let result = push(&target, &name, &bytes, timeout);
        let _ = done.send(Done::Pushed { token, result });
    });
}

/// Fetches `url` with a `GET`. A non-2xx answer is `Http { status }`; a body over `max_bytes` is
/// `TooLarge`, read no further than `max_bytes + 1`.
pub fn fetch(url: &str, max_bytes: u64, timeout: Duration) -> Result<Vec<u8>, IoError> {
    let mut response = agent(timeout, MAX_REDIRECTS)
        .get(url)
        .call()
        .map_err(map_error)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(IoError::Http { status });
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(max_bytes.saturating_add(1))
        .read_to_vec()
        .map_err(map_error)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(IoError::TooLarge);
    }
    Ok(bytes)
}

/// Sends `bytes` as the `.ods` package `name` with `PUT` or `POST` (FR-038). A 2xx answer is
/// success. Any other answer, a redirect included, is `Http { status }`. The token is sent only
/// when the target has one.
pub fn push(
    target: &PushTarget,
    name: &str,
    bytes: &[u8],
    timeout: Duration,
) -> Result<(), IoError> {
    let agent = agent(timeout, 0);
    let disposition = format!("attachment; filename=\"{}\"", header_safe_name(name));
    let request = match target.method {
        PushMethod::Put => agent.put(&target.url),
        PushMethod::Post => agent.post(&target.url),
    }
    .header("Content-Type", ODS_MIME)
    .header("Content-Disposition", disposition);
    let response = match &target.token {
        Some(token) => request
            .header("Authorization", format!("Bearer {token}"))
            .send(bytes),
        None => request.send(bytes),
    }
    .map_err(map_error)?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(IoError::Http { status })
    }
}

fn agent(timeout: Duration, max_redirects: u32) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(max_redirects)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// The file name as a header value: ASCII letters, digits, and `.-_ ` kept, all else replaced.
fn header_safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Maps a transport error to a typed code. The library's own text is never kept.
fn map_error(error: ureq::Error) -> IoError {
    match error {
        ureq::Error::Timeout(_) | ureq::Error::BodyStalled => IoError::Timeout,
        ureq::Error::BodyExceedsLimit(_) => IoError::TooLarge,
        _ => IoError::Network,
    }
}
